//! The colors the widgets draw with, and the badge tones that name them.

use ratatui_core::style::{Color, Modifier, Style};

/// The WCAG AA contrast ratio for normal text.
const MIN_TEXT_CONTRAST: f64 = 4.5;

/// The colors of the tab bar, pane chrome and launcher.
///
/// [`Default`] is a portable 16-color palette for dark terminals; set the fields from your theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MuxPalette {
    /// The screen background, a candidate for text on a filled chip.
    pub bg: Color,
    /// Normal text.
    pub fg: Color,
    /// The background of the inline rename input.
    pub surface: Color,
    /// Unfocused borders and the tab bar's hairline.
    pub border: Color,
    /// The focused pane's border.
    pub border_focus: Color,
    /// The active tab, focused titles and keys.
    pub accent: Color,
    /// Inactive tabs, separators and hints.
    pub muted: Color,
    /// Failures.
    pub error: Color,
    /// Things that wait for the user.
    pub warning: Color,
    /// Finished work.
    pub success: Color,
    /// Neutral information.
    pub info: Color,
    /// The selected row's background.
    pub selection_bg: Color,
    /// The selected row's text.
    pub selection_fg: Color,
}

impl Default for MuxPalette {
    fn default() -> Self {
        Self {
            bg: Color::Reset,
            fg: Color::White,
            surface: Color::Black,
            border: Color::DarkGray,
            border_focus: Color::Cyan,
            accent: Color::Cyan,
            muted: Color::DarkGray,
            error: Color::Red,
            warning: Color::Yellow,
            success: Color::Green,
            info: Color::Cyan,
            selection_bg: Color::Blue,
            selection_fg: Color::White,
        }
    }
}

impl MuxPalette {
    /// The color `tone` names.
    #[must_use]
    pub const fn tone(&self, tone: BadgeTone) -> Color {
        match tone {
            BadgeTone::Text => self.fg,
            BadgeTone::Accent => self.accent,
            BadgeTone::Muted => self.muted,
            BadgeTone::Info => self.info,
            BadgeTone::Success => self.success,
            BadgeTone::Warning => self.warning,
            BadgeTone::Error => self.error,
            BadgeTone::Custom(color) => color,
        }
    }

    /// The text color for a chip filled with `fill`: for an RGB fill, whichever of [`Self::bg`] and
    /// [`Self::fg`] contrasts more, or pure black or white where neither is RGB or reaches the WCAG AA
    /// ratio; for a named color, black on the bright ones and white otherwise.
    #[must_use]
    pub fn contrast_fg(&self, fill: Color) -> Color {
        let Color::Rgb(r, g, b) = fill else {
            return match fill {
                Color::Yellow
                | Color::LightYellow
                | Color::Cyan
                | Color::LightCyan
                | Color::Green
                | Color::LightGreen
                | Color::White
                | Color::Gray
                | Color::DarkGray => Color::Black,
                _ => Color::White,
            };
        };
        let best = |colors: [Color; 2]| {
            colors
                .into_iter()
                .filter_map(|color| match color {
                    Color::Rgb(cr, cg, cb) => {
                        Some((contrast_ratio((cr, cg, cb), (r, g, b)), color))
                    }
                    _ => None,
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
        };
        best([self.bg, self.fg])
            .filter(|&(ratio, _)| ratio >= MIN_TEXT_CONTRAST)
            .or_else(|| best([Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255)]))
            .map_or(Color::White, |(_, color)| color)
    }

    /// The selected row's style.
    pub(crate) fn selection_style(&self) -> Style {
        Style::new()
            .fg(self.selection_fg)
            .bg(self.selection_bg)
            .add_modifier(Modifier::BOLD)
    }
}

/// Which palette color a badge or slot takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BadgeTone {
    /// [`MuxPalette::fg`].
    #[default]
    Text,
    /// [`MuxPalette::accent`].
    Accent,
    /// [`MuxPalette::muted`].
    Muted,
    /// [`MuxPalette::info`].
    Info,
    /// [`MuxPalette::success`].
    Success,
    /// [`MuxPalette::warning`].
    Warning,
    /// [`MuxPalette::error`].
    Error,
    /// A color outside the palette.
    Custom(Color),
}

/// WCAG relative luminance of an sRGB color.
fn relative_luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG contrast ratio of two sRGB colors, from 1 to 21.
fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip_text_contrasts_with_its_fill() {
        let named = MuxPalette::default();
        assert_eq!(named.contrast_fg(Color::Cyan), Color::Black);
        assert_eq!(named.contrast_fg(Color::Blue), Color::White);
        assert_eq!(
            named.contrast_fg(Color::Rgb(250, 250, 250)),
            Color::Rgb(0, 0, 0)
        );
        let rgb = MuxPalette {
            bg: Color::Rgb(0x1e, 0x1e, 0x2e),
            fg: Color::Rgb(0xcd, 0xd6, 0xf4),
            ..named
        };
        assert_eq!(rgb.contrast_fg(Color::Rgb(0x89, 0xb4, 0xfa)), rgb.bg);
        assert_eq!(rgb.contrast_fg(Color::Rgb(0x10, 0x10, 0x10)), rgb.fg);
        assert!((contrast_ratio((0, 0, 0), (255, 255, 255)) - 21.0).abs() < 1e-9);
    }
}
