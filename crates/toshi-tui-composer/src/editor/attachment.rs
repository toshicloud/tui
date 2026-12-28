//! The input editor: a multiline draft with a cursor, the readline-style edits the keymap names, a
//! one-entry kill ring for `editor.yank`, and removable multimodal file/image attachment chips.
//!
//! Attachment discovery: MIME sniffing, pasted-path parsing and bounded reads from disk.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::text::sanitize_display;

/// Maximum number of attachments allowed on a single prompt.
pub const MAX_ATTACHMENTS: usize = 8;

/// Maximum byte size of an inline image attachment (10 MiB).
pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;

/// Payload of a composer attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    /// A local file referenced by canonical absolute path.
    File {
        /// Canonical absolute path on disk.
        path: String,
    },
    /// An image payload read from disk or clipboard.
    Image {
        /// Validated MIME media type (e.g., `image/png`, `image/jpeg`).
        media_type: String,
        /// Raw image bytes.
        data: Vec<u8>,
    },
}

/// A removable attachment chip displayed in the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    /// Sanitized display label (filename or short description, never containing control/bidi/mark).
    pub label: String,
    /// Size in bytes for human-readable chip display.
    pub size_bytes: u64,
    /// Underlying multimodal payload.
    pub kind: AttachmentKind,
}

impl Attachment {
    /// Format a compact, sanitized chip badge such as `[img: photo.png (12 KB)]` or `[file: main.rs]`.
    pub fn chip_text(&self) -> String {
        let label = sanitize_display(&self.label);
        match &self.kind {
            AttachmentKind::Image { .. } => {
                format!("[img: {label} ({})]", format_bytes(self.size_bytes))
            }
            AttachmentKind::File { .. } => {
                format!("[file: {label}]")
            }
        }
    }
}

/// Human-readable compact byte size.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Detect an image MIME type from file magic bytes (and extension confirmation).
pub fn detect_image_mime(bytes: &[u8], ext_hint: Option<&str>) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    // Never trust extension alone without magic bytes for binary images.
    let _ = ext_hint;
    None
}

/// Parse a pasted string as a local file path if the paste looks like a single dragged/copied path
/// (plain absolute path, `file://` URI, single/double-quoted path, or shell-escaped path).
pub fn parse_pasted_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    // Strip surrounding matching quotes.
    let unquoted = if (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
        || (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let candidate = if let Some(uri) = unquoted.strip_prefix("file://") {
        // Strip optional `localhost` authority and require an absolute `/` path.
        let path_part = uri.strip_prefix("localhost").unwrap_or(uri);
        if !path_part.starts_with('/') {
            return None;
        }
        percent_decode(path_part)
    } else if unquoted.starts_with('/') || unquoted.starts_with("~/") {
        unescape_shell_path(unquoted)
    } else {
        return None;
    };

    if candidate.is_empty() {
        return None;
    }
    if let Some(rest) = candidate.strip_prefix("~/") {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join(rest))
    } else {
        Some(PathBuf::from(candidate))
    }
}

fn unescape_shell_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
        } else {
            out.push(c);
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Validate a local file path and construct an [`Attachment`] (opening the file once, checking
/// `is_file()` on the open handle, and reading supported images with a bounded `take(MAX_IMAGE_BYTES + 1)`).
pub fn attachment_from_path(path: &Path) -> Result<Attachment, String> {
    let canonical = fs::canonicalize(path).map_err(|e| format!("cannot resolve path: {e}"))?;
    let file = fs::File::open(&canonical).map_err(|e| format!("cannot open file: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("cannot inspect file: {e}"))?;
    if !meta.is_file() {
        return Err("attachment must be a regular file".into());
    }
    let size_bytes = meta.len();
    let label = sanitize_display(
        canonical
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
    );
    let ext = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let looks_image_ext = matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp")
    );
    if looks_image_ext {
        if size_bytes > MAX_IMAGE_BYTES {
            return Err(format!(
                "{label} is too large ({} > {})",
                format_bytes(size_bytes),
                format_bytes(MAX_IMAGE_BYTES)
            ));
        }
        let mut data = Vec::new();
        file.take(MAX_IMAGE_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|e| format!("cannot read image {label}: {e}"))?;
        if data.is_empty() {
            return Err(format!("{label} is empty"));
        }
        if data.len() as u64 > MAX_IMAGE_BYTES {
            return Err(format!(
                "{label} is too large (> {})",
                format_bytes(MAX_IMAGE_BYTES)
            ));
        }
        if let Some(media_type) = detect_image_mime(&data, ext.as_deref()) {
            return Ok(Attachment {
                label,
                size_bytes: data.len() as u64,
                kind: AttachmentKind::Image {
                    media_type: media_type.to_owned(),
                    data,
                },
            });
        }
    }
    Ok(Attachment {
        label,
        size_bytes,
        kind: AttachmentKind::File {
            path: canonical.to_string_lossy().into_owned(),
        },
    })
}
