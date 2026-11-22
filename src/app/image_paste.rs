//! Copy image files pasted from the OS file manager into `assets/`.
//!
//! P7 second stage (2026-11-22, scheme B): clipboard file formats are
//! platform-specific, so `ui_bridge` only extracts the copied paths; this
//! module owns validation, naming, the copy operation and Markdown escaping.
//! There is exactly one implementation of the path → `![alt](assets/...)`
//! mapping.
//!
//! Pasting never modifies the Markdown source here. All files are validated
//! before the first copy and every asset created by a failed call is removed
//! again, so the caller only inserts text after a complete success.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::file_service::{self, FileError};
use crate::app::i18n;
use crate::app::image_service::MAX_IMAGE_FILE_BYTES;

/// Folder (relative to the Markdown file) that receives pasted images.
pub const ASSETS_DIR: &str = "assets";

/// Extensions accepted as pasteable images, matched case-insensitively.
///
/// This is a paste policy, not a decoder list: any file outside it is ignored
/// instead of being copied into the document folder.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg"];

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

/// Why copied files could not be turned into Markdown images.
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
    if sources.is_empty() {
        return Err(ImagePasteError::NoImages);
    }
    let directory = document_path
        .and_then(Path::parent)
        .ok_or(ImagePasteError::NoDocumentPath)?;

    // Validate every source before the first write so an invalid selection
    // never leaves a partial `assets/` folder behind.
    let mut names = Vec::with_capacity(sources.len());
    for source in sources {
        names.push(validate_source(source)?);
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
    let mut destinations = Vec::with_capacity(sources.len());
    let mut blocks = Vec::with_capacity(sources.len());
    for (source, name) in sources.iter().zip(names) {
        let already_inside = source
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .zip(assets_key.clone())
            .is_some_and(|(parent, assets)| parent == assets);
        let name = if already_inside {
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
        };

        let destination = encode_destination(&format!("{ASSETS_DIR}/{name}"));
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
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(extension))
        })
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

/// Percent-encode ASCII characters that are unsafe in a bare destination.
///
/// Non-ASCII file name text stays readable; `image_service::percent_decode`
/// turns the escapes back into the exact path bytes. `assets/` relative paths
/// never contain a URI scheme and are not absolute.
fn encode_destination(destination: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(destination.len());
    for ch in destination.chars() {
        if !ch.is_ascii() || ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~' | '/')
        {
            encoded.push(ch);
        } else {
            let byte = u8::try_from(ch).unwrap_or(b'?');
            encoded.push('%');
            encoded.push(HEX[usize::from(byte >> 4)] as char);
            encoded.push(HEX[usize::from(byte & 0x0f)] as char);
        }
    }
    encoded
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
            let encoded = encode_destination(&format!("assets/{name}"));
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
