//! Prompt history navigation (`Up`/`Down`), `Ctrl+R` reverse-incremental search, and bounded
//! secret-filtered history persistence.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod search;
pub use search::*;

/// Maximum number of prompts retained in memory and on disk.
pub const MAX_HISTORY: usize = 500;

/// Maximum character length of a single history entry.
const MAX_ENTRY_CHARS: usize = 16_384;

/// Maximum byte size read when loading a history file (4 MiB).
const MAX_HISTORY_FILE_BYTES: u64 = 4 * 1024 * 1024;

static HIST_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Maximum rows rendered in the `Ctrl+R` reverse-search popup.
pub const MAX_SEARCH_ROWS: usize = 6;

const TOKEN_PREFIXES: &[&str] = &[
    "sk-",
    "sk_live_",
    "sk_test_",
    "pk_live_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "akia",
    "asia",
    "aiza",
];

/// Returns `true` when `text` appears to contain a secret (API key, bearer/basic token, private
/// key / PGP block, credential assignment in env/YAML/JSON form, or URL with embedded credentials)
/// so it is never stored in history.
pub fn looks_like_secret(text: &str) -> bool {
    if text.contains("-----BEGIN ")
        && (text.contains("PRIVATE KEY-----") || text.contains("PGP PRIVATE KEY BLOCK-----"))
    {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    // Common token prefixes.
    for word in lower.split(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '=' | ':' | ',' | ';' | '(' | ')' | '`')
    }) {
        if TOKEN_PREFIXES
            .iter()
            .any(|prefix| word.starts_with(prefix) && word.len() >= prefix.len() + 12)
        {
            return true;
        }
    }
    // `Bearer <token>` — scan ALL occurrences, not only the first.
    for (idx, _) in lower.match_indices("bearer ") {
        let rest = lower[idx + 7..].trim_start();
        let tok = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | '}' | ']'))
            .next()
            .unwrap_or("");
        if tok.len() >= 16 && !tok.starts_with('<') && !tok.starts_with('$') {
            return true;
        }
    }
    // `Basic <base64>` — scan ALL occurrences (preserving case so lowercase English phrases like
    // `"basic authentication"` or `"basic configuration"` do not false-positive).
    for (idx, _) in lower.match_indices("basic ") {
        if looks_like_basic_token(text, &lower, idx) {
            return true;
        }
    }
    // `KEY=VALUE`, `KEY: VALUE`, and `"KEY": "VALUE"` assignments — scan ALL occurrences.
    if lower.contains('=') || lower.contains(':') {
        for key in [
            "aws_secret_access_key",
            "aws_secret",
            "client_secret",
            "api_key",
            "apikey",
            "api-key",
            "secret_key",
            "secret-key",
            "access_token",
            "auth_token",
            "refresh_token",
            "session_token",
            "password",
            "passwd",
            "private_key",
            "private-key",
            "signing_key",
            "encryption_key",
        ] {
            for (idx, _) in lower.match_indices(key) {
                // Skip optional closing quote + spaces between key name and `=` / `:`.
                let after_key = lower[idx + key.len()..].trim_start_matches(['"', '\'', ' ', '\t']);
                let Some(after_sep) = after_key
                    .strip_prefix('=')
                    .or_else(|| after_key.strip_prefix(':'))
                else {
                    continue;
                };
                let after_sep_trimmed = after_sep.trim_start_matches([' ', '\t']);
                let val = if let Some(quote @ ('"' | '\'')) = after_sep_trimmed.chars().next() {
                    let rest = &after_sep_trimmed[quote.len_utf8()..];
                    let mut end = rest.len();
                    let mut escaped = false;
                    for (offset, ch) in rest.char_indices() {
                        if escaped {
                            escaped = false;
                            continue;
                        }
                        if ch == '\\' {
                            escaped = true;
                            continue;
                        }
                        if ch == quote || ch == '\n' || ch == '\r' {
                            end = offset;
                            break;
                        }
                    }
                    &rest[..end]
                } else {
                    after_sep_trimmed
                        .split(|c: char| {
                            c.is_whitespace() || matches!(c, '"' | '\'' | ';' | ',' | '}' | ']')
                        })
                        .next()
                        .unwrap_or("")
                };
                if val.len() >= 8 && !val.starts_with('$') && !val.starts_with('<') {
                    return true;
                }
            }
        }
    }
    // Embedded URL credentials (`scheme://user:pass@host`).
    let mut rest = text;
    while let Some(pos) = rest.find("://") {
        let after = &rest[pos + 3..];
        let authority_end = after
            .find(['/', '?', '#', ' ', '\n'])
            .unwrap_or(after.len());
        let authority = &after[..authority_end];
        if authority.contains('@') {
            return true;
        }
        rest = &after[authority_end..];
    }
    false
}

/// Decode standard RFC 4648 base64 (`[A-Za-z0-9+/]` with optional trailing `=`/`==` padding)
/// and return `true` when it decodes to printable non-control UTF-8 containing `:` (the RFC 7617
/// `userid:password` payload of HTTP Basic Authentication).
fn decodes_to_basic_credentials(tok: &str) -> bool {
    let bytes = tok.as_bytes();
    let trimmed = bytes
        .strip_suffix(b"==")
        .or_else(|| bytes.strip_suffix(b"="))
        .unwrap_or(bytes);
    if trimmed.is_empty() || trimmed.len() % 4 == 1 {
        return false;
    }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(b - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    for chunk in trimmed.chunks(4) {
        let mut acc = 0u32;
        for &b in chunk {
            let Some(v) = val(b) else {
                return false;
            };
            acc = (acc << 6) | v;
        }
        match chunk.len() {
            4 => {
                out.push(((acc >> 16) & 0xff) as u8);
                out.push(((acc >> 8) & 0xff) as u8);
                out.push((acc & 0xff) as u8);
            }
            3 => {
                acc <<= 6;
                out.push(((acc >> 16) & 0xff) as u8);
                out.push(((acc >> 8) & 0xff) as u8);
            }
            2 => {
                acc <<= 12;
                out.push(((acc >> 16) & 0xff) as u8);
            }
            _ => return false,
        }
    }
    let Ok(decoded) = std::str::from_utf8(&out) else {
        return false;
    };
    decoded.contains(':') && !decoded.chars().any(char::is_control)
}

fn is_valid_standard_base64(tok: &str) -> bool {
    let bytes = tok.as_bytes();
    let trimmed = bytes
        .strip_suffix(b"==")
        .or_else(|| bytes.strip_suffix(b"="))
        .unwrap_or(bytes);
    !trimmed.is_empty()
        && trimmed
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

fn looks_like_basic_token(text: &str, lower: &str, idx: usize) -> bool {
    if idx > 0 {
        let prev = text.as_bytes()[idx - 1];
        if prev.is_ascii_alphanumeric() || prev == b'_' {
            return false;
        }
    }
    let rest = text[idx + 6..].trim_start();
    let tok = rest
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | '}' | ']'))
        .next()
        .unwrap_or("");
    if tok.len() < 12 || tok.starts_with('<') || tok.starts_with('$') {
        return false;
    }
    if !is_valid_standard_base64(tok) {
        return false;
    }
    if decodes_to_basic_credentials(tok) {
        return true;
    }
    if tok.ends_with('=') && tok.len().is_multiple_of(4) {
        return true;
    }
    let before = lower[..idx].trim_end_matches([' ', '\t', '"', '\'']);
    if before.ends_with("authorization:") {
        let has_digit_or_sym = tok
            .bytes()
            .any(|b| b.is_ascii_digit() || matches!(b, b'+' | b'/' | b'='));
        let has_lower = tok.bytes().any(|b| b.is_ascii_lowercase());
        let has_upper_after_first = tok.bytes().skip(1).any(|b| b.is_ascii_uppercase());
        return has_digit_or_sym || (has_lower && has_upper_after_first);
    }
    false
}

/// Prompt history ring with `Up`/`Down` navigation and draft stashing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// Oldest to newest submitted prompts.
    entries: Vec<String>,
    /// Current navigation index into `entries`, or `None` when editing the live draft.
    cursor: Option<usize>,
    /// Live draft saved when the user first pressed `Up`.
    saved_draft: String,
}

impl History {
    /// Empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// All stored entries, oldest first.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Whether the user is currently browsing history via `Up`/`Down`.
    pub fn is_browsing(&self) -> bool {
        self.cursor.is_some()
    }

    /// Record a submitted prompt (ignoring empty, oversized, secret-bearing, or consecutive duplicates).
    pub fn push(&mut self, text: &str) {
        self.reset_navigation();
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_ENTRY_CHARS {
            return;
        }
        if looks_like_secret(trimmed) {
            return;
        }
        if self.entries.last().is_some_and(|last| last == trimmed) {
            return;
        }
        self.entries.push(trimmed.to_owned());
        if self.entries.len() > MAX_HISTORY {
            let overflow = self.entries.len() - MAX_HISTORY;
            self.entries.drain(..overflow);
        }
    }

    /// Stop browsing history (called when the user edits the buffer directly).
    pub fn reset_navigation(&mut self) {
        self.cursor = None;
        self.saved_draft.clear();
    }

    /// Navigate to an older entry (`Up`). Returns the text to load into the editor, if any.
    pub fn older(&mut self, current_draft: &str) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        let next = match self.cursor {
            None => {
                self.saved_draft = current_draft.to_owned();
                self.entries.len() - 1
            }
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.cursor = Some(next);
        self.entries.get(next).map(String::as_str)
    }

    /// Navigate to a newer entry (`Down`). Returns the text to load into the editor, restoring the
    /// stashed draft when moving past the newest entry.
    pub fn newer(&mut self) -> Option<&str> {
        let cur = self.cursor?;
        if cur + 1 < self.entries.len() {
            let next = cur + 1;
            self.cursor = Some(next);
            self.entries.get(next).map(String::as_str)
        } else {
            self.cursor = None;
            Some(&self.saved_draft)
        }
    }

    /// Load history from a JSON-lines file (refusing symlinks, verifying regular file on the open
    /// handle, capping bytes read, and skipping invalid/secret lines).
    pub fn load_file(path: &Path) -> Self {
        let mut hist = Self::new();
        let Ok(sym_meta) = fs::symlink_metadata(path) else {
            return hist;
        };
        if sym_meta.file_type().is_symlink() || !sym_meta.is_file() {
            return hist;
        }
        let Ok(file) = fs::File::open(path) else {
            return hist;
        };
        let Ok(meta) = file.metadata() else {
            return hist;
        };
        if !meta.is_file() {
            return hist;
        }
        let mut raw = Vec::new();
        if file
            .take(MAX_HISTORY_FILE_BYTES + 1)
            .read_to_end(&mut raw)
            .is_err()
        {
            return hist;
        }
        if raw.len() as u64 > MAX_HISTORY_FILE_BYTES {
            return hist;
        }
        let Ok(content) = String::from_utf8(raw) else {
            return hist;
        };
        for line in content.lines() {
            if let Ok(entry) = serde_json::from_str::<String>(line) {
                hist.push(&entry);
            }
        }
        hist
    }

    /// Persist history to a JSON-lines file atomically with `0600` permissions (refusing symlinks
    /// and writing via a `0600` `create_new` sibling temp file before atomic `rename`).
    pub fn save_file(&self, path: &Path) -> std::io::Result<()> {
        if let Ok(meta) = fs::symlink_metadata(path)
            && meta.file_type().is_symlink()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to write history through symlink",
            ));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;

        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut created = None;
        for _ in 0..32 {
            let seq = HIST_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp_path = parent.join(format!(".toshi-hist-{pid}-{nanos}-{seq}.tmp"));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&tmp_path) {
                Ok(file) => {
                    created = Some((tmp_path, file));
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        let (tmp_path, mut file) = created.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "could not allocate unique temp file for history",
            )
        })?;

        // Keep the newest entries whose serialized JSONL representation fits within
        // `MAX_HISTORY_FILE_BYTES` (4 MiB) so `load_file` will never reject and wipe history.
        let mut encoded_lines: Vec<String> = Vec::new();
        let mut total_bytes: u64 = 0;
        for entry in self.entries.iter().rev() {
            if !looks_like_secret(entry)
                && let Ok(encoded) = serde_json::to_string(entry)
            {
                let line_bytes = (encoded.len() + 1) as u64;
                if total_bytes.saturating_add(line_bytes) > MAX_HISTORY_FILE_BYTES {
                    break;
                }
                total_bytes += line_bytes;
                encoded_lines.push(encoded);
            }
        }
        encoded_lines.reverse();

        let write_res = (|| -> std::io::Result<()> {
            for encoded in &encoded_lines {
                writeln!(file, "{encoded}")?;
            }
            file.flush()?;
            Ok(())
        })();
        drop(file);
        if let Err(err) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Ok(meta) = fs::symlink_metadata(path)
            && meta.file_type().is_symlink()
        {
            let _ = fs::remove_file(&tmp_path);
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to write history through symlink",
            ));
        }
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
