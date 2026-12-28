# toshi-tui-diff

Standalone Ratatui split/unified diff overlay widget, inline intra-line word diffing, and unified patch hunk counters built directly on `ratatui-core`.

- `#![forbid(unsafe_code)]`
- Targets `ratatui-core` only (no umbrella `ratatui` dependency)
- Semantic review tiers, file status detection, and risk badges via `toshi-patch`
- Single-line syntax highlighting via `toshi-markdown` with WCAG contrast guards over diff tints
- Terminal control/bidi/format sanitization via `toshi-text-sanitize`

## Quick Start

```rust
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::widgets::Widget;
use toshi_tui_diff::{DiffOverlayState, DiffOverlayWidget, DiffPalette, FileDiffEntry};

let entry = FileDiffEntry::from_before_after(
    "src/lib.rs",
    "pub fn greet() -> &'static str {\n    \"hello\"\n}\n",
    "pub fn greet() -> &'static str {\n    \"hi\"\n}\n",
);
let state = DiffOverlayState::new(vec![entry]);
let palette = DiffPalette::dark();
let area = Rect::new(0, 0, 120, 24);
let mut buf = Buffer::empty(area);

DiffOverlayWidget::new(&state)
    .palette(&palette)
    .render(area, &mut buf);

assert!(state.effective_is_split(120));
assert_eq!(state.totals(), (1, 1));
```

## Inline Intra-line Diffing

```rust
use toshi_tui_diff::inline_diff::inline_diff_spans_themed;
use toshi_tui_diff::DiffPalette;
use std::borrow::Cow;

let palette = DiffPalette::dark();
let spans = inline_diff_spans_themed(
    &["let count = 1;"],
    &["let count = 2;"],
    Some(64),
    &palette,
    |line| Some(Cow::Borrowed(line)),
)
.expect("similar lines produce inline spans");

assert_eq!(spans.len(), 2);
```

## Hunk Line Counter

```rust
use toshi_tui_diff::patch_parse::{HunkCounter, HunkLine};

let mut counter = HunkCounter::new(10, 2, 20, 3);
assert_eq!(counter.take(HunkLine::Context), (Some(10), Some(20)));
assert_eq!(counter.take(HunkLine::Del), (Some(11), None));
assert_eq!(counter.take(HunkLine::Add), (None, Some(21)));
assert_eq!(counter.take(HunkLine::Add), (None, Some(22)));
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.