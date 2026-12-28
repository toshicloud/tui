//! SVG export with exact cell geometry.

use std::fmt::Write as _;

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Position;
use ratatui_core::style::{Color, Modifier};

use crate::color::{Rgb, RgbResolver, blend, cell_colors, rgb_to_hex};
use crate::layout::{cursor_cell, is_blank, layout_row};

mod glyphs;

pub use glyphs::glyph_arms;

use glyphs::{
    BackgroundRun, Decoration, TextRun, block_parts, box_arms, dash_spec, emit_background,
    flush_run, push_box_glyph, push_dashed_glyph,
};

/// Width of one terminal cell in SVG user units.
pub const CELL_W: f64 = 8.4;
/// Height of one terminal cell in SVG user units.
pub const CELL_H: f64 = 17.0;
/// Space around the terminal area.
pub const PAD: f64 = 12.0;
/// Height of the title bar, when there is a title.
pub const HEADER_H: f64 = 30.0;
/// Font size of the glyph text.
const FONT_SIZE: f64 = 14.0;
/// Baseline offset inside a cell.
const BASELINE: f64 = 12.9;

/// What an SVG shows besides the buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SvgOptions<'a> {
    /// The text of a title bar above the terminal area; no bar when empty.
    pub title: &'a str,
    /// Where the cursor shows, in the buffer's own coordinates.
    pub cursor: Option<Position>,
}

/// Escape text for XML content and attribute values, dropping the characters XML can't hold.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{0}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{fffe}'
            | '\u{ffff}' => {}
            other => out.push(other),
        }
    }
    out
}

/// A number with at most two decimals and no trailing zeros.
fn num(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// Render `buffer` as one SVG: a rectangle per run of equal background, glyph text per run, exact geometry for
/// box-drawing and block characters, lines for underline and strikethrough, and the cursor cell.
pub fn buffer_to_svg<R: RgbResolver + ?Sized>(
    buffer: &Buffer,
    colors: &R,
    options: &SvgOptions<'_>,
) -> String {
    let title = options.title;
    let cols = usize::from(buffer.area.width);
    let rows = usize::from(buffer.area.height);
    let header = if title.is_empty() { 0.0 } else { HEADER_H };
    let width = cols as f64 * CELL_W + 2.0 * PAD;
    let height = rows as f64 * CELL_H + 2.0 * PAD + header;
    let (ox, oy) = (PAD, PAD + header);
    let page_bg = colors.default_bg();
    let page_fg = colors.default_fg();

    let mut backgrounds = String::new();
    let mut glyphs = String::new();
    let mut geometry = String::new();
    let mut decorations: Vec<Decoration> = Vec::new();

    for y in 0..rows {
        let row_y = oy + y as f64 * CELL_H;
        let baseline = row_y + BASELINE;
        let slots = layout_row(buffer, y);

        // Backgrounds: one rectangle per run of equal color, none where it is the page's own.
        let mut run: Option<BackgroundRun> = None;
        for slot in &slots {
            let (_, bg) = cell_colors(slot.style, colors);
            let end = slot.col + slot.span;
            match run {
                Some((from, to, color)) if color == bg && to == slot.col => {
                    run = Some((from, end, color));
                }
                other => {
                    emit_background(&mut backgrounds, other, page_bg, ox, row_y);
                    run = Some((slot.col, end, bg));
                }
            }
        }
        emit_background(&mut backgrounds, run, page_bg, ox, row_y);

        // Glyphs.
        let mut text_run: Option<TextRun> = None;
        let mut pending_spaces = 0usize;
        for slot in &slots {
            let (fg, bg) = cell_colors(slot.style, colors);
            let bold = slot.has(Modifier::BOLD);
            let italic = slot.has(Modifier::ITALIC);
            let x0 = ox + slot.col as f64 * CELL_W;
            let end = slot.col + slot.span;
            let underline_color = match slot.style.underline_color {
                None | Some(Color::Reset) => fg,
                Some(color) => colors.fg(color),
            };
            for (active, strike) in [
                (slot.has(Modifier::UNDERLINED), false),
                (slot.has(Modifier::CROSSED_OUT), true),
            ] {
                if !active {
                    continue;
                }
                match decorations
                    .iter_mut()
                    .rev()
                    .find(|d| d.row == y && d.strike == strike)
                {
                    Some(last) if last.color == underline_color && last.to == slot.col => {
                        last.to = end;
                    }
                    _ => decorations.push(Decoration {
                        row: y,
                        from: slot.col,
                        to: end,
                        strike,
                        color: underline_color,
                    }),
                }
            }
            if is_blank(slot) {
                if text_run.is_some() {
                    pending_spaces += slot.span;
                }
                continue;
            }
            let mut chars = slot.symbol.chars();
            let first = chars.next().unwrap_or(' ');
            let single = chars.next().is_none();
            if single && box_arms(first).is_some() {
                flush_run(&mut glyphs, text_run.take(), baseline);
                pending_spaces = 0;
                push_box_glyph(&mut geometry, first, x0, row_y, &rgb_to_hex(fg));
                continue;
            }
            if single && dash_spec(first).is_some() {
                flush_run(&mut glyphs, text_run.take(), baseline);
                pending_spaces = 0;
                push_dashed_glyph(&mut geometry, first, x0, row_y, &rgb_to_hex(fg));
                continue;
            }
            if let (true, Some((parts, share))) = (single, block_parts(first)) {
                flush_run(&mut glyphs, text_run.take(), baseline);
                pending_spaces = 0;
                for part in parts {
                    let _ = write!(
                        geometry,
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                        num(x0 + part.0 * CELL_W),
                        num(row_y + part.1 * CELL_H),
                        num(part.2 * CELL_W),
                        num(part.3 * CELL_H),
                        rgb_to_hex(blend(fg, bg, share))
                    );
                }
                continue;
            }
            let plain = single && first.is_ascii() && !first.is_ascii_control() && slot.span == 1;
            let continues = plain
                && text_run.as_ref().is_some_and(|run| {
                    run.fg == fg
                        && run.bold == bold
                        && run.italic == italic
                        && slot.col == run.start_col() + run.cols + pending_spaces
                });
            if continues {
                if let Some(run) = text_run.as_mut() {
                    run.text.push_str(&" ".repeat(pending_spaces));
                    run.cols += pending_spaces + 1;
                    run.text.push(first);
                }
                pending_spaces = 0;
                continue;
            }
            flush_run(&mut glyphs, text_run.take(), baseline);
            pending_spaces = 0;
            if plain {
                text_run = Some(TextRun {
                    x: x0,
                    text: first.to_string(),
                    cols: 1,
                    fg,
                    bold,
                    italic,
                });
            } else {
                // A wide or non-ASCII glyph is placed alone, so a font's own advance can't push the rest.
                let lone = TextRun {
                    x: x0,
                    text: slot.symbol.to_owned(),
                    cols: 1,
                    fg,
                    bold,
                    italic,
                };
                flush_run(&mut glyphs, Some(lone), baseline);
            }
        }
        flush_run(&mut glyphs, text_run.take(), baseline);
    }

    let mut lines = String::new();
    for d in &decorations {
        let row_y = oy + d.row as f64 * CELL_H;
        let y = if d.strike {
            row_y + CELL_H / 2.0 + 1.0
        } else {
            row_y + CELL_H - 2.5
        };
        let _ = write!(
            lines,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"1\"/>",
            num(ox + d.from as f64 * CELL_W),
            num(y),
            num(ox + d.to as f64 * CELL_W),
            num(y),
            rgb_to_hex(d.color)
        );
    }

    let mut cursor = String::new();
    if let Some((cx, cy)) = cursor_cell(buffer, options.cursor) {
        let _ = write!(
            cursor,
            "<rect class=\"cursor\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\" fill-opacity=\"0.6\"/>",
            num(ox + cx as f64 * CELL_W),
            num(oy + cy as f64 * CELL_H),
            num(CELL_W),
            num(CELL_H),
            rgb_to_hex(colors.cursor())
        );
    }

    let mut svg = String::with_capacity(backgrounds.len() + glyphs.len() + geometry.len() + 1024);
    let label = if title.is_empty() {
        "terminal frame"
    } else {
        title
    };
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" role=\"img\" aria-label=\"{}\">",
        xml_escape(label),
        w = num(width),
        h = num(height)
    );
    let _ = write!(
        svg,
        "<rect width=\"100%\" height=\"100%\" rx=\"6\" fill=\"{}\"/>",
        rgb_to_hex(page_bg)
    );
    if !title.is_empty() {
        let _ = write!(
            svg,
            "<rect width=\"100%\" height=\"{}\" rx=\"6\" fill=\"{}\"/>",
            num(HEADER_H),
            rgb_to_hex(blend(page_fg, page_bg, 0.1))
        );
        let _ = write!(
            svg,
            "<text x=\"{}\" y=\"19\" fill=\"{}\" font-family=\"system-ui,sans-serif\" font-size=\"12\">{}</text>",
            num(PAD),
            rgb_to_hex(blend(page_fg, page_bg, 0.75)),
            xml_escape(title)
        );
    }
    let _ = write!(svg, "<g shape-rendering=\"crispEdges\">{backgrounds}</g>");
    let _ = write!(
        svg,
        "<g font-family=\"'DejaVu Sans Mono','Menlo','Consolas','Liberation Mono',monospace\" font-size=\"{}\">{glyphs}</g>",
        num(FONT_SIZE)
    );
    let _ = write!(
        svg,
        "<g shape-rendering=\"crispEdges\" fill=\"none\">{geometry}{lines}</g>{cursor}</svg>"
    );
    svg
}
