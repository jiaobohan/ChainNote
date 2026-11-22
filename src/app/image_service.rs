//! Local image resolution for WYSIWYG image blocks.
//!
//! Markdown image destinations are literal strings. This module is the only
//! place that turns a destination into a local filesystem path; the core model
//! and WYSIWYG layout never touch the filesystem. Decoding and caching of
//! `slint::Image` values stay in `ui_bridge`, so the app layer does not expose
//! Slint types.
//!
//! Safety policy (roadmap P7, first stage):
//! - relative destinations resolve against the Markdown file's directory;
//! - absolute local paths are allowed;
//! - remote URLs, `data:`, `file:`, other URI schemes, UNC paths and Windows
//!   device paths are rejected;
//! - only regular files up to [`MAX_IMAGE_FILE_BYTES`] are accepted;
//! - the Markdown source is never modified.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::i18n;
use crate::app::platform::paths;

/// Upper bound for a single local image file.
///
/// This limits the encoded file, not decoded pixels. Limiting the source file
/// keeps the synchronous Slint decode bounded for ordinary documents; image
/// dimensions, resizing and refresh are later P7 stages.
pub const MAX_IMAGE_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// A local image destination that passed the safety checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedImage {
    /// Absolute local path suitable for `slint::Image::load_from_path`.
    pub path: PathBuf,
    /// Encoded file size in bytes.
    pub bytes: u64,
}

/// Why a Markdown image destination cannot be displayed as a local image.
#[derive(Debug, Error)]
pub enum ImageError {
    #[error("Image path is empty")]
    Empty,
    #[error("The document has not been saved; cannot resolve a relative image path")]
    NoDocumentPath,
    #[error("Remote, data:, and file: images are not supported")]
    UnsupportedScheme,
    #[error("UNC, device, and invalid image paths are not supported")]
    UnsupportedPath,
    #[error("Image file does not exist")]
    Missing,
    #[error("Image path is not a file")]
    NotAFile,
    #[error("Image file exceeds the 16 MB limit")]
    TooLarge,
    #[error("Could not read image file: {0}")]
    Io(#[from] std::io::Error),
}

impl ImageError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Empty => i18n::tr("Image path is empty").to_owned(),
            Self::NoDocumentPath => {
                i18n::tr("The document has not been saved; cannot resolve a relative image path")
                    .to_owned()
            }
            Self::UnsupportedScheme => {
                i18n::tr("Remote, data:, and file: images are not supported").to_owned()
            }
            Self::UnsupportedPath => {
                i18n::tr("UNC, device, and invalid image paths are not supported").to_owned()
            }
            Self::Missing => i18n::tr("Image file does not exist").to_owned(),
            Self::NotAFile => i18n::tr("Image path is not a file").to_owned(),
            Self::TooLarge => i18n::tr("Image file exceeds the 16 MB limit").to_owned(),
            Self::Io(error) => i18n::trf(
                "Could not read image file: {error}",
                &[("error", error.to_string())],
            ),
        }
    }
}

/// Resolve a Markdown image destination to an absolute local file.
pub fn resolve_local_image(
    document_path: Option<&Path>,
    destination: &str,
) -> Result<ResolvedImage, ImageError> {
    resolve_local_image_with_raw(document_path, destination, None)
}

/// Resolve a destination, retrying the original source spelling for Windows
/// drive paths.
///
/// CommonMark decodes backslash escapes, so a source such as
/// `C:\tmp\.hidden\a.png` reaches the parser model as
/// `C:\tmp.hidden\a.png`. The decoded path is tried first; when it is
/// missing, the raw source spelling is tried only if it is an absolute Windows
/// drive path. This keeps normal Markdown escapes (for example
/// `C:/images/a\(1\).png`) working while supporting real Windows paths.
pub fn resolve_local_image_with_raw(
    document_path: Option<&Path>,
    destination: &str,
    raw_destination: Option<&str>,
) -> Result<ResolvedImage, ImageError> {
    let resolved = resolve_local_image_candidate(document_path, destination);
    let Some(raw) = raw_destination.filter(|raw| {
        !raw.trim().is_empty() && *raw != destination && is_windows_drive_path(raw.trim())
    }) else {
        return resolved;
    };
    match resolved {
        Ok(resolved) => Ok(resolved),
        Err(_) => resolve_local_image_candidate(document_path, raw),
    }
}

fn resolve_local_image_candidate(
    document_path: Option<&Path>,
    destination: &str,
) -> Result<ResolvedImage, ImageError> {
    let destination = destination.trim();
    if destination.is_empty() {
        return Err(ImageError::Empty);
    }
    // Markdown destinations are URL-like, so percent-encoded spaces and CJK
    // bytes are common. Decode before validation so an encoded UNC/device path
    // cannot bypass the checks below.
    let destination = percent_decode(destination).ok_or(ImageError::UnsupportedPath)?;
    if destination.contains('\0') || is_unc_or_device_path(&destination) {
        return Err(ImageError::UnsupportedPath);
    }
    if looks_like_uri_scheme(&destination) {
        return Err(ImageError::UnsupportedScheme);
    }

    let raw = Path::new(&destination);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        let document_path = document_path.ok_or(ImageError::NoDocumentPath)?;
        let directory = document_path.parent().ok_or(ImageError::NoDocumentPath)?;
        directory.join(raw)
    };
    let candidate = paths::storage_path(&candidate);

    let metadata = match std::fs::metadata(&candidate) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ImageError::Missing);
        }
        Err(error) => return Err(ImageError::Io(error)),
    };
    if !metadata.is_file() {
        return Err(ImageError::NotAFile);
    }
    if metadata.len() > MAX_IMAGE_FILE_BYTES {
        return Err(ImageError::TooLarge);
    }
    Ok(ResolvedImage {
        path: candidate,
        bytes: metadata.len(),
    })
}

/// Whether a source destination is an absolute Windows drive path.
fn is_windows_drive_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// Decode `%XX` bytes as UTF-8, leaving invalid escapes literal.
/// Non-UTF-8 decoded bytes are rejected by the caller as an unsafe path.
fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).ok()
}

/// Reject `//server/share`, `\\server\share` and device/verbatim prefixes.
fn is_unc_or_device_path(value: &str) -> bool {
    value.starts_with("//") || value.starts_with(r"\\") || is_windows_device_name(value)
}

/// Detect URI schemes while allowing a Windows drive absolute path.
///
/// `C:\tmp\.hidden\a.png` reaches the parser model as
/// `C:\tmp\.hidden\a.png` reaches the parser model as
/// `file:` and any other scheme. On non-Windows targets a drive path simply
/// fails the subsequent filesystem lookup.
fn looks_like_uri_scheme(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once(':') else {
        return false;
    };
    if scheme.is_empty() {
        return false;
    }
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic()
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return false;
    }
    // A single drive letter followed by a separator is an absolute local path.
    if scheme.len() == 1 && (rest.starts_with('/') || rest.starts_with('\\')) {
        return false;
    }
    true
}

#[cfg(windows)]
fn is_windows_device_name(value: &str) -> bool {
    value.split(['\\', '/']).any(|component| {
        let stem = component
            .split('.')
            .next()
            .unwrap_or(component)
            .trim_end_matches([' ', '.']);
        matches!(
            stem.to_ascii_uppercase().as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    })
}

#[cfg(not(windows))]
fn is_windows_device_name(_value: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create image directory");
        }
        std::fs::write(path, bytes).expect("write image fixture");
    }

    #[test]
    fn relative_destination_resolves_against_the_document_directory() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("notes/doc.md");
        let image = directory.path().join("notes/images/a.png");
        write_file(&document, b"# doc");
        write_file(&image, b"png");

        let resolved = resolve_local_image(Some(&document), "images/a.png").expect("resolve");
        assert_eq!(resolved.path, paths::storage_path(&image));
        assert_eq!(resolved.bytes, 3);
    }

    #[test]
    fn absolute_destination_does_not_need_a_document_path() {
        let directory = tempfile::tempdir().expect("tempdir");
        let image = directory.path().join("a.png");
        write_file(&image, b"png");

        let resolved = resolve_local_image(None, &image.to_string_lossy()).expect("resolve");
        assert_eq!(resolved.path, paths::storage_path(&image));
    }

    #[test]
    fn percent_encoded_destinations_are_decoded() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("notes/doc.md");
        let image = directory.path().join("notes/我的 图片.png");
        write_file(&document, b"# doc");
        write_file(&image, b"png");

        let resolved = resolve_local_image(
            Some(&document),
            "%E6%88%91%E7%9A%84%20%E5%9B%BE%E7%89%87.png",
        )
        .expect("resolve");
        assert_eq!(resolved.path, paths::storage_path(&image));
    }

    #[cfg(windows)]
    #[test]
    fn raw_windows_drive_destination_recovers_an_escaped_separator() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let image = directory.path().join(".hidden/image.png");
        write_file(&document, b"");
        write_file(&image, b"png");

        let raw = image.to_string_lossy().to_string();
        // Simulate CommonMark decoding `\.` in `\.hidden`.
        let decoded = raw.replace(r"\.hidden", ".hidden");
        assert_ne!(decoded, raw);
        assert!(matches!(
            resolve_local_image(Some(&document), &decoded),
            Err(ImageError::Missing)
        ));
        let resolved = resolve_local_image_with_raw(Some(&document), &decoded, Some(&raw))
            .expect("raw fallback");
        assert_eq!(resolved.path, paths::storage_path(&image));
    }

    #[test]
    fn relative_destination_requires_a_saved_document() {
        assert!(matches!(
            resolve_local_image(None, "images/a.png"),
            Err(ImageError::NoDocumentPath)
        ));
    }

    #[test]
    fn unsafe_destinations_are_rejected_before_filesystem_access() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        for destination in [
            "https://example.com/a.png",
            "http://example.com/a.png",
            "data:image/png;base64,AAAA",
            "file:///etc/passwd",
            "C:relative.png",
            "//server/share/a.png",
            r"\\server\share\a.png",
            r"\\.\PhysicalDrive0",
            "%5C%5Cserver%5Cshare%5Ca.png",
            "\0bad.png",
            "%00bad.png",
        ] {
            assert!(
                matches!(
                    resolve_local_image(Some(&document), destination),
                    Err(ImageError::UnsupportedScheme | ImageError::UnsupportedPath)
                ),
                "{destination:?} must be rejected"
            );
        }
    }

    #[test]
    fn missing_directory_and_oversize_files_are_typed_errors() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        assert!(matches!(
            resolve_local_image(Some(&document), "missing.png"),
            Err(ImageError::Missing)
        ));
        let subdirectory = directory.path().join("images");
        std::fs::create_dir_all(&subdirectory).expect("mkdir");
        assert!(matches!(
            resolve_local_image(Some(&document), "images"),
            Err(ImageError::NotAFile)
        ));
        let huge = subdirectory.join("huge.png");
        let file = std::fs::File::create(&huge).expect("create huge");
        file.set_len(MAX_IMAGE_FILE_BYTES + 1).expect("set len");
        assert!(matches!(
            resolve_local_image(Some(&document), "images/huge.png"),
            Err(ImageError::TooLarge)
        ));
    }
}
