//! Read file paths copied by the operating system file manager.
//!
//! ChainNote supports copy-only paste from system file managers. The platform
//! clipboard may expose a cut marker, but it is intentionally ignored: pasting
//! always copies the files and never moves or deletes the source entries.

use std::path::PathBuf;

use thiserror::Error;

use crate::app::i18n;

/// Why the operating system file clipboard could not be read.
#[derive(Debug, Error)]
pub enum FileClipboardError {
    #[error("Clipboard is unavailable: {0}")]
    Unavailable(String),
    #[error("No files in the clipboard")]
    NoFiles,
    #[error("Could not read clipboard files: {0}")]
    Read(String),
    #[error("Could not write clipboard files: {0}")]
    Write(String),
}

impl FileClipboardError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Unavailable(error) => i18n::trf(
                "Clipboard is unavailable: {error}",
                &[("error", error.clone())],
            ),
            Self::NoFiles => i18n::tr("No files in the clipboard").to_owned(),
            Self::Read(error) => i18n::trf(
                "Could not read clipboard files: {error}",
                &[("error", error.clone())],
            ),
            Self::Write(error) => i18n::trf(
                "Could not write clipboard files: {error}",
                &[("error", error.clone())],
            ),
        }
    }
}

/// Local paths currently listed as copied files in the system clipboard.
///
/// Returns an empty list when the clipboard holds only text or an unsupported
/// format. The paths are returned in clipboard order and may be duplicates;
/// callers normalize and validate them before touching the filesystem.
pub fn read_file_list() -> Result<Vec<PathBuf>, FileClipboardError> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|error| FileClipboardError::Unavailable(error.to_string()))?;
    read_file_list_from(&mut clipboard)
}

/// Read the file list from an already opened clipboard handle so callers that
/// also need clipboard text reuse the same connection (for example WYSIWYG
/// paste falling back from files to text).
pub fn read_file_list_from(
    clipboard: &mut arboard::Clipboard,
) -> Result<Vec<PathBuf>, FileClipboardError> {
    let files = clipboard
        .get()
        .file_list()
        .map_err(|error| FileClipboardError::Read(error.to_string()))?;
    Ok(files
        .into_iter()
        .filter(|path| !path.as_os_str().is_empty())
        .collect())
}

/// Testable variant with an injected file-list reader.
///
/// It never touches the real clipboard, so tests do not depend on a desktop
/// session or its clipboard ownership.
pub fn read_file_list_with(
    reader: impl FnOnce() -> Result<Vec<PathBuf>, String>,
) -> Result<Vec<PathBuf>, FileClipboardError> {
    reader()
        .map(|files| {
            files
                .into_iter()
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        })
        .map_err(FileClipboardError::Read)
}

/// Publish copied workspace paths as a system file-management clipboard list.
///
/// This is copy-only: the operating-specific list (for example Windows
/// `CF_HDROP` or Linux `text/uri-list`) has no cut marker, so a file manager
/// pasting it copies the entries and leaves the source files in place.
pub fn write_file_list(paths: &[PathBuf]) -> Result<(), FileClipboardError> {
    let paths: Vec<&PathBuf> = paths
        .iter()
        .filter(|path| !path.as_os_str().is_empty())
        .collect();
    if paths.is_empty() {
        return Err(FileClipboardError::NoFiles);
    }
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|error| FileClipboardError::Unavailable(error.to_string()))?;
    clipboard
        .set()
        .file_list(&paths)
        .map_err(|error| FileClipboardError::Write(error.to_string()))
}

/// Testable variant with an injected system file-list writer.
pub fn write_file_list_with(
    paths: &[PathBuf],
    writer: impl FnOnce(&[PathBuf]) -> Result<(), String>,
) -> Result<(), FileClipboardError> {
    writer(paths).map_err(FileClipboardError::Write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injected_file_list_preserves_order_and_drops_empty_paths() {
        let files = read_file_list_with(|| {
            Ok(vec![
                PathBuf::from("first.md"),
                PathBuf::new(),
                PathBuf::from("folder"),
            ])
        })
        .unwrap();
        assert_eq!(
            files,
            vec![PathBuf::from("first.md"), PathBuf::from("folder")]
        );
    }

    #[test]
    fn injected_reader_errors_stay_typed() {
        let error = read_file_list_with(|| Err("clipboard owner closed".into())).unwrap_err();
        assert!(
            matches!(&error, FileClipboardError::Read(message) if message == "clipboard owner closed")
        );
        assert!(error.user_message().contains("clipboard owner closed"));
    }

    #[test]
    fn injected_writer_receives_paths_and_maps_errors() {
        let paths = vec![PathBuf::from("first.md"), PathBuf::from("folder")];
        let mut written = Vec::new();
        write_file_list_with(&paths, |files| {
            written.extend_from_slice(files);
            Ok(())
        })
        .unwrap();
        assert_eq!(written, paths);

        let error = write_file_list_with(&paths, |_| Err("clipboard busy".into())).unwrap_err();
        assert!(
            matches!(&error, FileClipboardError::Write(message) if message == "clipboard busy")
        );
        assert!(error.user_message().contains("clipboard busy"));
    }

    #[test]
    fn writing_an_empty_file_list_is_rejected_without_touching_the_clipboard() {
        assert!(matches!(
            write_file_list(&[]),
            Err(FileClipboardError::NoFiles)
        ));
        assert!(matches!(
            write_file_list(&[PathBuf::new()]),
            Err(FileClipboardError::NoFiles)
        ));
    }
}
