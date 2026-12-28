//! Shared inline word-diff helpers: line classifiers, span coalescing, and the
//! `similar::TextDiff::iter_inline_changes` span builder reused by compact tool-diff renderers
//! and the session diff-review overlay.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::text::Span;
use similar::{Algorithm, ChangeTag, DiffTag, TextDiff};

use crate::palette::{DiffPalette, DiffPaletteKind, char_width, contrast_ratio};

/// Maximum hunk lines eligible for intra-line word diffing via `similar`.
pub const MAX_INLINE_DIFF_HUNK_LINES: usize = 500;

/// Maximum characters per line eligible for intra-line word diffing via `similar`.
pub const MAX_INLINE_DIFF_LINE_CHARS: usize = 1_000;

/// Maximum lines per side of a paired replace group eligible for themed intra-line diffing.
pub const MAX_REPLACE_GROUP_LINES: usize = 64;

/// Maximum characters per prepared line (after tab expansion) for themed intra-line diffing.
pub const MAX_INTRALINE_LINE_CHARS: usize = 512;

/// Wall-clock budget, in milliseconds, for one line diff plus its inline refinement.
pub const INLINE_DIFF_DEADLINE_MS: u64 = 20;

/// Maximum dissimilarity (`1 - similarity`) of a replace group before intra-line emphasis is skipped.
pub const MAX_INLINE_LINE_DISTANCE: f32 = 0.6;

/// Maximum emphasized segments on one line before it collapses to a plain line tint.
pub const MAX_INLINE_ALTERNATIONS: usize = 4;

/// Replace each tab with four spaces so cell widths match what the terminal paints.
#[must_use]
pub fn expand_tabs(text: &str) -> Cow<'_, str> {
    if text.contains('\t') {
        Cow::Owned(text.replace('\t', "    "))
    } else {
        Cow::Borrowed(text)
    }
}

/// Replace each tab with spaces up to the next `tab_width`-column stop (zero is treated as 1) so
/// columns line up with what the terminal paints.
#[must_use]
pub fn expand_tabs_stops(text: &str, tab_width: usize) -> Cow<'_, str> {
    if !text.contains('\t') {
        return Cow::Borrowed(text);
    }
    let width = tab_width.max(1);
    let mut out = String::with_capacity(text.len() + width);
    let mut col = 0usize;
    for c in text.chars() {
        if c == '\t' {
            let pad = width - col % width;
            out.extend(std::iter::repeat_n(' ', pad));
            col += pad;
        } else {
            out.push(c);
            col += char_width(c);
        }
    }
    Cow::Owned(out)
}

/// Git's binary heuristic: a NUL byte within the first 8,000 bytes.
#[must_use]
pub fn is_binary_content(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|&b| b == 0)
}

/// Parsed `@@ -old_start[,old_count] +new_start[,new_count] @@[ context]` hunk header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkHeader<'a> {
    /// Starting line number on the old side.
    pub old_start: usize,
    /// Number of lines on the old side (omitted count defaults to 1).
    pub old_count: usize,
    /// Starting line number on the new side.
    pub new_start: usize,
    /// Number of lines on the new side (omitted count defaults to 1).
    pub new_count: usize,
    /// Enclosing-context text after the closing `@@`, trimmed; `None` when empty.
    pub context: Option<&'a str>,
}

/// Parse a unified-diff hunk header; an omitted count defaults to 1.
#[must_use]
pub fn parse_hunk_header(line: &str) -> Option<HunkHeader<'_>> {
    fn range(s: &str) -> Option<(usize, usize)> {
        match s.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    }
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, tail) = rest.split_once(" @@")?;
    if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
        return None;
    }
    let (old_start, old_count) = range(old)?;
    let (new_start, new_count) = range(new)?;
    let context = Some(tail.trim()).filter(|c| !c.is_empty());
    Some(HunkHeader {
        old_start,
        old_count,
        new_start,
        new_count,
        context,
    })
}

/// Palette-calibrated syntax foreground for an ANSI color emitted by
/// `toshi_markdown::code::highlight_code_line` (`Magenta` keyword, `Green` string, `DarkGray`
/// comment, `Yellow` number, `Cyan` symbol, `Reset` plain), guarded so it reads against `bg` (or
/// `palette.bg`): WCAG 4.5:1, or 7:1 on [`DiffPaletteKind::HighContrast`]. A failing color falls
/// back to `palette.fg`, then to black or white. [`DiffPaletteKind::Ansi16`] keeps `ansi_fg`
/// unchanged so the terminal's own palette applies.
#[must_use]
pub fn contrast_guarded_syntax_fg(
    ansi_fg: Color,
    palette: &DiffPalette,
    bg: Option<Color>,
) -> Color {
    if palette.kind == DiffPaletteKind::Ansi16 {
        return ansi_fg;
    }
    let light = palette.kind == DiffPaletteKind::Light;
    let pick = |dark: (u8, u8, u8), lt: (u8, u8, u8)| {
        let (r, g, b) = if light { lt } else { dark };
        Color::Rgb(r, g, b)
    };
    let candidate = match ansi_fg {
        Color::Magenta => pick((0xcb, 0xa6, 0xf7), (0x88, 0x39, 0xef)),
        Color::Green => pick((0xa6, 0xe3, 0xa1), (0x1b, 0x7f, 0x37)),
        Color::DarkGray => pick((0x93, 0x99, 0xb2), (0x5c, 0x5f, 0x77)),
        Color::Yellow => pick((0xfa, 0xb3, 0x87), (0xb3, 0x59, 0x00)),
        Color::Cyan => pick((0x89, 0xdc, 0xeb), (0x04, 0x78, 0x8c)),
        Color::Reset => palette.fg,
        other => other,
    };
    let Color::Rgb(br, bg_, bb) = bg.unwrap_or(palette.bg) else {
        return candidate;
    };
    let min = if palette.kind == DiffPaletteKind::HighContrast {
        7.0
    } else {
        4.5
    };
    let reads = |c: Color| match c {
        Color::Rgb(r, g, b) => contrast_ratio((r, g, b), (br, bg_, bb)) >= min,
        _ => true,
    };
    if reads(candidate) {
        candidate
    } else if reads(palette.fg) {
        palette.fg
    } else if contrast_ratio((0, 0, 0), (br, bg_, bb))
        >= contrast_ratio((255, 255, 255), (br, bg_, bb))
    {
        Color::Rgb(0, 0, 0)
    } else {
        Color::Rgb(255, 255, 255)
    }
}

/// Style for a whole added or removed line: neutral text on the line tint when the palette has
/// one, else (`ansi16`) the diff color with no background.
#[must_use]
pub fn diff_line_style(palette: &DiffPalette, is_add: bool) -> Style {
    let (fg, bg) = if is_add {
        (palette.diff_add, palette.diff_add_bg)
    } else {
        (palette.diff_del, palette.diff_del_bg)
    };
    match bg {
        Some(c) => Style::new().fg(palette.fg).bg(c),
        None => Style::new().fg(fg),
    }
}

/// Style for changed tokens inside a line. With an emphasis background it is bold on that
/// background, using `palette.fg`, or black or white when that fails WCAG 4.5:1; without one
/// (`ansi16`) it is reverse video with no background.
#[must_use]
pub fn diff_emph_style(palette: &DiffPalette, is_add: bool) -> Style {
    let (fg, emph_bg) = if is_add {
        (palette.diff_add, palette.diff_add_emph_bg)
    } else {
        (palette.diff_del, palette.diff_del_emph_bg)
    };
    let Some(bg) = emph_bg else {
        return Style::new().fg(fg).add_modifier(Modifier::REVERSED);
    };
    Style::new()
        .fg(readable_on(palette.fg, bg))
        .bg(bg)
        .add_modifier(Modifier::BOLD)
}

/// `fg` when it reads on `bg` at WCAG 4.5:1, else whichever of black and white reads better.
fn readable_on(fg: Color, bg: Color) -> Color {
    let Color::Rgb(br, bg_, bb) = bg else {
        return fg;
    };
    let ratio = |c: (u8, u8, u8)| contrast_ratio(c, (br, bg_, bb));
    match fg {
        Color::Rgb(r, g, b) if ratio((r, g, b)) >= 4.5 => fg,
        _ if ratio((0, 0, 0)) >= ratio((255, 255, 255)) => Color::Rgb(0, 0, 0),
        _ => Color::Rgb(255, 255, 255),
    }
}

/// A removed line in a unified diff, excluding the `---` file header.
#[must_use]
pub fn is_diff_deletion(line: &str) -> bool {
    line.starts_with('-') && !line.starts_with("---")
}

/// An added line in a unified diff, excluding the `+++` file header.
#[must_use]
pub fn is_diff_addition(line: &str) -> bool {
    line.starts_with('+') && !line.starts_with("+++")
}

/// A hunk header (`@@`), git metadata line, or `---`/`+++` file header.
#[must_use]
pub fn is_hunk_or_file_boundary(line: &str) -> bool {
    line.starts_with("@@")
        || line.starts_with("diff ")
        || line.starts_with("index ")
        || line.starts_with("--- ")
        || line.starts_with("+++ ")
}

/// Push a styled span into `out`, coalescing adjacent spans sharing the same [`Style`].
pub fn push_coalesced(out: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.style == style
    {
        last.content.to_mut().push_str(text);
    } else {
        out.push(Span::styled(text.to_owned(), style));
    }
}

/// Prepare each line with `prep`, expand tabs, and join them newline-terminated. `None` when
/// `prep` rejects a line or a prepared line exceeds `max_chars`.
fn join_prepared<F>(lines: &[&str], prep: &F, max_chars: Option<usize>) -> Option<String>
where
    F: for<'a> Fn(&'a str) -> Option<Cow<'a, str>>,
{
    let mut text = String::new();
    for line in lines {
        let prepared = prep(line)?;
        let expanded = expand_tabs(&prepared);
        if max_chars.is_some_and(|max| expanded.chars().count() > max) {
            return None;
        }
        text.push_str(&expanded);
        text.push('\n');
    }
    Some(text)
}

/// Intra-line span builder for a paired deletion/addition block: Patience line alignment under a
/// 20 ms deadline, palette-resolved line tints and emphasis ([`diff_line_style`],
/// [`diff_emph_style`]), and guards that keep it cheap and legible. Returns `None` (callers fall
/// back to plain line coloring) when a side is empty, a side exceeds `max_group_lines`, a prepared
/// line exceeds [`MAX_INTRALINE_LINE_CHARS`], the group is too dissimilar (more than
/// [`MAX_INLINE_LINE_DISTANCE`] of its characters are changed), or `prep` rejects a line.
/// A line with more than [`MAX_INLINE_ALTERNATIONS`] emphasized segments collapses to a single
/// span in the line tint. Output is every removed line, then every added line.
pub fn inline_diff_spans_themed<F>(
    removed: &[&str],
    added: &[&str],
    max_group_lines: Option<usize>,
    palette: &DiffPalette,
    prep: F,
) -> Option<Vec<Vec<Span<'static>>>>
where
    F: for<'a> Fn(&'a str) -> Option<Cow<'a, str>>,
{
    if removed.is_empty() || added.is_empty() {
        return None;
    }
    if max_group_lines.is_some_and(|max| removed.len() > max || added.len() > max) {
        return None;
    }
    let old_text = join_prepared(removed, &prep, Some(MAX_INTRALINE_LINE_CHARS))?;
    let new_text = join_prepared(added, &prep, Some(MAX_INTRALINE_LINE_CHARS))?;

    let deadline = Instant::now() + Duration::from_millis(INLINE_DIFF_DEADLINE_MS);
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Patience)
        .deadline(deadline)
        .diff_lines(&old_text, &new_text);
    if diff.old_slices().len() != removed.len() || diff.new_slices().len() != added.len() {
        return None;
    }

    let mut del_lines: Vec<Option<Vec<Span<'static>>>> = vec![None; removed.len()];
    let mut add_lines: Vec<Option<Vec<Span<'static>>>> = vec![None; added.len()];
    let (mut kept_chars, mut total_chars) = (0usize, 0usize);
    for op in diff.ops() {
        // Only a replaced group is word-diffed, so only there is unemphasized text unchanged; a
        // standalone deletion or insertion is emitted unemphasized yet is entirely changed.
        let in_replace = op.tag() == DiffTag::Replace;
        for change in diff.iter_inline_changes_deadline(op, Some(deadline)) {
            let values: Vec<(bool, &str)> = change
                .values()
                .iter()
                .map(|&(emph, val)| (emph, val.trim_end_matches(['\r', '\n'])))
                .collect();
            let chars_where = |emphasized: bool| -> usize {
                values
                    .iter()
                    .filter(|&&(emph, _)| emph == emphasized)
                    .map(|&(_, val)| val.chars().count())
                    .sum()
            };
            let total = chars_where(false) + chars_where(true);
            let kept = if in_replace { chars_where(false) } else { 0 };
            match change.tag() {
                ChangeTag::Delete => {
                    let slot = change.old_index()?;
                    del_lines[slot] = Some(themed_line("-", &values, false, palette));
                    (kept_chars, total_chars) = (kept_chars + kept, total_chars + total);
                }
                ChangeTag::Insert => {
                    let slot = change.new_index()?;
                    add_lines[slot] = Some(themed_line("+", &values, true, palette));
                    (kept_chars, total_chars) = (kept_chars + kept, total_chars + total);
                }
                ChangeTag::Equal => {
                    // A line present on both sides: plain tint on its removed and added rows.
                    let unemphasized: Vec<(bool, &str)> =
                        values.iter().map(|&(_, val)| (false, val)).collect();
                    del_lines[change.old_index()?] =
                        Some(themed_line("-", &unemphasized, false, palette));
                    add_lines[change.new_index()?] =
                        Some(themed_line("+", &unemphasized, true, palette));
                    let n = total;
                    (kept_chars, total_chars) = (kept_chars + 2 * n, total_chars + 2 * n);
                }
            }
        }
    }
    if total_chars == 0 {
        return None;
    }
    let distance = 1.0 - kept_chars as f32 / total_chars as f32;
    if distance > MAX_INLINE_LINE_DISTANCE {
        return None;
    }
    del_lines.into_iter().chain(add_lines).collect()
}

/// One themed diff row: tinted prefix, then each segment in the line tint or the emphasis style.
/// Emphasis applies only when the line mixes unchanged and changed text and has at most
/// [`MAX_INLINE_ALTERNATIONS`] emphasized segments; otherwise the row is one plain-tint span.
fn themed_line(
    prefix: &'static str,
    values: &[(bool, &str)],
    is_add: bool,
    palette: &DiffPalette,
) -> Vec<Span<'static>> {
    let base = diff_line_style(palette, is_add);
    let emph = diff_emph_style(palette, is_add);
    let has_unchanged = values
        .iter()
        .any(|&(emphasized, val)| !emphasized && !val.is_empty());
    let emphasized_segments = values
        .iter()
        .filter(|&&(emphasized, val)| emphasized && !val.is_empty())
        .count();
    if !has_unchanged || emphasized_segments > MAX_INLINE_ALTERNATIONS {
        let text: String = values.iter().map(|&(_, val)| val).collect();
        let mut spans = vec![Span::styled(prefix, base)];
        push_coalesced(&mut spans, &text, base);
        return spans;
    }
    let mut spans = vec![Span::styled(prefix, base)];
    for &(emphasized, val) in values {
        push_coalesced(&mut spans, val, if emphasized { emph } else { base });
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_INTRALINE_LINE_CHARS, MAX_REPLACE_GROUP_LINES, contrast_guarded_syntax_fg,
        diff_emph_style, diff_line_style, expand_tabs, expand_tabs_stops, inline_diff_spans_themed,
        is_binary_content, parse_hunk_header,
    };
    use crate::palette::{DiffPalette, DiffPaletteKind, contrast_ratio};
    use ratatui_core::style::{Color, Modifier};
    use ratatui_core::text::Span;
    use std::borrow::Cow;

    fn raw(line: &str) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(line))
    }

    fn themed(
        removed: &[&str],
        added: &[&str],
        kind: DiffPaletteKind,
    ) -> Option<Vec<Vec<Span<'static>>>> {
        inline_diff_spans_themed(
            removed,
            added,
            Some(MAX_REPLACE_GROUP_LINES),
            &DiffPalette::for_kind(kind),
            raw,
        )
    }

    fn row_text(row: &[Span<'_>]) -> String {
        row.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn patience_aligns_shared_line_without_emphasis() {
        let rows = themed(
            &["let alpha = 1;", "let beta = 2;"],
            &["let beta = 2;", "let gamma = 3;"],
            DiffPaletteKind::Dark,
        )
        .unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(row_text(&rows[1]), "-let beta = 2;");
        assert_eq!(row_text(&rows[2]), "+let beta = 2;");
        for row in [&rows[1], &rows[2]] {
            assert!(
                row.iter()
                    .all(|s| !s.style.add_modifier.contains(Modifier::BOLD)),
                "shared line carries no emphasis: {row:?}"
            );
        }
    }

    #[test]
    fn tabs_expand_to_four_spaces() {
        assert_eq!(expand_tabs("a\tb"), "a    b");
        assert!(matches!(expand_tabs("ab"), Cow::Borrowed(_)));
        let rows = themed(&["\tlet x = 1;"], &["\tlet x = 2;"], DiffPaletteKind::Dark).unwrap();
        assert_eq!(row_text(&rows[0]), "-    let x = 1;");
        assert!(rows.iter().flatten().all(|s| !s.content.contains('\t')));
    }

    #[test]
    fn replace_group_cap_is_64_lines() {
        let old: Vec<String> = (0..65).map(|i| format!("let x_{i} = 1;")).collect();
        let new: Vec<String> = (0..65).map(|i| format!("let x_{i} = 2;")).collect();
        let (o, n): (Vec<&str>, Vec<&str>) = (
            old.iter().map(String::as_str).collect(),
            new.iter().map(String::as_str).collect(),
        );
        assert!(themed(&o[..64], &n[..64], DiffPaletteKind::Dark).is_some());
        assert!(themed(&o, &n, DiffPaletteKind::Dark).is_none());
    }

    #[test]
    fn lines_over_512_chars_are_skipped() {
        let long = |tail: &str| format!("{}c{tail}", "ab ".repeat(170));
        assert_eq!(long("1").chars().count(), MAX_INTRALINE_LINE_CHARS);
        assert!(themed(&[&long("1")], &[&long("2")], DiffPaletteKind::Dark).is_some());
        assert!(themed(&[&long("12")], &[&long("22")], DiffPaletteKind::Dark).is_none());
        // Tab expansion counts toward the cap.
        let tabbed = format!("{}\t", "ab ".repeat(170));
        assert!(themed(&[&tabbed], &[&tabbed], DiffPaletteKind::Dark).is_none());
    }

    #[test]
    fn dissimilar_groups_fall_back_to_line_color() {
        assert!(
            themed(
                &["aaaaaaaaaaaaaaaaaaaa"],
                &["zzzzzzzzzzzzzzzzzzzz"],
                DiffPaletteKind::Dark
            )
            .is_none()
        );
        assert!(
            themed(
                &["let value = compute(1);"],
                &["let value = compute(2);"],
                DiffPaletteKind::Dark
            )
            .is_some()
        );
    }

    #[test]
    fn standalone_deletion_counts_as_changed_for_the_homology_gate() {
        let long = "x".repeat(500);
        let removed: [&str; 3] = [&long, "anchor", "let x = 1;"];
        assert!(themed(&removed, &["anchor", "let x = 2;"], DiffPaletteKind::Dark).is_none());
        assert!(
            themed(
                &["anchor", "let x = 1;"],
                &["anchor", "let x = 2;"],
                DiffPaletteKind::Dark
            )
            .is_some()
        );
    }

    #[test]
    fn many_alternations_collapse_to_line_tint() {
        let old = "aaa ----------- bbb ----------- ccc ----------- ddd ----------- eee ----------- fff ----------- ggg";
        let many = "AAA ----------- BBB ----------- CCC ----------- DDD ----------- EEE ----------- FFF ----------- ggg";
        let few = "AAA ----------- bbb ----------- ccc ----------- ddd ----------- eee ----------- fff ----------- GGG";
        let palette = DiffPalette::dark();
        let collapsed = themed(&[old], &[many], DiffPaletteKind::Dark).unwrap();
        assert_eq!(
            collapsed[1].len(),
            1,
            "collapsed to one span: {:?}",
            collapsed[1]
        );
        assert_eq!(collapsed[1][0].style, diff_line_style(&palette, true));
        let kept = themed(&[old], &[few], DiffPaletteKind::Dark).unwrap();
        assert!(
            kept[1]
                .iter()
                .any(|s| s.style == diff_emph_style(&palette, true))
        );
    }

    #[test]
    fn ansi16_uses_reverse_without_background() {
        let palette = DiffPalette::ansi16();
        for is_add in [true, false] {
            let line = diff_line_style(&palette, is_add);
            let emph = diff_emph_style(&palette, is_add);
            assert_eq!((line.bg, emph.bg), (None, None));
            assert!(
                emph.add_modifier.contains(Modifier::REVERSED)
                    && !emph.add_modifier.contains(Modifier::BOLD)
            );
        }
    }

    #[test]
    fn emphasis_reads_at_4_5_to_1_on_every_truecolor_preset() {
        for kind in [
            DiffPaletteKind::Dark,
            DiffPaletteKind::Light,
            DiffPaletteKind::HighContrast,
        ] {
            let palette = DiffPalette::for_kind(kind);
            for is_add in [true, false] {
                let emph = diff_emph_style(&palette, is_add);
                let (Some(Color::Rgb(fr, fg, fb)), Some(Color::Rgb(br, bg, bb))) =
                    (emph.fg, emph.bg)
                else {
                    panic!("{kind:?}: truecolor emphasis expected, got {emph:?}");
                };
                let ratio = contrast_ratio((fr, fg, fb), (br, bg, bb));
                assert!(ratio >= 4.5, "{kind:?} add={is_add}: contrast {ratio:.2}");
                assert!(diff_line_style(&palette, is_add).bg.is_some());
            }
        }
    }

    #[test]
    fn hunk_header_parses_counts_and_context() {
        let h = parse_hunk_header("@@ -10,3 +12,5 @@ fn main() {").unwrap();
        assert_eq!(
            (h.old_start, h.old_count, h.new_start, h.new_count),
            (10, 3, 12, 5)
        );
        assert_eq!(h.context, Some("fn main() {"));
        let h = parse_hunk_header("@@ -1 +1 @@").unwrap();
        assert_eq!((h.old_count, h.new_count, h.context), (1, 1, None));
        assert_eq!(
            parse_hunk_header("@@ -0,0 +1,2 @@   ").unwrap().context,
            None
        );
        for bad in [
            "",
            "@@ -a +1 @@",
            "@@ -1,2 +3,4",
            "@@ -1 +1 @@x",
            "diff --git a b",
        ] {
            assert!(parse_hunk_header(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn binary_check_looks_only_at_first_8000_bytes() {
        assert!(is_binary_content(b"ab\0cd"));
        assert!(!is_binary_content(b"plain text"));
        let mut late = vec![b'a'; 8000];
        late.push(0);
        assert!(!is_binary_content(&late));
        late[7999] = 0;
        assert!(is_binary_content(&late));
    }

    #[test]
    fn tab_stops_align_to_the_next_column() {
        assert_eq!(expand_tabs_stops("a\tb", 4), "a   b");
        assert_eq!(expand_tabs_stops("abcd\te", 4), "abcd    e");
        assert_eq!(expand_tabs_stops("\t\tx", 2), "    x");
        assert_eq!(expand_tabs_stops("世\tx", 4), "世  x");
        assert_eq!(expand_tabs_stops("a\tb", 0), "a b");
        assert!(matches!(expand_tabs_stops("ab", 4), Cow::Borrowed(_)));
    }

    #[test]
    fn syntax_fg_reads_on_every_preset() {
        let colors = [
            Color::Magenta,
            Color::Green,
            Color::DarkGray,
            Color::Yellow,
            Color::Cyan,
            Color::Reset,
        ];
        for kind in [
            DiffPaletteKind::Dark,
            DiffPaletteKind::Light,
            DiffPaletteKind::HighContrast,
        ] {
            let palette = DiffPalette::for_kind(kind);
            let min = if kind == DiffPaletteKind::HighContrast {
                7.0
            } else {
                4.5
            };
            let Color::Rgb(br, bg, bb) = palette.bg else {
                panic!("{kind:?}: truecolor bg expected");
            };
            for c in colors {
                let Color::Rgb(r, g, b) = contrast_guarded_syntax_fg(c, &palette, None) else {
                    panic!("{kind:?} {c:?}: truecolor fg expected");
                };
                assert!(
                    contrast_ratio((r, g, b), (br, bg, bb)) >= min,
                    "{kind:?} {c:?}"
                );
            }
        }
        let dark = DiffPalette::dark();
        let light = DiffPalette::light();
        assert_eq!(
            contrast_guarded_syntax_fg(Color::Magenta, &dark, None),
            Color::Rgb(0xcb, 0xa6, 0xf7)
        );
        assert_eq!(
            contrast_guarded_syntax_fg(Color::Magenta, &light, None),
            Color::Rgb(0x88, 0x39, 0xef)
        );
    }

    #[test]
    fn syntax_fg_falls_back_when_the_background_swallows_it() {
        let dark = DiffPalette::dark();
        let white = Some(Color::Rgb(255, 255, 255));
        assert_eq!(
            contrast_guarded_syntax_fg(Color::Magenta, &dark, white),
            Color::Rgb(0, 0, 0)
        );
        let black = Some(Color::Rgb(0, 0, 0));
        let light = DiffPalette::light();
        assert_eq!(
            contrast_guarded_syntax_fg(Color::DarkGray, &light, black),
            Color::Rgb(255, 255, 255)
        );
    }

    #[test]
    fn syntax_fg_on_ansi16_keeps_the_terminal_color() {
        let palette = DiffPalette::ansi16();
        for c in [
            Color::Magenta,
            Color::Green,
            Color::DarkGray,
            Color::Yellow,
            Color::Cyan,
            Color::Reset,
        ] {
            assert_eq!(contrast_guarded_syntax_fg(c, &palette, None), c);
        }
    }

    #[test]
    fn high_contrast_line_tints_meet_wcag_aaa() {
        let palette = DiffPalette::high_contrast();
        for (fg, bg) in [
            (palette.diff_add, palette.diff_add_bg),
            (palette.diff_del, palette.diff_del_bg),
        ] {
            let (Color::Rgb(fr, fg_, fb), Some(Color::Rgb(br, bg_, bb))) = (fg, bg) else {
                panic!("truecolor line tint expected");
            };
            let ratio = contrast_ratio((fr, fg_, fb), (br, bg_, bb));
            assert!(ratio >= 7.0, "line tint contrast {ratio:.2}");
        }
    }
}
