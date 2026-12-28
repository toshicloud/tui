//! Responsive split (side-by-side) layout for the diff overlay. `Auto` picks split at
//! [`SPLIT_MIN_WIDTH`] columns; pure-addition and pure-deletion hunks stay full-width single
//! columns (no blank half), while mixed hunks align old (left) beside new (right).

use std::ops::Range;

use ratatui_core::style::Style;
use ratatui_core::text::{Line, Span};
use toshi_markdown::code::lang_name_for_path;

use crate::palette::DiffPalette;

use super::entry::FileDiffEntry;
use super::lines::{
    DiffRow, Painter, ParsedDiff, RowKind, block_emphasis, change_block, digits, fit, parse_diff,
    prepare_body, special_entry_lines, truncation_banner,
};

/// How the diff pane lays out a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffViewMode {
    /// Split when the overlay is at least [`SPLIT_MIN_WIDTH`] wide, unified below.
    #[default]
    Auto,
    /// Always one column.
    Unified,
    /// Side by side whenever the diff pane fits two readable columns.
    Split,
}

/// Overlay width, in columns, from which `Auto` mode renders side by side.
pub const SPLIT_MIN_WIDTH: usize = 120;

/// Diff-pane width `Auto` needs for two readable columns.
pub(super) const SPLIT_MIN_PANE_WIDTH: usize = 72;

/// Diff-pane width below which even an explicit `Split` falls back to unified.
pub(super) const SPLIT_FORCED_MIN_PANE_WIDTH: usize = 48;

/// Width of the file-list sidebar for an overlay `total_w` columns wide.
pub(super) fn sidebar_width(total_w: usize) -> usize {
    if total_w >= 56 {
        ((total_w * 32) / 100).clamp(20, 36)
    } else {
        (total_w / 3).max(12).min(total_w.saturating_sub(12))
    }
}

/// Inner width of the diff pane (inside its border) for an overlay `total_w` columns wide.
pub(super) fn diff_pane_width(total_w: usize) -> usize {
    total_w
        .saturating_sub(sidebar_width(total_w))
        .saturating_sub(2)
}

/// Whether `mode` renders side by side in an overlay `overlay_w` columns wide.
pub(super) fn wants_split(mode: DiffViewMode, overlay_w: usize) -> bool {
    let pane = diff_pane_width(overlay_w);
    match mode {
        DiffViewMode::Unified => false,
        DiffViewMode::Split => pane >= SPLIT_FORCED_MIN_PANE_WIDTH,
        DiffViewMode::Auto => overlay_w >= SPLIT_MIN_WIDTH && pane >= SPLIT_MIN_PANE_WIDTH,
    }
}

/// One side of a split row: the row (if any) and its emphasis ranges.
type Side<'r, 'a> = Option<(&'r DiffRow<'a>, &'r [Range<usize>])>;

/// Render one file for the overlay side by side in `width` diff-pane columns: a binary banner or a
/// clean new-file view as in unified mode, otherwise the diff split into old and new columns.
#[must_use]
pub fn build_split_lines(
    entry: &FileDiffEntry,
    width: usize,
    palette: &DiffPalette,
) -> (Vec<Line<'static>>, Vec<usize>) {
    if let Some(special) = special_entry_lines(entry, palette) {
        return special;
    }
    let parsed = parse_diff(&entry.diff);
    let painter = Painter {
        palette,
        lang: lang_name_for_path(&entry.path),
        num_w: digits(parsed.max_line_no).max(2),
    };
    let (mut lines, hunks) = split_rows(&parsed, &painter, width);
    if parsed.truncated {
        lines.push(truncation_banner(palette));
    }
    (lines, hunks)
}

/// Lay `parsed` out side by side in `width` columns. Returns the lines and the indices of every
/// hunk bar, so scrolling and `n`/`p` behave as in unified mode.
fn split_rows(
    parsed: &ParsedDiff<'_>,
    p: &Painter<'_>,
    width: usize,
) -> (Vec<Line<'static>>, Vec<usize>) {
    let rows = &parsed.rows;
    let mut out = Vec::with_capacity(rows.len());
    let mut hunks = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind != RowKind::Hunk {
            out.push(p.meta_row(rows[i].raw));
            i += 1;
            continue;
        }
        hunks.push(out.len());
        out.push(p.hunk_bar(&rows[i], width));
        let start = i + 1;
        let end = rows[start..]
            .iter()
            .position(|r| matches!(r.kind, RowKind::Hunk | RowKind::Meta))
            .map_or(rows.len(), |n| start + n);
        let body = &rows[start..end];
        let has_del = body.iter().any(|r| r.kind == RowKind::Del);
        let has_add = body.iter().any(|r| r.kind == RowKind::Add);
        if has_del && has_add {
            push_split_rows(body, p, width, &mut out);
        } else {
            p.push_full_rows(body, width, &mut out);
        }
        i = end;
    }
    (out, hunks)
}

/// Mixed hunk rows: context on both sides, removed rows left beside added rows right.
fn push_split_rows(
    rows: &[DiffRow<'_>],
    p: &Painter<'_>,
    width: usize,
    out: &mut Vec<Line<'static>>,
) {
    let mut i = 0;
    while i < rows.len() {
        match rows[i].kind {
            RowKind::Context => {
                let row = &rows[i];
                out.push(split_line(p, width, Some((row, &[])), Some((row, &[]))));
                i += 1;
            }
            RowKind::Del | RowKind::Add => {
                let (mid, end) = change_block(rows, i);
                let (dels, adds) = (&rows[i..mid], &rows[mid..end]);
                let emph = block_emphasis(dels, adds, p.palette);
                for k in 0..dels.len().max(adds.len()) {
                    let left = dels.get(k).map(|r| (r, emph[k].as_slice()));
                    let right = adds.get(k).map(|r| (r, emph[dels.len() + k].as_slice()));
                    out.push(split_line(p, width, left, right));
                }
                i = end;
            }
            _ => {
                p.push_full_rows(&rows[i..=i], width, out);
                i += 1;
            }
        }
    }
}

fn split_line(
    p: &Painter<'_>,
    width: usize,
    left: Side<'_, '_>,
    right: Side<'_, '_>,
) -> Line<'static> {
    let left_w = width.saturating_sub(1) / 2;
    let right_w = width.saturating_sub(1 + left_w);
    let mut spans = half(p, left, true, left_w);
    let sep_style = if p.palette.is_ansi16() {
        Style::new().fg(p.palette.border)
    } else {
        Style::new().fg(p.palette.border).bg(p.palette.bg)
    };
    spans.push(Span::styled("│", sep_style));
    spans.extend(half(p, right, false, right_w));
    Line::from(spans)
}

/// One half: `n │ ± body`, clipped and padded to `width`; blank when the side has no row.
fn half(p: &Painter<'_>, side: Side<'_, '_>, is_old: bool, width: usize) -> Vec<Span<'static>> {
    let Some((row, emph)) = side else {
        let blank = if p.palette.is_ansi16() {
            Style::new()
        } else {
            Style::new().bg(p.palette.bg)
        };
        return fit(Vec::new(), width, blank, true);
    };
    let (text, _) = prepare_body(row.body());
    let mut spans = vec![
        p.gutter1(if is_old { row.old } else { row.new }),
        p.sign(row.kind),
    ];
    spans.extend(p.body_spans(&text, row.kind, emph));
    fit(spans, width, p.fill(row.kind), true)
}
