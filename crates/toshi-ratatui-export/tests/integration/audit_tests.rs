use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Style};
use toshi_ratatui_export::audit::{
    AuditOptions, BufferAudit, CONTRAST_ERROR_BELOW, Finding, Region, Severity, audit_buffer,
};
use toshi_ratatui_export::{AnsiPalette, contrast_ratio};

use super::{blank, plain};

const RULE: &str = "────────────────────";

fn audit(buffer: &Buffer) -> BufferAudit {
    audit_buffer(buffer, &AnsiPalette::DARK, &AuditOptions::default())
}

fn audit_styled(text: &str, fg: Color, bg: Color) -> BufferAudit {
    let mut buffer = blank(30, 2);
    buffer.set_string(0, 0, text, Style::new().fg(fg).bg(bg));
    audit(&buffer)
}

fn has_rule(audit: &BufferAudit, rule: &str) -> bool {
    audit.findings.iter().any(|f| f.rule == rule)
}

#[test]
fn contrast_ratio_matches_wcag_reference_values() {
    let white = (255, 255, 255);
    assert!((contrast_ratio(white, (0, 0, 0)) - 21.0).abs() < 1e-9);
    assert!((contrast_ratio((0, 0, 0), white) - 21.0).abs() < 1e-9);
    assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-9);
    // #767676 is the lightest grey that passes AA (4.5:1) on white.
    assert!((contrast_ratio((118, 118, 118), white) - 4.54).abs() < 0.01);
    assert!((contrast_ratio((255, 0, 0), white) - 4.0).abs() < 0.01);
}

#[test]
fn white_on_black_is_the_widest_contrast() {
    let audit = audit_styled("hello", Color::Rgb(255, 255, 255), Color::Rgb(0, 0, 0));
    assert!((audit.min_contrast_ratio - 21.0).abs() < 0.01, "{audit:?}");
    assert!(audit.findings.is_empty(), "{audit:?}");
}

#[test]
fn grey_on_grey_is_an_error() {
    let audit = audit_styled(
        "faint",
        Color::Rgb(120, 120, 120),
        Color::Rgb(118, 118, 118),
    );
    assert!(audit.min_contrast_ratio < CONTRAST_ERROR_BELOW);
    assert!(
        audit.findings.iter().any(|f| f.rule == "wcag-contrast"
            && f.severity == Severity::Error
            && f.row == Some(0)),
        "{audit:?}"
    );
    assert_eq!(audit.count(Severity::Error), 1);
}

#[test]
fn middling_contrast_is_only_a_warning() {
    let audit = audit_styled("meh", Color::Rgb(140, 140, 140), Color::Rgb(90, 90, 90));
    assert_eq!(audit.count(Severity::Warning), 1, "{audit:?}");
    assert_eq!(audit.count(Severity::Error), 0, "{audit:?}");
}

#[test]
fn a_control_character_in_a_cell_is_found() {
    let mut buffer = plain(10, 2, &[(0, 0, "ab")]);
    buffer[(3, 0)].set_symbol("\u{1b}");
    let found = audit(&buffer);
    assert!(
        found
            .findings
            .iter()
            .any(|f| f.rule == "control-escape-leak" && f.row == Some(0)),
        "{found:?}"
    );

    let clean = audit(&blank(10, 2));
    assert!(clean.findings.is_empty(), "{clean:?}");
}

#[test]
fn visible_escape_residue_is_found() {
    let audit = audit(&plain(30, 2, &[(0, 0, "out [0m done")]));
    assert!(has_rule(&audit, "control-escape-leak"), "{audit:?}");
}

#[test]
fn a_cut_off_box_is_found_and_a_whole_one_is_not() {
    let whole = audit(&plain(
        8,
        4,
        &[(0, 0, "╭────╮"), (0, 1, "│    │"), (0, 2, "╰────╯")],
    ));
    assert!(whole.findings.is_empty(), "{whole:?}");

    // The sides were cut away, leaving corners that lead nowhere.
    let cut = audit(&plain(8, 4, &[(0, 0, "╭────╮")]));
    assert!(has_rule(&cut, "border-clip"), "{cut:?}");

    // A corner on the last column has no line to its right.
    let edge = audit(&plain(8, 4, &[(7, 0, "╭"), (7, 1, "│")]));
    assert!(has_rule(&edge, "border-clip"), "{edge:?}");
}

#[test]
fn border_arms_must_meet_the_corner_they_are_next_to() {
    let whole = audit(&plain(6, 3, &[(0, 0, "┌┐"), (0, 1, "└┘")]));
    assert!(whole.findings.is_empty(), "{whole:?}");

    // The neighbor is a corner too, but it has no arm back.
    for (top, bottom, side) in [("┌┌", "└┘", "right"), ("┌┐", "┌┘", "below")] {
        let audit = audit(&plain(6, 3, &[(0, 0, top), (0, 1, bottom)]));
        assert!(
            audit
                .findings
                .iter()
                .any(|f| f.rule == "border-clip" && f.row == Some(0) && f.detail.contains(side)),
            "{side}: {audit:?}"
        );
    }
}

fn over_budget() -> Buffer {
    let mut buffer = plain(20, 20, &[(0, 9, "some text")]);
    for y in 0..8 {
        buffer.set_string(0, y, RULE, Style::new());
    }
    buffer
}

#[test]
fn a_tall_buffer_of_mostly_rules_blows_the_chrome_budget() {
    let over = audit(&over_budget());
    assert_eq!(over.chrome_rows, 8);
    assert_eq!(over.content_rows, 1);
    assert!(has_rule(&over, "chrome-budget"), "{over:?}");
    assert_eq!(over.count(Severity::Warning), 1, "{over:?}");

    // Close to the budget is only a note.
    let mut close = blank(20, 20);
    for y in 0..9 {
        let text = if y < 5 { RULE } else { "some text" };
        close.set_string(0, y, text, Style::new());
    }
    let close = audit(&close);
    assert_eq!(close.count(Severity::Info), 1, "{close:?}");
    assert_eq!(close.count(Severity::Warning), 0, "{close:?}");

    let short = audit(&plain(20, 10, &[(0, 0, RULE)]));
    assert!(!has_rule(&short, "chrome-budget"), "{short:?}");
}

#[test]
fn the_chrome_budget_can_be_waived() {
    let buffer = over_budget();
    let options = AuditOptions {
        chrome_budget: None,
        ..AuditOptions::default()
    };
    let waived = audit_buffer(&buffer, &AnsiPalette::DARK, &options);
    assert!(!has_rule(&waived, "chrome-budget"), "{waived:?}");
    assert_eq!(
        waived.chrome_rows,
        audit(&buffer).chrome_rows,
        "only the finding goes"
    );
}

#[test]
fn punctuation_and_emoji_only_rows_count_as_content() {
    let audit = audit(&plain(
        20,
        20,
        &[
            (0, 0, RULE),
            (0, 1, "..."),
            (0, 2, "🎉"),
            (0, 3, "┃ ›"),
            (0, 4, "┃"),
        ],
    ));
    assert_eq!(audit.content_rows, 3, "{audit:?}");
    assert_eq!(audit.chrome_rows, 2, "{audit:?}");
    assert!((audit.chrome_ratio - 0.4).abs() < 1e-9, "{audit:?}");
}

#[test]
fn regions_must_be_non_empty_and_inside_the_buffer() {
    let region = |label: &str, rect| Region {
        label: label.into(),
        rect,
    };
    let regions = [
        region("whole", Rect::new(0, 0, 10, 4)),
        region("empty", Rect::new(2, 1, 0, 1)),
        region("overflowing", Rect::new(8, 2, 5, 1)),
    ];
    let options = AuditOptions {
        regions: &regions,
        ..AuditOptions::default()
    };
    let audit = audit_buffer(&blank(10, 4), &AnsiPalette::DARK, &options);
    let found: Vec<_> = audit
        .findings
        .iter()
        .map(|f| (f.rule, f.row, f.detail.split(' ').next().unwrap()))
        .collect();
    assert_eq!(
        found,
        [
            ("hitbox-bounds", Some(1), "empty"),
            ("hitbox-bounds", Some(2), "overflowing"),
        ]
    );
}

#[test]
fn findings_serialize_with_lowercase_severity() {
    let finding = Finding {
        severity: Severity::Warning,
        rule: "wcag-contrast",
        row: Some(2),
        detail: "x".into(),
    };
    let json = serde_json::to_value(&finding).unwrap();
    assert_eq!(json["severity"], "warning");
    assert_eq!(json["row"], 2);
}
