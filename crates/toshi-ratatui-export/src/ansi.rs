//! ANSI export: the escape sequences that draw a buffer from scratch.

use std::fmt::Write as _;

use ratatui_core::buffer::{Buffer, Cell};
use ratatui_core::layout::Position;
use ratatui_core::style::{Color, Modifier, Style};

use crate::color::NamedColors;
use crate::layout::{CellSlot, cursor_cell, is_unprintable, layout_row};

/// How a buffer is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnsiOptions {
    /// Where the cursor shows, in the buffer's own coordinates; hidden when `None`.
    pub cursor: Option<Position>,
    /// Which of the 16 ANSI slots the named colors are sent as.
    pub named: NamedColors,
}

/// Add `color` to an open `CSI` as `target;5;slot` or `target;2;r;g;b`; nothing for [`Color::Reset`].
fn push_color(out: &mut String, target: u8, color: Color, named: NamedColors) {
    // Writing to a String cannot fail.
    let _ = match color {
        Color::Rgb(r, g, b) => write!(out, ";{target};2;{r};{g};{b}"),
        Color::Indexed(slot) => write!(out, ";{target};5;{slot}"),
        other => match named.slot(other) {
            Some(slot) => write!(out, ";{target};5;{slot}"),
            None => Ok(()),
        },
    };
}

/// Go from any style to `style` in one `CSI ... m`: a full reset, then only what `style` changes.
fn push_style(out: &mut String, style: Style, named: NamedColors) {
    out.push_str("\x1b[0");
    for (target, color) in [(38, style.fg), (48, style.bg), (58, style.underline_color)] {
        push_color(out, target, color.unwrap_or(Color::Reset), named);
    }
    for (modifier, code) in [
        (Modifier::BOLD, ";1"),
        (Modifier::DIM, ";2"),
        (Modifier::ITALIC, ";3"),
        (Modifier::UNDERLINED, ";4"),
        (Modifier::CROSSED_OUT, ";9"),
        (Modifier::REVERSED, ";7"),
    ] {
        if style.add_modifier.contains(modifier) {
            out.push_str(code);
        }
    }
    out.push('m');
}

/// Paint one row from its first column, without its trailing unstyled blanks.
fn push_row(out: &mut String, slots: &[CellSlot<'_>], named: NamedColors) {
    let default_style = Cell::EMPTY.style();
    let end = slots
        .iter()
        .rposition(|slot| slot.symbol != " " || slot.skipped || slot.style != default_style)
        .map_or(0, |last| last + 1);
    let mut current = None;
    for slot in &slots[..end] {
        if current != Some(slot.style) {
            push_style(out, slot.style, named);
            current = Some(slot.style);
        }
        out.extend(slot.symbol.chars().filter(|c| !is_unprintable(*c)));
    }
    out.push_str("\x1b[0m");
    // A full row leaves the cursor on its last column, which an erase would clear.
    if end < slots.len() {
        out.push_str("\x1b[K");
    }
}

/// The text a terminal would receive to draw `buffer` from scratch at its top left: 24-bit and 256-color escapes
/// inside one synchronized update, with control and bidirectional characters left out.
pub fn buffer_to_ansi(buffer: &Buffer, options: &AnsiOptions) -> String {
    let mut out = String::from("\x1b[?2026h\x1b[?25l\x1b[2J");
    for y in 0..usize::from(buffer.area.height) {
        let _ = write!(out, "\x1b[{};1H", y + 1);
        push_row(&mut out, &layout_row(buffer, y), options.named);
    }
    if let Some((x, y)) = cursor_cell(buffer, options.cursor) {
        let _ = write!(out, "\x1b[{};{}H\x1b[?25h", y + 1, x + 1);
    }
    out.push_str("\x1b[?2026l");
    out
}
