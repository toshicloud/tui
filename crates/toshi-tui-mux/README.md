# toshi-tui-mux

The pieces of a terminal multiplexer UI, drawn straight into a `ratatui-core` buffer:

- **Split tree**: tabs of N-ary nested splits and pane stacks, with exact tiling, directional focus, resize, zoom, swap and divider dragging. Serializable with `serde`.
- **Tab bar**: overflow windowing around the active tab, per-tab badges, status slots, inline rename and hit regions for the mouse.
- **Tab naming**: stable default labels from a pinned name, a session title, a folder or a pane title, with duplicates told apart.
- **Pane chrome**: borders or one-row bars, stack tabs, and a launcher for empty panes.
- **Keymaps**: `zellij`, `leader` and `tmux` presets, one- and two-chord user overrides, app-defined commands and help rows.

It holds no panes, runs no processes and reads no environment variables: a `PaneId` is an opaque handle, and what it shows is up to you.

## Panes

```rust
use ratatui_core::layout::Rect;
use toshi_tui_mux::{FocusDir, PaneId, SplitDir, WorkspaceTree};

let (editor, shell, logs) = (PaneId(1), PaneId(2), PaneId(3));
let mut tree = WorkspaceTree::new("main", editor);
tree.split(editor, SplitDir::Horizontal, shell);
tree.split(shell, SplitDir::Vertical, logs);

let area = Rect::new(0, 0, 80, 24);
let (panes, dividers) = tree.layout_with_dividers(area);
assert_eq!(panes[0], (editor, Rect::new(0, 0, 40, 24)));
assert_eq!((panes.len(), dividers.len()), (3, 2));

assert_eq!(tree.focus_dir(area, FocusDir::Up), Some(shell));
assert!(tree.resize(editor, SplitDir::Horizontal, 0.1));
```

## Tab bar

What a badge means is up to the app: the bar knows only its glyph, color and count. `hit_regions` returns what `render` drew.

```rust
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::Widget};
use toshi_tui_mux::{
    BadgeTone, MuxPalette, RightSlot, TabBadge, TabBarHitKind, TabBarItem, WorkspaceTabBar,
};

let palette = MuxPalette::default();
let tabs = [
    TabBarItem { name: "api".into(), active: true, badge: Some(TabBadge::working(2)) },
    TabBarItem { name: "docs".into(), active: false, badge: Some(TabBadge::ready()) },
];
let slots = [
    RightSlot::new("1 unread").with_badge(TabBadge::new("✉", BadgeTone::Warning)),
    RightSlot::new("main").with_tone(BadgeTone::Muted).spare(),
];
let bar = WorkspaceTabBar::new(&tabs, &palette).with_right_slots(&slots);

let area = Rect::new(0, 0, 80, 2);
let mut buf = Buffer::empty(area);
bar.render(area, &mut buf);
let row: String = (0..80).map(|x| buf[(x, 0)].symbol()).collect();
assert!(row.starts_with(" ◐ api (2) ×   ✓ docs ×"));
assert!(row.contains("main  ✉ 1 unread") && row.ends_with("‹  ›  + "));
assert!(bar.hit_regions(area).iter().any(|hit| hit.kind == TabBarHitKind::RightSlot(0)));
```

A reserved slot (the default) takes room ahead of the tabs. A spare one shows only where the tabs leave room.

## Keys

```rust
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use toshi_tui_mux::keymap::{
    MuxCommand, MuxCustomAction, MuxKeyMode, MuxKeyOutcome, MuxKeyRouter, MuxOverrideOptions,
    MuxOverrides, MuxPreset,
};

// The app's own command, on `alt+i` beside the preset's `alt+*` keys.
let actions = vec![MuxCustomAction::new("toggle_notes", "Toggle the notes").bind(
    MuxPreset::Zellij,
    MuxKeyMode::Normal,
    KeyCode::Char('i'),
    KeyModifiers::ALT,
)];
let config = serde_json::json!({ "mux.new_tab": ["ctrl+x t"], "mux.zoom_pane": null });
let options = MuxOverrideOptions { custom_actions: &actions, ..Default::default() };
let overrides = MuxOverrides::from_json(&config, &options);
assert!(overrides.warnings.is_empty());

let mut router = MuxKeyRouter::new(MuxPreset::Zellij, true).with_custom_actions(actions);
router.set_overrides(overrides);

let key = |c, modifiers| KeyEvent::new(KeyCode::Char(c), modifiers);
router.handle(key('x', KeyModifiers::CONTROL));
assert_eq!(
    router.handle(key('t', KeyModifiers::NONE)),
    MuxKeyOutcome::Command(MuxCommand::NewTab)
);
assert_eq!(
    router.handle(key('i', KeyModifiers::ALT)),
    MuxKeyOutcome::Command(MuxCommand::Custom("toggle_notes".into()))
);
// Unbound, or never bound: the focused pane gets the key.
assert_eq!(router.handle(key('z', KeyModifiers::ALT)), MuxKeyOutcome::PassThrough);
```

`MuxKeyEnv::detect` tells from values you pass in whether an outer multiplexer or macOS Option composition is likely to swallow the `alt+*` keys.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.