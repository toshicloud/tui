//! Environment and terminal key-capability detection so an app can hint only the mux shortcuts that work.
//!
//! Nothing here reads the process environment: the caller passes the values in.

use std::ffi::OsStr;

/// Terminal and environment capabilities that determine which workspace mux shortcuts work reliably.
///
/// [`Default`] leaves every field `false` so unit tests stay deterministic even when run inside a
/// Zellij pane or on macOS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MuxKeyEnv {
    /// Whether Kitty Keyboard Protocol was negotiated at startup.
    pub enhanced_keys: bool,
    /// Whether a non-empty `$ZELLIJ` was detected at startup.
    pub outer_zellij: bool,
    /// Whether macOS Option composition may swallow `Alt+*` (macOS host or macOS `$TERM_PROGRAM`,
    /// when Kitty keyboard enhancement was not negotiated).
    pub macos_option_unverified: bool,
}

impl MuxKeyEnv {
    /// Detect terminal mux key capabilities from explicit inputs without reading process env vars.
    #[must_use]
    pub fn detect(
        enhanced_keys: bool,
        zellij: Option<&OsStr>,
        term_program: Option<&OsStr>,
        is_macos: bool,
    ) -> Self {
        let outer_zellij = zellij.is_some_and(|v| !v.is_empty());
        let macos_term = term_program.and_then(OsStr::to_str).is_some_and(|tp| {
            matches!(
                tp,
                "Apple_Terminal" | "iTerm.app" | "WarpTerminal" | "Hyper"
            )
        });
        let macos_option_unverified = !enhanced_keys && (is_macos || macos_term);
        Self {
            enhanced_keys,
            outer_zellij,
            macos_option_unverified,
        }
    }

    /// Whether zero-prefix `Alt+*` shortcuts are shadowed by an outer Zellij or unverified macOS Option.
    #[must_use]
    pub const fn alt_shadowed(self) -> bool {
        self.outer_zellij || self.macos_option_unverified
    }
}
