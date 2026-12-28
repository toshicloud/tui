//! Standalone diff-review overlay (`ratatui_core::widgets::Widget`).
//!
//! Summarizes file diffs with a file-list sidebar and an inline word-highlighted hunk viewer
//! reusing `similar::TextDiff::iter_inline_changes`, keyboard navigation (`j`/`k`, `n`/`p`,
//! `Tab`, `s`, `Esc`/`q`), and terminal sanitization on all untrusted file paths and diff
//! contents via `toshi-text-sanitize`.
//!
//! The overlay is split by concern: `entry` holds [`FileDiffEntry`] and pure diff
//! splitting/sorting/merging, `review` re-exports `toshi_patch::review` classification,
//! `state` holds navigation, view mode, and the rendered-line cache, `widget` draws the
//! chrome and panes onto `ratatui_core::buffer::Buffer`, `lines` turns a unified diff into
//! line-numbered, syntax-highlighted `ratatui_core::text::Line`s, and `split` lays them out
//! side by side (`s` toggles).

mod entry;
mod lines;
mod review;
mod split;
mod state;
mod widget;

#[cfg(test)]
mod tests;

pub use self::entry::{
    DiffOverlayAction, DiffPaneFocus, FileDiffEntry, MAX_DIFF_LINES, merge_backend_diff_entries,
    sort_entries_semantically, split_unified_diff,
};
pub use self::lines::{build_diff_lines, build_entry_lines};
pub use self::review::{
    BackendDiffUpdate, BackendFileChange, FileStatus, FileTier, ReviewBadge, ReviewBadgeKind,
};
pub use self::split::{DiffViewMode, SPLIT_MIN_WIDTH, build_split_lines};
pub use self::state::{DiffInputAction, DiffOverlayState};
pub use self::widget::DiffOverlayWidget;
