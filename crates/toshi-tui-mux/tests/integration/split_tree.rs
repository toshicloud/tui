//! Geometry invariants of the split tree.

use ratatui_core::layout::Rect;
use toshi_tui_mux::{FocusDir, PaneId, PaneNode, SplitDir, TabId, TabNode, WorkspaceTree};

const P1: PaneId = PaneId(1);
const P2: PaneId = PaneId(2);
const P3: PaneId = PaneId(3);

fn tab() -> TabNode {
    TabNode::new(TabId(0), "t", P1)
}

/// `P1 | (P2 / P3)`, with `P3` focused.
fn three_panes() -> TabNode {
    let mut t = tab();
    assert!(t.split(P1, SplitDir::Horizontal, P2));
    assert!(t.split(P2, SplitDir::Vertical, P3));
    t
}

fn rect_of(t: &TabNode, area: Rect, id: PaneId) -> Rect {
    t.layout_rects(area)
        .into_iter()
        .find(|(p, _)| *p == id)
        .unwrap_or_else(|| panic!("{id:?} not laid out"))
        .1
}

/// Panes and dividers cover every cell of `area` exactly once, and dividers are one cell thick.
fn assert_tiles(t: &TabNode, area: Rect) {
    let (panes, dividers) = t.layout_with_dividers(area);
    let mut grid = vec![0u8; usize::from(area.width) * usize::from(area.height)];
    let rects = panes
        .iter()
        .map(|(_, r)| *r)
        .chain(dividers.iter().map(|d| d.rect));
    for r in rects {
        assert!(r.width > 0 && r.height > 0, "empty rect {r:?}");
        assert!(
            area.contains((r.x, r.y).into()),
            "{r:?} starts outside {area:?}"
        );
        assert!(
            r.right() <= area.right() && r.bottom() <= area.bottom(),
            "{r:?} leaves {area:?}"
        );
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                grid[usize::from(y - area.y) * usize::from(area.width)
                    + usize::from(x - area.x)] += 1;
            }
        }
    }
    assert!(
        grid.iter().all(|n| *n == 1),
        "gap or overlap in {area:?}: {grid:?}"
    );
    for d in &dividers {
        match d.dir {
            SplitDir::Horizontal => assert_eq!(d.rect.width, 1),
            SplitDir::Vertical => assert_eq!(d.rect.height, 1),
        }
    }
}

fn root_ratios(t: &TabNode) -> Vec<f32> {
    match &t.root {
        PaneNode::Split { ratios, .. } => ratios.clone(),
        PaneNode::Leaf(_) => panic!("root is a leaf"),
    }
}

fn assert_ratios(got: &[f32], want: &[f32]) {
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-4, "{got:?} != {want:?}");
    }
}

#[test]
fn single_pane_fills_the_area() {
    let area = Rect::new(2, 1, 30, 10);
    let (panes, dividers) = tab().layout_with_dividers(area);
    assert_eq!(panes, vec![(P1, area)]);
    assert!(dividers.is_empty());
}

#[test]
fn nested_splits_tile_exactly_with_one_cell_dividers() {
    let t = three_panes();
    let area = Rect::new(0, 0, 80, 24);
    assert_eq!(rect_of(&t, area, P1), Rect::new(0, 0, 40, 24));
    assert_eq!(rect_of(&t, area, P2), Rect::new(41, 0, 39, 12));
    assert_eq!(rect_of(&t, area, P3), Rect::new(41, 13, 39, 11));
    let (_, dividers) = t.layout_with_dividers(area);
    assert_eq!(dividers.len(), 2);
    assert_eq!(dividers[0].rect, Rect::new(40, 0, 1, 24));
    assert_eq!(dividers[1].rect, Rect::new(41, 12, 39, 1));
    for (w, h) in [(80, 24), (101, 37), (20, 8), (7, 3), (4, 2), (2, 2), (3, 1)] {
        assert_tiles(&t, Rect::new(3, 2, w, h));
    }
}

#[test]
fn many_siblings_split_remainders_deterministically() {
    let mut t = tab();
    for (target, new) in [(1, 2), (2, 3), (3, 4)] {
        assert!(t.split(PaneId(target), SplitDir::Horizontal, PaneId(new)));
    }
    assert_eq!(t.visible_panes().len(), 4);
    assert_eq!(root_ratios(&t).len(), 4);
    for w in 7..=60 {
        assert_tiles(&t, Rect::new(0, 0, w, 5));
    }
    let widths: Vec<u16> = t
        .layout_rects(Rect::new(0, 0, 33, 4))
        .iter()
        .map(|(_, r)| r.width)
        .collect();
    assert_eq!(widths, [15, 7, 4, 4]);
}

#[test]
fn tiny_terminals_never_panic_or_overlap() {
    let t = three_panes();
    for area in [
        Rect::new(0, 0, 0, 0),
        Rect::new(0, 0, 1, 1),
        Rect::new(0, 0, 4, 2),
        Rect::new(0, 0, 20, 8),
        Rect::new(5, 5, 0, 9),
    ] {
        let (panes, dividers) = t.layout_with_dividers(area);
        if area.width == 0 || area.height == 0 {
            assert!(panes.is_empty() && dividers.is_empty());
        } else {
            assert_tiles(&t, area);
        }
    }
    let (panes, dividers) = t.layout_with_dividers(Rect::new(0, 0, 1, 1));
    assert_eq!(panes.len(), 1);
    assert!(dividers.is_empty());
    let mut zoomed = three_panes();
    zoomed.toggle_zoom();
    assert!(zoomed.layout_rects(Rect::new(0, 0, 0, 0)).is_empty());
}

#[test]
fn zoom_fills_the_area_and_toggles() {
    let mut t = three_panes();
    let area = Rect::new(0, 0, 50, 10);
    assert_eq!(t.toggle_zoom(), Some(P3));
    let (panes, dividers) = t.layout_with_dividers(area);
    assert_eq!(panes, vec![(P3, area)]);
    assert!(dividers.is_empty());
    assert_eq!(t.toggle_zoom(), None);
    assert_eq!(t.layout_rects(area).len(), 3);
    t.zoomed = Some(PaneId(99));
    assert_eq!(
        t.layout_rects(area).len(),
        3,
        "a zoom on a missing pane is ignored"
    );
    t.zoomed = Some(P1);
    assert!(t.split(P1, SplitDir::Vertical, PaneId(4)));
    assert_eq!(t.zoomed, None, "splitting ends the zoom");
}

#[test]
fn close_collapses_single_child_splits_and_moves_focus() {
    let mut t = three_panes();
    t.toggle_zoom();
    assert!(t.close(P3));
    assert_eq!(t.zoomed, None);
    assert_eq!(t.focused, P2);
    assert_eq!(t.visible_panes(), vec![P1, P2]);
    assert!(
        matches!(&t.root, PaneNode::Split { children, .. } if children.iter().all(|c| matches!(c, PaneNode::Leaf(_))))
    );
    assert_ratios(&root_ratios(&t), &[0.5, 0.5]);
    assert!(t.close(P2));
    assert!(
        matches!(t.root, PaneNode::Leaf(_)),
        "one child left: the split collapses"
    );
    assert_eq!(t.focused, P1);
    assert!(!t.close(P1), "the last pane stays");
    assert!(!t.close(PaneId(42)));
}

#[test]
fn focus_dir_moves_to_the_nearest_neighbor() {
    let mut t = three_panes();
    let area = Rect::new(0, 0, 80, 24);
    assert_eq!(t.focus_dir(area, FocusDir::Up), Some(P2));
    assert_eq!(t.focus_dir(area, FocusDir::Down), Some(P3));
    assert_eq!(t.focus_dir(area, FocusDir::Right), None);
    assert_eq!(t.focus_dir(area, FocusDir::Down), None);
    assert_eq!(t.focus_dir(area, FocusDir::Left), Some(P1));
    assert_eq!(t.focused, P1);
    assert_eq!(t.focus_dir(area, FocusDir::Left), None);
    assert_eq!(t.focus_dir(area, FocusDir::Up), None);
    assert_eq!(
        t.focus_dir(area, FocusDir::Right),
        Some(P2),
        "ties go to the first pane"
    );
    assert_eq!(t.neighbor(area, FocusDir::Down), Some(P3));
    assert_eq!(t.focused, P2, "neighbor doesn't move focus");
}

#[test]
fn focus_dir_prefers_overlapping_panes_over_nearer_diagonals() {
    // Left column: A over B. Right column: C over D, with D focused's left neighbor B (rows overlap).
    let mut t = tab();
    t.split(P1, SplitDir::Vertical, P2);
    t.split(P1, SplitDir::Horizontal, P3);
    t.split(P2, SplitDir::Horizontal, PaneId(4));
    t.focus(PaneId(4));
    let area = Rect::new(0, 0, 40, 20);
    assert_eq!(t.focus_dir(area, FocusDir::Left), Some(P2));
    assert_eq!(t.focus_dir(area, FocusDir::Up), Some(P1));
    let mut zoomed = t.clone();
    zoomed.toggle_zoom();
    assert_eq!(zoomed.neighbor(area, FocusDir::Left), None);
}

#[test]
fn swap_exchanges_places_and_keeps_focus_on_the_pane() {
    let mut t = three_panes();
    let area = Rect::new(0, 0, 80, 24);
    let (r1, r3) = (rect_of(&t, area, P1), rect_of(&t, area, P3));
    assert!(t.swap(P1, P3));
    assert_eq!((rect_of(&t, area, P3), rect_of(&t, area, P1)), (r1, r3));
    assert_eq!(t.focused, P3);
    assert!(!t.swap(P1, P1));
    assert!(!t.swap(P1, PaneId(7)));
    assert_tiles(&t, area);
}

#[test]
fn resize_moves_the_nearest_matching_split_within_bounds() {
    let mut t = tab();
    t.split(P1, SplitDir::Horizontal, P2);
    assert!(t.resize(P1, SplitDir::Horizontal, 0.2));
    assert_ratios(&root_ratios(&t), &[0.7, 0.3]);
    assert!(t.resize(P1, SplitDir::Horizontal, 5.0));
    assert_ratios(&root_ratios(&t), &[0.9, 0.1]);
    assert!(t.resize(P1, SplitDir::Horizontal, -5.0));
    assert_ratios(&root_ratios(&t), &[0.1, 0.9]);
    assert!(t.resize(P2, SplitDir::Horizontal, -0.3));
    assert_ratios(&root_ratios(&t), &[0.4, 0.6]);
    assert!(
        !t.resize(P1, SplitDir::Vertical, 0.1),
        "no split along that axis"
    );
    assert!(!t.resize(P1, SplitDir::Horizontal, f32::NAN));
    assert!(!t.resize(PaneId(8), SplitDir::Horizontal, 0.1));
    assert_tiles(&t, Rect::new(0, 0, 61, 9));
}

#[test]
fn resize_picks_the_nearest_ancestor_of_the_axis() {
    let mut t = three_panes();
    assert!(t.resize(P3, SplitDir::Vertical, 0.2));
    assert_ratios(&root_ratios(&t), &[0.5, 0.5]);
    assert!(t.resize(P3, SplitDir::Horizontal, 0.2));
    assert_ratios(&root_ratios(&t), &[0.3, 0.7]);
    assert!(t.resize(P1, SplitDir::Horizontal, 0.1));
    assert_ratios(&root_ratios(&t), &[0.4, 0.6]);
    for _ in 0..20 {
        t.resize(P2, SplitDir::Vertical, 0.45);
        t.resize(P2, SplitDir::Horizontal, -0.45);
    }
    let ratios = root_ratios(&t);
    assert!(
        ratios.iter().all(|r| (0.1 - 1e-4..=0.9 + 1e-4).contains(r)),
        "{ratios:?}"
    );
    assert!((ratios.iter().sum::<f32>() - 1.0).abs() < 1e-4);
}

#[test]
fn resize_in_a_three_way_split_borrows_from_the_neighbor() {
    let mut t = tab();
    t.split(P1, SplitDir::Horizontal, P2);
    t.split(P2, SplitDir::Horizontal, P3);
    assert_ratios(&root_ratios(&t), &[0.5, 0.25, 0.25]);
    assert!(t.resize(P3, SplitDir::Horizontal, 0.5));
    assert_ratios(&root_ratios(&t), &[0.5, 0.1, 0.4]);
    assert!(t.resize(P2, SplitDir::Horizontal, 0.9));
    assert_ratios(&root_ratios(&t), &[0.5, 0.4, 0.1]);
}

#[test]
fn stacks_push_cycle_and_close() {
    let mut t = three_panes();
    let area = Rect::new(0, 0, 80, 24);
    assert!(t.stack_push(P1, PaneId(10)));
    assert!(!t.stack_push(P1, PaneId(10)), "a pane lives once");
    assert!(!t.stack_push(PaneId(77), PaneId(11)));
    assert_eq!(t.focused, PaneId(10));
    assert_eq!(rect_of(&t, area, PaneId(10)), Rect::new(0, 0, 40, 24));
    assert_eq!(t.layout_rects(area).len(), 3, "a stack takes one rectangle");
    assert_eq!(t.stack_cycle(P1, 1), Some(P1));
    assert_eq!(t.focused, P1);
    assert_eq!(t.stack_cycle(P1, -1), Some(PaneId(10)));
    assert_eq!(t.stack_cycle(PaneId(10), 5), Some(P1));
    assert_eq!(t.stack_cycle(PaneId(10), 3), Some(PaneId(10)));
    assert_eq!(t.stack_cycle(PaneId(99), 1), None);
    assert!(t.close(P1), "a stacked pane leaves only its stack");
    assert_eq!(t.visible_panes(), vec![PaneId(10), P2, P3]);
    assert!(matches!(&t.root, PaneNode::Split { children: c, .. } if c.len() == 2));
}

#[test]
fn tabs_open_switch_and_close() {
    let mut ws = WorkspaceTree::new("A", P1);
    assert_eq!(ws.new_tab("B", P2), TabId(1));
    assert_eq!(ws.new_tab("C", P3), TabId(2));
    assert_eq!(ws.active_tab, 2);
    assert!(ws.switch_tab(0));
    assert!(!ws.switch_tab(3));
    assert_eq!(ws.active_tab, 0);
    assert_eq!(
        ws.layout_rects(Rect::new(0, 0, 5, 5)),
        vec![(P1, Rect::new(0, 0, 5, 5))]
    );
    assert!(ws.switch_tab(2));
    assert!(ws.close_tab(TabId(0)));
    assert_eq!(
        (ws.active_tab, ws.tabs[ws.active_tab].name.as_str()),
        (1, "C")
    );
    assert!(ws.close_tab(TabId(2)));
    assert_eq!((ws.active_tab, ws.tabs.len()), (0, 1));
    assert!(!ws.close_tab(TabId(1)), "the last tab stays");
    assert!(!ws.close_tab(TabId(40)));
    assert_eq!(ws.new_tab("D", P3), TabId(2));
}

#[test]
fn workspace_round_trips_through_json() {
    let mut ws = WorkspaceTree::new("A", P1);
    ws.split(P1, SplitDir::Horizontal, P2);
    ws.split(P2, SplitDir::Vertical, P3);
    ws.stack_push(P1, PaneId(4));
    ws.toggle_zoom();
    ws.new_tab("B", PaneId(5));
    let json = serde_json::to_string(&ws).expect("serializes");
    let back: WorkspaceTree = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(back, ws);
}

#[test]
fn damaged_ratios_still_tile() {
    let mut t = three_panes();
    if let PaneNode::Split { ratios, .. } = &mut t.root {
        *ratios = vec![f32::NAN];
    }
    assert_tiles(&t, Rect::new(0, 0, 30, 10));
    assert!(t.split(P1, SplitDir::Horizontal, PaneId(6)));
    assert_ratios(&root_ratios(&t), &[0.25, 0.25, 0.5]);
}
