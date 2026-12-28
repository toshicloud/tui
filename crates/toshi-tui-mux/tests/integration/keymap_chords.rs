//! Key specs and the chords key events make.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use toshi_tui_mux::keymap::{Chord, describe, describe_sequence, parse_sequence};

fn chord(spec: &str) -> Chord {
    Chord::parse(spec).expect("a valid spec")
}

#[test]
fn chords_normalize_shift_and_back_tab() {
    assert_eq!(
        Chord::new(KeyCode::BackTab, KeyModifiers::SHIFT),
        Chord::new(KeyCode::Tab, KeyModifiers::SHIFT)
    );
    assert_eq!(
        Chord::new(KeyCode::Char('L'), KeyModifiers::CONTROL),
        chord("ctrl+shift+l")
    );
    assert_eq!(
        Chord::new(KeyCode::Char('?'), KeyModifiers::SHIFT),
        chord("?")
    );
    assert_eq!(Chord::parse("hyper+x"), None);
    assert_eq!(Chord::parse("ctrl+"), None);
}

#[test]
fn key_specs_parse_to_the_chord_a_key_event_makes() {
    for (spec, code, mods) in [
        ("cmd+up", KeyCode::Up, KeyModifiers::SUPER),
        ("ctrl+home", KeyCode::Home, KeyModifiers::CONTROL),
        ("cmd+backspace", KeyCode::Backspace, KeyModifiers::SUPER),
        ("G", KeyCode::Char('G'), KeyModifiers::SHIFT),
        ("G", KeyCode::Char('G'), KeyModifiers::NONE),
        ("$", KeyCode::Char('$'), KeyModifiers::SHIFT),
        ("$", KeyCode::Char('$'), KeyModifiers::NONE),
        ("/", KeyCode::Char('/'), KeyModifiers::NONE),
        ("space", KeyCode::Char(' '), KeyModifiers::NONE),
        ("alt+]", KeyCode::Char(']'), KeyModifiers::ALT),
        ("alt+[", KeyCode::Char('['), KeyModifiers::ALT),
        ("shift+tab", KeyCode::BackTab, KeyModifiers::SHIFT),
        ("f12", KeyCode::F(12), KeyModifiers::NONE),
    ] {
        assert_eq!(
            chord(spec),
            Chord::from_event(&KeyEvent::new(code, mods)),
            "{spec} vs {code:?}+{mods:?}"
        );
    }
    // An upper-case letter is its lower-case letter with shift, so it differs from the bare letter.
    assert_ne!(chord("G"), chord("g"));
    assert_eq!(chord("G"), chord("shift+g"));
}

#[test]
fn sequences_parse_describe_and_expand_the_leader() {
    let leader = chord("ctrl+x");
    let sequence = parse_sequence("leader shift+pageup", Some(leader)).expect("parses");
    assert_eq!(sequence, [leader, chord("shift+pageup")]);
    assert_eq!(describe_sequence(&sequence), "ctrl+x shift+pageup");
    for spec in ["opt+g", "ctrl+space", "f5", "esc", "cmd+shift+z"] {
        assert_eq!(chord(&describe(chord(spec))), chord(spec), "{spec}");
    }
    let error = parse_sequence("leader t", None).expect_err("no leader configured");
    assert!(error.to_string().contains("no leader"), "{error}");
    assert!(parse_sequence("  ", None).is_err());
    assert!(parse_sequence("ctrl+x hyper+y", None).is_err());
}
