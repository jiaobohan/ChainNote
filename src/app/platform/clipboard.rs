//! Read file paths and bitmaps from the operating system clipboard.
//!
//! ChainNote supports copy-only paste from system file managers. The platform
//! clipboard may expose a cut marker, but it is intentionally ignored: pasting
//! always copies the files and never moves or deletes the source entries.
//! Clipboard bitmaps are returned as raw RGBA8 pixels so PNG encoding and the
//! 32 MP / 16 MB limits stay in `app::image_paste`.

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

/// Why a clipboard bitmap could not be read.
#[derive(Debug, Error)]
pub enum ImageClipboardError {
    #[error("Clipboard is unavailable: {0}")]
    Unavailable(String),
    #[error("Could not read clipboard image: {0}")]
    Read(String),
    #[error("Clipboard image data is invalid")]
    InvalidData,
}

impl ImageClipboardError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Unavailable(error) => i18n::trf(
                "Clipboard is unavailable: {error}",
                &[("error", error.clone())],
            ),
            Self::Read(error) => i18n::trf(
                "Could not read clipboard image: {error}",
                &[("error", error.clone())],
            ),
            Self::InvalidData => i18n::tr("Clipboard image data is invalid").to_owned(),
        }
    }
}

/// Raw RGBA8 bitmap read from the OS clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardImage {
    pub width: usize,
    pub height: usize,
    /// Row-major RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// Read the clipboard bitmap, if any.
///
/// `Ok(None)` means the clipboard does not currently expose an image (for
/// example it contains text or files only). Conversion/read failures stay
/// typed so callers can report them when no text fallback is available.
pub fn read_image() -> Result<Option<ClipboardImage>, ImageClipboardError> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|error| ImageClipboardError::Unavailable(error.to_string()))?;
    read_image_from(&mut clipboard)
}

/// Read the clipboard bitmap from an already opened clipboard handle.
///
/// `ui_bridge` reuses one handle for the file-list → bitmap → text paste order.
pub fn read_image_from(
    clipboard: &mut arboard::Clipboard,
) -> Result<Option<ClipboardImage>, ImageClipboardError> {
    match clipboard.get_image() {
        Ok(data) => validate_image_data(data.width, data.height, data.bytes.into_owned()).map(Some),
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(error) => Err(ImageClipboardError::Read(error.to_string())),
    }
}

/// Testable variant with an injected RGBA reader.
///
pub fn read_image_with(
    reader: impl FnOnce() -> Result<Option<(usize, usize, Vec<u8>)>, String>,
) -> Result<Option<ClipboardImage>, ImageClipboardError> {
    let Some((width, height, rgba)) = reader().map_err(ImageClipboardError::Read)? else {
        return Ok(None);
    };
    validate_image_data(width, height, rgba).map(Some)
}

fn validate_image_data(
    width: usize,
    height: usize,
    rgba: Vec<u8>,
) -> Result<ClipboardImage, ImageClipboardError> {
    if width == 0 || height == 0 {
        return Err(ImageClipboardError::InvalidData);
    }
    let expected = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(ImageClipboardError::InvalidData)?;
    if rgba.len() != expected {
        return Err(ImageClipboardError::InvalidData);
    }
    Ok(ClipboardImage {
        width,
        height,
        rgba,
    })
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

    #[test]
    fn injected_image_reader_validates_rgba_bytes() {
        let image = read_image_with(|| Ok(Some((2, 1, vec![255; 8]))))
            .unwrap()
            .expect("image");
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, vec![255; 8]);

        assert!(
            read_image_with(|| Ok(None)).unwrap().is_none(),
            "a clipboard without an image is not an error"
        );
        assert!(matches!(
            read_image_with(|| Ok(Some((2, 1, vec![0; 7])))),
            Err(ImageClipboardError::InvalidData)
        ));
        assert!(matches!(
            read_image_with(|| Ok(Some((0, 1, Vec::new())))),
            Err(ImageClipboardError::InvalidData)
        ));
        assert!(matches!(
            read_image_with(|| Err("conversion failed".into())),
            Err(ImageClipboardError::Read(_))
        ));
    }
}
