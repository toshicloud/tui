//! The pure split-tree model of a workspace: tabs, nested splits, pane stacks, and the deterministic
//! layout that tiles a [`Rect`] into pane rectangles separated by one-cell dividers.
//!
//! Nothing here knows a pane's content: a [`PaneId`] is an opaque handle the caller maps to a view.
//! The layout types are serializable so a client can persist or restore a workspace.

use ratatui_core::layout::Rect;
use serde::{Deserialize, Serialize};

mod divider;
#[cfg(test)]
mod regression_tests;

/// Smallest share a split child may keep when resized.
pub const MIN_RATIO: f32 = 0.1;
/// Largest share a split child may take when resized.
pub const MAX_RATIO: f32 = 0.9;

/// An opaque pane handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PaneId(pub u64);

/// An opaque tab handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// How a split lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SplitDir {
    /// Left-to-right columns separated by one-cell vertical `│` dividers.
    Horizontal,
    /// Top-to-bottom rows separated by one-cell horizontal `─` dividers.
    Vertical,
}

/// A direction of keyboard focus movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FocusDir {
    /// Toward smaller x.
    Left,
    /// Toward larger x.
    Right,
    /// Toward smaller y.
    Up,
    /// Toward larger y.
    Down,
}

/// One leaf of the tree: a stack of panes sharing one rectangle, one of them visible.
///
/// `id` is the leaf's first pane and is always the first member of `stack`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaneLeaf {
    /// The pane this leaf was created with.
    pub id: PaneId,
    /// Every pane of the stack, in tab order.
    pub stack: Vec<PaneId>,
    /// Index into `stack` of the visible pane.
    pub active_stack_idx: usize,
}

impl PaneLeaf {
    /// A leaf holding only `id`.
    pub fn new(id: PaneId) -> Self {
        Self {
            id,
            stack: vec![id],
            active_stack_idx: 0,
        }
    }

    /// The visible pane of the stack.
    pub fn active_pane(&self) -> PaneId {
        self.stack
            .get(self.active_stack_idx)
            .or_else(|| self.stack.first())
            .copied()
            .unwrap_or(self.id)
    }

    /// Whether `id` is any member of the stack.
    pub fn contains(&self, id: PaneId) -> bool {
        self.id == id || self.stack.contains(&id)
    }
}

/// A node of the split tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PaneNode {
    /// A pane stack.
    Leaf(PaneLeaf),
    /// Children laid out along `dir`, sized by `ratios` (one per child, summing to 1).
    Split {
        /// The axis the children share.
        dir: SplitDir,
        /// Each child's share of the space left after the dividers.
        ratios: Vec<f32>,
        /// The children, first to last along `dir`.
        children: Vec<PaneNode>,
    },
}

/// One-cell separator between two children of a split, with the identity a drag needs to move it.
///
/// It is derived output of the layout, never stored, so it carries no serde impls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDivider {
    /// The split's axis: `Horizontal` dividers are vertical `│` lines, `Vertical` ones horizontal `─`.
    pub dir: SplitDir,
    /// The divider's cells, exactly one cell wide or one cell tall.
    pub rect: Rect,
    /// Child indices from the root node down to the split that owns the divider; empty for the root.
    pub path: Vec<usize>,
    /// The divider sits between child `divider_idx` and child `divider_idx + 1` of that split.
    pub divider_idx: usize,
    /// Where the two children it separates start along the split's axis: x for `Horizontal`, y for
    /// `Vertical`.
    pub span_start: u16,
    /// The cells those two children and the divider take along the axis: width or height.
    pub span_len: u16,
}

/// One tab: a split tree, its focused pane and an optional zoomed pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabNode {
    /// The tab's handle.
    pub id: TabId,
    /// The name shown in the tab bar.
    pub name: String,
    /// The root of the split tree.
    pub root: PaneNode,
    /// The focused (visible) pane.
    pub focused: PaneId,
    /// The pane filling the whole area, when zoomed.
    pub zoomed: Option<PaneId>,
}

/// All tabs of a workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTree {
    /// The tabs, in tab-bar order.
    pub tabs: Vec<TabNode>,
    /// Index into `tabs` of the shown tab.
    pub active_tab: usize,
}

impl PaneNode {
    /// A leaf node holding only `id`.
    pub fn leaf(id: PaneId) -> Self {
        Self::Leaf(PaneLeaf::new(id))
    }

    /// Whether any leaf of this subtree holds `id`.
    pub fn contains(&self, id: PaneId) -> bool {
        match self {
            Self::Leaf(leaf) => leaf.contains(id),
            Self::Split { children, .. } => children.iter().any(|c| c.contains(id)),
        }
    }

    fn collect_leaves<'a>(&'a self, out: &mut Vec<&'a PaneLeaf>) {
        match self {
            Self::Leaf(leaf) => out.push(leaf),
            Self::Split { children, .. } => children.iter().for_each(|c| c.collect_leaves(out)),
        }
    }

    fn find_leaf_mut(&mut self, id: PaneId) -> Option<&mut PaneLeaf> {
        match self {
            Self::Leaf(leaf) => leaf.contains(id).then_some(leaf),
            Self::Split { children, .. } => children.iter_mut().find_map(|c| c.find_leaf_mut(id)),
        }
    }

    fn split_at(&mut self, target: PaneId, dir: SplitDir, new_pane: PaneId, before: bool) -> bool {
        match self {
            Self::Leaf(leaf) => {
                if !leaf.contains(target) {
                    return false;
                }
                let old = std::mem::replace(self, Self::leaf(new_pane));
                let mut children = vec![old, Self::leaf(new_pane)];
                if before {
                    children.swap(0, 1);
                }
                *self = Self::Split {
                    dir,
                    ratios: vec![0.5, 0.5],
                    children,
                };
                true
            }
            Self::Split {
                dir: own,
                ratios,
                children,
            } => {
                if *own == dir
                    && let Some(i) = children.iter().position(is_leaf_of(target))
                {
                    normalize_ratios(ratios, children.len());
                    let half = ratios[i] / 2.0;
                    ratios[i] = half;
                    ratios.insert(if before { i } else { i + 1 }, half);
                    children.insert(if before { i } else { i + 1 }, Self::leaf(new_pane));
                    return true;
                }
                children
                    .iter_mut()
                    .any(|c| c.split_at(target, dir, new_pane, before))
            }
        }
    }

    fn remove_leaf(&mut self, target: PaneId) -> bool {
        let Self::Split {
            ratios, children, ..
        } = self
        else {
            return false;
        };
        if let Some(i) = children.iter().position(is_leaf_of(target)) {
            children.remove(i);
            if i < ratios.len() {
                ratios.remove(i);
            }
            normalize_ratios(ratios, children.len());
            if children.len() == 1 {
                let only = children.remove(0);
                *self = only;
            }
            return true;
        }
        children.iter_mut().any(|c| c.remove_leaf(target))
    }

    /// `Some(true)` once the nearest matching ancestor split resized, `Some(false)` when `target` is
    /// below this node but no split on the way matches, `None` when it is not below this node.
    fn resize_at(&mut self, target: PaneId, dir: SplitDir, delta: f32) -> Option<bool> {
        match self {
            Self::Leaf(leaf) => leaf.contains(target).then_some(false),
            Self::Split {
                dir: own,
                ratios,
                children,
            } => {
                let i = children.iter().position(|c| c.contains(target))?;
                if children[i].resize_at(target, dir, delta) == Some(true) {
                    return Some(true);
                }
                if *own != dir || children.len() < 2 {
                    return Some(false);
                }
                normalize_ratios(ratios, children.len());
                let j = if i + 1 < ratios.len() { i + 1 } else { i - 1 };
                let pair = ratios[i] + ratios[j];
                let lo = MIN_RATIO.min(1.0 / ratios.len() as f32).min(pair * 0.5);
                let hi = (pair - lo).min(MAX_RATIO);
                ratios[i] = (ratios[i] + delta).clamp(lo, hi);
                ratios[j] = pair - ratios[i];
                let sum: f32 = ratios.iter().sum();
                if (sum - 1.0).abs() > 1e-6 {
                    ratios.iter_mut().for_each(|r| *r /= sum);
                }
                Some(true)
            }
        }
    }

    fn swap_leaves(&mut self, a: &PaneLeaf, b: &PaneLeaf) {
        match self {
            Self::Leaf(leaf) if leaf.id == a.id => *leaf = b.clone(),
            Self::Leaf(leaf) if leaf.id == b.id => *leaf = a.clone(),
            Self::Leaf(_) => {}
            Self::Split { children, .. } => children.iter_mut().for_each(|c| c.swap_leaves(a, b)),
        }
    }

    fn place(
        &self,
        rect: Rect,
        path: &mut Vec<usize>,
        panes: &mut Vec<(PaneId, Rect)>,
        dividers: &mut Vec<SplitDivider>,
    ) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        let (dir, ratios, children) = match self {
            Self::Leaf(leaf) => {
                panes.push((leaf.active_pane(), rect));
                return;
            }
            Self::Split {
                dir,
                ratios,
                children,
            } => (*dir, ratios, children),
        };
        if children.is_empty() {
            return;
        }
        let total = match dir {
            SplitDir::Horizontal => rect.width,
            SplitDir::Vertical => rect.height,
        };
        // Each pane needs one cell and each divider one more: `fit` children share `total`.
        let fit = children.len().min(usize::from(total).div_ceil(2));
        let usable =
            ratios.len() == children.len() && ratios.iter().all(|r| r.is_finite() && *r > 0.0);
        let weights: Vec<f64> = (0..fit)
            .map(|i| if usable { f64::from(ratios[i]) } else { 1.0 })
            .collect();
        let sizes = allocate(total - (fit as u16 - 1), &weights);
        let origin = match dir {
            SplitDir::Horizontal => rect.x,
            SplitDir::Vertical => rect.y,
        };
        let mut pos = 0u16;
        for (i, (child, &size)) in children.iter().zip(&sizes).enumerate() {
            let (child_rect, divider) = match dir {
                SplitDir::Horizontal => (
                    Rect::new(rect.x + pos, rect.y, size, rect.height),
                    Rect::new(rect.x + pos + size, rect.y, 1, rect.height),
                ),
                SplitDir::Vertical => (
                    Rect::new(rect.x, rect.y + pos, rect.width, size),
                    Rect::new(rect.x, rect.y + pos + size, rect.width, 1),
                ),
            };
            path.push(i);
            child.place(child_rect, path, panes, dividers);
            path.pop();
            if let Some(&next) = sizes.get(i + 1) {
                dividers.push(SplitDivider {
                    dir,
                    rect: divider,
                    path: path.clone(),
                    divider_idx: i,
                    span_start: origin + pos,
                    span_len: size + 1 + next,
                });
                pos += 1;
            }
            pos += size;
        }
    }
}

fn is_leaf_of(target: PaneId) -> impl Fn(&PaneNode) -> bool {
    move |node| matches!(node, PaneNode::Leaf(leaf) if leaf.contains(target))
}

/// Resets `ratios` to equal shares when they don't fit `n` children, else rescales them to sum to 1.
fn normalize_ratios(ratios: &mut Vec<f32>, n: usize) {
    let valid = ratios.len() == n && ratios.iter().all(|r| r.is_finite() && *r > 0.0);
    if valid {
        let sum: f32 = ratios.iter().sum();
        ratios.iter_mut().for_each(|r| *r /= sum);
    } else {
        *ratios = vec![1.0 / n.max(1) as f32; n];
    }
}

/// Splits `avail` cells over `weights.len() <= avail` children: proportional, at least one cell each,
/// the remainder going to the largest fractional parts (lowest index on a tie), so the sizes sum to `avail`.
fn allocate(avail: u16, weights: &[f64]) -> Vec<u16> {
    let sum: f64 = weights.iter().sum();
    let ideals: Vec<f64> = weights.iter().map(|w| f64::from(avail) * w / sum).collect();
    let mut sizes: Vec<u16> = ideals.iter().map(|x| (*x as u16).max(1)).collect();
    let mut total: u32 = sizes.iter().map(|s| u32::from(*s)).sum();
    while total < u32::from(avail) {
        let i = best_index(&sizes, &ideals, |s, ideal| ideal - s, |_| true);
        sizes[i] += 1;
        total += 1;
    }
    while total > u32::from(avail) {
        let i = best_index(&sizes, &ideals, |s, ideal| s - ideal, |s| s > 1);
        sizes[i] -= 1;
        total -= 1;
    }
    sizes
}

/// The lowest index with the highest `score(size, ideal)` among sizes passing `eligible`.
fn best_index(
    sizes: &[u16],
    ideals: &[f64],
    score: impl Fn(f64, f64) -> f64,
    eligible: impl Fn(u16) -> bool,
) -> usize {
    let mut best = (0, f64::NEG_INFINITY);
    for (i, (size, ideal)) in sizes.iter().zip(ideals).enumerate() {
        let s = score(f64::from(*size), *ideal);
        if eligible(*size) && s > best.1 {
            best = (i, s);
        }
    }
    best.0
}

/// The doubled center of `r`, so odd widths keep integer math.
fn center2(r: Rect) -> (i32, i32) {
    (
        i32::from(r.x) * 2 + i32::from(r.width),
        i32::from(r.y) * 2 + i32::from(r.height),
    )
}

/// Whether the half-open ranges `a0..a1` and `b0..b1` share a cell.
fn spans_overlap(a0: u16, a1: u16, b0: u16, b1: u16) -> bool {
    a0 < b1 && b0 < a1
}

impl TabNode {
    /// A tab with one pane, focused.
    pub fn new(id: TabId, name: impl Into<String>, root_pane: PaneId) -> Self {
        Self {
            id,
            name: name.into(),
            root: PaneNode::leaf(root_pane),
            focused: root_pane,
            zoomed: None,
        }
    }

    /// Every pane of the tab, stacked ones included, left to right and top to bottom.
    pub fn pane_ids(&self) -> Vec<PaneId> {
        self.leaves()
            .iter()
            .flat_map(|leaf| leaf.stack.iter().copied())
            .collect()
    }

    /// The visible pane of each leaf, in tree order.
    pub fn visible_panes(&self) -> Vec<PaneId> {
        self.leaves()
            .iter()
            .map(|leaf| leaf.active_pane())
            .collect()
    }

    fn leaves(&self) -> Vec<&PaneLeaf> {
        let mut out = Vec::new();
        self.root.collect_leaves(&mut out);
        out
    }

    /// The pane rectangles that tile `area`; see [`Self::layout_with_dividers`].
    pub fn layout_rects(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        self.layout_with_dividers(area).0
    }

    /// The pane rectangles and the one-cell dividers between them, which together tile `area` with no gap
    /// and no overlap. A zoomed pane takes all of `area`. A pane stack yields its visible pane. Children
    /// that don't fit (two cells each, one for the divider) are omitted.
    pub fn layout_with_dividers(&self, area: Rect) -> (Vec<(PaneId, Rect)>, Vec<SplitDivider>) {
        let mut panes = Vec::new();
        let mut dividers = Vec::new();
        if area.width == 0 || area.height == 0 {
            return (panes, dividers);
        }
        match self.zoomed {
            Some(id) if self.root.contains(id) => panes.push((id, area)),
            _ => self
                .root
                .place(area, &mut Vec::new(), &mut panes, &mut dividers),
        }
        (panes, dividers)
    }

    /// Splits the leaf holding `target` along `dir`, putting `new_pane` after it; the new pane takes focus
    /// and any zoom ends. Fails when `target` is missing or `new_pane` already exists.
    pub fn split(&mut self, target: PaneId, dir: SplitDir, new_pane: PaneId) -> bool {
        if self.pane_ids().contains(&new_pane) || !self.root.split_at(target, dir, new_pane, false)
        {
            return false;
        }
        self.zoomed = None;
        self.focused = new_pane;
        true
    }

    /// Splits the leaf holding target along dir, putting new_pane before it; the new pane takes
    /// focus and any zoom ends. Fails when target is missing or new_pane already exists.
    pub fn split_before(&mut self, target: PaneId, dir: SplitDir, new_pane: PaneId) -> bool {
        if self.pane_ids().contains(&new_pane) || !self.root.split_at(target, dir, new_pane, true) {
            return false;
        }
        self.zoomed = None;
        self.focused = new_pane;
        true
    }

    /// Closes `target`: a stacked pane leaves its stack, a lone one leaves the tree and its parent split
    /// collapses when one child remains. The last pane of the tab can't be closed.
    pub fn close(&mut self, target: PaneId) -> bool {
        let order = self.visible_panes();
        let all = self.pane_ids();
        if !all.contains(&target) || all.len() < 2 {
            return false;
        }
        let was_focused = self.focused == target;
        if let Some(leaf) = self
            .root
            .find_leaf_mut(target)
            .filter(|l| l.stack.len() > 1)
        {
            let pos = leaf.stack.iter().position(|p| *p == target).unwrap_or(0);
            leaf.stack.retain(|p| *p != target);
            leaf.id = leaf.stack[0];
            if pos < leaf.active_stack_idx {
                leaf.active_stack_idx -= 1;
            }
            leaf.active_stack_idx = leaf.active_stack_idx.min(leaf.stack.len() - 1);
            let active = leaf.active_pane();
            if was_focused {
                self.focused = active;
            } else if let Some(idx) = leaf.stack.iter().position(|p| *p == self.focused) {
                leaf.active_stack_idx = idx;
            }
            if self.zoomed == Some(target) {
                self.zoomed = Some(active);
            }
            return true;
        }
        if !self.root.remove_leaf(target) {
            return false;
        }
        if self.zoomed == Some(target) {
            self.zoomed = None;
        }
        if was_focused {
            let pos = order.iter().position(|p| *p == target).unwrap_or(0);
            self.focused = if pos > 0 { order[pos - 1] } else { order[1] };
        }
        true
    }

    /// Makes `id` the focused pane, raising it in its stack. The focused pane is always visible: a zoom on
    /// another pane moves to `id` when both share a stack, and ends otherwise.
    pub fn focus(&mut self, id: PaneId) -> bool {
        let Some(leaf) = self.root.find_leaf_mut(id) else {
            return false;
        };
        if let Some(idx) = leaf.stack.iter().position(|p| *p == id) {
            leaf.active_stack_idx = idx;
        }
        self.zoomed = self.zoomed.filter(|z| leaf.contains(*z)).map(|_| id);
        self.focused = id;
        true
    }

    /// The pane nearest the focused one in `dir`, without moving focus: only panes strictly beyond the
    /// focused edge qualify, those overlapping it on the other axis first, then the smallest gap, then
    /// the closest centers.
    pub fn neighbor(&self, area: Rect, dir: FocusDir) -> Option<PaneId> {
        let rects = self.layout_rects(area);
        let from = rects.iter().find(|(id, _)| *id == self.focused)?.1;
        let (fx, fy) = center2(from);
        let rows = |r: Rect| spans_overlap(from.y, from.bottom(), r.y, r.bottom());
        let cols = |r: Rect| spans_overlap(from.x, from.right(), r.x, r.right());
        rects
            .iter()
            .enumerate()
            .filter(|(_, (id, _))| *id != self.focused)
            .filter_map(|(idx, (id, r))| {
                let (gap, overlaps) = match dir {
                    FocusDir::Left => (from.x.checked_sub(r.right())?, rows(*r)),
                    FocusDir::Right => (r.x.checked_sub(from.right())?, rows(*r)),
                    FocusDir::Up => (from.y.checked_sub(r.bottom())?, cols(*r)),
                    FocusDir::Down => (r.y.checked_sub(from.bottom())?, cols(*r)),
                };
                let (cx, cy) = center2(*r);
                let dist = i64::from(cx - fx).pow(2) + i64::from(cy - fy).pow(2);
                Some(((!overlaps, gap, dist, idx), *id))
            })
            .min_by_key(|(key, _)| *key)
            .map(|(_, id)| id)
    }

    /// Moves focus to the [`Self::neighbor`] in `dir` and returns it.
    pub fn focus_dir(&mut self, area: Rect, dir: FocusDir) -> Option<PaneId> {
        let next = self.neighbor(area, dir)?;
        self.focus(next).then_some(next)
    }

    /// Exchanges the places of two panes (or whole stacks); focus and zoom follow their pane.
    pub fn swap(&mut self, a: PaneId, b: PaneId) -> bool {
        if a == b {
            return false;
        }
        let leaves = self.leaves();
        let find = |id: PaneId| leaves.iter().find(|l| l.contains(id)).map(|l| (*l).clone());
        let (Some(la), Some(lb)) = (find(a), find(b)) else {
            return false;
        };
        if la.id == lb.id {
            if let Some(leaf) = self.root.find_leaf_mut(a) {
                let ia = leaf.stack.iter().position(|p| *p == a);
                let ib = leaf.stack.iter().position(|p| *p == b);
                if let (Some(ia), Some(ib)) = (ia, ib) {
                    leaf.stack.swap(ia, ib);
                    leaf.id = leaf.stack[0];
                }
            }
        } else {
            self.root.swap_leaves(&la, &lb);
        }
        if let Some(leaf) = self.root.find_leaf_mut(self.focused)
            && let Some(idx) = leaf.stack.iter().position(|p| *p == self.focused)
        {
            leaf.active_stack_idx = idx;
        }
        true
    }

    /// Grows `target` by `delta` of its nearest ancestor split along `dir` (shrinking its neighbor);
    /// every ratio stays within [`MIN_RATIO`]..=[`MAX_RATIO`] and they sum to 1.
    pub fn resize(&mut self, target: PaneId, dir: SplitDir, delta: f32) -> bool {
        delta.is_finite() && self.root.resize_at(target, dir, delta) == Some(true)
    }

    /// Adds `stacked_pane` on top of `target`'s stack and focuses it, as [`Self::focus`] does.
    pub fn stack_push(&mut self, target: PaneId, stacked_pane: PaneId) -> bool {
        if self.pane_ids().contains(&stacked_pane) {
            return false;
        }
        let Some(leaf) = self.root.find_leaf_mut(target) else {
            return false;
        };
        leaf.stack.push(stacked_pane);
        self.focus(stacked_pane)
    }

    /// Shows the stack member `delta` places after the visible one of `target`'s stack, wrapping around.
    pub fn stack_cycle(&mut self, target: PaneId, delta: isize) -> Option<PaneId> {
        let leaf = self.root.find_leaf_mut(target)?;
        let len = isize::try_from(leaf.stack.len()).ok().filter(|n| *n > 0)?;
        let old = leaf.active_pane();
        let idx = (isize::try_from(leaf.active_stack_idx).ok()? + delta).rem_euclid(len);
        leaf.active_stack_idx = usize::try_from(idx).ok()?;
        let new = leaf.active_pane();
        if self.focused == old {
            self.focused = new;
        }
        if self.zoomed == Some(old) {
            self.zoomed = Some(new);
        }
        Some(new)
    }

    /// Zooms the focused pane, or ends the zoom; returns the zoomed pane afterwards.
    pub fn toggle_zoom(&mut self) -> Option<PaneId> {
        self.zoomed = match self.zoomed {
            Some(_) => None,
            None => Some(self.focused),
        };
        self.zoomed
    }
}

impl WorkspaceTree {
    /// A workspace with one tab holding one pane.
    pub fn new(tab_name: impl Into<String>, root_pane: PaneId) -> Self {
        Self {
            tabs: vec![TabNode::new(TabId(0), tab_name, root_pane)],
            active_tab: 0,
        }
    }

    /// The shown tab.
    pub fn active(&self) -> Option<&TabNode> {
        self.tabs.get(self.active_tab)
    }

    /// The shown tab, mutably.
    pub fn active_mut(&mut self) -> Option<&mut TabNode> {
        self.tabs.get_mut(self.active_tab)
    }

    /// The shown tab's panes and dividers; empty without a tab.
    pub fn layout_with_dividers(&self, area: Rect) -> (Vec<(PaneId, Rect)>, Vec<SplitDivider>) {
        self.active()
            .map(|t| t.layout_with_dividers(area))
            .unwrap_or_default()
    }

    /// The shown tab's pane rectangles.
    pub fn layout_rects(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        self.layout_with_dividers(area).0
    }

    /// [`TabNode::split`] on the shown tab.
    pub fn split(&mut self, target: PaneId, dir: SplitDir, new_pane: PaneId) -> bool {
        self.active_mut()
            .is_some_and(|t| t.split(target, dir, new_pane))
    }

    /// [`TabNode::split_before`] on the shown tab.
    pub fn split_before(&mut self, target: PaneId, dir: SplitDir, new_pane: PaneId) -> bool {
        self.active_mut()
            .is_some_and(|t| t.split_before(target, dir, new_pane))
    }

    /// [`TabNode::close`] on the shown tab.
    pub fn close(&mut self, target: PaneId) -> bool {
        self.active_mut().is_some_and(|t| t.close(target))
    }

    /// [`TabNode::focus_dir`] on the shown tab.
    pub fn focus_dir(&mut self, area: Rect, dir: FocusDir) -> Option<PaneId> {
        self.active_mut()?.focus_dir(area, dir)
    }

    /// [`TabNode::swap`] on the shown tab.
    pub fn swap(&mut self, a: PaneId, b: PaneId) -> bool {
        self.active_mut().is_some_and(|t| t.swap(a, b))
    }

    /// [`TabNode::resize`] on the shown tab.
    pub fn resize(&mut self, target: PaneId, dir: SplitDir, delta: f32) -> bool {
        self.active_mut()
            .is_some_and(|t| t.resize(target, dir, delta))
    }

    /// [`TabNode::stack_push`] on the shown tab.
    pub fn stack_push(&mut self, target: PaneId, stacked_pane: PaneId) -> bool {
        self.active_mut()
            .is_some_and(|t| t.stack_push(target, stacked_pane))
    }

    /// [`TabNode::stack_cycle`] on the shown tab.
    pub fn stack_cycle(&mut self, target: PaneId, delta: isize) -> Option<PaneId> {
        self.active_mut()?.stack_cycle(target, delta)
    }

    /// [`TabNode::toggle_zoom`] on the shown tab.
    pub fn toggle_zoom(&mut self) -> Option<PaneId> {
        self.active_mut()?.toggle_zoom()
    }

    /// Appends a tab with one pane and shows it; its id is one past the largest in use.
    pub fn new_tab(&mut self, name: impl Into<String>, root_pane: PaneId) -> TabId {
        let id = TabId(self.tabs.iter().map(|t| t.id.0 + 1).max().unwrap_or(0));
        self.tabs.push(TabNode::new(id, name, root_pane));
        self.active_tab = self.tabs.len() - 1;
        id
    }

    /// Closes a tab; the last tab can't be closed. `active_tab` keeps pointing at a tab.
    pub fn close_tab(&mut self, id: TabId) -> bool {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        if self.tabs.len() < 2 {
            return false;
        }
        self.tabs.remove(idx);
        if idx < self.active_tab {
            self.active_tab -= 1;
        }
        self.active_tab = self.active_tab.min(self.tabs.len() - 1);
        true
    }

    /// Shows the tab at `index`.
    pub fn switch_tab(&mut self, index: usize) -> bool {
        let valid = index < self.tabs.len();
        if valid {
            self.active_tab = index;
        }
        valid
    }
}
