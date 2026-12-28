//! Key chords and their specs, such as `ctrl+shift+l` or `ctrl+x t`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::KeymapError;

/// A key with its modifiers, normalized: an upper-case letter is its lower-case letter with shift, shift on
/// another printable character is dropped, and back-tab is shift+tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    /// The key.
    pub code: KeyCode,
    /// Its modifiers: control, alt, shift and super only.
    pub mods: KeyModifiers,
}

/// Normalize macOS US-keyboard Option-composed characters to their ASCII base key when `ALT`
/// (without `CONTROL`) is held, so `alt+*` chords work on terminals that report
/// `ALT` plus the composed glyph. Never called when `ALT` is absent.
fn normalize_macos_alt_chord_char(c: char) -> char {
    match c {
        '√' => 'v',
        'ø' => 'o',
        'ß' => 's',
        '˚' => 'k',
        '∆' => 'j',
        '∫' => 'b',
        'ƒ' => 'f',
        '∂' => 'd',
        '†' => 't',
        '¨' => 'u',
        '¬' => 'l',
        'ç' => 'c',
        other => other,
    }
}

impl Chord {
    /// The chord a key event is.
    pub fn from_event(event: &KeyEvent) -> Chord {
        let code = if event.modifiers.contains(KeyModifiers::ALT)
            && !event.modifiers.contains(KeyModifiers::CONTROL)
        {
            match event.code {
                KeyCode::Char(c) => KeyCode::Char(normalize_macos_alt_chord_char(c)),
                other => other,
            }
        } else {
            event.code
        };
        Chord::new(code, event.modifiers)
    }

    /// A chord, normalized.
    pub fn new(code: KeyCode, mods: KeyModifiers) -> Chord {
        let mut mods = mods
            & (KeyModifiers::CONTROL
                | KeyModifiers::ALT
                | KeyModifiers::SHIFT
                | KeyModifiers::SUPER);
        let code = match code {
            KeyCode::BackTab => {
                mods |= KeyModifiers::SHIFT;
                KeyCode::Tab
            }
            KeyCode::Char(c) if c.is_ascii_uppercase() => {
                mods |= KeyModifiers::SHIFT;
                KeyCode::Char(c.to_ascii_lowercase())
            }
            KeyCode::Char(c) if !c.is_ascii_alphabetic() => {
                mods -= KeyModifiers::SHIFT;
                KeyCode::Char(c)
            }
            code => code,
        };
        Chord { code, mods }
    }

    /// Parse a key spec: modifiers joined by +, then the key, such as `ctrl+shift+l`, `alt+enter` or
    /// `pageup`. The modifiers are ctrl, alt (opt), shift and cmd (super).
    pub fn parse(spec: &str) -> Option<Chord> {
        let spec = spec.trim();
        let (mods_part, key) = match spec.rfind('+') {
            Some(i) if i + 1 < spec.len() => (&spec[..i], &spec[i + 1..]),
            Some(_) => return None,
            None => ("", spec),
        };
        let mut mods = KeyModifiers::NONE;
        for m in mods_part.split('+').filter(|m| !m.is_empty()) {
            mods |= match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => KeyModifiers::CONTROL,
                "alt" | "opt" | "option" => KeyModifiers::ALT,
                "shift" => KeyModifiers::SHIFT,
                "cmd" | "super" => KeyModifiers::SUPER,
                _ => return None,
            };
        }
        let code = match key.to_ascii_lowercase().as_str() {
            "enter" | "return" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => KeyCode::Tab,
            "backspace" => KeyCode::Backspace,
            "delete" | "del" => KeyCode::Delete,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" => KeyCode::PageUp,
            "pagedown" => KeyCode::PageDown,
            "space" => KeyCode::Char(' '),
            other => {
                if let Some(num) = other
                    .strip_prefix('f')
                    .and_then(|rest| rest.parse::<u8>().ok())
                    .filter(|n| (1..=24).contains(n))
                {
                    KeyCode::F(num)
                } else {
                    let mut chars = key.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => KeyCode::Char(c),
                        _ => return None,
                    }
                }
            }
        };
        Some(Chord::new(code, mods))
    }
}

/// Parses a space-separated chord sequence such as `ctrl+x t`; the word `leader` stands for `leader`.
///
/// # Errors
///
/// When `spec` is empty, holds a bad key spec, or uses `leader` while none is configured.
pub fn parse_sequence(spec: &str, leader: Option<Chord>) -> Result<Vec<Chord>, KeymapError> {
    let tokens: Vec<&str> = spec.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(KeymapError(format!("bad key spec {spec:?}")));
    }
    let mut chords = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.eq_ignore_ascii_case("leader") {
            let Some(l) = leader else {
                return Err(KeymapError(
                    "key spec uses 'leader' but no leader key is configured".into(),
                ));
            };
            chords.push(l);
        } else {
            chords.push(
                Chord::parse(token).ok_or_else(|| KeymapError(format!("bad key spec {spec:?}")))?,
            );
        }
    }
    Ok(chords)
}

/// A chord as a spec, such as `ctrl+c`.
pub fn describe(chord: Chord) -> String {
    let mut out = String::new();
    for (flag, name) in [
        (KeyModifiers::CONTROL, "ctrl+"),
        (KeyModifiers::ALT, "alt+"),
        (KeyModifiers::SHIFT, "shift+"),
        (KeyModifiers::SUPER, "cmd+"),
    ] {
        if chord.mods.contains(flag) {
            out.push_str(name);
        }
    }
    match chord.code {
        KeyCode::Char(' ') => out.push_str("space"),
        KeyCode::Char(c) => out.push(c),
        KeyCode::Enter => out.push_str("enter"),
        KeyCode::Esc => out.push_str("esc"),
        KeyCode::Tab => out.push_str("tab"),
        KeyCode::Backspace => out.push_str("backspace"),
        KeyCode::Delete => out.push_str("delete"),
        KeyCode::Up => out.push_str("up"),
        KeyCode::Down => out.push_str("down"),
        KeyCode::Left => out.push_str("left"),
        KeyCode::Right => out.push_str("right"),
        KeyCode::Home => out.push_str("home"),
        KeyCode::End => out.push_str("end"),
        KeyCode::PageUp => out.push_str("pageup"),
        KeyCode::PageDown => out.push_str("pagedown"),
        KeyCode::F(n) => out.push_str(&format!("f{n}")),
        other => out.push_str(&format!("{other:?}").to_ascii_lowercase()),
    }
    out
}

/// Format a 1- or 2-chord sequence as space-separated key specs.
pub fn describe_sequence(chords: &[Chord]) -> String {
    chords
        .iter()
        .map(|c| describe(*c))
        .collect::<Vec<_>>()
        .join(" ")
}
