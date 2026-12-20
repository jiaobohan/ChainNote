//! Safe create/rename/trash operations for the workspace folder tree.
//!
//! All names are validated here before touching the filesystem. Dot-prefixed
//! names are allowed except the target folder's own reserved note name
//! (`<folder>/.<folder-name>.md`). The tree keeps
//! its existing lazy-scanning responsibility; this module only performs one
//! operation and returns the new path. Callers refresh the affected tree and
//! update open-tab paths through `TabManager`.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::file_service;
use crate::app::folder_tree::{folder_node_for_document, folder_note_path, is_folder_note_name};
use crate::app::i18n;
use crate::app::platform::{paths, trash};
use crate::app::reference_sync;
use crate::core::document::LineEnding;

/// Longest accepted single path component (characters).
const MAX_NAME_CHARS: usize = 255;
/// Default extension for new notes that do not already have one.
const DEFAULT_NOTE_EXTENSION: &str = "md";
/// Upper bound for numbered copy/collision candidates (`name-2` ...).
const MAX_COPY_NAME_ATTEMPTS: u32 = 1_000;

/// File-operation failures. Every message is user-facing and path-safe.
#[derive(Debug, Error)]
pub enum FileOpError {
    #[error("Name cannot be empty")]
    EmptyName,
    #[error("Name cannot be “.” or “..”")]
    RelativeName,
    #[error("“{0}” is reserved for a folder note and cannot be used for another file or folder")]
    ReservedNote(PathBuf),
    #[error("Name “{0}” contains invalid characters")]
    InvalidCharacter(String),
    #[error("Name “{0}” cannot end with a dot")]
    TrailingDot(String),
    #[error("Name “{0}” is a reserved system name")]
    ReservedName(String),
    #[error("Name is too long (maximum {MAX_NAME_CHARS} characters)")]
    NameTooLong,
    #[error("Name is unchanged")]
    Unchanged,
    #[error("Only Markdown notes can have child nodes: {0}")]
    NotNote(PathBuf),
    #[error("Already in that folder")]
    SameParent,
    #[error("Cannot move a folder into itself or its subfolder")]
    MoveIntoSelf,
    #[error("Cannot copy a folder into itself or its subfolder")]
    CopyIntoSelf,
    #[error("Cannot paste an item into itself")]
    PasteIntoSelf,
    #[error("No files in the clipboard")]
    NoFilesInClipboard,
    #[error("Symbolic links are not supported: {0}")]
    Symlink(PathBuf),
    #[error("This entry type is not supported: {0}")]
    UnsupportedEntry(PathBuf),
    #[error("Could not find an available name in {dir}: {name}")]
    NoAvailableName { dir: PathBuf, name: String },
    #[error("File or folder does not exist: {0}")]
    Missing(PathBuf),
    #[error("Target already exists: {0}")]
    AlreadyExists(PathBuf),
    #[error("Parent is missing or is not a directory: {0}")]
    NotDirectory(PathBuf),
    #[error("Could not inspect {path}: {source}")]
    Inspect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not read directory {path}: {source}")]
    ReadDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not create {path}: {source}")]
    Create {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not rename {path}: {source}")]
    Rename {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not move {path}: {source}")]
    Move {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not delete {path}: {source}")]
    Remove {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Could not update links in {path}: {source}")]
    Rewrite {
        path: PathBuf,
        #[source]
        source: file_service::FileError,
    },
    #[error("Could not copy to {path}: {source}")]
    Copy {
        path: PathBuf,
        #[source]
        source: file_service::FileError,
    },
    #[error(transparent)]
    Trash(#[from] trash::TrashError),
}

impl FileOpError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::EmptyName => i18n::tr("Name cannot be empty").to_owned(),
            Self::RelativeName => i18n::tr("Name cannot be “.” or “..”").to_owned(),
            Self::ReservedNote(path) => i18n::trf(
                "“{name}” is reserved for a folder note and cannot be used for another file or folder",
                &[("name", path.display().to_string())],
            ),
            Self::InvalidCharacter(name) => i18n::trf(
                "Name “{name}” contains invalid characters",
                &[("name", name.clone())],
            ),
            Self::TrailingDot(name) => i18n::trf(
                "Name “{name}” cannot end with a dot",
                &[("name", name.clone())],
            ),
            Self::ReservedName(name) => i18n::trf(
                "Name “{name}” is a reserved system name",
                &[("name", name.clone())],
            ),
            Self::NameTooLong => i18n::trf(
                "Name is too long (maximum {max} characters)",
                &[("max", MAX_NAME_CHARS.to_string())],
            ),
            Self::Unchanged => i18n::tr("Name is unchanged").to_owned(),
            Self::NotNote(path) => i18n::trf(
                "Only Markdown notes can have child nodes: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::SameParent => i18n::tr("Already in that folder").to_owned(),
            Self::MoveIntoSelf => {
                i18n::tr("Cannot move a folder into itself or its subfolder").to_owned()
            }
            Self::CopyIntoSelf => {
                i18n::tr("Cannot copy a folder into itself or its subfolder").to_owned()
            }
            Self::PasteIntoSelf => i18n::tr("Cannot paste an item into itself").to_owned(),
            Self::NoFilesInClipboard => i18n::tr("No files in the clipboard").to_owned(),
            Self::Symlink(path) => i18n::trf(
                "Symbolic links are not supported: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::UnsupportedEntry(path) => i18n::trf(
                "This entry type is not supported: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::NoAvailableName { dir, name } => i18n::trf(
                "Could not find an available name in {dir}: {name}",
                &[("dir", dir.display().to_string()), ("name", name.clone())],
            ),
            Self::Missing(path) => i18n::trf(
                "File or folder does not exist: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::AlreadyExists(path) => i18n::trf(
                "Target already exists: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::NotDirectory(path) => i18n::trf(
                "Parent is missing or is not a directory: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::Inspect { path, source } => i18n::trf(
                "Could not inspect {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::ReadDirectory { path, source } => i18n::trf(
                "Could not read directory {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::Create { path, source } => i18n::trf(
                "Could not create {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::Rename { path, source } => i18n::trf(
                "Could not rename {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::Move { path, source } => i18n::trf(
                "Could not move {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::Remove { path, source } => i18n::trf(
                "Could not delete {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::Rewrite { path, source } => i18n::trf(
                "Could not update links in {path}: {error}",
                &[
                    ("path", path.display().to_string()),
                    ("error", source.user_message()),
                ],
            ),
            Self::Copy { path, source } => i18n::trf(
                "Could not copy to {path}: {error}",
                &[
                    ("path", path.display().to_string()),
                    ("error", source.user_message()),
                ],
            ),
            Self::Trash(error) => error.user_message(),
        }
    }
}

/// Create an empty file in `parent`.
///
/// A name without an extension gets `.md`; an explicit extension is preserved.
pub fn create_file(parent: &Path, input: &str) -> Result<PathBuf, FileOpError> {
    ensure_directory(parent)?;
    let name = new_note_file_name(input, parent)?;
    let path = parent.join(&name);
    ensure_available(parent, &path, None)?;
    create_empty_file(&path).map(|()| path)
}

/// Create a child note under `source` and promote the source file when needed.
///
/// A file node is promoted to the folder node `<stem>/` and its content moves
/// to the hidden note `<stem>/.<stem>.md`. Existing folder contents are kept.
/// The source is restored if creating the child fails. A source without
/// content is not kept as an empty hidden note, so `note` may point at a
/// missing file just like a folder that never had a note.
pub fn create_child_note(source: &Path, input: &str) -> Result<CreatedChild, FileOpError> {
    let (folder, note) = prepare_note_promotion(source)?;
    let child_name = new_note_file_name(input, &folder)?;
    let child = folder.join(&child_name);
    if fs::symlink_metadata(&child).is_ok() {
        return Err(FileOpError::AlreadyExists(child));
    }

    let promotion = promote_note_to_folder(source, &folder, &note)?;
    if let Err(error) = create_empty_file(&child) {
        rollback_promotion(source, &promotion);
        return Err(error);
    }
    if let Err(error) = rewrite_promoted_note(source, &promotion.note) {
        let _ = fs::remove_file(&child);
        rollback_promotion(source, &promotion);
        return Err(error);
    }
    finish_promoted_note(&promotion.note);
    Ok(CreatedChild {
        folder: promotion.folder,
        note: promotion.note,
        child,
        created_folder: promotion.created_folder,
    })
}

/// Validate a source file node and its future folder/hidden-note paths
/// without changing the filesystem.
fn prepare_note_promotion(source: &Path) -> Result<(PathBuf, PathBuf), FileOpError> {
    let metadata = fs::symlink_metadata(source).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            FileOpError::Missing(source.to_path_buf())
        } else {
            FileOpError::Move {
                path: source.to_path_buf(),
                source: error,
            }
        }
    })?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(FileOpError::NotNote(source.to_path_buf()));
    }
    let folder =
        note_folder_path(source).ok_or_else(|| FileOpError::NotNote(source.to_path_buf()))?;
    let note =
        folder_note_path(&folder).ok_or_else(|| FileOpError::NotNote(source.to_path_buf()))?;
    if fs::symlink_metadata(&note).is_ok() {
        return Err(FileOpError::AlreadyExists(note));
    }
    Ok((folder, note))
}

/// Restore the source note and remove an empty folder created by a failed
/// promotion. Best-effort cleanup keeps the original failure actionable.
fn rollback_promotion(source: &Path, promotion: &Promotion) {
    let _ = fs::rename(&promotion.note, source);
    if promotion.created_folder {
        let _ = fs::remove_dir(&promotion.folder);
    }
}

/// A promoted folder note has no content of its own when it was blank; keep
/// the folder node virtual instead of leaving an empty hidden file.
fn finish_promoted_note(note: &Path) {
    if note_is_blank(note) {
        let _ = fs::remove_file(note);
    }
}

/// Keep relative references inside the promoted note pointing at the same
/// files after the document moved one directory deeper. Unreadable or invalid
/// UTF-8 notes keep their original bytes; such a file promotes as before.
fn rewrite_promoted_note(old_path: &Path, note: &Path) -> Result<(), FileOpError> {
    let Some(prepared) = prepare_note_rewrite(note, old_path, note) else {
        return Ok(());
    };
    write_prepared_rewrite(note, &prepared)
}

struct PreparedNoteRewrite {
    text: String,
    line_ending: LineEnding,
    has_bom: bool,
}

/// Read a note at `read_path` and compute its rewritten text for a move from
/// `old_path` to `new_path`. Unreadable or invalid UTF-8 files return `None`
/// so callers leave their bytes untouched.
fn prepare_note_rewrite(
    read_path: &Path,
    old_path: &Path,
    new_path: &Path,
) -> Option<PreparedNoteRewrite> {
    let content = file_service::read(read_path).ok()?;
    let text = reference_sync::apply_document_move_edits(&content.text, old_path, new_path)?;
    Some(PreparedNoteRewrite {
        text,
        line_ending: content.line_ending,
        has_bom: content.has_bom,
    })
}

fn write_prepared_rewrite(path: &Path, prepared: &PreparedNoteRewrite) -> Result<(), FileOpError> {
    file_service::write_atomic(
        path,
        file_service::SaveContent {
            text: &prepared.text,
            line_ending: prepared.line_ending,
            has_bom: prepared.has_bom,
        },
    )
    .map_err(|source| FileOpError::Rewrite {
        path: path.to_path_buf(),
        source,
    })
}

/// Result of promoting a file node and creating its first child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedChild {
    pub folder: PathBuf,
    pub note: PathBuf,
    pub child: PathBuf,
    pub created_folder: bool,
}

/// Folder that backs a Markdown file node, for `<stem>.md` and
/// `<stem>.markdown`. Attachments and dot-prefixed notes have no folder target.
pub fn note_folder_path(note: &Path) -> Option<PathBuf> {
    let extension = note.extension()?;
    if extension != OsStr::new("md") && extension != OsStr::new("markdown") {
        return None;
    }
    let stem = note.file_stem()?;
    if stem.is_empty() || stem.to_string_lossy().starts_with('.') {
        return None;
    }
    Some(note.parent()?.join(stem))
}

/// Hidden folder note that a promoted file node moves to.
///
/// Shared by resolution fallback (`foo.md` -> `foo/.foo.md`) and promotion
/// path rules; only lowercase `.md`/`.markdown` non-dot notes qualify.
pub fn promoted_note_path(note: &Path) -> Option<PathBuf> {
    let folder = note_folder_path(note)?;
    folder_note_path(&folder)
}

/// Visible sibling note restored when a folder node is demoted to a file node.
///
/// Inverse of [`promoted_note_path`] in path shape only: `foo/.foo.md` maps to
/// `foo.md`. The caller still checks that the restored regular file exists.
pub fn demoted_note_path(note: &Path) -> Option<PathBuf> {
    let folder = folder_node_for_document(note)?;
    let name = folder.file_name()?;
    if name.is_empty() || name.to_string_lossy().starts_with('.') {
        return None;
    }
    let mut file_name = name.to_os_string();
    file_name.push(".md");
    Some(folder.parent()?.join(file_name))
}

/// Result of demoting a folder node back to a file node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemotedFolder {
    pub folder: PathBuf,
    pub note: PathBuf,
    pub restored: PathBuf,
}

/// Restore a folder node to `<parent>/<folder>.md` after its last child was
/// removed.
///
/// Returns `Ok(None)` when the folder must stay a folder: it is the protected
/// workspace root or outside the root, has no hidden folder note, still
/// contains any entry besides that note, or the restored path already exists.
/// The workspace root is rejected even though it has a hidden root note so the
/// note is never moved outside the workspace.
pub fn demote_folder_after_child_delete(
    folder: &Path,
    workspace_root: &Path,
) -> Result<Option<DemotedFolder>, FileOpError> {
    if paths::path_key(folder) == paths::path_key(workspace_root)
        || !paths::is_within(folder, workspace_root)
    {
        return Ok(None);
    }
    let metadata = match fs::symlink_metadata(folder) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(FileOpError::ReadDirectory {
                path: folder.to_path_buf(),
                source,
            });
        }
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Ok(None);
    }
    let Some(name) = folder.file_name() else {
        return Ok(None);
    };
    if name.is_empty() || name.to_string_lossy().starts_with('.') {
        return Ok(None);
    }
    let Some(note) = folder_note_path(folder) else {
        return Ok(None);
    };
    let note_metadata = match fs::symlink_metadata(&note) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(FileOpError::ReadDirectory {
                path: note.clone(),
                source,
            });
        }
    };
    if !note_metadata.is_file() || note_metadata.file_type().is_symlink() {
        return Ok(None);
    }

    let note_key = paths::path_key(&note);
    let mut saw_note = false;
    let reader = fs::read_dir(folder).map_err(|source| FileOpError::ReadDirectory {
        path: folder.to_path_buf(),
        source,
    })?;
    for entry in reader {
        let entry = entry.map_err(|source| FileOpError::ReadDirectory {
            path: folder.to_path_buf(),
            source,
        })?;
        if !saw_note && paths::path_key(&entry.path()) == note_key {
            saw_note = true;
        } else {
            return Ok(None);
        }
    }
    if !saw_note {
        return Ok(None);
    }

    let Some(parent) = folder.parent() else {
        return Ok(None);
    };
    let mut restored_name = name.to_os_string();
    restored_name.push(".md");
    let restored = parent.join(restored_name);
    match ensure_available(parent, &restored, None) {
        Ok(()) => {}
        Err(FileOpError::AlreadyExists(_)) => return Ok(None),
        Err(error) => return Err(error),
    }

    let prepared = prepare_note_rewrite(&note, &note, &restored);
    if let Err(source) = fs::rename(&note, &restored) {
        return Err(FileOpError::Rename { path: note, source });
    }
    if let Err(source) = fs::remove_dir(folder) {
        let _ = fs::rename(&restored, &note);
        return Err(FileOpError::Remove {
            path: folder.to_path_buf(),
            source,
        });
    }
    if let Some(prepared) = prepared
        && let Err(error) = write_prepared_rewrite(&restored, &prepared)
    {
        let _ = fs::create_dir(folder);
        let _ = fs::rename(&restored, &note);
        return Err(error);
    }
    Ok(Some(DemotedFolder {
        folder: folder.to_path_buf(),
        note,
        restored,
    }))
}

fn promote_note_to_folder(
    source: &Path,
    folder: &Path,
    note: &Path,
) -> Result<Promotion, FileOpError> {
    let created_folder = match fs::symlink_metadata(folder) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => false,
        Ok(_) => return Err(FileOpError::NotDirectory(folder.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(folder).map_err(|source| FileOpError::Create {
                path: folder.to_path_buf(),
                source,
            })?;
            true
        }
        Err(source) => {
            return Err(FileOpError::Create {
                path: folder.to_path_buf(),
                source,
            });
        }
    };

    if let Err(error) = fs::rename(source, note) {
        if created_folder {
            let _ = fs::remove_dir(folder);
        }
        return Err(FileOpError::Rename {
            path: source.to_path_buf(),
            source: error,
        });
    }
    Ok(Promotion {
        folder: folder.to_path_buf(),
        note: note.to_path_buf(),
        created_folder,
    })
}

struct Promotion {
    folder: PathBuf,
    note: PathBuf,
    created_folder: bool,
}

/// Whether a promoted note would be an empty hidden file.
///
/// Reuses the file-service read/normalization and blank-text rule so promotion
/// and save agree on what “no content” means. Unreadable or invalid UTF-8
/// notes are treated as content and kept.
fn note_is_blank(note: &Path) -> bool {
    file_service::read(note).is_ok_and(|content| file_service::is_blank_text(&content.text))
}

fn new_note_file_name(input: &str, parent: &Path) -> Result<String, FileOpError> {
    let mut name = normalize_name(input)?;
    if Path::new(&name).extension().is_none() {
        name.push('.');
        name.push_str(DEFAULT_NOTE_EXTENSION);
    }
    validate_length(&name)?;
    ensure_not_reserved_note(parent, OsStr::new(&name))?;
    Ok(name)
}

/// Reject the parent folder's own note name (`.<folder-name>.md`).
///
/// Every other dot-prefixed name is allowed. The check applies to files and
/// folders alike so the reserved note path cannot be occupied by a directory
/// that would later block opening or saving the folder document.
fn ensure_not_reserved_note(parent: &Path, name: &OsStr) -> Result<(), FileOpError> {
    if is_folder_note_name(parent, name) {
        return Err(FileOpError::ReservedNote(parent.join(name)));
    }
    Ok(())
}

fn create_empty_file(path: &Path) -> Result<(), FileOpError> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(_) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
            Err(FileOpError::AlreadyExists(path.to_path_buf()))
        }
        Err(source) => Err(FileOpError::Create {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Create a directory in `parent`.
pub fn create_folder(parent: &Path, input: &str) -> Result<PathBuf, FileOpError> {
    ensure_directory(parent)?;
    let name = normalize_name(input)?;
    ensure_not_reserved_note(parent, OsStr::new(&name))?;
    let path = parent.join(&name);
    ensure_available(parent, &path, None)?;
    match fs::create_dir(&path) {
        Ok(()) => Ok(path),
        Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
            Err(FileOpError::AlreadyExists(path))
        }
        Err(source) => Err(FileOpError::Create { path, source }),
    }
}

/// Rename one file or directory in place (same parent, new name).
pub fn rename(path: &Path, input: &str) -> Result<PathBuf, FileOpError> {
    let name = normalize_name(input)?;
    let Some(parent) = path.parent() else {
        return Err(FileOpError::NotDirectory(path.to_path_buf()));
    };
    ensure_directory(parent)?;
    if path
        .file_name()
        .is_some_and(|current| current == std::ffi::OsStr::new(&name))
    {
        return Err(FileOpError::Unchanged);
    }
    ensure_not_reserved_note(parent, OsStr::new(&name))?;
    let new_path = parent.join(&name);
    ensure_available(parent, &new_path, Some(path))?;
    match fs::rename(path, &new_path) {
        Ok(()) => Ok(new_path),
        Err(source) => Err(FileOpError::Rename {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Rename a folder and keep its hidden same-name folder note in sync.
///
/// The folder note path is derived from the folder name, so renaming
/// `docs` to `notes` must also rename `docs/.docs.md` to `notes/.notes.md`.
/// The folder move happens first; if the note rename fails, the folder rename
/// is rolled back so the pair never silently diverges. A folder without a note
/// is renamed exactly like [`rename`].
pub fn rename_folder_with_note(path: &Path, input: &str) -> Result<PathBuf, FileOpError> {
    let name = normalize_name(input)?;
    let Some(parent) = path.parent() else {
        return Err(FileOpError::NotDirectory(path.to_path_buf()));
    };
    ensure_directory(parent)?;
    if path
        .file_name()
        .is_some_and(|current| current == std::ffi::OsStr::new(&name))
    {
        return Err(FileOpError::Unchanged);
    }
    ensure_not_reserved_note(parent, OsStr::new(&name))?;
    let new_path = parent.join(&name);
    ensure_available(parent, &new_path, Some(path))?;

    let old_note = folder_note_path(path).filter(|note| note.is_file());
    if let (Some(old_note), Some(new_note)) = (old_note.as_deref(), folder_note_path(&new_path))
        && new_note.exists()
        && paths::path_key(&new_note) != paths::path_key(old_note)
    {
        return Err(FileOpError::AlreadyExists(new_note));
    }

    fs::rename(path, &new_path).map_err(|source| FileOpError::Rename {
        path: path.to_path_buf(),
        source,
    })?;

    let Some(old_note) = old_note else {
        return Ok(new_path);
    };
    let Some(new_note) = folder_note_path(&new_path) else {
        return Ok(new_path);
    };
    let moved_note = old_note
        .file_name()
        .map(|name| new_path.join(name))
        .unwrap_or_else(|| new_note.clone());
    if moved_note != new_note
        && let Err(source) = fs::rename(&moved_note, &new_note)
    {
        // Restore the folder (and the note inside it) on failure. If the
        // rollback itself fails, the original note-rename error is still the
        // most actionable failure to surface.
        let _ = fs::rename(&new_path, path);
        return Err(FileOpError::Rename {
            path: moved_note,
            source,
        });
    }
    Ok(new_path)
}

/// Validate a move into `target_dir` and return the destination path.
///
/// This is the single implementation of the move rules used both by the drag
/// hover (to decide whether a target is droppable) and by [`move_entry`] (to
/// perform the operation). It never changes the filesystem.
pub fn check_move(source: &Path, target_dir: &Path) -> Result<PathBuf, FileOpError> {
    ensure_directory(target_dir)?;
    let metadata = entry_metadata(source)?;
    if metadata.is_dir() && paths::is_within(target_dir, source) {
        return Err(FileOpError::MoveIntoSelf);
    }
    let Some(name) = source.file_name() else {
        return Err(FileOpError::NotDirectory(source.to_path_buf()));
    };
    let Some(parent) = source.parent() else {
        return Err(FileOpError::NotDirectory(source.to_path_buf()));
    };
    if paths::path_key(parent) == paths::path_key(target_dir) {
        return Err(FileOpError::SameParent);
    }
    ensure_not_reserved_note(target_dir, name)?;
    let new_path = target_dir.join(name);
    ensure_available(target_dir, &new_path, None)?;
    Ok(new_path)
}

/// Move a file or directory into `target_dir`.
///
/// The destination keeps the source name and is checked by [`check_move`]
/// before any filesystem change. `fs::rename` keeps the move atomic within one
/// filesystem; a cross-device move fails without leaving a partial copy.
pub fn move_entry(source: &Path, target_dir: &Path) -> Result<PathBuf, FileOpError> {
    let new_path = check_move(source, target_dir)?;
    match fs::rename(source, &new_path) {
        Ok(()) => Ok(new_path),
        Err(error) => Err(FileOpError::Move {
            path: source.to_path_buf(),
            source: error,
        }),
    }
}

/// Direction of one file-tree clipboard entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy,
    Cut,
}

/// One copied or cut workspace entry waiting to be pasted.
///
/// This is an in-process menu clipboard, not the operating-system file
/// clipboard. It stores only the source path and action; existence and type are
/// revalidated when pasting so a stale entry fails cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileClipboard {
    pub source: PathBuf,
    pub action: ClipboardAction,
}

/// Result of pasting one clipboard entry into a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedEntry {
    pub source: PathBuf,
    pub path: PathBuf,
    pub action: ClipboardAction,
    pub is_dir: bool,
}

/// Validate and capture one file or folder for the menu clipboard.
///
/// Symlinks and special entries are rejected so copy/paste never follows a
/// link cycle or copies a device. Missing paths return a typed [`FileOpError`].
pub fn clipboard_entry(
    source: &Path,
    action: ClipboardAction,
) -> Result<FileClipboard, FileOpError> {
    entry_metadata(source)?;
    if source.file_name().is_none() {
        return Err(FileOpError::UnsupportedEntry(source.to_path_buf()));
    }
    Ok(FileClipboard {
        source: source.to_path_buf(),
        action,
    })
}

/// Paste one clipboard entry into `target_dir`.
///
/// Copy duplicates the source and picks the first free `name-N` destination;
/// cut delegates to [`move_entry`] so moving keeps the existing no-overwrite,
/// same-parent and self-nesting rules. The clipboard itself is owned by the
/// caller so it can clear a cut after success while keeping a copy reusable.
pub fn paste_entry(
    clipboard: &FileClipboard,
    target_dir: &Path,
) -> Result<PastedEntry, FileOpError> {
    ensure_directory(target_dir)?;
    let metadata = entry_metadata(&clipboard.source)?;
    let path = match clipboard.action {
        ClipboardAction::Copy => copy_entry(&clipboard.source, target_dir)?,
        ClipboardAction::Cut => move_entry(&clipboard.source, target_dir)?,
    };
    Ok(PastedEntry {
        source: clipboard.source.clone(),
        path,
        action: clipboard.action,
        is_dir: metadata.is_dir(),
    })
}

/// Result of pasting a clipboard entry as a child of a file node that was
/// promoted to a folder node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedNoteChild {
    /// Clipboard source before any move.
    pub source: PathBuf,
    /// Pasting destination inside the promoted folder.
    pub path: PathBuf,
    pub action: ClipboardAction,
    pub is_dir: bool,
    /// Original file node path (`<folder>.md`).
    pub target_note: PathBuf,
    /// Promoted folder node path (`<folder>`).
    pub folder: PathBuf,
    /// Hidden folder note that now holds the original file content
    /// (`<folder>/.<folder>.md`).
    pub note: PathBuf,
    pub created_folder: bool,
}

/// Paste a clipboard entry as a child of a file node.
///
/// A file node cannot own children on disk, so the target note is promoted
/// with the same rules as creating a child node (`<stem>.md` ->
/// `<stem>/.<stem>.md`), then the clipboard entry is pasted into `<stem>/`.
/// Relative references inside the promoted note are rewritten exactly like
/// [`create_child_note`]. If pasting fails the promotion is rolled back so the
/// source file node and the source entry are left unchanged; if the reference
/// rewrite fails the pasted entry and promotion are both rolled back.
///
/// Pasting a node into itself, or pasting a folder into its own subfolder, is
/// rejected before the target note is moved for promotion.
pub fn paste_into_note(
    clipboard: &FileClipboard,
    target_note: &Path,
) -> Result<PastedNoteChild, FileOpError> {
    let source_metadata = entry_metadata(&clipboard.source)?;
    let (folder, note) = prepare_note_promotion(target_note)?;
    if paths::path_key(&clipboard.source) == paths::path_key(target_note) {
        return Err(FileOpError::PasteIntoSelf);
    }
    if source_metadata.is_dir() && paths::is_within(&folder, &clipboard.source) {
        return Err(match clipboard.action {
            ClipboardAction::Copy => FileOpError::CopyIntoSelf,
            ClipboardAction::Cut => FileOpError::MoveIntoSelf,
        });
    }

    let prepared = prepare_note_rewrite(target_note, target_note, &note);
    let promotion = promote_note_to_folder(target_note, &folder, &note)?;
    let pasted = match paste_entry(clipboard, &promotion.folder) {
        Ok(pasted) => pasted,
        Err(error) => {
            rollback_promotion(target_note, &promotion);
            return Err(error);
        }
    };
    finish_note_paste(target_note, &promotion, prepared, || {
        rollback_pasted_entry(pasted.action, &pasted.path, &clipboard.source);
    })?;
    Ok(PastedNoteChild {
        source: clipboard.source.clone(),
        path: pasted.path,
        action: pasted.action,
        is_dir: pasted.is_dir,
        target_note: target_note.to_path_buf(),
        folder: promotion.folder,
        note: promotion.note,
        created_folder: promotion.created_folder,
    })
}

/// Complete a promoted-note paste by writing the prepared relative-reference
/// rewrite. A rewrite failure rolls back the pasted entries and promotion.
fn finish_note_paste(
    target_note: &Path,
    promotion: &Promotion,
    prepared: Option<PreparedNoteRewrite>,
    rollback_entries: impl FnOnce(),
) -> Result<(), FileOpError> {
    if let Some(prepared) = prepared
        && let Err(error) = write_prepared_rewrite(&promotion.note, &prepared)
    {
        rollback_entries();
        rollback_promotion(target_note, promotion);
        return Err(error);
    }
    finish_promoted_note(&promotion.note);
    Ok(())
}

/// Result of pasting one or more copied files/folders into a promoted file
/// node's child folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedNoteCopies {
    /// Normalized, de-duplicated source paths.
    pub sources: Vec<PathBuf>,
    /// Destinations inside the promoted folder, in source order.
    pub paths: Vec<PathBuf>,
    pub target_note: PathBuf,
    pub folder: PathBuf,
    pub note: PathBuf,
    pub created_folder: bool,
}

/// Copy one or more clipboard files/folders into `target_dir`.
///
/// All sources are validated before the first copy. Duplicate source paths
/// are ignored; colliding names receive the same `-2`/`-3` suffixes as
/// [`copy_entry`]. If a later entry fails, every entry copied by this call is
/// removed again so the destination never keeps a partial paste.
pub fn paste_copies(sources: &[PathBuf], target_dir: &Path) -> Result<Vec<PathBuf>, FileOpError> {
    ensure_directory(target_dir)?;
    let sources = prepare_copy_sources(sources, target_dir)?;
    let mut paths = Vec::with_capacity(sources.len());
    for source in &sources {
        match copy_entry(source, target_dir) {
            Ok(path) => paths.push(path),
            Err(error) => {
                rollback_copied_paths(&paths);
                return Err(error);
            }
        }
    }
    Ok(paths)
}

/// Copy one or more clipboard files/folders as children of a file node.
///
/// The target note is promoted once with the same rules as
/// [`paste_into_note`], all entries are copied into its folder, and relative
/// references in the promoted note are rewritten. Failures roll back both the
/// copied entries and the promotion so the source file node remains intact.
pub fn paste_copies_into_note(
    sources: &[PathBuf],
    target_note: &Path,
) -> Result<PastedNoteCopies, FileOpError> {
    let (folder, note) = prepare_note_promotion(target_note)?;
    let sources = prepare_copy_sources(sources, &folder)?;
    for source in &sources {
        if paths::path_key(source) == paths::path_key(target_note) {
            return Err(FileOpError::PasteIntoSelf);
        }
    }

    let prepared = prepare_note_rewrite(target_note, target_note, &note);
    let promotion = promote_note_to_folder(target_note, &folder, &note)?;
    let mut paths = Vec::with_capacity(sources.len());
    for source in &sources {
        match copy_entry(source, &promotion.folder) {
            Ok(path) => paths.push(path),
            Err(error) => {
                rollback_copied_paths(&paths);
                rollback_promotion(target_note, &promotion);
                return Err(error);
            }
        }
    }
    finish_note_paste(target_note, &promotion, prepared, || {
        rollback_copied_paths(&paths);
    })?;
    Ok(PastedNoteCopies {
        sources,
        paths,
        target_note: target_note.to_path_buf(),
        folder: promotion.folder,
        note: promotion.note,
        created_folder: promotion.created_folder,
    })
}

/// Normalize and validate clipboard sources before any destination changes.
///
/// Rejects missing entries, symlinks/special files, a folder containing the
/// destination, and names reserved for the destination folder's hidden note.
fn prepare_copy_sources(
    sources: &[PathBuf],
    target_dir: &Path,
) -> Result<Vec<PathBuf>, FileOpError> {
    if sources.is_empty() {
        return Err(FileOpError::NoFilesInClipboard);
    }
    let mut seen = HashSet::new();
    let mut prepared = Vec::with_capacity(sources.len());
    for raw in sources {
        let source = paths::storage_path(raw);
        let metadata = entry_metadata(&source)?;
        if !seen.insert(paths::path_key(&source)) {
            continue;
        }
        if metadata.is_dir() && paths::is_within(target_dir, &source) {
            return Err(FileOpError::CopyIntoSelf);
        }
        let Some(name) = source.file_name() else {
            return Err(FileOpError::UnsupportedEntry(source));
        };
        ensure_not_reserved_note(target_dir, name)?;
        prepared.push(source);
    }
    if prepared.is_empty() {
        return Err(FileOpError::NoFilesInClipboard);
    }
    Ok(prepared)
}

fn rollback_copied_paths(paths: &[PathBuf]) {
    for path in paths.iter().rev() {
        let _ = remove_entry(path);
    }
}

/// Undo a successful paste when the following reference rewrite fails.
fn rollback_pasted_entry(action: ClipboardAction, pasted_path: &Path, source: &Path) {
    match action {
        ClipboardAction::Copy => {
            let _ = remove_entry(pasted_path);
        }
        ClipboardAction::Cut => {
            let _ = fs::rename(pasted_path, source);
        }
    }
}

fn remove_entry(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Copy one file or directory into `target_dir`.
///
/// Bytes are copied verbatim through [`file_service::copy_file_to_new`], so
/// BOM and line endings are never normalized. A name collision selects the
/// first free `stem-N.ext` (or `folder-N`) destination without overwriting.
/// When the copied folder's top-level name changes, its own hidden folder note
/// (`.<source>.md` -> `.<destination>.md`) follows the new folder name so the
/// copy remains a document node; other relative references are left untouched.
/// Any failure removes the newly created destination directory tree.
pub fn copy_entry(source: &Path, target_dir: &Path) -> Result<PathBuf, FileOpError> {
    ensure_directory(target_dir)?;
    let metadata = entry_metadata(source)?;
    if metadata.is_dir() && paths::is_within(target_dir, source) {
        return Err(FileOpError::CopyIntoSelf);
    }
    let Some(name) = source.file_name() else {
        return Err(FileOpError::UnsupportedEntry(source.to_path_buf()));
    };
    ensure_not_reserved_note(target_dir, name)?;
    let taken = directory_entry_keys(target_dir)?;
    let destination = unique_copy_destination(source, target_dir, metadata.is_dir(), &taken)?;
    if metadata.is_dir() {
        let rename_own_note = destination.file_name() != Some(name);
        copy_directory(source, &destination, rename_own_note)?;
    } else {
        copy_file_new(source, &destination)?;
    }
    Ok(destination)
}

/// Inspect a source entry and reject symlinks/special files before touching
/// any target. Missing paths and metadata failures stay typed.
fn entry_metadata(path: &Path) -> Result<fs::Metadata, FileOpError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            FileOpError::Missing(path.to_path_buf())
        } else {
            FileOpError::Inspect {
                path: path.to_path_buf(),
                source: error,
            }
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(FileOpError::Symlink(path.to_path_buf()));
    }
    if !metadata.is_dir() && !metadata.is_file() {
        return Err(FileOpError::UnsupportedEntry(path.to_path_buf()));
    }
    Ok(metadata)
}

fn directory_entry_keys(directory: &Path) -> Result<HashSet<PathBuf>, FileOpError> {
    let mut keys = HashSet::new();
    let reader = fs::read_dir(directory).map_err(|source| FileOpError::ReadDirectory {
        path: directory.to_path_buf(),
        source,
    })?;
    for entry in reader {
        let entry = entry.map_err(|source| FileOpError::ReadDirectory {
            path: directory.to_path_buf(),
            source,
        })?;
        keys.insert(paths::path_key(&entry.path()));
    }
    Ok(keys)
}

fn unique_copy_destination(
    source: &Path,
    target_dir: &Path,
    is_dir: bool,
    taken: &HashSet<PathBuf>,
) -> Result<PathBuf, FileOpError> {
    let Some(name) = source.file_name() else {
        return Err(FileOpError::UnsupportedEntry(source.to_path_buf()));
    };
    let direct = target_dir.join(name);
    if !taken.contains(&paths::path_key(&direct)) {
        return Ok(direct);
    }
    for index in 2..=MAX_COPY_NAME_ATTEMPTS {
        let Some(candidate_name) = numbered_name(source, is_dir, index) else {
            break;
        };
        let candidate = target_dir.join(candidate_name);
        if !taken.contains(&paths::path_key(&candidate)) {
            return Ok(candidate);
        }
    }
    Err(FileOpError::NoAvailableName {
        dir: target_dir.to_path_buf(),
        name: name.to_string_lossy().into_owned(),
    })
}

fn numbered_name(source: &Path, is_dir: bool, index: u32) -> Option<OsString> {
    let name = source.file_name()?;
    let suffix = format!("-{index}");
    if !is_dir && let (Some(stem), Some(extension)) = (source.file_stem(), source.extension()) {
        let mut candidate = stem.to_os_string();
        candidate.push(&suffix);
        candidate.push(".");
        candidate.push(extension);
        return Some(candidate);
    }
    let mut candidate = name.to_os_string();
    candidate.push(&suffix);
    Some(candidate)
}

fn copy_file_new(source: &Path, destination: &Path) -> Result<(), FileOpError> {
    file_service::copy_file_to_new(source, destination).map_err(|source| FileOpError::Copy {
        path: destination.to_path_buf(),
        source,
    })
}

fn copy_directory(
    source: &Path,
    destination: &Path,
    rename_own_note: bool,
) -> Result<(), FileOpError> {
    match fs::create_dir(destination) {
        Ok(()) => {}
        Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
            return Err(FileOpError::AlreadyExists(destination.to_path_buf()));
        }
        Err(source) => {
            return Err(FileOpError::Create {
                path: destination.to_path_buf(),
                source,
            });
        }
    }
    let result = copy_directory_contents(source, destination, rename_own_note);
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

fn copy_directory_contents(
    source: &Path,
    destination: &Path,
    rename_own_note: bool,
) -> Result<(), FileOpError> {
    let renamed_note = if rename_own_note {
        folder_note_path(destination).and_then(|note| note.file_name().map(OsStr::to_os_string))
    } else {
        None
    };
    let reader = fs::read_dir(source).map_err(|error| FileOpError::ReadDirectory {
        path: source.to_path_buf(),
        source: error,
    })?;
    for entry in reader {
        let entry = entry.map_err(|error| FileOpError::ReadDirectory {
            path: source.to_path_buf(),
            source: error,
        })?;
        let source_path = entry.path();
        let source_name = entry.file_name();
        let file_type = entry.file_type().map_err(|error| FileOpError::Inspect {
            path: source_path.clone(),
            source: error,
        })?;
        if file_type.is_symlink() {
            return Err(FileOpError::Symlink(source_path));
        }
        let destination_name = if rename_own_note && is_folder_note_name(source, &source_name) {
            renamed_note.clone().unwrap_or(source_name)
        } else {
            source_name
        };
        let destination_path = destination.join(destination_name);
        if file_type.is_dir() {
            match fs::create_dir(&destination_path) {
                Ok(()) => {}
                Err(error) => {
                    return Err(FileOpError::Create {
                        path: destination_path,
                        source: error,
                    });
                }
            }
            copy_directory_contents(&source_path, &destination_path, false)?;
        } else if file_type.is_file() {
            copy_file_new(&source_path, &destination_path)?;
        } else {
            return Err(FileOpError::UnsupportedEntry(source_path));
        }
    }
    Ok(())
}

/// Move a file or directory to the platform trash.
///
/// The workspace root is rejected by the bridge; this function refuses a path
/// without a parent as a final guard.
pub fn move_to_trash(path: &Path) -> Result<(), FileOpError> {
    if path.parent().is_none() {
        return Err(FileOpError::Trash(trash::TrashError::Refused));
    }
    if !path.exists() {
        return Err(FileOpError::Trash(trash::TrashError::Missing(
            path.to_path_buf(),
        )));
    }
    trash::trash(path).map_err(FileOpError::Trash)
}

fn ensure_directory(path: &Path) -> Result<(), FileOpError> {
    if path.is_dir() {
        Ok(())
    } else {
        Err(FileOpError::NotDirectory(path.to_path_buf()))
    }
}

/// Trim the input and enforce the cross-platform file-name rules.
fn normalize_name(input: &str) -> Result<String, FileOpError> {
    let name = input.trim();
    if name.is_empty() {
        return Err(FileOpError::EmptyName);
    }
    if name == "." || name == ".." {
        return Err(FileOpError::RelativeName);
    }
    if name.ends_with('.') {
        return Err(FileOpError::TrailingDot(name.to_owned()));
    }
    if name.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
            )
    }) {
        return Err(FileOpError::InvalidCharacter(name.to_owned()));
    }
    if is_reserved_name(name) {
        return Err(FileOpError::ReservedName(name.to_owned()));
    }
    validate_length(name)?;
    Ok(name.to_owned())
}

fn validate_length(name: &str) -> Result<(), FileOpError> {
    if name.chars().count() > MAX_NAME_CHARS {
        Err(FileOpError::NameTooLong)
    } else {
        Ok(())
    }
}

fn is_reserved_name(name: &str) -> bool {
    // Windows reserves the base name even when an extension follows.
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CLOCK$"
            | "CONIN$"
            | "CONOUT$"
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
    ) {
        return true;
    }
    false
}

/// Reject an existing target, including case-insensitive collisions on
/// Windows/macOS. A case-only rename of the same file is allowed.
fn ensure_available(
    parent: &Path,
    candidate: &Path,
    old_path: Option<&Path>,
) -> Result<(), FileOpError> {
    if candidate.exists() {
        if let Some(old_path) = old_path
            && candidate != old_path
            && paths::path_key(candidate) == paths::path_key(old_path)
        {
            return Ok(());
        }
        return Err(FileOpError::AlreadyExists(candidate.to_path_buf()));
    }

    let candidate_key = paths::path_key(candidate);
    let reader = fs::read_dir(parent).map_err(|source| FileOpError::ReadDirectory {
        path: parent.to_path_buf(),
        source,
    })?;
    for entry in reader {
        let entry = entry.map_err(|source| FileOpError::ReadDirectory {
            path: parent.to_path_buf(),
            source,
        })?;
        if old_path.is_some_and(|old_path| entry.path() == old_path) {
            continue;
        }
        if paths::path_key(&entry.path()) == candidate_key {
            return Err(FileOpError::AlreadyExists(entry.path()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_markdown_file_when_no_extension_is_given() {
        let directory = tempfile::tempdir().unwrap();
        let path = create_file(directory.path(), "note").unwrap();
        assert_eq!(path, directory.path().join("note.md"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn keeps_an_explicit_extension() {
        let directory = tempfile::tempdir().unwrap();
        let path = create_file(directory.path(), "note.txt").unwrap();
        assert_eq!(path, directory.path().join("note.txt"));
    }

    #[test]
    fn creates_folders_and_rejects_collisions() {
        let directory = tempfile::tempdir().unwrap();
        let path = create_folder(directory.path(), "drafts").unwrap();
        assert!(path.is_dir());
        assert!(matches!(
            create_folder(directory.path(), "drafts"),
            Err(FileOpError::AlreadyExists(_))
        ));
    }

    #[test]
    fn dot_prefixed_names_are_allowed_except_the_folder_note() {
        let directory = tempfile::tempdir().unwrap();
        let folder = create_folder(directory.path(), "notes").unwrap();

        let file = create_file(&folder, ".draft").unwrap();
        assert_eq!(file, folder.join(".draft.md"));
        assert!(file.is_file());

        let explicit = create_file(&folder, ".draft.markdown").unwrap();
        assert_eq!(explicit, folder.join(".draft.markdown"));

        let dot_folder = create_folder(&folder, ".cache").unwrap();
        assert_eq!(dot_folder, folder.join(".cache"));
        assert!(dot_folder.is_dir());

        // `.notes` gets the default `.md` suffix before the reserved check.
        for reserved in [".notes.md", ".notes"] {
            assert!(
                matches!(
                    create_file(&folder, reserved),
                    Err(FileOpError::ReservedNote(_))
                ),
                "{reserved} must be reserved"
            );
        }
        assert!(matches!(
            create_folder(&folder, ".notes.md"),
            Err(FileOpError::ReservedNote(_))
        ));

        // The note name is only reserved inside the folder it belongs to.
        let other = create_folder(directory.path(), "other").unwrap();
        assert!(create_file(&other, ".notes.md").is_ok());
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn case_variant_folder_note_names_are_reserved_on_case_insensitive_platforms() {
        let directory = tempfile::tempdir().unwrap();
        let folder = create_folder(directory.path(), "notes").unwrap();
        assert!(matches!(
            create_file(&folder, ".NOTES.MD"),
            Err(FileOpError::ReservedNote(_))
        ));
        assert!(matches!(
            create_folder(&folder, ".Notes.Md"),
            Err(FileOpError::ReservedNote(_))
        ));
    }

    #[test]
    fn rename_allows_dot_names_but_not_the_folder_note() {
        let directory = tempfile::tempdir().unwrap();
        let folder = create_folder(directory.path(), "notes").unwrap();
        let file = create_file(&folder, "draft").unwrap();
        fs::write(&file, b"# Draft\n").unwrap();

        let renamed = rename(&file, ".draft.md").unwrap();
        assert_eq!(renamed, folder.join(".draft.md"));
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "# Draft\n");
        assert!(matches!(
            rename(&renamed, ".notes.md"),
            Err(FileOpError::ReservedNote(_))
        ));
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "# Draft\n");

        let sub = create_folder(&folder, "sub").unwrap();
        let renamed_sub = rename_folder_with_note(&sub, ".archive").unwrap();
        assert_eq!(renamed_sub, folder.join(".archive"));
        assert!(renamed_sub.is_dir());
        assert!(matches!(
            rename_folder_with_note(&renamed_sub, ".notes.md"),
            Err(FileOpError::ReservedNote(_))
        ));
        assert!(renamed_sub.is_dir());

        // Moving into a folder must not create its reserved note either.
        let moving = create_file(directory.path(), ".notes.md").unwrap();
        assert!(matches!(
            check_move(&moving, &folder),
            Err(FileOpError::ReservedNote(_))
        ));
        assert!(moving.is_file());
        assert!(!folder.join(".notes.md").exists());
    }

    #[test]
    fn rejects_invalid_names() {
        let directory = tempfile::tempdir().unwrap();
        for (input, expected) in [
            ("", "empty"),
            (".", "relative"),
            ("..", "relative"),
            ("a/b", "character"),
            ("a\\b", "character"),
            ("a:b", "character"),
            ("CON", "reserved"),
            ("con.txt", "reserved"),
            ("note.", "trailing-dot"),
        ] {
            let error = create_file(directory.path(), input).unwrap_err();
            let message = error.user_message();
            assert!(
                match expected {
                    "empty" => message.contains("不能为空"),
                    "relative" => message.contains("不能是"),
                    "character" => message.contains("非法字符"),
                    "reserved" => message.contains("保留名称"),
                    "trailing-dot" => message.contains("不能以点结尾"),
                    _ => false,
                },
                "{input:?} produced unexpected error: {message}"
            );
        }
    }

    #[test]
    fn renames_files_and_folders_without_touching_content() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("old.md");
        fs::write(&file, b"# Note\n").unwrap();
        let renamed = rename(&file, "new.md").unwrap();
        assert_eq!(renamed, directory.path().join("new.md"));
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "# Note\n");
        assert!(!file.exists());

        let folder = create_folder(directory.path(), "old-folder").unwrap();
        let renamed_folder = rename(&folder, "new-folder").unwrap();
        assert!(renamed_folder.is_dir());
        assert!(!folder.exists());
    }

    #[test]
    fn rename_rejects_an_unchanged_or_existing_name() {
        let directory = tempfile::tempdir().unwrap();
        let first = create_file(directory.path(), "a.md").unwrap();
        create_file(directory.path(), "b.md").unwrap();
        assert!(matches!(
            rename(&first, "a.md"),
            Err(FileOpError::Unchanged)
        ));
        assert!(matches!(
            rename(&first, "b.md"),
            Err(FileOpError::AlreadyExists(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_a_case_insensitive_create_collision() {
        let directory = tempfile::tempdir().unwrap();
        create_file(directory.path(), "Note.md").unwrap();
        assert!(matches!(
            create_file(directory.path(), "note.md"),
            Err(FileOpError::AlreadyExists(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn windows_allows_a_case_only_rename() {
        let directory = tempfile::tempdir().unwrap();
        let file = create_file(directory.path(), "note.md").unwrap();
        let renamed = rename(&file, "Note.md").unwrap();
        assert_eq!(renamed, directory.path().join("Note.md"));
        assert!(renamed.exists());
    }

    #[test]
    fn moves_files_and_folders_into_another_directory() {
        let directory = tempfile::tempdir().unwrap();
        let target = create_folder(directory.path(), "notes").unwrap();
        let file = create_file(directory.path(), "one").unwrap();
        fs::write(&file, "# One\n").unwrap();

        let moved_file = move_entry(&file, &target).unwrap();
        assert_eq!(moved_file, target.join("one.md"));
        assert_eq!(fs::read_to_string(&moved_file).unwrap(), "# One\n");
        assert!(!file.exists());

        let source_folder = create_folder(directory.path(), "drafts").unwrap();
        let nested = create_file(&source_folder, "deep").unwrap();
        let moved_folder = move_entry(&source_folder, &target).unwrap();
        assert_eq!(moved_folder, target.join("drafts"));
        assert!(moved_folder.is_dir());
        assert!(moved_folder.join(nested.file_name().unwrap()).is_file());
        assert!(!source_folder.exists());
    }

    #[test]
    fn check_move_rejects_invalid_destinations_without_touching_the_tree() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_folder(directory.path(), "drafts").unwrap();
        let nested = create_folder(&source, "deep").unwrap();
        let sibling = create_folder(directory.path(), "notes").unwrap();
        let file = create_file(directory.path(), "one").unwrap();

        assert!(matches!(
            check_move(&source, &source),
            Err(FileOpError::MoveIntoSelf)
        ));
        assert!(matches!(
            check_move(&source, &nested),
            Err(FileOpError::MoveIntoSelf)
        ));
        assert!(matches!(
            check_move(&file, directory.path()),
            Err(FileOpError::SameParent)
        ));
        assert!(matches!(
            check_move(&file, &file),
            Err(FileOpError::NotDirectory(_))
        ));
        create_file(&sibling, "one").unwrap();
        assert!(matches!(
            check_move(&file, &sibling),
            Err(FileOpError::AlreadyExists(_))
        ));
        assert!(source.is_dir());
        assert!(nested.is_dir());
        assert!(file.is_file());
    }

    #[test]
    fn move_entry_reports_a_missing_source() {
        let directory = tempfile::tempdir().unwrap();
        let target = create_folder(directory.path(), "notes").unwrap();
        let missing = directory.path().join("gone.md");
        assert!(matches!(
            move_entry(&missing, &target),
            Err(FileOpError::Missing(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_a_case_insensitive_move_collision() {
        let directory = tempfile::tempdir().unwrap();
        let target = create_folder(directory.path(), "notes").unwrap();
        let file = create_file(directory.path(), "Note").unwrap();
        create_file(&target, "note").unwrap();
        assert!(matches!(
            check_move(&file, &target),
            Err(FileOpError::AlreadyExists(_))
        ));
        assert!(file.is_file());
    }

    #[test]
    fn renaming_a_folder_keeps_its_same_name_note_in_sync() {
        let directory = tempfile::tempdir().unwrap();
        let folder = create_folder(directory.path(), "docs").unwrap();
        let note = folder.join(".docs.md");
        fs::write(&note, b"# Docs\n").unwrap();
        fs::write(folder.join("other.md"), b"other").unwrap();

        let renamed = rename_folder_with_note(&folder, "notes").unwrap();
        assert_eq!(renamed, directory.path().join("notes"));
        assert!(!folder.exists());
        assert!(!renamed.join(".docs.md").exists());
        assert_eq!(
            fs::read_to_string(renamed.join(".notes.md")).unwrap(),
            "# Docs\n"
        );
        assert!(renamed.join("other.md").is_file());
    }

    #[test]
    fn renaming_a_folder_without_a_note_only_moves_the_folder() {
        let directory = tempfile::tempdir().unwrap();
        let folder = create_folder(directory.path(), "docs").unwrap();
        fs::write(folder.join("other.md"), b"other").unwrap();

        let renamed = rename_folder_with_note(&folder, "notes").unwrap();
        assert!(renamed.is_dir());
        assert!(!folder.exists());
        assert!(renamed.join("other.md").is_file());
        assert!(!renamed.join(".notes.md").exists());
    }

    #[test]
    fn creating_a_child_promotes_a_file_node_and_keeps_its_content() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b"# Topic\n").unwrap();

        let created = create_child_note(&source, "child").unwrap();
        assert!(created.created_folder);
        assert_eq!(created.folder, directory.path().join("topic"));
        assert_eq!(created.note, created.folder.join(".topic.md"));
        assert_eq!(created.child, created.folder.join("child.md"));
        assert!(!source.exists());
        assert_eq!(fs::read(&created.note).unwrap(), b"# Topic\n");
        assert!(created.child.is_file());
    }

    #[test]
    fn creating_a_child_of_a_blank_file_leaves_no_empty_folder_note() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b" \n\t").unwrap();

        let created = create_child_note(&source, "child").unwrap();

        assert!(created.created_folder);
        assert!(!source.exists());
        assert!(!created.note.exists());
        assert!(created.child.is_file());
    }

    #[test]
    fn creating_a_child_adopts_an_existing_folder_and_keeps_its_children() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b"topic").unwrap();
        let folder = create_folder(directory.path(), "topic").unwrap();
        fs::write(folder.join("existing.md"), b"existing").unwrap();

        let created = create_child_note(&source, "child").unwrap();
        assert!(!created.created_folder);
        assert_eq!(created.folder, folder);
        assert_eq!(fs::read(folder.join(".topic.md")).unwrap(), b"topic");
        assert!(folder.join("existing.md").is_file());
        assert!(folder.join("child.md").is_file());
        assert!(!source.exists());
    }

    #[test]
    fn creating_a_child_refuses_an_existing_folder_note_without_moving_the_source() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b"source").unwrap();
        let folder = create_folder(directory.path(), "topic").unwrap();
        fs::write(folder.join(".topic.md"), b"folder").unwrap();

        assert!(matches!(
            create_child_note(&source, "child"),
            Err(FileOpError::AlreadyExists(_))
        ));
        assert!(source.is_file());
        assert_eq!(fs::read(folder.join(".topic.md")).unwrap(), b"folder");
        assert!(!folder.join("child.md").exists());
    }

    #[test]
    fn creating_a_child_refuses_an_existing_child_without_moving_the_source() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b"source").unwrap();
        let folder = create_folder(directory.path(), "topic").unwrap();
        fs::write(folder.join("child.md"), b"existing").unwrap();

        assert!(matches!(
            create_child_note(&source, "child"),
            Err(FileOpError::AlreadyExists(_))
        ));
        assert!(source.is_file());
        assert!(!folder.join(".topic.md").exists());
        assert_eq!(fs::read(folder.join("child.md")).unwrap(), b"existing");
    }

    #[test]
    fn creating_a_child_rejects_the_new_folder_note_name() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b"topic").unwrap();

        assert!(matches!(
            create_child_note(&source, ".topic.md"),
            Err(FileOpError::ReservedNote(_))
        ));
        assert!(source.is_file());
        assert!(!directory.path().join("topic").exists());

        let created = create_child_note(&source, ".draft").unwrap();
        assert_eq!(created.child, created.folder.join(".draft.md"));
        assert!(created.child.is_file());
    }

    #[test]
    fn creating_a_child_validates_the_name_before_promoting() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic").unwrap();
        fs::write(&source, b"source").unwrap();

        assert!(matches!(
            create_child_note(&source, "bad/name"),
            Err(FileOpError::InvalidCharacter(_))
        ));
        assert!(source.is_file());
        assert!(!directory.path().join("topic").exists());
    }

    #[test]
    fn creating_a_child_rejects_attachments_and_dot_prefixed_notes() {
        let directory = tempfile::tempdir().unwrap();
        let attachment = create_file(directory.path(), "photo.png").unwrap();
        assert!(matches!(
            create_child_note(&attachment, "child"),
            Err(FileOpError::NotNote(_))
        ));

        let folder = create_folder(directory.path(), "private").unwrap();
        let dot_note = folder.join(".private.md");
        fs::write(&dot_note, b"note").unwrap();
        assert!(matches!(
            create_child_note(&dot_note, "child"),
            Err(FileOpError::NotNote(_))
        ));
        assert!(dot_note.is_file());
    }

    #[test]
    fn creating_a_child_from_markdown_moves_content_to_the_canonical_md_note() {
        let directory = tempfile::tempdir().unwrap();
        let source = create_file(directory.path(), "topic.markdown").unwrap();
        fs::write(&source, b"# Topic\n").unwrap();

        let created = create_child_note(&source, "child").unwrap();
        assert_eq!(created.note, directory.path().join("topic/.topic.md"));
        assert_eq!(fs::read(&created.note).unwrap(), b"# Topic\n");
        assert!(!source.exists());
    }

    #[test]
    fn creating_a_child_rewrites_relative_references_in_the_promoted_note() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("topic.md");
        fs::write(
            &source,
            "[other](other.md \"T\") ![img](assets/a.png) [self](topic.md)\n\n[ref]: ../shared.md#标题\n",
        )
        .unwrap();

        let created = create_child_note(&source, "child").unwrap();
        assert_eq!(
            fs::read_to_string(&created.note).unwrap(),
            "[other](../other.md \"T\") ![img](../assets/a.png) [self](.topic.md)\n\n[ref]: ../../shared.md#标题\n"
        );
    }

    #[test]
    fn creating_a_child_rebases_references_into_an_existing_folder() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("topic.md");
        fs::write(
            &source,
            "[existing](topic/existing.md)\n[other](other.md)\n",
        )
        .unwrap();
        let folder = directory.path().join("topic");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("existing.md"), b"existing\n").unwrap();

        let created = create_child_note(&source, "child").unwrap();
        assert_eq!(
            fs::read_to_string(&created.note).unwrap(),
            "[existing](existing.md)\n[other](../other.md)\n"
        );
    }

    #[test]
    fn creating_a_child_keeps_invalid_utf8_source_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("topic.md");
        let bytes = b"[other](other.md)\n\xff";
        fs::write(&source, bytes).unwrap();

        let created = create_child_note(&source, "child").unwrap();
        assert_eq!(fs::read(&created.note).unwrap(), bytes);
        assert!(created.child.is_file());
        assert!(!source.exists());
    }

    #[test]
    fn demoting_restores_the_hidden_note_and_rewrites_references() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let folder = root.join("topic");
        fs::create_dir(&folder).unwrap();
        let note = folder.join(".topic.md");
        fs::write(
            &note,
            "[other](../other.md)\n[child](child.md)\n[self](.topic.md)\n",
        )
        .unwrap();

        let demoted = demote_folder_after_child_delete(&folder, root)
            .unwrap()
            .expect("demoted");
        assert_eq!(demoted.folder, folder);
        assert_eq!(demoted.note, note);
        assert_eq!(demoted.restored, root.join("topic.md"));
        assert!(!folder.exists());
        assert_eq!(
            fs::read_to_string(&demoted.restored).unwrap(),
            "[other](other.md)\n[child](topic/child.md)\n[self](topic.md)\n"
        );
    }

    #[test]
    fn demotion_skips_the_root_folders_with_extra_entries_or_conflicts() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        assert_eq!(demote_folder_after_child_delete(root, root).unwrap(), None);

        let folder = root.join("topic");
        fs::create_dir(&folder).unwrap();
        let note = folder.join(".topic.md");
        fs::write(&note, b"body").unwrap();
        fs::write(folder.join("child.md"), b"child").unwrap();
        assert_eq!(
            demote_folder_after_child_delete(&folder, root).unwrap(),
            None
        );
        assert!(note.is_file() && folder.is_dir());

        fs::remove_file(folder.join("child.md")).unwrap();
        fs::write(folder.join(".keep"), b"keep").unwrap();
        assert_eq!(
            demote_folder_after_child_delete(&folder, root).unwrap(),
            None
        );
        fs::remove_file(folder.join(".keep")).unwrap();

        let existing = root.join("topic.md");
        fs::write(&existing, b"existing").unwrap();
        assert_eq!(
            demote_folder_after_child_delete(&folder, root).unwrap(),
            None
        );
        assert_eq!(fs::read(&existing).unwrap(), b"existing");
        assert!(note.is_file());

        fs::remove_file(&existing).unwrap();
        fs::remove_file(&note).unwrap();
        assert_eq!(
            demote_folder_after_child_delete(&folder, root).unwrap(),
            None
        );
        assert!(folder.is_dir());
    }

    #[test]
    fn demotion_preserves_bom_and_crlf_and_keeps_invalid_utf8_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let folder = root.join("topic");
        fs::create_dir(&folder).unwrap();
        let note = folder.join(".topic.md");
        fs::write(&note, b"\xEF\xBB\xBF[other](../other.md)\r\n").unwrap();
        let demoted = demote_folder_after_child_delete(&folder, root)
            .unwrap()
            .expect("demoted");
        assert_eq!(
            fs::read(&demoted.restored).unwrap(),
            b"\xEF\xBB\xBF[other](other.md)\r\n"
        );

        let folder = root.join("bad");
        fs::create_dir(&folder).unwrap();
        let note = folder.join(".bad.md");
        let bytes = b"[other](../other.md)\n\xff";
        fs::write(&note, bytes).unwrap();
        let demoted = demote_folder_after_child_delete(&folder, root)
            .unwrap()
            .expect("demoted");
        assert_eq!(fs::read(&demoted.restored).unwrap(), bytes);
    }
}
