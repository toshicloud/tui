#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub mod completion;
pub mod editor;
pub mod fuzzy;
pub mod history;
pub mod palette;
pub mod text;

pub use completion::{
    CommandEntry, CompletionItem, CompletionKind, CompletionPopup, detect_trigger,
    list_workspace_files, rank_command_groups, rank_commands, rank_files,
};
pub use editor::{Editor, EditorMode, VimKeyResult, VimState};
pub use fuzzy::{FuzzyMatch, fuzzy_match};
pub use history::{History, HistoryMatch, HistorySearch, looks_like_secret};
pub use palette::ComposerPalette;
pub use text::{char_width, sanitize_display, str_width, truncate};
