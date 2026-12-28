use ratatui_core::text::{Line, Span};

use super::{History, MAX_SEARCH_ROWS};
use crate::fuzzy::fuzzy_match;
use crate::palette::ComposerPalette;
use crate::text::{push_highlighted_spans, sanitize_display, truncate};

/// A single match inside [`HistorySearch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryMatch {
    /// Original prompt text.
    pub text: String,
    /// Single-line sanitized preview.
    pub preview: String,
    /// Highlighted character indices in `preview`.
    pub highlights: Vec<usize>,
}

/// Interactive `Ctrl+R` reverse-incremental history search overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistorySearch {
    /// Current search query.
    pub query: String,
    /// Draft saved when search started so `Esc` restores it.
    pub original_draft: String,
    /// Matched history entries, newest/best first.
    pub matches: Vec<HistoryMatch>,
    /// Selected index in `matches`.
    pub selected: usize,
}

impl HistorySearch {
    /// Open reverse-incremental search over `history`, saving `original_draft`.
    pub fn open(history: &History, original_draft: String) -> Self {
        let mut s = Self {
            query: String::new(),
            original_draft,
            matches: Vec::new(),
            selected: 0,
        };
        s.refresh(history);
        s
    }

    /// Append a character to the search query and re-rank.
    pub fn push(&mut self, c: char, history: &History) {
        self.query.push(c);
        self.selected = 0;
        self.refresh(history);
    }

    /// Delete the last character of the search query and re-rank.
    pub fn pop(&mut self, history: &History) {
        self.query.pop();
        self.selected = 0;
        self.refresh(history);
    }

    /// Cycle to the next older match (`Ctrl+R` or `Up`).
    pub fn older(&mut self) {
        if !self.matches.is_empty() {
            self.selected = (self.selected + 1) % self.matches.len();
        }
    }

    /// Cycle to the next newer match (`Down`).
    pub fn newer(&mut self) {
        if !self.matches.is_empty() {
            self.selected = if self.selected == 0 {
                self.matches.len() - 1
            } else {
                self.selected - 1
            };
        }
    }

    /// Currently selected history entry, if any.
    pub fn selected_text(&self) -> Option<&str> {
        self.matches.get(self.selected).map(|m| m.text.as_str())
    }

    fn refresh(&mut self, history: &History) {
        self.matches.clear();
        let entries = history.entries();
        if self.query.is_empty() {
            // Most recent first.
            for text in entries.iter().rev() {
                self.matches.push(HistoryMatch {
                    text: text.clone(),
                    preview: sanitize_display(text),
                    highlights: Vec::new(),
                });
            }
            return;
        }

        // Rank by fuzzy match score, breaking ties by recency (newest first).
        let mut ranked: Vec<(i32, usize, HistoryMatch)> = Vec::new();
        for (rev_idx, text) in entries.iter().rev().enumerate() {
            let preview = sanitize_display(text);
            if let Some(m) = fuzzy_match(&self.query, &preview) {
                ranked.push((
                    m.score,
                    rev_idx,
                    HistoryMatch {
                        text: text.clone(),
                        preview,
                        highlights: m.indices,
                    },
                ));
            }
        }
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        self.matches = ranked.into_iter().map(|(_, _, m)| m).collect();
        if self.selected >= self.matches.len() {
            self.selected = 0;
        }
    }

    /// Render the `Ctrl+R` reverse-search overlay lines using [`ComposerPalette::default`].
    pub fn lines(&self, width: usize) -> Vec<Line<'static>> {
        self.lines_with_palette(width, &ComposerPalette::default())
    }

    /// Render the `Ctrl+R` reverse-search overlay lines using `palette`.
    pub fn lines_with_palette(
        &self,
        width: usize,
        palette: &ComposerPalette,
    ) -> Vec<Line<'static>> {
        if width < 8 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let header = format!(
            " (reverse-i-search)`{}': (Ctrl+R/↑/↓ · Enter · Esc)",
            sanitize_display(&self.query)
        );
        out.push(Line::styled(truncate(&header, width), palette.header));

        if self.matches.is_empty() {
            out.push(Line::styled(
                truncate("   (no matching history)", width),
                palette.empty,
            ));
            return out;
        }

        let total = self.matches.len();
        let window = total.min(MAX_SEARCH_ROWS);
        let start = if self.selected >= window {
            self.selected + 1 - window
        } else {
            0
        };

        for (idx, item) in self.matches.iter().enumerate().skip(start).take(window) {
            let is_sel = idx == self.selected;
            let row_style = if is_sel {
                palette.selected
            } else {
                palette.row
            };
            let hl_style = if is_sel {
                palette.selected_highlight
            } else {
                palette.highlight
            };
            let prefix = if is_sel { " ▸ " } else { "   " };
            let shown = truncate(&item.preview, width.saturating_sub(3));
            let mut spans = vec![Span::styled(prefix, row_style)];
            push_highlighted_spans(&mut spans, &shown, &item.highlights, row_style, hl_style);
            out.push(Line::from(spans));
        }

        if total > window {
            out.push(Line::styled(
                truncate(
                    &format!("   … {}/{} history entries", self.selected + 1, total),
                    width,
                ),
                palette.muted,
            ));
        }
        out
    }
}
