//! Pure diff entry representation, splitting, semantic sorting, backend merging, and sanitization.

use similar::TextDiff;
use toshi_text_sanitize::sanitize_terminal_text;

use crate::inline_diff::{is_diff_addition, is_diff_deletion};

use super::review::{
    BackendDiffUpdate, FileStatus, FileTier, ReviewBadge, ReviewBadgeKind, classify_file_tier,
    deleted_file_badges, detect_file_status, detect_risk_badges, is_auto_folded_path,
};

/// Most diff rows rendered per file; longer diffs and before/after pairs are truncated.
pub const MAX_DIFF_LINES: usize = 10_000;

/// Maximum combined byte size of `old + new` in [`FileDiffEntry::from_before_after`].
const MAX_BEFORE_AFTER_BYTES: usize = 2 * 1024 * 1024;

/// Which pane currently holds keyboard focus inside [`super::DiffOverlayState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffPaneFocus {
    /// Left sidebar listing modified files and their `+N/-M` line stats.
    #[default]
    FileList,
    /// Right hunk viewer displaying unified or split diffs with inline word highlights.
    HunkView,
}

/// Outcome of handling a key event or input action in [`super::DiffOverlayState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffOverlayAction {
    /// Input was handled; overlay stays open.
    Handled,
    /// Input was ignored by the overlay.
    Ignored,
    /// User requested closing the overlay (`Esc` or `q`).
    Close,
}

/// One file's unified diff summary shown in the diff-review overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiffEntry {
    /// Workspace-relative or display file path (sanitized on render).
    pub path: String,
    /// Unified diff text for this file.
    pub diff: String,
    /// Count of added (`+`, excluding `+++`) lines.
    pub additions: usize,
    /// Count of deleted (`-`, excluding `---`) lines.
    pub deletions: usize,
    /// Whether the file was added, modified, deleted or renamed.
    pub status: FileStatus,
    /// True when the file did not exist before (`status == Added`).
    pub is_new_file: bool,
    /// Full content of a new file when known (before/after construction), for whole-file display.
    pub new_file_content: Option<String>,
    /// Review-priority tier derived from the path.
    pub tier: FileTier,
    /// Risk badges derived from the diff.
    pub badges: Vec<ReviewBadge>,
    /// Lockfiles, minified and generated files start collapsed.
    pub auto_folded: bool,
}

impl FileDiffEntry {
    /// Construct a [`FileDiffEntry`] from a file path and unified diff string, computing
    /// `additions` and `deletions` automatically.
    #[must_use]
    pub fn from_unified_diff(path: impl Into<String>, diff: impl Into<String>) -> Self {
        let path = path.into();
        let diff = diff.into();
        let (additions, deletions) = count_diff_stats(&diff);
        let mut entry = Self {
            path,
            diff,
            additions,
            deletions,
            status: FileStatus::Modified,
            is_new_file: false,
            new_file_content: None,
            tier: FileTier::Core,
            badges: Vec::new(),
            auto_folded: false,
        };
        entry.refresh_review();
        entry
    }

    /// Recompute the status, tier, badges and fold flag from `path`, `diff` and the line counts.
    pub fn refresh_review(&mut self) {
        self.status = detect_file_status(&self.diff);
        self.is_new_file = self.status == FileStatus::Added;
        self.tier = classify_file_tier(&self.path);
        self.badges = detect_risk_badges(&self.path, &self.diff, self.additions, self.deletions);
        self.auto_folded = is_auto_folded_path(&self.path);
    }

    /// Construct a [`FileDiffEntry`] by diffing `old` and `new` file contents via `similar`,
    /// bounded so huge lockfiles or generated blobs cannot stall the UI thread.
    #[must_use]
    pub fn from_before_after(path: impl Into<String>, old: &str, new: &str) -> Self {
        let path = path.into();
        let total_bytes = old.len().saturating_add(new.len());
        let old_lines = old.lines().count();
        let new_lines = new.lines().count();
        if total_bytes > MAX_BEFORE_AFTER_BYTES || old_lines.max(new_lines) > MAX_DIFF_LINES {
            let diff = format!(
                "--- a/{path}\n+++ b/{path}\n@@ -1,{old_lines} +1,{new_lines} @@\n diff truncated: file exceeds inline diff cap ({old_lines} -> {new_lines} lines, {total_bytes} bytes)\n"
            );
            return Self::from_unified_diff(path, diff);
        }
        let diff = TextDiff::from_lines(old, new)
            .unified_diff()
            .context_radius(3)
            .header(&format!("a/{path}"), &format!("b/{path}"))
            .to_string();
        let mut entry = Self::from_unified_diff(path, diff);
        let status = match (old.is_empty(), new.is_empty()) {
            (true, false) => FileStatus::Added,
            (false, true) => FileStatus::Deleted,
            _ => FileStatus::Modified,
        };
        entry.status = status;
        entry.is_new_file = status == FileStatus::Added;
        entry.new_file_content = entry.is_new_file.then(|| new.to_owned());
        if status == FileStatus::Deleted {
            entry.badges =
                deleted_file_badges(&entry.path, &entry.diff, entry.additions, entry.deletions);
        }
        entry
    }

    /// Construct a new-file preview from its written content when no unified diff exists yet.
    #[must_use]
    pub fn from_written_content(path: String, content: String) -> Self {
        let additions = content.lines().count();
        Self {
            badges: detect_risk_badges(&path, "", additions, 0),
            tier: classify_file_tier(&path),
            auto_folded: is_auto_folded_path(&path),
            path,
            diff: String::new(),
            additions,
            deletions: 0,
            status: FileStatus::Added,
            is_new_file: true,
            new_file_content: Some(content),
        }
    }

    /// True when the patch is mostly deletions (it carries a [`ReviewBadgeKind::HighDeletion`]).
    #[must_use]
    pub fn has_high_deletion(&self) -> bool {
        self.badges
            .iter()
            .any(|b| b.kind == ReviewBadgeKind::HighDeletion)
    }

    /// Fold a later diff of the same file into this one as a net diff: one file header, every
    /// distinct hunk once, and recomputed counts, status, badges and fold flag.
    pub fn append_diff(&mut self, extra: &str) {
        let trimmed = extra.trim_matches('\n');
        if trimmed.is_empty() {
            return;
        }
        let (extra_header, extra_hunks) = split_header_and_hunks(trimmed);
        if self.diff.is_empty() {
            self.diff = extra.to_owned();
        } else if extra_hunks.is_empty() {
            if !self.diff.ends_with('\n') {
                self.diff.push('\n');
            }
            self.diff.push_str(trimmed);
            self.diff.push('\n');
        } else {
            let (mut header, mut hunks) = split_header_and_hunks(&self.diff);
            if header.trim().is_empty() {
                header = extra_header;
            }
            for hunk in extra_hunks {
                if !hunks.contains(&hunk) {
                    hunks.push(hunk);
                }
            }
            self.diff = header + &hunks.concat();
        }
        let (add, del) = count_diff_stats(&self.diff);
        self.additions = add;
        self.deletions = del;
        self.refresh_review();
        if !self.is_new_file {
            self.new_file_content = None;
        }
    }
}

/// Split a single-file diff into its header text (everything before the first `@@ `) and its
/// hunks, each newline-terminated.
fn split_header_and_hunks(diff: &str) -> (String, Vec<String>) {
    let mut header = String::new();
    let mut hunks: Vec<String> = Vec::new();
    for line in diff.lines() {
        let target = if line.starts_with("@@ ") {
            hunks.push(String::new());
            hunks.last_mut()
        } else {
            hunks.last_mut().or(Some(&mut header))
        };
        if let Some(text) = target {
            text.push_str(line);
            text.push('\n');
        }
    }
    (header, hunks)
}

/// Order `entries` for review: by tier, then high-deletion files first, then auto-folded files
/// (lockfiles, generated code) last, and alphabetically by path as the final tie-break.
pub fn sort_entries_semantically(entries: &mut [FileDiffEntry]) {
    entries.sort_by(|a, b| {
        let key = |e: &FileDiffEntry| (e.tier, !e.has_high_deletion(), e.auto_folded);
        key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
    });
}

fn normalize_path(path: &str) -> String {
    let unified = path.trim().replace('\\', "/");
    unified.strip_prefix("./").unwrap_or(&unified).to_owned()
}

/// Same file, allowing one side to be absolute and the other workspace-relative.
fn same_file(a: &str, b: &str) -> bool {
    let (a, b) = (normalize_path(a), normalize_path(b));
    let suffix_of = |long: &str, short: &str| {
        long.starts_with('/')
            && !short.is_empty()
            && long
                .strip_suffix(short)
                .is_some_and(|rest| rest.ends_with('/'))
    };
    a == b || suffix_of(&a, &b) || suffix_of(&b, &a)
}

fn status_from_change(change: &str) -> Option<FileStatus> {
    match change.trim().to_ascii_lowercase().as_str() {
        "added" | "add" | "created" | "new" => Some(FileStatus::Added),
        "modified" | "modify" | "changed" | "updated" => Some(FileStatus::Modified),
        "deleted" | "delete" | "removed" => Some(FileStatus::Deleted),
        _ => None,
    }
}

/// Fold a backend's authoritative net diff into `entries`: a matching entry (typically a
/// synthesized new-file preview) becomes the real `old -> new` diff when the backend reports
/// deletions, a modification, or a delete; files not yet listed are inserted. The result is
/// re-sorted with [`sort_entries_semantically`].
pub fn merge_backend_diff_entries(entries: &mut Vec<FileDiffEntry>, update: BackendDiffUpdate) {
    let change_of = |path: &str| {
        update
            .changes
            .iter()
            .find(|c| same_file(&c.path, path))
            .and_then(|c| status_from_change(&c.change))
    };
    for backend in split_unified_diff(&update.unified, "") {
        if backend.path.is_empty() || backend.diff.trim().is_empty() {
            continue;
        }
        let change = change_of(&backend.path);
        let Some(entry) = entries
            .iter_mut()
            .find(|e| same_file(&e.path, &backend.path))
        else {
            let mut inserted = backend;
            if let Some(status) = change {
                inserted.status = status;
                inserted.is_new_file = status == FileStatus::Added;
            }
            entries.push(inserted);
            continue;
        };
        let deleted = change == Some(FileStatus::Deleted);
        if !deleted && backend.deletions == 0 && change != Some(FileStatus::Modified) {
            if change == Some(FileStatus::Added) && entry.status != FileStatus::Added {
                entry.status = FileStatus::Added;
                entry.is_new_file = true;
                entry.new_file_content = None;
                if backend.additions > 0 {
                    entry.badges =
                        detect_risk_badges(&entry.path, &backend.diff, backend.additions, 0);
                    entry.diff = backend.diff;
                    entry.additions = backend.additions;
                    entry.deletions = backend.deletions;
                }
            }
            continue;
        }
        entry.status = if deleted {
            FileStatus::Deleted
        } else {
            FileStatus::Modified
        };
        entry.is_new_file = false;
        entry.new_file_content = None;
        let badges = if deleted {
            deleted_file_badges
        } else {
            detect_risk_badges
        };
        entry.badges = badges(
            &entry.path,
            &backend.diff,
            backend.additions,
            backend.deletions,
        );
        entry.diff = backend.diff;
        entry.additions = backend.additions;
        entry.deletions = backend.deletions;
    }
    sort_entries_semantically(entries);
}

/// Split a potentially multi-file unified diff into per-file [`FileDiffEntry`] values.
#[must_use]
pub fn split_unified_diff(diff: &str, fallback_path: &str) -> Vec<FileDiffEntry> {
    let lines: Vec<&str> = diff.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut cur_path: Option<String> = None;
    let mut section_has_file_header = false;

    for (i, &line) in lines.iter().enumerate() {
        let is_git_header = line.starts_with("diff --git ");
        let is_file_header = line.starts_with("--- ")
            && lines
                .get(i + 1)
                .is_some_and(|next| next.starts_with("+++ "))
            && section_has_file_header;

        if (is_git_header || is_file_header) && !cur_lines.is_empty() {
            let path = cur_path.take().unwrap_or_else(|| fallback_path.to_owned());
            sections.push((path, std::mem::take(&mut cur_lines)));
            section_has_file_header = false;
        }

        if line.starts_with("--- ")
            && lines
                .get(i + 1)
                .is_some_and(|next| next.starts_with("+++ "))
            || line.starts_with("@@ ")
        {
            section_has_file_header = true;
        }

        if let Some(git_path) = parse_git_diff_path(line) {
            cur_path = Some(git_path);
        } else if let Some(plus_path) = parse_plus_header_path(line)
            && cur_path.is_none()
        {
            cur_path = Some(plus_path);
        } else if let Some(minus_path) = parse_minus_header_path(line)
            && cur_path.is_none()
        {
            cur_path = Some(minus_path);
        }

        cur_lines.push(line);
    }

    if !cur_lines.is_empty() {
        let path = cur_path.unwrap_or_else(|| fallback_path.to_owned());
        sections.push((path, cur_lines));
    }

    sections
        .into_iter()
        .map(|(path, sec_lines)| {
            let mut text = sec_lines.join("\n");
            if !text.ends_with('\n') {
                text.push('\n');
            }
            FileDiffEntry::from_unified_diff(path, text)
        })
        .collect()
}

fn parse_git_diff_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("diff --git ")?;
    let (_, right) = rest.rsplit_once(" b/")?;
    let trimmed = right.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_plus_header_path(line: &str) -> Option<String> {
    let raw = line.strip_prefix("+++ ")?.trim();
    let stripped = raw.strip_prefix("b/").unwrap_or(raw);
    let path = stripped.split('\t').next().unwrap_or(stripped).trim();
    if path.is_empty() || path == "/dev/null" {
        None
    } else {
        Some(path.to_owned())
    }
}

fn parse_minus_header_path(line: &str) -> Option<String> {
    let raw = line.strip_prefix("--- ")?.trim();
    let stripped = raw.strip_prefix("a/").unwrap_or(raw);
    let path = stripped.split('\t').next().unwrap_or(stripped).trim();
    if path.is_empty() || path == "/dev/null" {
        None
    } else {
        Some(path.to_owned())
    }
}

fn count_diff_stats(diff: &str) -> (usize, usize) {
    let mut additions = 0usize;
    let mut deletions = 0usize;
    for line in diff.lines() {
        if is_diff_addition(line) {
            additions += 1;
        } else if is_diff_deletion(line) {
            deletions += 1;
        }
    }
    (additions, deletions)
}

/// Sanitize an untrusted string against terminal control sequences, bidi overrides, and
/// invisible format characters.
pub(super) fn sanitize_safe_text(text: &str) -> String {
    sanitize_terminal_text(text).into_owned()
}
