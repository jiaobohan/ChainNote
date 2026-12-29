//! File reading and crash-safe saving.
//!
//! This module is the only place that performs document file I/O. The core
//! document model never touches `std::fs`.
//!
//! Save protocol:
//!
//! 1. Reject deterministic failures (directory target, read-only target).
//! 2. Create a uniquely named temporary file in the target's directory.
//! 3. Write, preserve permissions and `sync_all` the temporary file.
//! 4. Atomically replace the target (platform-specific implementation).
//! 5. On any failure, delete the temporary file and leave the target intact.
//!
//! Reserved folder notes (`<folder>/.<folder>.md`) are removed instead of
//! written when their document text has no content, so a folder document stays
//! virtual until it actually has something to keep.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::app::folder_tree::folder_node_for_document;
use crate::app::i18n;
use crate::app::image_service::ImageError;
use crate::app::platform::fs as platform_fs;
use crate::core::document::{Document, LineEnding};
use crate::core::encoding::{
    DecodeError, SourceEncoding, decode_for_display, decode_for_manual_display, detect_and_decode,
    detect_bomless_utf16,
};

pub use crate::core::document::{FileContent, SaveContent};

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
const UTF16LE_BOM: &[u8] = b"\xFF\xFE";
const UTF16BE_BOM: &[u8] = b"\xFE\xFF";
const UTF32LE_BOM: &[u8] = b"\xFF\xFE\x00\x00";
const UTF32BE_BOM: &[u8] = b"\x00\x00\xFE\xFF";
const TEMP_PREFIX: &str = ".chainnote-tmp-";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Typed failures from reading or saving files.
#[derive(Debug, Error)]
pub enum FileError {
    #[error("I/O error for {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("file not found: {0}")]
    NotFound(PathBuf),

    #[error("path is a directory: {0}")]
    IsDirectory(PathBuf),

    #[error("file is read-only: {0}")]
    ReadOnly(PathBuf),

    #[error("permission denied: {path}")]
    PermissionDenied {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("invalid UTF-8 in {path} at byte offset {offset}")]
    InvalidUtf8 {
        path: PathBuf,
        offset: usize,
        error_len: Option<usize>,
    },

    #[error("binary or unsupported text file: {0}")]
    BinaryFile(PathBuf),

    #[error("unsupported text encoding {encoding} in {path}")]
    UnsupportedEncoding { path: PathBuf, encoding: String },

    #[error("too many undecodable bytes in {path} as {encoding}")]
    EncodingErrors { path: PathBuf, encoding: String },

    #[error("path has no usable file name: {0}")]
    InvalidPath(PathBuf),

    /// A standalone image tab failed validation before decoding.
    #[error(transparent)]
    Image(#[from] ImageError),
}

impl FileError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::NotFound(path) => i18n::trf(
                "File not found: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::IsDirectory(path) => i18n::trf(
                "This is a directory and cannot be opened as a document: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::ReadOnly(path) => i18n::trf(
                "File is read-only and cannot be saved: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::PermissionDenied { path, .. } => i18n::trf(
                "Permission denied: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::InvalidUtf8 {
                path,
                offset,
                error_len,
            } => i18n::trf(
                "File is not valid UTF-8: {path} (byte offset {offset}, error length {length})",
                &[
                    ("path", path.display().to_string()),
                    ("offset", offset.to_string()),
                    (
                        "length",
                        error_len
                            .map_or_else(|| i18n::tr("unknown").to_owned(), |len| len.to_string()),
                    ),
                ],
            ),
            Self::InvalidPath(path) => i18n::trf(
                "Invalid path: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::BinaryFile(path) => i18n::trf(
                "The file is binary or is not supported text: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::UnsupportedEncoding { path, encoding } => i18n::trf(
                "Unsupported text encoding ({encoding}): {path}",
                &[
                    ("path", path.display().to_string()),
                    ("encoding", encoding.clone()),
                ],
            ),
            Self::EncodingErrors { path, encoding } => i18n::trf(
                "The file could not be decoded reliably as {encoding}: {path}",
                &[
                    ("path", path.display().to_string()),
                    ("encoding", encoding.clone()),
                ],
            ),
            Self::Image(error) => error.user_message(),
            Self::Io { path, source } => i18n::trf(
                "File read/write failed: {path} ({source})",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
        }
    }
}

impl FileError {
    fn from_io(path: &Path, source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::NotFound => Self::NotFound(path.to_path_buf()),
            io::ErrorKind::PermissionDenied => Self::PermissionDenied {
                path: path.to_path_buf(),
                source,
            },
            _ => Self::Io {
                path: path.to_path_buf(),
                source,
            },
        }
    }
}

/// Errors from the document-level save orchestration.
#[derive(Debug, Error)]
pub enum SaveError {
    #[error("document has no path; use save_as")]
    NoPath,

    /// The on-disk file no longer matches the version this document was
    /// loaded from or last saved to. The caller must ask before overwriting.
    #[error("file changed on disk: {path}")]
    ExternalChange { path: PathBuf },

    /// Image tabs are view-only and cannot be saved as text documents.
    #[error("image tab is read-only: {path}")]
    Image { path: PathBuf },

    /// Non-UTF-8 documents are display-only and can never be written back.
    #[error("non-UTF-8 document is read-only: {path}")]
    ReadOnlyEncoding { path: PathBuf },

    #[error(transparent)]
    File(#[from] FileError),
}

impl SaveError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::NoPath => i18n::tr("The document has no path yet; use Save As.").to_owned(),
            Self::ExternalChange { path } => i18n::trf(
                "The file changed on disk; save cancelled: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::Image { path } => i18n::trf(
                "Image tabs are read-only and cannot be saved: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::ReadOnlyEncoding { path } => i18n::trf(
                "This file is not UTF-8 and is read-only; it cannot be saved: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::File(error) => error.user_message(),
        }
    }
}

/// Whether text has no content worth keeping in a folder note.
///
/// Whitespace-only text counts as empty: a note containing just a newline or
/// indentation has nothing visible for the user.
pub(crate) fn is_blank_text(text: &str) -> bool {
    text.trim().is_empty()
}

/// Save a document at its current path.
///
/// A document without a path returns [`SaveError::NoPath`]. The document is
/// marked saved only after the atomic replacement succeeds; on failure its
/// text, path and revision metadata are unchanged. A reserved folder note
/// whose text is blank is removed instead of written.
pub fn save_document(document: &mut Document) -> Result<(), SaveError> {
    let path = document.path().ok_or(SaveError::NoPath)?.to_path_buf();
    if document.is_encoding_read_only() {
        return Err(SaveError::ReadOnlyEncoding { path });
    }
    if is_empty_folder_note(document, &path) {
        remove_if_present(&path)?;
    } else {
        write_atomic(&path, document.save_content())?;
    }
    document.mark_saved();
    Ok(())
}

/// Save a document under a new path, updating its path only on success.
///
/// The original file is never modified by this operation. Saving blank text
/// to a reserved folder note removes an existing target (or leaves it absent).
pub fn save_document_as(document: &mut Document, path: &Path) -> Result<(), SaveError> {
    if document.is_encoding_read_only() {
        return Err(SaveError::ReadOnlyEncoding {
            path: path.to_path_buf(),
        });
    }
    if is_empty_folder_note(document, path) {
        remove_if_present(path)?;
    } else {
        write_atomic(path, document.save_content())?;
    }
    document.mark_saved_as(path.to_path_buf());
    Ok(())
}

fn is_empty_folder_note(document: &Document, path: &Path) -> bool {
    folder_node_for_document(path).is_some() && is_blank_text(document.text())
}

/// Remove a file when it exists. A missing file inside an existing directory
/// already has the desired state, which is how an empty folder note remains
/// virtual; a missing parent is reported like [`write_atomic`].
///
/// The preflight mirrors [`write_atomic`]: a directory or read-only target is
/// reported instead of being deleted.
fn remove_if_present(path: &Path) -> Result<(), FileError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.is_dir() {
                return Err(FileError::IsDirectory(path.to_path_buf()));
            }
            if metadata.permissions().readonly() {
                return Err(FileError::ReadOnly(path.to_path_buf()));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A virtual folder note may stay absent, but only inside an
            // existing directory; Save As into a missing folder must fail like
            // the normal atomic write path instead of reporting success.
            return if path.parent().is_some_and(Path::is_dir) {
                Ok(())
            } else {
                Err(FileError::NotFound(path.to_path_buf()))
            };
        }
        Err(error) => return Err(FileError::from_io(path, error)),
    }
    fs::remove_file(path).map_err(|error| FileError::from_io(path, error))
}

/// Cheap on-disk identity used to detect edits made by another program.
///
/// `mtime` and length are read from one metadata snapshot. Some filesystems
/// have coarse timestamps; the length covers the common "same second, new
/// content" case. A content hash is intentionally not computed here because
/// this check runs on tab activation and must stay metadata-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub modified_ms: Option<u64>,
    pub len: u64,
}

/// The current state of a document path on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskVersion {
    /// Metadata could not be read (permission, transient I/O, unsupported).
    Unknown,
    /// The path does not exist.
    Missing,
    /// The path exists with this stamp.
    Present(FileStamp),
}

impl FileStamp {
    pub(crate) fn from_metadata(metadata: &fs::Metadata) -> Self {
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .and_then(|duration| u64::try_from(duration.as_millis()).ok());
        Self {
            modified_ms,
            len: metadata.len(),
        }
    }
}

/// Read a document and the stamp captured immediately before its bytes.
///
/// The stamp intentionally describes the state *before* the read. If another
/// program replaces the file between this metadata call and `read`, the next
/// [`disk_version`] check will differ and the document is reloaded once more
/// instead of silently keeping stale content.
pub fn read_with_stamp(path: &Path) -> Result<(FileContent, FileStamp), FileError> {
    let metadata = fs::metadata(path).map_err(|error| FileError::from_io(path, error))?;
    if metadata.is_dir() {
        return Err(FileError::IsDirectory(path.to_path_buf()));
    }
    let stamp = FileStamp::from_metadata(&metadata);
    let content = read_document(path)?;
    Ok((content, stamp))
}

/// Current disk state for a path without reading the file body.
pub fn disk_version(path: &Path) -> DiskVersion {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {
            DiskVersion::Present(FileStamp::from_metadata(&metadata))
        }
        Ok(_) => DiskVersion::Unknown,
        Err(error) if error.kind() == io::ErrorKind::NotFound => DiskVersion::Missing,
        Err(_) => DiskVersion::Unknown,
    }
}

/// Read a UTF-8 file, strip a leading BOM, normalize newlines to `\n`, and
/// report the original encoding metadata.
pub fn read(path: &Path) -> Result<FileContent, FileError> {
    let metadata = fs::metadata(path).map_err(|error| FileError::from_io(path, error))?;
    if metadata.is_dir() {
        return Err(FileError::IsDirectory(path.to_path_buf()));
    }

    let bytes = fs::read(path).map_err(|error| FileError::from_io(path, error))?;
    let (has_bom, body) = if bytes.starts_with(UTF8_BOM) {
        (true, &bytes[UTF8_BOM.len()..])
    } else {
        (false, &bytes[..])
    };

    let text = std::str::from_utf8(body).map_err(|error| FileError::InvalidUtf8 {
        path: path.to_path_buf(),
        offset: error.valid_up_to() + if has_bom { UTF8_BOM.len() } else { 0 },
        error_len: error.error_len(),
    })?;

    let (text, line_ending, mixed_line_endings) = normalize_newlines(text);
    Ok(FileContent {
        text,
        line_ending,
        has_bom,
        mixed_line_endings,
        encoding: SourceEncoding::Utf8,
        decode_errors: 0,
    })
}

/// Read a file for document display.
///
/// UTF-8 keeps the strict, editable fast path. Non-UTF-8 text with a supported
/// encoding is decoded for read-only display; UTF-16 BOMs are stripped here so
/// the pure decoder never handles BOM sniffing. Binary/unsupported files and
/// files over the malformed-sequence budget return typed errors.
fn read_document(path: &Path) -> Result<FileContent, FileError> {
    let metadata = fs::metadata(path).map_err(|error| FileError::from_io(path, error))?;
    if metadata.is_dir() {
        return Err(FileError::IsDirectory(path.to_path_buf()));
    }
    let bytes = fs::read(path).map_err(|error| FileError::from_io(path, error))?;
    decode_display_bytes(path, &bytes)
}

/// Read a display-only non-UTF-8 document using an explicit legacy encoding.
///
/// The returned content uses `encoding` as its display encoding even when it
/// differs from the automatically detected source encoding. BOM stripping is
/// tied to the selected encoding; source bytes are never modified.
pub fn read_display_with_encoding_with_stamp(
    path: &Path,
    encoding: SourceEncoding,
) -> Result<(FileContent, FileStamp), FileError> {
    if !encoding.is_read_only() {
        return Err(FileError::UnsupportedEncoding {
            path: path.to_path_buf(),
            encoding: encoding.label().to_owned(),
        });
    }
    let metadata = fs::metadata(path).map_err(|error| FileError::from_io(path, error))?;
    if metadata.is_dir() {
        return Err(FileError::IsDirectory(path.to_path_buf()));
    }
    let stamp = FileStamp::from_metadata(&metadata);
    let bytes = fs::read(path).map_err(|error| FileError::from_io(path, error))?;
    let (body, has_bom) = match encoding {
        SourceEncoding::Utf16Le if bytes.starts_with(UTF16LE_BOM) => {
            (&bytes[UTF16LE_BOM.len()..], true)
        }
        SourceEncoding::Utf16Be if bytes.starts_with(UTF16BE_BOM) => {
            (&bytes[UTF16BE_BOM.len()..], true)
        }
        _ => (&bytes[..], false),
    };
    // Manual selection always displays a decoded result; malformed sequences
    // are replaced with U+FFFD and counted for the warning instead of being
    // rejected by the automatic-detection reliability thresholds.
    let decoded = decode_for_manual_display(body, encoding);
    let (text, line_ending, mixed_line_endings) = normalize_newlines(&decoded.text);
    Ok((
        FileContent {
            text,
            line_ending,
            has_bom,
            mixed_line_endings,
            encoding: decoded.encoding,
            decode_errors: decoded.invalid_sequences,
        },
        stamp,
    ))
}

/// Decode raw file bytes into normalized display/search text.
///
/// Folder search reuses this single decoding path so legacy encodings, BOMs
/// and newline normalization behave exactly like opening the file as a tab.
pub(crate) fn decode_display_bytes(path: &Path, bytes: &[u8]) -> Result<FileContent, FileError> {
    if bytes.starts_with(UTF32LE_BOM) || bytes.starts_with(UTF32BE_BOM) {
        return Err(FileError::UnsupportedEncoding {
            path: path.to_path_buf(),
            encoding: "UTF-32".to_owned(),
        });
    }
    if bytes.starts_with(UTF8_BOM) {
        let body = &bytes[UTF8_BOM.len()..];
        let text = std::str::from_utf8(body).map_err(|error| FileError::InvalidUtf8 {
            path: path.to_path_buf(),
            offset: error.valid_up_to() + UTF8_BOM.len(),
            error_len: error.error_len(),
        })?;
        let (text, line_ending, mixed_line_endings) = normalize_newlines(text);
        return Ok(FileContent {
            text,
            line_ending,
            has_bom: true,
            mixed_line_endings,
            encoding: SourceEncoding::Utf8,
            decode_errors: 0,
        });
    }
    if bytes.starts_with(UTF16LE_BOM) {
        return decode_document_with(
            path,
            &bytes[UTF16LE_BOM.len()..],
            SourceEncoding::Utf16Le,
            true,
        );
    }
    if bytes.starts_with(UTF16BE_BOM) {
        return decode_document_with(
            path,
            &bytes[UTF16BE_BOM.len()..],
            SourceEncoding::Utf16Be,
            true,
        );
    }

    // BOM-less UTF-16 ASCII text is valid UTF-8 with embedded NULs, so the
    // structural NUL pattern must be checked before accepting UTF-8.
    if let Some(encoding) = detect_bomless_utf16(bytes) {
        return decode_document_with(path, bytes, encoding, false);
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        let (text, line_ending, mixed_line_endings) = normalize_newlines(text);
        return Ok(FileContent {
            text,
            line_ending,
            has_bom: false,
            mixed_line_endings,
            encoding: SourceEncoding::Utf8,
            decode_errors: 0,
        });
    }

    match detect_and_decode(bytes) {
        Ok(decoded) => {
            let (text, line_ending, mixed_line_endings) = normalize_newlines(&decoded.text);
            Ok(FileContent {
                text,
                line_ending,
                has_bom: false,
                mixed_line_endings,
                encoding: decoded.encoding,
                decode_errors: decoded.invalid_sequences,
            })
        }
        Err(error) => Err(map_decode_error(path, error)),
    }
}

fn decode_document_with(
    path: &Path,
    body: &[u8],
    encoding: SourceEncoding,
    has_bom: bool,
) -> Result<FileContent, FileError> {
    match decode_for_display(body, encoding) {
        Ok(decoded) => {
            let (text, line_ending, mixed_line_endings) = normalize_newlines(&decoded.text);
            Ok(FileContent {
                text,
                line_ending,
                has_bom,
                mixed_line_endings,
                encoding: decoded.encoding,
                decode_errors: decoded.invalid_sequences,
            })
        }
        Err(error) => Err(map_decode_error(path, error)),
    }
}

fn map_decode_error(path: &Path, error: DecodeError) -> FileError {
    match error {
        DecodeError::Binary => FileError::BinaryFile(path.to_path_buf()),
        DecodeError::UnsupportedEncoding { encoding } => FileError::UnsupportedEncoding {
            path: path.to_path_buf(),
            encoding: encoding.to_owned(),
        },
        DecodeError::TooManyErrors { encoding, .. } => FileError::EncodingErrors {
            path: path.to_path_buf(),
            encoding: encoding.label().to_owned(),
        },
    }
}

/// Save content atomically.
///
/// `path` is only replaced after the complete new content has been written and
/// synchronized. If any step fails, the original file is left untouched and
/// the temporary file is removed.
pub fn write_atomic(path: &Path, content: SaveContent<'_>) -> Result<(), FileError> {
    write_atomic_with(path, content, platform_fs::replace_file)
}

fn write_atomic_with<F>(path: &Path, content: SaveContent<'_>, replace: F) -> Result<(), FileError>
where
    F: FnOnce(&Path, &Path) -> io::Result<()>,
{
    let existing_permissions = match fs::metadata(path) {
        Ok(metadata) => {
            if metadata.is_dir() {
                return Err(FileError::IsDirectory(path.to_path_buf()));
            }
            if metadata.permissions().readonly() {
                return Err(FileError::ReadOnly(path.to_path_buf()));
            }
            Some(metadata.permissions())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(FileError::from_io(path, error)),
    };

    let bytes = render_bytes(content);
    let (temporary_path, mut temporary_file) = create_temporary_file(path)?;
    let mut cleanup = TemporaryFileGuard::new(temporary_path.clone());

    temporary_file
        .write_all(&bytes)
        .map_err(|error| FileError::from_io(path, error))?;
    if let Some(permissions) = existing_permissions {
        fs::set_permissions(&temporary_path, permissions)
            .map_err(|error| FileError::from_io(path, error))?;
    }
    temporary_file
        .sync_all()
        .map_err(|error| FileError::from_io(path, error))?;
    drop(temporary_file);

    replace(&temporary_path, path).map_err(|error| FileError::from_io(path, error))?;
    cleanup.disarm();
    Ok(())
}

/// Copy `source` to a `target` that must not exist yet.
///
/// Pasted images always get a fresh name, so the target is created with
/// `create_new` instead of the replace protocol used for document saves: an
/// existing file is never overwritten and a failed copy removes the partial
/// target. The opened clipboard format is platform-specific and lives in
/// `ui_bridge`; this is the only file-copy implementation.
pub fn copy_file_to_new(source: &Path, target: &Path) -> Result<(), FileError> {
    let mut input = File::open(source).map_err(|error| FileError::from_io(source, error))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| FileError::from_io(target, error))?;
    let result = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
    drop(output);
    if let Err(error) = result {
        let _ = fs::remove_file(target);
        return Err(FileError::from_io(target, error));
    }
    Ok(())
}

/// Write `bytes` to a `target` that must not exist yet.
///
/// Clipboard bitmaps are encoded to PNG in memory and then written with the
/// same create-new guarantee as [`copy_file_to_new`]: an existing image is
/// never overwritten and a failed write removes the partial target. This is
/// the only file-creation implementation for pasted image bytes.
pub fn write_bytes_to_new(target: &Path, bytes: &[u8]) -> Result<(), FileError> {
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| FileError::from_io(target, error))?;
    let result = output.write_all(bytes).and_then(|_| output.sync_all());
    drop(output);
    if let Err(error) = result {
        let _ = fs::remove_file(target);
        return Err(FileError::from_io(target, error));
    }
    Ok(())
}

/// Write a small UTF-8 auxiliary file (session/recovery JSON) atomically.
///
/// Parent directories are created first. The file always uses LF and no BOM.
pub fn write_text_atomic(path: &Path, text: &str) -> Result<(), FileError> {
    ensure_directory(
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(".")),
    )?;
    write_atomic(
        path,
        SaveContent {
            text,
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
}

/// Read a bounded UTF-8 prefix without loading the rest of the file.
///
/// This is used for child-panel previews. The returned text may end mid-line
/// and may be shorter than the file; an invalid UTF-8 sequence after a valid
/// prefix is ignored, while invalid bytes at the very start are reported like
/// [`read`]. The caller decides whether a missing or invalid file is worth
/// showing in the UI.
pub fn read_prefix(path: &Path, max_bytes: usize) -> Result<String, FileError> {
    let metadata = fs::metadata(path).map_err(|error| FileError::from_io(path, error))?;
    if metadata.is_dir() {
        return Err(FileError::IsDirectory(path.to_path_buf()));
    }

    let file = File::open(path).map_err(|error| FileError::from_io(path, error))?;
    let mut bytes = Vec::with_capacity(max_bytes.min(8 * 1024));
    file.take(max_bytes as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| FileError::from_io(path, error))?;

    let (has_bom, body) = if bytes.starts_with(UTF8_BOM) {
        (true, &bytes[UTF8_BOM.len()..])
    } else {
        (false, &bytes[..])
    };
    let text = match std::str::from_utf8(body) {
        Ok(text) => text,
        Err(error) => {
            // A prefix read commonly ends in the middle of a multi-byte
            // character. Keep the valid prefix instead of rejecting the whole
            // preview. Binary files whose first byte is invalid still fail.
            if error.valid_up_to() == 0 {
                return Err(FileError::InvalidUtf8 {
                    path: path.to_path_buf(),
                    offset: if has_bom { UTF8_BOM.len() } else { 0 },
                    error_len: error.error_len(),
                });
            }
            std::str::from_utf8(&body[..error.valid_up_to()]).unwrap_or_default()
        }
    };
    Ok(text.to_owned())
}

/// Read an auxiliary UTF-8 file, returning `None` when it does not exist.
pub fn read_optional_text(path: &Path) -> Result<Option<String>, FileError> {
    match read(path) {
        Ok(content) => Ok(Some(content.text)),
        Err(FileError::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Create a directory and all of its parents if needed.
pub fn ensure_directory(path: &Path) -> Result<(), FileError> {
    fs::create_dir_all(path).map_err(|error| FileError::from_io(path, error))
}

/// List regular files in `directory`. A missing directory is treated as empty.
pub fn list_files(directory: &Path) -> Result<Vec<PathBuf>, FileError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(FileError::from_io(directory, error)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| FileError::from_io(directory, error))?;
        let path = entry.path();
        if entry
            .file_type()
            .map_err(|error| FileError::from_io(&path, error))?
            .is_file()
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Remove a file, treating an already-missing file as success.
pub fn delete_file_if_exists(path: &Path) -> Result<(), FileError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(FileError::from_io(path, error)),
    }
}

/// Last modification time in milliseconds since the Unix epoch, if available.
pub fn file_modified_ms(path: &Path) -> Option<u64> {
    match disk_version(path) {
        DiskVersion::Present(stamp) => stamp.modified_ms,
        DiskVersion::Unknown | DiskVersion::Missing => None,
    }
}

/// Stamp of an existing file, or `None` when it is missing/unreadable.
pub fn file_stamp(path: &Path) -> Option<FileStamp> {
    match disk_version(path) {
        DiskVersion::Present(stamp) => Some(stamp),
        DiskVersion::Unknown | DiskVersion::Missing => None,
    }
}

/// Normalize CRLF, lone CR and LF to the internal `\n` representation.
///
/// This is also used by the editor controller for text arriving from the UI
/// (for example a clipboard paste containing CRLF), so the document model
/// never stores carriage returns.
pub fn normalize_newlines(text: &str) -> (String, LineEnding, bool) {
    let bytes = text.as_bytes();
    let mut normalized = String::with_capacity(text.len());
    let mut crlf = 0usize;
    let mut lone_lf = 0usize;
    let mut lone_cr = 0usize;
    let mut index = 0usize;

    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                if bytes.get(index + 1) == Some(&b'\n') {
                    crlf += 1;
                    index += 2;
                } else {
                    lone_cr += 1;
                    index += 1;
                }
                normalized.push('\n');
            }
            b'\n' => {
                lone_lf += 1;
                normalized.push('\n');
                index += 1;
            }
            _ => {
                let start = index;
                while index < bytes.len() && bytes[index] != b'\r' && bytes[index] != b'\n' {
                    index += 1;
                }
                // `start..index` starts and ends on ASCII newline boundaries,
                // so this slice is always valid UTF-8.
                normalized.push_str(&text[start..index]);
            }
        }
    }

    let (line_ending, mixed_line_endings) = match (crlf > 0, lone_lf > 0, lone_cr > 0) {
        (false, false, false) => (LineEnding::Lf, false),
        (true, false, false) => (LineEnding::Crlf, false),
        (false, true, false) => (LineEnding::Lf, false),
        (false, false, true) => (LineEnding::Lf, true),
        _ => (LineEnding::Lf, true),
    };

    (normalized, line_ending, mixed_line_endings)
}

fn render_bytes(content: SaveContent<'_>) -> Vec<u8> {
    let added_line_bytes = match content.line_ending {
        LineEnding::Lf => 0,
        LineEnding::Crlf => content.text.bytes().filter(|byte| *byte == b'\n').count(),
    };
    let bom_bytes = if content.has_bom { UTF8_BOM.len() } else { 0 };
    let mut bytes = Vec::with_capacity(content.text.len() + added_line_bytes + bom_bytes);

    if content.has_bom {
        bytes.extend_from_slice(UTF8_BOM);
    }

    match content.line_ending {
        LineEnding::Lf => bytes.extend_from_slice(content.text.as_bytes()),
        LineEnding::Crlf => {
            for byte in content.text.bytes() {
                if byte == b'\n' {
                    bytes.extend_from_slice(b"\r\n");
                } else {
                    bytes.push(byte);
                }
            }
        }
    }

    bytes
}

fn create_temporary_file(target: &Path) -> Result<(PathBuf, File), FileError> {
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .ok_or_else(|| FileError::InvalidPath(target.to_path_buf()))?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    let mut last_collision = None;
    for _ in 0..100 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut temporary_name = OsString::from(TEMP_PREFIX);
        temporary_name.push(file_name);
        temporary_name.push(format!("-{}-{counter}-{nonce}", process::id()));
        let candidate = parent.join(temporary_name);

        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                last_collision = Some(error);
            }
            Err(error) => return Err(FileError::from_io(target, error)),
        }
    }

    Err(FileError::Io {
        path: target.to_path_buf(),
        source: last_collision.unwrap_or_else(|| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not allocate a unique temporary file",
            )
        }),
    })
}

struct TemporaryFileGuard {
    path: Option<PathBuf>,
}

impl TemporaryFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TemporaryFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory_file_names(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn injected_replace_failure_keeps_original_and_removes_temp() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("notes.md");
        fs::write(&target, b"original bytes").unwrap();
        let before = directory_file_names(directory.path());

        let error = write_atomic_with(
            &target,
            SaveContent {
                text: "replacement",
                line_ending: LineEnding::Lf,
                has_bom: false,
            },
            |_temporary, _target| Err(io::Error::other("injected replace failure")),
        )
        .unwrap_err();

        assert!(matches!(error, FileError::Io { .. }));
        assert_eq!(fs::read(&target).unwrap(), b"original bytes");
        assert_eq!(directory_file_names(directory.path()), before);
        assert!(!before.iter().any(|name| name.starts_with(TEMP_PREFIX)));
    }

    #[test]
    fn temporary_file_is_created_next_to_target_and_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("notes.md");
        fs::write(&target, b"old").unwrap();

        write_atomic_with(
            &target,
            SaveContent {
                text: "new\n",
                line_ending: LineEnding::Lf,
                has_bom: false,
            },
            |temporary, target| {
                assert_eq!(temporary.parent(), target.parent());
                assert!(temporary.exists());
                platform_fs::replace_file(temporary, target)
            },
        )
        .unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"new\n");
        assert_eq!(
            directory_file_names(directory.path()),
            vec!["notes.md".to_owned()]
        );
    }

    #[test]
    fn copy_file_to_new_copies_bytes_and_never_overwrites() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.png");
        let target = directory.path().join("assets/photo.png");
        fs::write(&source, b"image bytes").unwrap();
        fs::create_dir_all(target.parent().unwrap()).unwrap();

        copy_file_to_new(&source, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"image bytes");

        assert!(copy_file_to_new(&source, &target).is_err());
        assert_eq!(
            fs::read(&target).unwrap(),
            b"image bytes",
            "an existing target keeps its bytes"
        );
    }

    #[test]
    fn write_bytes_to_new_writes_once_and_never_overwrites() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("assets/image.png");
        fs::create_dir_all(target.parent().unwrap()).unwrap();

        write_bytes_to_new(&target, b"png bytes").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"png bytes");

        assert!(write_bytes_to_new(&target, b"replacement").is_err());
        assert_eq!(
            fs::read(&target).unwrap(),
            b"png bytes",
            "an existing target keeps its bytes"
        );
    }

    #[test]
    fn newline_detection_matrix() {
        assert_eq!(
            normalize_newlines("a\nb\n"),
            ("a\nb\n".to_owned(), LineEnding::Lf, false)
        );
        assert_eq!(
            normalize_newlines("a\r\nb\r\n"),
            ("a\nb\n".to_owned(), LineEnding::Crlf, false)
        );
        assert_eq!(
            normalize_newlines("a\nb"),
            ("a\nb".to_owned(), LineEnding::Lf, false)
        );
        assert_eq!(
            normalize_newlines("a\r\nb\nc\r\n"),
            ("a\nb\nc\n".to_owned(), LineEnding::Lf, true)
        );
        assert_eq!(
            normalize_newlines("a\rb\r"),
            ("a\nb\n".to_owned(), LineEnding::Lf, true)
        );
    }

    #[test]
    fn render_bytes_respects_bom_and_line_ending() {
        assert_eq!(
            render_bytes(SaveContent {
                text: "a\nb\n",
                line_ending: LineEnding::Lf,
                has_bom: false,
            }),
            b"a\nb\n"
        );
        assert_eq!(
            render_bytes(SaveContent {
                text: "a\nb\n",
                line_ending: LineEnding::Crlf,
                has_bom: false,
            }),
            b"a\r\nb\r\n"
        );
        assert_eq!(
            render_bytes(SaveContent {
                text: "a\n",
                line_ending: LineEnding::Lf,
                has_bom: true,
            }),
            b"\xEF\xBB\xBFa\n"
        );
    }
}
