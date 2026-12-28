//! App-defined commands: what an app adds to the presets for its own surfaces.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::chord::{Chord, describe};
use super::presets::{MuxCommand, MuxKeyMode, MuxPreset};

/// A command the app adds to the mux, the preset keys that run it, and how the help describes it.
///
/// The router reports it as [`MuxCommand::Custom`] with [`Self::id`]. Users rebind or unbind it like a
/// built-in command, under the action ID `mux.<id>`. A built-in key always wins over a custom one.
///
/// ```
/// use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
/// use toshi_tui_mux::keymap::{
///     MuxCommand, MuxCustomAction, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter, MuxPreset,
/// };
///
/// let notes = MuxCustomAction::new("toggle_notes", "Toggle the notes").bind(
///     MuxPreset::Tmux,
///     MuxKeyMode::PrefixArmed,
///     KeyCode::Char('i'),
///     KeyModifiers::NONE,
/// );
/// let mut router = MuxKeyRouter::new(MuxPreset::Tmux, false).with_custom_actions(vec![notes]);
/// router.handle(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
/// assert_eq!(
///     router.handle(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE)),
///     MuxKeyOutcome::Command(MuxCommand::Custom("toggle_notes".to_owned()))
/// );
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MuxCustomAction {
    /// The payload of [`MuxCommand::Custom`], snake case and without the `mux.` prefix.
    pub id: String,
    /// What the keymap help says it does.
    pub description: String,
    /// The preset keys that run it.
    pub keys: Vec<MuxCustomKey>,
}

/// One preset key of a [`MuxCustomAction`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MuxCustomKey {
    /// The preset it belongs to.
    pub preset: MuxPreset,
    /// The mode it works in. A [`MuxKeyMode::Normal`] key is part of the zero-prefix layer, so it works
    /// only while the router's `direct_alt` is on; a [`MuxKeyMode::Locked`] one never does.
    pub mode: MuxKeyMode,
    /// The key, a character in the case it is typed in.
    pub code: KeyCode,
    /// Its modifiers; shift is ignored on a character.
    pub modifiers: KeyModifiers,
}

impl MuxCustomAction {
    /// A command with no keys yet.
    pub fn new(id: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            description: description.into(),
            keys: Vec::new(),
        }
    }

    /// This command, also run by a key of `preset` in `mode`; see [`MuxCustomKey`].
    #[must_use]
    pub fn bind(
        mut self,
        preset: MuxPreset,
        mode: MuxKeyMode,
        code: KeyCode,
        modifiers: KeyModifiers,
    ) -> Self {
        self.keys.push(MuxCustomKey {
            preset,
            mode,
            code,
            modifiers,
        });
        self
    }

    /// The command the router reports.
    pub fn command(&self) -> MuxCommand {
        MuxCommand::Custom(self.id.clone())
    }
}

impl MuxCustomKey {
    pub(super) const fn event(&self) -> KeyEvent {
        KeyEvent::new(self.code, self.modifiers)
    }

    /// The key as the help shows it, such as `prefix i`, `pane S` or `alt+i`.
    pub(super) fn label(&self) -> String {
        let mode = match self.mode {
            MuxKeyMode::Normal => "",
            MuxKeyMode::Pane => "pane ",
            MuxKeyMode::Tab => "tab ",
            MuxKeyMode::Resize => "resize ",
            MuxKeyMode::Locked => "locked ",
            MuxKeyMode::PrefixArmed => "prefix ",
        };
        let key = match self.code {
            KeyCode::Char(c) if c != ' ' && (self.modifiers - KeyModifiers::SHIFT).is_empty() => {
                c.to_string()
            }
            code => describe(Chord::new(code, self.modifiers)),
        };
        format!("{mode}{key}")
    }
}
