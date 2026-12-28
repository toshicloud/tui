use ratatui_core::buffer::{Buffer, CellDiffOption};
use ratatui_core::layout::{Position, Rect};
use ratatui_core::style::{Color, Modifier, Style};
use serde_json::json;
use toshi_ratatui_export::{
    AnsiOptions, AnsiPalette, NamedColors, RgbResolver, SvgOptions, buffer_to_ansi, buffer_to_html,
    buffer_to_json, buffer_to_svg, buffer_to_text, cell_colors, layout_row, rgb_to_hex, row_text,
};
use unicode_width::UnicodeWidthStr;

use super::{blank, plain};

const DARK: AnsiPalette = AnsiPalette::DARK;

fn svg(buffer: &Buffer) -> String {
    buffer_to_svg(buffer, &DARK, &SvgOptions::default())
}

fn one_cell_svg(glyph: &str) -> String {
    svg(&plain(1, 1, &[(0, 0, glyph)]))
}

#[test]
fn svg_is_well_formed_and_escapes_xml() {
    let buffer = plain(20, 2, &[(0, 0, "<a & \"b\" 'c'>")]);
    let options = SvgOptions {
        title: "t<1> & \"x\"\u{1b}",
        cursor: None,
    };
    let svg = buffer_to_svg(&buffer, &DARK, &options);
    assert!(svg.starts_with("<svg "), "{svg}");
    assert!(svg.ends_with("</svg>"));
    assert!(
        svg.contains("&lt;a &amp; &quot;b&quot; &apos;c&apos;&gt;"),
        "{svg}"
    );
    assert!(svg.contains("t&lt;1&gt; &amp; &quot;x&quot;"));
    assert!(!svg.contains("<a &"), "raw markup must not leak");
    assert!(!svg.contains('\u{1b}'), "XML can't hold an escape");
}

#[test]
fn svg_draws_box_drawing_and_blocks_as_geometry() {
    let svg = svg(&plain(
        4,
        3,
        &[(0, 0, "╭──╮"), (0, 1, "│██│"), (0, 2, "╚══╝")],
    ));
    assert!(svg.contains("<line "), "{svg}");
    assert!(svg.contains("<path "), "rounded corners are quarter turns");
    assert!(svg.contains("<rect "), "{svg}");
    for glyph in ['╭', '─', '│', '█', '╚'] {
        assert!(!svg.contains(glyph), "{glyph} is drawn, not typed");
    }
}

#[test]
fn svg_places_dashed_mixed_fractional_and_quadrant_glyphs_at_exact_coordinates() {
    // The cell starts at (12, 12) and is 8.4 by 17 with its middle at (16.2, 20.5).
    let dashed = one_cell_svg("┄");
    assert_eq!(dashed.matches("<line ").count(), 3, "{dashed}");
    assert!(
        dashed.contains("<line x1=\"12.42\" y1=\"20.5\" x2=\"14.38\" y2=\"20.5\""),
        "{dashed}"
    );
    let heavy = one_cell_svg("┇");
    assert_eq!(heavy.matches("<line ").count(), 3, "{heavy}");
    assert!(
        heavy.contains("<line x1=\"16.2\" y1=\"12.85\" x2=\"16.2\" y2=\"16.82\""),
        "{heavy}"
    );
    assert!(heavy.contains("stroke-width=\"2.2\""));

    // A rounded corner: right edge, quarter turn, bottom edge.
    let rounded = one_cell_svg("╭");
    assert!(
        rounded.contains("<path d=\"M20.4 20.5L20.4 20.5Q16.2 20.5 16.2 24.7L16.2 29\""),
        "{rounded}"
    );

    // Single against double: two rails to the right, one stem down that spans both.
    let corner = one_cell_svg("╒");
    assert_eq!(corner.matches("<line ").count(), 3, "{corner}");
    assert!(corner.contains("<line x1=\"16.2\" y1=\"18.5\" x2=\"20.4\" y2=\"18.5\""));
    assert!(corner.contains("<line x1=\"16.2\" y1=\"22.5\" x2=\"20.4\" y2=\"22.5\""));
    assert!(corner.contains("<line x1=\"16.2\" y1=\"18.5\" x2=\"16.2\" y2=\"29\""));
    // Double rails across, the single stem stops at each rail.
    let cross = one_cell_svg("╪");
    assert_eq!(cross.matches("<line ").count(), 4, "{cross}");
    assert!(cross.contains("<line x1=\"16.2\" y1=\"12\" x2=\"16.2\" y2=\"18.5\""));
    assert!(cross.contains("<line x1=\"16.2\" y1=\"22.5\" x2=\"16.2\" y2=\"29\""));

    // Two eighths up from the bottom: 4.25 tall, starting 12.75 into the cell.
    let lower = one_cell_svg("▂");
    assert!(
        lower.contains("<rect x=\"12\" y=\"24.75\" width=\"8.4\" height=\"4.25\""),
        "{lower}"
    );
    // Two eighths from the left: 2.1 wide.
    let left = one_cell_svg("▎");
    assert!(
        left.contains("<rect x=\"12\" y=\"12\" width=\"2.1\" height=\"17\""),
        "{left}"
    );
    // Three quadrants: upper right, lower left, lower right.
    let quadrants = one_cell_svg("▟");
    assert_eq!(
        quadrants.matches("<rect ").count(),
        4,
        "the page plus three: {quadrants}"
    );
    for rect in [
        "<rect x=\"16.2\" y=\"12\" width=\"4.2\" height=\"8.5\"",
        "<rect x=\"12\" y=\"20.5\" width=\"4.2\" height=\"8.5\"",
        "<rect x=\"16.2\" y=\"20.5\" width=\"4.2\" height=\"8.5\"",
    ] {
        assert!(quadrants.contains(rect), "{rect} in {quadrants}");
    }
    let upper_left = one_cell_svg("▘");
    assert!(upper_left.contains("<rect x=\"12\" y=\"12\" width=\"4.2\" height=\"8.5\""));
    for glyph in ["┄", "┇", "╭", "╒", "╪", "▂", "▎", "▟", "▘"] {
        assert!(
            !one_cell_svg(glyph).contains(glyph),
            "{glyph} is drawn, not typed"
        );
    }
}

#[test]
fn svg_places_each_braille_glyph_in_its_own_cell() {
    let svg = svg(&plain(2, 1, &[(0, 0, "⣿⠁")]));
    assert!(svg.contains("<text x=\"12\" y=\"24.9\""), "{svg}");
    assert!(svg.contains(">⣿</text><text x=\"20.4\""), "{svg}");
}

#[test]
fn svg_reverse_video_swaps_and_dim_fades() {
    let mut buffer = blank(3, 1);
    let reverse = Style::new()
        .fg(Color::Rgb(255, 0, 0))
        .bg(Color::Rgb(0, 0, 255))
        .add_modifier(Modifier::REVERSED);
    buffer.set_string(0, 0, "ab", reverse);
    let svg = svg(&buffer);
    assert!(
        svg.contains("fill=\"#ff0000\"/>"),
        "background is the old foreground: {svg}"
    );
    assert!(
        svg.contains("fill=\"#0000ff\""),
        "text is the old background: {svg}"
    );

    let dim = Style::new()
        .fg(Color::Rgb(200, 200, 200))
        .bg(Color::Rgb(0, 0, 0))
        .add_modifier(Modifier::DIM);
    assert_eq!(cell_colors(dim, &DARK), ((110, 110, 110), (0, 0, 0)));
}

#[test]
fn svg_marks_the_cursor_and_draws_underline_and_strike() {
    let mut buffer = blank(6, 1);
    let underline = Style::new()
        .underline_color(Color::Rgb(1, 2, 3))
        .add_modifier(Modifier::UNDERLINED);
    let strike = Style::new().add_modifier(Modifier::CROSSED_OUT);
    buffer.set_string(0, 0, "ab", underline);
    buffer.set_string(2, 0, "cd", strike);
    let with_cursor = |cursor| {
        let options = SvgOptions {
            title: "",
            cursor: Some(cursor),
        };
        buffer_to_svg(&buffer, &DARK, &options)
    };
    let svg = with_cursor(Position::new(4, 0));
    assert_eq!(svg.matches("class=\"cursor\"").count(), 1);
    let lines = svg.matches("<line ").count();
    assert_eq!(lines, 2, "one underline run and one strike run: {svg}");
    assert!(svg.contains("stroke=\"#010203\""), "{svg}");
    assert!(!with_cursor(Position::new(6, 0)).contains("class=\"cursor\""));
}

#[test]
fn xterm_256_lookup_matches_the_standard_table() {
    let at = |i| DARK.fg(Color::Indexed(i));
    assert_eq!(at(1), (205, 49, 49));
    assert_eq!(at(16), (0, 0, 0));
    assert_eq!(at(21), (0, 0, 255));
    assert_eq!(at(196), (255, 0, 0));
    assert_eq!(at(231), (255, 255, 255));
    assert_eq!(at(232), (8, 8, 8));
    assert_eq!(at(255), (238, 238, 238));
    assert_eq!(DARK.bg(Color::Rgb(1, 2, 3)), (1, 2, 3));
    assert_eq!(rgb_to_hex((1, 171, 255)), "#01abff");
}

#[test]
fn default_colors_never_collapse_in_any_preset() {
    for palette in [
        AnsiPalette::DARK,
        AnsiPalette::LIGHT,
        AnsiPalette::HIGH_CONTRAST,
    ] {
        assert_ne!(palette.fg(Color::Reset), palette.bg(Color::Reset));
    }
}

#[test]
fn named_colors_resolve_to_the_slots_they_are_sent_as() {
    for (color, standard, bright) in [
        (Color::Black, 0, 0),
        (Color::Red, 1, 9),
        (Color::Green, 2, 10),
        (Color::Yellow, 3, 11),
        (Color::Blue, 4, 12),
        (Color::Magenta, 5, 13),
        (Color::Cyan, 6, 14),
        (Color::Gray, 7, 7),
        (Color::DarkGray, 8, 8),
        (Color::LightRed, 9, 9),
        (Color::LightGreen, 10, 10),
        (Color::LightYellow, 11, 11),
        (Color::LightBlue, 12, 12),
        (Color::LightMagenta, 13, 13),
        (Color::LightCyan, 14, 14),
        (Color::White, 15, 15),
    ] {
        for (named, slot) in [
            (NamedColors::Standard, standard),
            (NamedColors::Bright, bright),
        ] {
            let palette = AnsiPalette { named, ..DARK };
            assert_eq!(palette.fg(color), palette.indexed(slot), "{color:?}");
            assert_eq!(palette.bg(color), palette.indexed(slot), "{color:?}");

            let mut buffer = blank(1, 1);
            buffer.set_string(0, 0, "x", Style::new().fg(color));
            let options = AnsiOptions {
                cursor: None,
                named,
            };
            let ansi = buffer_to_ansi(&buffer, &options);
            assert!(
                ansi.contains(&format!("\u{1b}[0;38;5;{slot}mx")),
                "{ansi:?}"
            );
        }
    }
}

#[test]
fn json_round_trips_text_and_run_lengths() {
    let mut buffer = plain(12, 3, &[(0, 0, "a字b")]);
    let red = Style::new().fg(Color::Red).add_modifier(Modifier::BOLD);
    buffer.set_string(2, 1, "red", red);
    let value = buffer_to_json(&buffer, &DARK, Some(Position::new(1, 2)));
    assert_eq!(value["width"], 12);
    assert_eq!(value["height"], 3);
    assert_eq!(value["cursor"], json!([1, 2]));
    let lines = value["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 3);
    let styles = value["styles"].as_array().unwrap();
    for (y, line) in lines.iter().enumerate() {
        let text = line[0].as_str().unwrap();
        assert_eq!(text.width(), 12, "row {y} text is as wide as the buffer");
        assert_eq!(text.trim_end(), row_text(&buffer, y));
        let runs = line[1].as_array().unwrap();
        let total: u64 = runs.iter().map(|run| run[1].as_u64().unwrap()).sum();
        assert_eq!(total, 12, "row {y} runs cover the buffer");
        for run in runs {
            assert!((run[0].as_u64().unwrap() as usize) < styles.len());
        }
    }
    assert!(styles.iter().any(|s| s.as_str().unwrap().ends_with("bold")));
    assert!(buffer_to_json(&blank(2, 1), &DARK, None)["cursor"].is_null());
}

#[test]
fn html_coalesces_equal_styles_and_escapes() {
    let html = buffer_to_html(&plain(10, 1, &[(0, 0, "<b>&")]), &DARK);
    assert!(html.starts_with("<pre class=\"tui-frame\""));
    assert!(html.ends_with("</pre>"));
    assert!(html.contains("&lt;b&gt;&amp;"));
    assert_eq!(html.matches("<span").count(), 1, "{html}");
}

#[test]
fn ansi_paints_the_buffer_in_one_synchronized_update() {
    let mut buffer = blank(4, 2);
    let style = Style::new()
        .fg(Color::Rgb(1, 2, 3))
        .bg(Color::Indexed(42))
        .underline_color(Color::Indexed(7))
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    buffer.set_string(0, 0, "hi", style);
    buffer.set_string(0, 1, "full", Style::new());
    let options = AnsiOptions {
        cursor: Some(Position::new(2, 1)),
        ..AnsiOptions::default()
    };
    assert_eq!(
        buffer_to_ansi(&buffer, &options),
        concat!(
            "\u{1b}[?2026h\u{1b}[?25l\u{1b}[2J",
            "\u{1b}[1;1H\u{1b}[0;38;2;1;2;3;48;5;42;58;5;7;1;4mhi\u{1b}[0m\u{1b}[K",
            "\u{1b}[2;1H\u{1b}[0mfull\u{1b}[0m",
            "\u{1b}[2;3H\u{1b}[?25h\u{1b}[?2026l",
        )
    );
}

#[test]
fn ansi_leaves_out_control_and_bidi_characters_written_into_cells() {
    let mut buffer = plain(4, 1, &[(0, 0, "abcd")]);
    buffer[(0, 0)].set_symbol("a\u{7}");
    buffer[(1, 0)].set_symbol("\u{202e}");
    let ansi = buffer_to_ansi(&buffer, &AnsiOptions::default());
    assert!(ansi.contains("ma cd\u{1b}"), "{ansi:?}");
}

#[test]
fn wide_glyphs_cover_the_cells_after_them() {
    // Ratatui blanks the covered cell; other writers mark it skipped. Both export the same text.
    let mut buffer = plain(6, 1, &[(0, 0, "a字b")]);
    for _ in 0..2 {
        let spans: Vec<_> = layout_row(&buffer, 0)
            .iter()
            .map(|slot| (slot.col, slot.span))
            .collect();
        assert_eq!(spans, [(0, 1), (1, 2), (3, 1), (4, 1), (5, 1)]);
        assert_eq!(buffer_to_text(&buffer), "a字b");
        let ansi = buffer_to_ansi(&buffer, &AnsiOptions::default());
        assert!(ansi.contains("ma字b\u{1b}"), "{ansi:?}");
        buffer[(2, 0)].set_diff_option(CellDiffOption::Skip);
    }

    // One that doesn't fit is blank.
    buffer[(5, 0)].set_symbol("字");
    assert_eq!(row_text(&buffer, 0), "a字b");
}

#[test]
fn a_glyph_covers_only_the_columns_a_terminal_gives_it() {
    let mut buffer = plain(4, 1, &[(0, 0, "abcd")]);
    for (symbol, span) in [
        ("\u{ff9e}", 1),
        ("\u{ff76}\u{ff9e}", 2),
        ("👨\u{200d}👩\u{200d}👧", 2),
    ] {
        buffer[(1, 0)].set_symbol(symbol);
        let slots = layout_row(&buffer, 0);
        assert_eq!((slots[1].symbol, slots[1].span), (symbol, span));
    }
}

#[test]
fn text_keeps_blank_rows_and_drops_trailing_spaces() {
    let buffer = plain(5, 3, &[(1, 0, "a"), (0, 2, "b")]);
    assert_eq!(buffer_to_text(&buffer), " a\n\nb");
}

#[test]
fn a_buffer_away_from_the_origin_exports_like_one_at_it() {
    let at_origin = plain(4, 2, &[(1, 1, "x")]);
    let mut moved = Buffer::empty(Rect::new(7, 3, 4, 2));
    moved.set_string(8, 4, "x", Style::new());
    let export = |buffer: &Buffer, cursor| {
        let svg = SvgOptions { title: "", cursor };
        let ansi = AnsiOptions {
            cursor,
            ..AnsiOptions::default()
        };
        (
            buffer_to_svg(buffer, &DARK, &svg),
            buffer_to_json(buffer, &DARK, cursor),
            buffer_to_ansi(buffer, &ansi),
            buffer_to_text(buffer),
        )
    };
    assert_eq!(
        export(&moved, Some(Position::new(9, 3))),
        export(&at_origin, Some(Position::new(2, 0)))
    );
}
