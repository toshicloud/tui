//! Review classification for the diff overlay, re-exported from `toshi_patch::review`, plus the
//! backend diff snapshot payload types.

pub use toshi_patch::review::{FileStatus, FileTier, ReviewBadge, ReviewBadgeKind};
pub(super) use toshi_patch::review::{
    classify_file_tier, detect_file_status, detect_risk_badges, is_auto_folded_path,
};

/// One file change reported by a backend: its path and change kind (`added`, `modified`,
/// `deleted`, ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendFileChange {
    /// File path reported by the backend.
    pub path: String,
    /// Change description (for example `"added"`, `"modified"`, `"deleted"`).
    pub change: String,
}

/// A backend diff snapshot: the changed files and their combined unified diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendDiffUpdate {
    /// Changed file records.
    pub changes: Vec<BackendFileChange>,
    /// Combined unified diff text.
    pub unified: String,
}

/// [`detect_risk_badges`] for a file known to be deleted when its diff headers may not say so.
#[must_use]
pub(super) fn deleted_file_badges(
    path: &str,
    diff: &str,
    additions: usize,
    deletions: usize,
) -> Vec<ReviewBadge> {
    detect_risk_badges(
        path,
        &format!("deleted file mode 100644\n{diff}"),
        additions,
        deletions,
    )
}
