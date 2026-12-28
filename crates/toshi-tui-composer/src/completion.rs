//! Inline composer completion: `@file` fuzzy workspace mention autocomplete and `/slash` command
//! autocomplete over caller-supplied command groups.
//!
//! All untrusted file paths, command names, and descriptions are sanitized with
//! [`sanitize_display`].

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use ratatui_core::text::{Line, Span};

use crate::fuzzy::fuzzy_match;
use crate::palette::ComposerPalette;
pub use crate::text::sanitize_display;
use crate::text::{push_highlighted_spans, str_width, truncate};

/// Maximum number of workspace files indexed for `@file` completion so huge repos never stall.
pub const MAX_WORKSPACE_FILES: usize = 10_000;

/// Maximum recursion depth for the fallback directory walk when `git ls-files` is unavailable.
const MAX_WALK_DEPTH: usize = 12;

/// Maximum number of rows shown in the inline completion popup.
pub const MAX_VISIBLE_ROWS: usize = 8;

/// Directory names skipped during fallback workspace traversal.
const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    "dist",
    "build",
    ".cache",
];

/// Which completion surface is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    /// `@file` fuzzy workspace mention.
    File,
    /// `/slash` command completion.
    Slash,
}

/// A command definition supplied to [`rank_commands`] or [`rank_command_groups`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandEntry {
    /// Command name without a leading `/` (any leading `/` is trimmed).
    pub name: String,
    /// Optional display label override (for example `"/exit, /quit"` or `"/review <path>"`).
    /// When `None`, formatted as `/{name}` (with `argument_hint` appended if present).
    pub label: Option<String>,
    /// Short description shown beside the command label.
    pub description: String,
    /// Optional origin badge (for example a plugin or source identifier).
    pub badge: Option<String>,
    /// Optional argument hint appended to the default label (for example `"<path>"`).
    pub argument_hint: Option<String>,
    /// Whether accepting the completion appends a trailing space.
    pub append_space: bool,
}

impl CommandEntry {
    /// Construct a minimal command entry with `name` and `description`.
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            ..Self::default()
        }
    }

    /// Set an explicit display label override.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Set an optional origin badge.
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// Set an optional argument hint appended to the default `/{name}` label.
    pub fn with_argument_hint(mut self, hint: impl Into<String>) -> Self {
        self.argument_hint = Some(hint.into());
        self
    }

    /// Set whether accepting this command appends a trailing space.
    pub fn with_append_space(mut self, append_space: bool) -> Self {
        self.append_space = append_space;
        self
    }
}

/// One candidate row in an inline completion popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    /// Text inserted into the editor when accepted (e.g., `@src/app.rs` or `/model`).
    pub insert: String,
    /// Primary display label (sanitized).
    pub label: String,
    /// Secondary detail / description (sanitized).
    pub detail: String,
    /// Optional origin badge (e.g., plugin or source identifier).
    pub badge: Option<String>,
    /// Whether accepting should append a trailing space (e.g., file mentions or commands taking args).
    pub append_space: bool,
    /// Character indices in `label` that matched the fuzzy query.
    pub highlights: Vec<usize>,
}

/// Active inline completion popup state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionPopup {
    /// Whether this is `@file` or `/slash`.
    pub kind: CompletionKind,
    /// Character offset in the editor where the trigger (`@` or `/`) starts.
    pub trigger_start: usize,
    /// Character offset in the editor where the current query ends (the cursor).
    pub trigger_end: usize,
    /// Raw query text after the trigger character.
    pub query: String,
    /// Ranked matching items.
    pub items: Vec<CompletionItem>,
    /// Selected index in `items`.
    pub selected: usize,
}

impl CompletionPopup {
    /// Move selection up, wrapping around.
    pub fn up(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.items.len() - 1
        } else {
            self.selected - 1
        };
    }

    /// Move selection down, wrapping around.
    pub fn down(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.items.len();
    }

    /// Currently selected item, if any.
    pub fn selected_item(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }

    /// Render the inline popup as lines using [`ComposerPalette::default`].
    pub fn lines(&self, width: usize) -> Vec<Line<'static>> {
        self.lines_with_palette(width, &ComposerPalette::default())
    }

    /// Render the inline popup as lines using `palette`.
    pub fn lines_with_palette(
        &self,
        width: usize,
        palette: &ComposerPalette,
    ) -> Vec<Line<'static>> {
        if width < 8 {
            return Vec::new();
        }
        let header_title = match self.kind {
            CompletionKind::File => {
                if self.query.is_empty() {
                    " @file — workspace files (↑/↓ · Tab/Enter · Esc)".to_owned()
                } else {
                    format!(
                        " @file: {} (↑/↓ · Tab/Enter · Esc)",
                        sanitize_display(&self.query)
                    )
                }
            }
            CompletionKind::Slash => {
                if self.query.is_empty() {
                    " /commands (↑/↓ · Tab/Enter · Esc)".to_owned()
                } else {
                    format!(
                        " /{} (↑/↓ · Tab/Enter · Esc)",
                        sanitize_display(&self.query)
                    )
                }
            }
        };

        let mut out = Vec::new();
        out.push(Line::styled(truncate(&header_title, width), palette.header));

        if self.items.is_empty() {
            out.push(Line::styled(
                truncate("   (no matches)", width),
                palette.empty,
            ));
            return out;
        }

        let total = self.items.len();
        let window = total.min(MAX_VISIBLE_ROWS);
        let selected = self.selected.min(total - 1);
        let start = if selected >= window {
            selected + 1 - window
        } else {
            0
        };
        let end = (start + window).min(total);

        // Compute label column width for neat alignment in slash mode.
        let label_col = match self.kind {
            CompletionKind::Slash => self.items[start..end]
                .iter()
                .map(|it| str_width(&it.label))
                .max()
                .unwrap_or(10)
                .clamp(10, (width / 2).max(10)),
            CompletionKind::File => width.saturating_sub(4),
        };

        for (offset, item) in self.items.iter().enumerate().skip(start).take(window) {
            let is_sel = offset == selected;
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
            let detail_style = if is_sel {
                palette.selected_detail
            } else {
                palette.detail
            };

            let mut spans = Vec::new();
            let prefix = if is_sel { " ▸ " } else { "   " };
            spans.push(Span::styled(prefix, row_style));

            let max_label_w = width.saturating_sub(3);
            let shown_label = truncate(&item.label, max_label_w);
            push_highlighted_spans(
                &mut spans,
                &shown_label,
                &item.highlights,
                row_style,
                hl_style,
            );

            let used = 3 + str_width(&shown_label);
            if !item.detail.is_empty() && width > used + 4 {
                let pad = label_col.saturating_sub(str_width(&shown_label)) + 2;
                let avail = width.saturating_sub(used + pad);
                if avail >= 4 {
                    spans.push(Span::styled(" ".repeat(pad), row_style));
                    let mut desc = item.detail.clone();
                    if let Some(badge) = &item.badge {
                        desc = format!("[{badge}] {desc}");
                    }
                    spans.push(Span::styled(truncate(&desc, avail), detail_style));
                }
            } else if let Some(badge) = &item.badge
                && width > used + 4
            {
                let avail = width.saturating_sub(used + 2);
                if avail >= 4 {
                    spans.push(Span::styled("  ", row_style));
                    spans.push(Span::styled(
                        truncate(&format!("[{badge}]"), avail),
                        detail_style,
                    ));
                }
            }
            out.push(Line::from(spans));
        }

        if total > window {
            out.push(Line::styled(
                truncate(&format!("   … {}/{} matches", selected + 1, total), width),
                palette.muted,
            ));
        }
        out
    }
}

/// Detect whether the editor cursor is currently inside a `@file` or `/slash` completion trigger.
///
/// Returns `(kind, trigger_start_char, trigger_end_char, query_without_sigil)`.
pub fn detect_trigger(text: &str, cursor: usize) -> Option<(CompletionKind, usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    if cursor == 0 {
        return None;
    }

    // 1. Check `/slash` at column 0 of line 0, before any whitespace.
    if chars[0] == '/' && !chars[..cursor].iter().any(|c| c.is_whitespace()) {
        let query: String = chars[1..cursor].iter().collect();
        return Some((CompletionKind::Slash, 0, cursor, query));
    }

    // 2. Check `@file` token ending at cursor: walk back until whitespace or `@`.
    let mut i = cursor;
    while i > 0 {
        let ch = chars[i - 1];
        if ch.is_whitespace() {
            return None;
        }
        if ch == '@' {
            // Require `@` to be at start of input or preceded by whitespace or opening punctuation.
            let boundary_ok = i == 1
                || chars[i - 2].is_whitespace()
                || matches!(chars[i - 2], '(' | '[' | '{' | '"' | '\'' | ',');
            if !boundary_ok {
                return None;
            }
            let query: String = chars[i..cursor].iter().collect();
            return Some((CompletionKind::File, i - 1, cursor, query));
        }
        i -= 1;
    }
    None
}

/// Build ranked `@file` completion items for `query` over `files`.
pub fn rank_files(query: &str, files: &[String]) -> Vec<CompletionItem> {
    if query.is_empty() {
        return files
            .iter()
            .take(MAX_VISIBLE_ROWS * 4)
            .map(|path| {
                let label = sanitize_display(path);
                CompletionItem {
                    insert: format!("@{label}"),
                    label,
                    detail: String::new(),
                    badge: None,
                    append_space: true,
                    highlights: Vec::new(),
                }
            })
            .collect();
    }

    let mut ranked: Vec<(i32, usize, String, Vec<usize>)> = Vec::new();
    for (idx, path) in files.iter().enumerate() {
        let clean = sanitize_display(path);
        if let Some(m) = fuzzy_match(query, &clean) {
            // Slight bonus for matching the basename directly.
            let bonus = clean
                .rsplit('/')
                .next()
                .and_then(|base| fuzzy_match(query, base))
                .map_or(0, |bm| (bm.score / 4).min(30));
            ranked.push((m.score + bonus, idx, clean, m.indices));
        }
    }
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.2.len().cmp(&b.2.len()))
            .then_with(|| a.1.cmp(&b.1))
    });
    ranked
        .into_iter()
        .take(64)
        .map(|(_, _, label, highlights)| CompletionItem {
            insert: format!("@{label}"),
            label,
            detail: String::new(),
            badge: None,
            append_space: true,
            highlights,
        })
        .collect()
}

/// Build ranked `/slash` completion items for `query` over a single list of commands.
pub fn rank_commands(query: &str, commands: &[CommandEntry]) -> Vec<CompletionItem> {
    rank_command_groups(query, &[commands])
}

/// Build ranked `/slash` completion items for `query` across ordered command groups.
///
/// Deduplication is case-insensitive by trimmed command name so earlier groups take precedence
/// and are never shadowed by later groups.
pub fn rank_command_groups(query: &str, groups: &[&[CommandEntry]]) -> Vec<CompletionItem> {
    struct Entry {
        name: String,
        label: String,
        detail: String,
        badge: Option<String>,
        append_space: bool,
    }

    let mut entries: Vec<Entry> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for group in groups {
        for cmd in *group {
            let bare = sanitize_display(cmd.name.trim().trim_start_matches('/'));
            if bare.is_empty() || !seen.insert(bare.to_ascii_lowercase()) {
                continue;
            }
            let label = match &cmd.label {
                Some(override_label) => sanitize_display(override_label),
                None => match &cmd.argument_hint {
                    Some(hint) => {
                        let clean_hint = sanitize_display(hint.trim());
                        if clean_hint.is_empty() {
                            format!("/{bare}")
                        } else {
                            format!("/{bare} {clean_hint}")
                        }
                    }
                    None => format!("/{bare}"),
                },
            };
            let badge = cmd
                .badge
                .as_deref()
                .map(sanitize_display)
                .filter(|b| !b.is_empty());
            entries.push(Entry {
                name: bare,
                label,
                detail: sanitize_display(&cmd.description),
                badge,
                append_space: cmd.append_space,
            });
        }
    }

    if query.is_empty() {
        return entries
            .into_iter()
            .map(|e| CompletionItem {
                insert: format!("/{}", e.name),
                label: e.label,
                detail: e.detail,
                badge: e.badge,
                append_space: e.append_space,
                highlights: Vec::new(),
            })
            .collect();
    }

    let query_lower = query.to_lowercase();
    let mut ranked: Vec<(i32, usize, CompletionItem)> = Vec::new();
    for (idx, e) in entries.into_iter().enumerate() {
        let name_match = fuzzy_match(query, &e.name);
        let detail_hit = e.detail.to_lowercase().contains(&query_lower);
        let (score, highlights) = match name_match {
            Some(m) => {
                // Exact match gets a decisive bonus so `/mode` always outranks `/model`.
                let exact_bonus = if e.name.eq_ignore_ascii_case(query) {
                    200
                } else {
                    0
                };
                // Offset highlight indices by 1 because `label` starts with `/`.
                let hi = m.indices.into_iter().map(|i| i + 1).collect();
                (m.score + exact_bonus, hi)
            }
            None if detail_hit => (-20, Vec::new()),
            None => continue,
        };
        ranked.push((
            score,
            idx,
            CompletionItem {
                insert: format!("/{}", e.name),
                label: e.label,
                detail: e.detail,
                badge: e.badge,
                append_space: e.append_space,
                highlights,
            },
        ));
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, item)| item).collect()
}
/// Discover workspace-relative files for `@file` completion.
///
/// Prefers `git ls-files --cached --others --exclude-standard -z` (fast and `.gitignore`-aware).
/// Falls back to a bounded directory walk when `cwd` is not a git repository or `git` fails.
/// Always capped at [`MAX_WORKSPACE_FILES`].
pub fn list_workspace_files(cwd: &Path) -> Vec<String> {
    if !cwd.is_dir() {
        return Vec::new();
    }
    if let Some(files) = git_ls_files(cwd) {
        return files;
    }
    walk_workspace_files(cwd)
}

/// Git config overrides applied to `git ls-files` both as `-c` arguments and as appended `GIT_CONFIG_*` entries,
/// so neither a repository's config nor an inherited `GIT_CONFIG_*` entry can run a command (CVE-2026-45033).
const GIT_LS_OVERRIDES: [(&str, &str); 7] = [
    ("core.fsmonitor", "false"),
    ("safe.bareRepository", "explicit"),
    ("core.hooksPath", "/dev/null"),
    ("core.sshCommand", "/bin/false"),
    ("diff.external", ""),
    ("credential.helper", ""),
    ("protocol.ext.allow", "never"),
];

/// Environment variables that would redirect `git` away from `cwd`'s own repository.
const GIT_REDIRECT_ENV: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_SUPER_PREFIX",
];

fn git_ls_files(cwd: &Path) -> Option<Vec<String>> {
    use std::io::BufReader;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    const MAX_GIT_STDOUT_BYTES: usize = 4 * 1024 * 1024;
    const GIT_LS_TIMEOUT: Duration = Duration::from_secs(3);

    let mut cmd = Command::new("git");
    for (key, value) in GIT_LS_OVERRIDES {
        cmd.arg("-c").arg(format!("{key}={value}"));
    }
    let inherited = std::env::var_os("GIT_CONFIG_COUNT")
        .and_then(|count| {
            count
                .to_str()
                .and_then(|count| count.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);
    for (offset, (key, value)) in GIT_LS_OVERRIDES.iter().enumerate() {
        let index = inherited + offset;
        cmd.env(format!("GIT_CONFIG_KEY_{index}"), key);
        cmd.env(format!("GIT_CONFIG_VALUE_{index}"), value);
    }
    cmd.env(
        "GIT_CONFIG_COUNT",
        (inherited + GIT_LS_OVERRIDES.len()).to_string(),
    );
    for var in GIT_REDIRECT_ENV {
        cmd.env_remove(var);
    }
    let mut child = cmd
        .args([
            "--no-optional-locks",
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "/bin/false")
        .env("GIT_ASKPASS", "/bin/false")
        .env("GIT_PAGER", "cat")
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let child_slot = Arc::new(Mutex::new(Some(child)));
    let child_bg = Arc::clone(&child_slot);
    let done = Arc::new(AtomicBool::new(false));
    let done_bg = Arc::clone(&done);
    let deadline = Instant::now() + GIT_LS_TIMEOUT;
    // Bounded watchdog kills `Child` under mutex (zero PID-reuse race, cross-platform, no subprocess).
    std::thread::spawn(move || {
        let step = Duration::from_millis(50);
        while !done_bg.load(Ordering::Acquire) {
            if Instant::now() >= deadline {
                let mut guard = child_bg.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(c) = guard.as_mut() {
                    let _ = c.kill();
                }
                return;
            }
            std::thread::sleep(step);
        }
    });

    let reader = BufReader::new(stdout);
    let (mut files, hit_cap) =
        read_nul_paths_bounded(reader, MAX_GIT_STDOUT_BYTES, MAX_WORKSPACE_FILES, deadline);
    done.store(true, Ordering::Release);
    let child = child_slot
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let status = child.and_then(|mut c| {
        if hit_cap {
            let _ = c.kill();
        }
        c.wait().ok()
    });
    if !hit_cap && !status.is_some_and(|s| s.success()) {
        return None;
    }
    files.sort();
    files.dedup();
    Some(files)
}

/// Read NUL-terminated paths up to `max_bytes` / `max_files` / `deadline`, dropping any truncated
/// partial record that did not terminate with a NUL byte before the byte cap or EOF.
fn read_nul_paths_bounded<R: std::io::BufRead>(
    mut reader: R,
    max_bytes: usize,
    max_files: usize,
    deadline: std::time::Instant,
) -> (Vec<String>, bool) {
    use std::io::{BufRead, Read};

    let mut files = Vec::new();
    let mut record = Vec::new();
    let mut total_bytes = 0usize;
    let mut hit_cap = false;
    loop {
        if std::time::Instant::now() >= deadline || total_bytes >= max_bytes {
            hit_cap = true;
            break;
        }
        record.clear();
        let remaining = max_bytes - total_bytes;
        let Ok(n) = reader
            .by_ref()
            .take(remaining as u64)
            .read_until(0, &mut record)
        else {
            break;
        };
        if n == 0 {
            break;
        }
        total_bytes = total_bytes.saturating_add(n);
        if record.last() == Some(&0) {
            record.pop();
        } else {
            // Hit the byte cap or stream EOF mid-path without a NUL terminator: drop the
            // truncated partial path rather than surfacing a broken entry.
            if total_bytes >= max_bytes {
                hit_cap = true;
            }
            break;
        }
        if !record.is_empty()
            && let Ok(path) = std::str::from_utf8(&record)
        {
            files.push(path.to_owned());
        }
        if files.len() >= max_files || total_bytes >= max_bytes {
            hit_cap = true;
            break;
        }
    }
    (files, hit_cap)
}

fn walk_workspace_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_WALK_DEPTH || out.len() >= MAX_WORKSPACE_FILES {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<std::path::PathBuf> =
            entries.filter_map(Result::ok).map(|e| e.path()).collect();
        children.sort();
        for path in children {
            if out.len() >= MAX_WORKSPACE_FILES {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            // Never follow symlinks during fallback walk to prevent loops and escapes.
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if meta.is_dir() {
                if IGNORED_DIRS.contains(&name) {
                    continue;
                }
                stack.push((path, depth + 1));
            } else if meta.is_file()
                && let Ok(rel) = path.strip_prefix(root)
                && let Some(rel_str) = rel.to_str()
            {
                let normalized = rel_str.replace('\\', "/");
                out.push(normalized);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests;
