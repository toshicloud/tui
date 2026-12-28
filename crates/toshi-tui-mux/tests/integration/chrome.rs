//! Pane borders, bars, stack tabs and badges.

use ratatui_core::layout::Rect;
use ratatui_core::style::Style;
use ratatui_core::widgets::Widget;
use toshi_tui_mux::{PaneChrome, PaneChromeFlags, ShareMode};

use crate::support::{buffer, col, palette, row, text_at};

#[test]
fn pane_chrome_marks_focus_with_thin_accented_border() {
    let p = palette();
    let mut focused = buffer(30, 5);
    PaneChrome::new("shell", &p)
        .flags(PaneChromeFlags::FOCUSED)
        .render(focused.area, &mut focused);
    assert_eq!(
        (focused[(0, 0)].symbol(), focused[(29, 4)].symbol()),
        ("┌", "┘")
    );
    assert_eq!(focused[(0, 2)].symbol(), "│");
    assert_eq!(focused[(0, 0)].fg, p.border_focus);
    assert!(row(&focused, 0).contains(" shell "));
    let mut plain = buffer(30, 5);
    PaneChrome::new("shell", &p).render(plain.area, &mut plain);
    assert_eq!(
        (
            plain[(0, 0)].symbol(),
            plain[(29, 0)].symbol(),
            plain[(0, 2)].symbol()
        ),
        ("┌", "┐", "│")
    );
    assert_eq!(plain[(0, 0)].fg, p.border);
}

#[test]
fn pane_chrome_shows_share_mode_and_flag_badges() {
    let p = palette();
    let mut user_only = buffer(50, 3);
    PaneChrome::new("t", &p)
        .share_mode(ShareMode::UserOnly)
        .render(user_only.area, &mut user_only);
    assert!(!row(&user_only, 0).contains("user-only"));
    for (mode, label) in [
        (ShareMode::ReadOnly, " ro "),
        (ShareMode::AgentShared, " shared "),
        (ShareMode::Sandboxed, " sandbox "),
    ] {
        let mut buf = buffer(50, 3);
        PaneChrome::new("t", &p)
            .share_mode(mode)
            .render(buf.area, &mut buf);
        assert!(row(&buf, 0).contains(label), "{label}: {}", row(&buf, 0));
        assert!(!row(&buf, 0).contains(" lock "));
    }
    let mut buf = buffer(60, 3);
    let flags = PaneChromeFlags::LOCKED | PaneChromeFlags::OBSERVE;
    PaneChrome::new("t", &p)
        .share_mode(ShareMode::Sandboxed)
        .flags(flags)
        .render(buf.area, &mut buf);
    let text = row(&buf, 0);
    assert!(
        text.contains(" sandbox ") && text.contains(" lock ") && text.contains(" obs "),
        "{text}"
    );
    assert_eq!(buf[(59, 0)].symbol(), "┐");
    assert!(flags.contains(PaneChromeFlags::LOCKED) && !flags.contains(PaneChromeFlags::FOCUSED));

    let mut buf = buffer(60, 3);
    PaneChrome::new("t", &p)
        .flags(flags)
        .render(buf.area, &mut buf);
    let text = row(&buf, 0);
    assert!(text.contains(" lock ") && text.contains(" obs "), "{text}");
    for label in [" ro ", " shared ", " sandbox "] {
        assert!(!text.contains(label), "no share mode, no badge: {text}");
    }
}

#[test]
fn pane_chrome_share_badge_rect_is_where_the_badge_is_drawn() {
    let p = palette();
    let area = Rect::new(2, 1, 40, 3);
    let flagged = PaneChromeFlags::LOCKED | PaneChromeFlags::OBSERVE;
    for flags in [PaneChromeFlags::NONE, PaneChromeFlags::LOCKED, flagged] {
        let unshared = PaneChrome::new("t", &p).flags(flags);
        assert_eq!(unshared.share_badge_rect(area), None);
        let user_only = PaneChrome::new("t", &p)
            .share_mode(ShareMode::UserOnly)
            .flags(flags);
        assert_eq!(user_only.share_badge_rect(area), None);
    }
    for (flags, narrowest) in [(PaneChromeFlags::NONE, 12), (flagged, 23)] {
        let chrome = PaneChrome::new("t", &p)
            .share_mode(ShareMode::AgentShared)
            .flags(flags);
        for width in [area.width, narrowest] {
            let area = Rect { width, ..area };
            let badge = chrome.share_badge_rect(area).expect("the badges fit");
            assert_eq!((badge.y, badge.height), (area.y, 1));
            let mut buf = buffer(50, 4);
            chrome.render(area, &mut buf);
            let drawn: String = (badge.x..badge.right())
                .map(|x| buf[(x, badge.y)].symbol())
                .collect();
            assert_eq!(drawn, " shared ");
        }
        let narrow = Rect {
            width: narrowest - 1,
            ..area
        };
        assert_eq!(chrome.share_badge_rect(narrow), None);
        let mut buf = buffer(50, 4);
        chrome.render(narrow, &mut buf);
        assert!(!row(&buf, narrow.y).contains(" shared "));
        assert_eq!(chrome.share_badge_rect(Rect { height: 1, ..area }), None);
    }
}

#[test]
fn pane_chrome_accents_the_active_stack_tab() {
    let p = palette();
    let names = vec!["dev-server".to_owned(), "Workflows".to_owned()];
    let mut buf = buffer(50, 3);
    PaneChrome::new("ignored", &p)
        .stack(&names, 1)
        .render(buf.area, &mut buf);
    let text = row(&buf, 0);
    assert!(
        text.contains("dev-server · Workflows") && !text.contains("ignored"),
        "{text}"
    );
    assert_eq!(buf[(col(&text, "Workflows"), 0)].fg, p.accent);
    assert_eq!(buf[(col(&text, "dev-server"), 0)].fg, p.muted);
}

#[test]
fn pane_chrome_truncates_and_handles_tiny_areas() {
    let p = palette();
    let all = PaneChromeFlags::LOCKED | PaneChromeFlags::OBSERVE;
    let mut buf = buffer(12, 3);
    PaneChrome::new("very-long-title-name", &p)
        .flags(all)
        .render(buf.area, &mut buf);
    assert!(row(&buf, 0).ends_with("…┐"), "{}", row(&buf, 0));
    for (w, h) in [(0, 0), (1, 1), (2, 1), (1, 5), (2, 2), (3, 3)] {
        let mut buf = buffer(w.max(1), h.max(1));
        PaneChrome::new("title", &p)
            .flags(all)
            .render(Rect::new(0, 0, w, h), &mut buf);
    }
    let mut one = buffer(1, 1);
    PaneChrome::new("x", &p).render(one.area, &mut one);
    assert_eq!(one[(0, 0)].symbol(), " ");
    let mut two = buffer(2, 2);
    PaneChrome::new("x", &p).render(two.area, &mut two);
    assert_eq!((two[(0, 0)].symbol(), two[(1, 1)].symbol()), ("┌", "┘"));
}

#[test]
fn pane_chrome_inner_area_is_inside_the_border() {
    assert_eq!(
        PaneChrome::inner_area(Rect::new(2, 3, 10, 5)),
        Rect::new(3, 4, 8, 3)
    );
    assert_eq!(
        PaneChrome::inner_area(Rect::new(2, 3, 2, 2)),
        Rect::new(3, 4, 0, 0)
    );
    assert_eq!(
        PaneChrome::inner_area(Rect::new(2, 3, 1, 9)),
        Rect::new(2, 3, 0, 0)
    );
    assert_eq!(PaneChrome::inner_area(Rect::new(0, 0, 0, 0)).area(), 0);
}

#[test]
fn pane_chrome_borderless_omits_box_chars_while_keeping_badges_and_stack_tabs() {
    let p = palette();
    let area = Rect::new(0, 0, 60, 4);
    assert_eq!(
        PaneChrome::inner_area(area),
        Rect::new(1, 1, 58, 2),
        "inner_area stays uniform for bordered and borderless panes"
    );
    let names = vec!["dev-server".to_owned(), "Workflows".to_owned()];
    let chrome = PaneChrome::new("ignored", &p)
        .stack(&names, 1)
        .share_mode(ShareMode::AgentShared)
        .flags(PaneChromeFlags::BORDERLESS | PaneChromeFlags::LOCKED | PaneChromeFlags::OBSERVE);
    let badge = chrome.share_badge_rect(area).expect("badge rect fits");
    let mut buf = buffer(60, 4);
    chrome.render(area, &mut buf);

    let full: String = (0..area.height)
        .map(|y| text_at(&buf, Rect::new(0, y, area.width, 1)))
        .collect::<Vec<_>>()
        .join("\n");
    for ch in ['┌', '─', '┐', '│', '└', '┘', '┏', '━', '┃'] {
        assert!(!full.contains(ch), "unexpected box char {ch:?} in:\n{full}");
    }
    let top = text_at(&buf, Rect::new(0, 0, area.width, 1));
    assert!(top.contains("dev-server · Workflows"), "{top:?}");
    assert!(
        top.contains(" shared ") && top.contains(" lock ") && top.contains(" obs "),
        "{top:?}"
    );
    assert_eq!(text_at(&buf, badge), " shared ");
    assert_eq!(text_at(&buf, Rect::new(0, 3, area.width, 1)).trim(), "");

    // UserOnly hides share badge completely; ReadOnly + OBSERVE collapses to just `ro`.
    let user_only = PaneChrome::new("ignored", &p)
        .share_mode(ShareMode::UserOnly)
        .flags(PaneChromeFlags::SUB_BAR);
    assert_eq!(user_only.share_badge_rect(area), None);
    let mut ro_buf = buffer(60, 4);
    PaneChrome::new("ignored", &p)
        .share_mode(ShareMode::ReadOnly)
        .flags(PaneChromeFlags::SUB_BAR | PaneChromeFlags::OBSERVE)
        .render(area, &mut ro_buf);
    let ro_top = text_at(&ro_buf, Rect::new(0, 0, area.width, 1));
    assert!(
        ro_top.contains(" ro ") && !ro_top.contains("obs"),
        "{ro_top:?}"
    );
}

#[test]
fn pane_chrome_empty_title_leaves_unbroken_top_border() {
    let p = palette();
    let area = Rect::new(0, 0, 10, 3);
    let mut focused = buffer(10, 3);
    PaneChrome::new("", &p)
        .flags(PaneChromeFlags::FOCUSED)
        .render(area, &mut focused);
    assert_eq!(text_at(&focused, Rect::new(0, 0, 10, 1)), "┌────────┐");
    assert_eq!(focused[(0, 0)].fg, p.border_focus);

    let mut borderless = buffer(10, 3);
    PaneChrome::new("", &p)
        .flags(PaneChromeFlags::BORDERLESS)
        .render(area, &mut borderless);
    assert_eq!(text_at(&borderless, Rect::new(0, 0, 10, 1)).trim(), "");
}

#[test]
fn pane_chrome_top_bar_draws_accent_hairline_when_focused_and_blank_when_unfocused() {
    let p = palette();
    let area = Rect::new(0, 0, 12, 4);
    assert_eq!(PaneChrome::top_bar_inner_area(area), Rect::new(0, 1, 12, 3));
    assert_eq!(
        PaneChrome::top_bar_inner_area(Rect::new(0, 0, 12, 1)).area(),
        0
    );
    assert_eq!(
        PaneChrome::top_bar_inner_area(Rect::new(0, 0, 0, 4)).area(),
        0
    );

    let mut focused = buffer(12, 4);
    PaneChrome::new("", &p)
        .flags(PaneChromeFlags::TOP_BAR | PaneChromeFlags::FOCUSED)
        .render(area, &mut focused);
    assert_eq!(text_at(&focused, Rect::new(0, 0, 12, 1)), "━━━━━━━━━━━━");
    assert_eq!(focused[(0, 0)].fg, p.accent);
    assert_eq!(text_at(&focused, Rect::new(0, 3, 12, 1)).trim(), "");

    let mut unfocused = buffer(12, 4);
    PaneChrome::new("", &p)
        .flags(PaneChromeFlags::TOP_BAR)
        .render(area, &mut unfocused);
    assert_eq!(text_at(&unfocused, Rect::new(0, 0, 12, 1)).trim(), "");
}

#[test]
fn pane_chrome_top_bar_share_badge_rect_and_stack_tabs_use_full_width() {
    let p = palette();
    let area = Rect::new(2, 1, 40, 4);
    let names = vec!["shell".to_owned(), "logs".to_owned()];
    let chrome = PaneChrome::new("", &p)
        .stack(&names, 0)
        .share_mode(ShareMode::AgentShared)
        .flags(PaneChromeFlags::TOP_BAR | PaneChromeFlags::FOCUSED | PaneChromeFlags::LOCKED);
    let badge = chrome.share_badge_rect(area).expect("badge rect fits");
    assert_eq!((badge.y, badge.height), (area.y, 1));
    assert_eq!(
        badge.right() + " lock ".len() as u16,
        area.right(),
        "right-aligned flush without corner cell"
    );
    let mut buf = buffer(50, 6);
    chrome.render(area, &mut buf);
    assert_eq!(text_at(&buf, badge), " shared ");
    let top = text_at(&buf, Rect::new(area.x, area.y, area.width, 1));
    assert!(top.starts_with(" shell · logs ━"), "{top:?}");
    assert!(top.ends_with(" shared  lock "), "{top:?}");
}

#[test]
fn pane_chrome_sub_bar_renders_only_top_row_without_bottom_hairline() {
    let p = palette();
    let area = Rect::new(2, 1, 40, 4);
    let names = vec!["Notes".to_owned(), "git".to_owned(), "shell".to_owned()];
    let chrome = PaneChrome::new("ignored", &p)
        .stack(&names, 0)
        .share_mode(ShareMode::AgentShared)
        .flags(PaneChromeFlags::SUB_BAR | PaneChromeFlags::FOCUSED | PaneChromeFlags::LOCKED);
    assert!(chrome.has_top_header());
    assert_eq!(
        PaneChrome::split_bar_inner_area(area, true),
        Rect::new(2, 2, 40, 2)
    );
    assert_eq!(
        PaneChrome::split_bar_inner_area(area, false),
        Rect::new(2, 1, 40, 3)
    );
    let badge = chrome.share_badge_rect(area).expect("badge rect fits");
    assert_eq!((badge.y, badge.height), (area.y, 1));

    let mut buf = buffer(50, 6);
    chrome.render(area, &mut buf);
    assert_eq!(text_at(&buf, badge), " shared ");
    let top = text_at(&buf, Rect::new(area.x, area.y, area.width, 1));
    assert!(top.starts_with(" Notes · git · shell"), "{top:?}");
    assert!(top.ends_with(" shared  lock "), "{top:?}");
    assert!(!top.contains('━'), "sub_bar draws no hairline: {top:?}");
    assert_eq!(buf[(area.x + 1, area.y)].fg, p.accent);
    assert!(
        !buf[(area.x + 1, area.y)]
            .modifier
            .contains(ratatui_core::style::Modifier::BOLD)
    );
    assert_eq!(
        text_at(&buf, Rect::new(area.x, area.bottom() - 1, area.width, 1)).trim(),
        ""
    );
}

#[test]
fn pane_chrome_bottom_bar_renders_sub_bar_on_top_and_preserves_surface_bg_on_hairline() {
    let p = palette();
    let area = Rect::new(2, 1, 40, 4);
    assert_eq!(
        PaneChrome::bottom_bar_inner_area(area),
        Rect::new(2, 1, 40, 3)
    );
    assert_eq!(
        PaneChrome::bottom_bar_inner_area(Rect::new(0, 0, 12, 1)).area(),
        0
    );
    assert_eq!(
        PaneChrome::bottom_bar_inner_area(Rect::new(0, 0, 0, 4)).area(),
        0
    );

    let names = vec!["shell".to_owned(), "logs".to_owned()];
    let chrome = PaneChrome::new("", &p)
        .stack(&names, 0)
        .share_mode(ShareMode::AgentShared)
        .flags(PaneChromeFlags::BOTTOM_BAR | PaneChromeFlags::FOCUSED | PaneChromeFlags::LOCKED);
    let badge = chrome.share_badge_rect(area).expect("badge rect fits");
    assert_eq!((badge.y, badge.height), (area.y, 1));

    let mut buf = buffer(50, 6);
    buf.set_style(area, Style::new().bg(p.surface));
    chrome.render(area, &mut buf);
    assert_eq!(text_at(&buf, badge), " shared ");
    let top = text_at(&buf, Rect::new(area.x, area.y, area.width, 1));
    assert!(top.starts_with(" shell · logs"), "{top:?}");
    assert!(top.ends_with(" shared  lock "), "{top:?}");
    let bottom = text_at(&buf, Rect::new(area.x, area.bottom() - 1, area.width, 1));
    assert_eq!(bottom, "━".repeat(usize::from(area.width)));
    assert_eq!(buf[(area.x, area.bottom() - 1)].fg, p.accent);
    assert_eq!(
        buf[(area.x, area.bottom() - 1)].bg,
        p.surface,
        "put_text preserves pre-painted surface bg under hairline"
    );
}
