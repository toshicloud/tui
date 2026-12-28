#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod badge;
pub mod chrome;
pub mod geometry;
pub mod keymap;
pub mod launcher;
pub mod palette;
pub mod tab_bar;
pub mod tab_naming;
pub mod tab_rename;
mod text;

pub use badge::{BadgeGlyph, RightSlot, SlotPriority, TabBadge};
pub use chrome::{PaneChrome, PaneChromeFlags, ShareMode};
pub use geometry::{
    FocusDir, MAX_RATIO, MIN_RATIO, PaneId, PaneLeaf, PaneNode, SplitDir, SplitDivider, TabId,
    TabNode, WorkspaceTree,
};
pub use keymap::{
    Chord, KeymapError, MuxCommand, MuxCustomAction, MuxCustomKey, MuxKeyEnv, MuxKeyMode,
    MuxKeyOutcome, MuxKeyRouter, MuxOverrideEntry, MuxOverrideOptions, MuxOverrides,
    MuxPluginBinding, MuxPreset,
};
pub use launcher::{BlankSlateLauncher, LauncherItem};
pub use palette::{BadgeTone, MuxPalette};
pub use tab_bar::{TabBarHit, TabBarHitKind, TabBarItem, WorkspaceTabBar};
pub use tab_naming::{
    TAB_LABEL_MAX_COLS, TabNamingInput, TabRenameEdit, cwd_basename, is_generic_session_title,
    is_legacy_tab_placeholder, resolve_tab_labels,
};
pub use tab_rename::TabRenameState;
