//! Color resolution: a terminal [`Color`] as exact RGB, and the contrast between two of them.

use ratatui_core::style::{Color, Modifier, Style};

/// An 8-bit sRGB triple.
pub type Rgb = (u8, u8, u8);

/// Share of the foreground kept by dim text.
const DIM_FG_SHARE: f64 = 0.55;

/// The ANSI slots 0..16 as a typical terminal draws them.
const ANSI16: [Rgb; 16] = [
    (0, 0, 0),
    (205, 49, 49),
    (13, 188, 121),
    (229, 229, 16),
    (36, 114, 200),
    (188, 63, 188),
    (17, 168, 205),
    (229, 229, 229),
    (102, 102, 102),
    (241, 76, 76),
    (35, 209, 139),
    (245, 245, 67),
    (59, 142, 234),
    (214, 112, 214),
    (41, 184, 219),
    (255, 255, 255),
];

/// The levels of the 6x6x6 color cube.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// Turns terminal colors into RGB for the exporters and audits.
///
/// Implement it for a theme to export with the theme's own colors, or use [`AnsiPalette`].
pub trait RgbResolver {
    /// The RGB of `color`, or `None` for one the terminal decides ([`Color::Reset`]), which then takes
    /// [`default_fg`](Self::default_fg) or [`default_bg`](Self::default_bg).
    fn resolve(&self, color: Color) -> Option<Rgb>;

    /// The foreground of a cell that sets none.
    fn default_fg(&self) -> Rgb;

    /// The background of a cell that sets none, and of the page around the buffer.
    fn default_bg(&self) -> Rgb;

    /// The color of the cursor cell.
    fn cursor(&self) -> Rgb {
        self.default_fg()
    }

    /// The RGB of `color` as a foreground.
    fn fg(&self, color: Color) -> Rgb {
        self.resolve(color).unwrap_or_else(|| self.default_fg())
    }

    /// The RGB of `color` as a background.
    fn bg(&self, color: Color) -> Rgb {
        self.resolve(color).unwrap_or_else(|| self.default_bg())
    }
}

/// Which of the 16 ANSI slots the named colors stand for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NamedColors {
    /// As Ratatui's own backends send them: `Red` is slot 1 and `LightRed` slot 9.
    #[default]
    Standard,
    /// `Red` to `Cyan` share the bright slots 9 to 14 with their `Light` forms, for applications whose painter
    /// sends them so.
    Bright,
}

impl NamedColors {
    /// The ANSI slot of a named color; `None` for [`Color::Reset`], [`Color::Indexed`] and [`Color::Rgb`].
    pub fn slot(self, color: Color) -> Option<u8> {
        let normal = match self {
            NamedColors::Standard => 0,
            NamedColors::Bright => 8,
        };
        Some(match color {
            Color::Black => 0,
            Color::Red => normal + 1,
            Color::Green => normal + 2,
            Color::Yellow => normal + 3,
            Color::Blue => normal + 4,
            Color::Magenta => normal + 5,
            Color::Cyan => normal + 6,
            Color::Gray => 7,
            Color::DarkGray => 8,
            Color::LightRed => 9,
            Color::LightGreen => 10,
            Color::LightYellow => 11,
            Color::LightBlue => 12,
            Color::LightMagenta => 13,
            Color::LightCyan => 14,
            Color::White => 15,
            Color::Reset | Color::Indexed(_) | Color::Rgb(..) => return None,
        })
    }
}

/// A self-contained [`RgbResolver`]: 16 ANSI colors, the xterm-256 table above them, and default colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnsiPalette {
    /// The RGB of the ANSI slots 0 to 15.
    pub ansi16: [Rgb; 16],
    /// The default foreground.
    pub fg: Rgb,
    /// The default background.
    pub bg: Rgb,
    /// The cursor cell.
    pub cursor: Rgb,
    /// Which slots the named colors stand for.
    pub named: NamedColors,
}

impl AnsiPalette {
    /// Light text on a dark page; the default.
    pub const DARK: Self = Self::with_defaults((230, 232, 236), (17, 19, 24));
    /// Dark text on a light page.
    pub const LIGHT: Self = Self::with_defaults((24, 28, 36), (250, 250, 252));
    /// White text on a black page.
    pub const HIGH_CONTRAST: Self = Self::with_defaults((255, 255, 255), (0, 0, 0));

    /// The usual 16 ANSI colors with these default colors, and the cursor in the foreground color.
    pub const fn with_defaults(fg: Rgb, bg: Rgb) -> Self {
        Self {
            ansi16: ANSI16,
            fg,
            bg,
            cursor: fg,
            named: NamedColors::Standard,
        }
    }

    /// The RGB of xterm-256 slot `i`.
    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi16[usize::from(i)],
            16..=231 => {
                let n = usize::from(i - 16);
                (
                    CUBE_LEVELS[n / 36],
                    CUBE_LEVELS[(n / 6) % 6],
                    CUBE_LEVELS[n % 6],
                )
            }
            232..=255 => {
                let level = 8 + 10 * (i - 232);
                (level, level, level)
            }
        }
    }
}

impl Default for AnsiPalette {
    fn default() -> Self {
        Self::DARK
    }
}

impl RgbResolver for AnsiPalette {
    fn resolve(&self, color: Color) -> Option<Rgb> {
        match color {
            Color::Rgb(r, g, b) => Some((r, g, b)),
            Color::Indexed(i) => Some(self.indexed(i)),
            named => self.named.slot(named).map(|slot| self.indexed(slot)),
        }
    }

    fn default_fg(&self) -> Rgb {
        self.fg
    }

    fn default_bg(&self) -> Rgb {
        self.bg
    }

    fn cursor(&self) -> Rgb {
        self.cursor
    }
}

/// `a` mixed toward `b`: `share` of `a`, the rest `b`.
pub fn blend(a: Rgb, b: Rgb, share: f64) -> Rgb {
    let mix = |x: u8, y: u8| {
        let v = f64::from(x) * share + f64::from(y) * (1.0 - share);
        v.round().clamp(0.0, 255.0) as u8
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// The `(foreground, background)` a cell with `style` shows: swapped when reversed, with the foreground faded
/// toward the background when dim.
pub fn cell_colors<R: RgbResolver + ?Sized>(style: Style, colors: &R) -> (Rgb, Rgb) {
    let mut fg = colors.fg(style.fg.unwrap_or(Color::Reset));
    let mut bg = colors.bg(style.bg.unwrap_or(Color::Reset));
    if style.add_modifier.contains(Modifier::REVERSED) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.add_modifier.contains(Modifier::DIM) {
        fg = blend(fg, bg, DIM_FG_SHARE);
    }
    (fg, bg)
}

/// `#rrggbb`.
pub fn rgb_to_hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

/// WCAG 2.x relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(rgb: Rgb) -> f64 {
    fn linearize(channel: u8) -> f64 {
        let s = f64::from(channel) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linearize(rgb.0) + 0.7152 * linearize(rgb.1) + 0.0722 * linearize(rgb.2)
}

/// WCAG contrast ratio between two colors, in `[1.0, 21.0]`.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}
