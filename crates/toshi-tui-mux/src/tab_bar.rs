//! The workspace tab bar: a flat two-row underlined strip with clickable tabs, close buttons, overflow
//! windowing, status slots and flush-right `‹  ›  +` controls (with a one-row fallback on short screens).
//! Every color comes from the [`MuxPalette`]; every string is cut to the cells it has.

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Modifier, Style};
use ratatui_core::widgets::Widget;

use crate::badge::{BadgeGlyph, RightSlot, SlotPriority, TabBadge};
use crate::palette::MuxPalette;
use crate::tab_naming::{TabRenameEdit, rename_window};
use crate::text::{clip, cols, fg, fit_cols, opaque, put_text};

/// Maximum columns for a single tab label (including `…`) when multiple tabs exist.
const TAB_MAX_COLS: u16 = 20;

/// Maximum columns for a badge glyph.
const GLYPH_MAX_COLS: u16 = 4;

/// Maximum columns for one spare right slot.
const SPARE_SLOT_MAX_COLS: u16 = 24;

/// What separates two right slots.
const SLOT_SEPARATOR: &str = " · ";

/// Blank columns separating adjacent tabs.
const TAB_GAP: u16 = 3;

/// Spinner frames of [`BadgeGlyph::Spinner`].
const SPINNER_FRAMES: [&str; 4] = ["◐", "◓", "◑", "◒"];

/// One tab as the bar shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabBarItem {
    /// The tab's name.
    pub name: String,
    /// Whether it is the shown tab.
    pub active: bool,
    /// The state shown before the name, if any.
    pub badge: Option<TabBadge>,
}

/// What a region of the tab bar does when clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabBarHitKind {
    /// Shows the tab at this true position in the bar's tabs.
    Tab(usize),
    /// Closes the tab at this true position; drawn only while more than one tab exists.
    CloseTab(usize),
    /// Switches to the previous tab (`‹`).
    PrevTab,
    /// Switches to the next tab (`›`).
    NextTab,
    /// Opens a new tab (`+`).
    NewTab,
    /// Clicks the status slot at this index of [`WorkspaceTabBar::with_right_slots`]. Between two reserved
    /// slots the separator belongs to the first, so a run of them is one unbroken target.
    RightSlot(usize),
}

/// One clickable region of the tab bar, in screen cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabBarHit {
    /// The cells the region covers; always one row high on row 0 of the bar.
    pub rect: Rect,
    /// What a click there does.
    pub kind: TabBarHitKind,
}

/// One run of text the bar draws at `rect`, and the region it makes clickable, if any.
struct BarSegment {
    rect: Rect,
    text: String,
    style: Style,
    kind: Option<TabBarHitKind>,
}

/// The complete layout of Row 0 plus the horizontal `[start, end)` span of the active tab.
struct BarLayout {
    segments: Vec<BarSegment>,
    active_span: Option<(u16, u16)>,
    rename_cursor: Option<(u16, u16)>,
}

/// Output of [`WorkspaceTabBar::layout_tabs`].
struct TabsLayout {
    active_span: Option<(u16, u16)>,
    tabs_end: u16,
    rename_cursor: Option<(u16, u16)>,
}

/// The flat underlined workspace tab bar: left-aligned tabs (`[glyph] Name [(N)] ×`), optional status slots
/// on the right (`◐ 1 working · ✓ 1 ready`), flush-right `‹  ›  +` controls, and a Row-1 hairline border with
/// an accent underline beneath the active tab (or a 1-row underlined fallback when `area.height == 1`).
#[derive(Debug, Clone, Copy)]
pub struct WorkspaceTabBar<'a> {
    tabs: &'a [TabBarItem],
    slots: &'a [RightSlot],
    spinner_frame: usize,
    rename_edit: Option<TabRenameEdit<'a>>,
    palette: &'a MuxPalette,
}

impl<'a> WorkspaceTabBar<'a> {
    /// A flat underlined tab bar over `tabs`.
    pub fn new(tabs: &'a [TabBarItem], palette: &'a MuxPalette) -> Self {
        Self {
            tabs,
            slots: &[],
            spinner_frame: 0,
            rename_edit: None,
            palette,
        }
    }

    /// Sets the active inline tab-rename edit pill rendered directly inside that tab.
    #[must_use]
    pub fn with_rename_edit(mut self, edit: Option<TabRenameEdit<'a>>) -> Self {
        self.rename_edit = edit;
        self
    }

    /// Sets the status slots left of the controls: the spare ones first, then the reserved ones, each group
    /// in the order given.
    #[must_use]
    pub fn with_right_slots(mut self, slots: &'a [RightSlot]) -> Self {
        self.slots = slots;
        self
    }

    /// Advances the spinner of every [`BadgeGlyph::Spinner`] badge to `frame`, wrapping around.
    #[must_use]
    pub fn with_spinner(mut self, frame: usize) -> Self {
        self.spinner_frame = frame;
        self
    }

    /// The badge's glyph now; empty when it has no visible character.
    fn glyph(&self, badge: &TabBadge) -> String {
        match &badge.glyph {
            BadgeGlyph::Spinner => {
                SPINNER_FRAMES[self.spinner_frame % SPINNER_FRAMES.len()].to_owned()
            }
            BadgeGlyph::Text(text) => fit_cols(text, GLYPH_MAX_COLS),
        }
    }

    /// Computes Row 0 segments and the active tab span; both `render` and `hit_regions` read this
    /// so rendered cells and clickable rects never diverge.
    fn layout(&self, area: Rect) -> BarLayout {
        let mut segments = Vec::new();
        if area.width == 0 || area.height == 0 {
            return BarLayout {
                segments,
                active_span: None,
                rename_cursor: None,
            };
        }
        let active_idx = self.tabs.iter().position(|t| t.active).unwrap_or(0);

        let (controls, controls_limit) = self.right_controls(area, active_idx);
        let start_x = if controls_limit > area.x + 1 {
            area.x + 1
        } else {
            area.x
        };
        let (reserved, reserved_limit) = self.reserved_slots(area, start_x, controls_limit);
        let TabsLayout {
            active_span,
            tabs_end,
            rename_cursor,
        } = self.layout_tabs(area, start_x, reserved_limit, active_idx, &mut segments);
        let gap_right = if reserved.is_empty() { 2 } else { 0 };
        segments.extend(self.spare_slots(area, tabs_end, reserved_limit, gap_right));
        segments.extend(reserved);
        segments.extend(controls);
        BarLayout {
            segments,
            active_span,
            rename_cursor,
        }
    }

    /// Screen `(x, y)` of the inline tab-rename cursor when rename editing is visible in `area`.
    pub fn rename_cursor_pos(&self, area: Rect) -> Option<(u16, u16)> {
        self.layout(area).rename_cursor
    }

    /// The styled runs of `slot`, cut to `max_cols` in all; empty when it shows nothing.
    fn slot_pieces(&self, slot: &RightSlot, max_cols: u16) -> Vec<(String, Style)> {
        let p = self.palette;
        let tag = slot.badge.as_ref().and_then(TabBadge::count_tag);
        let mut room = max_cols;
        let mut pieces = Vec::new();
        if let Some(badge) = &slot.badge {
            let glyph = self.glyph(badge);
            if !glyph.is_empty() {
                room = room.saturating_sub(cols(&glyph) + 1);
                pieces.push((format!("{glyph} "), fg(p.tone(badge.tone))));
            }
        }
        let tag_w = tag.as_deref().map_or(0, cols);
        let label = fit_cols(slot.label.trim(), room.saturating_sub(tag_w));
        if !label.is_empty() {
            pieces.push((label, fg(p.tone(slot.tone))));
        }
        if let Some(tag) = tag {
            pieces.push((tag, fg(p.muted)));
        }
        pieces
    }

    /// The slots of `priority` that show something, each with its index and runs.
    fn slots_of(
        &self,
        priority: SlotPriority,
        max_cols: u16,
    ) -> impl Iterator<Item = (usize, Vec<(String, Style)>)> {
        self.slots
            .iter()
            .enumerate()
            .filter(move |(_, slot)| slot.priority == priority)
            .map(move |(idx, slot)| (idx, self.slot_pieces(slot, max_cols)))
            .filter(|(_, pieces)| !pieces.is_empty())
    }

    /// The spare slots that fit whatever room remains between the laid-out tabs (`tabs_end`) and
    /// `right_limit`, so they never shorten or hide a tab or a reserved slot.
    fn spare_slots(
        &self,
        area: Rect,
        tabs_end: u16,
        right_limit: u16,
        gap_right: u16,
    ) -> Vec<BarSegment> {
        let gap_left: u16 = if tabs_end > area.x { 2 } else { 0 };
        let budget = right_limit
            .saturating_sub(tabs_end)
            .saturating_sub(gap_right + gap_left);
        let sep_w = cols(SLOT_SEPARATOR);
        let mut runs: Vec<(String, Style, Option<TabBarHitKind>)> = Vec::new();
        let mut total_w: u16 = 0;
        for (idx, pieces) in self.slots_of(SlotPriority::Spare, SPARE_SLOT_MAX_COLS) {
            let gap = if runs.is_empty() { 0 } else { sep_w };
            let with_slot = total_w
                .saturating_add(gap)
                .saturating_add(pieces_width(&pieces));
            if with_slot > budget {
                break;
            }
            total_w = with_slot;
            if gap > 0 {
                runs.push((SLOT_SEPARATOR.to_owned(), fg(self.palette.muted), None));
            }
            let kind = Some(TabBarHitKind::RightSlot(idx));
            runs.extend(pieces.into_iter().map(|(text, style)| (text, style, kind)));
        }
        place_runs(
            right_limit.saturating_sub(total_w + gap_right),
            area.y,
            runs,
        )
    }

    /// The reserved slots, flush with the controls, and the column the tabs must end at. Hidden when the bar
    /// is too narrow to keep the active tab comfortable beside them.
    fn reserved_slots(
        &self,
        area: Rect,
        start_x: u16,
        controls_limit: u16,
    ) -> (Vec<BarSegment>, u16) {
        let mut runs: Vec<(String, Style, Option<TabBarHitKind>)> = Vec::new();
        for (idx, pieces) in self.slots_of(SlotPriority::Reserved, u16::MAX) {
            if let Some(&(_, _, previous)) = runs.last() {
                runs.push((SLOT_SEPARATOR.to_owned(), fg(self.palette.muted), previous));
            }
            let kind = Some(TabBarHitKind::RightSlot(idx));
            runs.extend(pieces.into_iter().map(|(text, style)| (text, style, kind)));
        }
        if runs.is_empty() {
            return (Vec::new(), controls_limit);
        }
        let width = runs
            .iter()
            .fold(0u16, |w, (text, ..)| w.saturating_add(cols(text)));
        let gap_right: u16 = 2;
        let min_tabs_room: u16 = 22;
        let needed = width.saturating_add(min_tabs_room + gap_right + 2);
        if controls_limit.saturating_sub(start_x) < needed {
            return (Vec::new(), controls_limit);
        }
        let start = controls_limit.saturating_sub(width + gap_right);
        (place_runs(start, area.y, runs), start.saturating_sub(2))
    }

    fn right_controls(&self, area: Rect, active_idx: usize) -> (Vec<BarSegment>, u16) {
        let p = self.palette;
        let right = area.right();
        let can_prev = self.tabs.len() > 1 && active_idx > 0;
        let can_next = self.tabs.len() > 1 && active_idx + 1 < self.tabs.len();
        let prev_style = if can_prev {
            fg(p.muted)
        } else {
            fg(p.fg).add_modifier(Modifier::DIM)
        };
        let next_style = if can_next {
            fg(p.muted)
        } else {
            fg(p.fg).add_modifier(Modifier::DIM)
        };
        let plus_style = fg(p.accent);

        if area.width >= 16 {
            // Right-aligned `"‹  ›  + "` (8 cols) with at least 1 gap col before `‹`.
            let controls = vec![
                BarSegment {
                    rect: Rect::new(right - 8, area.y, 1, 1),
                    text: "‹".to_owned(),
                    style: prev_style,
                    kind: Some(TabBarHitKind::PrevTab),
                },
                BarSegment {
                    rect: Rect::new(right - 5, area.y, 1, 1),
                    text: "›".to_owned(),
                    style: next_style,
                    kind: Some(TabBarHitKind::NextTab),
                },
                BarSegment {
                    rect: Rect::new(right - 2, area.y, 1, 1),
                    text: "+".to_owned(),
                    style: plus_style,
                    kind: Some(TabBarHitKind::NewTab),
                },
            ];
            (controls, right - 9)
        } else if area.width >= 4 {
            let controls = vec![BarSegment {
                rect: Rect::new(right - 2, area.y, 1, 1),
                text: "+".to_owned(),
                style: plus_style,
                kind: Some(TabBarHitKind::NewTab),
            }];
            (controls, right - 3)
        } else {
            let controls = vec![BarSegment {
                rect: Rect::new(right - 1, area.y, 1, 1),
                text: "+".to_owned(),
                style: plus_style,
                kind: Some(TabBarHitKind::NewTab),
            }];
            (controls, right - 1)
        }
    }

    fn layout_tabs(
        &self,
        area: Rect,
        start_x: u16,
        tab_limit: u16,
        active_idx: usize,
        out: &mut Vec<BarSegment>,
    ) -> TabsLayout {
        let avail = tab_limit.saturating_sub(start_x);
        if self.tabs.is_empty() || avail == 0 {
            return TabsLayout {
                active_span: None,
                tabs_end: start_x,
                rename_cursor: None,
            };
        }
        let p = self.palette;
        let y = area.y;
        let closable = self.tabs.len() > 1;
        let single_row = area.height == 1;
        let max_label = if closable { TAB_MAX_COLS } else { avail };
        let labels: Vec<String> = self
            .tabs
            .iter()
            .map(|tab| fit_cols(&tab.name, max_label))
            .collect();
        let underlined = |style: Style, is_active: bool| {
            if single_row && is_active {
                style.add_modifier(Modifier::UNDERLINED)
            } else {
                style
            }
        };
        let badges: Vec<Option<(String, &TabBadge)>> = self
            .tabs
            .iter()
            .map(|tab| {
                let badge = tab.badge.as_ref()?;
                Some((self.glyph(badge), badge)).filter(|(glyph, _)| !glyph.is_empty())
            })
            .collect();
        let tab_count_tag =
            |i: usize| -> Option<String> { self.tabs[i].badge.as_ref()?.count_tag() };
        let tab_width = |i: usize| {
            if let Some(edit) = self.rename_edit
                && edit.tab_index == i
            {
                let inner_w = cols(edit.text).saturating_add(1).clamp(6, TAB_MAX_COLS);
                return inner_w.saturating_add(2).min(avail);
            }
            let prefix_w = badges[i].as_ref().map_or(0, |(glyph, _)| cols(glyph) + 1);
            let count_w = tab_count_tag(i).as_deref().map_or(0, cols);
            prefix_w + cols(&labels[i]) + count_w + if closable { 2 } else { 0 }
        };

        // Contiguous window always containing `active_idx`, expanding left then right.
        let mut win_start = active_idx;
        let mut win_end = active_idx + 1;
        let mut used = tab_width(active_idx);
        if used <= avail {
            while win_start > 0 {
                let next_w = TAB_GAP + tab_width(win_start - 1);
                if used + next_w > avail {
                    break;
                }
                win_start -= 1;
                used += next_w;
            }
            while win_end < self.tabs.len() {
                let next_w = TAB_GAP + tab_width(win_end);
                if used + next_w > avail {
                    break;
                }
                used += next_w;
                win_end += 1;
            }
        }

        let mut x = start_x;
        let mut active_span = None;
        let mut rename_cursor = None;
        for (pos, i) in (win_start..win_end).enumerate() {
            if pos > 0 {
                x = x.saturating_add(TAB_GAP);
            }
            let rem = tab_limit.saturating_sub(x);
            if rem == 0 {
                break;
            }
            let is_active = i == active_idx;
            let tab_start = x;
            if let Some(edit) = self.rename_edit
                && edit.tab_index == i
            {
                let pill_w = tab_width(i).min(rem);
                let pad_left = u16::from(pill_w >= 3);
                let pad_right = u16::from(pill_w >= 4);
                let inner_w = pill_w.saturating_sub(pad_left + pad_right).max(1);
                let (visible, cur_off) = rename_window(edit.text, edit.cursor, inner_w);
                let pill_bg = fg(p.fg).bg(p.surface);
                let text_style = if edit.select_all && !visible.is_empty() {
                    fg(p.contrast_fg(p.accent)).bg(p.accent)
                } else {
                    pill_bg
                };
                if pad_left == 1 {
                    out.push(BarSegment {
                        rect: Rect::new(x, y, 1, 1),
                        text: " ".to_owned(),
                        style: pill_bg,
                        kind: Some(TabBarHitKind::Tab(i)),
                    });
                    x += 1;
                }
                let text_x = x;
                let vis_w = cols(&visible).min(inner_w);
                if vis_w > 0 {
                    out.push(BarSegment {
                        rect: Rect::new(x, y, vis_w, 1),
                        text: visible,
                        style: text_style,
                        kind: Some(TabBarHitKind::Tab(i)),
                    });
                    x += vis_w;
                }
                let trail_w = inner_w.saturating_sub(vis_w) + pad_right;
                if trail_w > 0 {
                    out.push(BarSegment {
                        rect: Rect::new(x, y, trail_w, 1),
                        text: " ".repeat(usize::from(trail_w)),
                        style: pill_bg,
                        kind: Some(TabBarHitKind::Tab(i)),
                    });
                    x += trail_w;
                }
                rename_cursor = Some((text_x.saturating_add(cur_off).min(x.saturating_sub(1)), y));
                if is_active && x > tab_start {
                    active_span = Some((tab_start, x));
                }
                continue;
            }
            let style = underlined(fg(if is_active { p.accent } else { p.muted }), is_active);
            let mut rem_now = rem;
            if let Some((glyph, badge)) = &badges[i]
                && rem_now >= cols(glyph) + 3
            {
                let gw = cols(glyph);
                let glyph_style = underlined(fg(p.tone(badge.tone_for(is_active))), is_active);
                out.push(BarSegment {
                    rect: Rect::new(x, y, gw, 1),
                    text: glyph.clone(),
                    style: glyph_style,
                    kind: Some(TabBarHitKind::Tab(i)),
                });
                x += gw;
                out.push(BarSegment {
                    rect: Rect::new(x, y, 1, 1),
                    text: " ".to_owned(),
                    style,
                    kind: Some(TabBarHitKind::Tab(i)),
                });
                x += 1;
                rem_now = rem_now.saturating_sub(gw + 1);
            }
            let count_tag = tab_count_tag(i);
            let count_w = count_tag.as_deref().map_or(0, cols);
            let close_w = if closable && rem_now >= 3 { 2 } else { 0 };
            let name_budget = rem_now.saturating_sub(close_w);
            let show_count = count_w > 0 && name_budget > count_w + 2;
            let label_budget = if show_count {
                name_budget - count_w
            } else {
                name_budget
            };
            let shown = fit_cols(&labels[i], label_budget);
            let lw = cols(&shown);
            if lw > 0 {
                out.push(BarSegment {
                    rect: Rect::new(x, y, lw, 1),
                    text: shown,
                    style,
                    kind: Some(TabBarHitKind::Tab(i)),
                });
                x += lw;
            }
            if show_count && let Some(tag) = count_tag {
                let tag_style = underlined(fg(p.muted), is_active);
                out.push(BarSegment {
                    rect: Rect::new(x, y, count_w, 1),
                    text: tag,
                    style: tag_style,
                    kind: Some(TabBarHitKind::Tab(i)),
                });
                x += count_w;
            }
            if close_w == 2 {
                out.push(BarSegment {
                    rect: Rect::new(x, y, 1, 1),
                    text: " ".to_owned(),
                    style,
                    kind: None,
                });
                x += 1;
                out.push(BarSegment {
                    rect: Rect::new(x, y, 1, 1),
                    text: "×".to_owned(),
                    style,
                    kind: Some(TabBarHitKind::CloseTab(i)),
                });
                x += 1;
            }
            if is_active && x > tab_start {
                active_span = Some((tab_start, x));
            }
        }
        TabsLayout {
            active_span,
            tabs_end: x,
            rename_cursor,
        }
    }

    /// The clickable regions of the bar drawn in `area`: each visible tab (with its true index),
    /// its close button while more than one tab exists, the status slots, and the right controls (`‹`, `›`, `+`).
    /// All hits are strictly on Row 0 and never overlap.
    pub fn hit_regions(&self, area: Rect) -> Vec<TabBarHit> {
        self.layout(area)
            .segments
            .into_iter()
            .filter_map(|seg| {
                seg.kind.map(|kind| TabBarHit {
                    rect: seg.rect,
                    kind,
                })
            })
            .collect()
    }
}

/// The columns `pieces` take together.
fn pieces_width(pieces: &[(String, Style)]) -> u16 {
    pieces
        .iter()
        .fold(0, |w, (text, _)| w.saturating_add(cols(text)))
}

/// `runs` side by side on row `y` from column `x`.
fn place_runs(
    mut x: u16,
    y: u16,
    runs: Vec<(String, Style, Option<TabBarHitKind>)>,
) -> Vec<BarSegment> {
    runs.into_iter()
        .map(|(text, style, kind)| {
            let rect = Rect::new(x, y, cols(&text), 1);
            x = x.saturating_add(rect.width);
            BarSegment {
                rect,
                text,
                style,
                kind,
            }
        })
        .collect()
}

impl Widget for WorkspaceTabBar<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let area = clip(area, buf);
        if area.width == 0 || area.height == 0 {
            return;
        }
        let p = self.palette;
        buf.set_style(Rect::new(area.x, area.y, area.width, 1), opaque(p.muted));
        let layout = self.layout(area);
        for seg in layout.segments {
            put_text(
                buf,
                seg.rect.x,
                seg.rect.y,
                seg.rect.right(),
                &seg.text,
                seg.style,
            );
        }
        if area.height >= 2 {
            let y = area.y + 1;
            buf.set_string(
                area.x,
                y,
                "─".repeat(usize::from(area.width)),
                opaque(p.border),
            );
            if let Some((ax0, ax1)) = layout.active_span {
                let start = ax0.max(area.x);
                let end = ax1.min(area.right());
                if end > start {
                    buf.set_string(
                        start,
                        y,
                        "━".repeat(usize::from(end - start)),
                        opaque(p.accent),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::str_width;

    fn palette() -> MuxPalette {
        MuxPalette::default()
    }

    fn buffer(w: u16, h: u16) -> Buffer {
        Buffer::empty(Rect::new(0, 0, w, h))
    }

    /// The symbols of the cells `r` covers on `r.y`, joined; wide trailing cells add nothing.
    fn text_at(buf: &Buffer, r: Rect) -> String {
        let mut out = String::new();
        let mut skip = 0;
        for x in r.x..r.right() {
            let symbol = buf[(x, r.y)].symbol();
            if skip > 0 {
                skip -= 1;
            } else {
                out.push_str(symbol);
                skip = str_width(symbol).saturating_sub(1);
            }
        }
        out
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

    #[test]
    fn overflow_window_keeps_active_tab_visible_with_true_indices() {
        let p = palette();
        let area = Rect::new(0, 0, 56, 2);
        for active in [0_usize, 4, 7] {
            let items = tabs_active(8, active);
            let bar = WorkspaceTabBar::new(&items, &p);
            let mut buf = buffer(56, 2);
            bar.render(area, &mut buf);
            let hits = bar.hit_regions(area);
            assert!(
                hits.iter().any(|h| h.kind == TabBarHitKind::Tab(active)),
                "active={active} missing from {hits:?}"
            );
            assert!(
                hits.iter()
                    .any(|h| h.kind == TabBarHitKind::CloseTab(active)),
                "active={active} close missing from {hits:?}"
            );
            for hit in &hits {
                if let TabBarHitKind::Tab(idx) = hit.kind {
                    let expected = fit_cols(&items[idx].name, TAB_MAX_COLS);
                    assert_eq!(text_at(&buf, hit.rect), expected);
                }
            }
            let tab_hit = hits
                .iter()
                .find(|h| h.kind == TabBarHitKind::Tab(active))
                .unwrap();
            let close_hit = hits
                .iter()
                .find(|h| h.kind == TabBarHitKind::CloseTab(active))
                .unwrap();
            for x in tab_hit.rect.x..close_hit.rect.right() {
                assert_eq!(buf[(x, 1)].symbol(), "━", "active={active} col {x}");
            }
        }
    }
}
