//! Local image resolution for WYSIWYG rows and standalone image tabs.
//!
//! Markdown image destinations are literal strings. This module is the only
//! place that turns an image destination into a local filesystem path; the core
//! model and WYSIWYG layout never touch the filesystem. Decoding and caching of
//! `slint::Image` values stay in `ui_bridge`, so the app layer does not expose
//! Slint types.
//!
//! Safety policy (roadmap P7/P11):
//! - relative destinations resolve against the Markdown file's directory;
//! - absolute local paths are allowed;
//! - remote URLs, `data:`, `file:`, other URI schemes, UNC paths and Windows
//!   device paths are rejected;
//! - only regular files up to [`MAX_IMAGE_FILE_BYTES`] are accepted;
//! - the Markdown source is never modified.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::i18n;
use crate::app::local_path;
use crate::app::platform::paths;

/// Upper bound for a single local image file.
///
/// This limits the encoded file, not decoded pixels. Limiting the source file
/// keeps the synchronous Slint decode bounded for ordinary documents and image
/// tabs; natural-size rendering, resizing and refresh remain later P7 stages.
pub const MAX_IMAGE_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Upper bound for decoded pixels (32 MP).
///
/// The encoded file limit alone cannot stop a highly compressed image from
/// allocating a huge RGBA surface. The UI bridge checks this after decoding and
/// skips display when the limit is exceeded.
pub const MAX_IMAGE_PIXELS: u64 = 32 * 1024 * 1024;

/// Extensions accepted as local images, matched case-insensitively.
///
/// The paste path and the standalone image-tab path share this list so a file
/// that can be pasted can also be opened directly.
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "svgz",
];

/// Whether `path` uses an extension that the image loader understands.
///
/// The check is extension-only: a corrupt or mislabeled file is accepted here
/// and reported as a typed decode failure by the UI bridge.
pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

/// Validate an already-resolved local image path without percent-decoding it.
///
/// Markdown destinations go through [`resolve_local_image`] because they are
/// URL-like. A path that came from a file dialog, folder tree, session, or CLI
/// must keep its literal spelling, including `%` characters.
pub fn validate_image_path(path: &Path) -> Result<ResolvedImage, ImageError> {
    let raw = path.to_string_lossy();
    let candidate = paths::storage_path(path);
    let text = candidate.to_string_lossy();
    if raw.contains('\0')
        || text.contains('\0')
        || local_path::is_unc_or_device_path(&raw)
        || local_path::is_unc_or_device_path(&text)
    {
        return Err(ImageError::UnsupportedPath);
    }
    validate_image_file(candidate)
}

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
        !raw.trim().is_empty()
            && *raw != destination
            && local_path::is_windows_drive_path(raw.trim())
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
    let destination = local_path::percent_decode(destination).ok_or(ImageError::UnsupportedPath)?;
    if destination.contains('\0') || local_path::is_unc_or_device_path(&destination) {
        return Err(ImageError::UnsupportedPath);
    }
    if local_path::looks_like_uri_scheme(&destination) {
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
    validate_image_file(paths::storage_path(&candidate))
}

fn validate_image_file(candidate: PathBuf) -> Result<ResolvedImage, ImageError> {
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
    fn image_extensions_are_shared_and_case_insensitive() {
        for name in [
            "a.png", "a.JPG", "a.jpeg", "a.gif", "a.webp", "a.bmp", "a.ico", "a.svg", "a.SVGZ",
        ] {
            assert!(is_image_path(Path::new(name)), "{name} should be an image");
        }
        for name in ["a.md", "a.txt", "a.png.bak", "png"] {
            assert!(
                !is_image_path(Path::new(name)),
                "{name} should not be an image"
            );
        }
    }

    #[test]
    fn direct_image_paths_reject_unc_and_device_paths() {
        for path in [
            r"\\server\share\a.png",
            r"\\.\PhysicalDrive0\a.png",
            r"//server/share/a.png",
        ] {
            assert!(
                matches!(
                    validate_image_path(Path::new(path)),
                    Err(ImageError::UnsupportedPath)
                ),
                "{path:?} must be rejected"
            );
        }
    }

    #[test]
    fn direct_image_paths_keep_literal_percent_characters() {
        let directory = tempfile::tempdir().expect("tempdir");
        let image = directory.path().join("100% done.png");
        write_file(&image, b"png");

        let resolved = validate_image_path(&image).expect("literal path");
        assert_eq!(resolved.path, paths::storage_path(&image));
        assert!(resolved.bytes > 0);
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
