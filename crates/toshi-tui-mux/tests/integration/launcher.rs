//! The blank-slate launcher's rows, highlight and hit regions.

use ratatui_core::layout::Rect;
use ratatui_core::style::Style;
use ratatui_core::widgets::Widget;
use toshi_tui_mux::{BlankSlateLauncher, LauncherItem, MuxPalette};

use crate::support::{buffer, main_items, palette, plugin_items, row, text_at};

fn launcher<'a>(
    main: &'a [LauncherItem],
    plugins: &'a [LauncherItem],
    selected: usize,
    palette: &'a MuxPalette,
) -> BlankSlateLauncher<'a> {
    BlankSlateLauncher::new(main, selected, palette).section("Plugin panes", plugins)
}

#[test]
fn launcher_lists_builtins_then_plugin_panes() {
    let p = palette();
    let main = main_items();
    let items = plugin_items();
    let mut buf = buffer(60, 18);
    let launcher = launcher(&main, &items, 1, &p);
    assert_eq!(launcher.entry_count(), 9);
    launcher.render(buf.area, &mut buf);
    let text: Vec<String> = (0..18).map(|y| row(&buf, y)).collect();
    let all = text.join("\n");
    for want in [
        "[c] Chat session",
        "[t] Terminal",
        "[f] File tree",
        "[w] Workflows",
        "[d] Diff",
        "[/] Search installed plugin panes…",
        "[x] Close pane",
        "Plugin panes",
        "[g] Git panel  diff and stage",
        "Metrics",
    ] {
        assert!(all.contains(want), "{want:?} missing from\n{all}");
    }
    let terminal = text
        .iter()
        .position(|r| r.contains("[t] Terminal"))
        .expect("row");
    let chat = text
        .iter()
        .position(|r| r.contains("[c] Chat session"))
        .expect("row");
    let y = u16::try_from(terminal).expect("fits");
    assert_eq!(buf[(5, y)].bg, p.selection_bg);
    assert_ne!(
        buf[(5, u16::try_from(chat).expect("fits"))].bg,
        p.selection_bg
    );
}

#[test]
fn launcher_selects_plugin_entries_and_fits_small_areas() {
    let p = palette();
    let main = main_items();
    let items = plugin_items();
    let mut buf = buffer(60, 18);
    launcher(&main, &items, 8, &p).render(buf.area, &mut buf);
    let metrics = (0..18)
        .find(|y| row(&buf, *y).contains("Metrics"))
        .expect("row");
    assert_eq!(buf[(5, metrics)].bg, p.selection_bg);
    for (w, h) in [(0, 0), (1, 1), (8, 3), (8, 16), (60, 4), (30, 9)] {
        let mut small = buffer(w.max(1), h.max(1));
        launcher(&main, &items, 99, &p).render(Rect::new(0, 0, w, h), &mut small);
    }
    let mut narrow = buffer(10, 16);
    launcher(&main, &items, 0, &p).render(narrow.area, &mut narrow);
    assert!(row(&narrow, 3).contains("[c] Cha…"), "{}", row(&narrow, 3));
}

#[test]
fn launcher_highlights_every_entry_on_its_own_row() {
    let p = palette();
    let main = main_items();
    let items = plugin_items();
    let sel = p.selection_bg;
    let area = Rect::new(0, 0, 60, 16);
    for selected in 0..launcher(&main, &items, 0, &p).entry_count() {
        let launcher = launcher(&main, &items, selected, &p);
        let mut buf = buffer(60, 16);
        launcher.render(area, &mut buf);
        for (entry, rect) in launcher.hit_regions(area) {
            assert_eq!(
                buf[(rect.x, rect.y)].bg == sel,
                entry == selected,
                "selected {selected}, entry {entry}"
            );
        }
    }
}

#[test]
fn launcher_lists_only_rows_that_fit() {
    let p = palette();
    let main = main_items();
    let items = plugin_items();
    let launcher = launcher(&main, &items, 0, &p);
    assert!(launcher.hit_regions(Rect::new(0, 0, 0, 10)).is_empty());
    assert!(launcher.hit_regions(Rect::new(0, 0, 30, 2)).is_empty());
    let few = launcher.hit_regions(Rect::new(0, 0, 30, 4));
    assert_eq!(few.iter().map(|(e, _)| *e).collect::<Vec<_>>(), [0]);
    let five = launcher.hit_regions(Rect::new(0, 0, 30, 5));
    assert_eq!(five.iter().map(|(e, _)| *e).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn blank_slate_launcher_preserves_prepainted_surface_and_aligns_heading_hits() {
    let p = palette();
    let main = main_items();
    let items = plugin_items();
    let launcher = launcher(&main, &items, 0, &p);
    let area = Rect::new(0, 0, 50, 16);
    let mut buf = buffer(50, 16);
    buf.set_style(area, Style::new().bg(p.surface));
    launcher.render(area, &mut buf);

    let surface_bg = p.surface;
    assert!(text_at(&buf, Rect::new(2, 1, 20, 1)).starts_with("Open a pane"));
    assert_eq!(
        buf[(2, 1)].bg,
        surface_bg,
        "heading inherits pre-painted surface bg"
    );
    for (entry, hit) in launcher.hit_regions(area) {
        if entry > 0 {
            assert_eq!(
                buf[(hit.x + 2, hit.y)].bg,
                surface_bg,
                "row {entry} text preserves surface bg"
            );
        }
    }

    // Short area (< 4 rows): heading sits on area.y so built-in entry 0 still fits.
    let short = Rect::new(0, 0, 30, 3);
    let mut short_buf = buffer(30, 3);
    launcher.render(short, &mut short_buf);
    assert!(text_at(&short_buf, Rect::new(2, 0, 20, 1)).starts_with("Open a pane"));
    assert_eq!(
        launcher
            .hit_regions(short)
            .iter()
            .map(|(e, _)| *e)
            .collect::<Vec<_>>(),
        [0]
    );
}

#[test]
fn launcher_hits_cover_builtins_and_plugin_rows() {
    let p = palette();
    let main = main_items();
    let items = plugin_items();
    let launcher = launcher(&main, &items, 0, &p);
    let area = Rect::new(2, 1, 50, 16);
    let mut buf = buffer(60, 18);
    launcher.render(area, &mut buf);
    let hits = launcher.hit_regions(area);
    assert_eq!(hits.len(), launcher.entry_count());
    for (n, (entry, rect)) in hits.iter().enumerate() {
        assert_eq!(*entry, n);
        assert_eq!((rect.x, rect.width, rect.height), (2, 50, 1));
        let text = text_at(&buf, *rect);
        if let Some(item) = main.get(n) {
            let key = item.shortcut.expect("a key");
            assert!(
                text.contains(&format!("[{key}] {}", item.label)),
                "{text:?}"
            );
        } else {
            assert!(text.contains(&items[n - main.len()].label), "{text:?}");
        }
    }
    let first_plugin = hits[main.len()].1;
    let last_builtin = hits[main.len() - 1].1;
    assert_eq!(first_plugin.y, last_builtin.y + 3);
    assert!(text_at(&buf, Rect::new(2, first_plugin.y - 1, 50, 1)).contains("Plugin panes"));
}

#[test]
fn launcher_without_a_section_shows_its_own_heading_and_items_only() {
    let p = palette();
    let main = main_items();
    let launcher = BlankSlateLauncher::new(&main, 0, &p)
        .heading("Start here")
        .section("Nothing", &[]);
    let mut buf = buffer(40, 18);
    launcher.render(buf.area, &mut buf);
    let all: Vec<String> = (0..18).map(|y| row(&buf, y)).collect();
    assert!(all[1].contains("Start here"), "{all:?}");
    assert!(!all.iter().any(|line| line.contains("Nothing")), "{all:?}");
    assert_eq!(launcher.entry_count(), main.len());
}
