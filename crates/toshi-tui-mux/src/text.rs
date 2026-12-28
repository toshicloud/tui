//! Display-width measuring, truncation and buffer text drawing shared by the widgets.

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Style};
use toshi_text_sanitize::{
    is_disallowed_control_or_invisible, sanitize_single_line_text, sanitize_terminal_text,
};
use unicode_width::UnicodeWidthChar;

/// How many columns a character takes: none for a control, combining or format character.
fn char_width(c: char) -> usize {
    if is_disallowed_control_or_invisible(c) {
        return 0;
    }
    UnicodeWidthChar::width(c).unwrap_or(0)
}

/// How many columns a string takes.
pub(crate) fn str_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// The longest start of `text` that fits in `width` columns.
fn truncate(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = char_width(c);
        if used + w > width {
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

/// `text` cut to `max_width` columns, ending in `…` when it was cut; empty when `max_width` is 0.
pub(crate) fn ellipsize(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        String::new()
    } else if str_width(text) <= max_width {
        text.to_owned()
    } else if max_width == 1 {
        "…".to_owned()
    } else {
        format!("{}…", truncate(text, max_width - 1))
    }
}

/// `raw` on one line, without escape sequences, controls or bidi characters.
pub(crate) fn single_line(raw: &str) -> String {
    let flat = raw.replace(['\n', '\r', '\t'], " ");
    sanitize_single_line_text(&flat).into_owned()
}

/// `text` cleaned and cut to at most `max_cols`, ending in `…` when cut and `max_cols > 1`.
pub(crate) fn fit_cols(text: &str, max_cols: u16) -> String {
    let clean = single_line(text);
    let limit = usize::from(max_cols);
    if str_width(&clean) <= limit {
        clean
    } else if limit <= 1 {
        truncate(&clean, limit)
    } else {
        ellipsize(&clean, limit)
    }
}

/// `area` limited to the cells `buf` has, so a widget never indexes outside it.
pub(crate) fn clip(area: Rect, buf: &Buffer) -> Rect {
    area.intersection(buf.area)
}

/// The columns `text` takes, saturating at `u16::MAX`.
pub(crate) fn cols(text: &str) -> u16 {
    u16::try_from(str_width(text)).unwrap_or(u16::MAX)
}

/// A text style of one foreground color that leaves the background alone.
pub(crate) fn fg(color: Color) -> Style {
    Style::new().fg(color)
}

/// `color` on the terminal's own background, for lines that cover whatever was drawn before.
pub(crate) fn opaque(color: Color) -> Style {
    Style::new().fg(color).bg(Color::Reset)
}

/// Draws `text` at `(x, y)` up to column `max_right` (exclusive), after dropping control and bidi
/// characters and turning line breaks into spaces; text that doesn't fit ends in `…`. A reset
/// background keeps the one already drawn.
/// Returns the column after the last cell written. The caller keeps `(x..max_right, y)` inside `buf`.
pub(crate) fn put_text(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    max_right: u16,
    text: &str,
    mut style: Style,
) -> u16 {
    if x >= max_right {
        return x;
    }
    let flat = text.replace(['\n', '\r', '\t'], " ");
    let clean = sanitize_terminal_text(&flat);
    let avail = usize::from(max_right - x);
    let shown = if str_width(&clean) <= avail {
        clean.into_owned()
    } else if avail <= 1 {
        truncate(&clean, avail)
    } else {
        ellipsize(&clean, avail)
    };
    if style.bg == Some(Color::Reset) {
        style.bg = None;
    }
    buf.set_string(x, y, &shown, style);
    x.saturating_add(cols(&shown)).min(max_right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_to_no_columns_is_empty() {
        assert_eq!(ellipsize("hello", 0), "");
        assert_eq!(ellipsize("hello", 1), "…");
        assert_eq!(ellipsize("hello", 4), "hel…");
        assert_eq!(ellipsize("hello", 5), "hello");
    }

    #[test]
    fn fit_cols_counts_wide_characters_and_strips_controls() {
        assert_eq!(fit_cols("コード", 5), "コー…");
        assert_eq!(fit_cols("a\u{202e}b\nc\x1b[31md", 10), "ab cd");
        assert_eq!(fit_cols("abc", 1), "a");
        assert_eq!(fit_cols("abc", 0), "");
    }

    #[test]
    fn put_text_stops_at_the_limit_and_keeps_the_background() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 1));
        buf.set_style(buf.area, Style::new().bg(Color::Blue));
        assert_eq!(
            put_text(&mut buf, 1, 0, 5, "abcdefgh", opaque(Color::Red)),
            5
        );
        let row: String = (0..8).map(|x| buf[(x, 0)].symbol()).collect();
        assert_eq!(row, " abc…   ");
        assert_eq!((buf[(1, 0)].fg, buf[(1, 0)].bg), (Color::Red, Color::Blue));
        assert_eq!(put_text(&mut buf, 5, 0, 5, "x", fg(Color::Red)), 5);
    }
}
