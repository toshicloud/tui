//! `split_before` placement: the new pane sits before its target, nested ratios stay valid.

use ratatui_core::layout::Rect;
use toshi_tui_mux::{PaneId, PaneNode, SplitDir, TabId, TabNode, WorkspaceTree};

const P1: PaneId = PaneId(1);
const P2: PaneId = PaneId(2);
const P3: PaneId = PaneId(3);
const P4: PaneId = PaneId(4);
const P5: PaneId = PaneId(5);

fn area() -> Rect {
    Rect::new(0, 0, 80, 24)
}

fn rect_of(t: &TabNode, id: PaneId) -> Rect {
    t.layout_rects(area())
        .into_iter()
        .find(|(p, _)| *p == id)
        .unwrap_or_else(|| panic!("{id:?} not laid out"))
        .1
}

fn assert_ratios_valid(node: &PaneNode) {
    if let PaneNode::Split {
        ratios, children, ..
    } = node
    {
        assert_eq!(ratios.len(), children.len());
        assert!(
            ratios.iter().all(|r| *r > 0.0 && r.is_finite()),
            "{ratios:?}"
        );
        let sum: f32 = ratios.iter().sum();
        assert!((sum - 1.0).abs() < 1e-6, "ratios {ratios:?} sum to {sum}");
        children.iter().for_each(assert_ratios_valid);
    }
}

#[test]
fn split_before_vertical_places_new_pane_above_target() {
    let mut t = TabNode::new(TabId(0), "t", P1);
    assert!(t.split_before(P1, SplitDir::Vertical, P2));
    assert!(rect_of(&t, P2).y < rect_of(&t, P1).y);
    assert_eq!(t.focused, P2);
}

#[test]
fn split_before_horizontal_places_new_pane_left_of_target() {
    let mut t = TabNode::new(TabId(0), "t", P1);
    assert!(t.split_before(P1, SplitDir::Horizontal, P2));
    assert!(rect_of(&t, P2).x < rect_of(&t, P1).x);
    assert_eq!(t.focused, P2);
}

#[test]
fn split_before_nested_matching_and_orthogonal_keep_positive_ratios() {
    let mut t = TabNode::new(TabId(0), "t", P1);
    assert!(t.split(P1, SplitDir::Horizontal, P2));
    // Matching direction: existing sibling branch of split_at.
    assert!(t.split_before(P2, SplitDir::Horizontal, P3));
    assert!(rect_of(&t, P3).x < rect_of(&t, P2).x);
    assert!(rect_of(&t, P3).x > rect_of(&t, P1).x);
    // Orthogonal directions nest a new split under each leaf.
    assert!(t.split_before(P1, SplitDir::Vertical, P4));
    assert!(rect_of(&t, P4).y < rect_of(&t, P1).y);
    assert!(t.split_before(P2, SplitDir::Vertical, P5));
    assert!(rect_of(&t, P5).y < rect_of(&t, P2).y);
    assert_ratios_valid(&t.root);
}

#[test]
fn workspace_split_before_uses_active_tab_and_refuses_unknown_target() {
    let mut ws = WorkspaceTree::new("t", P1);
    assert!(ws.split_before(P1, SplitDir::Horizontal, P2));
    let active = ws.active().expect("active tab");
    assert!(rect_of(active, P2).x < rect_of(active, P1).x);
    assert!(!ws.split_before(PaneId(99), SplitDir::Vertical, P3));
    assert!(!ws.active().expect("active tab").pane_ids().contains(&P3));
}
