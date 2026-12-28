//! HTML export: one `<pre>` of styled spans.

use std::fmt::Write as _;

use ratatui_core::buffer::Buffer;
use ratatui_core::style::{Modifier, Style};

use crate::color::{RgbResolver, cell_colors, rgb_to_hex};
use crate::layout::layout_row;
use crate::svg::xml_escape;

/// The CSS declarations that draw `style` on a span.
fn css_for<R: RgbResolver + ?Sized>(style: Style, colors: &R) -> String {
    let (fg, bg) = cell_colors(style, colors);
    let has = |modifier| style.add_modifier.contains(modifier);
    let mut css = format!("color:{};background:{}", rgb_to_hex(fg), rgb_to_hex(bg));
    if has(Modifier::BOLD) {
        css.push_str(";font-weight:bold");
    }
    if has(Modifier::ITALIC) {
        css.push_str(";font-style:italic");
    }
    match (has(Modifier::UNDERLINED), has(Modifier::CROSSED_OUT)) {
        (true, true) => css.push_str(";text-decoration:underline line-through"),
        (true, false) => css.push_str(";text-decoration:underline"),
        (false, true) => css.push_str(";text-decoration:line-through"),
        (false, false) => {}
    }
    css
}

fn push_span<R: RgbResolver + ?Sized>(html: &mut String, style: Style, text: &str, colors: &R) {
    let _ = write!(
        html,
        "<span style=\"{}\">{}</span>",
        css_for(style, colors),
        xml_escape(text)
    );
}

/// Render `buffer` as a `<pre class="tui-frame">` with one `<span>` per run of cells that share a style.
pub fn buffer_to_html<R: RgbResolver + ?Sized>(buffer: &Buffer, colors: &R) -> String {
    let mut html = format!(
        "<pre class=\"tui-frame\" style=\"background:{};color:{};margin:0\">",
        rgb_to_hex(colors.default_bg()),
        rgb_to_hex(colors.default_fg())
    );
    for y in 0..usize::from(buffer.area.height) {
        if y > 0 {
            html.push('\n');
        }
        let mut current: Option<(Style, String)> = None;
        for slot in layout_row(buffer, y) {
            match &mut current {
                Some((style, text)) if *style == slot.style => text.push_str(slot.symbol),
                _ => {
                    if let Some((style, text)) = current.take() {
                        push_span(&mut html, style, &text, colors);
                    }
                    current = Some((slot.style, slot.symbol.to_owned()));
                }
            }
        }
        if let Some((style, text)) = current {
            push_span(&mut html, style, &text, colors);
        }
    }
    html.push_str("</pre>");
    html
}
