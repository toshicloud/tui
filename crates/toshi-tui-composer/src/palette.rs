//! Neutral styling palette for composer popups, backed directly by `ratatui_core::style::Style`.

use ratatui_core::style::{Color, Modifier, Style};

/// Colors and modifiers used when rendering completion and history-search popups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerPalette {
    /// Header line style.
    pub header: Style,
    /// Muted hint / empty-state / footer style.
    pub muted: Style,
    /// Empty-state message style.
    pub empty: Style,
    /// Unselected row style.
    pub row: Style,
    /// Selected row style.
    pub selected: Style,
    /// Matched character highlight style on an unselected row.
    pub highlight: Style,
    /// Matched character highlight style on the selected row.
    pub selected_highlight: Style,
    /// Secondary detail / badge text style on an unselected row.
    pub detail: Style,
    /// Secondary detail / badge text style on the selected row.
    pub selected_detail: Style,
}

impl Default for ComposerPalette {
    fn default() -> Self {
        Self {
            header: Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            muted: Style::new().fg(Color::Gray),
            empty: Style::new().fg(Color::Gray).add_modifier(Modifier::ITALIC),
            row: Style::default(),
            selected: Style::new()
                .fg(Color::Cyan)
                .add_modifier(Modifier::REVERSED),
            highlight: Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            selected_highlight: Style::new()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
            detail: Style::new().fg(Color::Gray),
            selected_detail: Style::new()
                .fg(Color::Cyan)
                .add_modifier(Modifier::REVERSED),
        }
    }
}
