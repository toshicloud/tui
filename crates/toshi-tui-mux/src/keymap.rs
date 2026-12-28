//! Chorded multiplexer keymaps: key specs, presets, user overrides, app commands and help rows.

use std::fmt;

mod chord;
mod custom;
mod env;
mod help;
mod overrides;
mod presets;

pub use chord::{Chord, describe, describe_sequence, parse_sequence};
pub use custom::{MuxCustomAction, MuxCustomKey};
pub use env::MuxKeyEnv;
pub use help::is_alt_question;
pub use overrides::{
    MuxOverrideEntry, MuxOverrideOptions, MuxOverrides, MuxPluginBinding, mux_command_description,
    mux_command_from_id,
};
pub use presets::{MuxCommand, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter, MuxPreset};

/// Why a key spec was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapError(pub String);

impl fmt::Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeymapError {}
