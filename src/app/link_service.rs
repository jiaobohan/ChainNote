//! Local link resolution.
//!
//! The core Markdown model stores a classified [`LinkTarget`] but never touches
//! the filesystem. This module is the only place that turns a local destination
//! into an absolute path. Existing files open in the app (non-Markdown files
//! use Source by default); directories map to their hidden folder note. Files
//! are never handed to the operating system's default application.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::file_ops;
use crate::app::folder_tree::folder_note_path;
use crate::app::{i18n, local_path, node_title, platform::paths};
use crate::core::analysis;
use crate::core::markdown::{LinkTarget, split_fragment};

/// Why a local link cannot be opened.
#[derive(Debug, Error)]
pub enum LinkError {
    #[error("The document has not been saved; save it before opening a relative link")]
    NoDocumentPath,
    #[error("Only existing files or document folders can be opened from links")]
    UnsupportedType,
    #[error("Link target does not exist: {0}")]
    Missing(PathBuf),
    #[error("Link target is not a file: {0}")]
    NotAFile(PathBuf),
    #[error("UNC, device, and invalid link paths are not supported")]
    UnsupportedPath,
    #[error("Invalid link anchor: {0}")]
    InvalidFragment(String),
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
                i18n::tr("Only existing files or document folders can be opened from links")
                    .to_owned()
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
            Self::InvalidFragment(fragment) => i18n::trf(
                "Invalid link anchor: {anchor}",
                &[("anchor", fragment.clone())],
            ),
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

/// A resolved local link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLocalLink {
    pub path: PathBuf,
    /// Percent-decoded fragment; an empty string means the top of the file.
    pub fragment: Option<String>,
}

/// Resolve a local link destination against the current document.
///
/// Only existing regular files and directories are accepted. Directories map
/// to their hidden folder note; other files open in the app. The returned path
/// is absolute but not canonicalized, so it keeps the spelling the user linked
/// to (including symlinks) while [`paths::path_key`] handles tab de-duplication.
pub fn resolve_local_link(
    document_path: Option<&Path>,
    destination: &str,
) -> Result<ResolvedLocalLink, LinkError> {
    let (relative, fragment) = decode_local_link(destination)?;
    let relative = PathBuf::from(relative);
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
            if let Some(note) = promoted_note_fallback(&candidate) {
                return Ok(ResolvedLocalLink {
                    path: note,
                    fragment,
                });
            }
            if let Some(restored) = demoted_file_fallback(&candidate) {
                return Ok(ResolvedLocalLink {
                    path: restored,
                    fragment,
                });
            }
            return Err(LinkError::Missing(candidate));
        }
        Err(source) => {
            return Err(LinkError::Io {
                path: candidate,
                source,
            });
        }
    };
    if metadata.is_dir() {
        let Some(note) = folder_note_path(&candidate) else {
            return Err(LinkError::UnsupportedType);
        };
        let note = paths::storage_path(&local_path::normalize_lexical(&note));
        let note_metadata = match std::fs::metadata(&note) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(LinkError::Missing(note));
            }
            Err(source) => {
                return Err(LinkError::Io { path: note, source });
            }
        };
        if !note_metadata.is_file() {
            return Err(LinkError::NotAFile(note));
        }
        return Ok(ResolvedLocalLink {
            path: note,
            fragment,
        });
    }
    if !metadata.is_file() {
        return Err(LinkError::NotAFile(candidate));
    }
    Ok(ResolvedLocalLink {
        path: candidate,
        fragment,
    })
}

/// Fallback for an old file-node link after promotion changed `foo.md` into
/// the folder node `foo/.foo.md`.
///
/// Only runs after the direct candidate reported `NotFound`, so a newer
/// `foo.md` always shadows the hidden folder note. The fallback must be a
/// regular file; permission and metadata errors keep the original failure.
fn existing_regular_file(path: &Path) -> Option<PathBuf> {
    std::fs::metadata(path)
        .ok()?
        .is_file()
        .then(|| paths::storage_path(&local_path::normalize_lexical(path)))
}

fn promoted_note_fallback(candidate: &Path) -> Option<PathBuf> {
    let note = file_ops::promoted_note_path(candidate)?;
    existing_regular_file(&note)
}

/// Compatibility fallback after a folder node was demoted back to a file:
/// old directory links (`foo`, `foo/`) and hidden-note links (`foo/.foo.md`)
/// resolve to the restored `foo.md` when the direct candidate is missing.
///
/// Only extensionless candidates without a leading dot try the `foo` ->
/// `foo.md` shape; direct paths and directories always win when they exist.
fn demoted_file_fallback(candidate: &Path) -> Option<PathBuf> {
    if let Some(file) = file_ops::demoted_note_path(candidate)
        && let Some(found) = existing_regular_file(&file)
    {
        return Some(found);
    }
    let name = candidate.file_name()?;
    if name.is_empty() || name.to_string_lossy().starts_with('.') || candidate.extension().is_some()
    {
        return None;
    }
    existing_regular_file(&candidate.with_extension("md"))
}

/// Whether a destination inserted from the link dialog is lexically a Markdown
/// path or a trailing-slash folder. Existing non-Markdown files are checked
/// separately with the active document path.
pub fn is_supported_local_link(destination: &str) -> bool {
    local_link_path(destination).is_ok_and(|path| node_title::is_markdown_path(&path))
}

/// Normalize a local destination for storage in Markdown.
///
/// Spaces, `%`, parentheses and other ASCII bytes that are unsafe in a bare
/// Markdown destination are percent-encoded. A literal `#` starts a fragment,
/// so a file name containing `#` must be written as `%23`; the fragment itself
/// is decoded and normalized to the same GitHub-style heading slug used by
/// anchor lookup (P2).
pub fn prepare_local_link_destination(destination: &str) -> Result<String, LinkError> {
    prepare_local_link_destination_at(None, destination)
}

/// Normalize a local destination with the active document for existence
/// checks. Existing files (any extension) and directories are accepted;
/// missing non-Markdown paths are still rejected.
pub fn prepare_local_link_destination_at(
    document_path: Option<&Path>,
    destination: &str,
) -> Result<String, LinkError> {
    let (path, fragment) = decode_local_link(destination)?;
    let path_ref = Path::new(&path);
    if !node_title::is_markdown_path(path_ref)
        && !is_existing_destination(document_path, path_ref, &path)
    {
        return Err(LinkError::UnsupportedType);
    }
    let encoded = local_path::encode_destination(&path);
    Ok(match fragment {
        Some(fragment) => format!("{encoded}#{}", anchor_slug(&fragment)?),
        None => encoded,
    })
}

fn is_existing_destination(document_path: Option<&Path>, path: &Path, text: &str) -> bool {
    if text.ends_with(['/', '\\']) {
        return true;
    }
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        let Some(document_path) = document_path else {
            return false;
        };
        let Some(directory) = document_path.parent() else {
            return false;
        };
        directory.join(path)
    };
    let candidate = local_path::normalize_lexical(&candidate);
    candidate.is_file() || candidate.is_dir() || demoted_file_fallback(&candidate).is_some()
}

/// Normalize an anchor-only destination (`#heading`) for insertion.
pub fn prepare_anchor_destination(fragment: &str) -> Result<String, LinkError> {
    let decoded = decode_fragment(fragment)?;
    Ok(format!("#{}", anchor_slug(&decoded)?))
}

/// Resolve a [`LinkTarget`] known to be local.
///
/// Callers that already hold a classified target can keep the external branch
/// in one place; local targets are resolved here.
pub fn resolve_target(
    document_path: Option<&Path>,
    target: &LinkTarget,
) -> Result<ResolvedLocalLink, LinkError> {
    resolve_local_link(document_path, target.destination.as_ref())
}

/// Percent-decode a raw fragment without treating `+` as a space.
pub fn decode_fragment(fragment: &str) -> Result<String, LinkError> {
    let decoded = local_path::percent_decode(fragment)
        .ok_or_else(|| LinkError::InvalidFragment(fragment.to_owned()))?;
    if decoded.chars().any(char::is_control) {
        return Err(LinkError::InvalidFragment(fragment.to_owned()));
    }
    Ok(decoded)
}

fn anchor_slug(fragment: &str) -> Result<String, LinkError> {
    if fragment.is_empty() {
        // A bare `#` means the top of the target document.
        return Ok(String::new());
    }
    let slug = analysis::slugify_heading(fragment);
    if slug.is_empty() {
        return Err(LinkError::InvalidFragment(fragment.to_owned()));
    }
    Ok(slug)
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
    let (path, fragment) = split_fragment(destination);
    let path = local_path::percent_decode(path).ok_or(LinkError::UnsupportedPath)?;
    if path.is_empty() || path.contains('\0') || path.chars().any(char::is_control) {
        return Err(LinkError::UnsupportedPath);
    }
    if local_path::is_unc_or_device_path(&path) || local_path::looks_like_uri_scheme(&path) {
        return Err(LinkError::UnsupportedPath);
    }
    let fragment = fragment.map(decode_fragment).transpose()?;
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
            resolve_local_link(Some(&document), "other.md")
                .expect("sibling")
                .path,
            paths::storage_path(&sibling)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "../shared.md")
                .expect("parent")
                .path,
            paths::storage_path(&parent)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "./other.md")
                .expect("dot")
                .path,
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
            resolve_local_link(Some(&document), encoded)
                .expect("encoded")
                .path,
            paths::storage_path(&target)
        );
        assert_eq!(
            resolve_local_link(None, &target.to_string_lossy())
                .expect("absolute")
                .path,
            paths::storage_path(&target)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "notes/我的 笔记.md")
                .expect("literal space")
                .path,
            paths::storage_path(&target)
        );
    }

    #[test]
    fn fragments_are_decoded_and_opening_the_file_keeps_them_for_the_jump() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let target = directory.path().join("other.md");
        write_file(&document);
        write_file(&target);

        let resolved =
            resolve_local_link(Some(&document), "other.md#Hello%20World").expect("fragment");
        assert_eq!(resolved.path, paths::storage_path(&target));
        assert_eq!(resolved.fragment.as_deref(), Some("Hello World"));

        let top = resolve_local_link(Some(&document), "other.md#").expect("top fragment");
        assert_eq!(top.path, paths::storage_path(&target));
        assert_eq!(top.fragment.as_deref(), Some(""));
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
    fn missing_paths_and_non_files_are_typed_errors() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        write_file(&document);

        assert!(matches!(
            resolve_local_link(Some(&document), "missing.md"),
            Err(LinkError::Missing(_))
        ));
        assert!(matches!(
            resolve_local_link(Some(&document), "."),
            Err(LinkError::Missing(_))
        ));
        let text = directory.path().join("notes.txt");
        write_file(&text);
        let text_target = resolve_local_link(Some(&document), "notes.txt").expect("text file");
        assert_eq!(text_target.path, paths::storage_path(&text));
        let fake = directory.path().join("folder.md");
        std::fs::create_dir(&fake).expect("create directory");
        assert!(matches!(
            resolve_local_link(Some(&document), "folder.md"),
            Err(LinkError::Missing(_))
        ));
    }

    #[test]
    fn folder_links_map_to_the_hidden_folder_note_and_keep_fragments() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let folder = directory.path().join("notes");
        let note = folder.join(".notes.md");
        write_file(&document);
        write_file(&note);

        let by_name = resolve_local_link(Some(&document), "notes").expect("folder name");
        let by_slash = resolve_local_link(Some(&document), "notes/").expect("folder slash");
        let expected = paths::storage_path(&note);
        assert_eq!(by_name.path, expected);
        assert_eq!(by_name.path, by_slash.path);
        assert_eq!(by_name.fragment, None);

        let with_fragment =
            resolve_local_link(Some(&document), "notes/#标题").expect("folder fragment");
        assert_eq!(with_fragment.path, expected);
        assert_eq!(with_fragment.fragment.as_deref(), Some("标题"));

        let missing_note_folder = directory.path().join("empty");
        std::fs::create_dir(&missing_note_folder).expect("empty folder");
        assert!(matches!(
            resolve_local_link(Some(&document), "empty"),
            Err(LinkError::Missing(path)) if path.ends_with(".empty.md")
        ));
    }

    #[test]
    fn missing_promoted_file_links_fall_back_to_the_hidden_folder_note() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let note = directory.path().join("notes/.notes.md");
        write_file(&document);
        write_file(&note);
        let expected = paths::storage_path(&note);

        for destination in ["notes.md", "notes.markdown", "./notes.md", "notes.md#标题"] {
            let resolved = resolve_local_link(Some(&document), destination)
                .unwrap_or_else(|error| panic!("{destination}: {error}"));
            assert_eq!(resolved.path, expected, "{destination}");
        }
        let fragment =
            resolve_local_link(Some(&document), "notes.md#标题").expect("fragment fallback");
        assert_eq!(fragment.fragment.as_deref(), Some("标题"));

        let subdir = directory.path().join("sub/doc.md");
        write_file(&subdir);
        let parent_link = resolve_local_link(Some(&subdir), "../notes.md").expect("parent rel");
        assert_eq!(parent_link.path, expected);

        let absolute = paths::storage_path(&directory.path().join("notes.md"));
        let absolute_link =
            resolve_local_link(Some(&document), absolute.to_string_lossy().as_ref())
                .expect("absolute fallback");
        assert_eq!(absolute_link.path, expected);
    }

    #[test]
    fn fallback_never_shadows_an_existing_file_or_folder_rule() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let note = directory.path().join("notes/.notes.md");
        write_file(&document);
        write_file(&note);
        let primary = directory.path().join("notes.md");
        write_file(&primary);
        assert_eq!(
            resolve_local_link(Some(&document), "notes.md")
                .expect("primary wins")
                .path,
            paths::storage_path(&primary)
        );

        std::fs::remove_file(&primary).expect("remove primary");
        std::fs::remove_file(&note).expect("remove hidden note");
        assert!(matches!(
            resolve_local_link(Some(&document), "notes.md"),
            Err(LinkError::Missing(path)) if path.ends_with("notes.md")
        ));

        let folder_without_note = directory.path().join("empty/.empty.md");
        let _ = folder_without_note;
        std::fs::create_dir(directory.path().join("empty")).expect("empty folder");
        assert!(matches!(
            resolve_local_link(Some(&document), "empty.md"),
            Err(LinkError::Missing(_))
        ));
        let text = directory.path().join("other.txt");
        write_file(&text);
        let _ = resolve_local_link(Some(&document), "other.txt").expect("text target");
        assert!(matches!(
            resolve_local_link(Some(&document), "missing.txt"),
            Err(LinkError::Missing(_))
        ));
    }

    #[test]
    fn missing_demoted_folder_links_resolve_to_the_restored_file() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let restored = directory.path().join("notes.md");
        write_file(&document);
        write_file(&restored);
        let expected = paths::storage_path(&restored);

        for destination in ["notes", "notes/", "notes#标题", "notes/.notes.md"] {
            let resolved = resolve_local_link(Some(&document), destination)
                .unwrap_or_else(|error| panic!("{destination}: {error}"));
            assert_eq!(resolved.path, expected, "{destination}");
        }
        let fragment = resolve_local_link(Some(&document), "notes#标题").expect("fragment");
        assert_eq!(fragment.fragment.as_deref(), Some("标题"));
        assert_eq!(
            prepare_local_link_destination_at(Some(&document), "notes").expect("folder link"),
            "notes"
        );
    }

    #[test]
    fn inverse_fallback_never_shadows_existing_folders_or_other_extensions() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let folder = directory.path().join("notes");
        let note = folder.join(".notes.md");
        let restored = directory.path().join("notes.md");
        write_file(&document);
        write_file(&note);
        write_file(&restored);
        assert_eq!(
            resolve_local_link(Some(&document), "notes")
                .expect("folder wins")
                .path,
            paths::storage_path(&note)
        );
        assert_eq!(
            resolve_local_link(Some(&document), "notes.md")
                .expect("file wins")
                .path,
            paths::storage_path(&restored)
        );

        std::fs::remove_dir_all(&folder).expect("remove folder");
        std::fs::remove_file(&restored).expect("remove restored");
        assert!(matches!(
            resolve_local_link(Some(&document), "notes"),
            Err(LinkError::Missing(_))
        ));
        write_file(&directory.path().join("note.txt.md"));
        assert!(matches!(
            resolve_local_link(Some(&document), "note.txt"),
            Err(LinkError::Missing(_))
        ));
    }

    #[test]
    fn folder_destinations_are_accepted_when_the_directory_exists() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let folder = directory.path().join("notes");
        write_file(&document);
        std::fs::create_dir(&folder).expect("folder");

        assert_eq!(
            prepare_local_link_destination_at(Some(&document), "notes").expect("folder"),
            "notes"
        );
        assert_eq!(
            prepare_local_link_destination_at(Some(&document), "notes/#标题")
                .expect("folder fragment"),
            "notes/#标题"
        );
        assert!(matches!(
            prepare_local_link_destination_at(Some(&document), "missing"),
            Err(LinkError::UnsupportedType)
        ));
        let text = directory.path().join("notes.txt");
        write_file(&text);
        assert_eq!(
            prepare_local_link_destination_at(Some(&document), "notes.txt").expect("text file"),
            "notes.txt"
        );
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
    fn non_markdown_files_are_valid_link_targets() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let note = directory.path().join("notes.txt");
        write_file(&document);
        write_file(&note);

        let resolved = resolve_local_link(Some(&document), "notes.txt").expect("text file");
        assert_eq!(resolved.path, paths::storage_path(&note));
        assert_eq!(resolved.fragment, None);
        assert_eq!(
            prepare_local_link_destination_at(Some(&document), "notes.txt").expect("text file"),
            "notes.txt"
        );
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
            prepare_local_link_destination("other.md#Hello%20World").expect("fragment"),
            "other.md#hello-world"
        );
        assert_eq!(
            prepare_local_link_destination("other.md#").expect("top fragment"),
            "other.md#"
        );
        assert_eq!(
            prepare_anchor_destination("Hello, World!").expect("anchor"),
            "#hello-world"
        );
        assert_eq!(prepare_anchor_destination("").expect("top"), "#");
        assert!(matches!(
            prepare_anchor_destination("!!!"),
            Err(LinkError::InvalidFragment(_))
        ));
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
        let error = LinkError::InvalidFragment("!!!".to_owned());
        assert!(error.user_message().contains("!!!"));
    }
}
