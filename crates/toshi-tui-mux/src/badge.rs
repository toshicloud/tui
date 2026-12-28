//! Badges on tabs and slots on the right of the tab bar. What a badge means is the caller's business: the
//! bar only knows its glyph, color and count.

use std::borrow::Cow;

use crate::palette::BadgeTone;

/// The glyph a badge draws.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BadgeGlyph {
    /// The bar's spinner at its current frame ([`crate::WorkspaceTabBar::with_spinner`]).
    Spinner,
    /// Fixed text, one or two columns wide at best.
    Text(Cow<'static, str>),
}

/// A state shown on a tab, before its name, or at the start of a [`RightSlot`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TabBadge {
    /// The glyph.
    pub glyph: BadgeGlyph,
    /// The glyph's color.
    pub tone: BadgeTone,
    /// The glyph's color on the active tab, when it differs from `tone`.
    pub active_tone: Option<BadgeTone>,
    /// How many things the badge stands for; ` (N)` follows the label when it is above 1.
    pub count: usize,
}

impl TabBadge {
    /// A badge drawing `glyph` in `tone`.
    pub fn new(glyph: impl Into<Cow<'static, str>>, tone: BadgeTone) -> Self {
        Self {
            glyph: BadgeGlyph::Text(glyph.into()),
            tone,
            active_tone: None,
            count: 1,
        }
    }

    /// A badge drawing the bar's spinner in `tone`.
    #[must_use]
    pub const fn spinner(tone: BadgeTone) -> Self {
        Self {
            glyph: BadgeGlyph::Spinner,
            tone,
            active_tone: None,
            count: 1,
        }
    }

    /// `count` things are running: a spinner, accented on the active tab.
    #[must_use]
    pub const fn working(count: usize) -> Self {
        Self {
            glyph: BadgeGlyph::Spinner,
            tone: BadgeTone::Text,
            active_tone: Some(BadgeTone::Accent),
            count,
        }
    }

    /// Finished and ready to look at: `✓`.
    #[must_use]
    pub const fn ready() -> Self {
        Self::fixed("✓", BadgeTone::Success)
    }

    /// Stuck or failed: `!`.
    #[must_use]
    pub const fn blocked() -> Self {
        Self::fixed("!", BadgeTone::Error)
    }

    /// Waiting for the user: `●`.
    #[must_use]
    pub const fn attention() -> Self {
        Self::fixed("●", BadgeTone::Warning)
    }

    const fn fixed(glyph: &'static str, tone: BadgeTone) -> Self {
        Self {
            glyph: BadgeGlyph::Text(Cow::Borrowed(glyph)),
            tone,
            active_tone: None,
            count: 1,
        }
    }

    /// This badge standing for `count` things.
    #[must_use]
    pub const fn with_count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    /// This badge with its own color on the active tab.
    #[must_use]
    pub const fn with_active_tone(mut self, tone: BadgeTone) -> Self {
        self.active_tone = Some(tone);
        self
    }

    /// The color name to use on an active or inactive tab.
    pub(crate) fn tone_for(&self, active: bool) -> BadgeTone {
        self.active_tone.filter(|_| active).unwrap_or(self.tone)
    }

    /// The ` (N)` that follows the label, if any.
    pub(crate) fn count_tag(&self) -> Option<String> {
        (self.count > 1).then(|| format!(" ({})", self.count))
    }
}

/// How a [`RightSlot`] competes with the tabs for room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SlotPriority {
    /// Takes room ahead of the tabs. All reserved slots show, or none does when the bar is too narrow to
    /// leave the tabs a comfortable width.
    #[default]
    Reserved,
    /// Takes only the room the tabs left, never shortening or hiding one. Slots show first to last while
    /// they fit, each cut to 24 columns.
    Spare,
}

/// One piece of clickable status at the right of the tab bar, left of the `‹  ›  +` controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RightSlot {
    /// An optional glyph before the label.
    pub badge: Option<TabBadge>,
    /// The text.
    pub label: String,
    /// The text's color.
    pub tone: BadgeTone,
    /// How the slot competes with the tabs for room.
    pub priority: SlotPriority,
}

impl RightSlot {
    /// A reserved slot showing `label` in normal text.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            badge: None,
            label: label.into(),
            tone: BadgeTone::Text,
            priority: SlotPriority::Reserved,
        }
    }

    /// This slot with a glyph before its label.
    #[must_use]
    pub fn with_badge(mut self, badge: TabBadge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// This slot with its label in `tone`.
    #[must_use]
    pub const fn with_tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    /// This slot shown only where the tabs leave room.
    #[must_use]
    pub const fn spare(mut self) -> Self {
        self.priority = SlotPriority::Spare;
        self
    }
}
