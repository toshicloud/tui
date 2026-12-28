//! Buffer audits: mechanical checks a rendered buffer must pass before a person looks at it.
//!
//! Each rule is a pure function of the buffer and the colors, so a finding is reproducible. A finding has a severity:
//! `error` is a defect, `warning` is something to look at, `info` is a note.
//!
//! [`audit_buffer`] runs every rule. To mix in rules of your own, push to [`BufferAudit::findings`], or call the
//! `check_*` functions one by one with a shared `Vec<Finding>`.

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use serde::Serialize;

use crate::color::{RgbResolver, cell_colors, contrast_ratio};
use crate::layout::{buffer_chars, is_blank, layout_row, row_cells};
use crate::svg::glyph_arms;

/// Contrast below this is an error: text this faint can't be read.
pub const CONTRAST_ERROR_BELOW: f64 = 2.0;
/// Contrast below this is a warning.
pub const CONTRAST_WARN_BELOW: f64 = 3.0;

const CORNERS_LEFT_TOP: &str = "┌╭┏╔";
const CORNERS_LEFT_BOTTOM: &str = "└╰┗╚";
const CORNERS_RIGHT_TOP: &str = "┐╮┓╗";
const CORNERS_RIGHT_BOTTOM: &str = "┘╯┛╝";

/// How bad a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// A note.
    Info,
    /// Worth a look.
    Warning,
    /// A defect.
    Error,
}

/// One thing an audit found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// How bad it is.
    pub severity: Severity,
    /// The rule that found it.
    pub rule: &'static str,
    /// The row it is on, when it is on one.
    pub row: Option<usize>,
    /// What is wrong.
    pub detail: String,
}

/// The result of auditing one buffer.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BufferAudit {
    /// The lowest contrast ratio among the text cells, 21.0 when there are none.
    pub min_contrast_ratio: f64,
    /// Rows holding only border and block glyphs.
    pub chrome_rows: usize,
    /// Rows holding text.
    pub content_rows: usize,
    /// `chrome_rows` as a share of the non-blank rows.
    pub chrome_ratio: f64,
    /// Everything the rules found, in row order within each rule.
    pub findings: Vec<Finding>,
}

impl BufferAudit {
    /// How many findings have `severity`.
    pub fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.severity == severity)
            .count()
    }
}

/// How much of a tall screen may be borders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeBudget {
    /// Buffers at least this tall are held to the budget.
    pub min_height: usize,
    /// The share of non-blank rows chrome may take.
    pub max_ratio: f64,
    /// Chrome above this share, up to the budget, is noted.
    pub note_ratio: f64,
}

impl Default for ChromeBudget {
    fn default() -> Self {
        Self {
            min_height: 20,
            max_ratio: 0.60,
            note_ratio: 0.50,
        }
    }
}

/// A named area the application drew or listens on, such as a click target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// What to call it in a finding.
    pub label: String,
    /// Where it is, in the buffer's own coordinates.
    pub rect: Rect,
}

/// What [`audit_buffer`] checks besides the cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuditOptions<'a> {
    /// Regions that must be non-empty and inside the buffer.
    pub regions: &'a [Region],
    /// The chrome budget; `None` for a screen that is meant to be mostly border, such as a full-screen dialog.
    pub chrome_budget: Option<ChromeBudget>,
}

impl Default for AuditOptions<'_> {
    fn default() -> Self {
        Self {
            regions: &[],
            chrome_budget: Some(ChromeBudget::default()),
        }
    }
}

fn is_border_glyph(c: char) -> bool {
    ('\u{2500}'..='\u{259f}').contains(&c)
}

/// Audit `buffer` as drawn with `colors`.
pub fn audit_buffer<R: RgbResolver + ?Sized>(
    buffer: &Buffer,
    colors: &R,
    options: &AuditOptions<'_>,
) -> BufferAudit {
    let rows = buffer_chars(buffer);

    let mut findings = Vec::new();
    let min_contrast_ratio = check_contrast(buffer, colors, &mut findings);
    check_border_clip(&rows, &mut findings);
    check_control_leak(buffer, &rows, &mut findings);
    check_regions(buffer.area, options.regions, &mut findings);

    let (chrome_rows, content_rows) = count_rows(&rows);
    if let Some(budget) = &options.chrome_budget {
        check_chrome_budget(&rows, budget, &mut findings);
    }

    BufferAudit {
        min_contrast_ratio,
        chrome_rows,
        content_rows,
        chrome_ratio: chrome_ratio(chrome_rows, content_rows),
        findings,
    }
}

/// How many rows hold only border and block glyphs, and how many hold anything else. Blank rows are neither.
fn count_rows(rows: &[Vec<char>]) -> (usize, usize) {
    let mut chrome_rows = 0;
    let mut content_rows = 0;
    for row in rows {
        // Every visible row counts: one with anything but border glyphs on it (words, punctuation, emoji) is
        // content, one with only border glyphs is chrome.
        let mut visible = row.iter().filter(|c| !c.is_whitespace()).peekable();
        if visible.peek().is_none() {
            continue;
        }
        if visible.all(|c| is_border_glyph(*c)) {
            chrome_rows += 1;
        } else {
            content_rows += 1;
        }
    }
    (chrome_rows, content_rows)
}

fn chrome_ratio(chrome_rows: usize, content_rows: usize) -> f64 {
    let non_blank = chrome_rows + content_rows;
    if non_blank == 0 {
        0.0
    } else {
        chrome_rows as f64 / non_blank as f64
    }
}

/// `chrome-budget`: in a tall buffer, rows of nothing but borders must leave room for content. `rows` is the buffer as
/// [`buffer_chars`] gives it.
pub fn check_chrome_budget(rows: &[Vec<char>], budget: &ChromeBudget, findings: &mut Vec<Finding>) {
    let (chrome_rows, content_rows) = count_rows(rows);
    let ratio = chrome_ratio(chrome_rows, content_rows);
    if rows.len() < budget.min_height || ratio <= budget.note_ratio {
        return;
    }
    let non_blank = chrome_rows + content_rows;
    let (share, max) = (ratio * 100.0, budget.max_ratio * 100.0);
    let over = ratio > budget.max_ratio;
    findings.push(Finding {
        severity: if over { Severity::Warning } else { Severity::Info },
        rule: "chrome-budget",
        row: None,
        detail: if over {
            format!(
                "{chrome_rows} of {non_blank} non-blank rows are chrome ({share:.0}%), over the {max:.0}% budget"
            )
        } else {
            format!("chrome is {share:.0}% of the non-blank rows, close to the {max:.0}% budget")
        },
    });
}

/// `hitbox-bounds`: every region is non-empty and inside `area`, so no click lands on a region nothing is drawn in.
pub fn check_regions(area: Rect, regions: &[Region], findings: &mut Vec<Finding>) {
    for region in regions
        .iter()
        .filter(|r| r.rect.is_empty() || area.union(r.rect) != area)
    {
        findings.push(Finding {
            severity: Severity::Error,
            rule: "hitbox-bounds",
            row: Some(usize::from(region.rect.y)),
            detail: format!(
                "{} at {:?} is empty or outside the frame {area:?}",
                region.label, region.rect
            ),
        });
    }
}

/// `wcag-contrast`: text cells (not blanks, not border glyphs) against their own background. One finding per row, for
/// its worst cell. Returns the lowest ratio seen, 21.0 when there is no text.
pub fn check_contrast<R: RgbResolver + ?Sized>(
    buffer: &Buffer,
    colors: &R,
    findings: &mut Vec<Finding>,
) -> f64 {
    let mut lowest = 21.0_f64;
    for y in 0..usize::from(buffer.area.height) {
        let mut worst: Option<(f64, usize, String)> = None;
        for slot in layout_row(buffer, y) {
            if is_blank(&slot) || slot.symbol.chars().all(is_border_glyph) {
                continue;
            }
            let (fg, bg) = cell_colors(slot.style, colors);
            let ratio = contrast_ratio(fg, bg);
            lowest = lowest.min(ratio);
            if ratio < CONTRAST_WARN_BELOW && worst.as_ref().is_none_or(|(w, _, _)| ratio < *w) {
                worst = Some((ratio, slot.col, slot.symbol.to_string()));
            }
        }
        if let Some((ratio, col, symbol)) = worst {
            let severity = if ratio < CONTRAST_ERROR_BELOW {
                Severity::Error
            } else {
                Severity::Warning
            };
            findings.push(Finding {
                severity,
                rule: "wcag-contrast",
                row: Some(y),
                detail: format!(
                    "contrast {ratio:.2}:1 at column {col} ({symbol:?}); readable text needs at least {CONTRAST_WARN_BELOW:.1}:1"
                ),
            });
        }
    }
    lowest
}

fn char_at(rows: &[Vec<char>], x: isize, y: isize) -> Option<char> {
    if x < 0 || y < 0 {
        return None;
    }
    rows.get(y as usize)
        .and_then(|row| row.get(x as usize))
        .copied()
}

/// `border-clip`: a corner glyph needs the line it turns from on each side it opens to; a missing neighbor means the
/// box was cut off, by the buffer's edge or by a layout that drew over it. `rows` is the buffer as [`buffer_chars`]
/// gives it.
pub fn check_border_clip(rows: &[Vec<char>], findings: &mut Vec<Finding>) {
    for (y, row) in rows.iter().enumerate() {
        for (x, &c) in row.iter().enumerate() {
            let opens_right = CORNERS_LEFT_TOP.contains(c) || CORNERS_LEFT_BOTTOM.contains(c);
            let opens_left = CORNERS_RIGHT_TOP.contains(c) || CORNERS_RIGHT_BOTTOM.contains(c);
            let opens_down = CORNERS_LEFT_TOP.contains(c) || CORNERS_RIGHT_TOP.contains(c);
            let opens_up = CORNERS_LEFT_BOTTOM.contains(c) || CORNERS_RIGHT_BOTTOM.contains(c);
            if !(opens_right || opens_left || opens_down || opens_up) {
                continue;
            }
            let (xi, yi) = (x as isize, y as isize);
            let mut missing = Vec::new();
            // The neighbor must reach back: a line to the right of a corner needs a left arm.
            let reaches = |dx: isize, dy: isize, arm: usize| {
                char_at(rows, xi + dx, yi + dy)
                    .and_then(glyph_arms)
                    .is_some_and(|arms| arms[arm])
            };
            if opens_right && !reaches(1, 0, 0) {
                missing.push("right");
            }
            if opens_left && !reaches(-1, 0, 1) {
                missing.push("left");
            }
            if opens_down && !reaches(0, 1, 2) {
                missing.push("below");
            }
            if opens_up && !reaches(0, -1, 3) {
                missing.push("above");
            }
            if !missing.is_empty() {
                findings.push(Finding {
                    severity: Severity::Error,
                    rule: "border-clip",
                    row: Some(y),
                    detail: format!(
                        "corner {c:?} at column {x} has no border {}",
                        missing.join(" or ")
                    ),
                });
            }
        }
    }
}

/// `control-escape-leak`: control characters in a cell, or the visible residue of an escape sequence in the text.
/// `rows` is `buffer` as [`buffer_chars`] gives it.
pub fn check_control_leak(buffer: &Buffer, rows: &[Vec<char>], findings: &mut Vec<Finding>) {
    const RESIDUE: [&str; 3] = ["^[[", "[0m", "[38;"];
    for (y, chars) in rows.iter().enumerate() {
        let controls: Vec<usize> = row_cells(buffer, y)
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.symbol().chars().any(char::is_control))
            .map(|(x, _)| x)
            .collect();
        if let Some(first) = controls.first() {
            findings.push(Finding {
                severity: Severity::Error,
                rule: "control-escape-leak",
                row: Some(y),
                detail: format!(
                    "{} cell(s) hold a control character, the first at column {first}",
                    controls.len()
                ),
            });
            continue;
        }
        let text: String = chars.iter().collect();
        if let Some(found) = RESIDUE.iter().find(|needle| text.contains(**needle)) {
            findings.push(Finding {
                severity: Severity::Error,
                rule: "control-escape-leak",
                row: Some(y),
                detail: format!("the row shows escape-sequence residue {found:?}"),
            });
        }
    }
}
