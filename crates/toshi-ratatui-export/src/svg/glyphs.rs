//! SVG geometry for box-drawing glyphs, block elements, text runs and background bands.

use std::fmt::Write as _;

use super::{CELL_H, CELL_W, PAD, Rgb, num, rgb_to_hex, xml_escape};

/// How a box-drawing glyph's four arms are drawn: left, right, up, down. 0 none, 1 light, 2 heavy, 3 double.
pub(super) fn box_arms(c: char) -> Option<[u8; 4]> {
    Some(match c {
        '─' => [1, 1, 0, 0],
        '│' => [0, 0, 1, 1],
        '┌' | '╭' => [0, 1, 0, 1],
        '┐' | '╮' => [1, 0, 0, 1],
        '└' | '╰' => [0, 1, 1, 0],
        '┘' | '╯' => [1, 0, 1, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        '━' => [2, 2, 0, 0],
        '┃' => [0, 0, 2, 2],
        '┏' => [0, 2, 0, 2],
        '┓' => [2, 0, 0, 2],
        '┗' => [0, 2, 2, 0],
        '┛' => [2, 0, 2, 0],
        '┣' => [0, 2, 2, 2],
        '┫' => [2, 0, 2, 2],
        '┳' => [2, 2, 0, 2],
        '┻' => [2, 2, 2, 0],
        '╋' => [2, 2, 2, 2],
        '═' => [3, 3, 0, 0],
        '║' => [0, 0, 3, 3],
        '╔' => [0, 3, 0, 3],
        '╗' => [3, 0, 0, 3],
        '╚' => [0, 3, 3, 0],
        '╝' => [3, 0, 3, 0],
        '╠' => [0, 3, 3, 3],
        '╣' => [3, 0, 3, 3],
        '╦' => [3, 3, 0, 3],
        '╩' => [3, 3, 3, 0],
        '╬' => [3, 3, 3, 3],
        // Single against double.
        '╒' => [0, 3, 0, 1],
        '╓' => [0, 1, 0, 3],
        '╕' => [3, 0, 0, 1],
        '╖' => [1, 0, 0, 3],
        '╘' => [0, 3, 1, 0],
        '╙' => [0, 1, 3, 0],
        '╛' => [3, 0, 1, 0],
        '╜' => [1, 0, 3, 0],
        '╞' => [0, 3, 1, 1],
        '╟' => [0, 1, 3, 3],
        '╡' => [3, 0, 1, 1],
        '╢' => [1, 0, 3, 3],
        '╤' => [3, 3, 0, 1],
        '╥' => [1, 1, 0, 3],
        '╧' => [3, 3, 1, 0],
        '╨' => [1, 1, 3, 0],
        '╪' => [3, 3, 1, 1],
        '╫' => [1, 1, 3, 3],
        // Light against heavy.
        '┍' => [0, 2, 0, 1],
        '┎' => [0, 1, 0, 2],
        '┑' => [2, 0, 0, 1],
        '┒' => [1, 0, 0, 2],
        '┕' => [0, 2, 1, 0],
        '┖' => [0, 1, 2, 0],
        '┙' => [2, 0, 1, 0],
        '┚' => [1, 0, 2, 0],
        '┝' => [0, 2, 1, 1],
        '┞' => [0, 1, 2, 1],
        '┟' => [0, 1, 1, 2],
        '┠' => [0, 1, 2, 2],
        '┡' => [0, 2, 2, 1],
        '┢' => [0, 2, 1, 2],
        '┥' => [2, 0, 1, 1],
        '┦' => [1, 0, 2, 1],
        '┧' => [1, 0, 1, 2],
        '┨' => [1, 0, 2, 2],
        '┩' => [2, 0, 2, 1],
        '┪' => [2, 0, 1, 2],
        '┭' => [2, 1, 0, 1],
        '┮' => [1, 2, 0, 1],
        '┯' => [2, 2, 0, 1],
        '┰' => [1, 1, 0, 2],
        '┱' => [2, 1, 0, 2],
        '┲' => [1, 2, 0, 2],
        '┵' => [2, 1, 1, 0],
        '┶' => [1, 2, 1, 0],
        '┷' => [2, 2, 1, 0],
        '┸' => [1, 1, 2, 0],
        '┹' => [2, 1, 2, 0],
        '┺' => [1, 2, 2, 0],
        '┽' => [2, 1, 1, 1],
        '┾' => [1, 2, 1, 1],
        '┿' => [2, 2, 1, 1],
        '╀' => [1, 1, 2, 1],
        '╁' => [1, 1, 1, 2],
        '╂' => [1, 1, 2, 2],
        '╃' => [2, 1, 2, 1],
        '╄' => [1, 2, 2, 1],
        '╅' => [2, 1, 1, 2],
        '╆' => [1, 2, 1, 2],
        '╇' => [2, 2, 2, 1],
        '╈' => [2, 2, 1, 2],
        '╉' => [2, 1, 2, 2],
        '╊' => [1, 2, 2, 2],
        // Half lines.
        '╴' => [1, 0, 0, 0],
        '╵' => [0, 0, 1, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 0, 1],
        '╸' => [2, 0, 0, 0],
        '╹' => [0, 0, 2, 0],
        '╺' => [0, 2, 0, 0],
        '╻' => [0, 0, 0, 2],
        '╼' => [1, 2, 0, 0],
        '╽' => [0, 0, 1, 2],
        '╾' => [2, 1, 0, 0],
        '╿' => [0, 0, 2, 1],
        _ => return None,
    })
}

/// A dashed line glyph: whether it runs along the row, how many dashes it has, and whether it is heavy.
pub(super) fn dash_spec(c: char) -> Option<(bool, usize, bool)> {
    Some(match c {
        '╌' => (true, 2, false),
        '╍' => (true, 2, true),
        '╎' => (false, 2, false),
        '╏' => (false, 2, true),
        '┄' => (true, 3, false),
        '┅' => (true, 3, true),
        '┆' => (false, 3, false),
        '┇' => (false, 3, true),
        '┈' => (true, 4, false),
        '┉' => (true, 4, true),
        '┊' => (false, 4, false),
        '┋' => (false, 4, true),
        _ => return None,
    })
}

/// Which sides of its cell a line-drawing glyph reaches: left, right, up, down.
pub fn glyph_arms(c: char) -> Option<[bool; 4]> {
    if let Some(arms) = box_arms(c) {
        return Some(arms.map(|weight| weight > 0));
    }
    dash_spec(c).map(|(horizontal, _, _)| {
        if horizontal {
            [true, true, false, false]
        } else {
            [false, false, true, true]
        }
    })
}

/// The share of each dash's period left empty on either side of it, so the dashes of neighbouring cells keep
/// the same rhythm.
const DASH_MARGIN: f64 = 0.15;

/// One `<line>` per dash of a dashed glyph in the cell at `(x0, y0)`.
pub(super) fn push_dashed_glyph(out: &mut String, c: char, x0: f64, y0: f64, color: &str) {
    let Some((horizontal, count, heavy)) = dash_spec(c) else {
        return;
    };
    let width = if heavy { 2.2 } else { 1.2 };
    let (cx, cy) = (x0 + CELL_W / 2.0, y0 + CELL_H / 2.0);
    let period = if horizontal { CELL_W } else { CELL_H } / count as f64;
    for i in 0..count {
        let from = period * (i as f64 + DASH_MARGIN);
        let to = period * (i as f64 + 1.0 - DASH_MARGIN);
        let (ax, ay, bx, by) = if horizontal {
            (x0 + from, cy, x0 + to, cy)
        } else {
            (cx, y0 + from, cx, y0 + to)
        };
        let _ = write!(
            out,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{color}\" stroke-width=\"{}\"/>",
            num(ax),
            num(ay),
            num(bx),
            num(by),
            num(width)
        );
    }
}

/// A rectangle of a block element, as fractions of the cell: `(x, y, w, h)`.
pub(super) type BlockRect = (f64, f64, f64, f64);

/// The rectangles of a block element and the share of the foreground they are filled with.
pub(super) fn block_parts(c: char) -> Option<(Vec<BlockRect>, f64)> {
    let full = |rect: BlockRect| Some((vec![rect], 1.0));
    let shade = |share: f64| Some((vec![(0.0, 0.0, 1.0, 1.0)], share));
    let quadrants = |upper_left: bool, upper_right: bool, lower_left: bool, lower_right: bool| {
        let mut rects = Vec::new();
        for (on, x, y) in [
            (upper_left, 0.0, 0.0),
            (upper_right, 0.5, 0.0),
            (lower_left, 0.0, 0.5),
            (lower_right, 0.5, 0.5),
        ] {
            if on {
                rects.push((x, y, 0.5, 0.5));
            }
        }
        Some((rects, 1.0))
    };
    match c {
        '█' => full((0.0, 0.0, 1.0, 1.0)),
        '▀' => full((0.0, 0.0, 1.0, 0.5)),
        '▔' => full((0.0, 0.0, 1.0, 0.125)),
        // Lower eighths, from one to seven.
        '▁'..='▇' => {
            let eighths = f64::from(c as u32 - '▁' as u32 + 1);
            full((0.0, 1.0 - eighths / 8.0, 1.0, eighths / 8.0))
        }
        // Left eighths, from seven down to one.
        '▉'..='▏' => {
            let eighths = f64::from(7 - (c as u32 - '▉' as u32));
            full((0.0, 0.0, eighths / 8.0, 1.0))
        }
        '▐' => full((0.5, 0.0, 0.5, 1.0)),
        '▕' => full((0.875, 0.0, 0.125, 1.0)),
        '░' => shade(0.25),
        '▒' => shade(0.5),
        '▓' => shade(0.75),
        '▖' => quadrants(false, false, true, false),
        '▗' => quadrants(false, false, false, true),
        '▘' => quadrants(true, false, false, false),
        '▙' => quadrants(true, false, true, true),
        '▚' => quadrants(true, false, false, true),
        '▛' => quadrants(true, true, true, false),
        '▜' => quadrants(true, true, false, true),
        '▝' => quadrants(false, true, false, false),
        '▞' => quadrants(false, true, true, false),
        '▟' => quadrants(false, true, true, true),
        _ => None,
    }
}

/// The `<line>` and `<path>` elements of one box-drawing glyph in the cell at `(x0, y0)`.
pub(super) fn push_box_glyph(out: &mut String, c: char, x0: f64, y0: f64, color: &str) {
    let Some(arms) = box_arms(c) else {
        return;
    };
    let (x1, y1) = (x0 + CELL_W, y0 + CELL_H);
    let (cx, cy) = (x0 + CELL_W / 2.0, y0 + CELL_H / 2.0);
    let line = |out: &mut String, ax: f64, ay: f64, bx: f64, by: f64, width: f64| {
        let _ = write!(
            out,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{color}\" stroke-width=\"{}\"/>",
            num(ax),
            num(ay),
            num(bx),
            num(by),
            num(width)
        );
    };
    let [left, right, up, down] = arms;
    if matches!(c, '╭' | '╮' | '╰' | '╯') {
        // A rounded corner: from the middle of one edge, a quarter turn to the middle of the next.
        let r = (CELL_W.min(CELL_H) / 2.0).min(4.2);
        let hx = if right > 0 { x1 } else { x0 };
        let hy = if down > 0 { y1 } else { y0 };
        let dx = if right > 0 { 1.0 } else { -1.0 };
        let dy = if down > 0 { 1.0 } else { -1.0 };
        let _ = write!(
            out,
            "<path d=\"M{} {}L{} {}Q{} {} {} {}L{} {}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.2\"/>",
            num(hx),
            num(cy),
            num(cx + dx * r),
            num(cy),
            num(cx),
            num(cy),
            num(cx),
            num(cy + dy * r),
            num(cx),
            num(hy)
        );
        return;
    }
    let thickness = |w: u8| if w == 2 { 2.2 } else { 1.2 };
    let widest = arms.iter().copied().map(thickness).fold(0.0, f64::max);
    let reach = widest / 2.0;
    if arms.contains(&3) {
        // Double lines are two rails 2 apart; the other arms of the same glyph (single against double) stay one
        // line and stop at the rail they meet.
        let d = 2.0;
        let (hl, hr, vu, vd) = (left > 0, right > 0, up > 0, down > 0);
        let h_double = left == 3 || right == 3;
        let v_double = up == 3 || down == 3;
        if h_double {
            // The two horizontal rails, each broken where a double vertical arm passes through it.
            for (y, broken) in [(cy - d, v_double && vu), (cy + d, v_double && vd)] {
                if broken {
                    if hl {
                        line(out, x0, y, cx - d, y, 1.0);
                    }
                    if hr {
                        line(out, cx + d, y, x1, y, 1.0);
                    }
                } else {
                    let (from, to) = if v_double {
                        (if hl { x0 } else { cx - d }, if hr { x1 } else { cx + d })
                    } else {
                        (if hl { x0 } else { cx }, if hr { x1 } else { cx })
                    };
                    line(out, from, y, to, y, 1.0);
                }
            }
        } else {
            if hl {
                let end = match (v_double, hr) {
                    (true, true) => cx - d,
                    (true, false) => cx + d,
                    (false, _) => cx + reach,
                };
                line(out, x0, cy, end, cy, thickness(left));
            }
            if hr {
                let start = match (v_double, hl) {
                    (true, true) => cx + d,
                    (true, false) => cx - d,
                    (false, _) => cx - reach,
                };
                line(out, start, cy, x1, cy, thickness(right));
            }
        }
        if v_double {
            // The two vertical rails, each broken where a double horizontal arm passes through it.
            for (x, broken) in [(cx - d, h_double && hl), (cx + d, h_double && hr)] {
                if broken {
                    if vu {
                        line(out, x, y0, x, cy - d, 1.0);
                    }
                    if vd {
                        line(out, x, cy + d, x, y1, 1.0);
                    }
                } else {
                    let (from, to) = if h_double {
                        (if vu { y0 } else { cy - d }, if vd { y1 } else { cy + d })
                    } else {
                        (if vu { y0 } else { cy }, if vd { y1 } else { cy })
                    };
                    line(out, x, from, x, to, 1.0);
                }
            }
        } else {
            if vu {
                let end = match (h_double, vd) {
                    (true, true) => cy - d,
                    (true, false) => cy + d,
                    (false, _) => cy + reach,
                };
                line(out, cx, y0, cx, end, thickness(up));
            }
            if vd {
                let start = match (h_double, vu) {
                    (true, true) => cy + d,
                    (true, false) => cy - d,
                    (false, _) => cy - reach,
                };
                line(out, cx, start, cx, y1, thickness(down));
            }
        }
        return;
    }
    if left > 0 {
        line(out, x0, cy, cx + reach, cy, thickness(left));
    }
    if right > 0 {
        line(out, cx - reach, cy, x1, cy, thickness(right));
    }
    if up > 0 {
        line(out, cx, y0, cx, cy + reach, thickness(up));
    }
    if down > 0 {
        line(out, cx, cy - reach, cx, y1, thickness(down));
    }
}

/// A pending run of text on one row.
pub(super) struct TextRun {
    pub(super) x: f64,
    pub(super) text: String,
    pub(super) cols: usize,
    pub(super) fg: Rgb,
    pub(super) bold: bool,
    pub(super) italic: bool,
}

pub(super) fn flush_run(out: &mut String, run: Option<TextRun>, y: f64) {
    let Some(run) = run else {
        return;
    };
    let _ = write!(
        out,
        "<text x=\"{}\" y=\"{}\" fill=\"{}\"{}{} xml:space=\"preserve\"",
        num(run.x),
        num(y),
        rgb_to_hex(run.fg),
        if run.bold {
            " font-weight=\"bold\""
        } else {
            ""
        },
        if run.italic {
            " font-style=\"italic\""
        } else {
            ""
        },
    );
    if run.cols > 1 {
        let _ = write!(
            out,
            " textLength=\"{}\" lengthAdjust=\"spacing\"",
            num(run.cols as f64 * CELL_W)
        );
    }
    let _ = write!(out, ">{}</text>", xml_escape(&run.text));
}

/// A horizontal decoration (underline or strikethrough) over a stretch of columns.
pub(super) struct Decoration {
    pub(super) row: usize,
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) strike: bool,
    pub(super) color: Rgb,
}

/// A run of equal background on one row: `(first column, end column, color)`.
pub(super) type BackgroundRun = (usize, usize, Rgb);

pub(super) fn emit_background(
    out: &mut String,
    run: Option<BackgroundRun>,
    page_bg: Rgb,
    origin_x: f64,
    row_y: f64,
) {
    if let Some((from, to, color)) = run
        && color != page_bg
    {
        let _ = write!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            num(origin_x + from as f64 * CELL_W),
            num(row_y),
            num((to - from) as f64 * CELL_W),
            num(CELL_H),
            rgb_to_hex(color)
        );
    }
}

impl TextRun {
    /// The column the run starts in.
    pub(super) fn start_col(&self) -> usize {
        ((self.x - PAD) / CELL_W).round() as usize
    }
}
