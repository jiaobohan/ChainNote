//! W1 rich-text bridge: Markdown source -> Slint rows -> controller edits.
//!
//! The controller remains the single source of truth. This module only turns
//! the current document into row DTOs, maps pointer/caret/selection geometry,
//! and funnels every edit through `EditorController::replace_source_range` so
//! Wysiwyg and Source share one history and one save path.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use slint::{ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, Timer, VecModel};

use chainnote::app::editor_controller::{ViewMode, readonly_block_error};
use chainnote::app::file_service;
use chainnote::app::folder_tree;
use chainnote::app::i18n;
use chainnote::app::image_paste;
use chainnote::app::image_service;
use chainnote::app::link_service;
use chainnote::app::local_path;
use chainnote::app::node_title;
use chainnote::app::platform::clipboard as platform_clipboard;
use chainnote::app::platform::paths;
use chainnote::app::settings as app_settings;
use chainnote::core::analysis;
use chainnote::core::markdown::{self, LinkKind, LinkTarget};
use chainnote::core::syntax::{self, Language, SyntaxKind, SyntaxSegment, SyntaxState};
use chainnote::core::wysiwyg::{
    self, CaretMotion, FontMetrics, InlineStyle, LayoutEdit, Row as LayoutRow, RowKind,
    WysiwygLayout,
};

use crate::{
    AppWindow, DiagramLabel, DiagramPaletteFill, LinkHeadingEntry, RichInlineImage, RichRow,
    RichSpan, RichStrike, RichTableCell,
};

use super::{Shared, set_clipboard_text};

mod caret;
mod clipboard;
mod geometry;
mod images;
mod ime;
mod input;
mod keyboard;
mod link;
mod model;
mod pointer;
mod rebuild;
mod rows;
mod table;

pub(crate) use self::caret::*;
pub(crate) use self::clipboard::*;
pub(crate) use self::geometry::*;
pub(crate) use self::images::*;
pub(crate) use self::ime::*;
pub(crate) use self::input::*;
pub(crate) use self::keyboard::*;
pub(crate) use self::link::*;
pub(crate) use self::model::*;
pub(crate) use self::pointer::*;
pub(crate) use self::rebuild::*;
pub(crate) use self::rows::*;
pub(crate) use self::table::*;

/// Maximum number of decoded images kept by the row model.
pub(crate) const IMAGE_CACHE_ENTRIES: usize = 8;
/// Maximum decoded RGBA bytes kept by the row model image cache.
///
/// Counting encoded bytes let a small PNG with a 32 MP decoded surface sit in
/// the cache while eight entries could approach 1 GB. Count the decoded surface
/// instead; one maximum-size image is still allowed.
pub(crate) const IMAGE_CACHE_DECODED_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum caret prefix measured by the hidden Slint layout.
///
/// Measuring a very long single-line prefix on every keystroke would make the
/// hidden Text re-layout the whole line. Typical wrapped lines are far below
/// this; longer prefixes fall back to the row geometry until the unified
/// layout source (ADR-0008 §6) lands.
pub(crate) const MEASURE_PREFIX_MAX_BYTES: usize = 8 * 1024;
/// Fraction of the viewport above which the document receives the
/// scroll-past-end tail and becomes scrollable.
pub(crate) const TAIL_SCROLL_THRESHOLD_RATIO: f32 = 0.75;
/// Fraction of the viewport reserved below the last document line when the
/// document is tall enough to scroll.
///
/// Half a viewport is enough to bring the last line to the vertical centre.
pub(crate) const TAIL_VIEWPORT_RATIO: f32 = 0.5;
/// Upper bound for one tail padding; a lazily instantiated 1 px line at a
/// huge viewport must not inflate the model length without limit.
pub(crate) const TAIL_MAX_ROWS: usize = 512;
/// Number of trailing visual lines sampled for the tail row height.
pub(crate) const TAIL_LINE_SAMPLE: usize = 32;
/// One decoded image (or one typed load failure) for a row model.
#[derive(Clone)]
pub(crate) struct CachedImage {
    image: Option<slint::Image>,
    error: Option<String>,
    /// Decoded RGBA bytes (`width * height * 4`), or 0 for a failed load.
    bytes: u64,
    /// Local candidate path captured by the probe; `None` when the destination
    /// cannot name a local file (unsupported scheme, unsaved relative path...).
    resolved_path: Option<PathBuf>,
    /// Original source spelling used by the Windows drive-path fallback.
    raw_destination: Option<String>,
    /// Disk metadata snapshot observed when this cache entry was built.
    disk: file_service::DiskVersion,
}
impl CachedImage {
    fn failed(
        error: String,
        resolved_path: Option<PathBuf>,
        raw_destination: Option<String>,
        disk: file_service::DiskVersion,
    ) -> Self {
        Self {
            image: None,
            error: Some(error),
            bytes: 0,
            resolved_path,
            raw_destination,
            disk,
        }
    }

    /// Build one cache entry from the metadata probe and decoded pixels.
    fn from_probe(info: &wysiwyg::ImageInfo, probe: image_service::ImageProbe) -> Self {
        let resolved_path = probe.path;
        let raw_destination = info.raw_destination.clone();
        let disk = probe.disk;
        let resolved = match probe.result {
            Ok(resolved) => resolved,
            Err(error) => {
                return Self::failed(error.user_message(), resolved_path, raw_destination, disk);
            }
        };
        let bytes = match image_service::read_image_bytes(&resolved.path) {
            Ok(bytes) => bytes,
            Err(error) => {
                let entry_disk = match &error {
                    image_service::ImageError::Missing => file_service::DiskVersion::Missing,
                    image_service::ImageError::Io(_) => file_service::DiskVersion::Unknown,
                    _ => disk,
                };
                return Self::failed(
                    error.user_message(),
                    resolved_path,
                    raw_destination,
                    entry_disk,
                );
            }
        };
        // Decode from freshly read bytes instead of `load_from_path`: Slint
        // caches path-loaded images process-wide, so the path helper would
        // keep returning the old pixels after an external file change.
        let format = image_service::image_format_hint(&resolved.path);
        let image = match slint::Image::load_from_data(&bytes, format.as_deref()) {
            Ok(image) => image,
            Err(_) => {
                return Self::failed(
                    i18n::tr(
                        "Could not decode image (PNG, JPEG, GIF, WebP, BMP, ICO, and SVG are supported)",
                    )
                    .to_owned(),
                    resolved_path,
                    raw_destination,
                    disk,
                );
            }
        };
        let size = image.size();
        let pixels = u64::from(size.width) * u64::from(size.height);
        if pixels > image_service::MAX_IMAGE_PIXELS {
            return Self::failed(
                i18n::tr("Image pixel dimensions are too large; display was skipped").to_owned(),
                resolved_path,
                raw_destination,
                disk,
            );
        }
        Self {
            image: Some(image),
            error: None,
            bytes: pixels.saturating_mul(4),
            resolved_path,
            raw_destination,
            disk,
        }
    }
}
/// Document-scoped cache for standalone local images.
///
/// The cache is keyed by the literal Markdown destination. Switching tabs or
/// Save As changes the document path, which clears every entry so a thumbnail
/// from the previous document can never leak into the new one. Each entry also
/// keeps the probe path and metadata stamp so tab activation can invalidate
/// stale decoded pixels with metadata-only checks; a manual refresh forces a
/// fresh read even when the stamp is unchanged. The cache is a small
/// FIFO/LRU hybrid: the decoded-size budget avoids retaining many large
/// buffers, while the entry cap bounds small images.
#[derive(Default)]
pub(crate) struct ImageCache {
    document_path: Option<PathBuf>,
    entries: HashMap<String, CachedImage>,
    order: VecDeque<String>,
    decoded_bytes: u64,
}
impl ImageCache {
    /// Update the document context; a different file clears all decoded rows.
    fn set_document_path(&mut self, path: Option<&Path>) {
        if self.document_path.as_deref() == path {
            return;
        }
        self.document_path = path.map(Path::to_path_buf);
        self.clear();
    }

    /// Forget decoded images and cached failures.
    ///
    /// A pasted file can fulfill a destination that is currently cached as
    /// missing, so the paste path clears the cache instead of keeping the old
    /// placeholder.
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.decoded_bytes = 0;
    }

    fn remove_entry(&mut self, key: &str) {
        if let Some(entry) = self.entries.remove(key) {
            self.decoded_bytes = self.decoded_bytes.saturating_sub(entry.bytes);
            if let Some(position) = self.order.iter().position(|existing| existing == key) {
                self.order.remove(position);
            }
        }
    }

    /// Resolve and decode one image, or return the cached failure.
    fn get(&mut self, info: &wysiwyg::ImageInfo) -> CachedImage {
        if let Some(entry) = self.entries.get(&info.destination).cloned() {
            if let Some(position) = self.order.iter().position(|key| key == &info.destination) {
                self.order.remove(position);
                self.order.push_back(info.destination.clone());
            }
            return entry;
        }
        let entry = self.load(info);
        self.insert(info.destination.clone(), entry.clone());
        entry
    }

    fn load(&self, info: &wysiwyg::ImageInfo) -> CachedImage {
        let probe = image_service::probe_local_image_with_raw(
            self.document_path.as_deref(),
            &info.destination,
            info.raw_destination.as_deref(),
        );
        CachedImage::from_probe(info, probe)
    }

    /// Force one image row (and aliases resolving to the same local file) to
    /// reload immediately, returning the affected destinations and the failure
    /// message if the fresh load still cannot display an image.
    fn force_reload(&mut self, info: &wysiwyg::ImageInfo) -> (Vec<String>, Option<String>) {
        let probe = image_service::probe_local_image_with_raw(
            self.document_path.as_deref(),
            &info.destination,
            info.raw_destination.as_deref(),
        );
        let mut paths = Vec::new();
        if let Some(path) = self
            .entries
            .get(&info.destination)
            .and_then(|entry| entry.resolved_path.clone())
        {
            paths.push(path);
        }
        if let Some(path) = probe.path.clone()
            && !paths.contains(&path)
        {
            paths.push(path);
        }
        let mut keys: Vec<String> = self
            .entries
            .iter()
            .filter(|(key, entry)| {
                key.as_str() == info.destination
                    || entry
                        .resolved_path
                        .as_ref()
                        .is_some_and(|path| paths.contains(path))
            })
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        for key in &keys {
            self.remove_entry(key);
        }
        let entry = CachedImage::from_probe(info, probe);
        let error = entry.error.clone();
        self.insert(info.destination.clone(), entry);
        if !keys.iter().any(|key| key == &info.destination) {
            keys.push(info.destination.clone());
        }
        (keys, error)
    }

    /// Invalidate cached entries whose metadata changed since the last probe.
    ///
    /// This is metadata-only: changed entries are dropped so the row model
    /// reloads them lazily when next painted, while unchanged entries keep
    /// their decoded pixels. Unresolvable destinations are deterministic and
    /// stay cached; transient "unknown" metadata is retried on each activation.
    fn revalidate(&mut self) -> Vec<String> {
        let mut keys: Vec<String> = self.entries.keys().cloned().collect();
        keys.sort();
        let mut removed = Vec::new();
        for key in keys {
            let (resolved_path, raw_destination, disk) = match self.entries.get(&key) {
                Some(entry) => (
                    entry.resolved_path.clone(),
                    entry.raw_destination.clone(),
                    entry.disk,
                ),
                None => continue,
            };
            if resolved_path.is_none() {
                continue;
            }
            let probe = image_service::probe_local_image_with_raw(
                self.document_path.as_deref(),
                &key,
                raw_destination.as_deref(),
            );
            let changed = probe.path != resolved_path
                || probe.disk != disk
                || matches!(probe.disk, file_service::DiskVersion::Unknown)
                || matches!(disk, file_service::DiskVersion::Unknown);
            if changed {
                self.remove_entry(&key);
                removed.push(key);
            }
        }
        removed
    }

    fn insert(&mut self, key: String, entry: CachedImage) {
        self.remove_entry(&key);
        self.decoded_bytes = self.decoded_bytes.saturating_add(entry.bytes);
        self.entries.insert(key.clone(), entry);
        self.order.push_back(key);
        while self.entries.len() > IMAGE_CACHE_ENTRIES
            || self.decoded_bytes > IMAGE_CACHE_DECODED_BYTES
        {
            let Some(evicted) = self.order.pop_front() else {
                break;
            };
            if let Some(entry) = self.entries.remove(&evicted) {
                self.decoded_bytes = self.decoded_bytes.saturating_sub(entry.bytes);
            }
        }
    }
}
/// UI-only empty rows appended after the last document line.
///
/// These rows belong to the `ListView` model, never to `WysiwygLayout`:
/// byte offsets, caret mapping, selection, search and the outline must keep
/// using the document layout only. They exist so the viewport can scroll past
/// the last line and leave comfortable space below the caret. For a short
/// document they fill the remaining viewport height, which makes the blank
/// area below the text land on the end-of-document hit test without adding
/// any scroll range.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TailPadding {
    rows: usize,
    height: f32,
    font_size: f32,
}
/// Last highlighted Source row reused while Slint paints its wrapped lines.
///
/// The cache is single-row and ephemeral: it is never filled for off-screen
/// rows and is cleared on any text/layout/path change, so a document-wide
/// highlight cache is never built.
pub(crate) struct SourceSyntaxCache {
    row: usize,
    source_start: usize,
    text_len: usize,
    segments: Vec<SyntaxSegment>,
}
/// Row spacing of compact line-start state checkpoints for cross-line syntax.
///
/// Checkpoints only store the bounded state stack (not tokens or styles) and
/// are filled lazily as visible rows are requested. Sequential scrolling uses
/// the cursor state directly; jumps reuse the nearest checkpoint.
pub(crate) const SYNTAX_CHECKPOINT_STRIDE: usize = 64;
#[derive(Default)]
pub(crate) struct SourceSyntaxScan {
    language: Option<Language>,
    checkpoints: Vec<SyntaxState>,
    cursor_row: usize,
    cursor_state: SyntaxState,
}
impl SourceSyntaxScan {
    fn reset(&mut self) {
        self.language = None;
        self.checkpoints.clear();
        self.checkpoints.push(SyntaxState::default());
        self.cursor_row = 0;
        self.cursor_state = SyntaxState::default();
    }

    fn ensure_loaded(&mut self, language: Option<Language>) {
        if self.language != language || self.checkpoints.is_empty() {
            self.reset();
            self.language = language;
        }
    }

    /// Drop checkpoints whose start row is after an edited row. State at the
    /// start of the edited row only depends on earlier lines and stays valid.
    fn truncate_from(&mut self, row: usize) {
        if self.checkpoints.is_empty() {
            self.checkpoints.push(SyntaxState::default());
        }
        let keep = (row / SYNTAX_CHECKPOINT_STRIDE + 1)
            .min(self.checkpoints.len())
            .max(1);
        self.checkpoints.truncate(keep);
        if self.cursor_row > row {
            let checkpoint_row = (keep - 1) * SYNTAX_CHECKPOINT_STRIDE;
            self.cursor_row = checkpoint_row;
            if let Some(state) = self.checkpoints.get(keep - 1) {
                self.cursor_state = *state;
            } else {
                self.cursor_state = SyntaxState::default();
            }
        }
    }

    fn state_before_row(
        &mut self,
        layout: &WysiwygLayout,
        row: usize,
        document_language: Option<Language>,
    ) -> SyntaxState {
        self.ensure_loaded(document_language);
        if self.cursor_row == row {
            return self.cursor_state;
        }
        let last_checkpoint = self.checkpoints.len().saturating_sub(1);
        let checkpoint_index = (row / SYNTAX_CHECKPOINT_STRIDE).min(last_checkpoint);
        let mut scan_row = checkpoint_index * SYNTAX_CHECKPOINT_STRIDE;
        let mut state = self
            .checkpoints
            .get(checkpoint_index)
            .copied()
            .unwrap_or_default();
        while scan_row < row {
            if let Some(target) = syntax_row_for(layout, scan_row, document_language) {
                if target.first {
                    state = SyntaxState::default();
                }
                let row_view = layout.row(scan_row);
                let content = row_view
                    .text
                    .get(target.content_start..)
                    .unwrap_or_default();
                let _ = syntax::highlight_line_with_state(target.language, content, &mut state);
            }
            scan_row += 1;
            if scan_row.is_multiple_of(SYNTAX_CHECKPOINT_STRIDE) {
                let index = scan_row / SYNTAX_CHECKPOINT_STRIDE;
                if index == self.checkpoints.len() {
                    self.checkpoints.push(state);
                } else if index < self.checkpoints.len() {
                    self.checkpoints[index] = state;
                }
            }
        }
        self.cursor_row = row;
        self.cursor_state = state;
        state
    }

    fn record_row(&mut self, row: usize, state_after: SyntaxState) {
        let next_row = row + 1;
        self.cursor_row = next_row;
        self.cursor_state = state_after;
        if next_row.is_multiple_of(SYNTAX_CHECKPOINT_STRIDE) {
            let index = next_row / SYNTAX_CHECKPOINT_STRIDE;
            if index == self.checkpoints.len() {
                self.checkpoints.push(state_after);
            } else if index < self.checkpoints.len() {
                self.checkpoints[index] = state_after;
            }
        }
    }
}
/// Highlight target for one row.
#[derive(Clone, Copy)]
pub(crate) struct SyntaxRow {
    language: Language,
    /// Whether this row opens a new fenced code block (reset cross-line state).
    first: bool,
    /// Row-local byte offset where highlighted content starts.
    content_start: usize,
}
/// Layout/selection/caret shared with the lazy Slint row model.
pub(crate) struct RowModelData {
    layout: Option<Rc<WysiwygLayout>>,
    selection: Range<usize>,
    caret: (usize, usize),
    /// Document selection currently replaced by an IME composition. Its text
    /// is hidden from the rendered spans so the preedit appears in its place.
    ime_selection: Option<Range<usize>>,
    /// Active inline IME composition range in the preview layout. The text is
    /// already part of `spans`; the UI paints only its background segments.
    preedit: Option<Range<usize>>,
    images: ImageCache,
    /// Highlight language derived from the current document path.
    language: Option<Language>,
    /// Whether Source-mode code highlighting is enabled in the settings.
    syntax_highlighting: bool,
    /// Configured spaces per Tab indent level (2 or 4).
    indent_width: u8,
    syntax_cache: Option<SourceSyntaxCache>,
    syntax_scan: SourceSyntaxScan,
    /// Scroll-past-end rows, appended after every real visual line.
    tail: TailPadding,
}
impl Default for RowModelData {
    fn default() -> Self {
        Self {
            layout: None,
            selection: 0..0,
            caret: (0, 0),
            ime_selection: None,
            preedit: None,
            images: ImageCache::default(),
            language: None,
            syntax_highlighting: true,
            indent_width: app_settings::DEFAULT_INDENT_WIDTH,
            syntax_cache: None,
            syntax_scan: SourceSyntaxScan::default(),
            tail: TailPadding::default(),
        }
    }
}
/// Lazy `Model` for Wysiwyg rows.
///
/// A 10 MB document can contain 500k+ rows. Materializing every `RichRow`
/// (with three nested span models) would dominate the memory budget, so the
/// model builds a row only when Slint's `ListView` asks for it. Changes notify
/// just the affected rows.
pub(crate) struct WysiwygRowsModel {
    data: Rc<RefCell<RowModelData>>,
    notify: ModelNotify,
    #[cfg(test)]
    resets: std::cell::Cell<usize>,
    #[cfg(test)]
    added: std::cell::Cell<usize>,
    #[cfg(test)]
    removed: std::cell::Cell<usize>,
    #[cfg(test)]
    changed: std::cell::Cell<usize>,
}
/// Top-of-viewport anchor captured before a rebuild.
///
/// A rebuild resets the Slint row model and `sync_caret` may scroll the caret
/// back into view; restoring the source position at the old viewport top keeps
/// a mouse-wheel/session scroll position stable across width changes and mode
/// switches. The anchor stores an absolute source offset rather than a row
/// index because Source and Wysiwyg give the same line different heights (and
/// an edit above the viewport can shift row indices).
#[derive(Clone, Copy)]
pub(crate) struct ScrollAnchor {
    pub(crate) source: usize,
    pub(crate) within: f32,
}
/// How a rebuild should treat the current viewport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RebuildScroll {
    /// New document/tab: start at the top.
    Reset,
    /// Same layout kind: keep the current top pixel while rows move slightly.
    KeepPixel,
    /// Keep the source position at the viewport top.
    KeepSource,
    /// Keep the source position after translating it through one edit.
    ///
    /// A rebuild happens after the controller already changed the document, so
    /// the outgoing layout's absolute source offset no longer describes the
    /// same line when bytes before the viewport were deleted or inserted. The
    /// recorded range/replacement length maps the old anchor into the new
    /// document before resolving the target.
    KeepSourceEdited {
        range: Range<usize>,
        replacement_len: usize,
    },
}
/// Slint-side state for the rich editor.
pub(crate) struct WysiwygState {
    pub(crate) layout: Option<Rc<WysiwygLayout>>,
    pub(crate) rows_model: Rc<WysiwygRowsModel>,
    /// Selection temporarily replaced by the active IME composition. The
    /// document itself only changes on commit, so cancelling restores it.
    ime: Option<ImeReplacement>,
    /// Whether the hidden input currently reports preedit text.
    preedit_active: bool,
    /// Collapsed composition temporarily inserted into the layout for inline
    /// reflow. The document/controller never changes until commit.
    preedit_preview: Option<PreeditPreview>,
    /// Hit-tested target captured when the row context menu opens. Menu
    /// commands use this offset instead of the caret so right-clicking inside
    /// a selection still acts on the clicked link/table cell/task row.
    context: Option<ContextMenuTarget>,
    /// A row press/move changed the caret or selection and still owes the
    /// release a deferred marker wrap and caret scroll. Cleared by the release
    /// (or by a press that never starts a text gesture, such as a task toggle).
    pointer_selection_active: bool,
    /// Whether the pointer actually dragged to a new cursor/selection. A
    /// simple click keeps the viewport under the click instead of scrolling
    /// the caret (which jumps across tall image rows because caret geometry
    /// uses the virtual average-height scroll space).
    pointer_selection_moved: bool,
    /// Pixel scroll offset to re-apply after a pointer click's active-row wrap
    /// below the viewport has settled the ListView content height.
    pending_click_scroll: Option<(f32, u64)>,
    /// User's expand/collapse choice for the leading front-matter card.
    ///
    /// `false` means "collapse long metadata", the default for every document;
    /// short blocks ignore it. Reset when the document/tab identity changes.
    metadata_expanded: bool,
    /// Document serial that owns `metadata_expanded`.
    metadata_serial: Option<u64>,
    /// Active inline link/image destination completion while typing
    /// `[text](...)` or `![alt](...)`. `replace` is the destination token;
    /// `headings` is the current document snapshot captured when the
    /// completion session starts.
    inline_link: Option<InlineLinkCompletion>,
}
#[derive(Clone, Debug)]
pub(crate) enum InlineLinkCompletion {
    Headings {
        replace: Range<usize>,
        /// `None` for the current document, otherwise the resolved target file.
        target: Option<PathBuf>,
        headings: Vec<analysis::HeadingAnchor>,
        choices: Vec<LinkHeadingEntry>,
    },
    Files {
        replace: Range<usize>,
        candidates: Vec<FileCandidate>,
        choices: Vec<LinkHeadingEntry>,
    },
}
impl InlineLinkCompletion {
    fn replace(&self) -> Range<usize> {
        match self {
            Self::Headings { replace, .. } | Self::Files { replace, .. } => replace.clone(),
        }
    }

    fn choices(&self) -> &[LinkHeadingEntry] {
        match self {
            Self::Headings { choices, .. } | Self::Files { choices, .. } => choices,
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct FileCandidate {
    path: PathBuf,
    entry: LinkHeadingEntry,
    /// Lowercase title + relative path for normal filtering.
    haystack: String,
    /// Lowercase absolute path, used only when the query itself is absolute.
    absolute: String,
}
pub(crate) const MAX_LINK_FILE_CANDIDATES: usize = 2_000;
pub(crate) const MAX_LINK_FILE_SUGGESTIONS: usize = 200;
pub(crate) struct ImeReplacement {
    /// Document selection the composition started over.
    selection: Range<usize>,
    /// Caret/anchor to restore when the composition is cancelled.
    restore: (usize, usize),
}
/// Temporary inline IME composition installed in the layout.
///
/// The preview text is inserted into `state.layout` so wrapping, visual lines
/// and following rows behave exactly as if the composition were document text.
/// The controller document is untouched. The hidden input must keep showing
/// the original visual line, so its text/cursor/IME metrics are captured here
/// and reused by [`sync_caret`] while the preview is active.
pub(crate) struct PreeditPreview {
    text: String,
    /// Document range this preview replaced with `text`. It is empty for a
    /// collapsed composition and the original selection for a selection
    /// replacement.
    replaced: Range<usize>,
    /// Original document text of `replaced`; re-inserted when the preview is
    /// removed so the real selection layout comes back before commit/cancel.
    replaced_text: String,
    /// Caret/anchor to restore when a selection replacement ends. Collapsed
    /// compositions keep the controller caret unchanged.
    restore: Option<(usize, usize)>,
    /// Document offset where the composition starts.
    start: usize,
    hidden_line_text: String,
    hidden_line_start: usize,
    hidden_line_cursor: usize,
    hidden_line_anchor: usize,
    hidden_offset: f32,
    hidden_width: f32,
    hidden_height: f32,
    hidden_font_size: f32,
}
#[derive(Clone, Debug)]
pub(crate) struct ContextMenuTarget {
    offset: usize,
    visual: usize,
    link: Option<LinkTarget>,
    /// Standalone local image metadata when the context row is an image row.
    image: Option<wysiwyg::ImageInfo>,
    /// `Some(checked)` only on the first visual line of a task row.
    task: Option<bool>,
    table: Option<TableMenuTarget>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct TableMenuTarget {
    /// Column under the pointer; used by "insert column to the right".
    column: usize,
    row_deletable: bool,
    column_deletable: bool,
}
impl WysiwygState {
    /// Whether an input method composition is currently active.
    pub(crate) fn preedit_active(&self) -> bool {
        self.preedit_active
    }

    pub(crate) fn pointer_selection_active(&self) -> bool {
        self.pointer_selection_active
    }

    pub(crate) fn new() -> Self {
        let data = Rc::new(RefCell::new(RowModelData::default()));
        Self {
            layout: None,
            rows_model: Rc::new(WysiwygRowsModel::new(data)),
            ime: None,
            preedit_active: false,
            preedit_preview: None,
            context: None,
            pointer_selection_active: false,
            pointer_selection_moved: false,
            pending_click_scroll: None,
            metadata_expanded: false,
            metadata_serial: None,
            inline_link: None,
        }
    }
}
#[cfg(test)]
mod diagram_row_tests;
#[cfg(test)]
mod image_insert_tests;
#[cfg(test)]
mod tests;
