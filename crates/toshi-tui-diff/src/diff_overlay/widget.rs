//! The overlay's `Widget`: header and footer chrome, a file-list sidebar with status and risk
//! badges, and the diff pane (unified or split), plus cell-level drawing helpers targeting
//! `ratatui_core::buffer::Buffer` directly.

use std::ops::Range;

use ratatui_core::buffer::{Buffer, Cell, CellDiffOption};
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::text::{Line, Span};
use ratatui_core::widgets::Widget;
use unicode_width::UnicodeWidthChar;

use crate::inline_diff::contrast_guarded_syntax_fg;
use crate::palette::{DiffPalette, contrast_ratio, str_width};

use super::entry::{DiffPaneFocus, FileDiffEntry, sanitize_safe_text};
use super::review::{FileStatus, ReviewBadgeKind};
use super::split::sidebar_width;
use super::state::DiffOverlayState;

const DEFAULT_TITLE: &str = "Diffs";
const DEFAULT_EMPTY_MESSAGE: &str = "No file diffs recorded yet.";

/// Optional extra host text sanitizer layered after `toshi_text_sanitize::sanitize_terminal_text`.
type ExtraSanitizer = Option<fn(&str) -> String>;

/// Standalone `ratatui_core::widgets::Widget` rendering [`DiffOverlayState`] with a file-list
/// sidebar and a unified or split diff pane.
#[derive(Clone, Copy, Debug)]
pub struct DiffOverlayWidget<'a> {
    state: &'a DiffOverlayState,
    palette: Option<&'a DiffPalette>,
    title: &'a str,
    empty_message: &'a str,
    extra_sanitizer: ExtraSanitizer,
}

impl<'a> DiffOverlayWidget<'a> {
    /// Wrap a [`DiffOverlayState`] for rendering into a `ratatui_core::buffer::Buffer`.
    #[must_use]
    pub const fn new(state: &'a DiffOverlayState) -> Self {
        Self {
            state,
            palette: None,
            title: DEFAULT_TITLE,
            empty_message: DEFAULT_EMPTY_MESSAGE,
            extra_sanitizer: None,
        }
    }

    /// Apply a runtime [`DiffPalette`] to the widget chrome and diff colors.
    #[must_use]
    pub const fn palette(mut self, palette: &'a DiffPalette) -> Self {
        self.palette = Some(palette);
        self
    }

    /// Override the header title (defaults to `"Diffs"`).
    #[must_use]
    pub const fn title(mut self, title: &'a str) -> Self {
        self.title = title;
        self
    }

    /// Override the empty-state message shown when there are no files.
    #[must_use]
    pub const fn empty_message(mut self, message: &'a str) -> Self {
        self.empty_message = message;
        self
    }

    /// Install an optional extra sanitizer run on rendered untrusted text after
    /// `toshi_text_sanitize::sanitize_terminal_text`.
    #[must_use]
    pub const fn sanitizer(mut self, sanitizer: fn(&str) -> String) -> Self {
        self.extra_sanitizer = Some(sanitizer);
        self
    }

    fn clean(&self, text: &str) -> String {
        let base = sanitize_safe_text(text);
        match self.extra_sanitizer {
            Some(f) => f(&base),
            None => base,
        }
    }
}

impl DiffOverlayState {
    /// Render the overlay into `buf` at `area` using the default [`DiffPalette`].
    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        self.render_with_palette(area, buf, &DiffPalette::default());
    }

    /// Render the overlay into `buf` at `area` using `palette`.
    pub fn render_with_palette(&self, area: Rect, buf: &mut Buffer, palette: &DiffPalette) {
        DiffOverlayWidget::new(self)
            .palette(palette)
            .render(area, buf);
    }
}

impl Widget for DiffOverlayWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        (&self).render(area, buf);
    }
}

/// The rows of a `len`-row list shown in `height` rows: from the top while `selected` fits, else
/// ending at it.
fn list_window(len: usize, selected: Option<usize>, height: usize) -> Range<usize> {
    if len == 0 || height == 0 {
        return 0..0;
    }
    let selected = selected.unwrap_or(0).min(len.saturating_sub(1));
    let start = (selected + 1).saturating_sub(height);
    start..len.min(start + height)
}

/// `color` guarded to read on `bg`.
fn on(palette: &DiffPalette, color: Color, bg: Color) -> Color {
    contrast_guarded_syntax_fg(color, palette, Some(bg))
}

/// Box title foreground that preserves `border_fg` when it already reads at `>= 3.0:1` on `bg`,
/// falling back to `palette.muted` when an unfocused border token is too faint for title text.
fn box_title_fg(palette: &DiffPalette, border_fg: Color, bg: Color) -> Color {
    if let (Color::Rgb(fr, fg, fb), Color::Rgb(br, bg_, bb)) = (border_fg, bg)
        && contrast_ratio((fr, fg, fb), (br, bg_, bb)) < 3.0
    {
        return palette.muted;
    }
    border_fg
}

/// The `A`/`M`/`D`/`R` status letter and its color.
fn status_badge(palette: &DiffPalette, status: FileStatus) -> (&'static str, Color) {
    match status {
        FileStatus::Added => ("A", palette.diff_add),
        FileStatus::Modified => ("M", palette.warning),
        FileStatus::Deleted => ("D", palette.diff_del),
        FileStatus::Renamed => ("R", palette.warning),
    }
}

/// Risk badge labels: `modified-conditionals`, `deleted-tests`, `⚠ -N lines`, `large-patch`, then
/// `folded`.
pub(super) fn risk_labels(file: &FileDiffEntry) -> Vec<String> {
    let mut out: Vec<String> = file
        .badges
        .iter()
        .map(|b| match b.kind {
            ReviewBadgeKind::ModifiedConditionals => "modified-conditionals".to_owned(),
            ReviewBadgeKind::DeletedTests => "deleted-tests".to_owned(),
            ReviewBadgeKind::HighDeletion => format!("⚠ -{} lines", file.deletions),
            ReviewBadgeKind::LargePatch => "large-patch".to_owned(),
        })
        .collect();
    if file.auto_folded {
        out.push("folded".to_owned());
    }
    out
}

impl Widget for &DiffOverlayWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let clipped = area.intersection(buf.area);
        if clipped.width < 12 || clipped.height < 5 {
            return;
        }
        let default_palette;
        let palette = match self.palette {
            Some(p) => p,
            None => {
                default_palette = DiffPalette::default();
                &default_palette
            }
        };
        let state = self.state;

        // Clear background so underlying content never bleeds through.
        fill_rect_bg(buf, clipped, palette.bg);

        let total_w = usize::from(clipped.width);
        let total_h = usize::from(clipped.height);
        let x0 = usize::from(clipped.x);
        let y0 = usize::from(clipped.y);
        let cache = state.layout_cache(Some(palette), Some(total_w));
        let split = state.effective_is_split(total_w);
        let surface = palette.surface;
        let sanitize = self.extra_sanitizer;

        // Header bar (row 0).
        let (total_add, total_del) = state.totals();
        let file_count = state.files.len();
        let header_left = Line::from(vec![
            Span::styled(
                format!(" {} ", self.clean(self.title)),
                Style::new()
                    .fg(palette.fg)
                    .bg(surface)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    "({file_count} {}) ",
                    if file_count == 1 { "file" } else { "files" }
                ),
                Style::new().fg(palette.muted).bg(surface),
            ),
            Span::styled(
                format!("+{total_add}"),
                Style::new().fg(palette.diff_add).bg(surface),
            ),
            Span::styled(" ", Style::new().bg(surface)),
            Span::styled(
                format!("-{total_del}"),
                Style::new().fg(palette.diff_del).bg(surface),
            ),
        ]);
        put_line(buf, x0, y0, total_w, &header_left, surface, sanitize);

        let line_count = cache.lines.len();
        let shown_line = (state.hunk_scroll + 1).min(line_count.max(1));
        let hunk_info = match cache.hunk_index(state.hunk_scroll) {
            Some(h) => format!(
                "hunk {}/{} · line {shown_line}/{line_count} ",
                h + 1,
                cache.hunks.len()
            ),
            None if line_count > 0 => format!("line {shown_line}/{line_count} "),
            None => String::new(),
        };
        let info_w = str_width(&hunk_info);
        if !hunk_info.is_empty() && info_w + 2 < total_w {
            let info = Line::from(vec![Span::styled(
                hunk_info,
                Style::new().fg(palette.muted).bg(surface),
            )]);
            put_line(
                buf,
                x0 + total_w - info_w,
                y0,
                info_w,
                &info,
                surface,
                sanitize,
            );
        }

        // Footer bar (last row).
        let footer_y = y0 + total_h - 1;
        let focus_hint = match state.focus {
            DiffPaneFocus::FileList => "Files",
            DiffPaneFocus::HunkView => "Diff",
        };
        let footer = Line::from(vec![
            Span::styled(
                format!(" [{focus_hint}] "),
                Style::new()
                    .fg(palette.accent)
                    .bg(surface)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if split { "s unified" } else { "s split" },
                Style::new().fg(palette.accent).bg(surface),
            ),
            Span::styled(
                " · Tab pane · j/k move · n/p hunk · q close",
                Style::new().fg(palette.muted).bg(surface),
            ),
        ]);
        put_line(buf, x0, footer_y, total_w, &footer, surface, sanitize);

        let body_y = y0 + 1;
        let body_h = total_h.saturating_sub(2);
        if body_h < 3 {
            return;
        }

        if state.files.is_empty() {
            draw_box(
                buf,
                x0,
                body_y,
                total_w,
                body_h,
                " Diff Review ",
                palette.border_focus,
                palette,
                sanitize,
            );
            let empty = Line::from(vec![Span::styled(
                self.clean(self.empty_message),
                Style::new().fg(palette.muted),
            )]);
            put_line(
                buf,
                x0 + 2,
                body_y + 1,
                total_w.saturating_sub(4),
                &empty,
                palette.bg,
                sanitize,
            );
            return;
        }

        // Split body horizontally: sidebar (left) + diff pane (right).
        let sidebar_w = sidebar_width(total_w);
        let main_w = total_w.saturating_sub(sidebar_w);
        let main_x = x0 + sidebar_w;
        let border_for = |focus: DiffPaneFocus| {
            if state.focus == focus {
                palette.border_focus
            } else {
                palette.border
            }
        };
        draw_box(
            buf,
            x0,
            body_y,
            sidebar_w,
            body_h,
            " Files ",
            border_for(DiffPaneFocus::FileList),
            palette,
            sanitize,
        );
        let main_title = if split {
            " Diff · split "
        } else {
            " Diff · unified "
        };
        draw_box(
            buf,
            main_x,
            body_y,
            main_w,
            body_h,
            main_title,
            border_for(DiffPaneFocus::HunkView),
            palette,
            sanitize,
        );

        // Sidebar file rows: marker, status letter, path, risk marker and `+N/-M`.
        let inner_h = body_h.saturating_sub(2);
        let sidebar_inner_w = sidebar_w.saturating_sub(2);
        for (row, idx) in
            list_window(state.files.len(), Some(state.selected_file), inner_h).enumerate()
        {
            let Some(file) = state.files.get(idx) else {
                break;
            };
            let is_selected = idx == state.selected_file;
            let row_bg = if is_selected {
                palette.selection_bg
            } else {
                palette.bg
            };
            let (letter, letter_color) = status_badge(palette, file.status);
            let risky = !risk_labels(file).is_empty();
            let prefix = if is_selected { "▸ " } else { "  " };
            let risk = if risky { " ⚠" } else { "" };
            let stat = format!(" +{}/-{}", file.additions, file.deletions);
            let fixed = str_width(prefix) + 2 + str_width(risk) + str_width(&stat);
            let shown_path = fit_left_ellipsis(
                &self.clean(&file.path),
                sidebar_inner_w.saturating_sub(fixed),
            );
            let pad = " ".repeat(sidebar_inner_w.saturating_sub(fixed + str_width(&shown_path)));
            let name_style = if is_selected {
                palette.selected_style()
            } else {
                Style::new().fg(palette.fg).bg(row_bg)
            };
            let marker = if is_selected {
                palette.accent
            } else {
                palette.muted
            };
            let badge_fg = |c: Color| {
                if is_selected && palette.is_ansi16() {
                    palette.selection_fg
                } else {
                    on(palette, c, row_bg)
                }
            };
            let line = Line::from(vec![
                Span::styled(prefix, Style::new().fg(badge_fg(marker)).bg(row_bg)),
                Span::styled(
                    format!("{letter} "),
                    Style::new()
                        .fg(badge_fg(letter_color))
                        .bg(row_bg)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(shown_path, name_style),
                Span::styled(risk, Style::new().fg(badge_fg(palette.warning)).bg(row_bg)),
                Span::styled(pad, Style::new().fg(palette.fg).bg(row_bg)),
                Span::styled(
                    format!(" +{}", file.additions),
                    Style::new().fg(badge_fg(palette.diff_add)).bg(row_bg),
                ),
                Span::styled(
                    format!("/-{}", file.deletions),
                    Style::new().fg(badge_fg(palette.diff_del)).bg(row_bg),
                ),
            ]);
            put_line(
                buf,
                x0 + 1,
                body_y + 1 + row,
                sidebar_inner_w,
                &line,
                row_bg,
                sanitize,
            );
        }

        // Diff pane: a file header row (status, path, risk badges), then the rendered lines.
        let main_inner_w = main_w.saturating_sub(2);
        let mut diff_y = body_y + 1;
        let mut diff_h = inner_h;
        if let Some(file) = state.files.get(state.selected_file)
            && inner_h >= 4
        {
            let header = file_header(palette, file, main_inner_w, self);
            put_line(
                buf,
                main_x + 1,
                diff_y,
                main_inner_w,
                &header,
                palette.bg,
                sanitize,
            );
            diff_y += 1;
            diff_h -= 1;
        }
        let scroll = state.hunk_scroll.min(line_count.saturating_sub(1));
        for (row, line) in cache.lines.iter().skip(scroll).take(diff_h).enumerate() {
            put_line(
                buf,
                main_x + 1,
                diff_y + row,
                main_inner_w,
                line,
                palette.bg,
                sanitize,
            );
        }
    }
}

/// `A path · ⚠ -N · deleted-tests ...`, or `Create(<path>) · +N lines` for a new file.
fn file_header(
    palette: &DiffPalette,
    file: &FileDiffEntry,
    width: usize,
    widget: &DiffOverlayWidget<'_>,
) -> Line<'static> {
    let bg = palette.bg;
    let muted = Style::new().fg(on(palette, palette.muted, bg)).bg(bg);
    let path = widget.clean(&file.path);
    if file.is_new_file {
        let lines = file
            .new_file_content
            .as_deref()
            .map_or(file.additions, |c| c.lines().count());
        let tail = format!(") · +{lines} lines");
        let shown = fit_left_ellipsis(&path, width.saturating_sub(7 + str_width(&tail)));
        return Line::from(vec![
            Span::styled(
                "Create(",
                Style::new()
                    .fg(on(palette, palette.diff_add, bg))
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                shown,
                Style::new()
                    .fg(palette.fg)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(tail, muted),
        ]);
    }
    let (letter, color) = status_badge(palette, file.status);
    let badges = risk_labels(file);
    let badge_text: String = badges.iter().map(|b| format!(" · {b}")).collect();
    let shown = fit_left_ellipsis(&path, width.saturating_sub(2 + str_width(&badge_text)));
    Line::from(vec![
        Span::styled(
            format!("{letter} "),
            Style::new()
                .fg(on(palette, color, bg))
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            shown,
            Style::new()
                .fg(palette.fg)
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            badge_text,
            Style::new().fg(on(palette, palette.warning, bg)).bg(bg),
        ),
    ])
}

fn fit_left_ellipsis(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if str_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let target = max_width - 1;
    let chars: Vec<char> = text.chars().collect();
    let mut kept = Vec::new();
    let mut width = 0usize;
    for &ch in chars.iter().rev() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width + cw > target {
            break;
        }
        width += cw;
        kept.push(ch);
    }
    kept.reverse();
    let mut out = String::with_capacity(kept.len() + 3);
    out.push('…');
    for ch in kept {
        out.push(ch);
    }
    out
}

#[inline]
fn set_cell_skip(cell: &mut Cell, skip: bool) {
    cell.set_diff_option(if skip {
        CellDiffOption::Skip
    } else {
        CellDiffOption::None
    });
}

fn fill_rect_bg(buf: &mut Buffer, area: Rect, bg: Color) {
    let style = Style::new().bg(bg);
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            let cell = &mut buf[(x, y)];
            cell.reset();
            cell.set_symbol(" ");
            cell.set_style(style);
            set_cell_skip(cell, false);
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "a box is drawn from its geometry, style, title and sanitizer"
)]
fn draw_box(
    buf: &mut Buffer,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    title: &str,
    border_fg: Color,
    palette: &DiffPalette,
    sanitize: ExtraSanitizer,
) {
    if width < 2 || height < 2 {
        return;
    }
    let bg = palette.bg;
    let st = Style::new().fg(border_fg).bg(bg);
    let set = |buf: &mut Buffer, cx: usize, cy: usize, sym: &str| {
        if let (Ok(ux), Ok(uy)) = (u16::try_from(cx), u16::try_from(cy))
            && buf.area.contains((ux, uy).into())
        {
            let cell = &mut buf[(ux, uy)];
            cell.set_symbol(sym);
            cell.set_style(st);
            set_cell_skip(cell, false);
        }
    };

    set(buf, x, y, "┌");
    set(buf, x + width - 1, y, "┐");
    set(buf, x, y + height - 1, "└");
    set(buf, x + width - 1, y + height - 1, "┘");

    for cx in (x + 1)..(x + width - 1) {
        set(buf, cx, y, "─");
        set(buf, cx, y + height - 1, "─");
    }
    for cy in (y + 1)..(y + height - 1) {
        set(buf, x, cy, "│");
        set(buf, x + width - 1, cy, "│");
    }

    if width > 4 && !title.is_empty() {
        let title_fg = box_title_fg(palette, border_fg, bg);
        let title_line = Line::from(vec![Span::styled(
            title,
            Style::new()
                .fg(title_fg)
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        )]);
        put_line(buf, x + 1, y, width - 2, &title_line, bg, sanitize);
    }
}

fn put_line(
    buf: &mut Buffer,
    x: usize,
    y: usize,
    max_width: usize,
    line: &Line<'_>,
    fill_bg: Color,
    sanitize: ExtraSanitizer,
) {
    if max_width == 0 {
        return;
    }
    let Ok(uy) = u16::try_from(y) else {
        return;
    };
    if uy < buf.area.y || uy >= buf.area.bottom() {
        return;
    }
    let mut col = x;
    let right = x
        .saturating_add(max_width)
        .min(usize::from(buf.area.right()));

    for span in &line.spans {
        let base = sanitize_safe_text(span.content.as_ref());
        let clean = match sanitize {
            Some(f) => f(&base),
            None => base,
        };
        let style = span.style;
        for ch in clean.chars() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            if cw == 0 {
                continue;
            }
            if col + cw > right {
                break;
            }
            let Ok(ux) = u16::try_from(col) else {
                break;
            };
            if ux < buf.area.x {
                col += cw;
                continue;
            }
            let mut tmp = [0u8; 4];
            let sym = ch.encode_utf8(&mut tmp);
            let cell = &mut buf[(ux, uy)];
            cell.set_symbol(sym);
            cell.set_style(style);
            set_cell_skip(cell, false);
            if cw >= 2 && col + 1 < right {
                let next = &mut buf[(ux + 1, uy)];
                next.set_symbol("");
                next.set_style(style);
                set_cell_skip(next, true);
            }
            col += cw;
        }
        if col >= right {
            break;
        }
    }

    let pad_style = Style::new().bg(fill_bg);
    while col < right {
        if let Ok(ux) = u16::try_from(col)
            && ux >= buf.area.x
        {
            let cell = &mut buf[(ux, uy)];
            if cell.symbol().is_empty() || cell.symbol() == " " {
                cell.set_style(pad_style);
                set_cell_skip(cell, false);
            }
        }
        col += 1;
    }
}
