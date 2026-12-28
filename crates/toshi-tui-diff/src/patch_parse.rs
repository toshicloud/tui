//! Unified-diff detection, hunk body classification and line numbering, and the `*** Begin Patch`
//! envelope used by apply-patch style tools (one [`PatchFileOp`] per file section, with
//! added/removed line counts, plus a one-line header summary for multi-file patches).

pub use toshi_patch::unified::{DIFF_SNIFF_LINES, is_unified_diff, looks_like_unified_diff};

/// What a line of a unified-diff hunk body is, by its leading marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkLine {
    /// Present on both sides (` `, or no marker at all).
    Context,
    /// Removed (`-`).
    Del,
    /// Added (`+`).
    Add,
}

impl HunkLine {
    /// Classify a body line by its leading marker byte.
    #[must_use]
    pub fn of(raw: &str) -> Self {
        match raw.as_bytes().first() {
            Some(b'+') => Self::Add,
            Some(b'-') => Self::Del,
            _ => Self::Context,
        }
    }
}

/// The old and new line counters of one hunk, seeded from its `@@` header: the number the next
/// line takes on each side and how many lines the header still promises. The default promises none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HunkCounter {
    old: usize,
    new: usize,
    left_old: usize,
    left_new: usize,
}

impl HunkCounter {
    /// Seed counters from a hunk headed `@@ -old_start,old_count +new_start,new_count @@`.
    #[must_use]
    pub const fn new(
        old_start: usize,
        old_count: usize,
        new_start: usize,
        new_count: usize,
    ) -> Self {
        Self {
            old: old_start,
            new: new_start,
            left_old: old_count,
            left_new: new_count,
        }
    }

    /// True while the header's counts last and `raw` can be a body line, so `--- x` is then a
    /// removed `-- x` rather than a file header.
    #[must_use]
    pub fn counts(&self, raw: &str) -> bool {
        (self.left_old > 0 || self.left_new > 0)
            && (raw.is_empty() || raw.starts_with([' ', '+', '-']))
    }

    /// Consume one body line, returning its number on each side it belongs to. Numbering carries
    /// on past the header's counts.
    pub fn take(&mut self, line: HunkLine) -> (Option<usize>, Option<usize>) {
        let old = (line != HunkLine::Add).then_some(self.old);
        let new = (line != HunkLine::Del).then_some(self.new);
        if old.is_some() {
            self.old = self.old.saturating_add(1);
            self.left_old = self.left_old.saturating_sub(1);
        }
        if new.is_some() {
            self.new = self.new.saturating_add(1);
            self.left_new = self.left_new.saturating_sub(1);
        }
        (old, new)
    }
}

/// What a patch section does to its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchOpKind {
    /// A newly created file (`*** Add File:`).
    Add,
    /// An in-place modification (`*** Update File:`).
    Update,
    /// A deleted file (`*** Delete File:`).
    Delete,
    /// An update paired with a rename (`*** Move to:`).
    Move,
}

/// One file section of an apply-patch envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchFileOp {
    /// Kind of file operation.
    pub kind: PatchOpKind,
    /// Source or target path.
    pub path: String,
    /// Destination path, set only for [`PatchOpKind::Move`].
    pub dest: Option<String>,
    /// Count of `+` body lines.
    pub added: usize,
    /// Count of `-` body lines.
    pub removed: usize,
}

/// Parse `*** Add File:`, `*** Update File:`, `*** Delete File:` and `*** Move to:` sections,
/// counting `+`/`-` body lines; `***` and `@@` header lines are never counted.
#[must_use]
pub fn parse_patch_ops(patch_text: &str) -> Vec<PatchFileOp> {
    let mut ops: Vec<PatchFileOp> = Vec::new();
    for line in patch_text.lines() {
        let section = [
            ("*** Add File:", PatchOpKind::Add),
            ("*** Update File:", PatchOpKind::Update),
            ("*** Delete File:", PatchOpKind::Delete),
        ]
        .into_iter()
        .find_map(|(marker, kind)| {
            let path = line.strip_prefix(marker)?.trim();
            (!path.is_empty()).then_some((kind, path))
        });
        if let Some((kind, path)) = section {
            ops.push(PatchFileOp {
                kind,
                path: path.to_string(),
                dest: None,
                added: 0,
                removed: 0,
            });
        } else if let Some(dest) = line.strip_prefix("*** Move to:").map(str::trim) {
            if let Some(op) = ops
                .last_mut()
                .filter(|op| op.kind == PatchOpKind::Update && !dest.is_empty())
            {
                op.kind = PatchOpKind::Move;
                op.dest = Some(dest.to_string());
            }
        } else if line.starts_with("***") || line.starts_with("@@") {
            continue;
        } else if let Some(op) = ops.last_mut() {
            if line.starts_with('+') {
                op.added += 1;
            } else if line.starts_with('-') {
                op.removed += 1;
            }
        }
    }
    ops
}

/// One-line header summary: the path (or `src → dest` for a move) for one file, or
/// `N files: first, +rest` for several. `None` when there are no operations.
#[must_use]
pub fn format_patch_header_summary(ops: &[PatchFileOp]) -> Option<String> {
    match ops {
        [] => None,
        [op] => Some(match (&op.kind, &op.dest) {
            (PatchOpKind::Move, Some(dest)) => format!("{} → {dest}", op.path),
            _ => op.path.clone(),
        }),
        [first, rest @ ..] => Some(format!(
            "{} files: {}, +{}",
            ops.len(),
            first.path,
            rest.len()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "*** Begin Patch\n*** Add File: new.txt\n+one\n+two\n*** Update File: a.rs\n@@ fn main\n-old\n+new\n+more\n context\n*** Update File: b.rs\n*** Move to: c.rs\n@@\n-x\n+y\n*** Delete File: gone.txt\n-bye\n*** End Patch";

    #[test]
    fn parses_every_operation_with_counts() {
        let ops = parse_patch_ops(PATCH);
        let got: Vec<_> = ops
            .iter()
            .map(|o| {
                (
                    o.kind,
                    o.path.as_str(),
                    o.dest.as_deref(),
                    o.added,
                    o.removed,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (PatchOpKind::Add, "new.txt", None, 2, 0),
                (PatchOpKind::Update, "a.rs", None, 2, 1),
                (PatchOpKind::Move, "b.rs", Some("c.rs"), 1, 1),
                (PatchOpKind::Delete, "gone.txt", None, 0, 1),
            ]
        );
    }

    #[test]
    fn diff_header_past_the_sniff_window_is_not_a_diff() {
        let filler: String = (1..100).map(|i| format!("log {i}\n")).collect();
        let blob = format!("{filler}--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n");
        assert!(!is_unified_diff(&blob));
    }

    #[test]
    fn headers_are_not_counted_and_empty_input_is_empty() {
        assert!(parse_patch_ops("").is_empty());
        assert!(parse_patch_ops("*** Begin Patch\n+stray\n*** End Patch").is_empty());
        let ops = parse_patch_ops("*** Update File: a\n@@ -1 +1 @@\n*** End Patch");
        assert_eq!((ops[0].added, ops[0].removed), (0, 0));
    }

    #[test]
    fn space_after_colon_is_optional() {
        let ops = parse_patch_ops(
            "*** Add File:/w/b.txt\n+x\n*** Update File:/w/a.txt\n*** Move to:/w/c.txt\n-y\n*** Delete File:/w/d.txt",
        );
        let got: Vec<_> = ops
            .iter()
            .map(|o| (o.kind, o.path.as_str(), o.dest.as_deref()))
            .collect();
        assert_eq!(
            got,
            vec![
                (PatchOpKind::Add, "/w/b.txt", None),
                (PatchOpKind::Move, "/w/a.txt", Some("/w/c.txt")),
                (PatchOpKind::Delete, "/w/d.txt", None),
            ]
        );
        assert!(parse_patch_ops("*** Add File:\n+x").is_empty());
    }

    #[test]
    fn header_summary_by_operation_count() {
        assert_eq!(format_patch_header_summary(&[]), None);
        let ops = parse_patch_ops(PATCH);
        assert_eq!(
            format_patch_header_summary(&ops[1..2]).as_deref(),
            Some("a.rs")
        );
        assert_eq!(
            format_patch_header_summary(&ops[2..3]).as_deref(),
            Some("b.rs → c.rs")
        );
        assert_eq!(
            format_patch_header_summary(&ops).as_deref(),
            Some("4 files: new.txt, +3")
        );
    }

    #[test]
    fn hunk_counter_tracks_old_and_new_lines_and_remaining_counts() {
        let mut c = HunkCounter::new(5, 2, 10, 3);
        assert!(c.counts("--- not a header"));
        assert_eq!(c.take(HunkLine::Context), (Some(5), Some(10)));
        assert_eq!(c.take(HunkLine::Del), (Some(6), None));
        assert!(c.counts("+still counting"));
        assert_eq!(c.take(HunkLine::Add), (None, Some(11)));
        assert_eq!(c.take(HunkLine::Add), (None, Some(12)));
        assert!(!c.counts(" next"));
        // Numbering continues cleanly past the header counts.
        assert_eq!(c.take(HunkLine::Context), (Some(7), Some(13)));
    }
}
