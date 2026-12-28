//! JSON export: text rows, style runs and a table of resolved styles.

use std::collections::HashMap;

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Position;
use ratatui_core::style::{Modifier, Style};
use serde_json::{Value, json};

use crate::color::{RgbResolver, cell_colors, rgb_to_hex};
use crate::layout::{cursor_cell, layout_row};

/// The `#fg #bg flags` entry of a style table.
fn style_entry<R: RgbResolver + ?Sized>(style: Style, colors: &R) -> String {
    let (fg, bg) = cell_colors(style, colors);
    let flags: Vec<&str> = [
        (Modifier::BOLD, "bold"),
        (Modifier::DIM, "dim"),
        (Modifier::ITALIC, "italic"),
        (Modifier::UNDERLINED, "underline"),
        (Modifier::CROSSED_OUT, "strike"),
        (Modifier::REVERSED, "reverse"),
    ]
    .iter()
    .filter(|(modifier, _)| style.add_modifier.contains(*modifier))
    .map(|(_, name)| *name)
    .collect();
    format!(
        "{} {} {}",
        rgb_to_hex(fg),
        rgb_to_hex(bg),
        if flags.is_empty() {
            "-".to_owned()
        } else {
            flags.join(",")
        }
    )
}

/// The buffer as `{ width, height, cursor, styles, lines }`. Each line is `[text, runs]`: the row's text, as wide
/// as the buffer, and `[style_index, columns]` runs that add up to the buffer's width. `cursor` is given in the
/// buffer's own coordinates and written as `[column, row]` from its top left.
pub fn buffer_to_json<R: RgbResolver + ?Sized>(
    buffer: &Buffer,
    colors: &R,
    cursor: Option<Position>,
) -> Value {
    let height = usize::from(buffer.area.height);
    let mut styles: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut lines: Vec<Value> = Vec::with_capacity(height);
    for y in 0..height {
        let mut text = String::new();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for slot in layout_row(buffer, y) {
            let entry = style_entry(slot.style, colors);
            let idx = match index.get(&entry) {
                Some(idx) => *idx,
                None => {
                    let idx = styles.len();
                    styles.push(entry.clone());
                    index.insert(entry, idx);
                    idx
                }
            };
            text.push_str(slot.symbol);
            match runs.last_mut() {
                Some(last) if last.0 == idx => last.1 += slot.span,
                _ => runs.push((idx, slot.span)),
            }
        }
        lines.push(json!([text, runs]));
    }
    json!({
        "width": buffer.area.width,
        "height": buffer.area.height,
        "cursor": cursor_cell(buffer, cursor),
        "styles": styles,
        "lines": lines,
    })
}
