//! Local Markdown link resolution.
//!
//! The core Markdown model stores a classified [`LinkTarget`] but never touches
//! the filesystem. This module is the only place that turns a local destination
//! into an absolute path. Links are intentionally limited to Markdown files:
//! other existing files are reported as unsupported instead of being handed to
//! the operating system's default application.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::{i18n, local_path, node_title, platform::paths};
use crate::core::markdown::LinkTarget;

/// Why a local Markdown link cannot be opened.
#[derive(Debug, Error)]
pub enum LinkError {
    #[error("The document has not been saved; save it before opening a relative link")]
    NoDocumentPath,
    #[error("Only Markdown files can be opened from links")]
    UnsupportedType,
    #[error("Link target does not exist: {0}")]
    Missing(PathBuf),
    #[error("Link target is not a file: {0}")]
    NotAFile(PathBuf),
    #[error("UNC, device, and invalid link paths are not supported")]
    UnsupportedPath,
    #[error("Could not read link target {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl LinkError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::NoDocumentPath => {
                i18n::tr("The document has not been saved; save it before opening a relative link")
                    .to_owned()
            }
            Self::UnsupportedType => {
                i18n::tr("Only Markdown files can be opened from links").to_owned()
            }
            Self::Missing(path) => i18n::trf(
                "Link target does not exist: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::NotAFile(path) => i18n::trf(
                "Link target is not a file: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::UnsupportedPath => {
                i18n::tr("UNC, device, and invalid link paths are not supported").to_owned()
            }
            Self::Io { path, source } => i18n::trf(
                "Could not read link target {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
        }
    }
}

/// Resolve a local link destination against the current document.
///
/// Only existing regular Markdown files are accepted. The returned path is
/// absolute but not canonicalized, so it keeps the spelling the user linked to
/// (including symlinks) while [`paths::path_key`] handles tab de-duplication.
pub fn resolve_local_link(
    document_path: Option<&Path>,
    destination: &str,
) -> Result<PathBuf, LinkError> {
    let relative = local_link_path(destination)?;
    if !node_title::is_markdown_path(&relative) {
        return Err(LinkError::UnsupportedType);
    }
    let candidate = if relative.is_absolute() {
        relative
    } else {
        let document_path = document_path.ok_or(LinkError::NoDocumentPath)?;
        let directory = document_path.parent().ok_or(LinkError::NoDocumentPath)?;
        directory.join(relative)
    };
    let candidate = paths::storage_path(&local_path::normalize_lexical(&candidate));

    let metadata = match std::fs::metadata(&candidate) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(LinkError::Missing(candidate));
        }
        Err(source) => {
            return Err(LinkError::Io {
                path: candidate,
                source,
            });
        }
    };
    if !metadata.is_file() {
        return Err(LinkError::NotAFile(candidate));
    }
    Ok(candidate)
}

/// Whether a destination inserted from the link dialog is a local Markdown
/// path. This is a lexical check; the target does not have to exist yet.
pub fn is_supported_local_link(destination: &str) -> bool {
    local_link_path(destination).is_ok_and(|path| node_title::is_markdown_path(&path))
}

/// Normalize a local destination for storage in Markdown.
///
/// Spaces, `%`, parentheses and other ASCII bytes that are unsafe in a bare
/// Markdown destination are percent-encoded. A literal `#` starts a fragment,
/// so a file name containing `#` must be written as `%23`; the fragment itself
/// is preserved verbatim (P2 resolves it, P1 only opens the file).
pub fn prepare_local_link_destination(destination: &str) -> Result<String, LinkError> {
    let (path, fragment) = decode_local_link(destination)?;
    if !node_title::is_markdown_path(Path::new(&path)) {
        return Err(LinkError::UnsupportedType);
    }
    let encoded = local_path::encode_destination(&path);
    Ok(match fragment {
        Some(fragment) => format!("{encoded}#{fragment}"),
        None => encoded,
    })
}

/// Resolve a [`LinkTarget`] known to be local.
///
/// Callers that already hold a classified target can keep the external branch
/// in one place; local targets are resolved here.
pub fn resolve_target(
    document_path: Option<&Path>,
    target: &LinkTarget,
) -> Result<PathBuf, LinkError> {
    resolve_local_link(document_path, target.destination.as_ref())
}

fn local_link_path(destination: &str) -> Result<PathBuf, LinkError> {
    let (path, _) = decode_local_link(destination)?;
    Ok(PathBuf::from(path))
}

fn decode_local_link(destination: &str) -> Result<(String, Option<String>), LinkError> {
    let destination = destination.trim();
    if destination.is_empty() {
        return Err(LinkError::UnsupportedPath);
    }
    // `#` starts a fragment. Percent-encoded `%23` stays part of the file name.
    let (path, fragment) = match destination.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment.to_owned())),
        None => (destination, None),
    };
    let path = local_path::percent_decode(path).ok_or(LinkError::UnsupportedPath)?;
    if path.is_empty() || path.contains('\0') || path.chars().any(char::is_control) {
        return Err(LinkError::UnsupportedPath);
    }
    if local_path::is_unc_or_device_path(&path) || local_path::looks_like_uri_scheme(&path) {
        return Err(LinkError::UnsupportedPath);
    }
    Ok((path, fragment))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent directory");
        }
        std::fs::write(path, b"# note\n").expect("write fixture");
    }

    #[test]
    fn relative_and_parent_links_resolve_against_the_document() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("notes/doc.md");
        let sibling = directory.path().join("notes/other.md");
        let parent = directory.path().join("shared.md");
        write_file(&document);
        write_file(&sibling);
        write_file(&parent);

        assert_eq!(
            resolve_local_link(Some(&document), "other.md").expect("sibling"),
            paths::storage_path(&sibling)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "../shared.md").expect("parent"),
            paths::storage_path(&parent)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "./other.md").expect("dot"),
            paths::storage_path(&sibling)
        );
    }

    #[test]
    fn absolute_and_percent_encoded_links_are_supported() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let target = directory.path().join("notes/我的 笔记.md");
        write_file(&document);
        write_file(&target);

        let encoded = "notes/%E6%88%91%E7%9A%84%20%E7%AC%94%E8%AE%B0.md";
        assert_eq!(
            resolve_local_link(Some(&document), encoded).expect("encoded"),
            paths::storage_path(&target)
        );
        assert_eq!(
            resolve_local_link(None, &target.to_string_lossy()).expect("absolute"),
            paths::storage_path(&target)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "notes/我的 笔记.md").expect("literal space"),
            paths::storage_path(&target)
        );
    }

    #[test]
    fn fragments_are_ignored_when_opening_the_file() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let target = directory.path().join("other.md");
        write_file(&document);
        write_file(&target);

        assert_eq!(
            resolve_local_link(Some(&document), "other.md#heading").expect("fragment"),
            paths::storage_path(&target)
        );
    }

    #[test]
    fn relative_links_need_a_saved_document() {
        let directory = tempfile::tempdir().expect("tempdir");
        let target = directory.path().join("other.md");
        write_file(&target);
        assert!(matches!(
            resolve_local_link(None, "other.md"),
            Err(LinkError::NoDocumentPath)
        ));
    }

    #[test]
    fn missing_directories_and_non_markdown_files_are_typed_errors() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        write_file(&document);

        assert!(matches!(
            resolve_local_link(Some(&document), "missing.md"),
            Err(LinkError::Missing(_))
        ));
        assert!(matches!(
            resolve_local_link(Some(&document), "."),
            Err(LinkError::UnsupportedType)
        ));
        let text = directory.path().join("notes.txt");
        write_file(&text);
        assert!(matches!(
            resolve_local_link(Some(&document), "notes.txt"),
            Err(LinkError::UnsupportedType)
        ));
        let fake = directory.path().join("folder.md");
        std::fs::create_dir(&fake).expect("create directory");
        assert!(matches!(
            resolve_local_link(Some(&document), "folder.md"),
            Err(LinkError::NotAFile(_))
        ));
    }

    #[test]
    fn unsafe_schemes_unc_and_control_bytes_are_rejected() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        write_file(&document);
        for destination in [
            "file:///C:/secret.md",
            "javascript:alert(1)",
            "javascript%3Aalert(1)",
            "%66ile%3A///C:/secret.md",
            "data:text/html,hi",
            "//server/share/a.md",
            r"\\server\share\a.md",
            "%2F%2Fserver/share/a.md",
            "a.md%00",
            "",
            "   ",
        ] {
            let result = resolve_local_link(Some(&document), destination);
            assert!(
                matches!(result, Err(LinkError::UnsupportedPath)),
                "{destination}: {result:?}"
            );
        }
    }

    #[test]
    fn prepare_encodes_unsafe_destination_bytes_and_keeps_fragments() {
        assert_eq!(
            prepare_local_link_destination("notes/a b.md").expect("space"),
            "notes/a%20b.md"
        );
        assert_eq!(
            prepare_local_link_destination("notes/a%23b.md").expect("encoded hash"),
            "notes/a%23b.md"
        );
        assert_eq!(
            prepare_local_link_destination("notes/a.md#b").expect("fragment"),
            "notes/a.md#b"
        );
        assert_eq!(
            prepare_local_link_destination("other.md#heading").expect("fragment"),
            "other.md#heading"
        );
        assert_eq!(
            prepare_local_link_destination("C:/notes/a b.md").expect("drive"),
            "C%3A/notes/a%20b.md"
        );
        assert!(matches!(
            prepare_local_link_destination("notes/a.txt"),
            Err(LinkError::UnsupportedType)
        ));
        assert!(matches!(
            prepare_local_link_destination("file:///C:/a.md"),
            Err(LinkError::UnsupportedPath)
        ));
    }

    #[test]
    fn supported_local_links_require_a_markdown_extension() {
        assert!(is_supported_local_link("notes/a.md"));
        assert!(is_supported_local_link("notes/a.markdown#heading"));
        assert!(!is_supported_local_link("notes/a.txt"));
        assert!(!is_supported_local_link("https://example.com/a.md"));
        assert!(!is_supported_local_link("#heading"));
    }

    #[test]
    fn error_messages_are_user_facing() {
        let error = LinkError::Missing(PathBuf::from("/tmp/a.md"));
        assert!(error.user_message().contains("/tmp/a.md"));
    }
}
