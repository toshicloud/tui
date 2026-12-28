//! Integration tests: the exporters and audits through the public API.

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::Style;

#[path = "integration/audit_tests.rs"]
mod audit_tests;
#[path = "integration/export_tests.rs"]
mod export_tests;

fn blank(width: u16, height: u16) -> Buffer {
    Buffer::empty(Rect::new(0, 0, width, height))
}

/// A buffer with unstyled text at each `(x, y)`.
fn plain(width: u16, height: u16, texts: &[(u16, u16, &str)]) -> Buffer {
    let mut buffer = blank(width, height);
    for (x, y, text) in texts {
        buffer.set_string(*x, *y, text, Style::new());
    }
    buffer
}
