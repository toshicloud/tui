# toshi-ratatui-export

Export a [`ratatui-core`](https://crates.io/crates/ratatui-core) `Buffer` as SVG, HTML, JSON, ANSI escapes or plain
text, and audit its contrast and layout. Everything is a pure function of the buffer and a color resolver, so the
same buffer always gives the same output: use it for screenshots, golden files and checks in CI.

```rust
use ratatui_core::{buffer::Buffer, layout::Rect, style::{Color, Style}};
use toshi_ratatui_export::{
    AnsiOptions, AnsiPalette, SvgOptions, buffer_to_ansi, buffer_to_svg, buffer_to_text,
};

let mut buffer = Buffer::empty(Rect::new(0, 0, 9, 3));
buffer.set_string(0, 0, "╭───────╮", Style::new());
buffer.set_string(0, 1, "│ hello │", Style::new().fg(Color::Cyan));
buffer.set_string(0, 2, "╰───────╯", Style::new());

let svg = buffer_to_svg(
    &buffer,
    &AnsiPalette::DARK,
    &SvgOptions { title: "greeting", ..Default::default() },
);
assert!(svg.starts_with("<svg "));

assert_eq!(buffer_to_text(&buffer), "╭───────╮\n│ hello │\n╰───────╯");
assert!(buffer_to_ansi(&buffer, &AnsiOptions::default()).contains("hello"));
```

| Function | Output |
| --- | --- |
| `buffer_to_svg` | One SVG, with box-drawing and block glyphs as vector geometry instead of font glyphs |
| `buffer_to_html` | A `<pre>` with one `<span>` per run of equal style |
| `buffer_to_json` | Text rows, style runs and a table of resolved styles |
| `buffer_to_ansi` | Escape sequences that paint the buffer from scratch, in 24-bit and 256 colors |
| `buffer_to_text` | Rows without trailing spaces |

The blink and hidden modifiers are not exported.

## Colors

`AnsiPalette` resolves the 16 ANSI colors, the xterm-256 table and the terminal's default colors. Implement
`RgbResolver` to export with a theme's own:

```rust
use ratatui_core::style::Color;
use toshi_ratatui_export::{AnsiPalette, Rgb, RgbResolver};

struct Sepia;

impl RgbResolver for Sepia {
    fn resolve(&self, color: Color) -> Option<Rgb> {
        AnsiPalette::LIGHT.resolve(color)
    }
    fn default_fg(&self) -> Rgb {
        (67, 52, 34)
    }
    fn default_bg(&self) -> Rgb {
        (244, 236, 216)
    }
}

assert_eq!(Sepia.bg(Color::Reset), (244, 236, 216));
assert_eq!(Sepia.fg(Color::Rgb(1, 2, 3)), (1, 2, 3));
```

## Audits

`audit::audit_buffer` reports text with too little WCAG contrast, box corners that lead nowhere, leaked escape
sequences, regions outside the buffer, and tall screens that are mostly borders. Each check is also a function of its
own, and `findings` is a plain `Vec<Finding>` to add an application's own rules to:

```rust
use ratatui_core::{buffer::Buffer, layout::Rect, style::{Color, Style}};
use toshi_ratatui_export::AnsiPalette;
use toshi_ratatui_export::audit::{AuditOptions, Finding, Severity, audit_buffer};

let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 1));
let faint = Style::new().fg(Color::Rgb(120, 120, 120)).bg(Color::Rgb(118, 118, 118));
buffer.set_string(0, 0, "faint", faint);

let mut audit = audit_buffer(&buffer, &AnsiPalette::DARK, &AuditOptions::default());
assert_eq!(audit.findings[0].rule, "wcag-contrast");

audit.findings.push(Finding {
    severity: Severity::Info,
    rule: "my-own-rule",
    row: None,
    detail: "the status bar is missing".into(),
});
assert_eq!(audit.count(Severity::Error), 1);
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
