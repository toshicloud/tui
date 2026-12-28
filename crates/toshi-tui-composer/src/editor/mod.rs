//! The input editor: a multiline draft with a cursor, the readline-style edits the keymap names, a
//! one-entry kill ring for `editor.yank`, and removable multimodal file/image attachment chips.

#[cfg(feature = "attachments")]
mod attachment;
mod buffer;
mod vim;

#[cfg(test)]
mod tests;

#[cfg(feature = "attachments")]
pub use attachment::*;

/// Maximum number of undo snapshots the editor keeps.
const MAX_UNDO: usize = 128;

/// How the composer interprets keys: the readline-style default, or opt-in Vim modal editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorMode {
    /// Readline-style editing (no modal behavior).
    #[default]
    Default,
    /// Vim modal editing.
    Vim,
}

impl EditorMode {
    /// Parse a mode name (`"vim"` or `"default"`, case-insensitive, surrounding spaces ignored).
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "vim" => Some(EditorMode::Vim),
            "default" => Some(EditorMode::Default),
            _ => None,
        }
    }

    /// The mode's name, as `from_str_opt` accepts it.
    pub fn as_str(&self) -> &'static str {
        match self {
            EditorMode::Default => "default",
            EditorMode::Vim => "vim",
        }
    }
}

/// The Vim sub-state of the composer while [`EditorMode::Vim`] is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimState {
    /// Normal mode: keys are motions and commands.
    Normal,
    /// Insert mode: keys edit the draft like the default composer.
    Insert,
    /// Visual mode: motions extend a selection from `anchor`.
    Visual {
        /// Character index where the selection began.
        anchor: usize,
    },
}

impl Default for VimState {
    /// Insert, so typing works as soon as Vim mode is enabled.
    fn default() -> Self {
        VimState::Insert
    }
}

impl VimState {
    /// The status badge: `NOR`, `INS` or `VIS`.
    pub fn badge(self) -> &'static str {
        match self {
            VimState::Normal => "NOR",
            VimState::Insert => "INS",
            VimState::Visual { .. } => "VIS",
        }
    }
}

/// Whether Vim handling consumed a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimKeyResult {
    /// The editor consumed the key.
    Handled,
    /// The caller should process the key as usual.
    PassThrough,
}

/// A multiline text buffer with a cursor, counted in characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Editor {
    chars: Vec<char>,
    cursor: usize,
    killed: String,
    #[cfg(feature = "attachments")]
    attachments: Vec<Attachment>,
    mode: EditorMode,
    vim: VimState,
    vim_pending: Option<String>,
    undo_stack: Vec<(Vec<char>, usize)>,
    yank_linewise: bool,
    /// The current Vim Insert session already has its undo snapshot, so `u` after Esc undoes the
    /// whole session as one step.
    vim_insert_dirty: bool,
}
