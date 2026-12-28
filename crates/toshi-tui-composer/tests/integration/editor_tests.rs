//! Unit tests for the editor's buffer, attachment helpers and Vim layer.

use crossterm::event::{KeyCode, KeyModifiers};
#[cfg(feature = "attachments")]
use std::fs;
#[cfg(feature = "attachments")]
use std::path::PathBuf;
use toshi_tui_composer::editor::*;
fn editor(text: &str, cursor: usize) -> Editor {
    let mut e = Editor::new();
    e.set(text);
    e.set_cursor(cursor);
    e
}
fn vim(text: &str, cursor: usize) -> Editor {
    let mut e = editor(text, cursor);
    e.set_editor_mode(EditorMode::Vim);
    e.set_vim_state(VimState::Normal);
    e
}
fn press(e: &mut Editor, keys: &str) {
    for c in keys.chars() {
        e.handle_vim_key(KeyCode::Char(c), KeyModifiers::NONE);
    }
}
#[test]
fn kills_go_to_the_ring_and_yank_restores_them() {
    let mut e = editor("hello brave world", 17);
    e.backward_kill_word();
    assert_eq!(e.text(), "hello brave ");
    e.yank();
    assert_eq!(e.text(), "hello brave world");
    e.beginning_of_line();
    e.kill_line();
    assert_eq!(e.text(), "");
    e.yank();
    assert_eq!(e.text(), "hello brave world");
}
#[test]
fn unix_word_rubout_stops_at_whitespace_and_backward_kill_word_at_punctuation() {
    let mut a = editor("run foo-bar", 11);
    a.unix_word_rubout();
    assert_eq!(a.text(), "run ");
    // Twin: the word-boundary kill keeps the part before the dash.
    let mut b = editor("run foo-bar", 11);
    b.backward_kill_word();
    assert_eq!(b.text(), "run foo-");
}
#[test]
fn up_and_down_keep_the_column() {
    let mut e = editor("abcdef\nxy\nlonger line", 4);
    e.next_line();
    assert_eq!(e.line_col(), (1, 2));
    e.next_line();
    assert_eq!(e.line_col(), (2, 2));
    e.previous_line();
    e.previous_line();
    assert_eq!(e.line_col(), (0, 2));
    e.previous_line();
    assert_eq!(e.line_col(), (0, 2));
}
#[test]
fn buffer_motions_go_to_the_start_and_end_of_the_whole_draft() {
    let mut e = editor("first line\nsecond line\nthird line", 15);
    e.beginning_of_buffer();
    assert_eq!(e.line_col(), (0, 0));
    e.end_of_buffer();
    assert_eq!(e.line_col(), (2, 10));
}
#[test]
fn ctrl_u_kills_to_the_line_start_and_ctrl_k_to_its_end() {
    let mut e = editor("one\ntwo three", 8);
    e.backward_kill_line();
    assert_eq!(e.text(), "one\nthree");
    e.kill_line();
    assert_eq!(e.text(), "one\n");
}
#[test]
fn transposes_and_case_changes() {
    let mut e = editor("ab", 2);
    e.transpose_chars();
    assert_eq!(e.text(), "ba");
    let mut w = editor("one two", 3);
    w.transpose_words();
    assert_eq!(w.text(), "two one");
    let mut u = editor("make it loud", 5);
    u.upcase_word();
    assert_eq!(u.text(), "make IT loud");
    let mut c = editor("hELLO", 0);
    c.capitalize_word();
    assert_eq!(c.text(), "Hello");
    let mut d = editor("QUIET", 0);
    d.downcase_word();
    assert_eq!(d.text(), "quiet");
}
#[test]
fn a_paste_keeps_its_newlines() {
    let mut e = Editor::new();
    e.insert_str("a\r\nb\rc");
    assert_eq!(e.lines(), vec!["a", "b", "c"]);
}
#[cfg(feature = "attachments")]
#[test]
fn parse_pasted_path_handles_uris_quotes_escapes_and_rejects_plain_text() {
    assert_eq!(
        parse_pasted_path("/tmp/photo.png"),
        Some(PathBuf::from("/tmp/photo.png"))
    );
    assert_eq!(
        parse_pasted_path("file:///tmp/my%20photo.png"),
        Some(PathBuf::from("/tmp/my photo.png"))
    );
    assert_eq!(
        parse_pasted_path("'/tmp/my photo.png'"),
        Some(PathBuf::from("/tmp/my photo.png"))
    );
    assert_eq!(
        parse_pasted_path(r"/tmp/my\ photo.png"),
        Some(PathBuf::from("/tmp/my photo.png"))
    );
    assert_eq!(parse_pasted_path("just normal text"), None);
    assert_eq!(parse_pasted_path("/a\n/b"), None);
    assert_eq!(parse_pasted_path("file://relative/path.png"), None);
    assert_eq!(
        parse_pasted_path("file://localhost/tmp/photo.png"),
        Some(PathBuf::from("/tmp/photo.png"))
    );
}
#[cfg(feature = "attachments")]
#[test]
fn attachment_from_path_detects_png_and_regular_files_and_sanitizes_chip() {
    let dir = std::env::temp_dir().join(format!("toshi-att-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let png_path = dir.join("shot.png");
    let png_bytes = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
    fs::write(&png_path, png_bytes).unwrap();
    let img = attachment_from_path(&png_path).unwrap();
    assert!(matches!(
        &img.kind,
        AttachmentKind::Image { media_type, data }
            if media_type == "image/png" && data == &png_bytes
    ));
    assert_eq!(img.chip_text(), "[img: shot.png (12 B)]");

    let txt_path = dir.join("notes.rs");
    fs::write(&txt_path, "fn main() {}").unwrap();
    let file = attachment_from_path(&txt_path).unwrap();
    assert!(matches!(&file.kind, AttachmentKind::File { .. }));
    assert_eq!(file.chip_text(), "[file: notes.rs]");

    // Directory is rejected.
    assert!(attachment_from_path(&dir).is_err());

    // Malicious label is sanitized.
    let bad = Attachment {
        label: "evil\u{202E}⏺\x1b[31m.png".into(),
        size_bytes: 10,
        kind: AttachmentKind::File {
            path: "/tmp/x".into(),
        },
    };
    let chip = bad.chip_text();
    assert!(!chip.contains('\u{202E}'));
    assert!(!chip.contains('⏺'));
    assert!(!chip.contains('\x1b'));

    let _ = fs::remove_dir_all(&dir);
}
#[cfg(feature = "attachments")]
#[test]
fn editor_replace_range_line_checks_and_attachment_cap() {
    let mut e = editor("check @ap please", 9);
    e.replace_range(6, 9, "@src/app.rs ");
    assert_eq!(e.text(), "check @src/app.rs  please");
    assert!(e.on_first_line());
    assert!(e.on_last_line());

    let mut ml = editor("line1\nline2", 2);
    assert!(ml.on_first_line());
    assert!(!ml.on_last_line());
    ml.next_line();
    assert!(!ml.on_first_line());
    assert!(ml.on_last_line());

    for i in 0..MAX_ATTACHMENTS {
        e.push_attachment(Attachment {
            label: format!("f{i}.txt"),
            size_bytes: 1,
            kind: AttachmentKind::File {
                path: format!("/tmp/f{i}.txt"),
            },
        })
        .unwrap();
    }
    assert!(
        e.push_attachment(Attachment {
            label: "overflow.txt".into(),
            size_bytes: 1,
            kind: AttachmentKind::File {
                path: "/tmp/overflow.txt".into(),
            },
        })
        .is_err()
    );
    assert!(e.remove_last_attachment().is_some());
    assert_eq!(e.attachments().len(), MAX_ATTACHMENTS - 1);

    // Oversized inline image is rejected by push_attachment.
    assert!(
        e.push_attachment(Attachment {
            label: "huge.png".into(),
            size_bytes: MAX_IMAGE_BYTES + 1,
            kind: AttachmentKind::Image {
                media_type: "image/png".into(),
                data: vec![0u8; (MAX_IMAGE_BYTES as usize) + 1],
            },
        })
        .is_err()
    );
}
#[test]
fn editor_mode_parses_and_names_itself() {
    assert_eq!(EditorMode::from_str_opt("vim"), Some(EditorMode::Vim));
    assert_eq!(EditorMode::from_str_opt(" VIM "), Some(EditorMode::Vim));
    assert_eq!(
        EditorMode::from_str_opt("default"),
        Some(EditorMode::Default)
    );
    assert_eq!(EditorMode::from_str_opt("emacs"), None);
    assert_eq!(EditorMode::Vim.as_str(), "vim");
    assert_eq!(EditorMode::Default.as_str(), "default");
    assert_eq!(EditorMode::default(), EditorMode::Default);
}
#[test]
fn default_mode_never_handles_vim_keys() {
    let mut e = editor("abc", 1);
    assert_eq!(e.vim_state(), None);
    assert_eq!(e.vim_badge(), None);
    for code in [
        KeyCode::Char('x'),
        KeyCode::Esc,
        KeyCode::Enter,
        KeyCode::Char('d'),
    ] {
        assert_eq!(
            e.handle_vim_key(code, KeyModifiers::NONE),
            VimKeyResult::PassThrough
        );
    }
    assert_eq!(e.text(), "abc");
    assert_eq!(e.cursor(), 1);
}
#[test]
fn undo_after_the_first_vim_insert_session_restores_the_empty_draft() {
    let mut e = Editor::new();
    e.set_editor_mode(EditorMode::Vim);
    assert_eq!(
        e.vim_state(),
        Some(VimState::Insert),
        "Vim starts in Insert"
    );
    for c in "abc".chars() {
        assert_eq!(
            e.handle_vim_key(KeyCode::Char(c), KeyModifiers::NONE),
            VimKeyResult::PassThrough
        );
        e.insert(c);
    }
    e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(e.vim_state(), Some(VimState::Normal));
    e.handle_vim_key(KeyCode::Char('u'), KeyModifiers::NONE);
    assert_eq!(e.text(), "", "one u undoes the whole Insert session");
    // Twin: a later Insert session is its own undo step.
    e.handle_vim_key(KeyCode::Char('i'), KeyModifiers::NONE);
    e.insert_str("xy");
    e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE);
    e.handle_vim_key(KeyCode::Char('a'), KeyModifiers::NONE);
    e.insert('z');
    e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(e.text(), "xyz");
    e.handle_vim_key(KeyCode::Char('u'), KeyModifiers::NONE);
    assert_eq!(e.text(), "xy");
    e.handle_vim_key(KeyCode::Char('u'), KeyModifiers::NONE);
    assert_eq!(e.text(), "");
}
#[test]
fn vim_badge_follows_state() {
    let mut e = Editor::new();
    e.set_editor_mode(EditorMode::Vim);
    assert_eq!(e.vim_state(), Some(VimState::Insert));
    assert_eq!(e.vim_badge(), Some("INS"));
    e.set_vim_state(VimState::Normal);
    assert_eq!(e.vim_badge(), Some("NOR"));
    e.set_vim_state(VimState::Visual { anchor: 0 });
    assert_eq!(e.vim_badge(), Some("VIS"));
    e.set_editor_mode(EditorMode::Default);
    assert_eq!(e.vim_badge(), None);
}
#[test]
fn esc_and_passthrough_keys_follow_the_mode() {
    let mut e = editor("abc", 3);
    e.set_editor_mode(EditorMode::Vim);
    // Insert: ordinary keys and Enter pass through; Esc is handled and steps the cursor back.
    assert_eq!(
        e.handle_vim_key(KeyCode::Char('z'), KeyModifiers::NONE),
        VimKeyResult::PassThrough
    );
    assert_eq!(
        e.handle_vim_key(KeyCode::Enter, KeyModifiers::NONE),
        VimKeyResult::PassThrough
    );
    assert_eq!(
        e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE),
        VimKeyResult::Handled
    );
    assert_eq!(e.vim_state(), Some(VimState::Normal));
    assert_eq!(e.cursor(), 2);
    // Normal: Esc without a pending operator, Enter and Ctrl keys pass through.
    assert_eq!(
        e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE),
        VimKeyResult::PassThrough
    );
    assert_eq!(
        e.handle_vim_key(KeyCode::Enter, KeyModifiers::NONE),
        VimKeyResult::PassThrough
    );
    for c in ['c', 'd', 'x', 'o'] {
        assert_eq!(
            e.handle_vim_key(KeyCode::Char(c), KeyModifiers::CONTROL),
            VimKeyResult::PassThrough
        );
    }
    assert_eq!(e.text(), "abc");
    // A pending operator is cancelled by Esc, which is then handled.
    press(&mut e, "d");
    assert_eq!(
        e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE),
        VimKeyResult::Handled
    );
    press(&mut e, "d");
    assert_eq!(
        e.text(),
        "abc",
        "a cancelled d must not combine with the next key"
    );
    // Unmapped printable keys are swallowed, not typed.
    assert_eq!(
        e.handle_vim_key(KeyCode::Char('z'), KeyModifiers::NONE),
        VimKeyResult::Handled
    );
    assert_eq!(e.text(), "abc");
    // Visual: Esc returns to Normal.
    press(&mut e, "v");
    assert_eq!(e.vim_state(), Some(VimState::Visual { anchor: 2 }));
    assert_eq!(
        e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE),
        VimKeyResult::Handled
    );
    assert_eq!(e.vim_state(), Some(VimState::Normal));
}
#[test]
fn normal_motions_move_the_cursor() {
    let mut e = vim("hello world foo", 0);
    press(&mut e, "l");
    assert_eq!(e.cursor(), 1);
    press(&mut e, "h");
    assert_eq!(e.cursor(), 0);
    press(&mut e, "h");
    assert_eq!(e.cursor(), 0);
    press(&mut e, "w");
    assert_eq!(e.cursor(), 6);
    press(&mut e, "e");
    assert_eq!(e.cursor(), 10);
    press(&mut e, "b");
    assert_eq!(e.cursor(), 6);
    press(&mut e, "b");
    assert_eq!(e.cursor(), 0);
    press(&mut e, "$");
    assert_eq!(e.cursor(), 14);
    press(&mut e, "l");
    assert_eq!(e.cursor(), 14, "l stays on the last character");
    press(&mut e, "0");
    assert_eq!(e.cursor(), 0);
    e.handle_vim_key(KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(e.cursor(), 1);
    e.handle_vim_key(KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(e.cursor(), 0);

    let mut m = vim("ab\ncdef", 1);
    press(&mut m, "j");
    assert_eq!(m.cursor(), 4);
    press(&mut m, "k");
    assert_eq!(m.cursor(), 1);
    m.handle_vim_key(KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(m.cursor(), 4);
    m.handle_vim_key(KeyCode::Up, KeyModifiers::NONE);
    assert_eq!(m.cursor(), 1);
    let mut long_to_short = vim("abcd\nx", 3);
    press(&mut long_to_short, "j");
    assert_eq!(long_to_short.cursor(), 5);
    // l and $ never cross a newline.
    let mut n = vim("ab\ncd", 0);
    press(&mut n, "$");
    assert_eq!(n.cursor(), 1);
    press(&mut n, "l");
    assert_eq!(n.cursor(), 1);
}
#[test]
fn insert_entry_keys_place_the_cursor() {
    let mut e = vim("abc", 1);
    press(&mut e, "i");
    assert_eq!((e.vim_state(), e.cursor()), (Some(VimState::Insert), 1));
    e.set_vim_state(VimState::Normal);
    press(&mut e, "a");
    assert_eq!((e.vim_state(), e.cursor()), (Some(VimState::Insert), 2));
    e.set_vim_state(VimState::Normal);
    press(&mut e, "I");
    assert_eq!((e.vim_state(), e.cursor()), (Some(VimState::Insert), 0));
    e.set_vim_state(VimState::Normal);
    press(&mut e, "A");
    assert_eq!((e.vim_state(), e.cursor()), (Some(VimState::Insert), 3));

    let mut o = vim("ab\ncd", 0);
    press(&mut o, "o");
    assert_eq!(o.text(), "ab\n\ncd");
    assert_eq!((o.vim_state(), o.cursor()), (Some(VimState::Insert), 3));
    assert!(o.undo());
    assert_eq!(o.text(), "ab\ncd");

    let mut big = vim("ab\ncd", 4);
    press(&mut big, "O");
    assert_eq!(big.text(), "ab\n\ncd");
    assert_eq!((big.vim_state(), big.cursor()), (Some(VimState::Insert), 3));
}
#[test]
fn insert_session_is_one_undo_step() {
    let mut e = vim("abc", 2);
    press(&mut e, "A");
    e.insert('d');
    e.insert('e');
    e.handle_vim_key(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(e.text(), "abcde");
    press(&mut e, "u");
    assert_eq!(e.text(), "abc");
}
#[test]
fn x_p_and_undo_edit_characters() {
    let mut e = vim("abc", 0);
    press(&mut e, "x");
    assert_eq!(e.text(), "bc");
    press(&mut e, "p");
    assert_eq!(e.text(), "bac");
    assert_eq!(e.cursor(), 1);
    press(&mut e, "u");
    assert_eq!(e.text(), "bc");
    press(&mut e, "u");
    assert_eq!(e.text(), "abc");
    assert_eq!(e.cursor(), 0);
    assert!(!e.undo());

    let mut last = vim("ab", 1);
    press(&mut last, "x");
    assert_eq!(last.text(), "a");
    assert_eq!(last.cursor(), 0);
}
#[test]
fn dd_yy_and_linewise_paste() {
    let mut e = vim("one\ntwo\nthree", 5);
    press(&mut e, "dd");
    assert_eq!(e.text(), "one\nthree");
    assert_eq!(e.cursor(), 4);
    press(&mut e, "p");
    assert_eq!(e.text(), "one\nthree\ntwo");
    assert_eq!(e.cursor(), 10);
    press(&mut e, "u");
    assert_eq!(e.text(), "one\nthree");
    press(&mut e, "u");
    assert_eq!(e.text(), "one\ntwo\nthree");

    let mut last = vim("one\ntwo", 5);
    press(&mut last, "dd");
    assert_eq!(last.text(), "one");
    assert_eq!(last.cursor(), 0);
    press(&mut last, "dd");
    assert_eq!(last.text(), "");

    let mut y = vim("one\ntwo", 0);
    press(&mut y, "yy");
    assert_eq!(y.text(), "one\ntwo");
    press(&mut y, "jp");
    assert_eq!(y.text(), "one\ntwo\none");
    assert_eq!(y.cursor(), 8);
}
#[test]
fn word_operators_delete_and_change() {
    let mut dw = vim("hello world", 0);
    press(&mut dw, "dw");
    assert_eq!(dw.text(), "world");
    assert_eq!(dw.vim_state(), Some(VimState::Normal));
    press(&mut dw, "p");
    assert_eq!(dw.text(), "whello orld");

    let mut tail = vim("a\nbc", 0);
    press(&mut tail, "dw");
    assert_eq!(tail.text(), "\nbc", "dw stays on its line");

    let mut cw = vim("hello world", 0);
    press(&mut cw, "cw");
    assert_eq!(cw.text(), " world");
    assert_eq!((cw.vim_state(), cw.cursor()), (Some(VimState::Insert), 0));
    assert!(cw.undo());
    assert_eq!(cw.text(), "hello world");

    let mut ciw = vim("hello world", 8);
    press(&mut ciw, "ciw");
    assert_eq!(ciw.text(), "hello ");
    assert_eq!((ciw.vim_state(), ciw.cursor()), (Some(VimState::Insert), 6));

    let mut diw = vim("hello world", 8);
    press(&mut diw, "diw");
    assert_eq!(diw.text(), "hello ");
    assert_eq!(diw.vim_state(), Some(VimState::Normal));
    assert_eq!(diw.cursor(), 5);
    press(&mut diw, "u");
    assert_eq!(diw.text(), "hello world");
}
#[test]
fn visual_mode_yanks_deletes_and_changes() {
    let mut y = vim("hello world", 0);
    press(&mut y, "vlly");
    assert_eq!(y.vim_state(), Some(VimState::Normal));
    assert_eq!(y.text(), "hello world");
    assert_eq!(y.cursor(), 0);
    press(&mut y, "$p");
    assert_eq!(y.text(), "hello worldhel");

    let mut d = vim("hello world", 0);
    press(&mut d, "vwd");
    assert_eq!(d.text(), "orld");
    assert_eq!(d.vim_state(), Some(VimState::Normal));
    press(&mut d, "u");
    assert_eq!(d.text(), "hello world");

    let mut back = vim("hello", 4);
    press(&mut back, "vhhx");
    assert_eq!(back.text(), "he");

    let mut c = vim("hello world", 6);
    press(&mut c, "vec");
    assert_eq!(c.text(), "hello ");
    assert_eq!(c.vim_state(), Some(VimState::Insert));
    assert_eq!(c.cursor(), 6);
}
#[test]
fn set_cursor_keeps_a_restored_position_and_clamps_past_the_end() {
    let mut e = editor("héllo", 0);
    e.set_cursor(2);
    assert_eq!(e.cursor(), 2, "counted in characters, not bytes");
    e.set_cursor(99);
    assert_eq!(e.cursor(), 5);
    // Twin: an empty draft holds the cursor at 0.
    let mut empty = Editor::new();
    empty.set_cursor(3);
    assert_eq!(empty.cursor(), 0);
}
