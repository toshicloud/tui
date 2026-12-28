//! User keybinding overrides and plugin keybinding entries.
//!
//! Refused with a warning, so a config can never lock the user in: any use of `F10` (the terminal's own menu
//! key), reserved or unmodified character keys, and removing the last lock toggle
//! (`mux.toggle_lock: null`).

use std::collections::HashSet;

use crossterm::event::{KeyCode, KeyModifiers};
use serde_json::Value;

use super::chord::{Chord, describe_sequence, parse_sequence};
use super::custom::MuxCustomAction;
use super::presets::MuxCommand;

/// One user-configured mux keybinding override (1-chord or 2-chord sequence).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MuxOverrideEntry {
    /// One chord, or a two-chord sequence.
    pub chords: Vec<Chord>,
    /// The mux command it invokes.
    pub command: MuxCommand,
}

/// One mux keybinding contributed by a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MuxPluginBinding {
    /// Contributing plugin identifier.
    pub plugin_id: String,
    /// The binding's name, shown in the help; may be empty.
    pub binding: String,
    /// One chord, or a two-chord sequence.
    pub chords: Vec<Chord>,
    /// The action, in whatever form the app and its plugins agreed on.
    pub action: String,
}

/// How [`MuxOverrides::from_json`] reads a config.
#[derive(Clone, Copy, Debug)]
pub struct MuxOverrideOptions<'a> {
    /// The config path the object came from, named in warnings.
    pub path: &'a str,
    /// The chord the word `leader` stands for in a key spec.
    pub leader: Option<Chord>,
    /// The app's own commands, which users may also rebind.
    pub custom_actions: &'a [MuxCustomAction],
}

impl Default for MuxOverrideOptions<'_> {
    /// Path `keymap.mux`, no leader and no app commands.
    fn default() -> Self {
        Self {
            path: "keymap.mux",
            leader: None,
            custom_actions: &[],
        }
    }
}

/// User keybinding overrides, parsed from config.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MuxOverrides {
    /// Explicit chord / 2-chord bindings, checked before plugin and preset bindings.
    pub bindings: Vec<MuxOverrideEntry>,
    /// Commands explicitly unbound via `null` (never contains `ToggleLock` without a replacement).
    pub unbound: HashSet<MuxCommand>,
    /// Non-fatal warnings for entries refused by host-safety or parse guards.
    pub warnings: Vec<String>,
}

/// Canonical `(action_id, MuxCommand, description)` table of the built-in commands.
const MUX_ACTIONS: &[(&str, MuxCommand, &str)] = &[
    ("mux.focus_left", MuxCommand::FocusLeft, "Focus pane left"),
    ("mux.focus_down", MuxCommand::FocusDown, "Focus pane down"),
    ("mux.focus_up", MuxCommand::FocusUp, "Focus pane up"),
    (
        "mux.focus_right",
        MuxCommand::FocusRight,
        "Focus pane right",
    ),
    (
        "mux.focus_next_pane",
        MuxCommand::FocusNextPane,
        "Focus next pane",
    ),
    (
        "mux.focus_prev_pane",
        MuxCommand::FocusCyclePrev,
        "Focus previous pane",
    ),
    (
        "mux.focus_cycle_next",
        MuxCommand::FocusCycleNext,
        "Cycle next pane or tab",
    ),
    (
        "mux.focus_cycle_prev",
        MuxCommand::FocusCyclePrev,
        "Cycle previous pane or tab",
    ),
    ("mux.split_right", MuxCommand::SplitRight, "Split right"),
    ("mux.split_down", MuxCommand::SplitDown, "Split down"),
    ("mux.split_left", MuxCommand::SplitLeft, "Split left"),
    ("mux.split_top", MuxCommand::SplitTop, "Split top"),
    ("mux.split_auto", MuxCommand::SplitAuto, "Split auto"),
    ("mux.zoom_pane", MuxCommand::ZoomPane, "Zoom focused pane"),
    (
        "mux.close_pane",
        MuxCommand::ClosePane,
        "Close focused pane",
    ),
    ("mux.new_tab", MuxCommand::NewTab, "New tab"),
    ("mux.close_tab", MuxCommand::CloseTab, "Close tab"),
    ("mux.rename_tab", MuxCommand::RenameTab, "Rename active tab"),
    ("mux.next_tab", MuxCommand::NextTab, "Next tab"),
    ("mux.prev_tab", MuxCommand::PrevTab, "Previous tab"),
    (
        "mux.toggle_last_tab",
        MuxCommand::ToggleLastTab,
        "Toggle last shown tab",
    ),
    (
        "mux.break_pane",
        MuxCommand::BreakPane,
        "Break pane into a new tab",
    ),
    (
        "mux.toggle_lock",
        MuxCommand::ToggleLock,
        "Lock or unlock focused pane",
    ),
    (
        "mux.open_keymap_help",
        MuxCommand::OpenKeymapHelp,
        "Open mux keymap help",
    ),
    (
        "mux.open_command_palette",
        MuxCommand::OpenCommandPalette,
        "Open workspace & command palette",
    ),
];

/// Map a stable snake-case `mux.*` action ID to its command: a built-in one, else one of `custom`.
pub fn mux_command_from_id(id: &str, custom: &[MuxCustomAction]) -> Option<MuxCommand> {
    let trimmed = id.trim();
    MUX_ACTIONS
        .iter()
        .find_map(|(action_id, cmd, _)| (*action_id == trimmed).then(|| cmd.clone()))
        .or_else(|| {
            let id = trimmed.strip_prefix("mux.")?;
            let action = custom.iter().find(|action| action.id == id)?;
            Some(action.command())
        })
}

/// Human-readable description for a command shown in keymap help rows; `custom` describes the app's own.
pub fn mux_command_description<'a>(command: &MuxCommand, custom: &'a [MuxCustomAction]) -> &'a str {
    if let MuxCommand::Custom(id) = command
        && let Some(action) = custom.iter().find(|action| action.id == *id)
    {
        return &action.description;
    }
    MUX_ACTIONS
        .iter()
        .find_map(|(_, cmd, desc)| (cmd == command).then_some(*desc))
        .unwrap_or("Mux command")
}

/// Whether `chords` is refused by the host-safety rules:
/// - length must be 1 or 2
/// - `F10` (with any modifiers) is always reserved, as the terminal's own menu key
/// - `ctrl+c`, `ctrl+d`, `esc`, `enter`, `tab`, `backspace` are reserved
/// - the first chord may not be an unmodified printable key
fn mux_override_refusal(chords: &[Chord]) -> Option<&'static str> {
    if chords.is_empty() || chords.len() > 2 {
        return Some("mux keybinding must be 1 or 2 chords");
    }
    if chords.iter().any(|c| c.code == KeyCode::F(10)) {
        return Some("F10 is reserved for terminal host escape");
    }
    if chords.iter().any(|c| is_mux_reserved_chord(*c)) {
        return Some("reserved host key (ctrl+c, ctrl+d, esc, enter, tab, backspace)");
    }
    let first = chords[0];
    if is_unmodified_char(first) {
        return Some("mux keybinding must start with ctrl, alt, cmd, or a non-character key");
    }
    None
}

fn is_mux_reserved_chord(chord: Chord) -> bool {
    match chord.code {
        KeyCode::F(10) | KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace => true,
        KeyCode::Tab => chord.mods.is_empty(),
        KeyCode::Char('c' | 'd') => chord.mods.contains(KeyModifiers::CONTROL),
        _ => false,
    }
}

fn is_unmodified_char(chord: Chord) -> bool {
    matches!(chord.code, KeyCode::Char(_)) && (chord.mods - KeyModifiers::SHIFT).is_empty()
}

impl MuxOverrides {
    /// Parse a JSON object (`{ "<action_id>": ["<spec>", ...] | null }`).
    /// Host-safety violations (`F10`, removing the last `mux.toggle_lock`, unmodified character keys) and
    /// malformed entries are refused with warnings; the rest applies.
    pub fn from_json(value: &Value, options: &MuxOverrideOptions<'_>) -> Self {
        let path = options.path;
        let mut out = Self::default();
        let Some(obj) = value.as_object() else {
            out.warnings.push(format!("{path} must be an object"));
            return out;
        };
        for (action_id, specs) in obj {
            let Some(command) = mux_command_from_id(action_id, options.custom_actions) else {
                out.warnings
                    .push(format!("unknown mux action {action_id:?} in {path}"));
                continue;
            };
            if specs.is_null() {
                if command == MuxCommand::ToggleLock {
                    out.warnings.push(format!(
                        "refused {path}.mux.toggle_lock: null (at least one lock toggle must remain active)"
                    ));
                    continue;
                }
                out.bindings.retain(|b| b.command != command);
                out.unbound.insert(command);
                continue;
            }
            let Some(arr) = specs.as_array() else {
                out.warnings.push(format!(
                    "{path}.{action_id} must be an array of key specs or null"
                ));
                continue;
            };
            if arr.is_empty() {
                if command == MuxCommand::ToggleLock {
                    out.warnings.push(format!(
                        "refused empty {path}.mux.toggle_lock (at least one lock toggle must remain active)"
                    ));
                    continue;
                }
                out.bindings.retain(|b| b.command != command);
                out.unbound.insert(command);
                continue;
            }
            let mut valid_for_action: Vec<Vec<Chord>> = Vec::new();
            for item in arr {
                let Some(spec) = item.as_str() else {
                    out.warnings.push(format!(
                        "{path}.{action_id} contains non-string key spec {item}"
                    ));
                    continue;
                };
                let chords = match parse_sequence(spec, options.leader) {
                    Ok(chords) => chords,
                    Err(err) => {
                        out.warnings
                            .push(format!("{path}.{action_id}: ignored {spec:?} ({})", err.0));
                        continue;
                    }
                };
                if let Some(reason) = mux_override_refusal(&chords) {
                    out.warnings
                        .push(format!("{path}.{action_id}: refused {spec:?} ({reason})"));
                    continue;
                }
                if command == MuxCommand::ToggleLock && chords.len() != 1 {
                    out.warnings.push(format!(
                        "{path}.mux.toggle_lock: refused {spec:?} (lock toggle must be a single chord)"
                    ));
                    continue;
                }
                valid_for_action.push(chords);
            }
            if valid_for_action.is_empty() {
                if command == MuxCommand::ToggleLock {
                    out.warnings.push(format!(
                        "{path}.mux.toggle_lock had no valid chords; keeping built-in lock toggle"
                    ));
                }
                continue;
            }
            out.unbound.remove(&command);
            out.bindings.retain(|b| b.command != command);
            for chords in valid_for_action {
                // Later explicit binding on the same chord sequence replaces any earlier one.
                out.bindings.retain(|b| b.chords != chords);
                out.bindings.push(MuxOverrideEntry {
                    chords,
                    command: command.clone(),
                });
            }
        }
        out
    }

    /// Whether a command's preset keys were explicitly unbound via `null`.
    pub fn is_unbound(&self, command: &MuxCommand) -> bool {
        if *command == MuxCommand::ToggleLock {
            return false;
        }
        match command {
            MuxCommand::FocusLeftOrPrevTab => {
                self.unbound.contains(&MuxCommand::FocusLeft)
                    || self.unbound.contains(&MuxCommand::FocusLeftOrPrevTab)
            }
            MuxCommand::FocusRightOrNextTab => {
                self.unbound.contains(&MuxCommand::FocusRight)
                    || self.unbound.contains(&MuxCommand::FocusRightOrNextTab)
            }
            MuxCommand::FocusCycleNext => {
                self.unbound.contains(&MuxCommand::FocusCycleNext)
                    || self.unbound.contains(&MuxCommand::FocusNextPane)
            }
            other => self.unbound.contains(other),
        }
    }

    /// Match an exact 1- or 2-chord sequence against user overrides.
    pub fn match_exact(&self, chords: &[Chord]) -> Option<MuxCommand> {
        self.bindings
            .iter()
            .find(|entry| entry.chords == chords)
            .map(|entry| entry.command.clone())
    }

    /// Match a single-chord `ToggleLock` override (works even while `Locked`).
    pub fn is_custom_lock(&self, chord: Chord) -> bool {
        self.bindings
            .iter()
            .any(|entry| entry.command == MuxCommand::ToggleLock && entry.chords == [chord])
    }

    /// Whether `chord` is the first chord of at least one 2-chord user override.
    pub fn has_prefix(&self, chord: Chord) -> bool {
        self.bindings
            .iter()
            .any(|entry| entry.chords.len() == 2 && entry.chords[0] == chord)
    }

    /// Whether `chords` collides with any user override (exact match or prefix/extension overlap).
    pub fn conflicts_with(&self, chords: &[Chord]) -> bool {
        let Some(&first) = chords.first() else {
            return false;
        };
        self.bindings.iter().any(|entry| {
            entry.chords == chords
                || (entry.chords.len() != chords.len() && entry.chords.first() == Some(&first))
        })
    }

    /// `(shortcut, description)` rows for the bound and unbound commands; `custom` describes the app's own.
    pub fn help_rows(&self, custom: &[MuxCustomAction]) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = self
            .bindings
            .iter()
            .map(|entry| {
                (
                    describe_sequence(&entry.chords),
                    format!(
                        "{} (custom)",
                        mux_command_description(&entry.command, custom)
                    ),
                )
            })
            .collect();
        let mut unbound: Vec<&str> = self
            .unbound
            .iter()
            .map(|command| mux_command_description(command, custom))
            .collect();
        unbound.sort_unstable();
        rows.extend(
            unbound
                .into_iter()
                .map(|description| ("(unbound)".to_owned(), description.to_owned())),
        );
        rows
    }
}
