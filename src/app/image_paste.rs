//! Store inserted image files and clipboard bitmaps in `assets/`.
//!
//! Clipboard file formats are platform-specific, so `ui_bridge` only extracts
//! the copied paths or the raw RGBA bitmap; this module owns validation,
//! naming, PNG encoding, the create-new write/copy operation and Markdown
//! escaping. There is exactly one implementation of the source →
//! `![alt](assets/...)` mapping.
//!
//! Pasting never modifies the Markdown source here. All sources are validated
//! before the first write and every asset created by a failed call is removed
//! again, so the caller only inserts text after a complete success.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Cursor};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::app::file_service::{self, FileError};
use crate::app::i18n;
use crate::app::image_service::{MAX_IMAGE_FILE_BYTES, MAX_IMAGE_PIXELS, is_image_path};
use crate::app::local_path;

/// Folder (relative to the Markdown file) that receives pasted images.
pub const ASSETS_DIR: &str = "assets";

/// Upper bound for collision suffixes (`photo-2.png` …) before giving up.
const MAX_NAME_ATTEMPTS: u32 = 10_000;

/// Images copied by one paste operation.
#[derive(Debug)]
pub struct PastedImages {
    /// Markdown image blocks separated by one blank line.
    pub markdown: String,
    /// Escaped Markdown destinations, in paste order.
    pub destinations: Vec<String>,
    /// Files created in `assets/` by this call.
    ///
    /// A source that already lives in `assets/` is reused and not listed here.
    pub copied: Vec<PathBuf>,
}

impl PastedImages {
    /// Number of pasted images (not counting ignored non-image files).
    pub fn count(&self) -> usize {
        self.destinations.len()
    }
}

/// One image source to store in `<document dir>/assets/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// An existing local image file, copied byte-for-byte.
    File(PathBuf),
    /// Already encoded image bytes (for example a PNG produced from a
    /// clipboard bitmap) with their target file name.
    Bytes { name: String, bytes: Vec<u8> },
}

/// Why copied files or clipboard images could not be turned into Markdown images.
#[derive(Debug, Error)]
pub enum ImagePasteError {
    #[error("Save the document before pasting an image")]
    NoDocumentPath,
    #[error("No image file in the clipboard")]
    NoImages,
    #[error("Unsupported image format: {0}")]
    UnsupportedFormat(PathBuf),
    #[error("Image file does not exist: {0}")]
    Missing(PathBuf),
    #[error("Not a regular file: {0}")]
    NotAFile(PathBuf),
    #[error("Image file exceeds the 16 MB limit: {0}")]
    TooLarge(PathBuf),
    #[error("Image data exceeds the 16 MB limit: {name}")]
    ImageDataTooLarge { name: String },
    #[error("Invalid image file name: {name}")]
    InvalidName { name: String },
    #[error("Clipboard image dimensions are invalid")]
    InvalidImageDimensions,
    #[error("Clipboard image data is invalid")]
    InvalidImageData,
    #[error("Image exceeds the 32 MP pixel limit")]
    TooManyPixels,
    #[error("Could not encode clipboard image: {error}")]
    EncodeImage { error: String },
    #[error("Image file name is not valid UTF-8: {0}")]
    NonUtf8Name(PathBuf),
    #[error("Image file name contains control characters: {0}")]
    ControlCharacter(PathBuf),
    #[error("Could not read image file {path}: {source}")]
    Inspect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("assets exists but is not a directory: {0}")]
    AssetsNotDirectory(PathBuf),
    #[error("Could not create image directory {path}: {source}")]
    CreateAssets {
        path: PathBuf,
        #[source]
        source: FileError,
    },
    #[error("Could not find an available image file name in {dir}: {name}")]
    NoAvailableName { dir: PathBuf, name: String },
    #[error("Could not copy image to {path}: {source}")]
    Copy {
        path: PathBuf,
        #[source]
        source: FileError,
    },
    #[error("Could not write image to {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: FileError,
    },
}

impl ImagePasteError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        let path = |path: &PathBuf| path.display().to_string();
        match self {
            Self::NoDocumentPath => {
                i18n::tr("Save the document before pasting an image").to_owned()
            }
            Self::NoImages => i18n::tr("No image file in the clipboard").to_owned(),
            Self::UnsupportedFormat(path_buf) => i18n::trf(
                "Unsupported image format: {path}",
                &[("path", path(path_buf))],
            ),
            Self::Missing(path_buf) => i18n::trf(
                "Image file does not exist: {path}",
                &[("path", path(path_buf))],
            ),
            Self::NotAFile(path_buf) => {
                i18n::trf("Not a regular file: {path}", &[("path", path(path_buf))])
            }
            Self::TooLarge(path_buf) => i18n::trf(
                "Image file exceeds the 16 MB limit: {path}",
                &[("path", path(path_buf))],
            ),
            Self::ImageDataTooLarge { name } => i18n::trf(
                "Image data exceeds the 16 MB limit: {name}",
                &[("name", name.clone())],
            ),
            Self::InvalidName { name } => {
                i18n::trf("Invalid image file name: {name}", &[("name", name.clone())])
            }
            Self::InvalidImageDimensions => {
                i18n::tr("Clipboard image dimensions are invalid").to_owned()
            }
            Self::InvalidImageData => i18n::tr("Clipboard image data is invalid").to_owned(),
            Self::TooManyPixels => i18n::tr("Image exceeds the 32 MP pixel limit").to_owned(),
            Self::EncodeImage { error } => i18n::trf(
                "Could not encode clipboard image: {error}",
                &[("error", error.clone())],
            ),
            Self::NonUtf8Name(path_buf) => i18n::trf(
                "Image file name is not valid UTF-8: {path}",
                &[("path", path(path_buf))],
            ),
            Self::ControlCharacter(path_buf) => i18n::trf(
                "Image file name contains control characters: {path}",
                &[("path", path(path_buf))],
            ),
            Self::Inspect {
                path: path_buf,
                source,
            } => i18n::trf(
                "Could not read image file {path}: {source}",
                &[("path", path(path_buf)), ("source", source.to_string())],
            ),
            Self::AssetsNotDirectory(path_buf) => i18n::trf(
                "assets exists but is not a directory: {path}",
                &[("path", path(path_buf))],
            ),
            Self::CreateAssets {
                path: path_buf,
                source,
            } => i18n::trf(
                "Could not create image directory {path}: {source}",
                &[("path", path(path_buf)), ("source", source.user_message())],
            ),
            Self::NoAvailableName { dir, name } => i18n::trf(
                "Could not find an available image file name in {dir}: {name}",
                &[("dir", dir.display().to_string()), ("name", name.clone())],
            ),
            Self::Copy {
                path: path_buf,
                source,
            } => i18n::trf(
                "Could not copy image to {path}: {source}",
                &[("path", path(path_buf)), ("source", source.user_message())],
            ),
            Self::Write {
                path: path_buf,
                source,
            } => i18n::trf(
                "Could not write image to {path}: {source}",
                &[("path", path(path_buf)), ("source", source.user_message())],
            ),
        }
    }
}

/// Split clipboard paths into pasteable images and ignored files.
pub fn split_image_files(files: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut images = Vec::new();
    let mut ignored = Vec::new();
    for file in files {
        if has_image_extension(file) {
            images.push(file.clone());
        } else {
            ignored.push(file.clone());
        }
    }
    (images, ignored)
}

/// Copy every source image into `<document dir>/assets/`.
///
/// Returns the Markdown source for one standalone image block per file, with
/// percent-encoded destinations so spaces, parentheses and `#` stay inside the
/// link destination. The document path must exist; unsaved documents cannot
/// host a relative `assets/` folder.
pub fn paste_images(
    document_path: Option<&Path>,
    sources: &[PathBuf],
) -> Result<PastedImages, ImagePasteError> {
    let sources: Vec<ImageSource> = sources.iter().cloned().map(ImageSource::File).collect();
    paste_image_sources(document_path, &sources)
}

/// Store one or more image sources in `<document dir>/assets/`.
///
/// File sources are copied and byte sources are written with create-new, so
/// existing assets are never overwritten. All sources are validated before the
/// first filesystem mutation and every created asset is removed again when a
/// later source fails.
pub fn paste_image_sources(
    document_path: Option<&Path>,
    sources: &[ImageSource],
) -> Result<PastedImages, ImagePasteError> {
    if sources.is_empty() {
        return Err(ImagePasteError::NoImages);
    }
    let directory = document_path
        .and_then(Path::parent)
        .ok_or(ImagePasteError::NoDocumentPath)?;

    // Validate every source before the first write so an invalid selection
    // never leaves a partial `assets/` folder behind.
    let mut prepared = Vec::with_capacity(sources.len());
    for source in sources {
        prepared.push(prepare_source(source)?);
    }

    let assets = directory.join(ASSETS_DIR);
    let created_assets_dir = match fs::metadata(&assets) {
        Ok(metadata) if metadata.is_dir() => false,
        Ok(_) => return Err(ImagePasteError::AssetsNotDirectory(assets)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            file_service::ensure_directory(&assets).map_err(|source| {
                ImagePasteError::CreateAssets {
                    path: assets.clone(),
                    source,
                }
            })?;
            true
        }
        Err(source) => {
            return Err(ImagePasteError::Inspect {
                path: assets,
                source,
            });
        }
    };
    // Canonical parent of `assets/`; a source already stored there is reused
    // instead of copied to a `-2` duplicate.
    let assets_key = fs::canonicalize(&assets).ok();

    let mut copied = Vec::new();
    let mut destinations = Vec::with_capacity(prepared.len());
    let mut blocks = Vec::with_capacity(prepared.len());
    for source in prepared {
        let name = match source {
            PreparedImage::File { source, name } => {
                let already_inside = source
                    .parent()
                    .and_then(|parent| fs::canonicalize(parent).ok())
                    .zip(assets_key.clone())
                    .is_some_and(|(parent, assets)| parent == assets);
                if already_inside {
                    name.to_owned()
                } else {
                    let name = match unique_name(&assets, name) {
                        Ok(name) => name,
                        Err(error) => {
                            rollback(&copied, &assets, created_assets_dir);
                            return Err(error);
                        }
                    };
                    let target = assets.join(&name);
                    if let Err(source_error) = file_service::copy_file_to_new(source, &target) {
                        rollback(&copied, &assets, created_assets_dir);
                        return Err(ImagePasteError::Copy {
                            path: target,
                            source: source_error,
                        });
                    }
                    copied.push(target);
                    name
                }
            }
            PreparedImage::Bytes { name, bytes } => {
                let name = match unique_name(&assets, name) {
                    Ok(name) => name,
                    Err(error) => {
                        rollback(&copied, &assets, created_assets_dir);
                        return Err(error);
                    }
                };
                let target = assets.join(&name);
                if let Err(source_error) = file_service::write_bytes_to_new(&target, bytes) {
                    rollback(&copied, &assets, created_assets_dir);
                    return Err(ImagePasteError::Write {
                        path: target,
                        source: source_error,
                    });
                }
                copied.push(target);
                name
            }
        };

        let destination = local_path::encode_destination(&format!("{ASSETS_DIR}/{name}"));
        let alt = escape_alt_text(alt_text(&name));
        blocks.push(format!("![{alt}]({destination})"));
        destinations.push(destination);
    }

    Ok(PastedImages {
        markdown: blocks.join("\n\n"),
        destinations,
        copied,
    })
}

/// Encode an RGBA8 clipboard bitmap as PNG.
///
/// The decoded pixel count must stay within the same 32 MP limit used by image
/// display; the encoded byte size is then checked against the shared 16 MB
/// asset limit by [`paste_image_sources`].
pub fn encode_png_rgba(
    width: usize,
    height: usize,
    rgba: Vec<u8>,
) -> Result<Vec<u8>, ImagePasteError> {
    if width == 0 || height == 0 {
        return Err(ImagePasteError::InvalidImageDimensions);
    }
    let pixels = (width as u64)
        .checked_mul(height as u64)
        .ok_or(ImagePasteError::InvalidImageDimensions)?;
    if pixels > MAX_IMAGE_PIXELS {
        return Err(ImagePasteError::TooManyPixels);
    }
    let expected = pixels
        .checked_mul(4)
        .and_then(|len| usize::try_from(len).ok())
        .ok_or(ImagePasteError::InvalidImageDimensions)?;
    if rgba.len() != expected {
        return Err(ImagePasteError::InvalidImageData);
    }
    let width = u32::try_from(width).map_err(|_| ImagePasteError::InvalidImageDimensions)?;
    let height = u32::try_from(height).map_err(|_| ImagePasteError::InvalidImageDimensions)?;
    let image = image::RgbaImage::from_raw(width, height, rgba)
        .ok_or(ImagePasteError::InvalidImageDimensions)?;
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .map_err(|error| ImagePasteError::EncodeImage {
            error: error.to_string(),
        })?;
    Ok(bytes)
}

/// File name for a clipboard bitmap inserted at `time` (UTC).
///
/// Collisions within the same second get the usual `-2`, `-3` suffix from
/// [`paste_image_sources`].
pub fn clipboard_image_name(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let days = (seconds / 86_400) as i64;
    let seconds_of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("image-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}.png")
}

/// Convert days since 1970-01-01 to a proleptic Gregorian (year, month, day).
///
/// Howard Hinnant's civil-from-days algorithm, kept local so the app does not
/// need a time-zone or date dependency for screenshot file names.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u32;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = i64::from(year_of_era) + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Wrap pasted image blocks in blank lines when the insertion point shares a
/// line with existing text.
///
/// Image thumbnails only render for standalone lines, so pasting in the middle
/// of a paragraph must not leave inline `![](...)` source behind. `range` is
/// the selection or empty caret being replaced in `source`.
pub fn isolate_block(source: &str, range: &Range<usize>, block: &str) -> String {
    let start = range.start.min(source.len());
    let end = range.end.max(start).min(source.len());
    let before = source[..start].rsplit('\n').next().unwrap_or_default();
    let after = source[end..].split('\n').next().unwrap_or_default();
    let mut text = String::with_capacity(block.len() + 4);
    if !before.trim().is_empty() {
        text.push_str("\n\n");
    }
    text.push_str(block);
    if !after.trim().is_empty() {
        text.push_str("\n\n");
    }
    text
}

enum PreparedImage<'a> {
    File { source: &'a Path, name: &'a str },
    Bytes { name: &'a str, bytes: &'a [u8] },
}

fn prepare_source(source: &ImageSource) -> Result<PreparedImage<'_>, ImagePasteError> {
    match source {
        ImageSource::File(source) => {
            let name = validate_source(source)?;
            Ok(PreparedImage::File { source, name })
        }
        ImageSource::Bytes { name, bytes } => {
            validate_byte_source(name, bytes)?;
            Ok(PreparedImage::Bytes { name, bytes })
        }
    }
}

fn validate_byte_source(name: &str, bytes: &[u8]) -> Result<(), ImagePasteError> {
    if name.is_empty()
        || name.contains(['/', '\\', ':', '\0'])
        || matches!(name, "." | "..")
        || Path::new(name).components().count() != 1
    {
        return Err(ImagePasteError::InvalidName {
            name: name.to_owned(),
        });
    }
    if !has_image_extension(Path::new(name)) {
        return Err(ImagePasteError::UnsupportedFormat(PathBuf::from(name)));
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err(ImagePasteError::ControlCharacter(PathBuf::from(name)));
    }
    if bytes.len() as u64 > MAX_IMAGE_FILE_BYTES {
        return Err(ImagePasteError::ImageDataTooLarge {
            name: name.to_owned(),
        });
    }
    Ok(())
}

/// Check one clipboard path and return its UTF-8 file name.
fn validate_source(source: &Path) -> Result<&str, ImagePasteError> {
    if !has_image_extension(source) {
        return Err(ImagePasteError::UnsupportedFormat(source.to_path_buf()));
    }
    let metadata = fs::metadata(source).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => ImagePasteError::Missing(source.to_path_buf()),
        _ => ImagePasteError::Inspect {
            path: source.to_path_buf(),
            source: error,
        },
    })?;
    if !metadata.is_file() {
        return Err(ImagePasteError::NotAFile(source.to_path_buf()));
    }
    if metadata.len() > MAX_IMAGE_FILE_BYTES {
        return Err(ImagePasteError::TooLarge(source.to_path_buf()));
    }
    let name = source
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| ImagePasteError::NonUtf8Name(source.to_path_buf()))?;
    // A newline/tab or Unicode line separator in a Unix file name would break
    // the Markdown image block and the alt text.
    if name
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err(ImagePasteError::ControlCharacter(source.to_path_buf()));
    }
    Ok(name)
}

fn has_image_extension(path: &Path) -> bool {
    is_image_path(path)
}

/// Pick `name` or the first free `stem-N.ext` in `assets/`.
fn unique_name(assets: &Path, name: &str) -> Result<String, ImagePasteError> {
    if !is_taken(assets, name) {
        return Ok(name.to_owned());
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(OsStr::to_str).unwrap_or(name);
    let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default();
    for index in 2..MAX_NAME_ATTEMPTS {
        let candidate = if extension.is_empty() {
            format!("{stem}-{index}")
        } else {
            format!("{stem}-{index}.{extension}")
        };
        if !is_taken(assets, &candidate) {
            return Ok(candidate);
        }
    }
    Err(ImagePasteError::NoAvailableName {
        dir: assets.to_path_buf(),
        name: name.to_owned(),
    })
}

fn is_taken(directory: &Path, name: &str) -> bool {
    fs::symlink_metadata(directory.join(name)).is_ok()
}

/// Remove assets created by a failed call; never touches pre-existing files.
fn rollback(copied: &[PathBuf], assets: &Path, created_assets_dir: bool) {
    for path in copied.iter().rev() {
        let _ = file_service::delete_file_if_exists(path);
    }
    if created_assets_dir {
        // Only succeeds while the folder is empty, so a concurrent file is
        // never removed.
        let _ = fs::remove_dir(assets);
    }
}

/// File stem used as the image alt text.
fn alt_text(name: &str) -> &str {
    Path::new(name)
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or(name)
}

/// Escape characters that would terminate the Markdown link label.
fn escape_alt_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '[' | ']') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::image_service::resolve_local_image;

    fn write_image(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create image directory");
        }
        fs::write(path, bytes).expect("write image fixture");
    }

    fn temp_document() -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("notes/note.md");
        write_image(&document, b"# note");
        (directory, document)
    }

    #[test]
    fn pasting_copies_into_assets_and_returns_a_relative_destination() {
        let (directory, document) = temp_document();
        let source = directory.path().join("photo.png");
        write_image(&source, b"png");

        let pasted = paste_images(Some(&document), std::slice::from_ref(&source)).expect("paste");

        assert_eq!(pasted.destinations, vec!["assets/photo.png"]);
        assert_eq!(pasted.markdown, "![photo](assets/photo.png)");
        assert_eq!(pasted.count(), 1);
        let copied = directory.path().join("notes/assets/photo.png");
        assert_eq!(pasted.copied, vec![copied.clone()]);
        assert_eq!(fs::read(&copied).expect("read copy"), b"png");
        assert!(source.exists(), "the source file is kept");
        assert_eq!(
            resolve_local_image(Some(&document), "assets/photo.png")
                .expect("resolve")
                .path,
            crate::app::platform::paths::storage_path(&copied)
        );
    }

    #[test]
    fn byte_sources_write_image_data_and_generate_markdown() {
        let (directory, document) = temp_document();
        let source = ImageSource::Bytes {
            name: "image-20240229-010203.png".to_owned(),
            bytes: b"png bytes".to_vec(),
        };

        let pasted = paste_image_sources(Some(&document), std::slice::from_ref(&source))
            .expect("paste bytes");

        assert_eq!(
            pasted.destinations,
            vec!["assets/image-20240229-010203.png"]
        );
        assert_eq!(
            pasted.markdown,
            "![image-20240229-010203](assets/image-20240229-010203.png)"
        );
        let written = directory
            .path()
            .join("notes/assets/image-20240229-010203.png");
        assert_eq!(pasted.copied, vec![written.clone()]);
        assert_eq!(
            fs::read(&written).expect("read written image"),
            b"png bytes"
        );
    }

    #[test]
    fn byte_sources_use_collision_suffixes() {
        let (directory, document) = temp_document();
        let source = ImageSource::Bytes {
            name: "clip.png".to_owned(),
            bytes: b"one".to_vec(),
        };

        paste_image_sources(Some(&document), std::slice::from_ref(&source)).expect("first");
        let second =
            paste_image_sources(Some(&document), std::slice::from_ref(&source)).expect("second");

        assert_eq!(second.destinations, vec!["assets/clip-2.png"]);
        assert_eq!(
            fs::read(directory.path().join("notes/assets/clip.png")).expect("first"),
            b"one"
        );
        assert_eq!(
            fs::read(directory.path().join("notes/assets/clip-2.png")).expect("second"),
            b"one"
        );
    }

    #[test]
    fn byte_sources_validate_before_creating_assets() {
        let (directory, document) = temp_document();
        for (source, predicate) in [
            (
                ImageSource::Bytes {
                    name: "../clip.png".to_owned(),
                    bytes: b"png".to_vec(),
                },
                "invalid name",
            ),
            (
                ImageSource::Bytes {
                    name: "clip.txt".to_owned(),
                    bytes: b"png".to_vec(),
                },
                "unsupported extension",
            ),
            (
                ImageSource::Bytes {
                    name: "clip\n.png".to_owned(),
                    bytes: b"png".to_vec(),
                },
                "control character",
            ),
        ] {
            assert!(
                paste_image_sources(Some(&document), &[source]).is_err(),
                "{predicate} must be rejected"
            );
        }
        assert!(!directory.path().join("notes/assets").exists());

        let huge = ImageSource::Bytes {
            name: "huge.png".to_owned(),
            bytes: vec![0; MAX_IMAGE_FILE_BYTES as usize + 1],
        };
        assert!(matches!(
            paste_image_sources(Some(&document), &[huge]),
            Err(ImagePasteError::ImageDataTooLarge { .. })
        ));
        assert!(!directory.path().join("notes/assets").exists());
    }

    #[test]
    fn encode_png_rgba_round_trips_pixels() {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let png = encode_png_rgba(2, 2, rgba.clone()).expect("encode PNG");
        let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .expect("decode PNG")
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 2));
        assert_eq!(decoded.into_raw(), rgba);
    }

    #[test]
    fn encode_png_rgba_rejects_invalid_dimensions_and_pixel_limit() {
        assert!(matches!(
            encode_png_rgba(0, 2, Vec::new()),
            Err(ImagePasteError::InvalidImageDimensions)
        ));
        assert!(matches!(
            encode_png_rgba(2, 2, vec![0; 15]),
            Err(ImagePasteError::InvalidImageData)
        ));
        assert!(matches!(
            encode_png_rgba(8192, 4097, Vec::new()),
            Err(ImagePasteError::TooManyPixels)
        ));
    }

    #[test]
    fn clipboard_image_name_formats_utc_timestamp() {
        use std::time::Duration;

        assert_eq!(
            clipboard_image_name(UNIX_EPOCH),
            "image-19700101-000000.png"
        );
        assert_eq!(
            clipboard_image_name(UNIX_EPOCH + Duration::from_secs(1_709_168_523)),
            "image-20240229-010203.png"
        );
    }

    #[test]
    fn a_second_paste_gets_a_unique_name() {
        let (directory, document) = temp_document();
        let source = directory.path().join("photo.png");
        write_image(&source, b"one");

        paste_images(Some(&document), std::slice::from_ref(&source)).expect("first paste");
        let second = paste_images(Some(&document), std::slice::from_ref(&source)).expect("second");

        assert_eq!(second.destinations, vec!["assets/photo-2.png"]);
        assert_eq!(
            fs::read(directory.path().join("notes/assets/photo.png")).expect("first"),
            b"one"
        );
        assert_eq!(
            fs::read(directory.path().join("notes/assets/photo-2.png")).expect("second"),
            b"one"
        );
    }

    #[test]
    fn spaces_and_parentheses_resolve_back_to_the_copied_file() {
        let (directory, document) = temp_document();
        let source = directory.path().join("我的 图片 (1).png");
        write_image(&source, b"png");

        let pasted = paste_images(Some(&document), std::slice::from_ref(&source)).expect("paste");

        assert_eq!(
            pasted.destinations,
            vec!["assets/我的%20图片%20%281%29.png"]
        );
        let resolved = resolve_local_image(Some(&document), &pasted.destinations[0])
            .expect("encoded destination resolves");
        assert_eq!(
            resolved.path,
            crate::app::platform::paths::storage_path(
                &directory.path().join("notes/assets/我的 图片 (1).png")
            )
        );
    }

    #[test]
    fn alt_text_escapes_brackets() {
        let (directory, document) = temp_document();
        let source = directory.path().join("a[b]c.png");
        write_image(&source, b"png");

        let pasted = paste_images(Some(&document), std::slice::from_ref(&source)).expect("paste");

        assert_eq!(pasted.markdown, "![a\\[b\\]c](assets/a%5Bb%5Dc.png)");
        assert_eq!(escape_alt_text("a\\b"), "a\\\\b");
    }

    #[test]
    fn an_image_already_inside_assets_is_reused() {
        let (directory, document) = temp_document();
        let source = directory.path().join("notes/assets/photo.png");
        write_image(&source, b"png");

        let pasted = paste_images(Some(&document), std::slice::from_ref(&source)).expect("paste");

        assert_eq!(pasted.destinations, vec!["assets/photo.png"]);
        assert!(pasted.copied.is_empty(), "no duplicate file is created");
        assert!(!directory.path().join("notes/assets/photo-2.png").exists());
    }

    #[test]
    fn multiple_images_keep_order_and_are_separated_by_blank_lines() {
        let (directory, document) = temp_document();
        let first = directory.path().join("a.png");
        let second = directory.path().join("b.jpg");
        write_image(&first, b"a");
        write_image(&second, b"b");

        let pasted = paste_images(Some(&document), &[first, second]).expect("paste");

        assert_eq!(pasted.markdown, "![a](assets/a.png)\n\n![b](assets/b.jpg)");
        assert_eq!(pasted.destinations, vec!["assets/a.png", "assets/b.jpg"]);
    }

    #[test]
    fn unsaved_documents_are_rejected_before_writing() {
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("photo.png");
        write_image(&source, b"png");

        assert!(matches!(
            paste_images(None, std::slice::from_ref(&source)),
            Err(ImagePasteError::NoDocumentPath)
        ));
        assert!(!directory.path().join("assets").exists());
    }

    #[test]
    fn unsupported_formats_and_missing_files_are_rejected_without_assets() {
        let (directory, document) = temp_document();
        let text = directory.path().join("note.txt");
        write_image(&text, b"text");

        assert!(matches!(
            paste_images(Some(&document), std::slice::from_ref(&text)),
            Err(ImagePasteError::UnsupportedFormat(_))
        ));
        let missing = directory.path().join("missing.png");
        assert!(matches!(
            paste_images(Some(&document), &[missing]),
            Err(ImagePasteError::Missing(_))
        ));
        assert!(!directory.path().join("notes/assets").exists());
    }

    #[test]
    fn oversize_files_and_asset_file_conflicts_are_typed_errors() {
        let (directory, document) = temp_document();
        let huge = directory.path().join("huge.png");
        write_image(&huge, b"");
        fs::OpenOptions::new()
            .write(true)
            .open(&huge)
            .expect("open")
            .set_len(MAX_IMAGE_FILE_BYTES + 1)
            .expect("grow");
        assert!(matches!(
            paste_images(Some(&document), &[huge]),
            Err(ImagePasteError::TooLarge(_))
        ));
        assert!(!directory.path().join("notes/assets").exists());

        write_image(&directory.path().join("notes/assets"), b"not a folder");
        let source = directory.path().join("photo.png");
        write_image(&source, b"png");
        assert!(matches!(
            paste_images(Some(&document), &[source]),
            Err(ImagePasteError::AssetsNotDirectory(_))
        ));
    }

    #[test]
    fn generated_markdown_parses_as_a_standalone_image_row() {
        let (directory, document) = temp_document();
        let source = directory.path().join("我的 图片 (1).png");
        write_image(&source, b"png");
        let pasted = paste_images(Some(&document), std::slice::from_ref(&source)).expect("paste");

        let markdown = crate::core::markdown::parse(&pasted.markdown);
        assert!(
            matches!(
                markdown.blocks.first(),
                Some(crate::core::markdown::Block::Image { destination, .. })
                    if *destination == pasted.destinations[0]
            ),
            "generated source must parse as an image block: {}",
            pasted.markdown
        );
        let layout = crate::core::wysiwyg::WysiwygLayout::build(&pasted.markdown, &markdown);
        assert_eq!(layout.rows[0].kind, crate::core::wysiwyg::RowKind::Image);
        assert!(layout.rows[0].image.is_some(), "thumbnail metadata is set");
    }

    #[cfg(not(windows))]
    #[test]
    fn control_characters_in_names_are_rejected() {
        let (directory, document) = temp_document();
        let source = directory.path().join("bad\nname.png");
        write_image(&source, b"png");

        assert!(matches!(
            paste_images(Some(&document), &[source]),
            Err(ImagePasteError::ControlCharacter(_))
        ));
        assert!(!directory.path().join("notes/assets").exists());
    }

    #[test]
    fn paste_blocks_are_isolated_only_when_the_line_has_text() {
        let block = "![a](assets/a.png)";
        assert_eq!(isolate_block("", &(0..0), block), block);
        assert_eq!(isolate_block("\n", &(1..1), block), block);
        assert_eq!(
            isolate_block("hello world", &(5..5), block),
            format!("\n\n{block}\n\n")
        );
        assert_eq!(
            isolate_block("hello\nworld", &(6..6), block),
            format!("{block}\n\n")
        );
        assert_eq!(
            isolate_block("hello\nworld", &(11..11), block),
            format!("\n\n{block}")
        );
        assert_eq!(
            isolate_block("hello\nworld", &(0..5), block),
            block,
            "the existing newline already ends the image line"
        );
        assert_eq!(
            isolate_block("hello\n\nworld", &(6..7), block),
            format!("{block}\n\n"),
            "the remaining newline already ends the image line"
        );
    }

    #[test]
    fn rollback_removes_created_files_and_only_empty_asset_dirs() {
        let directory = tempfile::tempdir().expect("tempdir");
        let assets = directory.path().join("assets");
        fs::create_dir_all(&assets).expect("assets");
        let existing = assets.join("keep.png");
        let created = assets.join("new.png");
        fs::write(&existing, b"keep").expect("existing");
        fs::write(&created, b"new").expect("created");

        rollback(std::slice::from_ref(&created), &assets, true);

        assert!(!created.exists());
        assert!(existing.exists(), "pre-existing assets are never removed");
        assert!(assets.exists(), "a non-empty assets dir is kept");

        let empty = directory.path().join("empty-assets");
        fs::create_dir_all(&empty).expect("empty assets");
        rollback(&[], &empty, true);
        assert!(
            !empty.exists(),
            "an empty dir created by the paste is removed"
        );
    }

    #[test]
    fn split_image_files_partitions_the_clipboard_list() {
        let files = vec![
            PathBuf::from("a.png"),
            PathBuf::from("b.PNG"),
            PathBuf::from("notes.md"),
            PathBuf::from("folder"),
            PathBuf::from("c.jpeg"),
        ];
        let (images, ignored) = split_image_files(&files);
        assert_eq!(
            images,
            vec![
                PathBuf::from("a.png"),
                PathBuf::from("b.PNG"),
                PathBuf::from("c.jpeg")
            ]
        );
        assert_eq!(
            ignored,
            vec![PathBuf::from("notes.md"), PathBuf::from("folder")]
        );
    }

    #[test]
    fn destination_encoding_round_trips_through_percent_decode() {
        for name in ["a b.png", "100%.png", "a#b.png", "a(b).png", "a[b].png"] {
            let encoded = local_path::encode_destination(&format!("assets/{name}"));
            let (directory, document) = temp_document();
            let source = directory.path().join(name);
            write_image(&source, b"png");
            let pasted = paste_images(Some(&document), std::slice::from_ref(&source))
                .expect("paste unique destination");
            assert!(pasted.destinations[0].is_ascii());
            let resolved = resolve_local_image(Some(&document), &encoded)
                .unwrap_or_else(|error| panic!("{encoded}: {error}"));
            let expected = document
                .parent()
                .expect("document directory")
                .join(ASSETS_DIR)
                .join(name);
            assert_eq!(
                resolved.path,
                crate::app::platform::paths::storage_path(&expected),
                "{encoded}"
            );
        }
    }
}
