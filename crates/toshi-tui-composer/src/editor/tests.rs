//! Unit tests for the editor's buffer, attachment helpers and Vim layer.

use super::*;

fn editor(text: &str, cursor: usize) -> Editor {
    let mut e = Editor::new();
    e.set(text);
    e.cursor = cursor;
    e
}
fn vim(text: &str, cursor: usize) -> Editor {
    let mut e = editor(text, cursor);
    e.set_editor_mode(EditorMode::Vim);
    e.set_vim_state(VimState::Normal);
    e
}
#[test]
fn repeated_backward_kill_line_joins_and_clears_line_by_line() {
    let mut e = editor("one\ntwo\nthree", 13);
    for want in ["one\ntwo\n", "one\ntwo", "one\n", "one", ""] {
        e.backward_kill_line();
        assert_eq!(e.text(), want);
        assert_eq!(e.cursor, want.chars().count());
    }
    // At the start of the draft it does nothing, and the last kill stays in the ring.
    e.backward_kill_line();
    assert_eq!((e.text().as_str(), e.cursor), ("", 0));
    e.yank();
    assert_eq!(e.text(), "one");

    let mut mid = editor("one\ntwo", 4);
    mid.backward_kill_line();
    assert_eq!((mid.text().as_str(), mid.cursor), ("onetwo", 3));
    mid.yank();
    assert_eq!(mid.text(), "one\ntwo");
}
#[test]
fn undo_stack_is_capped() {
    let mut e = vim("a", 0);
    for _ in 0..(MAX_UNDO + 10) {
        e.insert('b');
        e.cursor = 0;
        e.push_undo();
    }
    assert_eq!(e.undo_stack.len(), MAX_UNDO);
}
