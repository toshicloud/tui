use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::text::Line;
use ratatui_core::widgets::Widget;

use crate::inline_diff::MAX_INTRALINE_LINE_CHARS;
use crate::palette::{DiffPalette, DiffPaletteKind, contrast_ratio, line_width};

use super::entry::{
    DiffOverlayAction, DiffPaneFocus, FileDiffEntry, MAX_DIFF_LINES, merge_backend_diff_entries,
    sort_entries_semantically, split_unified_diff,
};
use super::lines::{
    DiffRow, block_emphasis, build_diff_lines, build_entry_lines as build_unified_lines, parse_diff,
};
use super::review::{BackendDiffUpdate, BackendFileChange, FileStatus, ReviewBadgeKind};
use super::split::{DiffViewMode, SPLIT_MIN_WIDTH, build_split_lines};
use super::state::{DiffInputAction, DiffOverlayState};
use super::widget::DiffOverlayWidget;

fn build_entry_lines(
    entry: &FileDiffEntry,
    palette: &DiffPalette,
    split: bool,
    width: usize,
) -> (Vec<Line<'static>>, Vec<usize>) {
    if split {
        build_split_lines(entry, width, palette)
    } else {
        build_unified_lines(entry, palette, width)
    }
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn render_buf(state: &DiffOverlayState, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    state.render(area, &mut buf);
    buf
}

fn render_buf_with_palette(
    state: &DiffOverlayState,
    width: u16,
    height: u16,
    palette: &DiffPalette,
) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    state.render_with_palette(area, &mut buf, palette);
    buf
}

fn row_text(buf: &Buffer, y: u16) -> String {
    let mut out = String::new();
    for x in buf.area.x..buf.area.right() {
        out.push_str(buf[(x, y)].symbol());
    }
    out
}

fn buf_text(buf: &Buffer) -> String {
    (buf.area.y..buf.area.bottom())
        .map(|y| row_text(buf, y))
        .collect::<Vec<_>>()
        .join("\n")
}

fn line_text(line: &Line<'_>) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

fn texts(lines: &[Line<'_>]) -> Vec<String> {
    lines.iter().map(line_text).collect()
}

fn rgb(c: Option<Color>) -> Option<(u8, u8, u8)> {
    match c {
        Some(Color::Rgb(r, g, b)) => Some((r, g, b)),
        _ => None,
    }
}

fn sample_files() -> Vec<FileDiffEntry> {
    vec![
        FileDiffEntry::from_unified_diff(
            "src/alpha.rs",
            concat!(
                "--- a/src/alpha.rs\n",
                "+++ b/src/alpha.rs\n",
                "@@ -1,3 +1,3 @@\n",
                " fn alpha() {\n",
                "-    let count = 1;\n",
                "+    let count = 2;\n",
                " }\n",
                "@@ -10,2 +10,3 @@\n",
                " fn beta() {\n",
                "+    println!(\"ok\");\n",
                " }\n",
            ),
        ),
        FileDiffEntry::from_before_after(
            "src/beta.rs",
            "fn main() {\n    old_call();\n}\n",
            "fn main() {\n    new_call();\n}\n",
        ),
    ]
}

#[test]
fn keyboard_navigation_handles_files_hunks_focus_and_close() {
    let mut state = DiffOverlayState::new(sample_files());
    assert_eq!(state.focus(), DiffPaneFocus::FileList);
    assert_eq!(state.selected_file(), 0);
    assert_eq!(state.totals(), (3, 2));

    let buf = render_buf(&state, 96, 24);
    let rendered = buf_text(&buf);
    assert!(rendered.contains("src/alpha.rs"));
    assert!(rendered.contains("src/beta.rs"));
    assert!(rendered.contains("Files"));
    assert!(rendered.contains("Diff"));
    assert!(rendered.contains("+3 -2"));

    assert_eq!(
        state.handle_key(key(KeyCode::Char('j'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.selected_file(), 1);
    assert_eq!(state.hunk_scroll(), 0);
    assert_eq!(
        state.handle_key(key(KeyCode::Char('k'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.selected_file(), 0);

    assert_eq!(
        state.handle_key(key(KeyCode::Tab)),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.focus(), DiffPaneFocus::HunkView);
    assert_eq!(
        state.handle_key(key(KeyCode::Tab)),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.focus(), DiffPaneFocus::FileList);
    assert_eq!(
        state.handle_key(key(KeyCode::Enter)),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.focus(), DiffPaneFocus::HunkView);

    let hunks = state.hunk_offsets();
    assert_eq!(hunks, vec![2, 7]);
    assert_eq!(
        state.handle_key(key(KeyCode::Char('n'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.hunk_scroll(), 2);
    assert_eq!(state.current_hunk_index(), Some(0));
    assert_eq!(
        state.handle_key(key(KeyCode::Char('n'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.hunk_scroll(), 7);
    assert_eq!(state.current_hunk_index(), Some(1));

    assert_eq!(
        state.handle_key(key(KeyCode::Char('n'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.selected_file(), 1);
    assert_eq!(state.hunk_scroll(), 2);

    assert_eq!(
        state.handle_key(key(KeyCode::Char('p'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.selected_file(), 0);
    assert_eq!(state.hunk_scroll(), 7);

    assert_eq!(
        state.handle_key(key(KeyCode::Char('j'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.hunk_scroll(), 8);
    assert_eq!(
        state.handle_key(key(KeyCode::Char('k'))),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.hunk_scroll(), 7);
    assert_eq!(
        state.handle_key(key(KeyCode::Home)),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.hunk_scroll(), 0);
    assert_eq!(
        state.handle_key(key(KeyCode::End)),
        DiffOverlayAction::Handled
    );
    assert_eq!(state.hunk_scroll(), state.current_line_count() - 1);

    assert_eq!(
        state.handle_key(key(KeyCode::Char('q'))),
        DiffOverlayAction::Close
    );
    assert!(state.is_closed());

    let mut state2 = DiffOverlayState::new(sample_files());
    assert_eq!(
        state2.handle_key(key(KeyCode::Esc)),
        DiffOverlayAction::Close
    );
    assert!(state2.is_closed());

    // Direct neutral action seam.
    let mut state3 = DiffOverlayState::new(sample_files());
    assert_eq!(
        state3.apply_action(DiffInputAction::NavDown),
        DiffOverlayAction::Handled
    );
    assert_eq!(state3.selected_file(), 1);
    assert_eq!(
        state3.apply_action(DiffInputAction::Dismiss),
        DiffOverlayAction::Close
    );
    assert!(state3.is_closed());
}

#[test]
fn inline_word_diff_emphasizes_only_changed_tokens() {
    let state = DiffOverlayState::new(sample_files());
    let dark = DiffPalette::dark();
    let cache = state.layout_cache(None, None);
    let del_bg = dark.diff_del_emph_bg.expect("dark has an emphasis tint");
    let add_bg = dark.diff_add_emph_bg.expect("dark has an emphasis tint");
    let del_line = &cache.lines[4];
    assert!(
        del_line
            .spans
            .iter()
            .any(|s| s.style.bg == Some(del_bg) && s.content.contains('1'))
    );
    assert!(
        del_line
            .spans
            .iter()
            .any(|s| s.style.bg != Some(del_bg) && s.content.contains("count"))
    );
    assert!(
        cache.lines[5]
            .spans
            .iter()
            .any(|s| s.style.bg == Some(add_bg) && s.content.contains('2'))
    );
    drop(cache);

    let ansi = DiffPalette::ansi16();
    let (lines, _) = build_entry_lines(&state.files()[0], &ansi, false, 60);
    assert!(
        lines[4]
            .spans
            .iter()
            .any(|s| s.style.add_modifier.contains(Modifier::REVERSED) && s.content.contains('1'))
    );
    assert!(
        lines[4]
            .spans
            .iter()
            .any(|s| !s.style.add_modifier.contains(Modifier::REVERSED)
                && s.content.contains("count"))
    );
}

#[test]
fn inline_word_diff_caps_prepared_body_not_prefixed_line() {
    let at_cap = |word: &str| {
        format!(
            "{} {word}",
            "x".repeat(MAX_INTRALINE_LINE_CHARS - word.len() - 1)
        )
    };
    let palette = DiffPalette::dark();
    let emphasized = |old: &str, new: &str| {
        let diff = format!("@@ -1 +1 @@\n{old}\n{new}\n");
        let parsed = parse_diff(&diff);
        let rows: Vec<DiffRow<'_>> = parsed.rows[1..].to_vec();
        block_emphasis(&rows[..1], &rows[1..], &palette)
            .iter()
            .all(|r| !r.is_empty())
    };
    let (old, new) = (format!("-{}", at_cap("old")), format!("+{}", at_cap("new")));
    assert_eq!(old.chars().count(), MAX_INTRALINE_LINE_CHARS + 1);
    assert!(
        emphasized(&old, &new),
        "a body at the cap keeps inline highlighting"
    );
    assert!(!emphasized(&format!("{old}y"), &format!("{new}y")));
}

#[test]
fn sanitizes_untrusted_paths_and_diff_text_and_applies_custom_sanitizer() {
    fn strip_bang(s: &str) -> String {
        s.replace('!', "")
    }

    let evil_path = "src/\x1b[31mevil\x07\u{202E}rs\u{200B}!";
    let evil_diff = concat!(
        "--- a/foo\n",
        "+++ b/foo\n",
        "@@ -1,2 +1,2 @@\n",
        "-let x = \"bad!\x1b]52;c;SGVsbG8=\x07\";\n",
        "+let x = \"safe\u{202e}txt\u{200b}\";\n",
    );
    let state = DiffOverlayState::new(vec![FileDiffEntry::from_unified_diff(evil_path, evil_diff)]);
    let area = Rect::new(0, 0, 80, 14);
    let mut buf = Buffer::empty(area);
    DiffOverlayWidget::new(&state)
        .sanitizer(strip_bang)
        .title("Review")
        .render(area, &mut buf);

    for y in 0..buf.area.height {
        let text = row_text(&buf, y);
        assert!(!text.contains('\x1b'), "row {y} leaked ESC: {text:?}");
        assert!(!text.contains('\x07'), "row {y} leaked BEL: {text:?}");
        assert!(
            !text.contains('\u{202e}'),
            "row {y} leaked bidi RLO: {text:?}"
        );
        assert!(!text.contains('\u{200b}'), "row {y} leaked ZWSP: {text:?}");
        assert!(
            !text.contains('!'),
            "row {y} bypassed custom sanitizer: {text:?}"
        );
    }
    assert!(row_text(&buf, 0).contains("Review"));
}

#[test]
fn split_unified_diff_does_not_split_new_file_git_header() {
    let diff = concat!(
        "diff --git a/src/new.rs b/src/new.rs\n",
        "new file mode 100644\n",
        "index 0000000..1234567\n",
        "--- /dev/null\n",
        "+++ b/src/new.rs\n",
        "@@ -0,0 +1,2 @@\n",
        "+fn hello() {}\n",
        "+fn world() {}\n",
    );
    let entries = split_unified_diff(diff, "fallback");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "src/new.rs");
    assert_eq!(entries[0].additions, 2);
    assert_eq!(entries[0].deletions, 0);
}

#[test]
fn huge_diff_and_before_after_are_capped_with_truncation_banner() {
    let mut huge_diff = String::from("--- a/big.txt\n+++ b/big.txt\n@@ -0,0 +1,12000 @@\n");
    for i in 0..12_000 {
        huge_diff.push_str(&format!("+line {i}\n"));
    }
    let state = DiffOverlayState::new(vec![FileDiffEntry::from_unified_diff("big.txt", huge_diff)]);
    assert_eq!(state.current_line_count(), MAX_DIFF_LINES + 1);

    let old_big: String = (0..12_000).map(|i| format!("old {i}\n")).collect();
    let new_big: String = (0..12_000).map(|i| format!("new {i}\n")).collect();
    let entry = FileDiffEntry::from_before_after("huge.txt", &old_big, &new_big);
    assert!(entry.diff.contains("diff truncated"));
}

#[test]
fn hunk_headers_drive_aligned_old_new_line_number_gutters() {
    let state = DiffOverlayState::new(sample_files());
    let (lines, hunks) = build_entry_lines(&state.files()[0], &DiffPalette::dark(), false, 0);
    let t = texts(&lines);
    assert_eq!(hunks, vec![2, 7]);
    assert_eq!(t[3], " 1  1 │   fn alpha() {");
    assert_eq!(t[4], " 2    │ -     let count = 1;");
    assert_eq!(t[5], "    2 │ +     let count = 2;");
    assert_eq!(t[6], " 3  3 │   }");
    assert_eq!(t[9], "   11 │ +     println!(\"ok\");");
    assert_eq!(t[10], "11 12 │   }");
}

#[test]
fn hunk_bars_show_enclosing_symbol_or_ranges_and_fill_the_pane() {
    let diff = "@@ -3,2 +3,2 @@ fn alpha() {\n-a\n+b\n@@ -20 +20 @@\n-c\n+d\n";
    let (lines, hunks) = build_diff_lines(diff, &DiffPalette::dark(), "rust", 48);
    assert_eq!(hunks, vec![0, 3]);
    assert!(line_text(&lines[0]).starts_with("─── ⋮ fn alpha() { ───"));
    assert!(line_text(&lines[3]).starts_with("─── @@ -20,1 +20,1 @@ ───"));
    assert_eq!(line_width(&lines[0]), 48);
    assert!(lines.iter().all(|l| line_width(l) == 48));
}

#[test]
fn binary_no_newline_tab_stop_and_long_line_guards() {
    let binary = FileDiffEntry::from_unified_diff(
        "logo.png",
        "diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n",
    );
    let (lines, hunks) = build_entry_lines(&binary, &DiffPalette::dark(), false, 60);
    assert_eq!(texts(&lines), vec!["▣ Binary file · contents not shown"]);
    assert!(hunks.is_empty());
    let nul = FileDiffEntry::from_before_after("blob.bin", "", "ab\0cd\n");
    assert_eq!(
        build_entry_lines(&nul, &DiffPalette::dark(), false, 60)
            .0
            .len(),
        1
    );

    let long = "z".repeat(5_000);
    let diff = format!(
        "@@ -1 +1,2 @@\n-\tlet x = 1;\n+\tlet x = 2;\n\\ No newline at end of file\n+{long}\n"
    );
    let (lines, _) = build_diff_lines(&diff, &DiffPalette::dark(), "rust", 0);
    let t = texts(&lines);
    assert!(
        t[1].ends_with(" -     let x = 1;"),
        "tab expands to a 4-column stop: {:?}",
        t[1]
    );
    assert!(t.iter().all(|l| !l.contains('\t')));
    assert!(t[3].contains("⏎ no trailing newline") && !t[3].contains("No newline"));
    assert!(t[4].ends_with('…'));
    assert!(t[4].chars().count() < MAX_INTRALINE_LINE_CHARS + 16);
}

const LANG_SAMPLES: [(&str, &str); 9] = [
    ("a.rs", "fn main() { let s = \"hi\"; // note 42"),
    ("a.ts", "const s = 'hi'; // note 42"),
    ("a.py", "def f(): return \"hi\"  # note 42"),
    ("a.sh", "if [ -n \"$x\" ]; then echo 42; fi # note"),
    ("a.json", "{\"key\": \"value\", \"n\": 42, \"ok\": true}"),
    ("a.toml", "key = \"value\" # note 42"),
    ("a.yaml", "key: \"value\" # note 42"),
    ("a.go", "func main() { s := \"hi\" // note 42"),
    ("a.sql", "SELECT name FROM t WHERE id = 42; -- note"),
];

fn lang_entry(path: &str, code: &str) -> FileDiffEntry {
    let diff = format!(
        "--- a/{path}\n+++ b/{path}\n@@ -1,3 +1,3 @@ ctx\n {code}\n-{code} 1\n+{code} 2\n {code}\n"
    );
    FileDiffEntry::from_unified_diff(path, diff)
}

#[test]
fn nine_language_syntax_highlighting_reads_over_diff_tints() {
    for kind in [
        DiffPaletteKind::Dark,
        DiffPaletteKind::Light,
        DiffPaletteKind::HighContrast,
    ] {
        let palette = DiffPalette::for_kind(kind);
        for (path, code) in LANG_SAMPLES {
            for split in [false, true] {
                let (lines, _) = build_entry_lines(&lang_entry(path, code), &palette, split, 100);
                let (plain, _) =
                    build_entry_lines(&lang_entry("a.txt", code), &palette, split, 100);
                let styles = |ls: &[Line<'_>]| -> Vec<Vec<Style>> {
                    ls[2..]
                        .iter()
                        .map(|l| l.spans.iter().map(|s| s.style).collect())
                        .collect()
                };
                assert_ne!(
                    styles(&lines),
                    styles(&plain),
                    "{kind:?} {path}: no syntax colors"
                );
                for span in lines.iter().flat_map(|l| &l.spans) {
                    let (Some(fg), Some(bg)) = (rgb(span.style.fg), rgb(span.style.bg)) else {
                        continue;
                    };
                    if span.content == "│" {
                        continue;
                    }
                    let cr = contrast_ratio(fg, bg);
                    assert!(
                        cr >= 4.5,
                        "{kind:?} {path} split={split}: {:?} CR {cr:.2}",
                        span.content
                    );
                }
            }
        }
    }
}

#[test]
fn ansi16_never_paints_backgrounds_and_keeps_reverse_emphasis() {
    let ansi = DiffPalette::ansi16();
    assert_eq!(ansi.bg, Color::Reset);
    for (path, code) in LANG_SAMPLES {
        for split in [false, true] {
            let (lines, _) = build_entry_lines(&lang_entry(path, code), &ansi, split, 100);
            for span in lines.iter().flat_map(|l| &l.spans) {
                assert_eq!(
                    span.style.bg, None,
                    "{path} split={split}: {:?}",
                    span.content
                );
            }
            assert!(
                lines
                    .iter()
                    .flat_map(|l| &l.spans)
                    .any(|s| s.style.add_modifier.contains(Modifier::REVERSED)),
                "{path}: no emphasis"
            );
        }
    }
}

#[test]
fn auto_mode_splits_from_120_columns_and_s_toggles() {
    let mut state = DiffOverlayState::new(sample_files());
    assert_eq!(state.view_mode(), DiffViewMode::Auto);
    assert_eq!(SPLIT_MIN_WIDTH, 120);
    assert!(state.effective_is_split(120));
    assert!(state.effective_is_split(160));
    assert!(!state.effective_is_split(119));
    assert!(!state.effective_is_split(80));

    let buf = render_buf(&state, 140, 30);
    assert!(buf_text(&buf).contains("Diff · split"));
    assert!(row_text(&buf, 29).contains("s unified"));

    let s = key(KeyCode::Char('s'));
    assert_eq!(state.handle_key(s), DiffOverlayAction::Handled);
    assert_eq!(state.view_mode(), DiffViewMode::Unified);
    assert!(!state.effective_is_split(140));
    let buf = render_buf(&state, 140, 30);
    assert!(buf_text(&buf).contains("Diff · unified"));
    assert!(row_text(&buf, 29).contains("s split"));
    assert_eq!(state.hunk_offsets(), vec![2, 7]);

    assert_eq!(state.handle_key(s), DiffOverlayAction::Handled);
    assert_eq!(state.view_mode(), DiffViewMode::Split);
    assert!(state.effective_is_split(140));
}

#[test]
fn split_mode_collapses_pure_add_and_delete_hunks_to_full_width() {
    let diff = concat!(
        "--- a/m.rs\n+++ b/m.rs\n",
        "@@ -1,2 +1,2 @@ fn mixed()\n-let old_name = 1;\n+let new_name = 1;\n ctx();\n",
        "@@ -10,1 +10,2 @@ fn adds()\n ctx();\n+added();\n",
        "@@ -20,2 +21,1 @@ fn dels()\n ctx();\n-removed();\n",
    );
    let entry = FileDiffEntry::from_unified_diff("m.rs", diff);
    let (lines, hunks) = build_entry_lines(&entry, &DiffPalette::dark(), true, 100);
    let t = texts(&lines);
    assert_eq!(hunks, vec![2, 5, 8]);
    assert!(hunks.iter().all(|&h| t[h].starts_with("─── ⋮ fn")));
    let bars = |l: &str| l.matches('│').count();
    assert!(t[3].contains("old_name") && t[3].contains("new_name") && bars(&t[3]) == 3);
    assert_eq!(t[7], format!("{:<100}", "   11 │ + added();"));
    assert_eq!(t[10], format!("{:<100}", "21    │ - removed();"));
    assert!(lines[2..].iter().all(|l| line_width(l) == 100));

    let new = FileDiffEntry::from_before_after("n.rs", "", "fn a() {}\n");
    let (lines, _) = build_entry_lines(&new, &DiffPalette::dark(), true, 100);
    assert_eq!(texts(&lines), vec![" 1 │ fn a() {}"]);
}

#[test]
fn split_navigation_uses_split_hunk_offsets() {
    let mut state = DiffOverlayState::new(sample_files());
    let _ = render_buf(&state, 140, 30);
    let hunks = state.hunk_offsets();
    let cache = state.layout_cache(None, None);
    assert!(
        hunks
            .iter()
            .all(|&h| line_text(&cache.lines[h]).starts_with("───"))
    );
    drop(cache);
    state.handle_key(key(KeyCode::Char('n')));
    assert_eq!(state.hunk_scroll(), hunks[0]);
    state.handle_key(key(KeyCode::Char('n')));
    assert_eq!(state.hunk_scroll(), hunks[1]);
}

#[test]
fn new_file_renders_clean_numbered_code_with_create_header() {
    let entry =
        FileDiffEntry::from_before_after("src/new.rs", "", "fn main() {\n    let x = 1;\n}\n");
    assert!(entry.is_new_file);
    let (lines, hunks) = build_entry_lines(&entry, &DiffPalette::dark(), false, 0);
    assert_eq!(
        texts(&lines),
        vec![" 1 │ fn main() {", " 2 │     let x = 1;", " 3 │ }"]
    );
    assert!(hunks.is_empty());
    let state = DiffOverlayState::new(vec![entry]);
    let buf = render_buf(&state, 80, 24);
    assert!(buf_text(&buf).contains("Create(src/new.rs) · +3 lines"));
}

#[test]
fn merge_backend_diff_upgrades_write_entry_and_invalidates_cache() {
    let entry = FileDiffEntry::from_written_content("src/lib.rs".into(), "fresh\n".into());
    let mut state = DiffOverlayState::new(vec![entry]);
    let buf = render_buf(&state, 100, 24);
    assert!(buf_text(&buf).contains("Create(src/lib.rs)"));

    let removed: String = (0..40).map(|i| format!("-old line {i}\n")).collect();
    let unified = format!("--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,40 +1 @@\n{removed}+fresh\n");
    state.merge_backend_diff(BackendDiffUpdate {
        changes: vec![BackendFileChange {
            path: "/work/repo/src/lib.rs".into(),
            change: "modified".into(),
        }],
        unified,
    });

    let file = &state.files()[0];
    assert_eq!(file.status, FileStatus::Modified);
    assert!(!file.is_new_file);
    assert!(file.has_high_deletion() && file.deletions == 40);
    assert_eq!(state.selected_file(), 0);
    let rendered = texts(&state.layout_cache(None, None).lines).join("\n");
    assert!(rendered.contains("old line 0") && rendered.contains("fresh"));
    let buf = render_buf(&state, 100, 24);
    assert!(buf_text(&buf).contains("old line 0"));
}

#[test]
fn risk_and_status_badges_show_in_file_list_and_pane_header() {
    let mut diff =
        String::from("--- a/tests/foo_test.rs\n+++ b/tests/foo_test.rs\n@@ -1,40 +0,0 @@\n");
    for i in 0..40 {
        diff.push_str(&format!("-    assert_eq!(x, {i});\n"));
    }
    let entry = FileDiffEntry::from_unified_diff("tests/foo_test.rs", diff);
    assert!(entry.has_high_deletion() && entry.deletions == 40);
    let state = DiffOverlayState::new(vec![entry]);
    let buf = render_buf(&state, 120, 32);
    let header = row_text(&buf, 2);
    assert!(header.contains("M tests/foo_test.rs"), "{header}");
    assert!(
        header.contains("⚠ -40") && header.contains("deleted-tests"),
        "{header}"
    );
    assert!(header.contains("▸ M ") && header.contains(" ⚠"), "{header}");
}

#[test]
fn overlay_fits_every_size_and_theme_without_clipping_borders() {
    let mut files = sample_files();
    files.push(FileDiffEntry::from_before_after(
        "src/new.rs",
        "",
        "fn a() {}\n",
    ));
    for kind in [
        DiffPaletteKind::Dark,
        DiffPaletteKind::Light,
        DiffPaletteKind::HighContrast,
        DiffPaletteKind::Ansi16,
    ] {
        let palette = DiffPalette::for_kind(kind);
        for (w, h) in [(40, 18), (80, 24), (120, 32)] {
            let state = DiffOverlayState::new(files.clone());
            let buf = render_buf_with_palette(&state, w, h, &palette);
            let top = row_text(&buf, 1);
            let bottom = row_text(&buf, h - 2);
            assert!(
                top.starts_with('┌') && top.trim_end().ends_with('┐'),
                "{kind:?} {w}x{h}: {top}"
            );
            assert!(
                bottom.starts_with('└') && bottom.trim_end().ends_with('┘'),
                "{kind:?} {w}x{h}: {bottom}"
            );
            for y in 2..h - 2 {
                let row = row_text(&buf, y);
                assert!(
                    row.starts_with('│') && row.trim_end().ends_with('│'),
                    "{kind:?} {w}x{h} row {y}: {row}"
                );
            }
            let hint = if usize::from(w) >= SPLIT_MIN_WIDTH {
                "s unified"
            } else {
                "s split"
            };
            assert!(row_text(&buf, h - 1).contains(hint), "{kind:?} {w}x{h}");
            if kind == DiffPaletteKind::Ansi16 {
                continue;
            }
            for y in 2..h - 2 {
                for x in 0..w {
                    let cell = &buf[(x, y)];
                    if let (Color::Rgb(fr, fg, fb), Color::Rgb(br, bg, bb)) = (cell.fg, cell.bg)
                        && !cell.symbol().trim().is_empty()
                        && !"│┌┐└┘─▸".contains(cell.symbol())
                    {
                        assert!(
                            contrast_ratio((fr, fg, fb), (br, bg, bb)) >= 4.5,
                            "{kind:?} {w}x{h} row {y} col {x} {:?}",
                            cell.symbol()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn empty_overlay_renders_custom_empty_message() {
    let state = DiffOverlayState::new(Vec::new());
    let area = Rect::new(0, 0, 60, 12);
    let mut buf = Buffer::empty(area);
    DiffOverlayWidget::new(&state)
        .empty_message("Nothing changed.")
        .render(area, &mut buf);
    assert!(buf_text(&buf).contains("Nothing changed."));
}

fn lines_of(prefix: char, n: usize) -> String {
    (0..n).map(|i| format!("{prefix}line {i}\n")).collect()
}

fn has_badge(entry: &FileDiffEntry, kind: ReviewBadgeKind) -> bool {
    entry.badges.iter().any(|b| b.kind == kind)
}

fn backend(changes: &[(&str, &str)], unified: &str) -> BackendDiffUpdate {
    BackendDiffUpdate {
        changes: changes
            .iter()
            .map(|(path, change)| BackendFileChange {
                path: (*path).into(),
                change: (*change).into(),
            })
            .collect(),
        unified: unified.into(),
    }
}

#[test]
fn repeated_append_diff_merges_distinct_hunks() {
    let mut entry = FileDiffEntry::from_unified_diff(
        "src/lib.rs",
        "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-old1\n+new1\n",
    );
    entry.append_diff("@@ -1 +1 @@\n-old1\n+new1\n@@ -10 +10 @@\n-old2\n+new2\n");
    assert_eq!((entry.additions, entry.deletions), (2, 2));
    assert_eq!(entry.diff.matches("@@ -1 +1 @@").count(), 1);
    assert_eq!(entry.diff.matches("@@ -10 +10 @@").count(), 1);
}

#[test]
fn entries_sort_by_tier_then_high_deletion_then_folded_then_path() {
    let mut files = vec![
        FileDiffEntry::from_unified_diff("README.md", "@@ -1 +1 @@\n-a\n+b\n"),
        FileDiffEntry::from_unified_diff("tests/t.rs", "@@ -1 +1 @@\n-a\n+b\n"),
        FileDiffEntry::from_unified_diff("src/b.rs", "@@ -1 +1 @@\n-a\n+b\n"),
        FileDiffEntry::from_unified_diff(
            "src/z.rs",
            format!("@@ -1,40 +0,0 @@\n{}", lines_of('-', 40)),
        ),
        FileDiffEntry::from_unified_diff("pkg/gen/a.rs", "@@ -1 +1 @@\n-a\n+b\n"),
        FileDiffEntry::from_unified_diff("src/a.rs", "@@ -1 +1 @@\n-a\n+b\n"),
        FileDiffEntry::from_unified_diff("a.proto", "@@ -1 +1 @@\n-a\n+b\n"),
    ];
    sort_entries_semantically(&mut files);
    let order: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        order,
        [
            "a.proto",
            "src/z.rs",
            "src/a.rs",
            "src/b.rs",
            "pkg/gen/a.rs",
            "tests/t.rs",
            "README.md"
        ]
    );
}

#[test]
fn entries_carry_risk_badges() {
    let gone = FileDiffEntry::from_before_after("tests/old.rs", "#[test]\nfn t() {}\n", "");
    assert_eq!(gone.status, FileStatus::Deleted);
    assert!(has_badge(&gone, ReviewBadgeKind::DeletedTests));
    let big = FileDiffEntry::from_unified_diff(
        "src/big.rs",
        format!("@@ -0,0 +1,201 @@\n{}", lines_of('+', 201)),
    );
    assert!(has_badge(&big, ReviewBadgeKind::LargePatch) && big.additions == 201);
    let shrunk = FileDiffEntry::from_unified_diff(
        "src/s.rs",
        format!("@@ -1,35 +1 @@\n{}+kept\n", lines_of('-', 35)),
    );
    assert_eq!(shrunk.deletions, 35);
    assert!(shrunk.has_high_deletion() && !big.has_high_deletion());
}

#[test]
fn backend_diff_upgrades_a_written_overwrite_into_the_real_diff() {
    let mut files = vec![FileDiffEntry::from_written_content(
        "src/lib.rs".into(),
        "fresh\n".into(),
    )];
    assert!(files[0].is_new_file);
    let unified = format!(
        "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,40 +1 @@\n{}+fresh\n",
        lines_of('-', 40)
    );
    merge_backend_diff_entries(
        &mut files,
        backend(&[("/work/repo/src/lib.rs", "modified")], &unified),
    );
    assert_eq!(files.len(), 1);
    let f = &files[0];
    assert_eq!(f.status, FileStatus::Modified);
    assert!(!f.is_new_file && f.new_file_content.is_none());
    assert_eq!((f.additions, f.deletions), (1, 40));
    assert!(f.has_high_deletion() && f.deletions == 40);
    assert!(f.diff.contains("@@ -1,40 +1 @@"));
}

#[test]
fn backend_diff_inserts_unknown_files_and_marks_deletes() {
    let mut files = vec![FileDiffEntry::from_written_content(
        "tests/old.rs".into(),
        "x\n".into(),
    )];
    let unified = concat!(
        "diff --git a/tests/old.rs b/tests/old.rs\n--- a/tests/old.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n",
        "diff --git a/README.md b/README.md\nnew file mode 100644\n--- /dev/null\n+++ b/README.md\n@@ -0,0 +1 @@\n+hi\n",
    );
    merge_backend_diff_entries(
        &mut files,
        backend(
            &[("tests/old.rs", "deleted"), ("README.md", "added")],
            unified,
        ),
    );
    let order: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(order, ["tests/old.rs", "README.md"]);
    assert_eq!(files[0].status, FileStatus::Deleted);
    assert!(!files[0].is_new_file && has_badge(&files[0], ReviewBadgeKind::DeletedTests));
    assert_eq!(
        (files[1].status, files[1].is_new_file),
        (FileStatus::Added, true)
    );
}

#[test]
fn backend_diff_keeps_a_pure_new_file_write() {
    let mut files = vec![FileDiffEntry::from_written_content(
        "src/n.rs".into(),
        "a\n".into(),
    )];
    let unified = "--- /dev/null\n+++ b/src/n.rs\n@@ -0,0 +1 @@\n+a\n";
    merge_backend_diff_entries(&mut files, backend(&[("src/n.rs", "added")], unified));
    assert!(files[0].is_new_file && files[0].new_file_content.is_some());
}

#[test]
fn backend_added_restores_new_file_status_after_write_then_edit() {
    let mut entry = FileDiffEntry::from_written_content("src/x.rs".into(), "a\n".into());
    entry.append_diff("@@ -1 +1,2 @@\n a\n+b\n");
    let mut files = vec![entry];
    assert_eq!(files[0].status, FileStatus::Modified);
    let unified = "diff --git a/src/x.rs b/src/x.rs\nnew file mode 100644\n--- /dev/null\n+++ b/src/x.rs\n@@ -0,0 +1,2 @@\n+a\n+b\n";
    merge_backend_diff_entries(
        &mut files,
        backend(&[("/work/repo/src/x.rs", "added")], unified),
    );
    assert_eq!(files.len(), 1);
    let f = &files[0];
    assert_eq!((f.status, f.is_new_file), (FileStatus::Added, true));
    assert_eq!((f.additions, f.deletions), (2, 0));
    assert!(f.diff.contains("--- /dev/null"));
}
