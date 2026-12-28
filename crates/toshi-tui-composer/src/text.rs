//! Terminal-safe display sanitization, column width measurement, truncation, and span helpers.

use ratatui_core::style::Style;
use ratatui_core::text::Span;
use toshi_text_sanitize::{is_disallowed_control_or_invisible, sanitize_single_line_text};
use unicode_width::UnicodeWidthChar;

/// Reserved mark replaced by [`sanitize_display`] so untrusted labels cannot mimic host chrome.
const RESERVED_MARK: char = '⏺';

/// Stand-in glyph used in place of [`RESERVED_MARK`].
const RESERVED_MARK_STAND_IN: &str = "•";

/// Sanitize an untrusted single-line label (filename, command name, description, attachment label)
/// for safe terminal display: replaces `⏺` with `•`, removes escape sequences (C1 and
/// DCS/SOS/PM/APC/OSC payloads included), turns line breaks and tabs into spaces, and strips
/// disallowed controls, bidi overrides/isolates, zero-width characters, and soft hyphens.
pub fn sanitize_display(text: &str) -> String {
    let replaced = text.replace(RESERVED_MARK, RESERVED_MARK_STAND_IN);
    sanitize_single_line_text(&replaced).into_owned()
}

/// Display width in terminal columns for one character (`0` for unsafe/control/invisible chars).
pub fn char_width(c: char) -> usize {
    if is_disallowed_control_or_invisible(c) {
        return 0;
    }
    UnicodeWidthChar::width(c).unwrap_or(0)
}

/// Display width in terminal columns for a string.
pub fn str_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// Longest prefix of `text` that fits within `width` terminal columns.
pub fn truncate(text: &str, width: usize) -> String {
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

/// Append `text` split into alternating `normal` and `matched` spans according to sorted
/// character indices in `highlights`.
pub(crate) fn push_highlighted_spans(
    spans: &mut Vec<Span<'static>>,
    text: &str,
    highlights: &[usize],
    normal: Style,
    matched: Style,
) {
    if highlights.is_empty() {
        spans.push(Span::styled(text.to_owned(), normal));
        return;
    }
    let mut buf = String::new();
    let mut cur_hi = false;
    let mut hi_pos = 0usize;
    for (i, ch) in text.chars().enumerate() {
        while hi_pos < highlights.len() && highlights[hi_pos] < i {
            hi_pos += 1;
        }
        let is_hi = highlights.get(hi_pos) == Some(&i);
        if i > 0 && is_hi != cur_hi && !buf.is_empty() {
            spans.push(Span::styled(
                std::mem::take(&mut buf),
                if cur_hi { matched } else { normal },
            ));
        }
        cur_hi = is_hi;
        buf.push(ch);
    }
    if !buf.is_empty() {
        spans.push(Span::styled(buf, if cur_hi { matched } else { normal }));
    }
}
