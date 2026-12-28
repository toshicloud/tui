//! Badges on tabs and status slots at the right of the bar.

use ratatui_core::layout::Rect;
use ratatui_core::style::Color;
use ratatui_core::widgets::Widget;
use toshi_tui_mux::{
    BadgeTone, RightSlot, TabBadge, TabBarHitKind, TabBarItem, TabRenameEdit, WorkspaceTabBar,
};

use crate::support::{buffer, col, palette, row, text_at};

fn tabs(names: &[&str]) -> Vec<TabBarItem> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| TabBarItem {
            name: (*name).to_owned(),
            active: i == 0,
            badge: None,
        })
        .collect()
}

#[test]
fn a_run_of_reserved_slots_is_one_unbroken_target() {
    let p = palette();
    let items = tabs(&["a", "b"]);
    let slots = [
        RightSlot::new("one"),
        RightSlot::new(""),
        RightSlot::new("two"),
    ];
    let bar = WorkspaceTabBar::new(&items, &p).with_right_slots(&slots);
    let area = Rect::new(0, 0, 70, 2);
    let mut buf = buffer(70, 2);
    bar.render(area, &mut buf);
    assert!(row(&buf, 0).contains("one · two  "), "{}", row(&buf, 0));
    let hits: Vec<_> = bar
        .hit_regions(area)
        .into_iter()
        .filter_map(|hit| match hit.kind {
            TabBarHitKind::RightSlot(i) => Some((i, text_at(&buf, hit.rect), hit.rect)),
            _ => None,
        })
        .collect();
    let shown: Vec<_> = hits
        .iter()
        .map(|(i, text, _)| (*i, text.as_str()))
        .collect();
    assert_eq!(shown, [(0, "one"), (0, " · "), (2, "two")]);
    assert!(hits.windows(2).all(|w| w[0].2.right() == w[1].2.x));
}

#[test]
fn spare_slots_take_only_the_room_the_tabs_leave() {
    let p = palette();
    let items = tabs(&["alpha", "beta", "gamma"]);
    let slots = [
        RightSlot::new("first").spare(),
        RightSlot::new("a label much longer than the cap allows").spare(),
        RightSlot::new("kept").with_tone(BadgeTone::Success),
    ];
    let bare = WorkspaceTabBar::new(&items, &p);
    let bar = bare.with_right_slots(&slots);
    let reserved_only = bare.with_right_slots(&slots[2..]);
    let tab_hits = |bar: &WorkspaceTabBar<'_>, area| -> Vec<_> {
        bar.hit_regions(area)
            .into_iter()
            .filter(|hit| matches!(hit.kind, TabBarHitKind::Tab(_) | TabBarHitKind::CloseTab(_)))
            .collect()
    };
    for width in 1..=120 {
        let area = Rect::new(0, 0, width, 2);
        assert_eq!(
            tab_hits(&bar, area),
            tab_hits(&reserved_only, area),
            "spare slots moved a tab at width {width}"
        );
        let hits = bar.hit_regions(area);
        for pair in hits.windows(2) {
            assert!(pair[0].rect.right() <= pair[1].rect.x, "{width}: {pair:?}");
        }
        assert!(hits.iter().all(|hit| hit.rect.right() <= width));
    }
    let mut buf = buffer(120, 2);
    bar.render(buf.area, &mut buf);
    let text = row(&buf, 0);
    assert!(
        text.contains("first · a label much longer tha…  kept  "),
        "{text:?}"
    );
    assert_eq!(buf[(col(&text, "kept"), 0)].fg, p.success);
    // Separators between spare slots are not clickable, and a slot that doesn't fit ends the row.
    let sep = col(&text, " · a label");
    let hits = bar.hit_regions(buf.area);
    assert!(!hits.iter().any(|hit| hit.rect.contains((sep, 0).into())));
    let mut tight = buffer(60, 2);
    bar.render(tight.area, &mut tight);
    let text = row(&tight, 0);
    assert!(
        text.contains("first  kept") && !text.contains("a label"),
        "{text:?}"
    );
}

#[test]
fn custom_badges_draw_their_glyph_color_and_count_and_hostile_ones_nothing() {
    let p = palette();
    let mut items = tabs(&["wide", "plain"]);
    items[0].badge = Some(
        TabBadge::new("日", BadgeTone::Custom(Color::Rgb(1, 2, 3)))
            .with_active_tone(BadgeTone::Info)
            .with_count(7),
    );
    items[1].badge = Some(TabBadge::new("\u{202e}\u{7}", BadgeTone::Error));
    let area = Rect::new(0, 0, 60, 2);
    let bar = WorkspaceTabBar::new(&items, &p);
    let mut buf = buffer(60, 2);
    bar.render(area, &mut buf);
    assert!(
        row(&buf, 0).starts_with(" 日 wide (7) ×   plain ×"),
        "{}",
        row(&buf, 0)
    );
    assert_eq!(buf[(1, 0)].fg, p.info, "the active tone");
    items[0].active = false;
    items[1].active = true;
    WorkspaceTabBar::new(&items, &p).render(area, &mut buf);
    assert_eq!(buf[(1, 0)].fg, Color::Rgb(1, 2, 3));
}

#[test]
fn renaming_draws_the_input_in_the_tab_with_a_visible_cursor() {
    let p = palette();
    let items = tabs(&["old", "other"]);
    let area = Rect::new(0, 0, 60, 2);
    let edit = TabRenameEdit {
        tab_index: 0,
        text: "a much longer name than the pill can show",
        cursor: 41,
        select_all: false,
    };
    let bar = WorkspaceTabBar::new(&items, &p).with_rename_edit(Some(edit));
    let mut buf = buffer(60, 2);
    bar.render(area, &mut buf);
    let text = row(&buf, 0);
    assert!(
        text.contains("pill can show") && !text.contains("a much"),
        "{text:?}"
    );
    let (x, y) = bar.rename_cursor_pos(area).expect("a cursor");
    assert_eq!((buf[(x - 1, y)].symbol(), buf[(x, y)].symbol()), ("w", " "));
    let first = bar.hit_regions(area)[0].rect;
    assert_eq!(buf[(first.x, 0)].bg, p.surface);

    let selected = TabRenameEdit {
        text: "old",
        cursor: 3,
        select_all: true,
        ..edit
    };
    let bar = WorkspaceTabBar::new(&items, &p).with_rename_edit(Some(selected));
    bar.render(area, &mut buf);
    let x = col(&row(&buf, 0), "old");
    assert_eq!((buf[(x, 0)].bg, buf[(x, 0)].fg), (p.accent, Color::Black));
    let none = WorkspaceTabBar::new(&items, &p);
    assert_eq!(none.rename_cursor_pos(area), None);
}
