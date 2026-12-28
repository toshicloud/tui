//! The keymap help rows of each workspace mux preset, `(shortcut, description)`, plus
//! [`super::MuxKeyRouter`] help and claim helpers and macOS Option normalization.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::chord::{Chord, describe_sequence};
use super::presets::{MuxCommand, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter, MuxPreset};

/// Zellij's modal keys; its `ctrl+x` quick leader adds [`LEADER_HELP`].
pub(super) const ZELLIJ_HELP: &[(&str, &str)] = &[
    ("ctrl+p", "Pane mode (sticky)"),
    ("pane h j k l / arrows", "Focus left / down / up / right"),
    ("pane p", "Focus the next pane"),
    (
        "pane n / r / d / u / L",
        "Split auto / right / down / top / left",
    ),
    ("pane s", "New pane stacked on the focused one"),
    ("pane x / f", "Close / zoom the focused pane"),
    ("ctrl+t", "Tab mode (sticky)"),
    ("tab h l / left right", "Previous / next tab"),
    ("tab tab", "Last shown tab"),
    ("tab n / x", "New / close tab"),
    ("tab r", "Rename active tab"),
    ("tab b", "Break the focused pane into a new tab"),
    ("tab 1..9", "Show tab 1..9"),
    ("ctrl+n", "Resize mode (sticky)"),
    ("pane ? / tab ?", "Show the keymap help"),
    ("esc / enter / mode key", "Back to normal"),
];

/// The `leader` preset's prefix, also `zellij`'s quick leader.
pub(super) const LEADER_HELP: &[(&str, &str)] = &[
    ("ctrl+x / ctrl+space", "Arm the mux prefix"),
    ("ctrl+x ctrl+x", "Send ctrl+x to the focused pane"),
    ("prefix | / v", "Split right"),
    ("prefix - / s", "Split down"),
    ("prefix _ / ^", "Split top"),
    ("prefix \\", "Split left"),
    ("prefix h j k l / arrows", "Focus left / down / up / right"),
    ("prefix H J K L", "Resize left / down / up / right"),
    ("prefix r", "Enter resize mode"),
    ("prefix z / x", "Zoom / close the focused pane"),
    ("prefix c / 1..9", "New tab / show tab 1..9"),
    ("prefix ,", "Rename active tab"),
    ("prefix n / p", "Next / previous tab"),
    ("prefix { < / ] } >", "Previous / next pane of the stack"),
    ("prefix w", "Open workspace & command palette"),
    ("prefix ?", "Show the keymap help"),
    ("prefix esc", "Drop the prefix"),
];

/// tmux's prefix.
pub(super) const TMUX_HELP: &[(&str, &str)] = &[
    ("ctrl+b / ctrl+space", "Arm the mux prefix"),
    ("ctrl+b ctrl+b", "Send ctrl+b to the focused pane"),
    ("prefix % / \"", "Split right / down"),
    ("prefix ^ / \\", "Split top / left"),
    ("prefix h j k l / arrows", "Focus left / down / up / right"),
    ("prefix o", "Focus the next pane"),
    ("prefix z / x", "Zoom / close the focused pane"),
    ("prefix c / &", "New / close tab"),
    ("prefix ,", "Rename active tab"),
    ("prefix 1..9 / 0", "Show tab 1..9 / 10"),
    ("prefix n / p", "Next / previous tab"),
    ("prefix r", "Enter resize mode"),
    ("prefix w", "Open workspace & command palette"),
    ("prefix ?", "Show the keymap help"),
    ("prefix esc", "Drop the prefix"),
];

/// The sticky resize mode every preset shares.
pub(super) const RESIZE_HELP: &[(&str, &str)] = &[
    ("resize h j k l / arrows", "Resize left / down / up / right"),
    ("resize + = / - _ H J K L", "Grow / shrink the focused pane"),
    ("resize esc / enter / ctrl+n", "Leave resize mode"),
];

/// The zero-prefix `alt+*` layer of `zellij` and `leader`.
pub(super) const DIRECT_ALT_HELP: &[(&str, &str)] = &[
    (
        "alt+h l / alt+left right",
        "Focus left / right, past the edge the previous / next tab",
    ),
    ("alt+j k / alt+down up", "Focus down / up"),
    ("alt+n", "Split auto"),
    ("alt+|", "Split right"),
    ("alt+1..9", "Show tab 1..9"),
    ("alt+[ / alt+]", "Previous / next tab"),
    ("alt+z", "Zoom the focused pane"),
    ("alt+= + / alt+- _", "Grow / shrink the focused pane"),
];

impl MuxKeyRouter {
    /// `(shortcut, description)` rows for the keymap help of a preset.
    pub fn help_rows(preset: MuxPreset, direct_alt: bool) -> Vec<(&'static str, &'static str)> {
        let (mut rows, lock) = match preset {
            MuxPreset::Zellij => ([ZELLIJ_HELP, LEADER_HELP].concat(), "ctrl+g / ctrl+]"),
            MuxPreset::Leader => (LEADER_HELP.to_vec(), "ctrl+]"),
            MuxPreset::Tmux => (TMUX_HELP.to_vec(), "ctrl+]"),
        };
        rows.extend_from_slice(RESIZE_HELP);
        rows.push((
            "ctrl+tab / ctrl+shift+tab",
            "Cycle next / previous pane (or tab on a single-pane tab)",
        ));
        rows.push((
            "ctrl+shift+p / prefix w",
            "Open workspace & command palette (switch tabs/panes)",
        ));
        rows.push(("alt+?", "Show the keymap help"));
        rows.push((lock, "Lock or unlock the focused pane (any mode)"));
        if direct_alt && preset != MuxPreset::Tmux {
            rows.extend_from_slice(DIRECT_ALT_HELP);
        }
        rows
    }

    /// Active preset `(shortcut, description)` rows (omitting single-command rows the user unbound), one row
    /// per key of the app's own commands, then the user overrides; plugin bindings are left out.
    pub fn preset_help_rows(&self) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = Self::help_rows(self.preset(), self.direct_alt())
            .into_iter()
            .filter(|&(k, _)| {
                help_row_command(k).is_none_or(|cmd| !self.overrides().is_unbound(&cmd))
            })
            .map(|(k, d)| (k.to_owned(), d.to_owned()))
            .collect();
        for action in self.custom_actions() {
            if self.overrides().is_unbound(&action.command()) {
                continue;
            }
            let shown = |mode| mode != MuxKeyMode::Normal || self.direct_alt();
            rows.extend(
                action
                    .keys
                    .iter()
                    .filter(|key| key.preset == self.preset() && shown(key.mode))
                    .map(|key| (key.label(), action.description.clone())),
            );
        }
        rows.extend(self.overrides().help_rows(self.custom_actions()));
        rows
    }

    /// [`Self::preset_help_rows`] and the plugin bindings.
    pub fn active_help_rows(&self) -> Vec<(String, String)> {
        let mut rows = self.preset_help_rows();
        for pb in self.plugin_bindings() {
            let label = if pb.binding.trim().is_empty() {
                pb.action.as_str()
            } else {
                pb.binding.trim()
            };
            rows.push((
                describe_sequence(&pb.chords),
                format!("{} ({})", label, pb.plugin_id),
            ));
        }
        rows
    }

    /// Whether `chords` (1 or 2 chords) collides with a built-in binding of `preset`.
    pub fn is_builtin_claimed(preset: MuxPreset, direct_alt: bool, chords: &[Chord]) -> bool {
        Self::new(preset, direct_alt).claims(chords)
    }

    /// Whether `chords` (1 or 2 chords) collides with a built-in binding of the active preset or a key of
    /// the app's own commands. A sticky mode's key is taken together with everything after it; only an armed
    /// prefix has free second keys. User overrides are not consulted.
    pub fn claims(&self, chords: &[Chord]) -> bool {
        let Some(&first) = chords.first() else {
            return false;
        };
        let press = |mode, chord: Chord| {
            self.route_with_custom(mode, KeyEvent::new(chord.code, chord.mods))
        };
        let (mode, outcome) = press(MuxKeyMode::Normal, first);
        match chords {
            [_] => outcome != MuxKeyOutcome::PassThrough,
            [_, second] => match outcome {
                MuxKeyOutcome::PassThrough => false,
                MuxKeyOutcome::ModeChanged(MuxKeyMode::PrefixArmed) => {
                    press(mode, *second).1 != MuxKeyOutcome::PassThrough
                }
                _ => true,
            },
            _ => true,
        }
    }
}

/// Single-command built-in help rows that can be hidden cleanly when unbound via `null`.
fn help_row_command(keys: &str) -> Option<MuxCommand> {
    Some(match keys {
        "pane p" | "prefix o" => MuxCommand::FocusNextPane,
        "tab tab" => MuxCommand::ToggleLastTab,
        "tab b" => MuxCommand::BreakPane,
        "tab r" | "prefix ," => MuxCommand::RenameTab,
        "prefix | / v" | "alt+|" => MuxCommand::SplitRight,
        "prefix - / s" => MuxCommand::SplitDown,
        "prefix _ / ^" => MuxCommand::SplitTop,
        "prefix \\" => MuxCommand::SplitLeft,
        "alt+n" => MuxCommand::SplitAuto,
        "alt+z" => MuxCommand::ZoomPane,
        "prefix w" | "ctrl+shift+p / prefix w" => MuxCommand::OpenCommandPalette,
        "prefix ?" | "pane ? / tab ?" | "alt+?" => MuxCommand::OpenKeymapHelp,
        _ => return None,
    })
}

/// Normalize macOS US-keyboard Option-composed characters to their ASCII base key for `Alt+*` mux
/// shortcuts. Only called when alt is held, never on unmodified typing.
pub(super) fn normalize_macos_alt_mux_char(c: char) -> char {
    match c {
        '˙' => 'h',
        '∆' => 'j',
        '˚' => 'k',
        '¬' => 'l',
        '˜' => 'n',
        'Ω' => 'z',
        '“' => '[',
        '‘' => ']',
        '»' => '|',
        '≠' => '=',
        '–' => '-',
        'ˆ' => 'i',
        '¡' => '1',
        '™' => '2',
        '£' => '3',
        '¢' => '4',
        '∞' => '5',
        '\u{00a7}' => '6',
        '¶' => '7',
        '•' => '8',
        'ª' => '9',
        '¿' => '?',
        other => other,
    }
}

/// `alt+?` across legacy (`Char('?')` + `ALT`), Kitty/CSI-u (`Char('/')` + `ALT|SHIFT`),
/// and macOS Option+Shift+/ (`Char('¿')` + `ALT`).
pub fn is_alt_question(event: &KeyEvent) -> bool {
    let KeyCode::Char(c) = event.code else {
        return false;
    };
    if (event.modifiers - KeyModifiers::SHIFT) != KeyModifiers::ALT {
        return false;
    }
    normalize_macos_alt_mux_char(c) == '?'
        || (c == '/' && event.modifiers.contains(KeyModifiers::SHIFT))
}
