#![forbid(unsafe_code)]
#![cfg_attr(doctest, doc = include_str!("../README.md"))]
//! Standalone Ratatui split/unified diff overlay, inline intra-line word diffing, and unified
//! patch hunk counters targeting `ratatui-core`.
//!
//! - [`palette`] provides [`DiffPalette`] and [`DiffPaletteKind`] presets using
//!   `ratatui_core::style::Color` with WCAG contrast helpers.
//! - [`inline_diff`] exposes line classifiers, tab expansion, hunk header parsing, contrast-guarded
//!   syntax foreground colors, and Patience-aligned intra-line span diffing.
//! - [`patch_parse`] exposes [`HunkCounter`], [`HunkLine`], unified-diff sniffing (re-exported
//!   from `toshi_patch::unified`), and apply-patch section parsing.
//! - [`diff_overlay`] renders a standalone `ratatui_core::widgets::Widget` with a file-list
//!   sidebar, status/risk badges via `toshi_patch::review`, and unified or responsive side-by-side
//!   diff panes with syntax highlighting via `toshi_markdown`.

pub mod diff_overlay;
pub mod inline_diff;
pub mod palette;
pub mod patch_parse;

pub use self::diff_overlay::{
    BackendDiffUpdate, BackendFileChange, DiffInputAction, DiffOverlayAction, DiffOverlayState,
    DiffOverlayWidget, DiffPaneFocus, DiffViewMode, FileDiffEntry, FileStatus, FileTier,
    MAX_DIFF_LINES, ReviewBadge, ReviewBadgeKind, SPLIT_MIN_WIDTH, merge_backend_diff_entries,
    sort_entries_semantically, split_unified_diff,
};
pub use self::palette::{DiffPalette, DiffPaletteKind, contrast_ratio};
pub use self::patch_parse::{
    DIFF_SNIFF_LINES, HunkCounter, HunkLine, PatchFileOp, PatchOpKind, format_patch_header_summary,
    is_unified_diff, looks_like_unified_diff, parse_patch_ops,
};
