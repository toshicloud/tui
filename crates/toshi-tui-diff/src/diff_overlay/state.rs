//! Navigation state for the diff-review overlay: file selection, hunk scroll, focus, view mode,
//! and the rendered-line cache.

use std::cell::{Ref, RefCell};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_core::text::Line;

use crate::palette::DiffPalette;

use super::entry::{DiffOverlayAction, DiffPaneFocus, FileDiffEntry, merge_backend_diff_entries};
use super::lines::build_entry_lines;
use super::review::BackendDiffUpdate;
use super::split::{DiffViewMode, build_split_lines, diff_pane_width, wants_split};

/// Neutral navigation/editing actions consumed by [`DiffOverlayState::apply_action`].
///
/// Hosts with custom keymaps can resolve a `KeyEvent` into a `DiffInputAction` and forward it
/// without re-implementing overlay navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffInputAction {
    /// Dismiss the overlay (`Esc` or `q` by default).
    Dismiss,
    /// Toggle focus between the file list and the diff pane (`Tab` / `Shift+Tab`).
    SwitchPane,
    /// Open the selected file in the diff pane (`Enter`).
    Confirm,
    /// Move down one file or scroll down one line (`j` / `Down`).
    NavDown,
    /// Move up one file or scroll up one line (`k` / `Up`).
    NavUp,
    /// Jump to the next hunk, advancing to the next file when needed (`n`).
    NextHunk,
    /// Jump to the previous hunk, moving to the previous file when needed (`p`).
    PrevHunk,
    /// Scroll the diff pane down by 10 lines (`PageDown` / `Ctrl+d`).
    PageDown,
    /// Scroll the diff pane up by 10 lines (`PageUp` / `Ctrl+u`).
    PageUp,
    /// Toggle split versus unified layout (`s`).
    ToggleSplit,
    /// Jump to the top file or top line (`Home` / `g`).
    JumpTop,
    /// Jump to the last file or bottom line (`End` / `G`).
    JumpBottom,
}

/// Map a `crossterm` key event to its default [`DiffInputAction`].
fn default_action(key: KeyEvent) -> Option<DiffInputAction> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => Some(DiffInputAction::Dismiss),
        KeyCode::Char('q') if !ctrl => Some(DiffInputAction::Dismiss),
        KeyCode::Tab | KeyCode::BackTab => Some(DiffInputAction::SwitchPane),
        KeyCode::Enter => Some(DiffInputAction::Confirm),
        KeyCode::Down => Some(DiffInputAction::NavDown),
        KeyCode::Char('j') if !ctrl => Some(DiffInputAction::NavDown),
        KeyCode::Up => Some(DiffInputAction::NavUp),
        KeyCode::Char('k') if !ctrl => Some(DiffInputAction::NavUp),
        KeyCode::Char('n') if !ctrl => Some(DiffInputAction::NextHunk),
        KeyCode::Char('p') if !ctrl => Some(DiffInputAction::PrevHunk),
        KeyCode::PageDown => Some(DiffInputAction::PageDown),
        KeyCode::Char('d') if ctrl => Some(DiffInputAction::PageDown),
        KeyCode::PageUp => Some(DiffInputAction::PageUp),
        KeyCode::Char('u') if ctrl => Some(DiffInputAction::PageUp),
        KeyCode::Char('s') if !ctrl => Some(DiffInputAction::ToggleSplit),
        KeyCode::Home => Some(DiffInputAction::JumpTop),
        KeyCode::Char('g') if !ctrl => Some(DiffInputAction::JumpTop),
        KeyCode::End => Some(DiffInputAction::JumpBottom),
        KeyCode::Char('G') if !ctrl => Some(DiffInputAction::JumpBottom),
        _ => None,
    }
}

/// What the cached lines were rendered for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RenderKey {
    file: usize,
    split: bool,
    pane_width: usize,
}

/// Rendered lines and hunk-bar offsets of the selected file, plus the palette and overlay width
/// last drawn with, so navigation between draws sees the same layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RenderCache {
    key: Option<RenderKey>,
    palette: DiffPalette,
    overlay_width: usize,
    pub(super) lines: Vec<Line<'static>>,
    pub(super) hunks: Vec<usize>,
}

impl RenderCache {
    /// Index of the hunk containing line `scroll`, if any hunks exist.
    pub(super) fn hunk_index(&self, scroll: usize) -> Option<usize> {
        (!self.hunks.is_empty()).then(|| {
            self.hunks
                .partition_point(|&h| h <= scroll)
                .saturating_sub(1)
        })
    }
}

/// Interactive state for the session diff-review overlay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffOverlayState {
    pub(super) files: Vec<FileDiffEntry>,
    pub(super) selected_file: usize,
    pub(super) file_scroll: usize,
    pub(super) hunk_scroll: usize,
    pub(super) focus: DiffPaneFocus,
    closed: bool,
    view_mode: DiffViewMode,
    /// Filled lazily on draw and navigation; keyed by file, palette, layout and pane width.
    render: RefCell<RenderCache>,
}

impl DiffOverlayState {
    /// Create a new diff-review overlay state for `files`.
    #[must_use]
    pub fn new(files: Vec<FileDiffEntry>) -> Self {
        Self {
            files,
            ..Self::default()
        }
    }

    /// Merge a backend diff snapshot into the overlay, keeping the selected file selected when it
    /// survives the re-sort and dropping the render cache so upgraded diffs draw immediately.
    pub fn merge_backend_diff(&mut self, update: BackendDiffUpdate) {
        let selected_path = self.files.get(self.selected_file).map(|f| f.path.clone());
        merge_backend_diff_entries(&mut self.files, update);
        let last = self.files.len().saturating_sub(1);
        match selected_path.and_then(|p| self.files.iter().position(|f| f.path == p)) {
            Some(index) => self.selected_file = index,
            None => {
                self.selected_file = self.selected_file.min(last);
                self.hunk_scroll = 0;
            }
        }
        self.render.borrow_mut().key = None;
    }

    /// Files summarized in the overlay.
    #[must_use]
    pub fn files(&self) -> &[FileDiffEntry] {
        &self.files
    }

    /// Index of the currently selected file.
    #[must_use]
    pub fn selected_file(&self) -> usize {
        self.selected_file
    }

    /// Currently active pane focus.
    #[must_use]
    pub fn focus(&self) -> DiffPaneFocus {
        self.focus
    }

    /// Vertical scroll offset (in lines) of the hunk viewer.
    #[must_use]
    pub fn hunk_scroll(&self) -> usize {
        self.hunk_scroll
    }

    /// Whether the user has dismissed the overlay.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The requested diff layout.
    #[must_use]
    pub fn view_mode(&self) -> DiffViewMode {
        self.view_mode
    }

    /// Whether the diff renders side by side in an overlay `overlay_width` columns wide.
    #[must_use]
    pub fn effective_is_split(&self, overlay_width: usize) -> bool {
        wants_split(self.view_mode, overlay_width)
    }

    /// Flip between split and unified relative to the layout last drawn, keeping the current hunk
    /// in view.
    pub fn toggle_view_mode(&mut self) {
        let width = self.render.borrow().overlay_width;
        let hunk = self.current_hunk_index();
        self.view_mode = if self.effective_is_split(width) {
            DiffViewMode::Unified
        } else {
            DiffViewMode::Split
        };
        let scroll = {
            let cache = self.layout_cache(None, None);
            hunk.and_then(|h| cache.hunks.get(h).copied())
                .unwrap_or(self.hunk_scroll)
                .min(cache.lines.len().saturating_sub(1))
        };
        self.hunk_scroll = scroll;
    }

    /// Line indices (0-based) of the hunk bars in the currently selected file.
    #[must_use]
    pub fn hunk_offsets(&self) -> Vec<usize> {
        self.layout_cache(None, None).hunks.clone()
    }

    /// Total rendered lines in the currently selected file's hunk view.
    #[must_use]
    pub fn current_line_count(&self) -> usize {
        self.layout_cache(None, None).lines.len()
    }

    /// Zero-based index of the active hunk based on `hunk_scroll`, if any hunks exist.
    #[must_use]
    pub fn current_hunk_index(&self) -> Option<usize> {
        self.layout_cache(None, None).hunk_index(self.hunk_scroll)
    }

    /// Total additions and deletions across all files in the overlay.
    #[must_use]
    pub fn totals(&self) -> (usize, usize) {
        self.files.iter().fold((0usize, 0usize), |(a, d), f| {
            (a + f.additions, d + f.deletions)
        })
    }

    /// Handle a keyboard event using the default bindings, updating selection/scroll/focus state.
    pub fn handle_key(&mut self, key: KeyEvent) -> DiffOverlayAction {
        let Some(action) = default_action(key) else {
            return DiffOverlayAction::Ignored;
        };
        self.apply_action(action)
    }

    /// Apply a neutral [`DiffInputAction`], updating selection, scroll, focus, or view mode.
    pub fn apply_action(&mut self, action: DiffInputAction) -> DiffOverlayAction {
        match action {
            DiffInputAction::Dismiss => {
                self.closed = true;
                return DiffOverlayAction::Close;
            }
            DiffInputAction::SwitchPane => {
                self.focus = match self.focus {
                    DiffPaneFocus::FileList => DiffPaneFocus::HunkView,
                    DiffPaneFocus::HunkView => DiffPaneFocus::FileList,
                };
            }
            DiffInputAction::Confirm => {
                if self.focus != DiffPaneFocus::FileList || self.files.is_empty() {
                    return DiffOverlayAction::Ignored;
                }
                self.focus = DiffPaneFocus::HunkView;
            }
            DiffInputAction::NavDown => match self.focus {
                DiffPaneFocus::FileList => self.select_next_file(),
                DiffPaneFocus::HunkView => self.scroll_hunk_down(1),
            },
            DiffInputAction::NavUp => match self.focus {
                DiffPaneFocus::FileList => self.select_prev_file(),
                DiffPaneFocus::HunkView => self.scroll_hunk_up(1),
            },
            DiffInputAction::NextHunk => self.next_hunk(),
            DiffInputAction::PrevHunk => self.prev_hunk(),
            DiffInputAction::PageDown => self.scroll_hunk_down(10),
            DiffInputAction::PageUp => self.scroll_hunk_up(10),
            DiffInputAction::ToggleSplit => self.toggle_view_mode(),
            DiffInputAction::JumpTop => match self.focus {
                DiffPaneFocus::FileList => self.select_file(0),
                DiffPaneFocus::HunkView => self.hunk_scroll = 0,
            },
            DiffInputAction::JumpBottom => match self.focus {
                DiffPaneFocus::FileList => {
                    if !self.files.is_empty() {
                        self.select_file(self.files.len() - 1);
                    }
                }
                DiffPaneFocus::HunkView => {
                    self.hunk_scroll = self.current_line_count().saturating_sub(1);
                }
            },
        }
        DiffOverlayAction::Handled
    }

    /// Select file at `index` (clamped), resetting hunk scroll.
    pub fn select_file(&mut self, index: usize) {
        let clamped = index.min(self.files.len().saturating_sub(1));
        if clamped != self.selected_file || self.files.is_empty() {
            self.selected_file = clamped;
            self.hunk_scroll = 0;
        }
        if self.files.is_empty() {
            self.file_scroll = 0;
        }
    }

    /// Move selection to the next file (clamped to the last file).
    pub fn select_next_file(&mut self) {
        if !self.files.is_empty() && self.selected_file + 1 < self.files.len() {
            self.select_file(self.selected_file + 1);
        }
    }

    /// Move selection to the previous file (clamped to index 0).
    pub fn select_prev_file(&mut self) {
        if self.selected_file > 0 {
            self.select_file(self.selected_file - 1);
        }
    }

    /// Scroll the hunk viewer down by `lines`.
    pub fn scroll_hunk_down(&mut self, lines: usize) {
        let max_scroll = self.current_line_count().saturating_sub(1);
        self.hunk_scroll = self.hunk_scroll.saturating_add(lines).min(max_scroll);
    }

    /// Scroll the hunk viewer up by `lines`.
    pub fn scroll_hunk_up(&mut self, lines: usize) {
        self.hunk_scroll = self.hunk_scroll.saturating_sub(lines);
    }

    /// Jump to the next hunk in the current file, or advance to the next file's first hunk if
    /// already at or past the current file's last hunk.
    pub fn next_hunk(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let next = self
            .hunk_offsets()
            .into_iter()
            .find(|&line_idx| line_idx > self.hunk_scroll);
        if let Some(next_line) = next {
            self.hunk_scroll = next_line;
            return;
        }
        if self.selected_file + 1 < self.files.len() {
            self.select_file(self.selected_file + 1);
            if let Some(&first_hunk) = self.hunk_offsets().first() {
                self.hunk_scroll = first_hunk;
            }
        }
    }

    /// Jump to the previous hunk in the current file, or move to the previous file's last hunk if
    /// already at or before the current file's first hunk.
    pub fn prev_hunk(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let prev = self
            .hunk_offsets()
            .into_iter()
            .rev()
            .find(|&line_idx| line_idx < self.hunk_scroll);
        if let Some(prev_line) = prev {
            self.hunk_scroll = prev_line;
            return;
        }
        if self.selected_file > 0 {
            self.select_file(self.selected_file - 1);
            if let Some(&last_hunk) = self.hunk_offsets().last() {
                self.hunk_scroll = last_hunk;
            }
        }
    }

    /// The selected file's rendered lines, re-rendered when the file, palette, layout or pane
    /// width changed. `palette`/`overlay_width` record a new draw; `None` reuses the last one.
    pub(super) fn layout_cache(
        &self,
        palette: Option<&DiffPalette>,
        overlay_width: Option<usize>,
    ) -> Ref<'_, RenderCache> {
        {
            let mut cache = self.render.borrow_mut();
            let mut stale = false;
            if let Some(p) = palette
                && *p != cache.palette
            {
                cache.palette = p.clone();
                stale = true;
            }
            if let Some(w) = overlay_width {
                cache.overlay_width = w;
            }
            let split = self.effective_is_split(cache.overlay_width);
            let pane_width = if cache.overlay_width == 0 {
                0
            } else {
                diff_pane_width(cache.overlay_width)
            };
            let key = RenderKey {
                file: self.selected_file,
                split,
                pane_width,
            };
            if stale || cache.key != Some(key) {
                let (lines, hunks) = self
                    .files
                    .get(self.selected_file)
                    .map(|f| {
                        if split {
                            build_split_lines(f, pane_width, &cache.palette)
                        } else {
                            build_entry_lines(f, &cache.palette, pane_width)
                        }
                    })
                    .unwrap_or_default();
                cache.lines = lines;
                cache.hunks = hunks;
                cache.key = Some(key);
            }
        }
        self.render.borrow()
    }
}
