//! The blank-slate launcher: what an empty pane shows, a list of things to open in it.

use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::Modifier;
use ratatui_core::widgets::Widget;

use crate::palette::MuxPalette;
use crate::text::{clip, fg, put_text};

/// One thing the launcher can open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherItem {
    /// The key that opens it, if it has one.
    pub shortcut: Option<char>,
    /// Its name.
    pub label: String,
    /// A short description after the name; may be empty.
    pub hint: String,
}

impl LauncherItem {
    /// An item opened with `shortcut`, with no hint.
    pub fn new(shortcut: char, label: impl Into<String>) -> Self {
        Self {
            shortcut: Some(shortcut),
            label: label.into(),
            hint: String::new(),
        }
    }
}

/// Where a launcher draws its rows: `(entry, y)` pairs and the second section's heading row.
struct LauncherLayout {
    rows: Vec<(usize, u16)>,
    section_heading: Option<u16>,
}

/// What an empty pane shows: a heading, the main entries, then an optional second section.
#[derive(Debug, Clone, Copy)]
pub struct BlankSlateLauncher<'a> {
    heading: &'a str,
    items: &'a [LauncherItem],
    section: (&'a str, &'a [LauncherItem]),
    selected: usize,
    palette: &'a MuxPalette,
}

impl<'a> BlankSlateLauncher<'a> {
    /// A launcher listing `items` under `Open a pane`, with entry `selected` highlighted (`items` first,
    /// then the section's in order).
    pub fn new(items: &'a [LauncherItem], selected: usize, palette: &'a MuxPalette) -> Self {
        Self {
            heading: "Open a pane",
            items,
            section: ("", &[]),
            selected,
            palette,
        }
    }

    /// Replaces the heading.
    #[must_use]
    pub fn heading(mut self, heading: &'a str) -> Self {
        self.heading = heading;
        self
    }

    /// Lists `items` in a second section under `heading`; an empty one is not drawn.
    #[must_use]
    pub fn section(mut self, heading: &'a str, items: &'a [LauncherItem]) -> Self {
        self.section = (heading, items);
        self
    }

    /// How many entries the launcher can select.
    pub fn entry_count(&self) -> usize {
        self.items.len() + self.section.1.len()
    }

    /// Top row of the heading inside `area`: leaves 1 blank row above when room permits.
    fn heading_y(area: Rect) -> u16 {
        if area.height >= 4 { area.y + 1 } else { area.y }
    }

    /// Where each entry's row sits in `area`, and the heading above the second section, if it fits.
    /// `render` and `hit_regions` both read this, so they never disagree.
    fn layout(&self, area: Rect) -> LauncherLayout {
        let mut layout = LauncherLayout {
            rows: Vec::new(),
            section_heading: None,
        };
        if area.width == 0 || area.height == 0 {
            return layout;
        }
        let bottom = area.bottom();
        let mut y = Self::heading_y(area).saturating_add(2);
        for entry in 0..self.items.len() {
            if y >= bottom {
                return layout;
            }
            layout.rows.push((entry, y));
            y += 1;
        }
        if self.section.1.is_empty() || y.saturating_add(1) >= bottom {
            return layout;
        }
        y += 1;
        layout.section_heading = Some(y);
        y += 1;
        for i in 0..self.section.1.len() {
            if y >= bottom {
                break;
            }
            layout.rows.push((self.items.len() + i, y));
            y += 1;
        }
        layout
    }

    /// The clickable row of every entry drawn in `area`, as `(entry, rect)` with `entry` as in
    /// [`Self::new`]'s `selected`. Each rect is the full-width row `render` draws, and an entry that
    /// doesn't fit isn't listed.
    pub fn hit_regions(&self, area: Rect) -> Vec<(usize, Rect)> {
        self.layout(area)
            .rows
            .into_iter()
            .map(|(entry, y)| (entry, Rect::new(area.x, y, area.width, 1)))
            .collect()
    }

    fn draw_row(&self, buf: &mut Buffer, area: Rect, y: u16, entry: usize, item: &LauncherItem) {
        let p = self.palette;
        let selected = entry == self.selected;
        let (base, key_style, hint_style) = if selected {
            let s = p.selection_style();
            (s, s, s)
        } else {
            (
                fg(p.fg),
                fg(p.accent).add_modifier(Modifier::BOLD),
                fg(p.muted),
            )
        };
        if selected {
            buf.set_style(Rect::new(area.x, y, area.width, 1), base);
        }
        let key = item
            .shortcut
            .map_or_else(|| "   ".to_owned(), |c| format!("[{c}]"));
        let right = area.right();
        let mut x = put_text(buf, area.x + 2, y, right, &key, key_style);
        x = put_text(buf, x + 1, y, right, &item.label, base);
        if !item.hint.is_empty() {
            put_text(buf, x + 2, y, right, &item.hint, hint_style);
        }
    }
}

impl Widget for BlankSlateLauncher<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let area = clip(area, buf);
        if area.width == 0 || area.height == 0 {
            return;
        }
        let right = area.right();
        let layout = self.layout(area);
        put_text(
            buf,
            area.x + 2,
            Self::heading_y(area),
            right,
            self.heading,
            fg(self.palette.accent).add_modifier(Modifier::BOLD),
        );
        if let Some(y) = layout.section_heading {
            let style = fg(self.palette.muted);
            put_text(buf, area.x + 2, y, right, self.section.0, style);
        }
        let items = self.items.iter().chain(self.section.1);
        for ((entry, y), item) in layout.rows.into_iter().zip(items) {
            self.draw_row(buf, area, y, entry, item);
        }
    }
}
