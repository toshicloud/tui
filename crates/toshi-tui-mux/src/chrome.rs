//! Pane chrome: borders or one-row bars, with a title or stacked-pane tabs on the left and badges on the
//! right. Every color comes from the [`MuxPalette`]; every string is cut to the cells it has.

use std::ops::BitOr;

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Modifier, Style};
use ratatui_core::widgets::Widget;

use crate::palette::MuxPalette;
use crate::text::{clip, cols, fg, opaque, put_text};

/// Who may see or drive a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShareMode {
    /// Only the user.
    UserOnly,
    /// The agent can read it.
    ReadOnly,
    /// The agent can read and drive it.
    AgentShared,
    /// The agent drives it inside a sandbox.
    Sandboxed,
}

impl ShareMode {
    /// The mode's full name; the chrome draws a shorter badge.
    pub const fn label(self) -> &'static str {
        match self {
            Self::UserOnly => "user-only",
            Self::ReadOnly => "read-only",
            Self::AgentShared => "agent-shared",
            Self::Sandboxed => "sandboxed",
        }
    }
}

/// Which of a pane's on/off states show in its chrome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaneChromeFlags(u8);

impl PaneChromeFlags {
    /// No flag.
    pub const NONE: Self = Self(0);
    /// The pane has focus: thin accent border.
    pub const FOCUSED: Self = Self(1);
    /// The pane is locked, so every key but the lock toggle goes to it: shows a `lock` badge.
    pub const LOCKED: Self = Self(1 << 1);
    /// The pane is only observed: shows an `obs` badge, unless the share mode is already read-only.
    pub const OBSERVE: Self = Self(1 << 2);
    /// Suppress box-drawing border lines while keeping the 1-cell margin for stack tabs and status badges.
    pub const BORDERLESS: Self = Self(1 << 3);
    /// Top-only header/hairline row with no side or bottom borders: focused draws an accent hairline.
    pub const TOP_BAR: Self = Self(1 << 4);
    /// Bottom-only bar/hairline row with no top or side borders: focused draws an accent hairline.
    pub const BOTTOM_BAR: Self = Self(1 << 5);
    /// Minimal 1-row top sub-bar (stack tabs left, compact tags right), zero bottom row or hairline.
    pub const SUB_BAR: Self = Self(1 << 6);

    /// Whether every bit of `other` is set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for PaneChromeFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// A pane's border and its header: title or stacked-pane tabs on the left, badges on the right.
#[derive(Debug, Clone, Copy)]
pub struct PaneChrome<'a> {
    title: &'a str,
    stack: &'a [String],
    active: usize,
    share: Option<ShareMode>,
    flags: PaneChromeFlags,
    palette: &'a MuxPalette,
}

impl<'a> PaneChrome<'a> {
    /// Chrome for a pane called `title`, unfocused and with no share-mode badge.
    pub fn new(title: &'a str, palette: &'a MuxPalette) -> Self {
        Self {
            title,
            stack: &[],
            active: 0,
            share: None,
            flags: PaneChromeFlags::NONE,
            palette,
        }
    }

    /// Shows a stack's pane names (`dev-server · Workflows`) in place of the title; `active` is accented.
    #[must_use]
    pub fn stack(mut self, names: &'a [String], active: usize) -> Self {
        self.stack = names;
        self.active = active;
        self
    }

    /// Sets the share-mode badge.
    #[must_use]
    pub fn share_mode(mut self, share: ShareMode) -> Self {
        self.share = Some(share);
        self
    }

    /// Sets the focus, lock and observe flags.
    #[must_use]
    pub fn flags(mut self, flags: PaneChromeFlags) -> Self {
        self.flags = flags;
        self
    }

    /// The cells inside the border; empty when `area` is under 2x2.
    pub fn inner_area(area: Rect) -> Rect {
        if area.width < 2 || area.height < 2 {
            return Rect::new(area.x, area.y, 0, 0);
        }
        Rect::new(area.x + 1, area.y + 1, area.width - 2, area.height - 2)
    }

    /// The cells below a top-only header bar (`PaneChromeFlags::TOP_BAR`); empty when `area` is under 1x2.
    pub fn top_bar_inner_area(area: Rect) -> Rect {
        if area.width == 0 || area.height < 2 {
            return Rect::new(area.x, area.y, 0, 0);
        }
        Rect::new(area.x, area.y + 1, area.width, area.height - 1)
    }

    /// The cells above a bottom-only bar (`PaneChromeFlags::BOTTOM_BAR`); empty when `area` is under 1x2.
    pub fn bottom_bar_inner_area(area: Rect) -> Rect {
        if area.width == 0 || area.height < 2 {
            return Rect::new(area.x, area.y, 0, 0);
        }
        Rect::new(area.x, area.y, area.width, area.height - 1)
    }

    /// Whether a `BOTTOM_BAR` pane needs a 1-row top header (only when stacked > 1 or carrying compact badges).
    pub fn has_top_header(&self) -> bool {
        self.stack.len() > 1 || !self.badges().is_empty()
    }

    /// Inner body area for a `BOTTOM_BAR` pane: reserves 1 bottom hairline row plus 1 top row only
    /// when `has_top_header` is true (stack tabs or non-default badges).
    pub fn split_bar_inner_area(area: Rect, has_top_header: bool) -> Rect {
        let top = u16::from(has_top_header);
        if area.width == 0 || area.height < top + 2 {
            return Rect::new(area.x, area.y, 0, 0);
        }
        Rect::new(area.x, area.y + top, area.width, area.height - top - 1)
    }

    /// Where `render` draws the share-mode badge on `area`'s bar/border; `None` without a visible share
    /// badge or when no badge fits.
    pub fn share_badge_rect(&self, area: Rect) -> Option<Rect> {
        if self.flags.contains(PaneChromeFlags::TOP_BAR)
            || self.flags.contains(PaneChromeFlags::BOTTOM_BAR)
            || self.flags.contains(PaneChromeFlags::SUB_BAR)
        {
            if area.width == 0 || area.height < 2 {
                return None;
            }
            let share = self.share?;
            if share == ShareMode::UserOnly {
                return None;
            }
            let badges = self.badges();
            let x = top_bar_badges_x(area, &badges)?;
            let (first, _) = badges.first()?;
            return Some(Rect::new(x, area.y, cols(first), 1));
        }
        if area.width < 2 || area.height < 2 {
            return None;
        }
        let share = self.share?;
        if share == ShareMode::UserOnly {
            return None;
        }
        let badges = self.badges();
        let x = badges_x(area, &badges)?;
        let (first, _) = badges.first()?;
        Some(Rect::new(x, area.y, cols(first), 1))
    }

    fn badges(&self) -> Vec<(String, Style)> {
        let p = self.palette;
        let mut out = Vec::new();
        let is_read_only = self.share == Some(ShareMode::ReadOnly);
        if let Some(share) = self.share {
            let entry = match share {
                ShareMode::UserOnly => None,
                ShareMode::ReadOnly => Some((" ro ", fg(p.info))),
                ShareMode::AgentShared => Some((" shared ", fg(p.success))),
                ShareMode::Sandboxed => Some((" sandbox ", fg(p.warning))),
            };
            if let Some((label, style)) = entry {
                out.push((label.to_owned(), style));
            }
        }
        if self.flags.contains(PaneChromeFlags::LOCKED) {
            out.push((" lock ".to_owned(), fg(p.warning)));
        }
        if self.flags.contains(PaneChromeFlags::OBSERVE) && !is_read_only {
            out.push((" obs ".to_owned(), fg(p.info)));
        }
        out
    }

    fn draw_stack_tabs(&self, buf: &mut Buffer, x: u16, y: u16, limit: u16) {
        if self.stack.len() <= 1 {
            return;
        }
        let p = self.palette;
        let mut x = put_text(buf, x, y, limit, " ", fg(p.fg));
        for (i, name) in self.stack.iter().enumerate() {
            if i > 0 {
                x = put_text(buf, x, y, limit, " · ", fg(p.muted));
            }
            let style = if i == self.active {
                fg(p.accent)
            } else {
                fg(p.muted)
            };
            x = put_text(buf, x, y, limit, name, style);
        }
        put_text(buf, x, y, limit, " ", fg(p.fg));
    }

    fn draw_title(&self, buf: &mut Buffer, x: u16, y: u16, limit: u16) {
        if self.stack.len() <= 1 && self.title.is_empty() {
            return;
        }
        let p = self.palette;
        let focused = self.flags.contains(PaneChromeFlags::FOCUSED);
        let mut x = put_text(buf, x, y, limit, " ", fg(p.fg));
        if self.stack.len() > 1 {
            for (i, name) in self.stack.iter().enumerate() {
                if i > 0 {
                    x = put_text(buf, x, y, limit, " · ", fg(p.muted));
                }
                let style = if i == self.active {
                    fg(p.accent).add_modifier(Modifier::BOLD)
                } else {
                    fg(p.muted)
                };
                x = put_text(buf, x, y, limit, name, style);
            }
        } else {
            let style = if focused { fg(p.accent) } else { fg(p.muted) };
            x = put_text(buf, x, y, limit, self.title, style);
        }
        put_text(buf, x, y, limit, " ", fg(p.fg));
    }
}

/// The column where `badges` start on `area`'s top border, flush with its right corner; `None` when they
/// do not fit. `area` is at least 2 columns wide.
fn badges_x(area: Rect, badges: &[(String, Style)]) -> Option<u16> {
    let badge_w: u16 = badges.iter().map(|(t, _)| cols(t)).sum();
    (badge_w + 4 <= area.width).then(|| area.right() - 1 - badge_w)
}

/// Right-aligned badge start column on a cornerless `TOP_BAR` header row (`area.x..area.right()`).
fn top_bar_badges_x(area: Rect, badges: &[(String, Style)]) -> Option<u16> {
    let badge_w: u16 = badges.iter().map(|(t, _)| cols(t)).sum();
    (badge_w > 0 && badge_w <= area.width).then(|| area.right().saturating_sub(badge_w))
}

impl Widget for PaneChrome<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let area = clip(area, buf);
        if self.flags.contains(PaneChromeFlags::SUB_BAR) {
            if area.width == 0 || area.height < 2 {
                return;
            }
            let top = area.y;
            let right = area.right();
            let badges = self.badges();
            let mut limit = right;
            if let Some(mut x) = top_bar_badges_x(area, &badges) {
                limit = x;
                for (text, badge_style) in &badges {
                    x = put_text(buf, x, top, right, text, *badge_style);
                }
            }
            self.draw_stack_tabs(buf, area.x, top, limit);
            return;
        }
        if self.flags.contains(PaneChromeFlags::BOTTOM_BAR) {
            if area.width == 0 || area.height < 2 {
                return;
            }
            let focused = self.flags.contains(PaneChromeFlags::FOCUSED);
            let top = area.y;
            let bottom = area.bottom() - 1;
            let right = area.right();
            let badges = self.badges();
            if self.stack.len() > 1 || !badges.is_empty() {
                let mut limit = right;
                if let Some(mut x) = top_bar_badges_x(area, &badges) {
                    limit = x;
                    for (text, badge_style) in &badges {
                        x = put_text(buf, x, top, right, text, *badge_style);
                    }
                }
                self.draw_stack_tabs(buf, area.x, top, limit);
            }
            if focused {
                put_text(
                    buf,
                    area.x,
                    bottom,
                    right,
                    &"━".repeat(usize::from(area.width)),
                    fg(self.palette.accent),
                );
            }
            if !self.title.is_empty() {
                let style = if focused {
                    fg(self.palette.accent)
                } else {
                    fg(self.palette.muted)
                };
                let x = put_text(buf, area.x, bottom, right, " ", fg(self.palette.fg));
                let x = put_text(buf, x, bottom, right, self.title, style);
                put_text(buf, x, bottom, right, " ", fg(self.palette.fg));
            }
            return;
        }
        if self.flags.contains(PaneChromeFlags::TOP_BAR) {
            if area.width == 0 || area.height < 2 {
                return;
            }
            let focused = self.flags.contains(PaneChromeFlags::FOCUSED);
            let top = area.y;
            let right = area.right();
            if focused {
                let style = opaque(self.palette.accent);
                buf.set_string(area.x, top, "━".repeat(usize::from(area.width)), style);
            }
            let badges = self.badges();
            let mut limit = right;
            if let Some(mut x) = top_bar_badges_x(area, &badges) {
                limit = x;
                for (text, badge_style) in &badges {
                    x = put_text(buf, x, top, right, text, *badge_style);
                }
            }
            self.draw_title(buf, area.x, top, limit);
            return;
        }
        if area.width < 2 || area.height < 2 {
            return;
        }
        let focused = self.flags.contains(PaneChromeFlags::FOCUSED);
        let borderless = self.flags.contains(PaneChromeFlags::BORDERLESS);
        let (left, right, top, bottom) = (area.x, area.right() - 1, area.y, area.bottom() - 1);
        if !borderless {
            let style = opaque(if focused {
                self.palette.border_focus
            } else {
                self.palette.border
            });
            let run = "─".repeat(usize::from(area.width - 2));
            buf.set_string(left, top, format!("┌{run}┐"), style);
            buf.set_string(left, bottom, format!("└{run}┘"), style);
            for y in top + 1..bottom {
                buf.set_string(left, y, "│", style);
                buf.set_string(right, y, "│", style);
            }
        }
        let badges = self.badges();
        let mut limit = right;
        if let Some(mut x) = badges_x(area, &badges) {
            limit = x;
            for (text, badge_style) in &badges {
                x = put_text(buf, x, top, right, text, *badge_style);
            }
        }
        self.draw_title(buf, left + 1, top, limit);
    }
}
