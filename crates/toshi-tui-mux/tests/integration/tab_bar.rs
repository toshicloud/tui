//! The tab bar's tabs, controls, underline, badges and hit regions.

use ratatui_core::layout::Rect;
use ratatui_core::style::{Color, Modifier};
use ratatui_core::widgets::Widget;
use toshi_tui_mux::{
    BadgeTone, RightSlot, TabBadge, TabBarHit, TabBarHitKind, TabBarItem, WorkspaceTabBar,
};

use crate::support::{buffer, col, palette, row, text_at};

/// Reserved slots counting what waits, runs, is stuck and is done; a zero count shows none.
fn activity_slots(asks: usize, working: usize, blocked: usize, ready: usize) -> Vec<RightSlot> {
    [
        (asks, "ask", TabBadge::attention(), BadgeTone::Warning),
        (
            working,
            "working",
            TabBadge::spinner(BadgeTone::Accent),
            BadgeTone::Text,
        ),
        (blocked, "blocked", TabBadge::blocked(), BadgeTone::Error),
        (ready, "ready", TabBadge::ready(), BadgeTone::Muted),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, name, badge, tone)| {
        RightSlot::new(format!("{count} {name}"))
            .with_badge(badge)
            .with_tone(tone)
    })
    .collect()
}

fn tab_items() -> Vec<TabBarItem> {
    [("Chat", true), ("Code", false)]
        .map(|(name, active)| TabBarItem {
            name: name.into(),
            active,
            badge: None,
        })
        .to_vec()
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn tabs(n: usize) -> Vec<TabBarItem> {
    tabs_active(n, 0)
}

fn tabs_active(n: usize, active: usize) -> Vec<TabBarItem> {
    let names = [
        "Remote", "Agents", "Code", "Terminal", "SPEC", "Editor", "Logs", "Diff",
    ];
    (0..n)
        .map(|i| TabBarItem {
            name: names[i % names.len()].to_owned(),
            active: i == active,
            badge: None,
        })
        .collect()
}

fn kinds(hits: &[TabBarHit]) -> Vec<TabBarHitKind> {
    hits.iter().map(|h| h.kind).collect()
}

#[test]
fn single_tab_has_no_close_button_and_renders_flat_hairline() {
    let p = palette();
    let items = [TabBarItem {
        name: "Chat".to_owned(),
        active: true,
        badge: None,
    }];
    let area = Rect::new(0, 0, 60, 2);
    let bar = WorkspaceTabBar::new(&items, &p);
    let hits = bar.hit_regions(area);
    assert_eq!(
        kinds(&hits),
        [
            TabBarHitKind::Tab(0),
            TabBarHitKind::PrevTab,
            TabBarHitKind::NextTab,
            TabBarHitKind::NewTab,
        ]
    );
    let mut buf = buffer(60, 2);
    bar.render(area, &mut buf);
    let row0 = text_at(&buf, Rect::new(0, 0, 60, 1));
    assert!(row0.starts_with(" Chat "));
    assert!(row0.ends_with("‹  ›  + "));
    assert!(!row0.contains('×'));
    assert!(!row0.contains("1:"));
    assert!(!row0.contains('\u{e0b0}'));
    assert_eq!(buf[(1, 0)].fg, p.accent);
    assert_eq!(buf[(1, 0)].bg, Color::Reset);
    assert!(!buf[(1, 0)].modifier.contains(Modifier::BOLD));

    // Both ‹ and › are dimmed for a single tab; + uses accent.
    assert!(buf[(hits[1].rect.x, 0)].modifier.contains(Modifier::DIM));
    assert!(buf[(hits[2].rect.x, 0)].modifier.contains(Modifier::DIM));
    assert_eq!(buf[(hits[3].rect.x, 0)].fg, p.accent);

    // Row 1 has `━` in accent directly under `Chat` (cols 1..5) and `─` in border elsewhere.
    for x in 0..60_u16 {
        let cell = &buf[(x, 1)];
        if (1..5).contains(&x) {
            assert_eq!(cell.symbol(), "━", "col {x}");
            assert_eq!(cell.fg, p.accent, "col {x}");
        } else {
            assert_eq!(cell.symbol(), "─", "col {x}");
            assert_eq!(cell.fg, p.border, "col {x}");
        }
    }
}

#[test]
fn multi_tab_hits_styles_and_underline_match_rendered_cells() {
    let p = palette();
    let items = tabs_active(3, 1);
    let area = Rect::new(3, 2, 70, 2);
    let mut buf = buffer(80, 5);
    let bar = WorkspaceTabBar::new(&items, &p);
    bar.render(area, &mut buf);
    let hits = bar.hit_regions(area);
    assert_eq!(
        kinds(&hits),
        [
            TabBarHitKind::Tab(0),
            TabBarHitKind::CloseTab(0),
            TabBarHitKind::Tab(1),
            TabBarHitKind::CloseTab(1),
            TabBarHitKind::Tab(2),
            TabBarHitKind::CloseTab(2),
            TabBarHitKind::PrevTab,
            TabBarHitKind::NextTab,
            TabBarHitKind::NewTab,
        ]
    );
    let want = ["Remote", "×", "Agents", "×", "Code", "×", "‹", "›", "+"];
    for (hit, label) in hits.iter().zip(want) {
        assert_eq!(hit.rect.y, 2);
        assert_eq!(hit.rect.height, 1);
        assert_eq!(text_at(&buf, hit.rect), label, "{hit:?}");
    }
    // Inactive tab 0 is muted with no bg fill; active tab 1 and its `×` are accent.
    assert_eq!(buf[(hits[0].rect.x, 2)].fg, p.muted);
    assert_eq!(buf[(hits[1].rect.x, 2)].fg, p.muted);
    assert_eq!(buf[(hits[2].rect.x, 2)].fg, p.accent);
    assert_eq!(buf[(hits[3].rect.x, 2)].fg, p.accent);
    for hit in &hits {
        assert_eq!(buf[(hit.rect.x, 2)].bg, Color::Reset);
    }
    // Row 1 underline `━` spans tab 1's label + ` ×` (inclusive of CloseTab(1)).
    let active_start = hits[2].rect.x;
    let active_end = hits[3].rect.right();
    for x in area.x..area.right() {
        let cell = &buf[(x, 3)];
        if (active_start..active_end).contains(&x) {
            assert_eq!(cell.symbol(), "━", "col {x}");
            assert_eq!(cell.fg, p.accent, "col {x}");
        } else {
            assert_eq!(cell.symbol(), "─", "col {x}");
            assert_eq!(cell.fg, p.border, "col {x}");
        }
    }
    // Neither ‹ nor › is dimmed when active_idx == 1 of 3.
    assert!(!buf[(hits[6].rect.x, 2)].modifier.contains(Modifier::DIM));
    assert!(!buf[(hits[7].rect.x, 2)].modifier.contains(Modifier::DIM));
}

#[test]
fn one_row_fallback_underlines_active_tab_and_never_touches_row_one() {
    let p = palette();
    let items = tabs(2);
    let bar = WorkspaceTabBar::new(&items, &p);
    let area = Rect::new(0, 0, 60, 1);
    let mut buf = buffer(60, 2);
    bar.render(area, &mut buf);
    let hits = bar.hit_regions(area);
    assert!(
        buf[(hits[0].rect.x, 0)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
    assert!(
        !buf[(hits[2].rect.x, 0)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );
    assert_eq!(text_at(&buf, Rect::new(0, 1, 60, 1)).trim(), "");
}

#[test]
fn narrow_cramped_and_empty_areas_never_panic_or_overlap() {
    let p = palette();
    let items = tabs(4);
    let bar = WorkspaceTabBar::new(&items, &p);
    assert!(bar.hit_regions(Rect::new(0, 0, 0, 2)).is_empty());
    assert!(bar.hit_regions(Rect::new(0, 0, 40, 0)).is_empty());

    for height in 1..=2_u16 {
        for width in 1..=60_u16 {
            let area = Rect::new(0, 0, width, height);
            let mut buf = buffer(width, height);
            bar.render(area, &mut buf);
            let hits = bar.hit_regions(area);
            assert!(
                hits.iter().any(|h| h.kind == TabBarHitKind::NewTab),
                "{width}x{height}: missing +"
            );
            assert_eq!(
                hits.iter()
                    .any(|h| matches!(h.kind, TabBarHitKind::PrevTab | TabBarHitKind::NextTab)),
                width >= 16,
                "{width}x{height}"
            );
            for (i, a) in hits.iter().enumerate() {
                assert!(a.rect.width > 0 && a.rect.right() <= width && a.rect.y == 0);
                for b in &hits[i + 1..] {
                    assert!(
                        !overlaps(a.rect, b.rect),
                        "{width}x{height}: {a:?} vs {b:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn reserved_slots_render_left_of_the_controls_and_hide_when_narrow() {
    let p = palette();
    let items = [
        TabBarItem {
            name: "VeryLongWorkspaceTabNameExceedingSixteenCols".to_owned(),
            active: true,
            badge: None,
        },
        TabBarItem {
            name: "Beta".to_owned(),
            active: false,
            badge: None,
        },
    ];
    let area = Rect::new(0, 0, 90, 2);
    let mut idle = buffer(90, 2);
    WorkspaceTabBar::new(&items, &p).render(area, &mut idle);
    let row0 = text_at(&idle, Rect::new(0, 0, 90, 1));
    assert!(row0.contains("VeryLongWorkspaceTa… ×"), "{row0:?}");

    let slots = activity_slots(2, 1, 1, 1);
    let bar = WorkspaceTabBar::new(&items, &p)
        .with_right_slots(&slots)
        .with_spinner(1);
    let mut active_buf = buffer(90, 2);
    bar.render(area, &mut active_buf);
    let active_row0 = text_at(&active_buf, Rect::new(0, 0, 90, 1));
    assert!(
        active_row0.contains("● 2 ask · ◓ 1 working · ! 1 blocked · ✓ 1 ready"),
        "{active_row0:?}"
    );
    let hits = bar.hit_regions(area);
    assert!(
        hits.iter()
            .any(|h| matches!(h.kind, TabBarHitKind::RightSlot(_))),
        "{hits:?}"
    );
    // Too narrow hides summary without clipping tabs or controls.
    let narrow = bar.hit_regions(Rect::new(0, 0, 42, 2));
    assert!(
        !narrow
            .iter()
            .any(|h| matches!(h.kind, TabBarHitKind::RightSlot(_)))
    );
}

#[test]
fn tab_activity_glyphs_spinner_count_and_underline_match_specification() {
    let p = palette();
    let items = [
        TabBarItem {
            name: "Ask".to_owned(),
            active: false,
            badge: Some(TabBadge::attention()),
        },
        TabBarItem {
            name: "Err".to_owned(),
            active: false,
            badge: Some(TabBadge::blocked()),
        },
        TabBarItem {
            name: "Work".to_owned(),
            active: true,
            badge: Some(TabBadge::working(2)),
        },
        TabBarItem {
            name: "Done".to_owned(),
            active: false,
            badge: Some(TabBadge::ready()),
        },
    ];
    let area = Rect::new(0, 0, 100, 2);
    let slots = activity_slots(0, 2, 0, 0);
    let bar = WorkspaceTabBar::new(&items, &p)
        .with_right_slots(&slots)
        .with_spinner(2);
    let mut buf = buffer(100, 2);
    bar.render(area, &mut buf);
    let row0 = text_at(&buf, Rect::new(0, 0, 100, 1));
    for expected in [
        "● Ask ×",
        "! Err ×",
        "◑ Work (2) ×",
        "✓ Done ×",
        "◑ 2 working",
    ] {
        assert!(row0.contains(expected), "{expected:?} in {row0:?}");
    }

    // Active tab underline spans from its spinner glyph (`◑`) through its close button (`×`).
    let hits = bar.hit_regions(area);
    let work_first = hits
        .iter()
        .find(|h| h.kind == TabBarHitKind::Tab(2))
        .expect("work tab first seg");
    let work_close = hits
        .iter()
        .find(|h| h.kind == TabBarHitKind::CloseTab(2))
        .expect("work close");
    assert_eq!(text_at(&buf, work_first.rect), "◑");
    assert_eq!(buf[(work_first.rect.x, 0)].fg, p.accent);
    for x in work_first.rect.x..work_close.rect.right() {
        assert_eq!(buf[(x, 1)].symbol(), "━", "col {x}");
    }
    assert_eq!(buf[(work_close.rect.right(), 1)].symbol(), "─");
}

#[test]
fn wide_cjk_tab_label_aligns_close_hit_and_underline_by_display_width() {
    let p = palette();
    let items = [
        TabBarItem {
            name: "コード".to_owned(), // 3 chars, 6 terminal columns
            active: true,
            badge: None,
        },
        TabBarItem {
            name: "Docs".to_owned(),
            active: false,
            badge: None,
        },
    ];
    let area = Rect::new(0, 0, 50, 2);
    let bar = WorkspaceTabBar::new(&items, &p);
    let mut buf = buffer(50, 2);
    bar.render(area, &mut buf);
    let hits = bar.hit_regions(area);

    // Leading space (col 0), then `コ` (cols 1..3), `ー` (cols 3..5), `ド` (cols 5..7) -> width 6.
    assert_eq!(hits[0].kind, TabBarHitKind::Tab(0));
    assert_eq!(hits[0].rect, Rect::new(1, 0, 6, 1));
    assert_eq!(text_at(&buf, hits[0].rect), "コード");
    assert_eq!(buf[(1, 0)].symbol(), "コ");
    assert_eq!(buf[(2, 0)].symbol(), " ");
    assert_eq!(hits[1].kind, TabBarHitKind::CloseTab(0));
    assert_eq!(hits[1].rect, Rect::new(8, 0, 1, 1));
    assert_eq!(text_at(&buf, hits[1].rect), "×");

    // Row 1 `━` spans cols 1..9 (label 6 + space 1 + `×` 1 = 8 cols).
    for x in 0..50_u16 {
        let want = if (1..9).contains(&x) { "━" } else { "─" };
        assert_eq!(buf[(x, 1)].symbol(), want, "col {x}");
    }
}

#[test]
fn tab_bar_shows_flat_underlined_tabs_and_right_controls() {
    let p = palette();
    let mut buf = buffer(70, 2);
    let items = tab_items();
    let slots = activity_slots(1, 0, 0, 1);
    let bar = WorkspaceTabBar::new(&items, &p).with_right_slots(&slots);
    bar.render(buf.area, &mut buf);
    let text = row(&buf, 0);
    for want in ["Chat ×", "Code ×", "‹  ›  +"] {
        assert!(text.contains(want), "{want:?} missing from {text:?}");
    }
    assert!(!text.contains("1:") && !text.contains('\u{e0b0}'));
    assert!(text.find("Chat").unwrap() < text.find("Code").unwrap());
    assert!(text.find("Code ×").unwrap() < text.find('‹').unwrap());
    assert_eq!(buf[(col(&text, "Chat"), 0)].fg, p.accent);
    assert_eq!(buf[(col(&text, "Code"), 0)].fg, p.muted);
    assert_eq!(buf[(col(&text, "Chat"), 0)].bg, Color::Reset);
    let line = row(&buf, 1);
    assert!(line.contains('━') && line.contains('─'), "{line:?}");
}

#[test]
fn tab_bar_survives_narrow_empty_and_outside_areas() {
    let p = palette();
    let items = tab_items();
    let slots = activity_slots(12, 0, 4, 3);
    let bar = WorkspaceTabBar::new(&items, &p).with_right_slots(&slots);
    for width in [0, 1, 2, 5, 12, 30] {
        let mut buf = buffer(width, 2);
        bar.render(buf.area, &mut buf);
        if width > 0 {
            assert!(row(&buf, 0).trim_end().chars().count() <= usize::from(width));
            let line = row(&buf, 1);
            assert!(line.chars().all(|c| c == '─' || c == '━'), "{line:?}");
        }
    }
    let mut one_row = buffer(30, 2);
    bar.render(Rect::new(0, 0, 30, 1), &mut one_row);
    assert_eq!(row(&one_row, 1).trim(), "", "1-row area skips row 1");
    let mut buf = buffer(10, 1);
    bar.render(Rect::new(20, 5, 10, 1), &mut buf);
    bar.render(Rect::new(0, 0, 0, 0), &mut buf);
    assert_eq!(row(&buf, 0).trim(), "");
}
