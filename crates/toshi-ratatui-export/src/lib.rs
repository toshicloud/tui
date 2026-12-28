#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod audit;

mod ansi;
mod color;
mod html;
mod json;
mod layout;
mod svg;

pub use ansi::{AnsiOptions, buffer_to_ansi};
pub use color::{
    AnsiPalette, NamedColors, Rgb, RgbResolver, blend, cell_colors, contrast_ratio,
    relative_luminance, rgb_to_hex,
};
pub use html::buffer_to_html;
pub use json::buffer_to_json;
pub use layout::{CellSlot, buffer_chars, buffer_to_text, is_blank, layout_row, row_text};
pub use svg::{CELL_H, CELL_W, HEADER_H, PAD, SvgOptions, buffer_to_svg, glyph_arms, xml_escape};
