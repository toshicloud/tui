//! Smart, stable default tab naming hierarchy for the workspace tab bar.
//!
//! Priority order (strict):
//! 1. **Manual user name (pinned):** Any explicit non-empty stored title (other than unmodified
//!    legacy `"Chat"` or `"Tab <N>"` placeholders unless explicitly pinned in this session), shown
//!    verbatim (ellipsized cleanly to [`TAB_LABEL_MAX_COLS`]).
//! 2. **Auto-generated session title:** If the tab has a chat pane with a non-empty, non-generic
//!    session title (not `"New session"` / `"Chat"`), show it truncated to [`TAB_LABEL_MAX_COLS`].
//! 3. **Folder / repo basename of the tab's working directory:** Derived from the focused/primary
//!    chat or terminal pane's `cwd` (or workspace `cwd` fallback on chat tabs). Duplicate auto-named
//!    basenames are disambiguated cleanly via distinct git branch/worktree suffixes or `· 2`, `· 3`.
//! 4. **Focused pane title:** For non-chat tabs (terminal command, plugin panel like `Files`), use
//!    the focused pane's meaningful title; fall back to `Tab N` (1-based) on an empty launcher tab.

use std::collections::HashMap;
use std::path::Path;

use crate::text::{ellipsize, single_line, str_width};

/// Maximum display columns for a resolved tab label (including `…`).
pub const TAB_LABEL_MAX_COLS: usize = 20;

/// Inline rename input drawn directly inside the tab being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabRenameEdit<'a> {
    /// 0-based index of the tab being renamed.
    pub tab_index: usize,
    /// Current input text.
    pub text: &'a str,
    /// Character cursor offset (`0..=text.chars().count()`).
    pub cursor: usize,
    /// Whether the pre-filled text is currently selected (typing replaces it).
    pub select_all: bool,
}

/// Computes a horizontally scrolled window of `text` fitting within `max_cols` columns while
/// keeping `cursor` (char index) visible, returning `(visible_text, cursor_col_offset)`.
pub(crate) fn rename_window(text: &str, cursor: usize, max_cols: u16) -> (String, u16) {
    let clean = single_line(text);
    let chars: Vec<char> = clean.chars().collect();
    let cur = cursor.min(chars.len());
    let limit = usize::from(max_cols);
    if limit == 0 {
        return (String::new(), 0);
    }
    let widths: Vec<usize> = chars
        .iter()
        .map(|&ch| {
            let mut buf = [0u8; 4];
            str_width(ch.encode_utf8(&mut buf))
        })
        .collect();
    let cur_budget = if cur == chars.len() {
        limit.saturating_sub(1)
    } else {
        limit
    };
    let mut start = 0usize;
    let mut prefix_w: usize = widths[..cur].iter().sum();
    while start < cur && prefix_w > cur_budget {
        prefix_w = prefix_w.saturating_sub(widths[start]);
        start += 1;
    }
    let mut end = cur;
    let mut total_w = prefix_w;
    while end < chars.len() && total_w + widths[end] <= limit {
        total_w += widths[end];
        end += 1;
    }
    let visible: String = chars[start..end].iter().collect();
    let col = u16::try_from(prefix_w)
        .unwrap_or(max_cols)
        .min(max_cols.saturating_sub(1));
    (visible, col)
}

/// Inputs needed to resolve one workspace tab's display label purely.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabNamingInput<'a> {
    /// Stored `TabNode.name` (`""` means auto-named).
    pub stored_title: &'a str,
    /// True when the user explicitly pinned this tab's title during this session (so even `"Chat"`
    /// or `"Tab 1"` is honored verbatim).
    pub pinned_in_session: bool,
    /// 1-based position in the tab bar (used for `"Tab N"` fallback).
    pub index_one_based: usize,
    /// Whether the tab contains at least one chat pane.
    pub has_chat_pane: bool,
    /// Primary/focused chat pane's session title, when known.
    pub session_title: Option<&'a str>,
    /// Working directory of the focused/primary chat or terminal pane (or workspace `cwd` fallback).
    pub cwd: Option<&'a str>,
    /// Optional git worktree or branch name for disambiguating duplicate folder basenames.
    pub git_suffix: Option<&'a str>,
    /// Focused pane's title (used for non-chat tabs like Terminal or Panel).
    pub focused_pane_title: Option<&'a str>,
    /// True when the tab holds only empty launcher pane(s).
    pub is_empty_launcher: bool,
}

/// Returns `true` if `title` is empty or an unmodified legacy default placeholder (`"Chat"` or
/// `"Tab <digits>"`) that should auto-resolve unless explicitly pinned by the user.
pub fn is_legacy_tab_placeholder(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed == "Chat" {
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("Tab ") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

/// Returns `true` if a session title is empty or a generic placeholder that should yield to cwd.
pub fn is_generic_session_title(title: &str) -> bool {
    let trimmed = title.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("new session")
        || trimmed.eq_ignore_ascii_case("chat")
        || trimmed.eq_ignore_ascii_case("new chat")
}

/// Extracts the clean folder / repository basename from a working directory path.
pub fn cwd_basename(cwd: &str) -> Option<&str> {
    let trimmed = cwd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "~" {
        return Some("~");
    }
    let stripped = trimmed.trim_end_matches(['/', '\\']);
    if stripped.is_empty() {
        return trimmed.starts_with('/').then_some("/");
    }
    Path::new(stripped)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .or(Some(stripped))
}

/// Sanitizes `raw` to one clean line, trimming whitespace.
fn clean_line(raw: &str) -> String {
    single_line(raw).trim().to_owned()
}

/// Fits `text` into `max_cols` display columns with trailing `…` when truncated.
fn fit_label(text: &str, max_cols: usize) -> String {
    let cleaned = clean_line(text);
    if str_width(&cleaned) <= max_cols {
        cleaned
    } else {
        ellipsize(&cleaned, max_cols)
    }
}

/// Formats `"{base} · {suffix}"` within `max_cols`, keeping the distinguishing `suffix` intact
/// even when `base` must be ellipsized.
fn format_disambiguated(base: &str, suffix: &str, max_cols: usize) -> String {
    let clean_base = clean_line(base);
    let clean_suffix = clean_line(suffix);
    if clean_suffix.is_empty() {
        return fit_label(&clean_base, max_cols);
    }
    let sep = " · ";
    let full = format!("{clean_base}{sep}{clean_suffix}");
    if str_width(&full) <= max_cols {
        return full;
    }
    let suffix_cap = max_cols.saturating_sub(str_width(sep) + 4).max(1);
    let kept_suffix = if str_width(&clean_suffix) <= suffix_cap {
        clean_suffix
    } else {
        ellipsize(&clean_suffix, suffix_cap)
    };
    let tail = format!("{sep}{kept_suffix}");
    let base_budget = max_cols.saturating_sub(str_width(&tail));
    if base_budget == 0 {
        return fit_label(&kept_suffix, max_cols);
    }
    format!("{}{tail}", ellipsize(&clean_base, base_budget))
}

#[derive(Debug, Clone)]
enum DraftLabel {
    /// Final resolved label (pinned, session title, or focused pane / Tab N fallback).
    Fixed(String),
    /// Auto-named from working-directory basename; participates in duplicate disambiguation.
    Folder {
        base: String,
        git_suffix: Option<String>,
    },
}

/// Resolves display labels for every workspace tab in `inputs` in tab-bar order.
pub fn resolve_tab_labels(inputs: &[TabNamingInput<'_>]) -> Vec<String> {
    let mut drafts: Vec<DraftLabel> = Vec::with_capacity(inputs.len());

    for input in inputs {
        let stored = clean_line(input.stored_title);
        // 1. Manual user name (pinned) — never overwritten by auto-naming.
        if !stored.is_empty() && (input.pinned_in_session || !is_legacy_tab_placeholder(&stored)) {
            drafts.push(DraftLabel::Fixed(fit_label(&stored, TAB_LABEL_MAX_COLS)));
            continue;
        }

        // 2. Auto-generated / custom session title on a chat tab.
        if input.has_chat_pane
            && let Some(title) = input.session_title
            && !is_generic_session_title(title)
        {
            drafts.push(DraftLabel::Fixed(fit_label(title, TAB_LABEL_MAX_COLS)));
            continue;
        }

        // 3. Folder / repo basename of the tab's working directory.
        if !input.is_empty_launcher
            && let Some(base) = input.cwd.and_then(cwd_basename)
        {
            let git_suffix = input.git_suffix.map(clean_line).filter(|s| !s.is_empty());
            drafts.push(DraftLabel::Folder {
                base: clean_line(base),
                git_suffix,
            });
            continue;
        }

        // 4. Focused pane title (for non-chat tabs) or `Tab N` on empty launcher tabs.
        let fallback = if !input.is_empty_launcher
            && let Some(title) = input
                .focused_pane_title
                .map(clean_line)
                .filter(|t| !t.is_empty() && t != "Pane")
        {
            fit_label(&title, TAB_LABEL_MAX_COLS)
        } else {
            format!("Tab {}", input.index_one_based.max(1))
        };
        drafts.push(DraftLabel::Fixed(fallback));
    }

    // Group folder-derived tabs by basename to detect duplicates.
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, draft) in drafts.iter().enumerate() {
        if let DraftLabel::Folder { base, .. } = draft {
            groups.entry(base.clone()).or_default().push(idx);
        }
    }

    let mut out = vec![String::new(); drafts.len()];
    for (idx, draft) in drafts.iter().enumerate() {
        match draft {
            DraftLabel::Fixed(label) => out[idx] = label.clone(),
            DraftLabel::Folder { base, .. } => {
                if groups.get(base).is_none_or(|g| g.len() < 2) {
                    out[idx] = fit_label(base, TAB_LABEL_MAX_COLS);
                }
            }
        }
    }

    // Disambiguate colliding folder-derived tabs: prefer distinct git branch/worktree suffixes,
    // falling back to `· 2`, `· 3` for any tabs that still share the same label.
    for (base, indices) in groups {
        if indices.len() < 2 {
            continue;
        }
        let mut suffix_counts: HashMap<&str, usize> = HashMap::new();
        for &idx in &indices {
            if let DraftLabel::Folder {
                git_suffix: Some(ref suffix),
                ..
            } = drafts[idx]
            {
                *suffix_counts.entry(suffix.as_str()).or_insert(0) += 1;
            }
        }

        let mut candidates: Vec<(usize, String)> = Vec::with_capacity(indices.len());
        for &idx in &indices {
            let candidate = match &drafts[idx] {
                DraftLabel::Folder {
                    git_suffix: Some(suffix),
                    ..
                } if suffix_counts.get(suffix.as_str()) == Some(&1) => {
                    format_disambiguated(&base, suffix, TAB_LABEL_MAX_COLS)
                }
                _ => fit_label(&base, TAB_LABEL_MAX_COLS),
            };
            candidates.push((idx, candidate));
        }

        // Any tabs whose labels still collide receive `· 2`, `· 3`, ...
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (idx, label) in candidates {
            let count = seen.entry(label.clone()).or_insert(0);
            *count += 1;
            out[idx] = if *count == 1 {
                label
            } else {
                format_disambiguated(&base, &count.to_string(), TAB_LABEL_MAX_COLS)
            };
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat_input<'a>(index: usize, stored: &'a str, cwd: Option<&'a str>) -> TabNamingInput<'a> {
        TabNamingInput {
            stored_title: stored,
            pinned_in_session: false,
            index_one_based: index,
            has_chat_pane: true,
            session_title: None,
            cwd,
            git_suffix: None,
            focused_pane_title: Some("Chat"),
            is_empty_launcher: false,
        }
    }

    #[test]
    fn priority_1_manual_pinned_name_wins_over_session_and_cwd() {
        let mut t1 = chat_input(1, "Backend API", Some("/dev/demo-repo"));
        t1.session_title = Some("Fix login race condition");
        let mut t2 = chat_input(2, "Chat", Some("/dev/demo-repo"));
        t2.pinned_in_session = true;
        let mut t3 = chat_input(3, "Tab 3", Some("/dev/other-app"));
        t3.pinned_in_session = true;
        let t4 = chat_input(
            4,
            "A very long manually pinned tab title exceeding twenty cols",
            Some("/dev/x"),
        );

        let labels = resolve_tab_labels(&[t1, t2, t3, t4]);
        assert_eq!(labels[0], "Backend API");
        assert_eq!(labels[1], "Chat");
        assert_eq!(labels[2], "Tab 3");
        assert!(str_width(&labels[3]) <= TAB_LABEL_MAX_COLS);
        assert!(labels[3].ends_with('…'));
    }

    #[test]
    fn priority_2_session_title_wins_over_cwd_when_non_generic() {
        let mut t1 = chat_input(1, "", Some("/dev/demo-repo"));
        t1.session_title = Some("Refactor parser");
        let mut t2 = chat_input(2, "Chat", Some("/dev/other-app"));
        t2.session_title = Some("New session");
        let mut t3 = chat_input(3, "Tab 3", Some("/dev/sample"));
        t3.session_title = Some("Chat");
        let mut t4 = chat_input(4, "", Some("/dev/demo-repo"));
        t4.session_title = Some("Investigate long distributed consensus timeout");

        let labels = resolve_tab_labels(&[t1, t2, t3, t4]);
        assert_eq!(labels[0], "Refactor parser");
        assert_eq!(labels[1], "other-app");
        assert_eq!(labels[2], "sample");
        assert!(str_width(&labels[3]) <= TAB_LABEL_MAX_COLS);
        assert!(labels[3].ends_with('…'));
    }

    #[test]
    fn priority_3_folder_basename_and_duplicate_disambiguation() {
        // Distinct git branch/worktree suffixes disambiguate identical basenames.
        let mut a = chat_input(1, "Chat", Some("/a/demo-repo"));
        a.git_suffix = Some("main");
        let mut b = chat_input(2, "", Some("/b/demo-repo"));
        b.git_suffix = Some("wt-feat");
        let labels = resolve_tab_labels(&[a, b]);
        assert_eq!(labels[0], "demo-repo · main");
        assert!(labels[1].contains("wt-feat"), "got {:?}", labels[1]);
        assert!(str_width(&labels[1]) <= TAB_LABEL_MAX_COLS);

        // Identical or missing git suffixes fall back to `· 2`, `· 3`.
        let c1 = chat_input(1, "Chat", Some("/dev/demo-repo"));
        let c2 = chat_input(2, "", Some("/dev/demo-repo"));
        let c3 = chat_input(3, "", Some("/dev/demo-repo/"));
        let dupes = resolve_tab_labels(&[c1, c2, c3]);
        assert_eq!(dupes, ["demo-repo", "demo-repo · 2", "demo-repo · 3"]);
    }

    #[test]
    fn priority_4_non_chat_focused_pane_title_and_empty_launcher_fallback() {
        let files_tab = TabNamingInput {
            stored_title: "",
            index_one_based: 1,
            focused_pane_title: Some("Files"),
            ..TabNamingInput::default()
        };
        let term_cmd_tab = TabNamingInput {
            stored_title: "",
            index_one_based: 2,
            focused_pane_title: Some("cargo test"),
            ..TabNamingInput::default()
        };
        let empty_tab = TabNamingInput {
            stored_title: "",
            index_one_based: 3,
            focused_pane_title: Some("Pane"),
            is_empty_launcher: true,
            ..TabNamingInput::default()
        };
        let bare_chat_no_cwd = chat_input(4, "Chat", None);

        let labels = resolve_tab_labels(&[files_tab, term_cmd_tab, empty_tab, bare_chat_no_cwd]);
        assert_eq!(labels, ["Files", "cargo test", "Tab 3", "Chat"]);
    }

    #[test]
    fn legacy_placeholder_detection_handles_chat_and_tab_n() {
        assert!(is_legacy_tab_placeholder(""));
        assert!(is_legacy_tab_placeholder("  "));
        assert!(is_legacy_tab_placeholder("Chat"));
        assert!(is_legacy_tab_placeholder("Tab 1"));
        assert!(is_legacy_tab_placeholder("Tab 12"));
        assert!(!is_legacy_tab_placeholder("Tab"));
        assert!(!is_legacy_tab_placeholder("Tab A"));
        assert!(!is_legacy_tab_placeholder("IDE"));
        assert!(!is_legacy_tab_placeholder("Review"));
    }

    #[test]
    fn cwd_basename_handles_root_home_and_trailing_slashes() {
        assert_eq!(cwd_basename("/workspace/dev/demo-repo"), Some("demo-repo"));
        assert_eq!(cwd_basename("/workspace/dev/other-app/"), Some("other-app"));
        assert_eq!(cwd_basename("/"), Some("/"));
        assert_eq!(cwd_basename("~"), Some("~"));
        assert_eq!(cwd_basename(""), None);
    }

    #[test]
    fn new_chat_is_treated_as_generic_session_title() {
        assert!(super::is_generic_session_title("new chat"));
        assert!(super::is_generic_session_title(" New Chat "));
        let mut input = chat_input(1, "Chat", Some("/workspace/demo-repo"));
        input.session_title = Some("New Chat");
        let labels = resolve_tab_labels(&[input]);
        assert_eq!(labels, ["demo-repo"]);
    }
}
