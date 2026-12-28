//! Neutral color palette and small text-width helpers built on `ratatui-core`.

use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::text::Line;
use toshi_markdown as md;

pub use toshi_markdown::contrast_ratio;

/// Built-in palette polarity and color depth modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiffPaletteKind {
    /// Default dark truecolor palette.
    #[default]
    Dark,
    /// Light truecolor palette for bright terminals.
    Light,
    /// High-contrast dark truecolor palette targeting WCAG AAA ratios.
    HighContrast,
    /// Portable 16-color ANSI palette with no background fills and reverse-video emphasis.
    Ansi16,
}

/// Colors consumed by inline diffing and [`crate::diff_overlay::DiffOverlayWidget`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffPalette {
    /// Polarity and ANSI-16 mode controlling syntax hues and contrast thresholds.
    pub kind: DiffPaletteKind,
    /// Primary diff pane and chrome background.
    pub bg: Color,
    /// Primary text foreground.
    pub fg: Color,
    /// Header and footer bar background.
    pub surface: Color,
    /// Unfocused pane border and split-column rule color.
    pub border: Color,
    /// Focused pane border color.
    pub border_focus: Color,
    /// Accent color for focus badges and key hints.
    pub accent: Color,
    /// Muted color for gutters, hunk rules, and metadata lines.
    pub muted: Color,
    /// Warning color for modified/renamed status letters, risk badges, and binary notices.
    pub warning: Color,
    /// Background color of the selected sidebar row.
    pub selection_bg: Color,
    /// Foreground color of the selected sidebar row.
    pub selection_fg: Color,
    /// Foreground color for added markers, stats, and status letters.
    pub diff_add: Color,
    /// Foreground color for removed markers, stats, and status letters.
    pub diff_del: Color,
    /// Foreground color for hunk bar labels.
    pub diff_hunk: Color,
    /// Optional line background tint for added rows (`None` keeps terminal default).
    pub diff_add_bg: Option<Color>,
    /// Optional line background tint for removed rows (`None` keeps terminal default).
    pub diff_del_bg: Option<Color>,
    /// Optional intra-line emphasis background tint for added tokens.
    pub diff_add_emph_bg: Option<Color>,
    /// Optional intra-line emphasis background tint for removed tokens.
    pub diff_del_emph_bg: Option<Color>,
}

impl Default for DiffPalette {
    fn default() -> Self {
        Self::dark()
    }
}

impl DiffPalette {
    /// Return the built-in palette for `kind`.
    #[must_use]
    pub const fn for_kind(kind: DiffPaletteKind) -> Self {
        match kind {
            DiffPaletteKind::Dark => Self::dark(),
            DiffPaletteKind::Light => Self::light(),
            DiffPaletteKind::HighContrast => Self::high_contrast(),
            DiffPaletteKind::Ansi16 => Self::ansi16(),
        }
    }

    /// Default dark truecolor palette.
    #[must_use]
    pub const fn dark() -> Self {
        Self {
            kind: DiffPaletteKind::Dark,
            bg: Color::Rgb(0x1e, 0x1e, 0x2e),
            fg: Color::Rgb(0xcd, 0xd6, 0xf4),
            surface: Color::Rgb(0x18, 0x18, 0x25),
            border: Color::Rgb(0x45, 0x47, 0x5a),
            border_focus: Color::Rgb(0x89, 0xb4, 0xfa),
            accent: Color::Rgb(0x89, 0xb4, 0xfa),
            muted: Color::Rgb(0x6c, 0x70, 0x86),
            warning: Color::Rgb(0xf9, 0xe2, 0xaf),
            selection_bg: Color::Rgb(0x31, 0x32, 0x44),
            selection_fg: Color::Rgb(0xcd, 0xd6, 0xf4),
            diff_add: Color::Rgb(0xa6, 0xe3, 0xa1),
            diff_del: Color::Rgb(0xf3, 0x8b, 0xa8),
            diff_hunk: Color::Rgb(0x89, 0xdc, 0xeb),
            diff_add_bg: Some(Color::Rgb(0x1e, 0x33, 0x26)),
            diff_del_bg: Some(Color::Rgb(0x3b, 0x20, 0x25)),
            diff_add_emph_bg: Some(Color::Rgb(0x29, 0x52, 0x38)),
            diff_del_emph_bg: Some(Color::Rgb(0x5c, 0x2a, 0x32)),
        }
    }

    /// Light truecolor palette for bright terminals.
    #[must_use]
    pub const fn light() -> Self {
        Self {
            kind: DiffPaletteKind::Light,
            bg: Color::Rgb(0xef, 0xf1, 0xf5),
            fg: Color::Rgb(0x1e, 0x20, 0x30),
            surface: Color::Rgb(0xe6, 0xe9, 0xef),
            border: Color::Rgb(0x7c, 0x7f, 0x93),
            border_focus: Color::Rgb(0x1e, 0x66, 0xf5),
            accent: Color::Rgb(0x1e, 0x66, 0xf5),
            muted: Color::Rgb(0x5c, 0x5f, 0x77),
            warning: Color::Rgb(0x8a, 0x5a, 0x00),
            selection_bg: Color::Rgb(0xcc, 0xd0, 0xda),
            selection_fg: Color::Rgb(0x1e, 0x20, 0x30),
            diff_add: Color::Rgb(0x1b, 0x7f, 0x37),
            diff_del: Color::Rgb(0xd2, 0x0f, 0x39),
            diff_hunk: Color::Rgb(0x04, 0x78, 0x8c),
            diff_add_bg: Some(Color::Rgb(0xe6, 0xff, 0xed)),
            diff_del_bg: Some(Color::Rgb(0xff, 0xee, 0xf0)),
            diff_add_emph_bg: Some(Color::Rgb(0xac, 0xf2, 0xbd)),
            diff_del_emph_bg: Some(Color::Rgb(0xfd, 0xb8, 0xc7)),
        }
    }

    /// High-contrast dark truecolor palette targeting WCAG AAA readability.
    #[must_use]
    pub const fn high_contrast() -> Self {
        Self {
            kind: DiffPaletteKind::HighContrast,
            bg: Color::Rgb(0x00, 0x00, 0x00),
            fg: Color::Rgb(0xff, 0xff, 0xff),
            surface: Color::Rgb(0x0a, 0x0a, 0x0a),
            border: Color::Rgb(0xb0, 0xb0, 0xb0),
            border_focus: Color::Rgb(0x00, 0xff, 0xff),
            accent: Color::Rgb(0x00, 0xff, 0xff),
            muted: Color::Rgb(0xc0, 0xc0, 0xc0),
            warning: Color::Rgb(0xff, 0xff, 0x00),
            selection_bg: Color::Rgb(0x00, 0x5f, 0x87),
            selection_fg: Color::Rgb(0xff, 0xff, 0xff),
            diff_add: Color::Rgb(0x00, 0xff, 0x87),
            diff_del: Color::Rgb(0xff, 0x66, 0x80),
            diff_hunk: Color::Rgb(0x00, 0xe5, 0xff),
            diff_add_bg: Some(Color::Rgb(0x00, 0x2b, 0x0d)),
            diff_del_bg: Some(Color::Rgb(0x1a, 0x00, 0x03)),
            diff_add_emph_bg: Some(Color::Rgb(0x00, 0x4d, 0x1a)),
            diff_del_emph_bg: Some(Color::Rgb(0x66, 0x00, 0x0c)),
        }
    }

    /// Portable 16-color ANSI palette with no background tints.
    #[must_use]
    pub const fn ansi16() -> Self {
        Self {
            kind: DiffPaletteKind::Ansi16,
            bg: Color::Reset,
            fg: Color::White,
            surface: Color::Black,
            border: Color::DarkGray,
            border_focus: Color::Cyan,
            accent: Color::Cyan,
            muted: Color::DarkGray,
            warning: Color::Yellow,
            selection_bg: Color::Blue,
            selection_fg: Color::White,
            diff_add: Color::Green,
            diff_del: Color::Red,
            diff_hunk: Color::Cyan,
            diff_add_bg: None,
            diff_del_bg: None,
            diff_add_emph_bg: None,
            diff_del_emph_bg: None,
        }
    }

    /// True when this palette uses portable ANSI-16 semantics (no RGB background fills).
    #[must_use]
    pub const fn is_ansi16(&self) -> bool {
        matches!(self.kind, DiffPaletteKind::Ansi16)
    }

    /// Style applied to the selected row in the file-list sidebar.
    #[must_use]
    pub fn selected_style(&self) -> Style {
        Style::new()
            .fg(self.selection_fg)
            .bg(self.selection_bg)
            .add_modifier(Modifier::BOLD)
    }
}

/// Convert a [`toshi_markdown::Color`] emitted by the syntax highlighter into a
/// `ratatui_core::style::Color`.
pub(crate) const fn from_md_color(color: md::Color) -> Color {
    match color {
        md::Color::Default => Color::Reset,
        md::Color::Grey => Color::DarkGray,
        md::Color::Red => Color::Red,
        md::Color::Green => Color::Green,
        md::Color::Yellow => Color::Yellow,
        md::Color::Blue => Color::Blue,
        md::Color::Magenta => Color::Magenta,
        md::Color::Cyan => Color::Cyan,
        md::Color::Black => Color::Black,
        md::Color::White => Color::White,
        md::Color::Indexed(i) => Color::Indexed(i),
        md::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Terminal column width of a single Unicode scalar value.
#[inline]
pub(crate) fn char_width(c: char) -> usize {
    md::char_width(c)
}

/// Terminal column width of `text`.
#[inline]
pub(crate) fn str_width(text: &str) -> usize {
    md::str_width(text)
}

/// Terminal column width of a `ratatui_core::text::Line`.
#[inline]
pub(crate) fn line_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|s| str_width(s.content.as_ref()))
        .sum()
}
