//! Row layout: a buffer's cells as the glyphs a terminal would draw, and their plain text.

use ratatui_core::buffer::{Buffer, Cell, CellDiffOption};
use ratatui_core::layout::Position;
use ratatui_core::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

/// One drawn cell of a row: a narrow glyph, a wide glyph with the cells it covers, or a skipped cell.
#[derive(Clone, Debug)]
pub struct CellSlot<'a> {
    /// The first column it covers, counted from the buffer's left edge.
    pub col: usize,
    /// How many columns it covers.
    pub span: usize,
    /// Its text; a single space when the cell is blank or skipped.
    pub symbol: &'a str,
    /// Its style.
    pub style: Style,
    /// Whether the cell is marked [`CellDiffOption::Skip`] and no wide glyph covers it.
    pub skipped: bool,
}

impl CellSlot<'_> {
    pub(crate) fn has(&self, modifier: Modifier) -> bool {
        self.style.add_modifier.contains(modifier)
    }
}

/// The cells of row `y`, counted from the buffer's top edge.
pub(crate) fn row_cells(buffer: &Buffer, y: usize) -> &[Cell] {
    let width = usize::from(buffer.area.width);
    &buffer.content[y * width..(y + 1) * width]
}

/// The column and row of `cursor` inside the buffer, when it is inside.
pub(crate) fn cursor_cell(buffer: &Buffer, cursor: Option<Position>) -> Option<(usize, usize)> {
    let area = buffer.area;
    cursor
        .filter(|at| area.contains(*at))
        .map(|at| (usize::from(at.x - area.x), usize::from(at.y - area.y)))
}

/// Characters that take no column and must not reach a terminal: controls, and the marks that reorder or break
/// the text around them.
pub(crate) fn is_unprintable(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

/// How many columns `cell` takes on a terminal.
fn cell_width(cell: &Cell) -> usize {
    let symbol = cell.symbol();
    match cell.diff_option {
        CellDiffOption::ForcedWidth(width) => usize::from(width.get()),
        _ if symbol.contains(is_unprintable) => symbol.replace(is_unprintable, "").width(),
        _ => symbol.width(),
    }
}

/// The slots of row `y`, counted from the buffer's top edge, left to right. The spans add up to the buffer's
/// width: a wide glyph covers the cells after it, and is blank when it doesn't fit.
///
/// # Panics
///
/// When the buffer has no row `y`.
pub fn layout_row(buffer: &Buffer, y: usize) -> Vec<CellSlot<'_>> {
    let row = row_cells(buffer, y);
    let width = row.len();
    let mut slots = Vec::with_capacity(width);
    let mut x = 0;
    while x < width {
        let cell = &row[x];
        let skipped = cell.diff_option == CellDiffOption::Skip;
        let (symbol, span) = match cell_width(cell) {
            _ if skipped => (" ", 1),
            0 => (" ", 1),
            wide if x + wide > width => (" ", 1),
            fits => (cell.symbol(), fits),
        };
        slots.push(CellSlot {
            col: x,
            span,
            symbol,
            style: cell.style(),
            skipped,
        });
        x += span;
    }
    slots
}

/// Whether a slot shows nothing but its background.
pub fn is_blank(slot: &CellSlot<'_>) -> bool {
    slot.skipped || slot.symbol.chars().all(char::is_whitespace)
}

/// The buffer as one character per cell, row by row: a wide glyph once, the cells it covers as spaces.
pub fn buffer_chars(buffer: &Buffer) -> Vec<Vec<char>> {
    (0..usize::from(buffer.area.height))
        .map(|y| {
            let mut chars = vec![' '; usize::from(buffer.area.width)];
            for slot in layout_row(buffer, y) {
                if let Some(c) = slot.symbol.chars().next() {
                    chars[slot.col] = c;
                }
            }
            chars
        })
        .collect()
}

/// The text of row `y`, counted from the buffer's top edge, without trailing spaces.
///
/// # Panics
///
/// When the buffer has no row `y`.
pub fn row_text(buffer: &Buffer, y: usize) -> String {
    let mut text: String = layout_row(buffer, y)
        .iter()
        .map(|slot| slot.symbol)
        .collect();
    text.truncate(text.trim_end().len());
    text
}

/// The buffer's text: its rows without trailing spaces, joined by newlines.
pub fn buffer_to_text(buffer: &Buffer) -> String {
    (0..usize::from(buffer.area.height))
        .map(|y| row_text(buffer, y))
        .collect::<Vec<_>>()
        .join("\n")
}
