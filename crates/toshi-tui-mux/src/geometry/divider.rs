//! Moving a divider with the pointer and picking a stack member by its header tab: the tree edits the
//! mouse layer drives, kept apart from the layout itself.

use super::{MIN_RATIO, PaneId, PaneNode, TabId, TabNode, WorkspaceTree, normalize_ratios};

impl PaneNode {
    /// The node `path` leads to: child indices from this node down; empty is this node.
    fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut Self> {
        let Some((&first, rest)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Self::Split { children, .. } => children.get_mut(first)?.node_at_mut(rest),
            Self::Leaf(_) => None,
        }
    }

    /// Moves divider `divider_idx` of the split at `path` to cell `pos` along its axis. `span_start` and
    /// `span_len` are where the two children it separates start and how many cells they take with the
    /// divider (a [`super::SplitDivider`]'s span). Only those two children change: they keep their combined
    /// share, split as `pos` falls in the span, each at least [`MIN_RATIO`] (or half the pair when the pair
    /// is smaller). `false` when `path` names no split, the divider does not exist or the span is too short.
    pub fn set_divider_position(
        &mut self,
        path: &[usize],
        divider_idx: usize,
        pos: u16,
        span_start: u16,
        span_len: u16,
    ) -> bool {
        if span_len <= 1 {
            return false;
        }
        let Some(Self::Split {
            ratios, children, ..
        }) = self.node_at_mut(path)
        else {
            return false;
        };
        let n = children.len();
        if divider_idx + 1 >= n {
            return false;
        }
        normalize_ratios(ratios, n);
        let (a, b) = (divider_idx, divider_idx + 1);
        let pair = ratios[a] + ratios[b];
        // The pair shares `span_len - 1` cells: the divider takes the other one.
        let cells = f32::from(span_len - 1);
        let offset = f32::from(pos.saturating_sub(span_start)).min(cells);
        let lo = MIN_RATIO.min(pair * 0.5);
        ratios[a] = (pair * offset / cells).clamp(lo, pair - lo);
        ratios[b] = pair - ratios[a];
        let sum: f32 = ratios.iter().sum();
        if sum > 0.0 && (sum - 1.0).abs() > 1e-6 {
            ratios.iter_mut().for_each(|r| *r /= sum);
        }
        true
    }
}

impl TabNode {
    /// Shows member `stack_idx` of the stack holding `target` and focuses it; a zoomed stack stays zoomed on
    /// the new member. `None` when `target` is in no stack here or the stack has no such member.
    pub fn stack_select(&mut self, target: PaneId, stack_idx: usize) -> Option<PaneId> {
        let leaf = self.root.find_leaf_mut(target)?;
        let new = *leaf.stack.get(stack_idx)?;
        let old = leaf.active_pane();
        leaf.active_stack_idx = stack_idx;
        self.focused = new;
        if self.zoomed == Some(old) {
            self.zoomed = Some(new);
        }
        Some(new)
    }
}

impl WorkspaceTree {
    /// [`PaneNode::set_divider_position`] on the shown tab's tree.
    pub fn set_divider_position(
        &mut self,
        path: &[usize],
        divider_idx: usize,
        pos: u16,
        span_start: u16,
        span_len: u16,
    ) -> bool {
        self.active_mut().is_some_and(|tab| {
            tab.root
                .set_divider_position(path, divider_idx, pos, span_start, span_len)
        })
    }

    /// [`TabNode::stack_select`] on the shown tab.
    pub fn stack_select(&mut self, target: PaneId, stack_idx: usize) -> Option<PaneId> {
        self.active_mut()?.stack_select(target, stack_idx)
    }

    /// Stacks `pane` on top of the shown tab's focused pane and focuses it; `false` without a shown tab or
    /// when `pane` is already in it.
    pub fn stack_add(&mut self, pane: PaneId) -> bool {
        self.active_mut()
            .is_some_and(|tab| tab.stack_push(tab.focused, pane))
    }

    /// Moves the shown tab's focused pane into a new tab named `tab_title` and shows that tab; the old tab
    /// focuses a remaining pane and drops a zoom on the moved one. `None`, changing nothing, without a
    /// shown tab or when it holds one pane only.
    pub fn break_focused_pane(&mut self, tab_title: impl Into<String>) -> Option<(PaneId, TabId)> {
        let tab = self.active_mut()?;
        let pane = tab.focused;
        if tab.pane_ids().len() <= 1 || !tab.close(pane) {
            return None;
        }
        Some((pane, self.new_tab(tab_title, pane)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Rect, SplitDir, SplitDivider};
    use super::*;

    fn pid(n: u64) -> PaneId {
        PaneId(n)
    }

    fn rect_of(rects: &[(PaneId, Rect)], id: u64) -> Rect {
        rects
            .iter()
            .find(|(p, _)| *p == pid(id))
            .map(|(_, r)| *r)
            .expect("pane laid out")
    }

    /// `[A | B | C]` side by side.
    fn three_wide() -> WorkspaceTree {
        let mut tree = WorkspaceTree::new("t", pid(1));
        assert!(tree.split(pid(1), SplitDir::Horizontal, pid(2)));
        assert!(tree.split(pid(2), SplitDir::Horizontal, pid(3)));
        tree
    }

    /// `[A | (B over C)]`.
    fn nested() -> WorkspaceTree {
        let mut tree = WorkspaceTree::new("t", pid(1));
        assert!(tree.split(pid(1), SplitDir::Horizontal, pid(2)));
        assert!(tree.split(pid(2), SplitDir::Vertical, pid(3)));
        tree
    }

    fn root_ratios(tree: &WorkspaceTree) -> Vec<f32> {
        match &tree.active().expect("tab").root {
            PaneNode::Split { ratios, .. } => ratios.clone(),
            PaneNode::Leaf(_) => panic!("root split"),
        }
    }

    #[test]
    fn root_dividers_carry_their_index_and_the_span_of_the_pair_they_separate() {
        let area = Rect::new(2, 1, 100, 10);
        let (rects, dividers) = three_wide().layout_with_dividers(area);
        assert_eq!(dividers.len(), 2);
        for (i, d) in dividers.iter().enumerate() {
            let (left, right) = (rect_of(&rects, i as u64 + 1), rect_of(&rects, i as u64 + 2));
            assert_eq!(d.dir, SplitDir::Horizontal);
            assert!(d.path.is_empty(), "root split path {:?}", d.path);
            assert_eq!(d.divider_idx, i);
            assert_eq!(d.span_start, left.x);
            assert_eq!(d.span_len, left.width + 1 + right.width);
            assert_eq!(d.rect.x, left.x + left.width);
        }
    }

    #[test]
    fn a_nested_divider_names_the_path_to_its_split_and_spans_its_own_axis() {
        let area = Rect::new(0, 3, 80, 21);
        let (rects, dividers) = nested().layout_with_dividers(area);
        let (b, c) = (rect_of(&rects, 2), rect_of(&rects, 3));
        let inner: Vec<&SplitDivider> = dividers.iter().filter(|d| !d.path.is_empty()).collect();
        assert_eq!(inner.len(), 1);
        let d = inner[0];
        assert_eq!(d.dir, SplitDir::Vertical);
        assert_eq!(d.path, vec![1]);
        assert_eq!(d.divider_idx, 0);
        assert_eq!(d.span_start, b.y);
        assert_eq!(d.span_len, b.height + 1 + c.height);
        assert_eq!(d.rect, Rect::new(b.x, b.y + b.height, b.width, 1));
    }

    #[test]
    fn dragging_a_divider_moves_it_to_the_pointer_and_keeps_other_shares() {
        let mut tree = three_wide();
        let area = Rect::new(0, 0, 100, 10);
        let before = root_ratios(&tree);
        let (_, dividers) = tree.layout_with_dividers(area);
        let d = dividers[1].clone();
        let pos = d.span_start + d.span_len / 4;
        assert!(tree.set_divider_position(&d.path, d.divider_idx, pos, d.span_start, d.span_len));
        let after = root_ratios(&tree);
        assert!(
            (after[0] - before[0]).abs() < 1e-4,
            "{before:?} -> {after:?}"
        );
        assert!((after.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        let (_, moved) = tree.layout_with_dividers(area);
        assert!(
            moved[1].rect.x.abs_diff(pos) <= 1,
            "divider at {} not {pos}",
            moved[1].rect.x
        );
    }

    #[test]
    fn a_drag_past_either_end_leaves_both_neighbours_their_minimum_share() {
        let mut tree = nested();
        let area = Rect::new(0, 0, 80, 40);
        let (_, dividers) = tree.layout_with_dividers(area);
        let d = dividers
            .iter()
            .find(|d| d.path == [1])
            .expect("nested")
            .clone();
        for pos in [0, u16::MAX] {
            assert!(tree.set_divider_position(&d.path, 0, pos, d.span_start, d.span_len));
            let PaneNode::Split { children, .. } = &tree.active().expect("tab").root else {
                panic!("root split")
            };
            let PaneNode::Split { ratios, .. } = &children[1] else {
                panic!("nested split")
            };
            assert!(ratios.iter().all(|r| *r >= MIN_RATIO - 1e-6), "{ratios:?}");
            assert!((ratios.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
        assert_eq!(
            root_ratios(&tree),
            vec![0.5, 0.5],
            "the outer split never moves"
        );
    }

    #[test]
    fn a_divider_that_does_not_exist_changes_nothing() {
        let mut tree = nested();
        let before = tree.clone();
        assert!(
            !tree.set_divider_position(&[], 1, 10, 0, 80),
            "one divider only"
        );
        assert!(
            !tree.set_divider_position(&[0], 0, 10, 0, 80),
            "path to a leaf"
        );
        assert!(
            !tree.set_divider_position(&[7], 0, 10, 0, 80),
            "path past the children"
        );
        assert!(
            !tree.set_divider_position(&[1, 0, 0], 0, 10, 0, 80),
            "path through a leaf"
        );
        assert!(
            !tree.set_divider_position(&[], 0, 10, 0, 1),
            "span too short"
        );
        let mut single = WorkspaceTree::new("t", pid(1));
        assert!(
            !single.set_divider_position(&[], 0, 10, 0, 80),
            "no split at all"
        );
        assert_eq!(tree, before);
    }

    #[test]
    fn selecting_a_stack_member_shows_and_focuses_it() {
        let mut tree = WorkspaceTree::new("t", pid(1));
        let tab = tree.active_mut().expect("tab");
        assert!(tab.stack_push(pid(1), pid(2)));
        assert_eq!(tree.stack_select(pid(2), 0), Some(pid(1)));
        assert_eq!(tree.active().expect("tab").focused, pid(1));
        assert_eq!(tree.stack_select(pid(1), 1), Some(pid(2)));
        assert_eq!(tree.layout_rects(Rect::new(0, 0, 10, 5))[0].0, pid(2));
        assert_eq!(tree.stack_select(pid(1), 5), None);
        assert_eq!(tree.stack_select(pid(9), 0), None);
    }

    #[test]
    fn stack_add_stacks_on_the_focused_pane_and_focuses_the_new_one() {
        let mut tree = WorkspaceTree::new("t", pid(1));
        assert!(tree.split(pid(1), SplitDir::Horizontal, pid(2)));
        assert!(tree.active_mut().expect("tab").focus(pid(2)));
        assert!(tree.stack_add(pid(3)));
        let tab = tree.active().expect("tab");
        assert_eq!(tab.focused, pid(3));
        assert_eq!(tab.visible_panes(), vec![pid(1), pid(3)]);
        assert!(!tree.stack_add(pid(1)), "a pane already in the tab");
        let mut empty = WorkspaceTree {
            tabs: Vec::new(),
            active_tab: 0,
        };
        assert!(!empty.stack_add(pid(4)), "no shown tab");
    }

    #[test]
    fn breaking_a_lone_pane_changes_nothing() {
        let mut tree = WorkspaceTree::new("t", pid(1));
        let before = tree.clone();
        assert_eq!(tree.break_focused_pane("new"), None);
        assert_eq!(tree, before);
    }

    #[test]
    fn breaking_the_focused_pane_moves_it_to_a_new_shown_tab() {
        let mut tree = three_wide();
        let focused = tree.active().expect("tab").focused;
        assert!(tree.active_mut().expect("tab").toggle_zoom().is_some());
        let (pane, tab_id) = tree.break_focused_pane("broken").expect("broken out");
        assert_eq!(pane, focused);
        assert_eq!(tree.tabs.len(), 2);
        let old = &tree.tabs[0];
        assert!(!old.pane_ids().contains(&pane));
        assert_eq!(old.pane_ids().len(), 2);
        assert!(old.pane_ids().contains(&old.focused));
        assert_eq!(old.zoomed, None, "the zoom on the moved pane ends");
        let new = tree.active().expect("new tab");
        assert_eq!(tree.active_tab, 1);
        assert_eq!((new.id, new.name.as_str()), (tab_id, "broken"));
        assert_eq!((new.pane_ids(), new.focused), (vec![pane], pane));
    }

    #[test]
    fn breaking_a_stacked_pane_leaves_the_rest_of_its_stack() {
        let mut tree = WorkspaceTree::new("t", pid(1));
        assert!(tree.stack_add(pid(2)));
        let (pane, _) = tree.break_focused_pane("b").expect("broken out");
        assert_eq!(pane, pid(2));
        assert_eq!(tree.tabs[0].pane_ids(), vec![pid(1)]);
        assert_eq!(tree.tabs[0].focused, pid(1));
        assert_eq!(tree.active().expect("tab").pane_ids(), vec![pid(2)]);
    }
}
