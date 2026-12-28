# toshi-tui-composer

A `#![forbid(unsafe_code)]` Rust crate providing composer primitives targeting `ratatui-core` (never the umbrella `ratatui` crate):

- **Multi-line text editor** (`editor`): character-indexed buffer, readline-style motions/kills/yank ring, case transforms, optional Vim modal editing (`Normal`, `Insert`, `Visual` with undo snapshots), and feature-gated file/image attachment chips (`attachments` feature, enabled by default).
- **Prompt history** (`history`): deduplicated ring buffer with secret filtering, bounded JSONL persistence, and interactive reverse-incremental fuzzy search (`HistorySearch`).
- **Completion core** (`completion`): `@file` workspace mention and `/slash` command trigger detection, fuzzy ranking over generic `CommandEntry` groups, bounded `git ls-files` discovery with safe config overrides and directory-walk fallback, and terminal-safe display sanitization.
- **Fuzzy matcher** (`fuzzy`): case-insensitive subsequence scoring with boundary/camelCase bonuses and character match indices.
- **Neutral styling** (`palette`): `ComposerPalette` backed directly by `ratatui_core::style::Style`.

## Features

- `default = ["attachments"]`
- `attachments`: enables `editor::Attachment`, `editor::AttachmentKind`, MIME sniffing, pasted-path parsing, and attachment methods on `Editor`. Disable with `--no-default-features` for a pure text composer.

## Quick start

```rust
use toshi_tui_composer::completion::{CommandEntry, CompletionKind, detect_trigger, rank_commands};
use toshi_tui_composer::editor::Editor;
use toshi_tui_composer::fuzzy::fuzzy_match;
use toshi_tui_composer::history::{History, HistorySearch};

// Multi-line editor
let mut editor = Editor::new();
editor.insert_str("hello world");
editor.backward_word();
assert_eq!(editor.cursor(), 6);

// Fuzzy matching
let hit = fuzzy_match("hw", "hello_world").expect("matches");
assert!(!hit.indices.is_empty());

// Prompt history + reverse search
let mut history = History::new();
history.push("cargo test --workspace");
history.push("git status");
let mut search = HistorySearch::open(&history, String::new());
search.push('t', &history);
assert_eq!(search.selected_text(), Some("cargo test --workspace"));

// Trigger detection and command ranking
assert_eq!(
    detect_trigger("/mo", 3),
    Some((CompletionKind::Slash, 0, 3, "mo".to_owned()))
);
let commands = [
    CommandEntry::new("mode", "Switch editing mode"),
    CommandEntry::new("model", "Choose active model"),
];
let ranked = rank_commands("mode", &commands);
assert_eq!(ranked[0].insert, "/mode");
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.