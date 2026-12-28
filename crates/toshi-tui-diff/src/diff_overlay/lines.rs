//! Turning one file's unified diff into sanitized, palette-aware `ratatui_core::text::Line`s:
//! parsed `@@` line-number gutters, enclosing-symbol hunk bars, dual-layer syntax highlighting
//! (syntax foreground guarded to WCAG contrast over the diff tints), and the binary, no-newline,
//! tab-stop, and long-line guards. The `split` module lays the same parsed rows out side by side.

use std::borrow::Cow;
use std::ops::Range;

use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::text::{Line, Span};
use toshi_markdown::code::{highlight_code_line, lang_name_for_path};

use crate::inline_diff::{
    HunkHeader, MAX_INTRALINE_LINE_CHARS, MAX_REPLACE_GROUP_LINES, contrast_guarded_syntax_fg,
    diff_emph_style, expand_tabs_stops, inline_diff_spans_themed, is_binary_content,
    is_hunk_or_file_boundary, parse_hunk_header, push_coalesced,
};
use crate::palette::{DiffPalette, DiffPaletteKind, char_width, from_md_color, line_width};
use crate::patch_parse::{HunkCounter, HunkLine};

pub use super::entry::MAX_DIFF_LINES;
use super::entry::{FileDiffEntry, sanitize_safe_text};

/// Tab stop width used when expanding tabs in diff bodies.
const TAB_WIDTH: usize = 4;

/// What one raw diff line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    /// Git metadata or a `---`/`+++` file header outside any hunk.
    Meta,
    /// An `@@` hunk header.
    Hunk,
    /// An unchanged line inside a hunk.
    Context,
    /// A removed line.
    Del,
    /// An added line.
    Add,
    /// `\ No newline at end of file`.
    NoNewline,
}

/// One parsed diff line with its old/new line numbers.
#[derive(Clone, Debug)]
pub(super) struct DiffRow<'a> {
    pub kind: RowKind,
    pub raw: &'a str,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub header: Option<HunkHeader<'a>>,
}

impl<'a> DiffRow<'a> {
    const fn plain(kind: RowKind, raw: &'a str) -> Self {
        Self {
            kind,
            raw,
            old: None,
            new: None,
            header: None,
        }
    }

    /// The line text without its `+`/`-`/` ` marker for hunk rows; the whole line otherwise.
    pub(super) fn body(&self) -> &'a str {
        match self.kind {
            RowKind::Context | RowKind::Del | RowKind::Add => strip_sign(self.raw),
            _ => self.raw,
        }
    }
}

/// A diff parsed into rows, capped at [`MAX_DIFF_LINES`].
pub(super) struct ParsedDiff<'a> {
    pub rows: Vec<DiffRow<'a>>,
    pub truncated: bool,
    /// Largest line number any hunk header reaches.
    pub max_line_no: usize,
}

/// Parse `diff` into rows, tracking `(old, new)` line counters from each `@@` header. A hunk whose
/// header does not parse ends at the next hunk or file boundary and carries no numbers.
pub(super) fn parse_diff(diff: &str) -> ParsedDiff<'_> {
    let mut rows = Vec::new();
    let mut counter = HunkCounter::default();
    let mut loose = false;
    let mut max_line_no = 0usize;
    let mut truncated = false;
    for raw in diff.lines() {
        if rows.len() >= MAX_DIFF_LINES {
            truncated = true;
            break;
        }
        let counted = counter.counts(raw);
        let in_hunk = counted || (loose && !is_hunk_or_file_boundary(raw));
        let row = if raw.starts_with('\\') {
            DiffRow::plain(RowKind::NoNewline, raw)
        } else if raw.starts_with("@@") {
            let header = parse_hunk_header(raw);
            loose = header.is_none();
            counter = HunkCounter::default();
            if let Some(h) = &header {
                counter = HunkCounter::new(h.old_start, h.old_count, h.new_start, h.new_count);
                max_line_no = max_line_no
                    .max(h.old_start + h.old_count)
                    .max(h.new_start + h.new_count);
            }
            DiffRow {
                header,
                ..DiffRow::plain(RowKind::Hunk, raw)
            }
        } else if in_hunk {
            let line = HunkLine::of(raw);
            let (old, new) = if counted {
                counter.take(line)
            } else {
                (None, None)
            };
            let kind = match line {
                HunkLine::Add => RowKind::Add,
                HunkLine::Del => RowKind::Del,
                HunkLine::Context => RowKind::Context,
            };
            DiffRow {
                old,
                new,
                ..DiffRow::plain(kind, raw)
            }
        } else {
            (loose, counter) = (false, HunkCounter::default());
            DiffRow::plain(RowKind::Meta, raw)
        };
        rows.push(row);
    }
    ParsedDiff {
        rows,
        truncated,
        max_line_no,
    }
}

/// Everything after the first character (the `+`/`-`/` ` marker).
fn strip_sign(raw: &str) -> &str {
    raw.char_indices().nth(1).map_or("", |(i, _)| &raw[i..])
}

/// Sanitize, expand tabs to 4-column stops and bound a body to [`MAX_INTRALINE_LINE_CHARS`]
/// characters (with a trailing `…`) so a minified line never stalls highlighting. Returns the text
/// and whether it was cut.
pub(super) fn prepare_body(raw_body: &str) -> (String, bool) {
    let cut = raw_body
        .char_indices()
        .nth(MAX_INTRALINE_LINE_CHARS * 2)
        .map_or(raw_body.len(), |(i, _)| i);
    let mut truncated = cut < raw_body.len();
    let mut text = sanitize_safe_text(&expand_tabs_stops(&raw_body[..cut], TAB_WIDTH));
    if let Some((i, _)) = text.char_indices().nth(MAX_INTRALINE_LINE_CHARS) {
        text.truncate(i);
        truncated = true;
    }
    if truncated {
        text.push('…');
    }
    (text, truncated)
}

fn prep_for_emphasis(line: &str) -> Option<Cow<'_, str>> {
    let (text, truncated) = prepare_body(strip_sign(line));
    (!truncated).then_some(Cow::Owned(text))
}

/// Intra-line emphasis for a removed/added block: per row (removed rows first), the character
/// ranges of its prepared body to emphasize. Rows get no ranges when the block is one-sided, too
/// large, too dissimilar, or a body does not round-trip.
pub(super) fn block_emphasis(
    dels: &[DiffRow<'_>],
    adds: &[DiffRow<'_>],
    palette: &DiffPalette,
) -> Vec<Vec<Range<usize>>> {
    let none = || vec![Vec::new(); dels.len() + adds.len()];
    if dels.is_empty() || adds.is_empty() {
        return none();
    }
    let del_raw: Vec<&str> = dels.iter().map(|r| r.raw).collect();
    let add_raw: Vec<&str> = adds.iter().map(|r| r.raw).collect();
    let Some(rendered) = inline_diff_spans_themed(
        &del_raw,
        &add_raw,
        Some(MAX_REPLACE_GROUP_LINES),
        palette,
        prep_for_emphasis,
    ) else {
        return none();
    };
    let mut out = Vec::with_capacity(rendered.len());
    for (i, (spans, row)) in rendered.iter().zip(dels.iter().chain(adds)).enumerate() {
        let hot = diff_emph_style(palette, i >= dels.len());
        let (mut pos, mut ranges, mut text) = (0usize, Vec::new(), String::new());
        for sp in spans {
            let len = sp.content.chars().count();
            if sp.style == hot && len > 0 {
                ranges.push(pos.saturating_sub(1)..pos + len - 1);
            }
            text.push_str(sp.content.as_ref());
            pos += len;
        }
        if strip_sign(&text) != prepare_body(row.body()).0 {
            return none();
        }
        out.push(ranges);
    }
    out
}

/// Number of decimal digits in `n` (at least 1).
pub(super) fn digits(n: usize) -> usize {
    n.checked_ilog10().map_or(1, |d| d as usize + 1)
}

/// Apply an optional background color, leaving `bg: None` untouched for ANSI-16 palettes.
fn with_opt_bg(style: Style, bg: Option<Color>) -> Style {
    match bg {
        Some(color) => style.bg(color),
        None => style,
    }
}

/// Shared row styling for one file: palette, highlighter language and gutter number width.
pub(super) struct Painter<'p> {
    pub palette: &'p DiffPalette,
    pub lang: &'static str,
    pub num_w: usize,
}

impl Painter<'_> {
    /// `fg` guarded to read on `bg` (unchanged on `ansi16`).
    fn guard(&self, fg: Color, bg: Color) -> Color {
        contrast_guarded_syntax_fg(fg, self.palette, Some(bg))
    }

    /// Background color for plain/gutter cells (`None` on `ansi16` so no background is emitted).
    fn base_opt_bg(&self) -> Option<Color> {
        (!self.palette.is_ansi16()).then_some(self.palette.bg)
    }

    /// Full-row tint for `kind`: the add/remove tint, or `None` (never on `ansi16`).
    pub(super) fn line_bg(&self, kind: RowKind) -> Option<Color> {
        match kind {
            RowKind::Add => self.palette.diff_add_bg,
            RowKind::Del => self.palette.diff_del_bg,
            _ => None,
        }
    }

    /// Padding style behind a row of `kind`.
    pub(super) fn fill(&self, kind: RowKind) -> Style {
        with_opt_bg(
            Style::new(),
            self.line_bg(kind).or_else(|| self.base_opt_bg()),
        )
    }

    fn muted(&self) -> Style {
        with_opt_bg(
            Style::new().fg(self.guard(self.palette.muted, self.palette.bg)),
            self.base_opt_bg(),
        )
    }

    fn num(&self, n: Option<usize>) -> String {
        let w = self.num_w;
        n.map_or_else(|| " ".repeat(w), |n| format!("{n:>w$}"))
    }

    /// Dimmed `old new │` gutter; a side without a number is blank.
    pub(super) fn gutter2(&self, old: Option<usize>, new: Option<usize>) -> Span<'static> {
        Span::styled(
            format!("{} {} │", self.num(old), self.num(new)),
            self.muted(),
        )
    }

    /// Dimmed single-number `n │` gutter.
    pub(super) fn gutter1(&self, n: Option<usize>) -> Span<'static> {
        Span::styled(format!("{} │", self.num(n)), self.muted())
    }

    /// The colored ` + `/` - ` marker (blank for context) on the row tint.
    pub(super) fn sign(&self, kind: RowKind) -> Span<'static> {
        let opt_bg = self.line_bg(kind).or_else(|| self.base_opt_bg());
        let bg = opt_bg.unwrap_or(self.palette.bg);
        match kind {
            RowKind::Add => Span::styled(
                " + ",
                with_opt_bg(
                    Style::new()
                        .fg(self.guard(self.palette.diff_add, bg))
                        .add_modifier(Modifier::BOLD),
                    opt_bg,
                ),
            ),
            RowKind::Del => Span::styled(
                " - ",
                with_opt_bg(
                    Style::new()
                        .fg(self.guard(self.palette.diff_del, bg))
                        .add_modifier(Modifier::BOLD),
                    opt_bg,
                ),
            ),
            _ => Span::styled("   ", with_opt_bg(Style::new(), opt_bg)),
        }
    }

    /// Dual-layer body: syntax foreground per token, guarded against the row tint or the emphasis
    /// background; emphasized ranges are bold on the emphasis tint, or reverse video on `ansi16`.
    pub(super) fn body_spans(
        &self,
        text: &str,
        kind: RowKind,
        emph: &[Range<usize>],
    ) -> Vec<Span<'static>> {
        let p = self.palette;
        let is_add = kind == RowKind::Add;
        let base_opt_bg = self.line_bg(kind).or_else(|| self.base_opt_bg());
        let base_bg = base_opt_bg.unwrap_or(p.bg);
        let emph_bg = match kind {
            RowKind::Add => p.diff_add_emph_bg,
            RowKind::Del => p.diff_del_emph_bg,
            _ => None,
        };
        let mut out = Vec::new();
        let mut idx = 0usize;
        let mut buf = [0u8; 4];
        for tok in highlight_code_line(text, self.lang) {
            let fg = from_md_color(tok.style.fg);
            let mut plain = with_opt_bg(Style::new().fg(self.guard(fg, base_bg)), base_opt_bg);
            if tok.style.italic {
                plain = plain.add_modifier(Modifier::ITALIC);
            }
            let hot = match emph_bg {
                Some(bg) => Style::new()
                    .fg(self.guard(fg, bg))
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
                None => diff_emph_style(p, is_add),
            };
            for c in tok.text.chars() {
                let on = matches!(kind, RowKind::Add | RowKind::Del)
                    && emph.iter().any(|r| r.contains(&idx));
                push_coalesced(
                    &mut out,
                    c.encode_utf8(&mut buf),
                    if on { hot } else { plain },
                );
                idx += 1;
            }
        }
        out
    }

    /// One unified row: `old new │ ± body`, padded in its tint to `width` (0 = no padding).
    pub(super) fn unified_row(
        &self,
        row: &DiffRow<'_>,
        emph: &[Range<usize>],
        width: usize,
    ) -> Line<'static> {
        let (text, _) = prepare_body(row.body());
        let mut spans = vec![self.gutter2(row.old, row.new), self.sign(row.kind)];
        spans.extend(self.body_spans(&text, row.kind, emph));
        Line::from(fit(spans, width, self.fill(row.kind), false))
    }

    /// Enclosing-symbol hunk bar `─── ⋮ <context> ───`, or `─── @@ -a,b +c,d @@ ───`.
    pub(super) fn hunk_bar(&self, row: &DiffRow<'_>, width: usize) -> Line<'static> {
        let label = match &row.header {
            Some(HunkHeader {
                context: Some(ctx), ..
            }) => format!("⋮ {}", sanitize_safe_text(ctx)),
            Some(h) => format!(
                "@@ -{},{} +{},{} @@",
                h.old_start, h.old_count, h.new_start, h.new_count
            ),
            None => sanitize_safe_text(row.raw),
        };
        let opt_bg = self.base_opt_bg();
        let bg = opt_bg.unwrap_or(self.palette.bg);
        let rule = self.muted();
        let spans = vec![
            Span::styled("─── ", rule),
            Span::styled(
                label,
                with_opt_bg(
                    Style::new()
                        .fg(self.guard(self.palette.diff_hunk, bg))
                        .add_modifier(Modifier::BOLD),
                    opt_bg,
                ),
            ),
            Span::styled(" ───", rule),
        ];
        let mut line = Line::from(spans);
        let used = line_width(&line);
        if width > used {
            line.spans
                .push(Span::styled("─".repeat(width - used), rule));
        }
        line
    }

    /// Subtle `⏎ no trailing newline` pill (no background on `ansi16`).
    pub(super) fn no_newline_pill(&self) -> Line<'static> {
        let p = self.palette;
        let opt_bg = (!p.is_ansi16()).then_some(p.surface);
        let bg = opt_bg.unwrap_or(p.bg);
        let pill = with_opt_bg(
            Style::new()
                .fg(self.guard(p.muted, bg))
                .add_modifier(Modifier::ITALIC),
            opt_bg,
        );
        Line::from(vec![
            self.gutter2(None, None),
            Span::styled("   ", with_opt_bg(Style::new(), self.base_opt_bg())),
            Span::styled(" ⏎ no trailing newline ", pill),
        ])
    }

    /// A dimmed metadata row (git headers, file headers, notices).
    pub(super) fn meta_row(&self, raw: &str) -> Line<'static> {
        Line::from(vec![Span::styled(prepare_body(raw).0, self.muted())])
    }

    /// Render `rows` (no hunk headers) full-width, emphasizing paired removed/added blocks.
    pub(super) fn push_full_rows(
        &self,
        rows: &[DiffRow<'_>],
        width: usize,
        out: &mut Vec<Line<'static>>,
    ) {
        let mut i = 0;
        while i < rows.len() {
            match rows[i].kind {
                RowKind::Del | RowKind::Add => {
                    let (mid, end) = change_block(rows, i);
                    let emph = block_emphasis(&rows[i..mid], &rows[mid..end], self.palette);
                    for (row, ranges) in rows[i..end].iter().zip(&emph) {
                        out.push(self.unified_row(row, ranges, width));
                    }
                    i = end;
                }
                RowKind::Context => {
                    out.push(self.unified_row(&rows[i], &[], width));
                    i += 1;
                }
                RowKind::NoNewline => {
                    out.push(self.no_newline_pill());
                    i += 1;
                }
                RowKind::Meta | RowKind::Hunk => {
                    out.push(self.meta_row(rows[i].raw));
                    i += 1;
                }
            }
        }
    }
}

/// From `start`, the end of its run of removed rows and then of the following added rows.
pub(super) fn change_block(rows: &[DiffRow<'_>], start: usize) -> (usize, usize) {
    let run = |from: usize, kind: RowKind| {
        rows[from..]
            .iter()
            .position(|r| r.kind != kind)
            .map_or(rows.len(), |n| from + n)
    };
    let mid = run(start, RowKind::Del);
    (mid, run(mid, RowKind::Add))
}

/// Truncate (when `clip`) and pad `spans` to exactly `width` columns with `fill`; `width == 0`
/// leaves them untouched.
pub(super) fn fit(
    spans: Vec<Span<'static>>,
    width: usize,
    fill: Style,
    clip: bool,
) -> Vec<Span<'static>> {
    if width == 0 {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len() + 1);
    let mut used = 0usize;
    'outer: for sp in spans {
        let w: usize = sp.content.chars().map(char_width).sum();
        if !clip || used + w <= width {
            used += w;
            out.push(sp);
            continue;
        }
        let mut kept = String::new();
        for c in sp.content.chars() {
            let cw = char_width(c);
            if used + cw > width {
                out.push(Span::styled(kept, sp.style));
                break 'outer;
            }
            kept.push(c);
            used += cw;
        }
        out.push(Span::styled(kept, sp.style));
    }
    if used < width {
        out.push(Span::styled(" ".repeat(width - used), fill));
    }
    out
}

/// Git's binary markers or NUL bytes in the diff or new-file content.
fn is_binary_entry(entry: &FileDiffEntry) -> bool {
    entry.diff.lines().any(|l| {
        (l.starts_with("Binary files ") && l.ends_with(" differ")) || l == "GIT binary patch"
    }) || is_binary_content(entry.diff.as_bytes())
        || entry
            .new_file_content
            .as_deref()
            .is_some_and(|c| is_binary_content(c.as_bytes()))
}

pub(super) fn truncation_banner(palette: &DiffPalette) -> Line<'static> {
    let opt_bg = (!palette.is_ansi16()).then_some(palette.bg);
    let st = with_opt_bg(
        Style::new()
            .fg(contrast_guarded_syntax_fg(
                palette.muted,
                palette,
                Some(palette.bg),
            ))
            .add_modifier(Modifier::ITALIC),
        opt_bg,
    );
    Line::from(vec![Span::styled(
        format!("… diff truncated at {MAX_DIFF_LINES} lines …"),
        st,
    )])
}

/// Lines for an entry that has no diff layout: a binary banner or a clean line-numbered view of a
/// new file. `None` for an entry that renders as a diff (unified or split).
pub(super) fn special_entry_lines(
    entry: &FileDiffEntry,
    palette: &DiffPalette,
) -> Option<(Vec<Line<'static>>, Vec<usize>)> {
    let lang = lang_name_for_path(&entry.path);
    if is_binary_entry(entry) {
        let opt_bg = (!palette.is_ansi16()).then_some(palette.bg);
        let warn = with_opt_bg(
            Style::new().fg(contrast_guarded_syntax_fg(
                palette.warning,
                palette,
                Some(palette.bg),
            )),
            opt_bg,
        );
        let muted = with_opt_bg(
            Style::new().fg(contrast_guarded_syntax_fg(
                palette.muted,
                palette,
                Some(palette.bg),
            )),
            opt_bg,
        );
        let banner = Line::from(vec![
            Span::styled("▣ Binary file", warn.add_modifier(Modifier::BOLD)),
            Span::styled(" · contents not shown", muted),
        ]);
        return Some((vec![banner], Vec::new()));
    }
    if entry.is_new_file
        && let Some(content) = &entry.new_file_content
    {
        return Some(new_file_lines(content, palette, lang));
    }
    None
}

/// Render one file for the overlay in the unified layout: a binary banner, a clean line-numbered
/// view of a new file, or the diff padded to `width` diff-pane columns.
#[must_use]
pub fn build_entry_lines(
    entry: &FileDiffEntry,
    palette: &DiffPalette,
    width: usize,
) -> (Vec<Line<'static>>, Vec<usize>) {
    special_entry_lines(entry, palette).unwrap_or_else(|| {
        build_diff_lines(&entry.diff, palette, lang_name_for_path(&entry.path), width)
    })
}

/// Unified layout of `diff`: gutters, hunk bars and highlighted bodies in `lang`, plus the line
/// indices of every hunk bar.
#[must_use]
pub fn build_diff_lines(
    diff: &str,
    palette: &DiffPalette,
    lang: &'static str,
    width: usize,
) -> (Vec<Line<'static>>, Vec<usize>) {
    let parsed = parse_diff(diff);
    let painter = Painter {
        palette,
        lang,
        num_w: digits(parsed.max_line_no).max(2),
    };
    let rows = &parsed.rows;
    let mut out = Vec::with_capacity(rows.len() + 1);
    let mut hunks = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind == RowKind::Hunk {
            hunks.push(out.len());
            out.push(painter.hunk_bar(&rows[i], width));
            i += 1;
            continue;
        }
        let end = rows[i..]
            .iter()
            .position(|r| r.kind == RowKind::Hunk)
            .map_or(rows.len(), |n| i + n);
        painter.push_full_rows(&rows[i..end], width, &mut out);
        i = end;
    }
    if parsed.truncated {
        out.push(truncation_banner(palette));
    }
    (out, hunks)
}

/// A new file shown as clean, syntax-highlighted, line-numbered code (`1 │ ...`).
fn new_file_lines(
    content: &str,
    palette: &DiffPalette,
    lang: &'static str,
) -> (Vec<Line<'static>>, Vec<usize>) {
    let total = content.lines().count();
    let painter = Painter {
        palette,
        lang,
        num_w: digits(total).max(2),
    };
    let mut out = Vec::with_capacity(total.min(MAX_DIFF_LINES) + 1);
    let space_style = if palette.kind == DiffPaletteKind::Ansi16 {
        Style::new()
    } else {
        Style::new().bg(palette.bg)
    };
    for (i, raw) in content.lines().take(MAX_DIFF_LINES).enumerate() {
        let (text, _) = prepare_body(raw);
        let mut spans = vec![painter.gutter1(Some(i + 1)), Span::styled(" ", space_style)];
        spans.extend(painter.body_spans(&text, RowKind::Context, &[]));
        out.push(Line::from(spans));
    }
    if total > MAX_DIFF_LINES {
        out.push(truncation_banner(palette));
    }
    (out, Vec::new())
}
