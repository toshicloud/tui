//! Regression tests for the split tree's focus, swap and resize edge cases.

use super::{PaneId, PaneNode, Rect, SplitDir, TabId, TabNode};

fn pid(n: u64) -> PaneId {
    PaneId(n)
}

fn area() -> Rect {
    Rect::new(0, 0, 100, 10)
}

#[test]
fn close_before_focused_keeps_it_visible_and_swap_keeps_focus_visible() {
    let mut t = TabNode::new(TabId(0), "t", pid(1));
    assert!(t.stack_push(pid(1), pid(2)));
    assert!(t.stack_push(pid(1), pid(3)));
    assert!(t.focus(pid(2)));
    assert!(t.close(pid(1)));
    assert_eq!(t.focused, pid(2));
    assert!(t.layout_rects(area()).iter().any(|(id, _)| *id == pid(2)));
    assert!(t.swap(pid(2), pid(3)));
    assert_eq!(t.focused, pid(2));
    assert!(t.layout_rects(area()).iter().any(|(id, _)| *id == pid(2)));
}

#[test]
fn resize_tiny_pair_keeps_ratios_positive_and_first_pane_wide() {
    let mut t = TabNode::new(TabId(0), "t", pid(1));
    assert!(t.split(pid(1), SplitDir::Horizontal, pid(2)));
    assert!(t.resize(pid(1), SplitDir::Horizontal, 0.4));
    assert!(t.split(pid(2), SplitDir::Horizontal, pid(3)));
    assert!(t.split(pid(3), SplitDir::Horizontal, pid(4)));
    assert!(t.resize(pid(3), SplitDir::Horizontal, 0.1));
    let PaneNode::Split { ratios, .. } = &t.root else {
        panic!("root split")
    };
    assert!(ratios.iter().all(|r| *r > 0.0), "{ratios:?}");
    let rects = t.layout_rects(area());
    let a = rects
        .iter()
        .find(|(id, _)| *id == pid(1))
        .expect("A laid out");
    assert!(a.1.width > 80, "A width {}", a.1.width);
}
