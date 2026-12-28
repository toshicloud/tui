//! Buffer readers and fixtures shared by the integration tests.

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use toshi_tui_mux::keymap::{MuxCustomAction, MuxKeyMode, MuxPreset};
use toshi_tui_mux::{LauncherItem, MuxPalette};
use unicode_width::UnicodeWidthStr;

pub fn palette() -> MuxPalette {
    MuxPalette::default()
}

pub fn buffer(w: u16, h: u16) -> Buffer {
    Buffer::empty(Rect::new(0, 0, w, h))
}

/// The symbols of the cells `r` covers on `r.y`, joined; a wide symbol's trailing cell adds nothing.
pub fn text_at(buf: &Buffer, r: Rect) -> String {
    let mut out = String::new();
    let mut skip = 0;
    for x in r.x..r.right() {
        let symbol = buf[(x, r.y)].symbol();
        if skip > 0 {
            skip -= 1;
        } else {
            out.push_str(symbol);
            skip = symbol.width().saturating_sub(1);
        }
    }
    out
}

pub fn row(buf: &Buffer, y: u16) -> String {
    text_at(buf, Rect::new(0, y, buf.area.width, 1))
}

/// The column where `needle` starts in `row`, counting one column per char (the rows here hold no wide ones).
pub fn col(row: &str, needle: &str) -> u16 {
    let at = row
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in {row:?}"));
    u16::try_from(row[..at].chars().count()).expect("fits")
}

/// The launcher's main entries.
pub fn main_items() -> Vec<LauncherItem> {
    [
        ('c', "Chat session"),
        ('t', "Terminal"),
        ('f', "File tree"),
        ('w', "Workflows"),
        ('d', "Diff"),
        ('/', "Search installed plugin panes…"),
        ('x', "Close pane"),
    ]
    .map(|(key, label)| LauncherItem::new(key, label))
    .to_vec()
}

/// The launcher's second section.
pub fn plugin_items() -> Vec<LauncherItem> {
    vec![
        LauncherItem {
            shortcut: Some('g'),
            label: "Git panel".into(),
            hint: "diff and stage".into(),
        },
        LauncherItem {
            shortcut: None,
            label: "Metrics".into(),
            hint: String::new(),
        },
    ]
}

/// A full set of app commands, on keys every preset leaves free.
pub fn app_actions() -> Vec<MuxCustomAction> {
    use MuxKeyMode::{Normal, Pane, PrefixArmed};
    use MuxPreset::{Leader, Tmux, Zellij};
    let action = |id: &str, description: &str, keys: &[(MuxPreset, MuxKeyMode, char)]| {
        keys.iter().fold(
            MuxCustomAction::new(id, description),
            |action, &(preset, mode, c)| {
                let modifiers = if mode == Normal {
                    KeyModifiers::ALT
                } else {
                    KeyModifiers::NONE
                };
                action.bind(preset, mode, KeyCode::Char(c), modifiers)
            },
        )
    };
    vec![
        action(
            "toggle_inbox",
            "Toggle the inbox",
            &[
                (Zellij, Normal, 'i'),
                (Leader, Normal, 'i'),
                (Zellij, PrefixArmed, 'i'),
                (Leader, PrefixArmed, 'i'),
                (Tmux, PrefixArmed, 'i'),
            ],
        ),
        action(
            "toggle_share_mode",
            "Cycle the share mode",
            &[
                (Zellij, Pane, 'S'),
                (Zellij, PrefixArmed, 'S'),
                (Leader, PrefixArmed, 'S'),
                (Tmux, PrefixArmed, 's'),
            ],
        ),
        action(
            "toggle_observe",
            "Toggle observe-only",
            &[
                (Zellij, Pane, 'o'),
                (Zellij, PrefixArmed, 'o'),
                (Leader, PrefixArmed, 'o'),
            ],
        ),
        action(
            "focus_files",
            "Focus the files panel",
            &[
                (Zellij, Pane, 'e'),
                (Zellij, PrefixArmed, 'e'),
                (Leader, PrefixArmed, 'e'),
            ],
        ),
        action(
            "focus_chat",
            "Focus the chat",
            &[
                (Zellij, Pane, 'c'),
                (Zellij, PrefixArmed, ' '),
                (Leader, PrefixArmed, ' '),
            ],
        ),
    ]
}
