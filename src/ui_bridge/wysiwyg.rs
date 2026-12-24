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

/// Maximum number of decoded images kept by the row model.
const IMAGE_CACHE_ENTRIES: usize = 8;
/// Maximum decoded RGBA bytes kept by the row model image cache.
///
/// Counting encoded bytes let a small PNG with a 32 MP decoded surface sit in
/// the cache while eight entries could approach 1 GB. Count the decoded surface
/// instead; one maximum-size image is still allowed.
const IMAGE_CACHE_DECODED_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum caret prefix measured by the hidden Slint layout.
///
/// Measuring a very long single-line prefix on every keystroke would make the
/// hidden Text re-layout the whole line. Typical wrapped lines are far below
/// this; longer prefixes fall back to the row geometry until the unified
/// layout source (ADR-0008 §6) lands.
const MEASURE_PREFIX_MAX_BYTES: usize = 8 * 1024;
/// Fraction of the viewport reserved below the last document line when the
/// document is taller than the viewport.
///
/// Half a viewport is enough to bring the last line to the vertical centre.
const TAIL_VIEWPORT_RATIO: f32 = 0.5;
/// Upper bound for one tail padding; a lazily instantiated 1 px line at a
/// huge viewport must not inflate the model length without limit.
const TAIL_MAX_ROWS: usize = 512;
/// Number of trailing visual lines sampled for the tail row height.
const TAIL_LINE_SAMPLE: usize = 32;

/// One decoded image (or one typed load failure) for a row model.
#[derive(Clone)]
struct CachedImage {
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
struct ImageCache {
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
struct TailPadding {
    rows: usize,
    height: f32,
    font_size: f32,
}

/// Size the tail padding from the real document height and the viewport.
///
/// Short documents that already fit stay non-scrollable: their fill rows sum
/// exactly to the remaining viewport height so the virtual page ends at the
/// bottom edge. Content taller than the viewport receives a half-viewport
/// scroll-past-end tail. The row height comes from the trailing text lines so
/// the appended rows blend into the local average height used by the
/// `ListView` anchor.
fn tail_padding_for_viewport(
    content_height: f32,
    viewport_height: f32,
    line_height: f32,
    font_size: f32,
) -> TailPadding {
    if !content_height.is_finite()
        || !viewport_height.is_finite()
        || !line_height.is_finite()
        || viewport_height <= 1.0
    {
        return TailPadding::default();
    }
    let line_height = line_height.max(1.0);
    let font_size = if font_size.is_finite() {
        font_size.max(1.0)
    } else {
        1.0
    };
    if content_height <= viewport_height + 0.5 {
        let remaining = viewport_height - content_height;
        if remaining <= 0.5 {
            return TailPadding::default();
        }
        // Fill the empty area below a short document so clicking it reaches
        // the same end-of-document mapping as a click in the long-document
        // tail. Splitting the remainder across near-line-height rows keeps the
        // ListView's cached average row height close to the real text pitch.
        let rows = ((remaining / line_height).ceil() as usize).clamp(1, TAIL_MAX_ROWS);
        return TailPadding {
            rows,
            height: remaining / rows as f32,
            font_size,
        };
    }
    let rows = ((viewport_height * TAIL_VIEWPORT_RATIO / line_height).ceil() as usize)
        .clamp(1, TAIL_MAX_ROWS);
    TailPadding {
        rows,
        height: line_height,
        font_size,
    }
}

/// Typical text line height near the end of the document.
///
/// Sampling the trailing rows avoids using one tall image/table row as the
/// height of every blank padding row, which would overstate the tail.
fn typical_line_height(layout: &WysiwygLayout) -> f32 {
    let mut total = 0.0;
    let mut lines = 0usize;
    for row in layout.rows.iter().rev() {
        let count = row.line_count().max(1);
        total += row.line_height * count as f32;
        lines += count;
        if lines >= TAIL_LINE_SAMPLE {
            break;
        }
    }
    if lines == 0 {
        0.0
    } else {
        (total / lines as f32).max(1.0)
    }
}

fn tail_padding_for(ui: &AppWindow, layout: &WysiwygLayout) -> TailPadding {
    let font_size = layout.rows.last().map_or(0.0, |row| row.font_size);
    tail_padding_for_viewport(
        layout.total_height,
        ui.get_editor_visible_height(),
        typical_line_height(layout),
        font_size,
    )
}

fn tail_row(index: usize, padding: TailPadding) -> RichRow {
    RichRow {
        height: padding.height,
        font_size: padding.font_size,
        // Negative source offsets mark UI-only rows; real document rows
        // always start at a non-negative byte offset.
        source_start: -1 - index as i32,
        ..Default::default()
    }
}

/// Last highlighted Source row reused while Slint paints its wrapped lines.
///
/// The cache is single-row and ephemeral: it is never filled for off-screen
/// rows and is cleared on any text/layout/path change, so a document-wide
/// highlight cache is never built.
struct SourceSyntaxCache {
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
const SYNTAX_CHECKPOINT_STRIDE: usize = 64;

#[derive(Default)]
struct SourceSyntaxScan {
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
struct SyntaxRow {
    language: Language,
    /// Whether this row opens a new fenced code block (reset cross-line state).
    first: bool,
    /// Row-local byte offset where highlighted content starts.
    content_start: usize,
}

/// Resolve the syntax target for one row.
///
/// Plain Source rows use the document path language; Wysiwyg fenced code rows
/// use the fence language carried by the layout row. Markdown prose, fence
/// delimiter rows, indented code and unknown fence tags return `None`.
fn syntax_row_for(
    layout: &WysiwygLayout,
    row: usize,
    document_language: Option<Language>,
) -> Option<SyntaxRow> {
    let row_view = layout.row(row);
    if row_view.plain {
        return Some(SyntaxRow {
            language: document_language?,
            first: false,
            content_start: 0,
        });
    }
    let (language, first) = row_view.code_highlight()?;
    let content_start = row_view
        .code_content_start()
        .min(row_view.text.len())
        .min(row_view.source_end() - row_view.source_start());
    if !row_view.text.is_char_boundary(content_start) {
        return None;
    }
    Some(SyntaxRow {
        language,
        first,
        content_start,
    })
}

/// Ensure the single-row syntax cache holds the segments for one highlighted
/// row. Both the rendered row DTOs and caret-prefix measurement call this
/// helper so painted spans and measured prefix spans split at the same syntax
/// boundaries. Returns whether the cache holds segments for this row.
fn ensure_source_syntax(
    layout: &WysiwygLayout,
    row: usize,
    syntax_highlighting: bool,
    language: Option<Language>,
    syntax_cache: &mut Option<SourceSyntaxCache>,
    syntax_scan: &mut SourceSyntaxScan,
) -> bool {
    if !syntax_highlighting {
        *syntax_cache = None;
        return false;
    }
    let Some(target) = syntax_row_for(layout, row, language) else {
        *syntax_cache = None;
        return false;
    };
    let row_view = layout.row(row);
    let source_start = row_view.source_start();
    let text_len = row_view.text.len();
    let stale = syntax_cache.as_ref().is_none_or(|cache| {
        cache.row != row || cache.source_start != source_start || cache.text_len != text_len
    });
    if stale {
        let mut state = syntax_scan.state_before_row(layout, row, language);
        if target.first {
            state = SyntaxState::default();
        }
        let content = row_view
            .text
            .get(target.content_start..)
            .unwrap_or_default();
        let mut segments = syntax::highlight_line_with_state(target.language, content, &mut state);
        if target.content_start > 0 {
            for segment in &mut segments {
                segment.range.start += target.content_start;
                segment.range.end += target.content_start;
            }
        }
        syntax_scan.record_row(row, state);
        *syntax_cache = Some(SourceSyntaxCache {
            row,
            source_start,
            text_len,
            segments,
        });
    }
    true
}

/// Layout/selection/caret shared with the lazy Slint row model.
struct RowModelData {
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

impl WysiwygRowsModel {
    fn new(data: Rc<RefCell<RowModelData>>) -> Self {
        Self {
            data,
            notify: ModelNotify::default(),
            #[cfg(test)]
            resets: std::cell::Cell::new(0),
            #[cfg(test)]
            added: std::cell::Cell::new(0),
            #[cfg(test)]
            removed: std::cell::Cell::new(0),
            #[cfg(test)]
            changed: std::cell::Cell::new(0),
        }
    }

    /// Height of the complete row model, including the UI-only tail rows.
    ///
    /// `ListView` derives its `content-height` from the rows it currently has
    /// instantiated, so that estimate changes while scrolling across
    /// variable-height headings, images and the shorter tail rows. The overlay
    /// scrollbar sizes its thumb from this stable total instead.
    fn total_height(&self) -> f32 {
        let data = self.data.borrow();
        let Some(layout) = data.layout.as_ref() else {
            return 0.0;
        };
        layout.total_height + data.tail.rows as f32 * data.tail.height
    }

    /// Install the tail geometry before the next full model reset.
    ///
    /// `reset()` already notifies every row, so the caller must not send
    /// separate `row_added`/`row_removed` notifications for this change.
    fn set_tail_padding_silent(&self, padding: TailPadding) {
        self.data.borrow_mut().tail = padding;
    }

    /// Update the tail geometry in place and notify only the affected rows.
    ///
    /// Used when the viewport height changes without a document rebuild. The
    /// real rows keep their indices; the padding is always the final range of
    /// the model, so added/removed notifications can be sent at the current
    /// visual-line boundary.
    fn set_tail_padding(&self, padding: TailPadding) {
        let (real, old) = {
            let data = self.data.borrow();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            (layout.visual_line_count(), data.tail)
        };
        if old == padding {
            return;
        }
        self.data.borrow_mut().tail = padding;
        let height_changed = (old.height - padding.height).abs() > 0.01;
        let overlap = old.rows.min(padding.rows);
        if padding.rows > old.rows {
            #[cfg(test)]
            self.added.set(self.added.get() + padding.rows - old.rows);
            self.notify
                .row_added(real + old.rows, padding.rows - old.rows);
        } else if padding.rows < old.rows {
            #[cfg(test)]
            self.removed
                .set(self.removed.get() + old.rows - padding.rows);
            self.notify
                .row_removed(real + padding.rows, old.rows - padding.rows);
        }
        if height_changed {
            for index in real..real + overlap {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(index);
            }
        }
    }

    /// Syntax segments for one Source row, using the same cache/state scan as
    /// the rendered row DTO. Used by caret measurement so the hidden text
    /// layout mirrors the painted syntax-split spans.
    fn syntax_segments_for_row(&self, layout: &WysiwygLayout, row: usize) -> Vec<SyntaxSegment> {
        let mut data = self.data.borrow_mut();
        let RowModelData {
            language,
            syntax_highlighting,
            syntax_cache,
            syntax_scan,
            ..
        } = &mut *data;
        let highlighted = ensure_source_syntax(
            layout,
            row,
            *syntax_highlighting,
            *language,
            syntax_cache,
            syntax_scan,
        );
        if highlighted {
            syntax_cache
                .as_ref()
                .map_or_else(Vec::new, |cache| cache.segments.clone())
        } else {
            Vec::new()
        }
    }

    /// Update the Source-mode syntax highlighting switch without rebuilding
    /// the layout; callers reset or repaint after changing it.
    pub(crate) fn set_syntax_highlighting(&self, enabled: bool) {
        let mut data = self.data.borrow_mut();
        if data.syntax_highlighting == enabled {
            return;
        }
        data.syntax_highlighting = enabled;
        data.syntax_cache = None;
        data.syntax_scan.reset();
    }

    /// Update the indent unit used for ordinary text guides and Tab edits.
    pub(crate) fn set_indent_width(&self, width: u8) {
        let width = if matches!(width, 2 | 4) {
            width
        } else {
            app_settings::DEFAULT_INDENT_WIDTH
        };
        self.data.borrow_mut().indent_width = width;
    }

    /// Install the document context used to resolve relative image paths and
    /// syntax highlighting languages.
    ///
    /// Changing the path clears decoded images and the highlight language so
    /// switching tabs, Save As or rename cannot reuse the previous document's
    /// thumbnail or highlighting.
    fn set_document_path(&self, path: Option<&Path>) {
        let mut data = self.data.borrow_mut();
        data.images.set_document_path(path);
        data.language = syntax::language_for_path(path);
        data.syntax_cache = None;
        data.syntax_scan.reset();
    }

    /// Drop decoded images/failures after the paste copied new files.
    fn clear_images(&self) {
        self.data.borrow_mut().images.clear();
    }

    /// Update the document context and revalidate cached image metadata.
    ///
    /// Activation does not decode anything here: changed entries are removed
    /// and reload lazily when the next layout paints their rows. The caller
    /// resets the model afterwards, so no per-row notification is needed.
    fn revalidate_images_for_document(&self, path: Option<&Path>) -> Vec<String> {
        let mut data = self.data.borrow_mut();
        data.images.set_document_path(path);
        data.language = syntax::language_for_path(path);
        data.syntax_cache = None;
        data.syntax_scan.reset();
        data.images.revalidate()
    }

    /// Force reload one image and notify the rows showing its destination.
    fn refresh_image(&self, info: &wysiwyg::ImageInfo) -> Option<String> {
        let (destinations, error) = {
            let mut data = self.data.borrow_mut();
            data.images.force_reload(info)
        };
        self.notify_image_destinations(&destinations);
        error
    }

    /// Notify only the visual lines of rows whose image destination changed.
    fn notify_image_destinations(&self, destinations: &[String]) {
        if destinations.is_empty() {
            return;
        }
        let targets: HashSet<&str> = destinations.iter().map(String::as_str).collect();
        let mut rows = Vec::new();
        {
            let data = self.data.borrow();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            for row in &layout.rows {
                let standalone = row
                    .image
                    .as_ref()
                    .is_some_and(|image| targets.contains(image.destination.as_str()));
                let inline = row.spans.iter().any(|span| {
                    span.image
                        .as_ref()
                        .is_some_and(|image| targets.contains(image.destination.as_str()))
                });
                if standalone || inline {
                    rows.extend(row.visual_start()..row.visual_start() + row.line_count());
                }
            }
        }
        rows.sort_unstable();
        rows.dedup();
        for row in rows {
            #[cfg(test)]
            self.changed.set(self.changed.get() + 1);
            self.notify.row_changed(row);
        }
    }

    fn reset(&self, layout: Rc<WysiwygLayout>, selection: Range<usize>, caret: (usize, usize)) {
        {
            let mut data = self.data.borrow_mut();
            data.layout = Some(layout);
            data.selection = selection;
            data.caret = caret;
            // A rebuild re-derives every row, so a pending IME replacement can
            // no longer match the new layout; the bridge clears its mirror too.
            data.ime_selection = None;
            data.preedit = None;
            data.syntax_cache = None;
            data.syntax_scan.reset();
        }
        #[cfg(test)]
        self.resets.set(self.resets.get() + 1);
        self.notify.reset();
    }

    /// Test-only reset counter used by viewport regression tests.
    #[cfg(test)]
    pub(crate) fn reset_count(&self) -> usize {
        self.resets.get()
    }

    /// Hide `selection` behind the active IME composition.
    ///
    /// Only rows covered by the previous/new range need repainting; the
    /// preedit itself is drawn by the view on the caret row.
    fn set_ime_selection(&self, selection: Option<Range<usize>>) {
        let mut changed = Vec::new();
        let row_count = {
            let mut data = self.data.borrow_mut();
            if data.ime_selection == selection {
                return;
            }
            let old = data.ime_selection.take();
            data.ime_selection = selection.clone();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            for range in [old, selection].into_iter().flatten() {
                if let Some(rows) = layout.selection_visual_range(&range) {
                    changed.extend(*rows.start()..=*rows.end());
                }
            }
            layout.visual_line_count()
        };
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Mark the inline composition range so every visual line it touches can
    /// paint its background. The range is in the preview layout's source
    /// coordinates; `None` clears it.
    fn set_preedit(&self, preedit: Option<Range<usize>>) {
        let mut changed = Vec::new();
        let row_count = {
            let mut data = self.data.borrow_mut();
            if data.preedit == preedit {
                return;
            }
            let old = data.preedit.take();
            data.preedit = preedit.clone();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            for range in [old, preedit].into_iter().flatten() {
                if let Some(rows) = layout.selection_visual_range(&range) {
                    changed.extend(*rows.start()..=*rows.end());
                }
            }
            layout.visual_line_count()
        };
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Drop the model's layout reference so the shared `Rc` can be mutated in
    /// place for a resize rewrap. The caller must reset the model synchronously
    /// before the next UI pass.
    fn detach_layout(&self) {
        let mut data = self.data.borrow_mut();
        data.layout = None;
        data.syntax_cache = None;
    }

    /// Install a layout whose text may have changed; drop highlight state.
    #[cfg(test)]
    fn update_layout(&self, layout: Rc<WysiwygLayout>) {
        let mut data = self.data.borrow_mut();
        data.layout = Some(layout);
        data.syntax_cache = None;
        data.syntax_scan.reset();
    }

    /// Install a layout changed only by wrapping/marker visibility; row text
    /// and cross-line highlighter states stay valid.
    fn update_layout_keep_syntax(&self, layout: Rc<WysiwygLayout>) {
        let mut data = self.data.borrow_mut();
        data.layout = Some(layout);
    }

    /// Install a layout after one local edit and invalidate only checkpoints
    /// at or after the edited source row.
    fn update_layout_after_edit(&self, layout: Rc<WysiwygLayout>, edited_row: usize) {
        let mut data = self.data.borrow_mut();
        data.layout = Some(layout);
        data.syntax_cache = None;
        data.syntax_scan.truncate_from(edited_row);
    }

    /// Notify only the rows affected by an in-place local edit.
    ///
    /// The layout must already be installed in the model. Structural
    /// notifications happen first so Slint's repeater sees the new visual-line
    /// count before individual rows are refreshed.
    fn notify_local_edit(
        &self,
        edit: LayoutEdit,
        old_selection_rows: &[usize],
        old_caret_row: Option<usize>,
        selection: Range<usize>,
        caret: (usize, usize),
    ) {
        let edited_row = edit.row;
        {
            let mut data = self.data.borrow_mut();
            data.selection = selection.clone();
            data.caret = caret;
            data.syntax_cache = None;
            data.syntax_scan.truncate_from(edited_row);
        }

        let table_rows = edit.table_rows.clone();
        let inserted_visual = edit.inserted_visual;
        if let Some((index, second_count)) = inserted_visual {
            // A newline split replaces the old row's visual range with two
            // wrapped halves. The first half may wrap differently from the old
            // row, so adjust that range before inserting the second half.
            let first_count = index.saturating_sub(edit.visual);
            if edit.old_visual_count > first_count {
                let removed = edit.old_visual_count - first_count;
                #[cfg(test)]
                self.removed.set(self.removed.get() + removed);
                self.notify.row_removed(index, removed);
            } else if edit.old_visual_count < first_count {
                let added = first_count - edit.old_visual_count;
                #[cfg(test)]
                self.added.set(self.added.get() + added);
                self.notify
                    .row_added(edit.visual + edit.old_visual_count, added);
            }
            #[cfg(test)]
            self.added.set(self.added.get() + second_count);
            self.notify.row_added(index, second_count);
        } else if edit.new_visual_count > edit.old_visual_count {
            #[cfg(test)]
            self.added
                .set(self.added.get() + edit.new_visual_count - edit.old_visual_count);
            self.notify.row_added(
                edit.visual + edit.old_visual_count,
                edit.new_visual_count - edit.old_visual_count,
            );
        } else if edit.new_visual_count < edit.old_visual_count {
            #[cfg(test)]
            self.removed
                .set(self.removed.get() + edit.old_visual_count - edit.new_visual_count);
            self.notify.row_removed(
                edit.visual + edit.new_visual_count,
                edit.old_visual_count - edit.new_visual_count,
            );
        }

        let row_count = self.row_count();
        let visual_delta = edit.new_visual_count as isize - edit.old_visual_count as isize;
        let map_old_row = |old: usize| -> Option<usize> {
            if old < edit.visual {
                Some(old)
            } else if old < edit.visual + edit.old_visual_count {
                None
            } else {
                let mapped = old as isize + visual_delta;
                (mapped >= 0).then_some(mapped as usize)
            }
        };

        let mut changed: Vec<usize> = (edit.visual..edit.visual + edit.new_visual_count).collect();
        changed.extend(
            old_selection_rows
                .iter()
                .filter_map(|row| map_old_row(*row)),
        );
        changed.extend(old_caret_row.and_then(map_old_row));
        {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                if let Some(rows) = layout.selection_visual_range(&selection) {
                    changed.extend(*rows.start()..=*rows.end());
                }
                if let Some(info) = layout.rows.get(caret.0) {
                    changed.push(info.visual_start() + info.line_for_local(caret.1));
                }
            }
        }
        if let Some(rows) = table_rows {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                for index in rows {
                    if let Some(info) = layout.rows.get(index) {
                        changed.push(info.visual_start());
                    }
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Install an active-row wrap change without resetting the whole model.
    ///
    /// Moving the caret into or out of a link, footnote definition or other
    /// Markdown construct can change the visual line count of at most the old
    /// and new active source rows. Emitting row insert/remove notifications
    /// instead of `notify.reset()` lets `ListView` adjust its visible offset in
    /// place and recompute its average-height anchor once, so a plain click
    /// cannot leave a stale average-space scroll target behind.
    ///
    /// `affected` carries `(source_row, old_line_count)` from the outgoing
    /// layout, sorted by row order. The new layout must already be installed by
    /// this method.
    fn notify_active_wrap_change(
        &self,
        layout: Rc<WysiwygLayout>,
        selection: Range<usize>,
        caret: (usize, usize),
        affected: &[(usize, usize)],
        tail_padding: TailPadding,
    ) {
        {
            let mut data = self.data.borrow_mut();
            data.layout = Some(layout.clone());
            data.selection = selection;
            data.caret = caret;
        }

        let mut changed_lines = Vec::new();
        for &(source_row, old_count) in affected {
            let Some(info) = layout.rows.get(source_row) else {
                continue;
            };
            let new_start = info.visual_start();
            let new_count = info.line_count();
            if new_count > old_count {
                let added = new_count - old_count;
                #[cfg(test)]
                self.added.set(self.added.get() + added);
                self.notify.row_added(new_start + old_count, added);
            } else if new_count < old_count {
                let removed = old_count - new_count;
                #[cfg(test)]
                self.removed.set(self.removed.get() + removed);
                self.notify.row_removed(new_start + new_count, removed);
            }
            changed_lines.extend(new_start..new_start + new_count);
        }
        // The tail rows follow the (possibly changed) real visual-line count.
        // Their old rows already shifted with the structural notifications
        // above, so `set_tail_padding` can diff them at the new boundary.
        self.set_tail_padding(tail_padding);
        changed_lines.sort_unstable();
        changed_lines.dedup();
        let row_count = self.row_count();
        for row in changed_lines {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Update selection/caret and notify the rows whose geometry changed.
    fn update(&self, selection: Range<usize>, caret: (usize, usize), extra_rows: &[usize]) {
        let (old_selection, old_caret, row_count) = {
            let mut data = self.data.borrow_mut();
            let old = (data.selection.clone(), data.caret);
            data.selection = selection.clone();
            data.caret = caret;
            let row_count = data
                .layout
                .as_ref()
                .map_or(0, |layout| layout.visual_line_count());
            (old.0, old.1, row_count)
        };

        let mut changed = Vec::new();
        {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                for (row, local) in [old_caret, caret] {
                    if let Some(info) = layout.rows.get(row) {
                        changed.push(info.visual_start() + info.line_for_local(local));
                    }
                }
                // Clicking any wrapped line activates the whole list item, so
                // entering or leaving a prefixed source row restyles all its
                // visual lines. Notify them together so the item indents as a
                // block and the previous active item cannot keep a stale
                // indent.
                if old_caret.0 != caret.0 {
                    for row in [old_caret.0, caret.0] {
                        if let Some(info) = layout.rows.get(row)
                            && info.has_inline_block_prefix()
                        {
                            changed.extend(
                                info.visual_start()..info.visual_start() + info.line_count(),
                            );
                        }
                    }
                }
                if old_selection != selection {
                    if let Some(lines) = layout.selection_visual_range(&old_selection) {
                        changed.extend(lines);
                    }
                    if let Some(lines) = layout.selection_visual_range(&selection) {
                        changed.extend(lines);
                    }
                }
            }
        }
        changed.extend_from_slice(extra_rows);
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }
}

impl Model for WysiwygRowsModel {
    type Data = RichRow;

    fn row_count(&self) -> usize {
        let data = self.data.borrow();
        let Some(layout) = data.layout.as_ref() else {
            return 0;
        };
        layout.visual_line_count() + data.tail.rows
    }

    fn row_data(&self, visual: usize) -> Option<Self::Data> {
        let mut data = self.data.borrow_mut();
        let layout = data.layout.clone()?;
        let selection = data.selection.clone();
        let caret = data.caret;
        let ime_selection = data.ime_selection.clone();
        let preedit = data.preedit.clone();
        let real = layout.visual_line_count();
        if visual >= real {
            let index = visual - real;
            return (index < data.tail.rows).then(|| tail_row(index, data.tail));
        }
        let (row, line) = layout.row_for_visual(visual)?;
        let RowModelData {
            images,
            language,
            syntax_highlighting,
            indent_width,
            syntax_cache,
            syntax_scan,
            ..
        } = &mut *data;
        let highlighted = ensure_source_syntax(
            &layout,
            row,
            *syntax_highlighting,
            *language,
            syntax_cache,
            syntax_scan,
        );
        let segments = if highlighted {
            syntax_cache
                .as_ref()
                .map_or(&[][..], |cache| cache.segments.as_slice())
        } else {
            &[][..]
        };
        Some(build_row_with_preedit_with_syntax(
            &layout,
            row,
            line,
            &selection,
            caret.0,
            caret.1,
            ime_selection.as_ref(),
            preedit.as_ref(),
            images,
            segments,
            *indent_width,
        ))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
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
struct ScrollAnchor {
    source: usize,
    within: f32,
}

/// How a rebuild should treat the current viewport.
#[derive(Clone, Debug, PartialEq, Eq)]
enum RebuildScroll {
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
enum InlineLinkCompletion {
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

const MAX_LINK_FILE_CANDIDATES: usize = 2_000;
const MAX_LINK_FILE_SUGGESTIONS: usize = 200;

struct ImeReplacement {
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
struct PreeditPreview {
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
struct ContextMenuTarget {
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
struct TableMenuTarget {
    /// Column under the pointer; used by "insert column to the right".
    column: usize,
    row_deletable: bool,
    column_deletable: bool,
}

impl WysiwygState {
    /// Whether an input method composition is currently active.
    #[cfg(target_os = "linux")]
    pub(crate) fn preedit_active(&self) -> bool {
        self.preedit_active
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
            metadata_expanded: false,
            metadata_serial: None,
            inline_link: None,
        }
    }
}

/// Revalidate cached image metadata before a document activation rebuild.
///
/// Only metadata is checked; stale entries are dropped and decoded lazily
/// when their rows are painted after the subsequent model reset.
pub(crate) fn revalidate_document_images(shared: &Shared, document_path: Option<&Path>) {
    let state = shared.wysiwyg.borrow();
    let _ = state
        .rows_model
        .revalidate_images_for_document(document_path);
}

/// Rebuild the layout and all row DTOs from the controller document.
pub(crate) fn rebuild(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::Reset, true);
}

/// Apply the per-tab read-only mode and refresh the rendered surface.
///
/// Wysiwyg rebuilds because marker visibility, wrapping and the image/table
/// preview rows all depend on it. Source only needs a caret sync so the hidden
/// IME input becomes read-only. The viewport is preserved in both modes.
pub(crate) fn apply_read_only(ui: &AppWindow, shared: &Shared, read_only: bool) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    clear_context_menu(ui, shared);
    end_preedit_preview(ui, shared);
    cancel_ime_replacement(shared);
    #[cfg(target_os = "linux")]
    super::linux_ime_show_candidates(ui, &[], -1);
    ui.set_link_edit_visible(false);
    ui.set_link_heading_visible(false);
    hide_inline_link_completion(ui, shared);
    let changed = shared.tabs.borrow_mut().set_read_only(read_only);
    // Keep a stale button binding in sync even when the controller value did
    // not change.
    ui.set_read_only(shared.tabs.borrow().is_read_only());
    if !changed {
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        rebuild_keeping_viewport(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_hidden();
}

fn clear_context_menu(ui: &AppWindow, shared: &Shared) {
    ui.set_context_menu_visible(false);
    ui.set_context_menu_on_image(false);
    ui.set_context_format_menu_visible(false);
    ui.set_context_insert_menu_visible(false);
    shared.wysiwyg.borrow_mut().context = None;
}

/// Close the editor context menu when another surface (the file tree) opens
/// its own menu. This keeps the two overlays mutually exclusive.
pub(crate) fn dismiss_context_menu(ui: &AppWindow, shared: &Shared) {
    clear_context_menu(ui, shared);
}

/// Rebuild after an edit and keep the current viewport top stable.
///
/// Every edit resets the lazy `ListView` model. Slint recalculates its
/// `content-height` from the instantiated rows, so a changed wrapped line can
/// move `content-y` and make the text jump under the caret. Capturing the top
/// pixel before the reset and restoring it after the next layout pass keeps
/// typing (including CJK/IME commits) visually anchored.
fn rebuild_preserving_scroll(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::KeepPixel, true);
}

/// Rebuild while keeping the viewport and the (possibly off-screen) caret in
/// place.
///
/// A checkbox toggle deliberately does not move the document caret, so the
/// deferred caret-visibility pass used for typing must not scroll back to it:
/// clicking a task far from the caret would otherwise jump the page away from
/// the row the user just clicked. Same-tab reloads use the same path so
/// rebuilding rows never resets `content-y` to the top first.
pub(crate) fn rebuild_keeping_viewport(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::KeepPixel, false);
}

/// Rebuild after switching between Wysiwyg and Source while keeping the source
/// line at the viewport top.
///
/// Both layouts describe the same document but assign different heights to it
/// (rich headings, code cards, images and tables vs. one plain row per source
/// line). Reusing the old pixel offset would land on another line, and letting
/// `sync_caret` reveal an off-screen caret would jump to the caret. The source
/// anchor captured from the outgoing layout keeps the reading position stable.
pub(crate) fn rebuild_preserving_source_anchor(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::KeepSource, false);
}

/// Decide whether the front-matter panel starts collapsed for this snapshot.
///
/// The default is always collapsed; only the user's explicit `展开` keeps it
/// open. Search has its own explicit expansion path before this runs.
fn metadata_should_collapse(layout: &WysiwygLayout, expanded: bool) -> bool {
    !expanded && layout.metadata().is_some_and(|info| info.collapsible())
}

/// Caret target when collapsing would hide the current caret.
///
/// A restored cursor, undo or a Source round-trip can point into the rows the
/// collapsed panel hides. Instead of silently expanding, the build moves the
/// caret to the end of the visible header row so the default stays collapsed.
/// A caret in the document body is never touched: it is outside `hidden_end`.
fn metadata_collapsed_caret_target(
    collapsed: bool,
    cursor: usize,
    boundary: usize,
    hidden_end: usize,
) -> Option<usize> {
    (collapsed && cursor > boundary && cursor <= hidden_end).then_some(boundary)
}

/// Expand or collapse the leading front-matter card.
///
/// Collapsing moves the caret out of the rows that become zero-height so a
/// keyboard user can never end up with an invisible caret. The card state is
/// display-only: the document bytes, history and save point never change.
pub(crate) fn toggle_metadata_card(ui: &AppWindow, shared: &Shared) {
    let (collapse_end, metadata_end, collapsible, collapsed) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some(metadata) = layout.metadata() else {
            return;
        };
        (
            // The boundary after collapsing, not the expanded block end:
            // collapsing while the caret sits deep in the YAML must move it
            // into the remaining visible lines.
            layout.metadata_collapse_end().unwrap_or(0),
            metadata.range.end,
            metadata.collapsible(),
            metadata.collapsed,
        )
    };
    if !collapsible {
        return;
    }
    // Toggle the painted state, not the stored preference: a caret in the
    // hidden tail can force the card open while the preference still says
    // "collapsed", and clicking must then collapse it.
    let expanded = collapsed;
    shared.wysiwyg.borrow_mut().metadata_expanded = expanded;
    if !expanded {
        let (cursor, len) = {
            let controller = shared.tabs.borrow();
            (controller.cursor(), controller.document().text().len())
        };
        // Only a caret hidden inside the metadata block moves; a caret in the
        // body must stay where the user left it.
        if cursor > collapse_end && cursor <= metadata_end {
            let target = collapse_end.min(len);
            shared.tabs.borrow_mut().update_cursor(target, target);
        }
    }
    rebuild_keeping_viewport(ui, shared);
    ui.invoke_focus_hidden();
}

/// Expand a collapsed card when a search match lands in its hidden rows.
///
/// `reveal_search_selection` repaints the existing layout instead of
/// rebuilding, so the check lives here rather than in the layout builder.
pub(crate) fn expand_metadata_for_selection(ui: &AppWindow, shared: &Shared) -> bool {
    let hidden_end = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        let Some(metadata) = layout.metadata() else {
            return false;
        };
        if !metadata.collapsed {
            return false;
        }
        layout.metadata_visible_end().unwrap_or(0)
    };
    if shared.tabs.borrow().selection().end <= hidden_end {
        return false;
    }
    shared.wysiwyg.borrow_mut().metadata_expanded = true;
    rebuild_keeping_viewport(ui, shared);
    true
}

fn rebuild_inner(ui: &AppWindow, shared: &Shared, scroll: RebuildScroll, reveal_caret: bool) {
    let started = Instant::now();
    // A rebuild can move rows, switch tabs or replace the context. The menu's
    // hit-tested target is no longer valid after any of those operations.
    clear_context_menu(ui, shared);
    // The reset below re-derives every row, so a pending IME replacement that
    // referred to the old layout must not survive a document/tab rebuild. The
    // preedit flag stays in sync with the still-running composition; an inline
    // preview, however, cannot be carried across a fresh layout and falls back
    // to the overlay. Restore a selection the preview had collapsed so losing
    // the preview does not also lose the user's selection.
    let preview_restore = {
        let mut state = shared.wysiwyg.borrow_mut();
        state.ime = None;
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
        state
            .preedit_preview
            .take()
            .and_then(|preview| preview.restore)
    };
    // A rebuild can replace the tab, the layout or the contextual menu. Any
    // window-level pointer-selection capture from the old context must not
    // keep intercepting events for the new document.
    ui.set_selection_drag_active(false);
    ui.set_selection_drag_refresh_pending(false);
    if let Some((cursor, anchor)) = preview_restore {
        shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    }
    ui.set_preedit_inline(false);
    // Capture the outgoing layout's source position before building the new
    // rows. A viewport at the very top has no anchor to restore, but the
    // fallback still suppresses the caret pass so a caret below the fold
    // cannot pull the view away from the top during a mode switch.
    let source_anchor = if matches!(
        scroll,
        RebuildScroll::KeepSource | RebuildScroll::KeepSourceEdited { .. }
    ) {
        let captured = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| capture_scroll_anchor(ui, layout))
        };
        let anchor = match &scroll {
            RebuildScroll::KeepSourceEdited {
                range,
                replacement_len,
            } => captured.map(|anchor| map_anchor_through_edit(anchor, range, *replacement_len)),
            _ => captured,
        };
        Some(anchor.unwrap_or(ScrollAnchor {
            source: 0,
            within: 0.0,
        }))
    } else {
        None
    };
    // `KeepPixel` must also use the visual row the `ListView` actually paints
    // at the viewport top. Re-deriving it from `content-y` through the real
    // cumulative row tops mixes two coordinate spaces: `ListView` scrolls in
    // average-height space, so a tall heading/image above the viewport makes
    // the two mappings disagree by their accumulated height. Typing hides
    // that drift behind the caret pass, but a task checkbox toggle keeps the
    // old caret untouched, so the mismatch surfaced as a large scroll jump.
    let pixel_anchor = if matches!(scroll, RebuildScroll::KeepPixel) {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| capture_scroll_anchor(ui, layout))
    } else {
        None
    };
    let scroll_generation = shared.begin_scroll_restore();
    let (source, mut selection, mut cursor, mode, read_only, document_path, document_key) = {
        let controller = shared.tabs.borrow();
        (
            controller.document().text().to_owned(),
            controller.selection(),
            controller.cursor(),
            controller.view_mode(),
            controller.is_read_only(),
            controller.path().map(Path::to_path_buf),
            (
                controller.document_serial(),
                controller.document().revision(),
            ),
        )
    };
    ui.set_link_hover_row(-1);
    let (font_scale, metrics) = layout_metrics(shared);
    let wrap_width = current_wrap_width(ui, shared);
    // A card expansion belongs to one document/tab. Switching tabs starts
    // collapsed again instead of inheriting another document's choice.
    let metadata_expanded = {
        let mut state = shared.wysiwyg.borrow_mut();
        if state.metadata_serial != Some(document_key.0) {
            state.metadata_serial = Some(document_key.0);
            state.metadata_expanded = false;
        }
        state.metadata_expanded
    };
    let previous_layout = shared.wysiwyg.borrow().layout.clone();
    // Rich rebuilds already parse the document for the layout. Analyze that
    // same parsed revision here so the debounced outline/word-count pass does
    // not parse the whole document again (10 MB costs ~0.2 s).
    let mut document_analysis = None;
    let mut analysis_cache = None;
    let mut layout = if mode == ViewMode::Source {
        WysiwygLayout::build_source(&source, font_scale, metrics, wrap_width)
    } else {
        let document = markdown::parse(&source);
        if shared.meta_key.get() != Some(document_key) {
            let cache = chainnote::core::analysis::AnalysisCache::from_doc(&document);
            document_analysis = Some(cache.analysis());
            analysis_cache = Some(cache);
        }
        WysiwygLayout::build_owned_with_font_wrap(
            &source, document, font_scale, metrics, wrap_width,
        )
    };
    // Front matter starts collapsed unless the user expanded it. A caret or
    // selection restored inside the hidden tail moves to the visible header
    // row instead of widening the default.
    if metadata_should_collapse(&layout, metadata_expanded) {
        layout.set_metadata_collapsed(true);
        let boundary = layout.metadata_visible_end().unwrap_or(0);
        let hidden_end = layout.metadata().map_or(0, |metadata| metadata.range.end);
        if let Some(target) = metadata_collapsed_caret_target(true, cursor, boundary, hidden_end) {
            shared.tabs.borrow_mut().update_cursor(target, target);
            cursor = target;
            selection = target..target;
        }
    }
    // The initial layout is inactive. Apply the caret row once before the row
    // model is installed so the first frame already uses revealed-marker wrap.
    // Read-only pages deliberately leave the active caret unset, so no marker
    // becomes visible after a click.
    layout.set_read_only(read_only);
    if !read_only {
        let caret = layout
            .caret_position(cursor)
            .map(|position| (position.row, position.local));
        layout.set_marker_focus(caret, selection.clone());
    }
    let layout = Rc::new(layout);
    // Preserve one horizontal offset per table across the row-model reset.
    // Tables are matched by their source start, so inserting another table
    // before them cannot hand one table's offset to a different table.
    let table_scroll_offsets =
        table_scroll_offsets_for_layout(ui, previous_layout.as_deref(), &layout);
    ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(table_scroll_offsets)));
    // Block backgrounds start on the body text edge like the reference
    // layout; revealed markers stay inline in the text flow.
    ui.set_editor_block_left(layout.block_left());
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    let scroll_anchor = match scroll {
        RebuildScroll::Reset => None,
        RebuildScroll::KeepPixel => pixel_anchor,
        RebuildScroll::KeepSource | RebuildScroll::KeepSourceEdited { .. } => source_anchor,
    };
    let tail_padding = tail_padding_for(ui, &layout);
    let (syntax_highlighting, indent_width) = {
        let settings = shared.settings.borrow();
        (
            settings.editor.syntax_highlighting,
            settings.editor.indent_width,
        )
    };
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state
            .rows_model
            .set_syntax_highlighting(syntax_highlighting);
        state.rows_model.set_indent_width(indent_width);
        state.rows_model.set_document_path(document_path.as_deref());
        state.rows_model.set_tail_padding_silent(tail_padding);
        state
            .rows_model
            .reset(layout.clone(), selection.clone(), (caret_row, caret_local));
        state.layout = Some(layout);
    }
    reset_first_row_report(ui);

    let content_width = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .map_or(0.0, |layout| layout.ui_content_width());
    publish_layout_geometry(ui, shared, content_width);
    ui.set_source_mode(mode == ViewMode::Source);
    if let Some(anchor) = scroll_anchor {
        // Keep the synchronous caret sync from scrolling with a stale
        // `content-height`; the deferred pass runs after the new layout.
        ui.set_suppress_caret_scroll(true);
        sync_caret(ui, shared);
        restore_scroll_anchor(ui, shared, anchor);
        ui.set_suppress_caret_scroll(false);
        if reveal_caret {
            schedule_scroll_caret_sync(ui, shared, anchor, scroll_generation);
        } else {
            schedule_scroll_restore(ui, shared, anchor, scroll_generation);
        }
    } else if reveal_caret {
        sync_caret(ui, shared);
    } else {
        // A history reload can keep an off-screen caret out of view; the
        // caller owns the viewport and must not pull it back to the caret.
        sync_caret_preserving_viewport(ui, shared);
    }
    if let Some(cache) = analysis_cache {
        shared.store_analysis_cache(document_key, cache);
    }
    if let Some(document_analysis) = document_analysis {
        super::apply_document_meta(ui, shared, document_key, document_analysis);
    }
    super::refresh_ui_status(ui, shared);
    if std::env::var_os("CHAINNOTE_WYSIWYG_TRACE").is_some() {
        use std::io::Write as _;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/wysiwyg-w1-perf.log")
        {
            let rows = shared
                .wysiwyg
                .borrow()
                .layout
                .as_ref()
                .map_or(0, |layout| layout.row_count());
            let _ = writeln!(
                log,
                "rebuild_ms={:.3} bytes={} rows={} caret_row={} caret_local={}",
                started.elapsed().as_secs_f64() * 1000.0,
                source.len(),
                rows,
                caret_row,
                caret_local
            );
        }
    }
}

/// Rebuild rows after an edit/history change and return focus to the rich
/// editor. Source mode never calls this path.
///
/// This path reveals the caret after the new layout; checkbox toggles use
/// [`after_task_toggle`] instead because they leave the caret untouched.
pub(crate) fn after_document_change(ui: &AppWindow, shared: &Shared) {
    rebuild_preserving_scroll(ui, shared);
    finish_document_change(ui, shared);
}

/// Rebuild after an edit whose replacement range is known.
///
/// The viewport keeps the same source line at its top. Translating the anchor
/// through `range`/`replacement_len` is what prevents a structural delete such
/// as removing a fixed-height image line from landing on a later line: the
/// controller has already changed the document, so the old absolute source
/// offset would otherwise point past the edit.
pub(crate) fn after_document_change_edited(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement_len: usize,
) {
    rebuild_inner(
        ui,
        shared,
        RebuildScroll::KeepSourceEdited {
            range,
            replacement_len,
        },
        true,
    );
    finish_document_change(ui, shared);
}

/// Rebuild after a task checkbox toggle and return focus to the editor.
///
/// The document caret is intentionally unchanged by the toggle; unlike a text
/// edit, the viewport must not follow that old caret.
fn after_task_toggle(ui: &AppWindow, shared: &Shared) {
    rebuild_keeping_viewport(ui, shared);
    finish_document_change(ui, shared);
}

fn finish_document_change(ui: &AppWindow, shared: &Shared) {
    super::schedule_document_meta(ui, shared);
    super::schedule_recovery(ui, shared);
    if !ui.get_hidden_focused() {
        ui.invoke_focus_hidden();
    }
}

/// Current soft-wrap width in pixels, or `None` when the setting is off.
///
/// The UI reports the real editor viewport width after its first layout pass;
/// before that the layout stays single-line and is rewrapped as soon as the
/// width arrives.
fn current_wrap_width(ui: &AppWindow, shared: &Shared) -> Option<f32> {
    if !shared.settings.borrow().editor.word_wrap {
        return None;
    }
    let stored = shared.wysiwyg_viewport_width.get();
    if stored.is_finite() && stored > 1.0 {
        return Some(stored);
    }
    let measured = ui.get_wysiwyg_viewport_width();
    (measured.is_finite() && measured > 1.0).then_some(measured)
}

/// Forget the previous viewport-first report before the row model resets.
///
/// The new rows seed the report from their first laid-out row; keeping the old
/// document's index would make the drag hit test read a stale line (and its
/// within-row offset) until the user scrolls again.
fn reset_first_row_report(ui: &AppWindow) {
    ui.set_editor_first_row(-1);
    ui.set_editor_first_offset(0.0);
}

/// How far the painted first row may sit from the `ListView` scroll position
/// before the report is treated as stale.
///
/// The row items only notify when a row's viewport position *changes*, so a
/// row that is already at the viewport top when `ListView` creates it never
/// reports. A random seek (outline jump, anchor jump, scrollbar drag,
/// `Ctrl+End`) can therefore leave `editor-first-row` pointing at the old
/// section. `content-y` stays authoritative for the row index; the report
/// only refines the within-row offset, which is a real pixel offset rather
/// than an average-height multiple.
const FIRST_ROW_REPORT_SLACK: f32 = 2.0;

/// Resolve the viewport top to a visual row and its within-row offset.
///
/// `scroll` is the distance from the start of the `ListView` model in the
/// average-height space the list scrolls in (that is `-content-y`),
/// `row_height` is the same average used by [`listview_row_height`], and
/// `reported` is the row and offset the UI last painted at the viewport top.
///
/// `floor(scroll / row_height)` is the offset `ListView` itself picks for a
/// random seek, so a stale report cannot send the viewport to another
/// section; it is ignored once it disagrees by more than
/// [`FIRST_ROW_REPORT_SLACK`] rows.
fn viewport_top_for(
    scroll: f32,
    row_height: f32,
    reported: Option<(usize, f32)>,
) -> Option<(usize, f32)> {
    if !scroll.is_finite() || !row_height.is_finite() || row_height <= 0.5 || scroll < 0.0 {
        return None;
    }
    let derived = (scroll / row_height).floor().max(0.0);
    if let Some((visual, offset)) = reported
        && offset.is_finite()
        && (visual as f32 - derived).abs() <= FIRST_ROW_REPORT_SLACK
    {
        return Some((visual, offset.max(0.0)));
    }
    Some((derived as usize, (scroll - row_height * derived).max(0.0)))
}

/// Viewport top for the current `ListView` state.
fn viewport_top(ui: &AppWindow, layout: &WysiwygLayout) -> Option<(usize, f32)> {
    let reported = ui.get_editor_first_row();
    let reported = (reported >= 0).then(|| (reported as usize, ui.get_editor_first_offset()));
    viewport_top_for(
        -ui.get_editor_scroll_y(),
        listview_row_height(ui, layout),
        reported,
    )
}

fn capture_scroll_anchor(ui: &AppWindow, layout: &WysiwygLayout) -> Option<ScrollAnchor> {
    // A viewport at the very top has nothing to restore; an anchor there would
    // fight `reset-wysiwyg-scroll` on tab loads.
    if ui.get_editor_scroll_y() > -0.5 {
        return None;
    }
    let (visual, within) = viewport_top(ui, layout)?;
    scroll_anchor_for_visual(layout, visual, within)
}

/// Build an anchor from a flat visual row and its within-row viewport offset.
///
/// The row index and offset are the `ListView` average-height coordinates used
/// by [`viewport_top_for`], so they round-trip through
/// [`scroll_target_for_anchor`] without mixing in the real cumulative row tops.
/// The offset is clamped to the row's real line box.
fn scroll_anchor_for_visual(
    layout: &WysiwygLayout,
    visual: usize,
    offset: f32,
) -> Option<ScrollAnchor> {
    let (row, line) = layout.row_for_visual(visual)?;
    let info = layout.row(row);
    let visual_line = info.visual_line(line);
    let within = if offset.is_finite() { offset } else { 0.0 };
    Some(ScrollAnchor {
        source: info.source_start() + visual_line.start,
        within: within.clamp(0.0, info.line_height),
    })
}

/// Translate a top-of-viewport anchor through the edit that caused a rebuild.
///
/// `range` is in the outgoing document and `replacement_len` is the byte length
/// the controller inserted in its place. An anchor inside removed text lands on
/// the edit start; an anchor after it moves by the byte delta.
fn map_anchor_through_edit(
    anchor: ScrollAnchor,
    range: &Range<usize>,
    replacement_len: usize,
) -> ScrollAnchor {
    let removed = range.end.saturating_sub(range.start);
    let mut within = anchor.within;
    let source =
        if anchor.source < range.start || (anchor.source == range.start && range.is_empty()) {
            // Content before the anchor, or an insertion exactly at its top: the
            // anchor still describes the same source position.
            anchor.source
        } else if anchor.source == range.start {
            // A deletion/replacement starts at the anchor line. Show the new line
            // from its top instead of preserving a pixel offset into a row that no
            // longer exists.
            within = 0.0;
            range.start
        } else if anchor.source >= range.end {
            let delta = replacement_len as isize - removed as isize;
            (anchor.source as isize + delta).max(0) as usize
        } else {
            within = 0.0;
            range.start
        };
    ScrollAnchor { source, within }
}

/// Resolve an anchor against a layout to a `content-y` target.
///
/// The source offset makes the anchor independent of row indices and of the
/// edit that produced the new layout, so the same anchor survives a mode
/// switch, a rewrap and a structural edit. `row_height` is the same
/// average-height scroll space used by [`listview_row_height`]; the real row
/// tops would put a different row at the viewport top.
fn scroll_target_for_anchor(
    layout: &WysiwygLayout,
    anchor: ScrollAnchor,
    row_height: f32,
) -> Option<f32> {
    if !row_height.is_finite() || row_height <= 0.5 || layout.rows.is_empty() {
        return None;
    }
    let visual = layout.visual_for_offset(anchor.source);
    Some((row_height * visual as f32 + anchor.within).max(0.0))
}

fn restore_scroll_anchor(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor) {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let row_height = listview_row_height(ui, layout);
    let Some(target) = scroll_target_for_anchor(layout, anchor, row_height) else {
        return;
    };
    if target <= 0.5 {
        ui.invoke_reset_wysiwyg_scroll();
    } else {
        ui.invoke_scroll_wysiwyg_to(target);
    }
}

/// Correct the estimate from [`restore_scroll_anchor`] against the viewport
/// top the layout pass actually produced.
///
/// The average-height target is exact for ordinary text rows, but a heading or
/// image taller than the cached average can make `row_height * visual +
/// within` select the next visual row. Re-reading the top in the same
/// average-height space (see [`viewport_top`]) keeps the anchored row at its
/// relative position without trusting a row report that a `ListView` random
/// seek may have left on an older section.
fn correct_scroll_anchor(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor) {
    let (desired_visual, row_height, actual) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some(actual) = viewport_top(ui, layout) else {
            return;
        };
        (
            layout.visual_for_offset(anchor.source),
            listview_row_height(ui, layout),
            actual,
        )
    };
    let delta = row_height * (desired_visual as f32 - actual.0 as f32) + (anchor.within - actual.1);
    if delta.is_finite() && delta.abs() > 0.5 {
        ui.invoke_scroll_wysiwyg_to((-ui.get_editor_scroll_y() + delta).max(0.0));
    }
}

/// Apply the anchor immediately (before the next paint when possible), then
/// again on the next event-loop turn after Slint has recomputed
/// `content-height`. The generation guards against a newer rewrite/load.
fn schedule_scroll_restore(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor, generation: u64) {
    restore_scroll_anchor(ui, shared, anchor);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if !shared.scroll_restore_is_current(generation) {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        restore_scroll_anchor(&ui, &shared, anchor);
        correct_scroll_anchor(&ui, &shared, anchor);
    });
}

/// Restore the viewport anchor after an edit, then run the caret visibility
/// pass with the `content-height` Slint has recomputed for the new model.
fn schedule_scroll_caret_sync(
    ui: &AppWindow,
    shared: &Shared,
    anchor: ScrollAnchor,
    generation: u64,
) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if !shared.scroll_restore_is_current(generation) {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        restore_scroll_anchor(&ui, &shared, anchor);
        correct_scroll_anchor(&ui, &shared, anchor);
        sync_caret(&ui, &shared);
    });
}

/// Rewrap the existing layout for a new viewport width without re-parsing
/// Markdown. Used by the debounced resize path and by the word-wrap setting.
pub(crate) fn rewrap(ui: &AppWindow, shared: &Shared, wrap_width: Option<f32>) {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let Some(current) = state.layout.as_ref() else {
        return;
    };
    let normalized = wrap_width.filter(|width| width.is_finite() && *width > 1.0);
    let same = match (current.wrap_width(), normalized) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() <= 0.5,
        _ => false,
    };
    if same {
        return;
    }
    let scroll_generation = shared.begin_scroll_restore();
    let Some(mut layout) = state.layout.take() else {
        return;
    };
    state.rows_model.detach_layout();
    // A width change re-wraps the row, so the hidden input's line (captured
    // before the inline composition) may no longer match the layout. Remove
    // the preview and restore its replaced text, rewrap the real document,
    // and re-install the composition against the new wrap width. If removal
    // fails, keep the old layout untouched; commit still uses the saved
    // offsets.
    let mut reapply_preedit = None;
    if let Some(preview) = state.preedit_preview.take() {
        let range = preview.start..preview.start + preview.text.len();
        let replacement = preview.replaced_text.clone();
        let removed = Rc::make_mut(&mut layout)
            .apply_local_preedit(range, &replacement)
            .is_some();
        if removed {
            if let Some((caret, anchor)) = preview.restore {
                shared.tabs.borrow_mut().update_cursor(caret, anchor);
            }
            reapply_preedit = Some(preview.text);
            ui.set_preedit_inline(false);
        } else {
            state.preedit_preview = Some(preview);
            state.rows_model.update_layout_keep_syntax(layout.clone());
            state.layout = Some(layout);
            return;
        }
    }
    let anchor = capture_scroll_anchor(ui, &layout);
    let changed = Rc::make_mut(&mut layout).rewrap(normalized);
    let table_scroll_offsets = table_scroll_offsets_for_layout(ui, Some(layout.as_ref()), &layout);
    ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(table_scroll_offsets)));
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    let tail_padding = tail_padding_for(ui, &layout);
    state.rows_model.set_tail_padding_silent(tail_padding);
    state
        .rows_model
        .reset(layout.clone(), selection, (caret_row, caret_local));
    reset_first_row_report(ui);
    let preedit_range = state
        .preedit_preview
        .as_ref()
        .map(|preview| preview.start..preview.start + preview.text.len());
    if let Some(range) = preedit_range {
        state.rows_model.set_preedit(Some(range));
    }
    let content_width = layout.ui_content_width();
    state.layout = Some(layout);
    drop(state);
    publish_layout_geometry(ui, shared, content_width);
    if let Some(preedit) = reapply_preedit {
        if !start_preedit_preview(ui, shared, &preedit) {
            ui.set_preedit_inline(false);
            begin_ime_replacement(ui, shared);
            sync_caret_preserving_viewport(ui, shared);
        }
    } else if changed {
        // A width change must not pull an off-screen caret into view. The
        // captured source anchor (including a viewport already at the top)
        // owns the resulting scroll position below.
        sync_caret_preserving_viewport(ui, shared);
        super::refresh_outline_active(ui, shared);
    }
    if let Some(anchor) = anchor {
        schedule_scroll_restore(ui, shared, anchor, scroll_generation);
    }
}

/// Re-apply the current wrap setting/width (settings toggle or mode entry).
pub(crate) fn rewrap_current(ui: &AppWindow, shared: &Shared) {
    let width = current_wrap_width(ui, shared);
    rewrap(ui, shared, width);
}

/// Font scale and measured advances for Wysiwyg geometry.
///
/// The settings font size is relative to the 14 px design baseline
/// ([`app_settings::DESIGN_FONT_SIZE`]), which is independent of the default
/// setting. The advances are supplied by the hidden Slint measurement texts;
/// before the first layout pass (or when measurement fails)
/// `FontMetrics::default` keeps the calibrated monospace design values.
fn layout_metrics(shared: &Shared) -> (f32, FontMetrics) {
    let settings = shared.settings.borrow();
    (
        layout_scale(settings.editor.font_size),
        shared.font_metrics.get(),
    )
}

/// Scale layout geometry from the 14 px design baseline to `size`.
fn layout_scale(size: f32) -> f32 {
    size.max(1.0) / app_settings::DESIGN_FONT_SIZE
}

/// Average row height used by the Slint `ListView` anchor.
///
/// `ListView` does not lay rows out at `WysiwygLayout::Row::top`; it anchors
/// the viewport at an offset estimated from the average height of the rows it
/// currently has instantiated, and reports a matching `content-height`
/// (`cached_average * row_count`). Caret geometry and outline jumps must use
/// the same virtual coordinate space, otherwise `content-y` and `caret-y`
/// describe different scroll positions and the hidden IME input can end up
/// outside the clipped pane (which makes Slint drop keyboard focus).
fn listview_row_height(ui: &AppWindow, layout: &WysiwygLayout) -> f32 {
    average_row_height(
        ui.get_editor_content_height(),
        ui.get_editor_estimate_rows(),
        ui.get_wysiwyg_rows().row_count(),
        layout.total_height,
        layout.visual_line_count(),
    )
}

/// Average row height for a `ListView` `content-height` observation.
///
/// `rows_at_estimate` is the model length that measurement was taken with
/// (`editor-estimate-rows`), which is **not** always the current model length:
/// `ListView` keeps its cached average across a row-model reset, so after a
/// rewrap or an active-row wrap change `content-height` still describes the
/// old row count until the next layout pass. Dividing by the current count in
/// that window reports an average scaled by the wrap ratio; an anchor restored
/// with it lands whole screens away from the reading position.
///
/// `content-height` includes the UI-only tail rows, so the divisor is the
/// model length rather than the document line count; otherwise outline jumps
/// and the IME anchor drift once the viewport reserves scroll-past-end space.
fn average_row_height(
    content_height: f32,
    rows_at_estimate: i32,
    model_rows: usize,
    layout_total: f32,
    real_rows: usize,
) -> f32 {
    if real_rows == 0 {
        return 0.0;
    }
    let measured_rows = match usize::try_from(rows_at_estimate) {
        Ok(rows) if rows > 0 => rows,
        // The first layout pass has not reported an estimate yet.
        _ => model_rows.max(real_rows),
    };
    let average = if content_height > 1.0 {
        content_height / measured_rows as f32
    } else {
        layout_total / real_rows as f32
    };
    average.max(1.0)
}

/// Publish layout geometry consumed by the overlay scrollbar.
///
/// `wysiwyg-content-width` drives the horizontal scroll range, while
/// `editor-scroll-content-height` is the stable row-model height used for the
/// vertical thumb length. Both follow layout edits, never the scroll position.
fn publish_layout_geometry(ui: &AppWindow, shared: &Shared, content_width: f32) {
    ui.set_wysiwyg_content_width(content_width);
    publish_scroll_content_height(ui, shared);
}

/// Publish the stable row-model height used by the overlay scrollbar.
///
/// `ListView::content-height` is recomputed from the visible rows and changes
/// as the viewport moves over headings, images or the shorter tail rows. The
/// thumb length must not follow that estimate, otherwise dragging the bar to
/// the bottom resizes the thumb under the pointer.
fn publish_scroll_content_height(ui: &AppWindow, shared: &Shared) {
    let height = shared.wysiwyg.borrow().rows_model.total_height();
    ui.set_editor_scroll_content_height(height);
}

/// Recompute the UI-only scroll-past-end padding from the current viewport.
///
/// Called after viewport height changes and after layout edits that may have
/// made a short document scrollable (or vice versa). The document layout is
/// never modified; only the lazy row model gains/removes trailing blank rows.
pub(crate) fn update_tail_padding(ui: &AppWindow, shared: &Shared) {
    let padding = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        tail_padding_for(ui, layout)
    };
    shared.wysiwyg.borrow().rows_model.set_tail_padding(padding);
    publish_scroll_content_height(ui, shared);
}

/// Scroll offset that brings `row` near the top with at most `context` pixels
/// of preceding rows, in the `ListView` virtual coordinate space.
///
/// The anchor row is chosen from the real row heights so the requested
/// context survives the average-height anchor; a fixed `average * row` target
/// drifts whenever the viewport mixes headings and body text.
pub(crate) fn scroll_top_for_row(
    ui: &AppWindow,
    layout: &WysiwygLayout,
    row: usize,
    context: f32,
) -> f32 {
    if layout.rows.is_empty() {
        return 0.0;
    }
    let visual = layout.visual_for_row(row.min(layout.rows.len() - 1));
    let anchor = layout.anchor_visual_for_context(visual, context);
    (listview_row_height(ui, layout) * anchor as f32).max(0.0)
}

/// Reset per-table horizontal offsets when the active document changes.
///
/// Offsets are keyed by table ordinal inside one document. Keeping them
/// across a tab switch would make a different document inherit an unrelated
/// table position.
pub(crate) fn reset_table_scroll_offsets(ui: &AppWindow) {
    ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(Vec::<f32>::new())));
}

/// Clamp preserved per-table offsets to the new layout and extend the vector
/// for tables added since the previous snapshot.
///
/// Offsets are matched by the table's source start rather than its ordinal.
/// Inserting or deleting an earlier table therefore resets only the affected
/// table instead of shifting one table's pan position onto a different table.
fn table_scroll_offsets_for_layout(
    ui: &AppWindow,
    previous_layout: Option<&WysiwygLayout>,
    layout: &WysiwygLayout,
) -> Vec<f32> {
    let previous_offsets = ui.get_table_scroll_offsets();
    let mut offsets_by_table = HashMap::new();
    if let Some(previous) = previous_layout {
        for row in &previous.rows {
            let Some(info) = row.table.as_ref() else {
                continue;
            };
            offsets_by_table
                .entry(row.source_start())
                .or_insert_with(|| previous_offsets.row_data(info.table_index).unwrap_or(0.0));
        }
    }

    let mut offsets = vec![0.0; layout.table_count()];
    let mut initialized = vec![false; layout.table_count()];
    for row in &layout.rows {
        let Some(info) = row.table.as_ref() else {
            continue;
        };
        let index = info.table_index;
        if index >= offsets.len() || initialized[index] {
            continue;
        }
        initialized[index] = true;
        let limit = layout.table_scroll_limit(&row);
        let current = offsets_by_table
            .get(&row.source_start())
            .copied()
            .unwrap_or(0.0);
        offsets[index] = if current.is_finite() {
            current.clamp(0.0, limit)
        } else {
            0.0
        };
    }
    offsets
}

/// Keep the caret inside the visible slice of a table.
///
/// The bar belongs to the table, so moving to an off-screen cell should pan
/// that table instead of creating a document-wide horizontal scroll. The
/// margin keeps a whole character visible next to the viewport edges.
fn table_scroll_after_caret(
    current: f32,
    caret_relative: f32,
    visible_width: f32,
    total_width: f32,
) -> f32 {
    if !visible_width.is_finite() || !total_width.is_finite() {
        return 0.0;
    }
    let limit = (total_width - visible_width).max(0.0);
    if limit <= 0.0 || !caret_relative.is_finite() {
        return 0.0;
    }
    let current = if current.is_finite() {
        current.clamp(0.0, limit)
    } else {
        0.0
    };
    let margin = 12.0f32.min(visible_width * 0.25);
    let next = if caret_relative < current + margin {
        caret_relative - margin
    } else if caret_relative > current + visible_width - margin {
        caret_relative - visible_width + margin
    } else {
        current
    };
    next.clamp(0.0, limit)
}

/// Apply the caret-reveal rule to the model backing the table scrollbars.
fn reveal_table_caret(
    ui: &AppWindow,
    table_index: usize,
    caret_relative: f32,
    visible_width: f32,
    total_width: f32,
) {
    let offsets = ui.get_table_scroll_offsets();
    let Some(current) = offsets.row_data(table_index) else {
        return;
    };
    let next = table_scroll_after_caret(current, caret_relative, visible_width, total_width);
    if (next - current).abs() > 0.01 {
        offsets.set_row_data(table_index, next);
    }
}

/// Vertical height of the painted caret for one row.
///
/// The caret covers the measured font box (ascent plus descent) instead of a
/// font-independent fraction, so switching fonts or hitting a different
/// fallback face on another platform cannot leave the caret shorter or taller
/// than the glyphs. [`FontMetrics::caret_box`] owns the floor/ceiling and is
/// also used for the row height and the text top offset.
fn caret_height_for_row(row: &LayoutRow) -> f32 {
    row.metrics().caret_box() * row.font_size
}

/// Distance from the row top to the text flow origin.
///
/// Slint top-aligns the line box at the text flow origin, so placing the
/// font's ascent/descent box at the vertical center of the row keeps the
/// glyphs and the caret (which is centered in the same row) on one axis.
fn text_top_for_row(row: &LayoutRow) -> f32 {
    ((row.line_height - caret_height_for_row(row)) * 0.5).max(0.0)
}

/// Slint measurement inputs for the current caret.
///
/// Non-table rows measure the visual-line prefix. Table cells measure the raw
/// cell prefix and the full cell text so Slint can place the caret at the same
/// glyph edge the cell paints, including center/right column alignment.
struct CaretMeasure {
    spans: Vec<RichSpan>,
    start: f32,
    font_size: f32,
    heading: bool,
    enabled: bool,
    table_cell: bool,
    cell_spans: Vec<RichSpan>,
    cell_width: f32,
    cell_alignment: i32,
}

impl CaretMeasure {
    fn disabled(font_size: f32) -> Self {
        Self {
            spans: Vec::new(),
            start: 0.0,
            font_size,
            heading: false,
            enabled: false,
            table_cell: false,
            cell_spans: Vec::new(),
            cell_width: 0.0,
            cell_alignment: 0,
        }
    }
}

/// Re-wrap the rows whose revealed marker set changed with the caret.
///
/// Inactive rows measure hidden Markdown markers as zero-width; the caret row
/// counts what it paints. Moving into or out of a link therefore changes only
/// that row's visual lines. The caller (`sync_caret`) re-reads the layout after
/// this reset before positioning the caret.
fn refresh_active_wrap(ui: &AppWindow, shared: &Shared) -> bool {
    let (cursor, selection, read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.cursor(),
            controller.selection(),
            controller.is_read_only(),
        )
    };
    let (caret, needs_update, diagram_change) = {
        let state = shared.wysiwyg.borrow();
        // Replacing the row model would drop an active IME replacement mirror
        // or the inline composition range; leave the wrap state stable until
        // the composition is committed or cancelled. The next caret sync
        // applies it.
        if state.ime.is_some() || state.preedit_preview.is_some() {
            return false;
        }
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if read_only {
            // Read-only layouts never keep an active caret or marker
            // selection; clear any stale state without revealing markers.
            let diagram_change = layout.diagram_focus_would_change(None, &(0..0));
            (
                None,
                layout.active_caret().is_some()
                    || !layout.marker_selection().is_empty()
                    || diagram_change,
                diagram_change,
            )
        } else {
            let Some(position) = layout.caret_position(cursor) else {
                return false;
            };
            let caret = Some((position.row, position.local));
            let diagram_change = layout.diagram_focus_would_change(caret, &selection);
            (
                caret,
                layout.active_caret() != caret
                    || layout.marker_selection() != selection
                    || diagram_change,
                diagram_change,
            )
        }
    };
    if !needs_update {
        return false;
    }
    let (changed, content_width) = {
        let mut state = shared.wysiwyg.borrow_mut();
        let Some(mut layout) = state.layout.take() else {
            return false;
        };
        state.rows_model.detach_layout();
        let affected = Rc::make_mut(&mut layout)
            .set_marker_focus(caret, if read_only { 0..0 } else { selection.clone() });
        let caret_position = layout
            .caret_position(cursor)
            .map_or((0, 0), |position| (position.row, position.local));
        let content_width = layout.ui_content_width();
        if affected.is_empty() {
            state.rows_model.update_layout_keep_syntax(layout.clone());
        } else {
            // Diagram card toggles change row heights and hide/show body rows
            // just like active-row marker wrapping. Notify the affected rows
            // incrementally instead of resetting the ListView model: a reset
            // clears every visible instance while keeping Slint's cached
            // average height and offset, which can trigger a wrong random seek
            // and jump the viewport/scrollbar when a tall diagram card is
            // partially scrolled above the viewport.
            let tail_padding = tail_padding_for(ui, &layout);
            state.rows_model.notify_active_wrap_change(
                layout.clone(),
                selection,
                caret_position,
                &affected,
                tail_padding,
            );
        }
        state.layout = Some(layout);
        (!affected.is_empty() || diagram_change, content_width)
    };
    publish_layout_geometry(ui, shared, content_width);
    changed
}

/// Update the visible caret and the hidden IME input for the current line.
pub(crate) fn sync_caret(ui: &AppWindow, shared: &Shared) {
    sync_caret_inner(ui, shared, CaretSyncMode::Full);
}

/// Snap a collapsed caret out of table chrome before painting it.
///
/// Keyboard motions and pointer hit tests snap themselves, but a caret
/// restored from a session or a structural table edit that places the caret
/// on a line boundary can still land on table chrome, where no caret is
/// painted and typing is rejected. Only a collapsed caret is normalized: a
/// selection keeps its source endpoints so select-all and explicit selections
/// still cover the table's pipes.
fn snap_collapsed_table_caret(shared: &Shared) {
    let (cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (controller.cursor(), controller.anchor())
    };
    if cursor != anchor {
        return;
    }
    let snapped = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        layout.snap_table_caret(cursor)
    };
    if snapped != cursor {
        shared.tabs.borrow_mut().update_cursor(snapped, snapped);
    }
}

/// How a caret sync treats marker rewrap and automatic scrolling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaretSyncMode {
    /// Normal sync: rewrap the active-row markers and scroll the caret into
    /// view.
    Full,
    /// During a pressed pointer gesture: do neither until the button is up,
    /// because a row-model reset or scroll recycles the pressed row and drops
    /// its mouse grab.
    Pointer,
    /// Pointer release without a selection drag: apply the deferred marker
    /// wrap but keep the viewport exactly where the click landed.
    PointerClick,
}

impl CaretSyncMode {
    fn for_pointer_release(dragged: bool) -> Self {
        if dragged {
            Self::Full
        } else {
            Self::PointerClick
        }
    }
}

/// Sync the caret during a mouse gesture that owns the row `TouchArea`.
///
/// `ListView` destroys and recreates row items when the active-row marker
/// wrap resets the model or when auto-scroll moves the pressed row out of the
/// viewport. Either one drops the mouse grab held by the row's `TouchArea`, so
/// the rest of the drag would never be delivered. The UI keeps a window-level
/// drag overlay alive for the whole gesture and the release handler defers
/// the active-row wrap and the final caret scroll until the button is up.
fn sync_caret_for_pointer(ui: &AppWindow, shared: &Shared) {
    sync_caret_inner(ui, shared, CaretSyncMode::Pointer);
}

/// Sync the caret after a plain click without dragging.
///
/// The clicked row is already visible; scrolling the caret again would jump
/// the viewport when average-height caret coordinates disagree with a tall
/// row such as a 180 px image row.
fn sync_caret_after_pointer_click(ui: &AppWindow, shared: &Shared) {
    sync_caret_inner(ui, shared, CaretSyncMode::PointerClick);
}

fn sync_caret_inner(ui: &AppWindow, shared: &Shared, mode: CaretSyncMode) {
    snap_collapsed_table_caret(shared);
    if matches!(mode, CaretSyncMode::Full | CaretSyncMode::PointerClick) {
        refresh_active_wrap(ui, shared);
    }
    let (cursor, anchor, selection, document_read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.cursor(),
            controller.anchor(),
            controller.selection(),
            controller.is_read_only(),
        )
    };
    // Table delete menu items are only meaningful for a caret inside a table.
    // Clear them before the early returns; the Wysiwyg path sets the real
    // state after the layout lookup below.
    ui.set_table_delete_row_enabled(false);
    ui.set_table_delete_column_enabled(false);

    let (
        visual,
        caret_x,
        caret_y,
        caret_row_top,
        caret_height,
        line_text,
        line_cursor,
        line_anchor,
        local_cursor,
        readonly,
        offset,
        width,
        height,
        font_size,
        caret_row,
        caret_visible,
        table_reveal,
        caret_table_index,
    ) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if layout.rows.is_empty() {
            return;
        }
        let Some(position) = layout.caret_position(cursor) else {
            return;
        };
        let caret_row = position.row;
        let row = layout.row(caret_row);
        let read_only = layout.is_read_only() || document_read_only;
        let line = position.line;
        let visual_line = row.visual_line(line);
        let local_cursor = position.local;
        let local_anchor = anchor.clamp(row.source_start(), row.source_end()) - row.source_start();
        let caret_height = caret_height_for_row(&row);
        let visual = row.visual_start() + line;
        let caret_row_top = listview_row_height(ui, layout) * visual as f32;

        let table_cell = row
            .table
            .as_ref()
            .filter(|info| info.kind() != markdown::TableRowKind::Delimiter)
            .and_then(|info| {
                let input = table_cell_input(row, cursor)?;
                let cell = info.grid.rows.get(info.row)?.cells.get(input.cell)?;
                Some((input, cell))
            });
        if let Some((input, cell)) = table_cell {
            let cell_index = input.cell;
            let line_text = row
                .text
                .get(input.range.clone())
                .unwrap_or_default()
                .to_owned();
            let content_len = cell.content.end.saturating_sub(cell.content.start);
            let raw_cursor = cursor.saturating_sub(cell.content.start).min(content_len);
            let raw_anchor = anchor.saturating_sub(cell.content.start).min(content_len);
            // Content boundaries (before a leading `**`, after a trailing one)
            // stay where they are; only positions strictly inside a marker run
            // snap to the nearest edge, matching where typing actually lands.
            let snapped_cursor = row
                .table_cell_snap_editable_local(cell_index, raw_cursor)
                .unwrap_or(raw_cursor);
            let snapped_anchor = row
                .table_cell_snap_editable_local(cell_index, raw_anchor)
                .unwrap_or(raw_anchor);
            // The hidden input keeps a trailing space typed at the end of the
            // cell, so the next character lands after it instead of being
            // swallowed by the parser's padding trim.
            let line_cursor = if cursor > cell.content.end {
                input.cursor
            } else {
                snapped_cursor
            };
            let line_anchor = if anchor > cell.content.end {
                anchor.saturating_sub(input.start).min(line_text.len())
            } else {
                snapped_anchor
            };
            let display_local =
                cell.content.start.saturating_sub(row.source_start()) + snapped_cursor;
            // The row model needs the raw caret inside trailing padding so the
            // IME preedit is anchored after the spaces the user just typed.
            let row_caret_local = if cursor > cell.content.end {
                local_cursor
            } else {
                display_local
            };
            let start_x = row.table_cell_relative_x(cell_index, 0).unwrap_or(0.0);
            // Measure the caret against the padded text so a space typed at
            // the end of the cell visibly advances the caret.
            let caret_relative = row
                .table_cell_relative_x_padded(cell_index, line_cursor)
                .unwrap_or(start_x);
            let end_relative = row
                .table_cell_relative_x_padded(cell_index, line_text.len())
                .unwrap_or(start_x);
            let caret_x = row.table_cell_x(cell_index).unwrap_or(row.content_x) + caret_relative;
            let caret_y = caret_row_top + (row.line_height - caret_height) * 0.5;
            let table_reveal = row.table.as_ref().map(|info| {
                (
                    info.table_index,
                    caret_x - row.content_x,
                    layout.table_visible_width(&row),
                    info.total_width,
                )
            });
            let caret_table_index = row
                .table
                .as_ref()
                .map_or(-1, |info| info.table_index as i32);
            (
                visual,
                caret_x,
                caret_y,
                caret_row_top,
                caret_height,
                line_text,
                line_cursor,
                line_anchor,
                row_caret_local,
                read_only,
                caret_relative - start_x,
                end_relative - start_x + 240.0,
                row.line_height,
                row.font_size,
                caret_row,
                true,
                table_reveal,
                caret_table_index,
            )
        } else {
            let line_text = row
                .text
                .get(visual_line.start..visual_line.end)
                .unwrap_or_default()
                .to_owned();
            let line_cursor = local_cursor.saturating_sub(visual_line.start);
            let line_anchor = local_anchor
                .clamp(visual_line.start, visual_line.end)
                .saturating_sub(visual_line.start);
            // The preview insertion moves the layout's active caret to the
            // end of the composition. Marker reveal must match that caret so
            // the measured prefix and the rendered spans use the same wrap.
            let marker_local = local_cursor
                .saturating_add(
                    state
                        .preedit_preview
                        .as_ref()
                        .map_or(0, |preview| preview.text.len()),
                )
                .min(row.text.len());
            let visible = visible_markers_for_row(
                layout,
                row,
                caret_row,
                caret_row,
                marker_local,
                &selection,
            );
            let syntax_segments = state.rows_model.syntax_segments_for_row(layout, caret_row);
            let caret_x = row.x_at_local_in_line_visible_with_syntax(
                local_cursor,
                line,
                &visible,
                &syntax_segments,
            );
            let caret_y = caret_row_top + (row.line_height - caret_height) * 0.5;
            (
                visual,
                caret_x,
                caret_y,
                caret_row_top,
                caret_height,
                line_text,
                line_cursor,
                line_anchor,
                local_cursor,
                row.readonly || read_only,
                row.column_in_line(local_cursor) * row.char_width(),
                row.column_in_line(visual_line.end) * row.char_width() + 240.0,
                row.line_height,
                row.font_size,
                caret_row,
                row.table.is_none(),
                None,
                -1,
            )
        }
    };

    // While an inline composition is inserted into the layout, the hidden
    // input must keep the original visual line and caret. Its text is what the
    // platform commits later; feeding it the preview text would make Slint
    // treat the composition as a document edit.
    let (line_text, line_cursor, line_anchor, offset, width, height, font_size) = {
        let state = shared.wysiwyg.borrow();
        if let Some(preview) = state.preedit_preview.as_ref() {
            (
                preview.hidden_line_text.clone(),
                preview.hidden_line_cursor,
                preview.hidden_line_anchor,
                preview.hidden_offset,
                preview.hidden_width,
                preview.hidden_height,
                preview.hidden_font_size,
            )
        } else {
            (
                line_text,
                line_cursor,
                line_anchor,
                offset,
                width,
                height,
                font_size,
            )
        }
    };

    if let Some((table_index, caret_relative, visible_width, total_width)) = table_reveal {
        reveal_table_caret(ui, table_index, caret_relative, visible_width, total_width);
    }

    let model_caret = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        state
            .preedit_preview
            .as_ref()
            .map_or((caret_row, local_cursor), |preview| {
                layout
                    .caret_position(preview.start + preview.text.len())
                    .map_or((caret_row, local_cursor), |position| {
                        (position.row, position.local)
                    })
            })
    };
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .update(selection.clone(), model_caret, &[]);

    let measure = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let row = layout.row(caret_row);
        if row.table.is_some() {
            table_cell_caret_measure(row, cursor).map_or_else(
                || CaretMeasure::disabled(row.font_size),
                |measure| CaretMeasure {
                    spans: measure.prefix_spans,
                    start: measure.prefix_start,
                    font_size: row.font_size,
                    heading: false,
                    enabled: true,
                    table_cell: true,
                    cell_spans: measure.cell_spans,
                    cell_width: measure.cell_width,
                    cell_alignment: measure.alignment,
                },
            )
        } else if local_cursor > MEASURE_PREFIX_MAX_BYTES {
            // Very long prefixes use the row geometry to avoid re-laying out
            // the whole line per key.
            CaretMeasure::disabled(row.font_size)
        } else {
            let line = row.line_for_local(local_cursor);
            let marker_local = local_cursor
                .saturating_add(
                    state
                        .preedit_preview
                        .as_ref()
                        .map_or(0, |preview| preview.text.len()),
                )
                .min(row.text.len());
            let visible = visible_markers_for_row(
                layout,
                row,
                caret_row,
                caret_row,
                marker_local,
                &selection,
            );
            let visual = row.visual_line(line);
            let syntax_segments = state.rows_model.syntax_segments_for_row(layout, caret_row);
            CaretMeasure {
                spans: ui_spans_for_range_with_syntax(
                    &row,
                    visual.start..local_cursor,
                    &visible,
                    &syntax_segments,
                ),
                start: row.visible_text_start(&visible, line),
                font_size: row.font_size,
                heading: matches!(row.kind, RowKind::Heading(_)),
                enabled: true,
                table_cell: false,
                cell_spans: Vec::new(),
                cell_width: 0.0,
                cell_alignment: 0,
            }
        }
    };

    ui.set_caret_row(visual as i32);
    ui.set_caret_table_index(caret_table_index);
    ui.set_caret_x(caret_x);
    ui.set_measure_prefix_spans(ModelRc::new(VecModel::from(measure.spans)));
    ui.set_measure_prefix_start(measure.start);
    ui.set_measure_prefix_font_size(measure.font_size);
    ui.set_measure_prefix_heading(measure.heading);
    ui.set_measure_prefix_table_cell(measure.table_cell);
    ui.set_measure_cell_spans(ModelRc::new(VecModel::from(measure.cell_spans)));
    ui.set_measure_cell_width(measure.cell_width);
    ui.set_measure_cell_alignment(measure.cell_alignment);
    ui.set_measure_prefix_enabled(measure.enabled);
    ui.set_caret_y(caret_y);
    ui.set_caret_row_top(caret_row_top);
    ui.set_caret_height(caret_height);
    ui.set_caret_visible(caret_visible);
    if matches!(mode, CaretSyncMode::Full) {
        // Keep the pressed row in the instantiated viewport for the whole
        // gesture; only a released drag reveals the final caret. A plain
        // click leaves the viewport under the pointer.
        ui.invoke_ensure_caret_visible(caret_y, caret_height);
    }
    ui.invoke_sync_hidden(
        line_text.as_str().into(),
        line_cursor as i32,
        line_anchor as i32,
        readonly,
        offset,
        width,
        height,
        font_size,
    );
    trace_ime_anchor(ui, shared, caret_y);
    super::refresh_outline_active(ui, shared);
    refresh_table_delete_actions(ui, shared);
}

/// Diagnostic for the native IME anchor: compare the average-height caret y
/// (`caret-y + content-y`, the pre-fix hidden-input position) with the row's
/// painted caret y reported by Slint (`caret-viewport-y`, the new position).
/// `delta` is the correction applied to the old formula. Enable with
/// `CHAINNOTE_IME_ANCHOR_TRACE=1`; appended to `target/ime-anchor.log`.
fn trace_ime_anchor(ui: &AppWindow, shared: &Shared, caret_y: f32) {
    if std::env::var_os("CHAINNOTE_IME_ANCHOR_TRACE").is_none() {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(32), move || {
        use std::io::Write as _;
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
            return;
        }
        let virtual_viewport_y = caret_y + ui.get_editor_scroll_y();
        let actual_viewport_y = ui.get_caret_viewport_y();
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/ime-anchor.log")
        {
            let _ = writeln!(
                log,
                "row={} virtual={:.2} actual={:.2} delta={:.2}",
                ui.get_caret_row(),
                virtual_viewport_y,
                actual_viewport_y,
                actual_viewport_y - virtual_viewport_y
            );
        }
    });
}

fn refresh_table_delete_actions(ui: &AppWindow, shared: &Shared) {
    let (row_enabled, column_enabled) = {
        let controller = shared.tabs.borrow();
        if controller.view_mode() != ViewMode::Wysiwyg || controller.is_read_only() {
            (false, false)
        } else {
            let cursor = controller.cursor();
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().map_or((false, false), |layout| {
                table_delete_actions_at(layout, cursor)
            })
        }
    };
    ui.set_table_delete_row_enabled(row_enabled);
    ui.set_table_delete_column_enabled(column_enabled);
}

/// Whether the caret row/column offers the table delete menu commands.
fn table_delete_actions_at(layout: &WysiwygLayout, cursor: usize) -> (bool, bool) {
    if layout.rows.is_empty() {
        return (false, false);
    }
    let row = layout.row(layout.row_for_offset(cursor));
    let Some(info) = row.table.as_ref() else {
        return (false, false);
    };
    let in_cell = row.table_cell_at_offset(cursor).is_some();
    (
        in_cell && info.kind() == markdown::TableRowKind::Body,
        in_cell && info.kind() != markdown::TableRowKind::Delimiter && info.grid.column_count > 1,
    )
}

/// Update only the rows whose selection geometry changed.
pub(crate) fn update_selection(shared: &Shared) {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    state
        .rows_model
        .update(selection, (caret_row, caret_local), &[]);
}

/// Dismiss the inline `[text](...)` destination suggestion popup.
pub(crate) fn hide_inline_link_completion(ui: &AppWindow, shared: &Shared) {
    let had = shared.wysiwyg.borrow_mut().inline_link.take().is_some();
    if had || shared.inline_link_model.row_count() > 0 {
        shared.inline_link_model.set_vec(Vec::new());
    }
    ui.set_inline_link_cursor(0);
}

fn inline_link_visible(shared: &Shared) -> bool {
    shared
        .wysiwyg
        .borrow()
        .inline_link
        .as_ref()
        .is_some_and(|completion| !completion.choices().is_empty())
}

fn first_linkable(entries: &[LinkHeadingEntry]) -> i32 {
    entries.iter().position(|entry| entry.linkable).unwrap_or(0) as i32
}

fn link_heading_entry(heading: &analysis::HeadingAnchor, prefix: &str) -> LinkHeadingEntry {
    LinkHeadingEntry {
        text: heading.text.as_str().into(),
        destination: format!("{prefix}#{}", heading.id).into(),
        level: i32::from(heading.level),
        directory: false,
        linkable: true,
    }
}

fn link_candidate_for_path(
    path: PathBuf,
    is_dir: bool,
    from_dir: Option<&Path>,
    show_folder_notes: bool,
) -> Option<FileCandidate> {
    if is_dir {
        if !path.is_dir() || path.file_name().and_then(|name| name.to_str()).is_none() {
            return None;
        }
    } else if !path.is_file()
        || path.file_name().and_then(|name| name.to_str()).is_none()
        || (!show_folder_notes && folder_tree::folder_node_for_document(&path).is_some())
    {
        return None;
    }
    let raw = from_dir
        .and_then(|directory| local_path::relative_path_text(directory, &path))
        .unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"));
    let destination = if is_dir {
        format!("{}/", local_path::encode_destination(&raw))
    } else {
        local_path::encode_destination(&raw)
    };
    let title = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| node_title::node_title(name, is_dir))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| raw.clone());
    let absolute = path.to_string_lossy().replace('\\', "/");
    let haystack = format!("{raw} {title}").to_lowercase();
    let linkable = true;
    Some(FileCandidate {
        path,
        entry: LinkHeadingEntry {
            text: title.into(),
            destination: destination.into(),
            level: 1,
            directory: is_dir,
            linkable,
        },
        haystack,
        absolute: absolute.to_lowercase(),
    })
}

/// Collect local Markdown files that can be linked from the active document.
///
/// Sources are the open workspace (recursively, bounded), the current document
/// directory when no workspace is open, all open tabs, and recent files. Open
/// tabs win by path identity, so an unsaved virtual note is not suggested
/// unless it exists on disk.
fn link_file_candidates(shared: &Shared, document_path: Option<&Path>) -> Vec<FileCandidate> {
    let mut paths: Vec<(PathBuf, bool)> = Vec::new();
    let workspace_root = shared.folder.borrow().root().map(Path::to_path_buf);
    if let Some(root) = workspace_root.as_deref() {
        paths.extend(folder_tree::collect_link_entries(
            root,
            MAX_LINK_FILE_CANDIDATES,
        ));
    }
    if let Some(directory) = document_path.and_then(Path::parent)
        && workspace_root
            .as_deref()
            .is_none_or(|root| !paths::is_within(directory, root))
    {
        paths.extend(folder_tree::collect_link_entries(
            directory,
            MAX_LINK_FILE_CANDIDATES,
        ));
    }
    {
        let tabs = shared.tabs.borrow();
        for tab in tabs.tabs() {
            if let Some(path) = tab.controller().path() {
                paths.push((path.to_path_buf(), false));
            }
        }
        paths.extend(
            tabs.recent_files()
                .iter()
                .cloned()
                .map(|path| (path, false)),
        );
    }

    let show_folder_notes = shared.settings.borrow().workspace.show_folder_notes;
    let current_key = document_path.map(paths::path_key);
    let current_dir_key = document_path.and_then(Path::parent).map(paths::path_key);
    let from_dir = document_path.and_then(Path::parent);
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for (path, is_dir) in paths {
        let key = paths::path_key(&path);
        if (is_dir && current_dir_key.as_ref() == Some(&key))
            || (!is_dir && current_key.as_ref() == Some(&key))
            || !seen.insert(key)
        {
            continue;
        }
        if let Some(candidate) = link_candidate_for_path(path, is_dir, from_dir, show_folder_notes)
        {
            candidates.push(candidate);
        }
    }
    candidates.sort_by_key(|candidate| {
        (
            !candidate.entry.directory,
            candidate.entry.destination.to_lowercase(),
        )
    });
    candidates
}

/// Resolve a query ending in `/` to the directory whose **direct** Markdown
/// files should be listed. Relative paths are resolved against the active
/// document so `../` means the parent directory.
fn file_query_directory(document_path: Option<&Path>, query: &str) -> Option<PathBuf> {
    let normalized = query.replace('\\', "/");
    if !normalized.ends_with('/') {
        return None;
    }
    let trimmed = normalized.trim_end_matches('/');
    if trimmed.is_empty() {
        return normalized.starts_with('/').then(|| PathBuf::from("/"));
    }
    let directory = PathBuf::from(trimmed);
    if directory.is_absolute() {
        return Some(local_path::normalize_lexical(&directory));
    }
    let base = document_path?.parent()?;
    Some(local_path::normalize_lexical(&base.join(directory)))
}

fn filter_file_candidates(
    candidates: &[FileCandidate],
    query: &str,
    document_path: Option<&Path>,
) -> Vec<LinkHeadingEntry> {
    let query = local_path::percent_decode(query).unwrap_or_else(|| query.to_owned());
    let normalized = query.replace('\\', "/");
    let directory = file_query_directory(document_path, &normalized);
    let query = normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .to_lowercase();
    if let Some(directory) = directory {
        let directory = paths::path_key(&directory);
        return candidates
            .iter()
            .filter(|candidate| {
                candidate
                    .path
                    .parent()
                    .is_some_and(|parent| paths::path_key(parent) == directory)
            })
            .take(MAX_LINK_FILE_SUGGESTIONS)
            .map(|candidate| candidate.entry.clone())
            .collect();
    }
    let absolute_query = query.starts_with('/') || local_path::is_windows_drive_path(&query);
    candidates
        .iter()
        .filter(|candidate| {
            query.is_empty()
                || if absolute_query {
                    candidate.absolute.contains(&query)
                } else {
                    candidate.haystack.contains(&query)
                }
        })
        .take(MAX_LINK_FILE_SUGGESTIONS)
        .map(|candidate| candidate.entry.clone())
        .collect()
}

/// Add direct files from a directory query (`../`, `notes/`, ...) to the
/// candidate cache so later typing in that directory still has suggestions.
fn add_directory_candidates(
    document_path: Option<&Path>,
    query: &str,
    show_folder_notes: bool,
    candidates: &mut Vec<FileCandidate>,
) {
    let query = local_path::percent_decode(query).unwrap_or_else(|| query.to_owned());
    let Some(directory) = file_query_directory(document_path, &query) else {
        return;
    };
    let from_dir = document_path.and_then(Path::parent);
    let current_key = document_path.map(paths::path_key);
    let current_dir_key = document_path.and_then(Path::parent).map(paths::path_key);
    let mut seen: HashSet<PathBuf> = candidates
        .iter()
        .map(|candidate| paths::path_key(&candidate.path))
        .collect();
    for (path, is_dir) in
        folder_tree::collect_link_entries_in_dir(&directory, MAX_LINK_FILE_CANDIDATES)
    {
        let key = paths::path_key(&path);
        if (is_dir && current_dir_key.as_ref() == Some(&key))
            || (!is_dir && current_key.as_ref() == Some(&key))
            || !seen.insert(key)
        {
            continue;
        }
        if let Some(candidate) = link_candidate_for_path(path, is_dir, from_dir, show_folder_notes)
        {
            candidates.push(candidate);
        }
    }
    candidates.sort_by_key(|candidate| {
        (
            !candidate.entry.directory,
            candidate.entry.destination.to_lowercase(),
        )
    });
}

/// Resolve a manual link destination prefix to a heading-suggestion target.
///
/// `Some(None)` means the current document; `Some(Some(path))` means an
/// existing Markdown file; `None` means the prefix is not a usable local
/// Markdown target.
fn resolve_suggestion_target(
    document_path: Option<&Path>,
    path_part: &str,
) -> Option<Option<PathBuf>> {
    if path_part.is_empty() {
        return Some(None);
    }
    link_service::resolve_local_link(document_path, path_part)
        .ok()
        .map(|resolved| Some(resolved.path))
}

/// Load heading anchors for the current document or another Markdown file.
///
/// Open tabs win over disk so unsaved heading edits in another tab are
/// reflected immediately. Unreadable/invalid targets simply produce no
/// suggestions; opening the link still reports the normal typed error later.
fn headings_for_target(
    shared: &Shared,
    target: Option<&Path>,
) -> Option<Vec<analysis::HeadingAnchor>> {
    let tabs = shared.tabs.borrow();
    if let Some(path) = target {
        let key = paths::path_key(path);
        if let Some(tab) = tabs.tabs().iter().find(|tab| {
            tab.controller()
                .path()
                .is_some_and(|path| paths::path_key(path) == key)
        }) {
            return Some(analysis::heading_anchors(&markdown::parse(
                tab.controller().document().text(),
            )));
        }
    } else {
        return Some(analysis::heading_anchors(&markdown::parse(
            tabs.active().document().text(),
        )));
    }
    drop(tabs);
    let content = file_service::read(target?).ok()?;
    Some(analysis::heading_anchors(&markdown::parse(&content.text)))
}

/// Refresh inline destination suggestions from the current caret.
///
/// Links and images share the same local file/directory suggestions. For a
/// link destination, the prefix before `#` selects a heading source: empty
/// means the current document, a local Markdown path means that target (open
/// tab first, then disk). Image destinations have no heading fragments, so
/// they never show the heading list. Headings are captured once per
/// target/completion session; typing only filters the captured list.
pub(crate) fn refresh_inline_link_completion(ui: &AppWindow, shared: &Shared) {
    // Keep the source borrowed for the whole scan: copying a 10 MB document on
    // every typed character would defeat the incremental edit path.
    let tabs = shared.tabs.borrow();
    let controller = tabs.active();
    let source = controller.document().text();
    let cursor = controller.cursor();
    let selection = controller.selection();
    if controller.view_mode() != ViewMode::Wysiwyg || !selection.is_empty() {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    }
    let Some(destination_at) = markdown::inline_destination_at(source, cursor) else {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    };
    let range = destination_at.range;
    let image = destination_at.image;
    let destination = source.get(range.clone()).unwrap_or_default();
    if destination.is_empty() {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    }
    let blocked = {
        let state = shared.wysiwyg.borrow();
        if state.preedit_active {
            true
        } else if let Some(layout) = state.layout.as_ref() {
            let row = layout.row(layout.row_for_offset(cursor));
            row.readonly
                || row
                    .spans
                    .iter()
                    .any(|span| span.code && span.range.start <= cursor && cursor <= span.range.end)
        } else {
            true
        }
    };
    if blocked {
        drop(tabs);
        hide_inline_link_completion(ui, shared);
        return;
    }
    let document_path = controller.path().map(Path::to_path_buf);
    let (path_part, fragment) = markdown::split_fragment(destination);
    let entries = if !image && fragment.is_some() {
        let hash = range.start + path_part.len();
        if cursor <= hash {
            drop(tabs);
            hide_inline_link_completion(ui, shared);
            return;
        }
        let Some(target) = resolve_suggestion_target(document_path.as_deref(), path_part) else {
            drop(tabs);
            hide_inline_link_completion(ui, shared);
            return;
        };
        let raw_query = source
            .get(hash + 1..cursor.min(range.end))
            .unwrap_or_default();
        let query =
            link_service::decode_fragment(raw_query).unwrap_or_else(|_| raw_query.to_owned());
        let cached = {
            let mut state = shared.wysiwyg.borrow_mut();
            match state.inline_link.take() {
                Some(InlineLinkCompletion::Headings {
                    target: cached_target,
                    headings,
                    ..
                }) if cached_target == target => Some(headings),
                _ => None,
            }
        };
        let headings = match cached {
            Some(headings) => headings,
            None => {
                let Some(headings) = headings_for_target(shared, target.as_deref()) else {
                    drop(tabs);
                    hide_inline_link_completion(ui, shared);
                    return;
                };
                headings
            }
        };
        let choices: Vec<LinkHeadingEntry> = headings
            .iter()
            .filter(|heading| analysis::heading_matches(heading, &query))
            .map(|heading| link_heading_entry(heading, path_part))
            .collect();
        let entries = choices.clone();
        shared.wysiwyg.borrow_mut().inline_link = Some(InlineLinkCompletion::Headings {
            replace: range,
            target,
            headings,
            choices,
        });
        entries
    } else {
        if !markdown::classify_link(destination)
            .is_some_and(|target| target.kind == LinkKind::Local)
        {
            drop(tabs);
            hide_inline_link_completion(ui, shared);
            return;
        }
        let raw_query = source
            .get(range.start..cursor.min(range.end))
            .unwrap_or(destination);
        let cached = {
            let mut state = shared.wysiwyg.borrow_mut();
            match state.inline_link.take() {
                Some(InlineLinkCompletion::Files { candidates, .. }) => Some(candidates),
                _ => None,
            }
        };
        let mut candidates =
            cached.unwrap_or_else(|| link_file_candidates(shared, document_path.as_deref()));
        let show_folder_notes = shared.settings.borrow().workspace.show_folder_notes;
        add_directory_candidates(
            document_path.as_deref(),
            raw_query,
            show_folder_notes,
            &mut candidates,
        );
        let choices = filter_file_candidates(&candidates, raw_query, document_path.as_deref());
        let entries = choices.clone();
        shared.wysiwyg.borrow_mut().inline_link = Some(InlineLinkCompletion::Files {
            replace: range,
            candidates,
            choices,
        });
        entries
    };
    drop(tabs);
    let first = first_linkable(&entries);
    shared.inline_link_model.set_vec(entries);
    ui.set_inline_link_cursor(first);
}

fn move_inline_link_cursor(ui: &AppWindow, shared: &Shared, delta: i32) {
    let choices = {
        let state = shared.wysiwyg.borrow();
        state
            .inline_link
            .as_ref()
            .map_or_else(Vec::new, |completion| completion.choices().to_vec())
    };
    if choices.is_empty() {
        return;
    }
    let mut next = ui
        .get_inline_link_cursor()
        .clamp(0, choices.len() as i32 - 1);
    loop {
        next += delta;
        if next < 0 || next >= choices.len() as i32 {
            return;
        }
        if choices[next as usize].linkable {
            ui.set_inline_link_cursor(next);
            return;
        }
    }
}

/// Apply one inline completion row. The destination token is replaced while
/// the surrounding `[text](` / `)` and optional title remain untouched.
pub(crate) fn apply_inline_link_completion(ui: &AppWindow, shared: &Shared, index: i32) {
    let (range, destination, directory) = {
        let state = shared.wysiwyg.borrow();
        let Some(completion) = state.inline_link.as_ref() else {
            return;
        };
        let Some(entry) = completion.choices().get(index.max(0) as usize).cloned() else {
            return;
        };
        if !entry.linkable {
            return;
        }
        (
            completion.replace(),
            entry.destination.to_string(),
            entry.directory,
        )
    };
    let cursor_after = range.start + destination.len();
    apply_range(ui, shared, range, &destination, cursor_after, cursor_after);
    if !directory {
        hide_inline_link_completion(ui, shared);
    }
    ui.invoke_focus_hidden();
}

/// Keyboard commands from the hidden input.
pub(crate) fn handle_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if shared.tabs.borrow().is_closing() || ui.get_unsaved_visible() {
        return true;
    }
    if shared.tabs.borrow().active().is_image() {
        return super::handle_image_tab_key(ui, shared, text, control, shift);
    }
    if ui.get_folder_menu_visible() && text == "\u{1b}" {
        super::dismiss_folder_menu(ui, shared);
        return true;
    }
    if ui.get_context_menu_visible() {
        // Esc backs out of either submenu first, leaving the first-level menu
        // available for another command.
        if text == "\u{1b}"
            && (ui.get_context_format_menu_visible() || ui.get_context_insert_menu_visible())
        {
            ui.set_context_format_menu_visible(false);
            ui.set_context_insert_menu_visible(false);
            ui.invoke_focus_hidden();
            return true;
        }
        ui.set_context_menu_visible(false);
        ui.set_context_format_menu_visible(false);
        ui.set_context_insert_menu_visible(false);
        if text == "\u{1b}" {
            ui.invoke_focus_hidden();
            return true;
        }
    }
    if super::close_search_on_escape(ui, shared, text) {
        return true;
    }
    if inline_link_visible(shared) {
        match text {
            "\u{F700}" => {
                move_inline_link_cursor(ui, shared, -1);
                return true;
            }
            "\u{F701}" => {
                move_inline_link_cursor(ui, shared, 1);
                return true;
            }
            "\u{a}" => {
                apply_inline_link_completion(ui, shared, ui.get_inline_link_cursor());
                return true;
            }
            "\u{1b}" => {
                hide_inline_link_completion(ui, shared);
                return true;
            }
            "\u{9}" if !control && !alt => {
                if !shift {
                    apply_inline_link_completion(ui, shared, ui.get_inline_link_cursor());
                } else {
                    hide_inline_link_completion(ui, shared);
                }
                return true;
            }
            _ => {}
        }
        if control
            || alt
            || matches!(
                text,
                "\u{F702}" | "\u{F703}" | "\u{F729}" | "\u{F72B}" | "\u{F72C}" | "\u{F72D}"
            )
        {
            hide_inline_link_completion(ui, shared);
        }
    }
    // Source mode keeps the application shortcuts it had with the native
    // `TextInput` (Ctrl+N/W select tabs, Ctrl+Shift+K/B fold the workspace,
    // etc.) before the Wysiwyg-specific key handling below.
    if shared.tabs.borrow().view_mode() == ViewMode::Source
        && super::handle_shortcut(ui, shared, text, control, shift)
    {
        return true;
    }
    if control {
        if text == "	" {
            super::switch_tab(ui, shared, shift);
            return true;
        }
        // Ctrl+Shift+Backspace/Delete remove the whole table row/column. A
        // non-table caret falls through to the normal handling below.
        if shift && (text == "\u{8}" || text == "\u{7f}") {
            let handled = if text == "\u{8}" {
                delete_table_row_at_cursor(ui, shared)
            } else {
                delete_table_column_at_cursor(ui, shared)
            };
            if handled {
                return true;
            }
        }
        let lowered = text.to_lowercase();
        if let Some(style) = super::block_shortcut(&lowered, shift) {
            super::apply_block_style(ui, shared, style);
            return true;
        }
        match lowered.as_str() {
            "," if !shift => {
                super::open_settings(ui, shared);
                return true;
            }
            "z" if shift => {
                redo(ui, shared);
                return true;
            }
            "z" => {
                undo(ui, shared);
                return true;
            }
            "y" => {
                redo(ui, shared);
                return true;
            }
            "a" => {
                select_all_at_cursor(ui, shared);
                return true;
            }
            "c" => {
                copy(ui, shared);
                return true;
            }
            "x" if shift => {
                toggle_format(ui, shared, InlineStyle::Strikethrough);
                return true;
            }
            "x" => {
                cut(ui, shared);
                return true;
            }
            "v" => {
                paste(ui, shared);
                return true;
            }
            "f" => {
                super::open_search(ui, shared, false);
                return true;
            }
            "h" => {
                super::open_search(ui, shared, true);
                return true;
            }
            "s" if shift => {
                super::save_as_current(ui, shared);
                return true;
            }
            "s" => {
                super::save_current(ui, shared);
                return true;
            }
            "o" if shift => {
                super::toggle_outline(ui);
                return true;
            }
            "o" => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Open,
                );
                return true;
            }
            "n" => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::New,
                );
                return true;
            }
            "w" if !shift => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Close,
                );
                return true;
            }
            "q" if !shift => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Quit,
                );
                return true;
            }
            "e" if shift => {
                super::toggle_mode(ui, shared);
                return true;
            }
            "e" => {
                toggle_format(ui, shared, InlineStyle::Code);
                return true;
            }
            "b" => {
                toggle_format(ui, shared, InlineStyle::Bold);
                return true;
            }
            "i" => {
                toggle_format(ui, shared, InlineStyle::Italic);
                return true;
            }
            "k" => {
                prepare_link_edit(ui, shared);
                return true;
            }
            "`" => {
                toggle_format(ui, shared, InlineStyle::Code);
                return true;
            }
            _ => {}
        }
        // Ctrl+Insert / Shift+Insert are native clipboard aliases. Slint may
        // report either the key name or a private-use code point depending on
        // the platform backend.
        if !shift && (text == "Insert" || text == "\u{F727}") {
            copy(ui, shared);
            return true;
        }
    }
    if shift && !control && (text == "Insert" || text == "\u{F727}") {
        paste(ui, shared);
        return true;
    }
    if control {
        return match text {
            "\u{F702}" => move_or_select(ui, shared, CaretMotion::WordLeft, shift),
            "\u{F703}" => move_or_select(ui, shared, CaretMotion::WordRight, shift),
            "\u{F729}" => move_or_select(ui, shared, CaretMotion::DocStart, shift),
            "\u{F72B}" => move_or_select(ui, shared, CaretMotion::DocEnd, shift),
            _ => false,
        };
    }
    if alt {
        return false;
    }

    match text {
        "\u{8}" => {
            delete_backward(ui, shared);
            true
        }
        "\u{7f}" => {
            delete_forward(ui, shared);
            true
        }
        "\u{a}" => {
            if !table_enter(ui, shared) {
                insert_newline(ui, shared);
            }
            true
        }
        "\u{1b}" => {
            let cursor = shared.tabs.borrow().cursor();
            shared.tabs.borrow_mut().update_cursor(cursor, cursor);
            finish_selection(ui, shared);
            true
        }
        "\u{9}" => {
            if !move_table_cell(ui, shared, !shift) {
                super::apply_indent(ui, shared, shift);
            }
            true
        }
        "\u{F702}" => move_or_select(ui, shared, CaretMotion::Left, shift),
        "\u{F703}" => move_or_select(ui, shared, CaretMotion::Right, shift),
        "\u{F700}" => move_or_select(ui, shared, CaretMotion::Up, shift),
        "\u{F701}" => move_or_select(ui, shared, CaretMotion::Down, shift),
        "\u{F729}" => move_or_select(ui, shared, CaretMotion::LineStart, shift),
        "\u{F72B}" => move_or_select(ui, shared, CaretMotion::LineEnd, shift),
        "\u{F72C}" => page_move(ui, shared, true, shift),
        "\u{F72D}" => page_move(ui, shared, false, shift),
        _ => {
            if !is_text_input(text) {
                return false;
            }
            if shared.tabs.borrow().selection().is_empty() {
                // Let the hidden native input handle composition/carets.
                false
            } else {
                // Replace a custom cross-line selection with the committed
                // text instead of letting the native line-local input edit
                // only the current line.
                insert_text(ui, shared, text);
                true
            }
        }
    }
}

/// Whether a Slint key event carries committed text rather than a named key.
///
/// Modifier/special keys arrive as control characters (Shift `U+0010`, ShiftR
/// `U+0015`, CapsLock `U+0014`, ...) or the `U+F700..=U+F748` private-use key
/// codes. Replacing a selection with those values inserts a control glyph/tofu
/// box into the document.
fn is_text_input(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|character| {
            !character.is_control() && !matches!(character, '\u{F700}'..='\u{F748}')
        })
}

/// Track the hidden input's IME composition.
///
/// Slint inserts the preedit at the hidden cursor and leaves the selection
/// untouched, so a composition started over selected text would draw the
/// pinyin after that text. A plain single-line selection is first replaced in
/// the real layout by [`start_preedit_preview`]; only fallback cases hide the
/// selected text, move the caret to its start and defer the replacement to the
/// IME commit (restoring the selection when the user cancels).
///
/// Windows delivers `Preedit("")` before `Commit`, so the common path restores
/// the selection and lets [`handle_hidden_edited`] apply the commit with the
/// existing selection branch; platforms that commit straight from a non-empty
/// preedit are handled by the pending branch there.
pub(crate) fn handle_hidden_preedit(ui: &AppWindow, shared: &Shared, preedit: &str) {
    if !preedit.is_empty() {
        hide_inline_link_completion(ui, shared);
    }
    if shared.tabs.borrow().is_read_only() {
        end_preedit_preview(ui, shared);
        let active = {
            let mut state = shared.wysiwyg.borrow_mut();
            std::mem::replace(&mut state.preedit_active, false)
        };
        if active {
            cancel_ime_replacement(shared);
            sync_caret(ui, shared);
        }
        #[cfg(target_os = "linux")]
        super::linux_ime_show_candidates(ui, &[], -1);
        return;
    }
    let active = !preedit.is_empty();
    let was_active = {
        let mut state = shared.wysiwyg.borrow_mut();
        std::mem::replace(&mut state.preedit_active, active)
    };
    if !active {
        end_preedit_preview(ui, shared);
        if was_active {
            end_ime_replacement(ui, shared);
        }
        return;
    }
    if shared.wysiwyg.borrow().preedit_preview.is_some() {
        update_preedit_preview(ui, shared, preedit);
        return;
    }
    // An overlay composition is already active; the hidden input owns the
    // preedit text and no layout edit is needed until it ends.
    if shared.wysiwyg.borrow().ime.is_some() {
        return;
    }
    // Retry the inline path even when a previous update was active: a rebuild
    // can drop the preview while the composition is still running, and the
    // next preedit update should restore it from the real selection.
    if start_preedit_preview(ui, shared, preedit) {
        return;
    }
    begin_ime_replacement(ui, shared);
}

/// Preedit arriving from the built-in fcitx5 client on Wayland.
///
/// The platform path receives preedit through the hidden `TextInput`; the
/// client-side bridge has no platform preedit, so the visible overlay text is
/// supplied here. The inline preview already inserts the composition into the
/// layout and hides the overlay, so the property stays empty in that case.
#[cfg(target_os = "linux")]
pub(crate) fn handle_client_ime_preedit(ui: &AppWindow, shared: &Shared, preedit: &str) {
    if preedit.is_empty() {
        handle_hidden_preedit(ui, shared, "");
        ui.set_preedit_preview("".into());
        return;
    }
    if shared.tabs.borrow().is_read_only() {
        ui.set_preedit_preview("".into());
        return;
    }
    handle_hidden_preedit(ui, shared, preedit);
    if ui.get_preedit_inline() {
        ui.set_preedit_preview("".into());
    } else {
        ui.set_preedit_preview(preedit.into());
    }
}

/// Commit arriving from the built-in fcitx5 client for text the hidden input
/// cannot accept as one key event (newlines and other control characters).
#[cfg(target_os = "linux")]
pub(crate) fn apply_client_ime_commit(ui: &AppWindow, shared: &Shared, text: &str) {
    if text.is_empty() || shared.tabs.borrow().is_read_only() {
        return;
    }
    // Restore the selection and remove any inline composition before inserting.
    handle_hidden_preedit(ui, shared, "");
    ui.set_preedit_preview("".into());
    insert_text(ui, shared, text);
}

/// Overlay fallback: collapse the selection behind the first preedit update
/// when the inline preview cannot replace it (table cells, cross-line or
/// structured selections, rejected layout edits).
fn begin_ime_replacement(ui: &AppWindow, shared: &Shared) {
    if ui.get_suppress_input() {
        return;
    }
    let (selection, cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.anchor(),
        )
    };
    if selection.is_empty() {
        return;
    }
    {
        let state = shared.wysiwyg.borrow();
        if state.ime.is_some() {
            return;
        }
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        // Rectangular table selections are cleared by Delete, not replaced by
        // typed text; keep the old behavior for them and for read-only rows.
        let row_index = layout.row_for_offset(selection.start);
        let table_rectangle = (row_index < layout.rows.len())
            && layout
                .row(row_index)
                .table
                .as_ref()
                .and_then(|info| info.grid.cell_selection(&selection))
                .is_some();
        if table_rectangle || !layout.is_editable_range(&selection) {
            return;
        }
    }
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.ime = Some(ImeReplacement {
            selection: selection.clone(),
            restore: (cursor, anchor),
        });
        state.rows_model.set_ime_selection(Some(selection.clone()));
    }
    shared
        .tabs
        .borrow_mut()
        .update_cursor(selection.start, selection.start);
    sync_caret(ui, shared);
}

/// Put the selection back when the composition ended without committing text
/// (Esc/cancel), or when the platform reports the end before the commit.
fn end_ime_replacement(ui: &AppWindow, shared: &Shared) {
    let pending = shared.wysiwyg.borrow_mut().ime.take();
    let Some(pending) = pending else {
        return;
    };
    shared.wysiwyg.borrow().rows_model.set_ime_selection(None);
    let still_at_start = {
        let controller = shared.tabs.borrow();
        controller.cursor() == pending.selection.start
            && controller.anchor() == pending.selection.start
    };
    if still_at_start {
        let (cursor, anchor) = pending.restore;
        shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    }
    sync_caret(ui, shared);
}

/// Reset the built-in fcitx5 interface when the editor cancels a composition
/// through a pointer gesture or mode switch. The platform IME path is not
/// affected: `composing` is only set by the client-side bridge.
#[cfg(target_os = "linux")]
fn reset_client_ime(shared: &Shared) {
    if !shared.ime.composing.get() {
        return;
    }
    if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
        client.reset();
    }
    shared.ime.composing.set(false);
}

/// Drop a pending IME replacement without restoring the old selection, e.g.
/// when a pointer gesture moves the caret during a composition.
fn cancel_ime_replacement(shared: &Shared) {
    let mut state = shared.wysiwyg.borrow_mut();
    if state.ime.take().is_some() {
        state.rows_model.set_ime_selection(None);
    }
    drop(state);
    #[cfg(target_os = "linux")]
    reset_client_ime(shared);
}

/// Insert the composition into a temporary layout so it wraps and shifts the
/// following text like real document text. Collapsed compositions and plain
/// single-visual-line selections take this path; table cells, cross-line
/// selections and edits that `apply_local_edit` rejects keep the overlay
/// fallback.
fn start_preedit_preview(ui: &AppWindow, shared: &Shared, preedit: &str) -> bool {
    if ui.get_suppress_input() {
        return false;
    }
    let (selection, cursor, anchor, document_read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.anchor(),
            controller.is_read_only(),
        )
    };
    if document_read_only {
        return false;
    }
    let replacing_selection = !selection.is_empty();
    let mut selected_text = String::new();
    if replacing_selection {
        // Rectangular table selections are cleared by Delete, not replaced by
        // typed text; keep the overlay for them and read-only rows.
        let supported = {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return false;
            };
            let row_index = layout.row_for_offset(selection.start);
            let table_rectangle = (row_index < layout.rows.len())
                && layout
                    .row(row_index)
                    .table
                    .as_ref()
                    .and_then(|info| info.grid.cell_selection(&selection))
                    .is_some();
            !table_rectangle
                && layout.is_editable_range(&selection)
                && layout.supports_preview_replacement(&selection)
        };
        if !supported {
            return false;
        }
        // The preview removes the selected text from the layout, so the
        // caret must move to its start exactly like the overlay fallback.
        selected_text = shared
            .tabs
            .borrow()
            .document()
            .text()
            .get(selection.clone())
            .unwrap_or_default()
            .to_owned();
        shared
            .tabs
            .borrow_mut()
            .update_cursor(selection.start, selection.start);
    } else if cursor != anchor {
        return false;
    }
    // The first composition after launch can arrive before the debounced
    // viewport rewrap. Capture the line after the current wrap is applied so
    // the preview edit does not immediately trigger a width rewrap and fall
    // back to the overlay.
    refresh_active_wrap(ui, shared);
    let preview_offset = if replacing_selection {
        selection.start
    } else {
        cursor
    };
    let preview = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .filter(|layout| !layout.is_read_only())
            .and_then(|layout| capture_preedit_preview(layout, preview_offset))
    };
    let Some(preview) = preview else {
        if replacing_selection {
            shared.tabs.borrow_mut().update_cursor(cursor, anchor);
            sync_caret(ui, shared);
        }
        return false;
    };
    let start = preview.start;
    let replaced = if replacing_selection {
        selection.clone()
    } else {
        start..start
    };
    if apply_preedit_layout_edit(ui, shared, replaced, preedit).is_none() {
        if replacing_selection {
            // Restore the user's selection before the overlay fallback tries
            // the same composition again.
            shared.tabs.borrow_mut().update_cursor(cursor, anchor);
            sync_caret(ui, shared);
        }
        return false;
    }
    let mut preview = preview;
    preview.text = preedit.to_owned();
    if replacing_selection {
        preview.replaced = selection.clone();
        preview.replaced_text = selected_text;
        preview.restore = Some((cursor, anchor));
    }
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.preedit_preview = Some(preview);
        state
            .rows_model
            .set_preedit(Some(start..start + preedit.len()));
    }
    ui.set_preedit_inline(true);
    sync_caret(ui, shared);
    true
}

/// Capture the hidden input state before the preview layout is mutated.
fn capture_preedit_preview(layout: &WysiwygLayout, cursor: usize) -> Option<PreeditPreview> {
    let position = layout.caret_position(cursor)?;
    let row = layout.rows.get(position.row)?;
    // Table and image rows have their own renderers (cell grid / fixed-height
    // image source), so composition text uses the overlay fallback there.
    if row.table.is_some() || row.readonly || row.image.is_some() {
        return None;
    }
    let visual = row.visual_line(position.line);
    let line_text = row.text.get(visual.start..visual.end)?.to_owned();
    let line_cursor = position
        .local
        .saturating_sub(visual.start)
        .min(line_text.len());
    Some(PreeditPreview {
        text: String::new(),
        replaced: cursor..cursor,
        replaced_text: String::new(),
        restore: None,
        start: cursor,
        hidden_line_text: line_text,
        hidden_line_start: row.source_start() + visual.start,
        hidden_line_cursor: line_cursor,
        hidden_line_anchor: line_cursor,
        hidden_offset: row.column_in_line(position.local) * row.char_width(),
        hidden_width: row.column_in_line(visual.end) * row.char_width() + 240.0,
        hidden_height: row.line_height,
        hidden_font_size: row.font_size,
    })
}

/// Apply one temporary layout edit for the inline composition.
fn apply_preedit_layout_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
) -> Option<LayoutEdit> {
    let (selection, caret) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let mut layout = state.layout.take()?;
    state.rows_model.detach_layout();
    let Some(edit) = Rc::make_mut(&mut layout).apply_local_preedit(range, replacement) else {
        state.rows_model.update_layout_keep_syntax(layout.clone());
        state.layout = Some(layout);
        return None;
    };
    let caret_position = layout
        .caret_position(caret)
        .map_or((0, 0), |position| (position.row, position.local));
    let content_width = layout.ui_content_width();
    state
        .rows_model
        .update_layout_after_edit(layout.clone(), edit.row);
    state
        .rows_model
        .notify_local_edit(edit.clone(), &[], None, selection, caret_position);
    state.layout = Some(layout);
    drop(state);
    publish_layout_geometry(ui, shared, content_width);
    Some(edit)
}

/// Debug probe for the `CHAINNOTE_WYSIWYG_PREEDIT` layout preview.
pub(crate) fn start_debug_preedit(ui: &AppWindow, shared: &Shared, text: &str) {
    if text.is_empty() || shared.wysiwyg.borrow().preedit_preview.is_some() {
        return;
    }
    let _ = start_preedit_preview(ui, shared, text);
}

/// Debug probe: commit the active preview as if the IME inserted `suffix`
/// at the saved hidden line end. Debug tooling only.
pub(crate) fn debug_commit_preedit(ui: &AppWindow, shared: &Shared, suffix: &str) {
    let text = {
        let state = shared.wysiwyg.borrow();
        let Some(preview) = state.preedit_preview.as_ref() else {
            return;
        };
        format!("{}{}", preview.hidden_line_text, suffix)
    };
    handle_hidden_edited(ui, shared, &text);
    ui.set_preedit_preview("".into());
}

/// Update the inline composition after the IME reports a new preedit string.
fn update_preedit_preview(ui: &AppWindow, shared: &Shared, preedit: &str) {
    let (start, old) = {
        let state = shared.wysiwyg.borrow();
        let Some(preview) = state.preedit_preview.as_ref() else {
            return;
        };
        (preview.start, preview.text.clone())
    };
    if old == preedit {
        return;
    }
    let (prefix, suffix) = preedit_diff(&old, preedit);
    let range_start = start + prefix;
    let range_end = start + old.len() - suffix;
    let replacement = &preedit[prefix..preedit.len() - suffix];
    if apply_preedit_layout_edit(ui, shared, range_start..range_end, replacement).is_some() {
        {
            let mut state = shared.wysiwyg.borrow_mut();
            if let Some(preview) = state.preedit_preview.as_mut() {
                preview.text = preedit.to_owned();
            }
            state
                .rows_model
                .set_preedit(Some(start..start + preedit.len()));
        }
        sync_caret(ui, shared);
    } else {
        // The layout edit was rejected (for example, an IME inserted Markdown
        // syntax). The helper restored the previous preview, so remove that
        // preview too and fall back to the overlay for the rest of this
        // composition. A selection preview restored the real selection above;
        // collapse it again so the overlay starts at the same anchor.
        end_preedit_preview(ui, shared);
        begin_ime_replacement(ui, shared);
    }
}

/// Remove the temporary composition text without touching the hidden input.
///
/// Returns `Some(true)` when the layout was restored in place, `Some(false)`
/// when a full rebuild was needed, and `None` when no preview was active.
/// Commit calls this before reading the line so the hidden input's old text is
/// not re-synchronized in the middle of Slint's edit callback.
fn take_preedit_preview(ui: &AppWindow, shared: &Shared) -> Option<(PreeditPreview, bool)> {
    let preview = shared.wysiwyg.borrow_mut().preedit_preview.take();
    let Some(preview) = preview else {
        ui.set_preedit_inline(false);
        return None;
    };
    let range = preview.start..preview.start + preview.text.len();
    let restored =
        apply_preedit_layout_edit(ui, shared, range, preview.replaced_text.as_str()).is_some();
    shared.wysiwyg.borrow().rows_model.set_preedit(None);
    ui.set_preedit_inline(false);
    // A selection preview collapsed the controller caret at composition start.
    // Restore the real selection before commit/cancel reads it, and before a
    // rebuild so the rebuilt layout includes the selection again.
    if let Some((cursor, anchor)) = preview.restore {
        shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    }
    if !restored {
        // The reverse edit failed; rebuild from the unchanged controller
        // document instead of leaving preview bytes in the layout.
        rebuild(ui, shared);
    }
    Some((preview, restored))
}

fn remove_preedit_preview_layout(ui: &AppWindow, shared: &Shared) -> Option<bool> {
    take_preedit_preview(ui, shared).map(|(_, restored)| restored)
}

/// Remove the temporary composition text and restore the real layout.
fn end_preedit_preview(ui: &AppWindow, shared: &Shared) {
    match remove_preedit_preview_layout(ui, shared) {
        Some(true) => sync_caret(ui, shared),
        Some(false) => {}
        None => ui.set_preedit_inline(false),
    }
}

/// End an inline composition before a pointer action and map an offset from
/// the preview layout back to the unchanged document.
fn end_preedit_preview_for_offset(ui: &AppWindow, shared: &Shared, offset: usize) -> usize {
    #[cfg(target_os = "linux")]
    if shared.ime.composing.get() {
        reset_client_ime(shared);
        super::linux_ime_show_candidates(ui, &[], -1);
    }
    let mapped = {
        let state = shared.wysiwyg.borrow();
        state.preedit_preview.as_ref().map_or(offset, |preview| {
            let end = preview.start + preview.text.len();
            if offset <= preview.start {
                offset
            } else if offset >= end {
                offset - preview.text.len() + preview.replaced.len()
            } else {
                preview.start
            }
        })
    };
    if shared.wysiwyg.borrow().preedit_preview.is_some() {
        end_preedit_preview(ui, shared);
    }
    mapped
}

/// Visual line containing a source offset in the current layout.
fn visual_for_source_offset(shared: &Shared, offset: usize) -> Option<usize> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    let row = layout.row_for_offset(offset);
    let info = layout.rows.get(row)?;
    Some(info.visual_start() + info.line_for_local(offset.saturating_sub(info.source_start())))
}

/// Common UTF-8 prefix/suffix lengths for one preedit replacement.
///
/// Preedit updates usually append one letter or delete the last one, but some
/// IMEs replace the whole composition while the user picks candidates. The
/// common prefix/suffix keeps every update a single local layout edit.
fn preedit_diff(old: &str, new: &str) -> (usize, usize) {
    let mut prefix = 0;
    for ((index, old_char), (_, new_char)) in old.char_indices().zip(new.char_indices()) {
        if old_char != new_char {
            break;
        }
        prefix = index + old_char.len_utf8();
    }
    let old_rest = old.get(prefix..).unwrap_or_default();
    let new_rest = new.get(prefix..).unwrap_or_default();
    let mut suffix = 0;
    for ((index, old_char), (_, new_char)) in old_rest
        .char_indices()
        .rev()
        .zip(new_rest.char_indices().rev())
    {
        if old_char != new_char {
            break;
        }
        suffix = old_rest.len() - index;
    }
    (prefix, suffix)
}

/// Text committed by the hidden input over `start..end` of its old line.
///
/// The hidden input only edits the visual line under the caret, so its text
/// before the commit was `line_text` with `start..end` selected and the commit
/// sits between the unchanged prefix and suffix. A minimal diff cannot be used
/// here: selecting `间` and committing `时间` reports only `时` as inserted,
/// because the trailing `间` matches the selected text that is about to be
/// removed, and replacing the selection with that fragment would drop the
/// committed `间`.
fn ime_commit_text(line_text: &str, new_text: &str, start: usize, end: usize) -> Option<String> {
    let start = clamp_to_char_boundary(line_text, start);
    let end = clamp_to_char_boundary(line_text, end);
    let (start, end) = if start <= end {
        (start, end)
    } else {
        (end, start)
    };
    let prefix = line_text.get(..start)?;
    let suffix = line_text.get(end..)?;
    if !new_text.starts_with(prefix) || !new_text.ends_with(suffix) {
        return None;
    }
    let new_end = new_text.len().checked_sub(suffix.len())?;
    (new_end >= start).then(|| new_text[start..new_end].to_owned())
}

/// Text that replaces `selection` when the hidden input commits `new_text`.
///
/// `selection` is the document selection the composition started over and
/// `line_start` is the document offset of the hidden input's visual line. A
/// collapsed selection at either endpoint resolves the pending-composition
/// path, where the native input inserted at its collapsed caret.
fn ime_selection_replacement(
    line_text: &str,
    new_text: &str,
    line_start: usize,
    selection: &Range<usize>,
) -> Option<String> {
    let start = clamp_to_char_boundary(line_text, selection.start.saturating_sub(line_start));
    let end = clamp_to_char_boundary(line_text, selection.end.saturating_sub(line_start));
    ime_commit_text(line_text, new_text, start, end)
}

/// Apply the hidden input's line text to the controller.
pub(crate) fn handle_hidden_edited(ui: &AppWindow, shared: &Shared, text: &str) {
    // A commit replaces any client-side composition overlay. The platform path
    // leaves this property empty, so clearing is harmless there.
    ui.set_preedit_preview("".into());
    if shared.tabs.borrow().is_read_only() {
        // A read-only hidden input should never emit `edited`, but a stale
        // platform callback must not bypass the controller guard.
        remove_preedit_preview_layout(ui, shared);
        sync_caret(ui, shared);
        return;
    }
    // Some platforms commit straight from a non-empty preedit; restore the
    // real layout before reading the line the commit applies to. Do not
    // re-sync the hidden input in the middle of its own edit callback.
    let removed_preview = take_preedit_preview(ui, shared);
    shared.wysiwyg.borrow_mut().preedit_active = false;
    let (selection, cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.anchor(),
        )
    };
    if ui.get_suppress_input() {
        return;
    }
    if !selection.is_empty() {
        let table_rectangle = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().is_some_and(|layout| {
                let row_index = layout.row_for_offset(selection.start);
                row_index < layout.rows.len()
                    && layout.rows[row_index]
                        .table
                        .as_ref()
                        .and_then(|info| info.grid.cell_selection(&selection))
                        .is_some()
            })
        };
        if table_rectangle {
            sync_caret(ui, shared);
            return;
        }
    }

    let (line_start, line_text, readonly, table_cell) =
        if let Some((preview, _)) = removed_preview.as_ref() {
            // The inline preview may have re-wrapped the row, so the layout's
            // current visual line no longer necessarily matches the hidden
            // input's line. The preview captured the original line before the
            // insertion; use its offsets for the commit diff.
            (
                preview.hidden_line_start,
                preview.hidden_line_text.clone(),
                false,
                false,
            )
        } else {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return;
            };
            let Some(position) = layout.caret_position(cursor) else {
                return;
            };
            let row = layout.row(position.row);
            let table_values = if row
                .table
                .as_ref()
                .is_some_and(|info| info.kind() != markdown::TableRowKind::Delimiter)
                && let Some(input) = table_cell_input(row, row.source_start() + position.local)
            {
                Some((
                    input.start,
                    row.text.get(input.range).unwrap_or_default().to_owned(),
                    false,
                    true,
                ))
            } else {
                None
            };
            table_values.unwrap_or_else(|| {
                let visual = row.visual_line(position.line);
                (
                    row.source_start() + visual.start,
                    row.text
                        .get(visual.start..visual.end)
                        .unwrap_or_default()
                        .to_owned(),
                    row.readonly,
                    false,
                )
            })
        };
    if readonly {
        sync_caret(ui, shared);
        return;
    }
    if line_text == text {
        sync_caret(ui, shared);
        return;
    }

    // A selection preview collapsed the hidden input at the composition start,
    // so a platform that commits straight from a non-empty preedit reports the
    // committed bytes inserted at that offset while the real selection is
    // still restored in the controller. Apply the whole original selection
    // once instead of using the normal hidden-line replacement branch.
    if let Some((preview, _)) = removed_preview.as_ref()
        && preview.restore.is_some()
    {
        let selection = preview.replaced.clone();
        let local_start = selection.start.saturating_sub(preview.hidden_line_start);
        let inserted = ime_commit_text(&line_text, text, local_start, local_start)
            .or_else(|| wysiwyg::line_diff(&line_text, text).map(|(_, inserted)| inserted));
        let Some(inserted) = inserted else {
            sync_caret(ui, shared);
            return;
        };
        let cursor_after = selection.start + inserted.len();
        apply_range(ui, shared, selection, &inserted, cursor_after, cursor_after);
        return;
    }

    let sanitized = if table_cell {
        markdown::escape_cell_text(text)
    } else {
        String::new()
    };
    if table_cell && sanitized == line_text {
        sync_caret(ui, shared);
        return;
    }

    // A commit that arrives while no empty-preedit update was seen (platform
    // order differs) replaces the selection the composition started over. The
    // controller is still collapsed there; anything else means the caret moved
    // after the composition started, so the pending state is stale.
    let pending = {
        let mut state = shared.wysiwyg.borrow_mut();
        match state.ime.take() {
            Some(pending)
                if cursor == pending.selection.start && anchor == pending.selection.start =>
            {
                Some(pending)
            }
            Some(_) => {
                state.rows_model.set_ime_selection(None);
                None
            }
            None => None,
        }
    };
    if let Some(pending) = pending {
        shared.wysiwyg.borrow().rows_model.set_ime_selection(None);
        // The platform committed straight from a non-empty preedit; the next
        // composition must be treated as a new one.
        shared.wysiwyg.borrow_mut().preedit_active = false;
        let source = if table_cell { sanitized.as_str() } else { text };
        // The collapsed composition inserts at `selection.start`, so the old
        // hidden selection is empty and the commit is the whole middle slice.
        let collapsed = pending.selection.start..pending.selection.start;
        let inserted = ime_selection_replacement(&line_text, source, line_start, &collapsed)
            .or_else(|| wysiwyg::line_diff(&line_text, source).map(|(_, inserted)| inserted));
        let Some(inserted) = inserted else {
            sync_caret(ui, shared);
            return;
        };
        // Reinstall the original caret/anchor before the edit so history's
        // "selection before" matches what the user actually had selected.
        let (restore_cursor, restore_anchor) = pending.restore;
        shared
            .tabs
            .borrow_mut()
            .update_cursor(restore_cursor, restore_anchor);
        let cursor_after = pending.selection.start + inserted.len();
        apply_range(
            ui,
            shared,
            pending.selection,
            &inserted,
            cursor_after,
            cursor_after,
        );
        return;
    }

    if table_cell {
        let hidden_cursor = clamp_to_char_boundary(text, ui.get_hidden_cursor().max(0) as usize);
        let hidden_anchor = clamp_to_char_boundary(text, ui.get_hidden_anchor().max(0) as usize);
        let cursor_after = line_start + markdown::escape_cell_text(&text[..hidden_cursor]).len();
        let anchor_after = line_start + markdown::escape_cell_text(&text[..hidden_anchor]).len();
        let Some((local_range, replacement)) = wysiwyg::line_diff(&line_text, &sanitized) else {
            sync_caret(ui, shared);
            return;
        };
        let range = line_start + local_range.start..line_start + local_range.end;
        apply_range(ui, shared, range, &replacement, cursor_after, anchor_after);
        return;
    }

    if !selection.is_empty() {
        // The restored hidden selection spans the part of the document
        // selection that falls on this visual line; the commit replaced it.
        let inserted = ime_selection_replacement(&line_text, text, line_start, &selection)
            .or_else(|| wysiwyg::line_diff(&line_text, text).map(|(_, inserted)| inserted));
        let Some(inserted) = inserted else {
            sync_caret(ui, shared);
            return;
        };
        let cursor_after = selection.start + inserted.len();
        apply_range(ui, shared, selection, &inserted, cursor_after, cursor_after);
        return;
    }

    let hidden_cursor = ui.get_hidden_cursor().max(0) as usize;
    let hidden_anchor = ui.get_hidden_anchor().max(0) as usize;
    let cursor_after = line_start + clamp_to_char_boundary(text, hidden_cursor);
    let anchor_after = line_start + clamp_to_char_boundary(text, hidden_anchor);
    let Some((local_range, replacement)) = wysiwyg::line_diff(&line_text, text) else {
        sync_caret(ui, shared);
        return;
    };
    let range = line_start + local_range.start..line_start + local_range.end;
    apply_range(ui, shared, range, &replacement, cursor_after, anchor_after);
}

/// Whether this visual row is the clickable header of the front-matter panel.
///
/// The whole header row toggles the panel, like the reference disclosure row;
/// the chevron is only its visual affordance.
fn metadata_toggle_at(shared: &Shared, visual: usize) -> bool {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    // Blank scroll-past-end rows are not part of the document; a click there
    // must not toggle the leading front-matter card through row 0.
    if visual >= layout.visual_line_count() {
        return false;
    }
    let Some((index, line)) = layout.row_for_visual(visual) else {
        return false;
    };
    if line != 0 || index != 0 {
        return false;
    }
    let Some(row) = layout.rows.get(index) else {
        return false;
    };
    row.kind == RowKind::FrontMatter
        && layout
            .metadata()
            .is_some_and(|metadata| metadata.collapsible())
}

/// Pointer down/click on a row.
pub(crate) fn handle_row_pointer(
    ui: &AppWindow,
    shared: &Shared,
    row: i32,
    x: f32,
    _y: f32,
    shift: bool,
    control: bool,
) {
    hide_inline_link_completion(ui, shared);
    let row = row.max(0) as usize;
    // A press that only opens a link or starts a context gesture must not make
    // the release apply a stale selection scroll.
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
    }
    // The UI arms its window-level drag overlay only for presses that really
    // start a text gesture. Opening a link can replace the tab (and the
    // pressed row) before the button is released.
    ui.set_pointer_press_selects(false);
    if metadata_toggle_at(shared, row) {
        toggle_metadata_card(ui, shared);
        return;
    }
    let Some((offset, readonly)) = row_offset_at(shared, row, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);

    if control
        && let Some(target) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.link_at(offset))
                .cloned()
        }
    {
        open_link(ui, shared, &target);
        return;
    }

    // Primary+Click on `[^label]` jumps to its in-place definition.
    if control
        && let Some(target) = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().and_then(|layout| {
                let label = layout.footnote_reference_label_at(offset)?;
                layout.footnote_definition_offset(label)
            })
        }
    {
        super::jump_to_source_offset(ui, shared, target);
        return;
    }

    // Primary+Click on footnote definition content jumps back to its first
    // citation, matching the badge click and middle-click navigation.
    if control
        && let Some(target) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| footnote_definition_target_at(layout, offset))
        }
    {
        super::jump_to_source_offset(ui, shared, target);
        return;
    }

    // A pointer gesture moves the caret/selection away from the composition
    // anchor; drop the hidden replacement instead of restoring the old
    // selection later.
    cancel_ime_replacement(shared);
    let anchor = if shift {
        shared.tabs.borrow().anchor()
    } else {
        offset
    };
    shared.tabs.borrow_mut().update_cursor(offset, anchor);
    if !readonly {
        super::dismiss_all_errors(shared);
    }
    // Read-only rows already show a persistent "只读占位" badge. Do not open
    // the error strip on click: its layout height would shift the whole
    // document while the user is inspecting a table/front-matter placeholder.
    finish_pointer_selection(ui, shared);
    ui.set_pointer_press_selects(true);
    ui.invoke_focus_hidden();
}

/// Jump from an in-place footnote definition back to its first citation.
///
/// Only the number badge on the definition's first line is clickable without
/// a modifier; a plain click on the `[^label]:` text itself places a caret so
/// the prefix can be edited, while Primary+Click and middle-click on the
/// definition content also jump back. Definitions without a citation keep the
/// plain text cursor and ignore the click.
pub(crate) fn footnote_definition_clicked(ui: &AppWindow, shared: &Shared, visual: i32) {
    let target = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((row, line)) = layout.row_for_visual(visual.max(0) as usize) else {
            return;
        };
        if line != 0 {
            return;
        }
        if row >= layout.rows.len() {
            return;
        }
        let Some(info) = layout.rows[row].footnote.as_ref() else {
            return;
        };
        layout.footnote_reference_offset(&info.label)
    };
    if let Some(target) = target {
        super::jump_to_source_offset(ui, shared, target);
    }
    ui.invoke_focus_hidden();
}

/// Toggle the task checkbox of the visual row clicked in the UI.
///
/// Only the first visual line of a task row owns the checkbox. The handler
/// preserves the document caret and viewport, then funnels the marker edit
/// through the controller so it shares history and the Wysiwyg readonly guard.
/// Keeping the viewport is important when the old caret is off-screen: a
/// deferred caret-visibility pass would jump away from the clicked task.
pub(crate) fn toggle_task_at_visual(ui: &AppWindow, shared: &Shared, visual: i32) {
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
    }
    if shared.tabs.borrow().is_read_only() {
        ui.invoke_focus_hidden();
        return;
    }
    let visual = visual.max(0) as usize;
    let offset = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((row, line)) = layout.row_for_visual(visual) else {
            return;
        };
        if line != 0 {
            return;
        }
        layout.row(row).source_start()
    };
    let changed = shared.tabs.borrow_mut().toggle_task_at(offset);
    if changed {
        after_task_toggle(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_hidden();
}

/// Toggle the task row captured by the context menu.
pub(crate) fn toggle_context_task(ui: &AppWindow, shared: &Shared) {
    let visual =
        current_context_target(shared).and_then(|target| target.task.map(|_| target.visual));
    close_context_menu(ui);
    if let Some(visual) = visual {
        toggle_task_at_visual(ui, shared, visual.min(i32::MAX as usize) as i32);
    }
}

fn table_line_start_at_visual(shared: &Shared, visual: usize) -> Option<usize> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    let (row, _) = layout.row_for_visual(visual)?;
    let row = layout.rows.get(row)?;
    row.table.as_ref()?;
    Some(row.source_start())
}

/// Quick "add row" from a rendered table row.
pub(crate) fn add_table_row(ui: &AppWindow, shared: &Shared, visual: i32) {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return;
    }
    let Some(line_start) = table_line_start_at_visual(shared, visual.max(0) as usize) else {
        return;
    };
    let source = shared.tabs.borrow().document().text().to_owned();
    let edit = table_grid_for_line(&source, line_start).and_then(|grid| {
        let row = grid.row_for_line_start(line_start)?;
        markdown::insert_row(&source, &grid, row)
    });
    if let Some(edit) = edit {
        apply_table_edit(ui, shared, edit);
    }
}

/// Quick "add column" from a rendered table header. The column is appended at
/// the right edge of the table.
pub(crate) fn add_table_column(ui: &AppWindow, shared: &Shared, visual: i32) {
    add_table_column_at(ui, shared, visual, usize::MAX);
}

/// Insert an empty column after `column` from a rendered table row.
pub(crate) fn add_table_column_at(ui: &AppWindow, shared: &Shared, visual: i32, column: usize) {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return;
    }
    let Some(line_start) = table_line_start_at_visual(shared, visual.max(0) as usize) else {
        return;
    };
    let source = shared.tabs.borrow().document().text().to_owned();
    let edit = table_grid_for_line(&source, line_start)
        .and_then(|grid| markdown::insert_column(&source, &grid, column));
    if let Some(edit) = edit {
        apply_table_edit(ui, shared, edit);
    }
}

/// Delete the table row containing the caret (`Ctrl+Shift+Backspace`).
pub(crate) fn delete_table_row_at_cursor(ui: &AppWindow, shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    delete_table_row_at_offset(ui, shared, cursor)
}

fn delete_table_row_at_offset(ui: &AppWindow, shared: &Shared, offset: usize) -> bool {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return false;
    }
    let line_start = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if layout.rows.is_empty() {
            return false;
        }
        let row = layout.row(layout.row_for_offset(offset));
        if row.table.is_none() {
            return false;
        }
        row.source_start()
    };
    delete_table_row_at_line(ui, shared, line_start)
}

fn delete_table_row_at_line(ui: &AppWindow, shared: &Shared, line_start: usize) -> bool {
    let source = shared.tabs.borrow().document().text().to_owned();
    let Some(grid) = table_grid_for_line(&source, line_start) else {
        return false;
    };
    let Some(row) = grid.row_for_line_start(line_start) else {
        return false;
    };
    match markdown::remove_row(&source, &grid, row) {
        Some(edit) => {
            apply_table_edit(ui, shared, edit);
            true
        }
        None => {
            table_error(
                ui,
                shared,
                i18n::tr(
                    "Table header/separator rows cannot be deleted; delete body rows or switch to Source.",
                ),
            );
            true
        }
    }
}

/// Delete the table column containing the caret (`Ctrl+Shift+Delete`).
pub(crate) fn delete_table_column_at_cursor(ui: &AppWindow, shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    delete_table_column_at_offset(ui, shared, cursor)
}

fn delete_table_column_at_offset(ui: &AppWindow, shared: &Shared, offset: usize) -> bool {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return false;
    }
    let (line_start, column) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if layout.rows.is_empty() {
            return false;
        }
        let row = layout.row(layout.row_for_offset(offset));
        let Some(info) = row.table.as_ref() else {
            return false;
        };
        if info.kind() == markdown::TableRowKind::Delimiter {
            return false;
        }
        let Some((column, _)) = row.table_cell_at_offset(offset) else {
            return false;
        };
        (row.source_start(), column)
    };
    delete_table_column_at_line(ui, shared, line_start, column)
}

pub(crate) fn insert_table_row_from_menu(ui: &AppWindow, shared: &Shared) {
    let visual = current_context_target(shared).map(|target| target.visual);
    close_context_menu(ui);
    if let Some(visual) = visual {
        add_table_row(ui, shared, visual.min(i32::MAX as usize) as i32);
    }
}

pub(crate) fn insert_table_column_from_menu(ui: &AppWindow, shared: &Shared) {
    let target = current_context_target(shared)
        .and_then(|target| target.table.map(|table| (target.visual, table.column)));
    close_context_menu(ui);
    if let Some((visual, column)) = target {
        add_table_column_at(ui, shared, visual.min(i32::MAX as usize) as i32, column);
    }
}

pub(crate) fn delete_table_row_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    if let Some(offset) = offset {
        delete_table_row_at_offset(ui, shared, offset);
    }
}

pub(crate) fn insert_table_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared)
        .map(|target| target.offset)
        .unwrap_or_else(|| shared.tabs.borrow().cursor());
    close_context_menu(ui);
    let source = shared.tabs.borrow().document().text().to_owned();
    let Some(edit) = markdown::insert_table(&source, offset, 2, 1) else {
        return;
    };
    apply_table_edit(ui, shared, edit);
    ui.invoke_focus_hidden();
}

pub(crate) fn delete_table_column_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    if let Some(offset) = offset {
        delete_table_column_at_offset(ui, shared, offset);
    }
}

fn delete_table_column_at_line(
    ui: &AppWindow,
    shared: &Shared,
    line_start: usize,
    column: usize,
) -> bool {
    let source = shared.tabs.borrow().document().text().to_owned();
    let Some(grid) = table_grid_for_line(&source, line_start) else {
        return false;
    };
    if column >= grid.column_count {
        return false;
    }
    match markdown::remove_column(&source, &grid, column) {
        Some(edit) => {
            apply_table_edit(ui, shared, edit);
            true
        }
        None => {
            table_error(
                ui,
                shared,
                i18n::tr(
                    "A table must keep at least one column; switch to Source to delete the whole table.",
                ),
            );
            true
        }
    }
}

fn table_error(ui: &AppWindow, shared: &Shared, message: &str) {
    shared.tabs.borrow_mut().set_error(message.to_owned());
    super::refresh_ui_status(ui, shared);
    ui.invoke_focus_editor();
}

/// How Delete should interpret a rectangular table-cell selection.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TableSelectionDelete {
    /// Partial rectangle: clear the selected cell contents.
    Clear,
    /// Full-width row selection: remove those rows structurally. A selected
    /// header row promotes the next body row; all rows remove the table.
    Rows(Range<usize>),
    /// Full-column selection: remove those columns structurally.
    Columns(Range<usize>),
    /// The whole table is selected: remove the table block.
    Table,
}

fn table_selection_delete_mode(
    grid: &markdown::TableGrid,
    selection: &markdown::TableCellSelection,
) -> TableSelectionDelete {
    let all_columns = selection.columns.start == 0 && selection.columns.end == grid.column_count;
    let all_rows = selection.rows.start == 0 && selection.rows.end == grid.rows.len();
    if all_columns && all_rows {
        return TableSelectionDelete::Table;
    }
    if all_columns {
        return TableSelectionDelete::Rows(selection.rows.clone());
    }
    if all_rows && selection.columns.len() < grid.column_count {
        return TableSelectionDelete::Columns(selection.columns.clone());
    }
    TableSelectionDelete::Clear
}

/// Delete a rectangular table-cell selection.
///
/// Full body rows or full columns remove the corresponding table structure;
/// every other rectangle only clears the selected cell contents. Returns true
/// when the selection was recognized as a table rectangle (even if every
/// selected cell was empty).
fn delete_table_cell_selection(ui: &AppWindow, shared: &Shared, selection: &Range<usize>) -> bool {
    if selection.is_empty() {
        return false;
    }
    let (source, line_start) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text().to_owned();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if layout.rows.is_empty() {
            return false;
        }
        let row = layout.row(layout.row_for_offset(selection.start));
        if row.table.is_none() {
            return false;
        }
        (source, row.source_start())
    };
    let Some(grid) = table_grid_for_line(&source, line_start) else {
        return false;
    };
    let Some(cell_selection) = grid.cell_selection(selection) else {
        return false;
    };
    let edit = match table_selection_delete_mode(&grid, &cell_selection) {
        TableSelectionDelete::Rows(rows) => markdown::remove_full_rows(&source, &grid, rows)
            .or_else(|| markdown::clear_cells(&source, &grid, &cell_selection)),
        TableSelectionDelete::Columns(columns) => markdown::remove_columns(&source, &grid, columns)
            .or_else(|| markdown::clear_cells(&source, &grid, &cell_selection)),
        TableSelectionDelete::Table => markdown::remove_table(&source, &grid)
            .or_else(|| markdown::clear_cells(&source, &grid, &cell_selection)),
        TableSelectionDelete::Clear => markdown::clear_cells(&source, &grid, &cell_selection),
    };
    if let Some(edit) = edit {
        apply_table_edit(ui, shared, edit);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
    true
}

/// Source range of the table cell content at `offset`, excluding pipes and
/// padding. Delimiter rows and non-table offsets return `None`.
fn table_cell_range_at(layout: &WysiwygLayout, offset: usize) -> Option<Range<usize>> {
    let position = layout.caret_position(offset)?;
    let row = layout.rows.get(position.row)?;
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let (cell_index, _) = row.table_cell_at_offset(offset)?;
    let content = row.table_cell_content_local(cell_index)?;
    Some(row.source_start() + content.start..row.source_start() + content.end)
}

/// Source range covering every non-delimiter cell of the table at `offset`.
fn table_range_at(layout: &WysiwygLayout, offset: usize) -> Option<Range<usize>> {
    let position = layout.caret_position(offset)?;
    let row = layout.rows.get(position.row)?;
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    row.table_cell_at_offset(offset)?;
    let first = info
        .grid
        .rows
        .iter()
        .find(|row| row.kind != markdown::TableRowKind::Delimiter)
        .and_then(|row| row.cells.first())?;
    let last = info
        .grid
        .rows
        .iter()
        .rev()
        .find(|row| row.kind != markdown::TableRowKind::Delimiter)
        .and_then(|row| row.cells.last())?;
    (first.content.start < last.content.end).then_some(first.content.start..last.content.end)
}

/// Next range for select-all in WYSIWYG.
///
/// Inside a table the ladder is the current cell content, then the whole
/// table, then the whole document. Candidates already covered by the current
/// selection are skipped so repeated presses keep growing the selection.
fn select_all_range_at(
    layout: &WysiwygLayout,
    offset: usize,
    selection: &Range<usize>,
    document_len: usize,
) -> Range<usize> {
    for candidate in [
        table_cell_range_at(layout, offset),
        table_range_at(layout, offset),
    ]
    .into_iter()
    .flatten()
    {
        if candidate.is_empty() {
            continue;
        }
        let selected = selection.start <= candidate.start && selection.end >= candidate.end;
        if !selected {
            return candidate;
        }
    }
    0..document_len
}

/// Apply the select-all ladder from `offset`, or select the whole document
/// when there is no WYSIWYG layout or context target.
fn apply_select_all(ui: &AppWindow, shared: &Shared, offset: Option<usize>) {
    let (selection, document_len) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.document().text().len())
    };
    let range = {
        let state = shared.wysiwyg.borrow();
        offset
            .and_then(|offset| {
                state
                    .layout
                    .as_ref()
                    .map(|layout| select_all_range_at(layout, offset, &selection, document_len))
            })
            .unwrap_or(0..document_len)
    };
    if selection != range {
        shared
            .tabs
            .borrow_mut()
            .update_cursor(range.end, range.start);
        finish_selection(ui, shared);
    }
}

/// Apply the Ctrl+A ladder: current cell, whole table, whole document.
fn select_all_at_cursor(ui: &AppWindow, shared: &Shared) {
    let cursor = shared.tabs.borrow().cursor();
    apply_select_all(ui, shared, Some(cursor));
}

/// Context-menu "select all" follows the same cell -> table -> document ladder,
/// starting from the clicked cell when the menu was opened on a table.
pub(crate) fn select_all_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    apply_select_all(ui, shared, offset);
    ui.invoke_focus_hidden();
}

/// Context-menu "select table" never falls back to the whole document.
pub(crate) fn select_table_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    let range = offset.and_then(|offset| {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| table_range_at(layout, offset))
    });
    if let Some(range) = range
        && shared.tabs.borrow().selection() != range
    {
        shared
            .tabs
            .borrow_mut()
            .update_cursor(range.end, range.start);
        finish_selection(ui, shared);
    }
    ui.invoke_focus_hidden();
}

/// Rebuild the current table grid from the live source before a quick edit.
///
/// The incremental typing fast path shifts row offsets without rewriting the
/// table grid's absolute cell ranges. Re-parsing on the (rare) table button
/// click keeps row/column insertion byte-exact after edits elsewhere.
fn table_grid_for_line(source: &str, line_start: usize) -> Option<markdown::TableGrid> {
    fn walk(
        blocks: &[markdown::Block],
        source: &str,
        line_start: usize,
    ) -> Option<markdown::TableGrid> {
        for block in blocks {
            match block {
                markdown::Block::Table { .. } => {
                    if let Some(grid) = markdown::TableGrid::from_block(source, block)
                        && grid.row_for_line_start(line_start).is_some()
                    {
                        return Some(grid);
                    }
                }
                markdown::Block::BlockQuote { blocks, .. } => {
                    if let Some(grid) = walk(blocks, source, line_start) {
                        return Some(grid);
                    }
                }
                markdown::Block::List { items, .. } => {
                    for item in items {
                        if let Some(grid) = walk(&item.blocks, source, line_start) {
                            return Some(grid);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    let doc = markdown::parse(source);
    walk(&doc.blocks, source, line_start)
}

fn apply_table_edit(ui: &AppWindow, shared: &Shared, edit: markdown::TableEdit) {
    apply_structural_edit(
        ui,
        shared,
        edit.range,
        &edit.replacement,
        edit.cursor,
        edit.anchor,
    );
}

/// Apply a structural edit that may rewrite read-only table chrome.
///
/// The editable-range guard used by typing only accepts bytes inside a cell
/// or an ordinary row. Table structure commands (row/column insertion, entire
/// table rewrites) and the newline that exits a table ending the document
/// deliberately touch table bytes, so they bypass that guard.
fn apply_structural_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
    cursor: usize,
    anchor: usize,
) {
    end_preedit_preview(ui, shared);
    if shared.tabs.borrow().is_read_only() {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
        return;
    }
    let (old_selection_rows, old_caret_row) = local_edit_visual_context(shared);
    let applied =
        shared
            .tabs
            .borrow_mut()
            .replace_source_range_applied(range, replacement, cursor, anchor);
    if let Some(applied) = applied {
        super::dismiss_all_errors(shared);
        if !try_apply_local_edit(
            ui,
            shared,
            &applied.range,
            &applied.replacement,
            &old_selection_rows,
            old_caret_row,
            true,
        ) {
            super::after_edit_with_scroll_edit(
                ui,
                shared,
                applied.range,
                applied.replacement.len(),
            );
        }
        refresh_inline_link_completion(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
}

/// Dragging extends the selection from the existing anchor.
///
/// `y` is the pointer's offset from the pressed row's top. The pressed row
/// keeps receiving the gesture even when the pointer has moved over other
/// visual lines; resolving the offset against the layout's real row heights
/// stays correct even though the `ListView` scrolls and anchors rows in its
/// average-height virtual space.
pub(crate) fn handle_row_drag(ui: &AppWindow, shared: &Shared, row: i32, x: f32, y: f32) {
    let row = row.max(0) as usize;
    let target = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .map_or(row, |layout| layout.visual_for_drag(row, y))
    };
    let Some((offset, _)) = row_offset_at(shared, target, drag_content_x(ui, shared, target, x))
    else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    cancel_ime_replacement(shared);
    update_drag_cursor(shared, offset);
    finish_pointer_selection(ui, shared);
}

/// Extend the pointer selection from a viewport-space drag position.
///
/// The pressed row owns the gesture until `ListView` recycling removes it
/// from the instantiated range. After that its row-relative mouse offset is
/// gone, so later moves, wheel scrolls and auto-scroll ticks report the
/// pointer in editor-viewport coordinates. Resolve the visual line through
/// the first laid-out row (see [`viewport_top`]) instead of the real
/// cumulative heights of `content-y`.
pub(crate) fn handle_selection_drag_viewport(ui: &AppWindow, shared: &Shared, x: f32, y: f32) {
    let target = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((first_visual, first_offset)) = viewport_top(ui, layout) else {
            return;
        };
        layout.visual_at_viewport_y(first_visual, first_offset, y)
    };
    let Some(target) = target else {
        return;
    };
    let x = drag_content_x(ui, shared, target, x);
    let Some((offset, _)) = row_offset_at(shared, target, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    cancel_ime_replacement(shared);
    update_drag_cursor(shared, offset);
    finish_pointer_selection(ui, shared);
}

/// Unpanned content x for a drag target.
///
/// Drag events report the raw row-local x because the pressed row may differ
/// from the row under the pointer. A table pans its cells inside the row, so
/// add the target table's current horizontal offset before hit-testing.
fn drag_content_x(ui: &AppWindow, shared: &Shared, visual: usize, x: f32) -> f32 {
    let table_index = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return x;
        };
        let Some((row, _)) = layout.row_for_visual(visual) else {
            return x;
        };
        layout
            .row(row)
            .table
            .as_ref()
            .map(|table| table.table_index)
    };
    let Some(table_index) = table_index else {
        return x;
    };
    ui.get_table_scroll_offsets()
        .row_data(table_index)
        .map_or(x, |offset| x + offset)
}

/// Hovering a link switches the row cursor to a pointer without changing text
/// selection. The hit test uses the same visible-marker geometry as clicking.
pub(crate) fn handle_row_hover(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    let row = row.max(0) as usize;
    if metadata_toggle_at(shared, row) {
        ui.set_link_hover_row(row as i32);
        return;
    }
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        ui.set_link_hover_row(-1);
        return;
    };
    let is_link = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .is_some_and(|layout| {
            layout.link_at(offset).is_some() || layout.footnote_reference_label_at(offset).is_some()
        });
    ui.set_link_hover_row(if is_link { row as i32 } else { -1 });
}

pub(crate) fn handle_row_hover_exit(ui: &AppWindow, row: i32) {
    if ui.get_link_hover_row() == row {
        ui.set_link_hover_row(-1);
    }
}

/// Extend the selection to `offset` and remember whether the pointer actually
/// dragged to a new position.
fn update_drag_cursor(shared: &Shared, offset: usize) {
    let (anchor, current) = {
        let controller = shared.tabs.borrow();
        (
            controller.anchor(),
            (controller.cursor(), controller.anchor()),
        )
    };
    if current != (offset, anchor) {
        shared.wysiwyg.borrow_mut().pointer_selection_moved = true;
    }
    shared.tabs.borrow_mut().update_cursor(offset, anchor);
}

/// Finish a pointer gesture. Only a gesture that actually moved the selection
/// owes the deferred marker wrap and the final caret scroll; a task checkbox
/// or link press must leave the viewport alone. A plain click also keeps the
/// viewport under the pointer and only applies the deferred marker wrap, so
/// tall image rows cannot trigger an average-height scroll jump.
pub(crate) fn handle_row_release(ui: &AppWindow, shared: &Shared) {
    let (selection_active, moved) = {
        let mut state = shared.wysiwyg.borrow_mut();
        (
            std::mem::take(&mut state.pointer_selection_active),
            std::mem::take(&mut state.pointer_selection_moved),
        )
    };
    if selection_active {
        match CaretSyncMode::for_pointer_release(moved) {
            CaretSyncMode::Full => sync_caret(ui, shared),
            CaretSyncMode::PointerClick => sync_caret_after_pointer_click(ui, shared),
            CaretSyncMode::Pointer => {}
        }
    }
}

/// Open a classified link. External links keep the protocol whitelist and
/// confirmation dialog; local Markdown links are resolved by the app layer and
/// opened as a tab without a confirmation prompt. Local and anchor fragments
/// jump to the generated heading anchor after the target document loads.
fn open_link(ui: &AppWindow, shared: &Shared, target: &LinkTarget) {
    match target.kind {
        LinkKind::External => match shared.tabs.borrow_mut().request_link(&target.destination) {
            chainnote::app::editor_controller::LinkDecision::Confirm => {
                ui.set_link_url(target.destination.as_ref().into());
                ui.set_link_visible(true);
                ui.invoke_focus_link();
            }
            chainnote::app::editor_controller::LinkDecision::Rejected => {
                super::refresh_ui_status(ui, shared);
            }
        },
        LinkKind::Local => {
            let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
            match link_service::resolve_target(document_path.as_deref(), target) {
                Ok(resolved) => {
                    let force_source = !node_title::is_markdown_path(&resolved.path);
                    super::open_node_path_at(
                        ui,
                        shared,
                        &resolved.path,
                        false,
                        resolved.fragment.as_deref(),
                        force_source,
                    )
                }
                Err(error) => {
                    super::set_transient_error(ui, shared, error.user_message());
                    ui.invoke_focus_editor();
                }
            }
        }
        LinkKind::Anchor => {
            let raw = target.fragment.as_deref().unwrap_or_default();
            match link_service::decode_fragment(raw) {
                Ok(fragment) => super::jump_to_anchor(ui, shared, &fragment),
                Err(error) => {
                    super::set_transient_error(ui, shared, error.user_message());
                    ui.invoke_focus_editor();
                }
            }
        }
    }
}

/// Middle-click opens the link under the pointer.
///
/// A middle click on ordinary text is intentionally ignored: this gesture only
/// adds link navigation, not middle-click paste, and it must not move the
/// caret or selection.
pub(crate) fn handle_row_middle_click(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    hide_inline_link_completion(ui, shared);
    let row = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        return;
    };
    let link_at = |offset: usize| {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| layout.link_at(offset))
            .cloned()
    };
    // A citation uses the same middle-click affordance as a link: follow it
    // without disturbing the caret or the inline source reveal.
    let footnote_at = |offset: usize| {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref()?;
        let label = layout.footnote_reference_label_at(offset)?;
        layout.footnote_definition_offset(label)
    };
    // Middle-click on a definition's content jumps back to its first citation,
    // matching the badge's left-click navigation.
    let definition_at = |offset: usize| {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref()?;
        footnote_definition_target_at(layout, offset)
    };
    // Do not commit an IME preview when the middle click misses every target.
    if link_at(offset).is_none() && footnote_at(offset).is_none() && definition_at(offset).is_none()
    {
        return;
    }
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    if let Some(target) = link_at(offset) {
        open_link(ui, shared, &target);
    } else if let Some(target) = footnote_at(offset) {
        super::jump_to_source_offset(ui, shared, target);
    } else if let Some(target) = definition_at(offset) {
        super::jump_to_source_offset(ui, shared, target);
    }
}

/// First-citation jump target for the footnote definition that owns `offset`.
fn footnote_definition_target_at(layout: &WysiwygLayout, offset: usize) -> Option<usize> {
    let row = layout.row_for_offset(offset);
    let label = footnote_definition_label(layout, row)?;
    layout.footnote_reference_offset(label)
}

/// Label of the in-place definition that owns `row`.
///
/// The first line carries the label; continuation rows carry
/// `footnote_body`. Blank separators are skipped while scanning up so a
/// multi-paragraph definition still resolves.
fn footnote_definition_label(layout: &WysiwygLayout, row: usize) -> Option<&str> {
    if row >= layout.rows.len() {
        return None;
    }
    let info = &layout.row(row);
    if info.footnote.is_none() && (info.text.trim().is_empty() || !info.footnote_body) {
        return None;
    }
    let mut index = row;
    loop {
        if index >= layout.rows.len() {
            return None;
        }
        let info = &layout.rows[index];
        if let Some(footnote) = info.footnote.as_ref() {
            return Some(&footnote.label);
        }
        if !info.footnote_body && !info.text.trim().is_empty() {
            return None;
        }
        index = index.checked_sub(1)?;
    }
}

/// Double-click selects one word (grapheme-safe, whitespace-delimited).
pub(crate) fn handle_row_double_click(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    let row = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    let (start, end) =
        table_word_range(shared, offset).unwrap_or_else(|| word_range_at(shared, offset));
    cancel_ime_replacement(shared);
    shared.tabs.borrow_mut().update_cursor(end, start);
    finish_pointer_selection(ui, shared);
    ui.invoke_focus_hidden();
}

/// Left press in the pane margin outside the `ListView` (side padding and a
/// centered writing column's outer gutters).
///
/// Only a press below the last visual line is a text gesture: it reuses the
/// same end-of-document path as a click in the UI-only tail rows. Pressing the
/// margin beside the text keeps its previous no-op behavior.
pub(crate) fn handle_pane_pointer(
    ui: &AppWindow,
    shared: &Shared,
    y: f32,
    shift: bool,
    control: bool,
) {
    let tail = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((first_visual, first_offset)) = viewport_top(ui, layout) else {
            return;
        };
        tail_row_for_viewport_y(layout, first_visual, first_offset, y)
    };
    let Some(tail) = tail else {
        return;
    };
    handle_row_pointer(
        ui,
        shared,
        tail.min(i32::MAX as usize) as i32,
        0.0,
        0.0,
        shift,
        control,
    );
}

/// Visual tail row hit by a viewport-space y coordinate, if any.
fn tail_row_for_viewport_y(
    layout: &WysiwygLayout,
    first_visual: usize,
    first_offset: f32,
    y: f32,
) -> Option<usize> {
    let visual = layout.visual_at_viewport_y(first_visual, first_offset, y)?;
    (visual >= layout.visual_line_count()).then_some(layout.visual_line_count())
}

/// Hit-test the editable/link/table/task affordances for a right-click.
///
/// The visual index determines whether a task toggle is valid (only the first
/// visual line owns the checkbox), while the source offset determines the
/// link and table cell.
fn context_target_for_layout(
    layout: &WysiwygLayout,
    offset: usize,
    visual: usize,
) -> Option<ContextMenuTarget> {
    let row_index = layout.row_for_offset(offset);
    let row = layout.rows.get(row_index)?;
    let link = layout.link_at(offset).cloned();
    let local = offset
        .saturating_sub(row.source_start())
        .min(row.text.len());
    let inline_image = row.spans.iter().find_map(|span| {
        let image = span.image.as_ref()?;
        (span.range.start <= local && local < span.range.end).then(|| image.as_ref().clone())
    });
    let (visual_row, line) = layout.row_for_visual(visual).unwrap_or((row_index, 0));
    let task = (visual_row == row_index && line == 0)
        .then(|| task_state_for_row(&row))
        .flatten();
    let table = row.table.as_ref().and_then(|info| {
        if info.kind() == markdown::TableRowKind::Delimiter {
            return None;
        }
        let (column, _) = row.table_cell_at_offset(offset)?;
        Some(TableMenuTarget {
            column,
            row_deletable: info.kind() == markdown::TableRowKind::Body,
            column_deletable: info.grid.column_count > 1,
        })
    });
    Some(ContextMenuTarget {
        offset,
        visual,
        link,
        image: row.image.as_deref().cloned().or(inline_image),
        task,
        table,
    })
}

/// Open the row context menu at a hit-tested source offset.
///
/// Right-clicking inside the current selection preserves it; right-clicking
/// elsewhere collapses the selection at the click point before the menu is
/// shown. The menu's target is captured separately from the caret so commands
/// can still act on the clicked link/table cell while a selection exists.
pub(crate) fn handle_row_context_menu(
    ui: &AppWindow,
    shared: &Shared,
    row: i32,
    x: f32,
    window_x: f32,
    window_y: f32,
) {
    if shared.tabs.borrow().is_closing() || ui.get_unsaved_visible() {
        return;
    }
    hide_inline_link_completion(ui, shared);
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
    }
    super::dismiss_folder_menu(ui, shared);
    let visual = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, visual, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    // A context-menu click ends any composition, matching the old copy menu.
    // Recompute the selection afterwards because cancelling a pending IME
    // replacement can restore the previous selection.
    cancel_ime_replacement(shared);
    let inside_selection = {
        let selection = shared.tabs.borrow().selection();
        !selection.is_empty() && offset >= selection.start && offset <= selection.end
    };
    if !inside_selection {
        shared.tabs.borrow_mut().update_cursor(offset, offset);
        finish_pointer_click(ui, shared);
    }
    // The right-click can move the active caret row and rewrap it. Resolve the
    // visual row after that update so the menu target keeps the clicked line.
    let visual = visual_for_source_offset(shared, offset).unwrap_or(visual);

    let context = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| context_target_for_layout(layout, offset, visual))
    };
    let Some(context) = context else {
        return;
    };
    let (has_selection, editable, read_only) = {
        let controller = shared.tabs.borrow();
        let selection = controller.selection();
        let read_only = controller.is_read_only();
        let state = shared.wysiwyg.borrow();
        let editable = !read_only
            && state
                .layout
                .as_ref()
                .is_some_and(|layout| layout.is_editable_range(&selection));
        (!selection.is_empty(), editable, read_only)
    };
    let table = context.table;
    ui.set_context_menu_has_selection(has_selection);
    ui.set_context_menu_editable(editable);
    ui.set_context_menu_on_link(context.link.is_some());
    ui.set_context_menu_on_image(context.image.is_some());
    ui.set_context_menu_in_table(table.is_some());
    ui.set_context_menu_table_delete_row(
        !read_only && table.is_some_and(|table| table.row_deletable),
    );
    ui.set_context_menu_table_delete_column(
        !read_only && table.is_some_and(|table| table.column_deletable),
    );
    ui.set_context_menu_on_task(context.task.is_some());
    ui.set_context_menu_task_checked(context.task == Some(true));
    shared.wysiwyg.borrow_mut().context = Some(context);
    ui.set_context_format_menu_visible(false);
    ui.set_context_insert_menu_visible(false);
    ui.set_context_menu_x(window_x.max(0.0));
    ui.set_context_menu_y(window_y.max(0.0));
    ui.set_context_menu_visible(true);
    ui.invoke_focus_hidden();
}

/// Map a pointer x position on a visual row to a source offset and read-only
/// flag. Clicking, dragging, double-clicking and link hover all share this
/// geometry.
fn row_offset_at(shared: &Shared, visual: usize, x: f32) -> Option<(usize, bool)> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    // A press in the UI-only tail below the last line means the end of the
    // document, not a hit on the last wrapped line. A document ending with a
    // table has its end byte on table chrome, so snap it into the last cell.
    if visual >= layout.visual_line_count() {
        let end = shared.tabs.borrow().document().text().len();
        return Some((layout.snap_table_caret(end), layout.is_read_only()));
    }
    let (row, line) = layout.row_for_visual(visual)?;
    let info = layout.row(row);
    if let Some(table) = info.table.as_ref() {
        if table.kind() == markdown::TableRowKind::Delimiter {
            return None;
        }
        let clicked_index = info.table_cell_index_at_x(x)?;
        let active_index = {
            let tabs = shared.tabs.borrow();
            layout.caret_position(tabs.cursor()).and_then(|position| {
                (position.row == row)
                    .then(|| {
                        info.table_cell_at_offset(info.source_start() + position.local)
                            .map(|(cell, _)| cell)
                    })
                    .flatten()
            })
        };
        let (cell_index, local) = if active_index == Some(clicked_index) {
            let (cell_index, local) = info.table_cell_at_x(x)?;
            let local = info
                .table_cell_snap_editable_local(cell_index, local)
                .unwrap_or(local);
            (cell_index, local)
        } else {
            info.table_cell_at_x_visible(clicked_index, x)?
        };
        let cell = table.grid.rows.get(table.row)?.cells.get(cell_index)?;
        return Some((cell.content.start + local, false));
    }
    let tabs = shared.tabs.borrow();
    let cursor = tabs.cursor();
    let position = layout.caret_position(cursor)?;
    let selection = tabs.selection();
    let visible =
        visible_markers_for_row(layout, info, row, position.row, position.local, &selection);
    let syntax_segments = state.rows_model.syntax_segments_for_row(layout, row);
    Some((
        layout.offset_for_line_visible_x_with_syntax(row, line, x, &visible, &syntax_segments),
        info.readonly,
    ))
}

/// Word range for a double-click in WYSIWYG mode, relative to the document.
///
/// Markdown markers are skipped so replacing a selected word cannot delete the
/// surrounding `**`, backticks, link syntax or block prefix. Source rows keep
/// the plain whitespace-delimited range through the shared core helper.
fn word_range_at(shared: &Shared, offset: usize) -> (usize, usize) {
    let state = shared.wysiwyg.borrow();
    state.layout.as_ref().map_or((offset, offset), |layout| {
        word_range_for_layout(layout, offset)
    })
}

fn word_range_for_layout(layout: &WysiwygLayout, offset: usize) -> (usize, usize) {
    let row = layout.row(layout.row_for_offset(offset));
    let local = offset
        .saturating_sub(row.source_start())
        .min(row.text.len());
    let range = wysiwyg::word_range_excluding_markers(&row, local);
    (
        row.source_start() + range.start,
        row.source_start() + range.end,
    )
}

/// Word range inside a table cell, relative to the document.
///
/// Marker spans delimit the visible runs, so a double-click inside a bold or
/// linked cell selects only that run and never the table chrome or syntax.
fn table_word_range(shared: &Shared, offset: usize) -> Option<(usize, usize)> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    table_word_range_for_layout(layout, offset)
}

fn table_word_range_for_layout(layout: &WysiwygLayout, offset: usize) -> Option<(usize, usize)> {
    let row = layout.row(layout.row_for_offset(offset));
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let (cell_index, _) = row.table_cell_at_offset(offset)?;
    let content = row.table_cell_content_local(cell_index)?;
    let local = offset
        .saturating_sub(row.source_start())
        .min(row.text.len());
    let range = wysiwyg::word_range_excluding_markers(&row, local);
    let start = range.start.clamp(content.start, content.end);
    let end = range.end.clamp(content.start, content.end);
    Some((row.source_start() + start, row.source_start() + end))
}

/// Toolbar/shortcut inline formatting.
pub(crate) fn toggle_format(ui: &AppWindow, shared: &Shared, style: InlineStyle) {
    if shared.tabs.borrow().is_read_only() {
        return;
    }
    if !selection_editable(shared) {
        shared.tabs.borrow_mut().set_error(readonly_block_error());
        super::refresh_ui_status(ui, shared);
        return;
    }
    let changed = shared.tabs.borrow_mut().toggle_inline_style(style);
    if changed {
        super::after_edit(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
}

/// Prefill and show the link dialog from the current selection/link.
pub(crate) fn prepare_link_edit(ui: &AppWindow, shared: &Shared) {
    hide_inline_link_completion(ui, shared);
    if shared.tabs.borrow().is_read_only() {
        return;
    }
    let (selection, cursor, source) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.document().text().to_owned(),
        )
    };
    let mut text = source.get(selection.clone()).unwrap_or_default().to_owned();
    let mut url = String::new();
    if text.is_empty()
        && let Some(range) = wysiwyg::link_source_range(&source, cursor)
        && let Some(link_source) = source.get(range.clone())
        && let Some(close) = link_source.find("](")
    {
        text = link_source
            .strip_prefix('[')
            .and_then(|rest| rest.get(..close.saturating_sub(1)))
            .unwrap_or_default()
            .to_owned();
        url = link_source
            .get(close + 2..link_source.len().saturating_sub(1))
            .unwrap_or_default()
            .to_owned();
    }
    if url.is_empty()
        && let Some(link) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.link_at(cursor))
                .map(|target| target.destination.to_string())
        }
    {
        url = link;
    }
    let insert_placeholder = text.is_empty() && url.is_empty();
    if insert_placeholder {
        text = i18n::tr("Link text").to_owned();
    }
    ui.set_link_edit_text(text.as_str().into());
    ui.set_link_edit_url(url.as_str().into());
    shared.link_headings_ready.set(false);
    *shared.link_file_candidates.borrow_mut() = None;
    ui.set_link_edit_visible(true);
    refresh_link_heading_suggestions(ui, shared, &url);
    if insert_placeholder {
        ui.invoke_focus_link_text();
    } else {
        ui.invoke_focus_link_edit();
    }
}

/// Show current-document heading suggestions while the address field is an
/// anchor-only destination (`#...`). The heading list is captured when the
/// dialog opens, so typing only filters an in-memory vector.
pub(crate) fn refresh_link_heading_suggestions(ui: &AppWindow, shared: &Shared, url: &str) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        shared.link_heading_model.set_vec(Vec::new());
        ui.set_link_heading_visible(false);
        ui.set_link_heading_selected(0);
        return;
    }
    let (path_part, fragment) = markdown::split_fragment(trimmed);
    if let Some(raw) = fragment {
        // Fragment present: suggest headings from the current or target file.
        let Ok(query) = link_service::decode_fragment(raw) else {
            shared.link_heading_model.set_vec(Vec::new());
            ui.set_link_heading_visible(false);
            ui.set_link_heading_selected(0);
            return;
        };
        let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
        let Some(target) = resolve_suggestion_target(document_path.as_deref(), path_part) else {
            shared.link_heading_model.set_vec(Vec::new());
            ui.set_link_heading_visible(false);
            ui.set_link_heading_selected(0);
            return;
        };
        let cache_hit =
            shared.link_headings_ready.get() && *shared.link_heading_target.borrow() == target;
        let headings = if cache_hit {
            shared.link_headings.borrow().clone()
        } else {
            let Some(headings) = headings_for_target(shared, target.as_deref()) else {
                shared.link_heading_model.set_vec(Vec::new());
                ui.set_link_heading_visible(false);
                ui.set_link_heading_selected(0);
                return;
            };
            *shared.link_headings.borrow_mut() = headings.clone();
            *shared.link_heading_target.borrow_mut() = target;
            shared.link_headings_ready.set(true);
            headings
        };
        let entries: Vec<LinkHeadingEntry> = headings
            .iter()
            .filter(|heading| analysis::heading_matches(heading, &query))
            .map(|heading| link_heading_entry(heading, path_part))
            .collect();
        let first = first_linkable(&entries);
        let visible = !entries.is_empty();
        shared.link_heading_model.set_vec(entries);
        ui.set_link_heading_visible(visible);
        ui.set_link_heading_selected(first);
        return;
    }

    // No fragment: suggest local Markdown files for the path being typed.
    if !markdown::classify_link(trimmed).is_some_and(|target| target.kind == LinkKind::Local) {
        shared.link_heading_model.set_vec(Vec::new());
        ui.set_link_heading_visible(false);
        ui.set_link_heading_selected(0);
        return;
    }
    let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
    if shared.link_file_candidates.borrow().is_none() {
        let candidates = link_file_candidates(shared, document_path.as_deref());
        *shared.link_file_candidates.borrow_mut() = Some(candidates);
    }
    let entries = {
        let mut candidates = shared.link_file_candidates.borrow_mut();
        candidates.as_mut().map_or_else(Vec::new, |candidates| {
            let show_folder_notes = shared.settings.borrow().workspace.show_folder_notes;
            add_directory_candidates(
                document_path.as_deref(),
                trimmed,
                show_folder_notes,
                candidates,
            );
            filter_file_candidates(candidates, trimmed, document_path.as_deref())
        })
    };
    let first = first_linkable(&entries);
    let visible = !entries.is_empty();
    shared.link_heading_model.set_vec(entries);
    ui.set_link_heading_visible(visible);
    ui.set_link_heading_selected(first);
}

/// Move the link-dialog suggestion cursor, skipping visible non-Markdown files.
pub(crate) fn move_link_heading(ui: &AppWindow, shared: &Shared, delta: i32) {
    let len = shared.link_heading_model.row_count();
    if len == 0 {
        return;
    }
    let mut next = ui.get_link_heading_selected().clamp(0, len as i32 - 1);
    loop {
        next += delta;
        if next < 0 || next >= len as i32 {
            return;
        }
        if shared
            .link_heading_model
            .row_data(next as usize)
            .is_some_and(|entry| entry.linkable)
        {
            ui.set_link_heading_selected(next);
            return;
        }
    }
}

/// Choose a heading/file/directory suggestion in the link dialog.
///
/// A directory keeps the popup open and refreshes it to that directory; a file
/// or heading completes the link and closes the popup.
pub(crate) fn choose_link_heading(ui: &AppWindow, shared: &Shared, index: i32) {
    let Some(entry) = shared.link_heading_model.row_data(index.max(0) as usize) else {
        return;
    };
    if !entry.linkable {
        return;
    }
    let destination = entry.destination.to_string();
    ui.set_link_edit_url(destination.as_str().into());
    if entry.directory {
        refresh_link_heading_suggestions(ui, shared, &destination);
    } else {
        ui.set_link_heading_visible(false);
    }
    ui.invoke_focus_link_edit();
}

/// Apply the link dialog and close it.
pub(crate) fn confirm_link_edit(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_read_only() {
        ui.set_link_edit_visible(false);
        ui.set_link_heading_visible(false);
        return;
    }
    let text = ui.get_link_edit_text().to_string();
    let url = ui.get_link_edit_url().to_string();
    if !selection_editable(shared) {
        ui.set_link_edit_visible(false);
        ui.set_link_heading_visible(false);
        shared.tabs.borrow_mut().set_error(readonly_block_error());
        super::refresh_ui_status(ui, shared);
        return;
    }
    ui.set_link_edit_visible(false);
    ui.set_link_heading_visible(false);
    let changed = shared.tabs.borrow_mut().apply_link(&text, &url);
    if changed {
        super::after_edit(ui, shared);
    } else {
        super::refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}

pub(crate) fn cancel_link_edit(ui: &AppWindow) {
    ui.set_link_edit_visible(false);
    ui.set_link_heading_visible(false);
    ui.invoke_focus_editor();
}

fn selection_editable(shared: &Shared) -> bool {
    let controller = shared.tabs.borrow();
    if controller.view_mode() != ViewMode::Wysiwyg {
        return true;
    }
    let selection = controller.selection();
    let state = shared.wysiwyg.borrow();
    state
        .layout
        .as_ref()
        .is_some_and(|layout| layout.is_editable_range(&selection))
}

/// Inputs for measuring the caret against the painted table-cell text.
///
/// The bridge normally measures the caret prefix with Slint's hidden text
/// layout. Table cells need the same treatment because their painted spans add
/// per-run advances, marker shifts and bold glyphs that the character grid
/// cannot reproduce. The full-cell spans additionally let Slint derive the
/// center/right alignment offset from the same layout the cell paints.
struct TableCellCaretMeasure {
    /// Raw active-cell spans before the caret (Markdown markers visible).
    prefix_spans: Vec<RichSpan>,
    /// Raw spans of the whole cell, used to measure its alignment offset.
    cell_spans: Vec<RichSpan>,
    /// Row-local x of the cell text start (cell padding included; Slint adds
    /// the measured alignment offset).
    prefix_start: f32,
    cell_width: f32,
    /// 0 = left, 1 = center, 2 = right.
    alignment: i32,
}

/// Hidden-input text and cell geometry for a caret in a table cell.
struct TableCellInput {
    cell: usize,
    /// Document offset where the hidden text starts (trimmed content start).
    start: usize,
    /// Row-local byte range of the hidden text.
    range: Range<usize>,
    /// Caret offset relative to `range.start`.
    cursor: usize,
}

/// Hidden input line for the table cell at a document caret offset.
///
/// The hidden text is the trimmed cell content plus any spaces the user just
/// typed at the end of the cell. Existing padding stays out of it, so typing
/// after a trailing space turns that space into normal content instead of
/// adding the table's original padding spaces to the cell text.
fn table_cell_input(row: wysiwyg::RowView<'_>, cursor: usize) -> Option<TableCellInput> {
    let (cell, _) = row.table_cell_at_offset_for_caret(cursor)?;
    let range = row.table_cell_input_local(cell, cursor)?;
    let start = row.source_start() + range.start;
    let cursor = cursor.saturating_sub(start).min(range.len());
    Some(TableCellInput {
        cell,
        start,
        range,
        cursor,
    })
}

/// Build the measured caret prefix for one active table cell.
///
/// Mirrors the paint path in [`table_cells_for_row`]: the caret row reveals
/// every raw marker, and a caret in the trailing padding keeps the spaces just
/// typed instead of snapping back to the trimmed content. The returned spans
/// and start use the same font, weight and padding as the cell's `Text`
/// elements, so Slint measures the same glyph run the row paints.
fn table_cell_caret_measure(
    row: wysiwyg::RowView<'_>,
    cursor: usize,
) -> Option<TableCellCaretMeasure> {
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let input = table_cell_input(row, cursor)?;
    let cell = info.grid.rows.get(info.row)?.cells.get(input.cell)?;
    let content = row.table_cell_content_local(input.cell)?;
    let content_len = content.end.saturating_sub(content.start);
    if content_len > MEASURE_PREFIX_MAX_BYTES {
        // Measuring a full cell that large on every key would re-lay out a
        // whole long table line; keep the row geometry fallback.
        return None;
    }
    let raw_cursor = cursor.saturating_sub(cell.content.start).min(content_len);
    let snapped_cursor = row
        .table_cell_snap_editable_local(input.cell, raw_cursor)
        .unwrap_or(raw_cursor);
    let caret_local = if cursor > cell.content.end {
        input.cursor
    } else {
        snapped_cursor
    };
    let marker_ranges = all_marker_ranges(&row);
    let prefix_end = content
        .start
        .saturating_add(caret_local)
        .min(row.text.len());
    Some(TableCellCaretMeasure {
        prefix_spans: ui_spans_for_range(&row, content.start..prefix_end, &marker_ranges),
        cell_spans: ui_spans_for_range(&row, content, &marker_ranges),
        prefix_start: row.table_cell_x(input.cell)? + wysiwyg::TABLE_CELL_PADDING_X,
        cell_width: info.widths.get(input.cell).copied().unwrap_or(0.0),
        alignment: table_alignment_index(cell.alignment),
    })
}

/// Padded editable range of the table cell at a source offset.
fn table_cell_context(layout: &WysiwygLayout, offset: usize) -> Option<Range<usize>> {
    let row = layout.rows.get(layout.row_for_offset(offset))?;
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let (cell_index, _) = row.table_cell_at_offset_for_caret(offset)?;
    let cell = info.grid.rows.get(info.row)?.cells.get(cell_index)?;
    Some(cell.range.clone())
}

/// Grapheme removed by Backspace/Delete with a collapsed caret in a table.
///
/// The range must stay inside the caret's padded cell. At a cell edge the
/// cell-aware motion jumps to the adjacent cell, so deleting that range would
/// include the pipe and padding between cells: table chrome that the read-only
/// guard rejects. A blank cell (or the start/end of a non-empty cell) instead
/// has nothing to delete; the key press becomes a no-op rather than opening
/// the "read-only placeholder" error. Structural edits stay on the menu,
/// shortcuts and rectangular selections.
fn table_delete_range(
    layout: &WysiwygLayout,
    source: &str,
    cursor: usize,
    forward: bool,
) -> Option<Range<usize>> {
    let cell = table_cell_context(layout, cursor)?;
    let motion = if forward {
        CaretMotion::Right
    } else {
        CaretMotion::Left
    };
    let target = layout.move_caret(source, cursor, motion);
    if forward {
        (cursor < target && target <= cell.end).then_some(cursor..target)
    } else {
        (cell.start <= target && target < cursor).then_some(target..cursor)
    }
}

/// How Backspace at the start of the line directly below a table behaves.
///
/// The default previous-line join would delete the newline that terminates the
/// table's last row, which is read-only table chrome. Backspace on an ordinary
/// line that merely sits below a table must not raise the read-only placeholder
/// error.
#[derive(Debug, PartialEq, Eq)]
enum TableBoundaryBackspace {
    /// The caret is not at the lower boundary of a table.
    Normal,
    /// Remove the empty separator line's own newline instead of joining into
    /// the table. Forward Delete on the same line removes the same byte.
    Remove(Range<usize>),
    /// Joining would rewrite table chrome; stay a silent no-op like Backspace
    /// at a cell edge.
    Ignore,
}

fn table_boundary_backspace(
    layout: &WysiwygLayout,
    source: &str,
    cursor: usize,
) -> TableBoundaryBackspace {
    let index = layout.row_for_offset(cursor);
    let row = layout.row(index);
    if row.table.is_some() || cursor != row.source_start() {
        return TableBoundaryBackspace::Normal;
    }
    let Some(previous) = index
        .checked_sub(1)
        .and_then(|index| layout.rows.get(index))
    else {
        return TableBoundaryBackspace::Normal;
    };
    let Some(info) = previous.table.as_ref() else {
        return TableBoundaryBackspace::Normal;
    };
    if info.row + 1 != info.grid.rows.len() {
        return TableBoundaryBackspace::Normal;
    }
    // A truly empty separator row owns the newline at its start, so deleting
    // that byte removes the blank line without touching the table. A virtual
    // empty line after the table's final newline has no newline of its own.
    if row.text.is_empty() && source.as_bytes().get(cursor) == Some(&b'\n') {
        TableBoundaryBackspace::Remove(cursor..cursor + 1)
    } else {
        TableBoundaryBackspace::Ignore
    }
}

/// Whether the caret is on any physical table row (including the delimiter).
fn cursor_in_table_row(shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    let state = shared.wysiwyg.borrow();
    state.layout.as_ref().is_some_and(|layout| {
        layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some())
    })
}

/// Whether the caret is inside an editable table cell.
fn cursor_in_table_cell(shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    let state = shared.wysiwyg.borrow();
    state
        .layout
        .as_ref()
        .is_some_and(|layout| table_cell_context(layout, cursor).is_some())
}

/// Whether the current selection/caret touches a table row.
pub(crate) fn selection_in_table(shared: &Shared) -> bool {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    if selection.is_empty() {
        return layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some());
    }
    let first = layout.row_for_offset(selection.start);
    let last = layout.row_for_offset(selection.end.saturating_sub(1));
    layout
        .rows
        .iter_range(first..last + 1)
        .any(|row| row.table.is_some())
}

fn move_table_cell(ui: &AppWindow, shared: &Shared, forward: bool) -> bool {
    if !cursor_in_table_row(shared) {
        return false;
    }
    let cursor = shared.tabs.borrow().cursor();
    let next = {
        let state = shared.wysiwyg.borrow();
        state.layout.as_ref().and_then(|layout| {
            layout
                .row(layout.row_for_offset(cursor))
                .table_next_cell(cursor, forward)
        })
    };
    if let Some(next) = next {
        shared.tabs.borrow_mut().update_cursor(next, next);
        finish_selection(ui, shared);
    } else {
        super::set_status_hint(
            ui,
            shared,
            if forward {
                i18n::tr("Already at the last table cell")
            } else {
                i18n::tr("Already at the first table cell")
            },
        );
    }
    true
}

fn table_enter(ui: &AppWindow, shared: &Shared) -> bool {
    if !cursor_in_table_row(shared) {
        return false;
    }
    if cursor_in_table_cell(shared) {
        let exit = {
            let controller = shared.tabs.borrow();
            let cursor = controller.cursor();
            let source = controller.document().text();
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.table_exit_edit(source, cursor))
        };
        if let Some(edit) = exit {
            // The insertion point sits on the table block's read-only
            // boundary, so apply the newline through the structural table
            // path instead of the editable-range guard used by ordinary
            // Enter.
            apply_structural_edit(
                ui,
                shared,
                edit.range,
                &edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            );
        } else {
            move_or_select(ui, shared, CaretMotion::Down, false);
        }
    }
    true
}

#[derive(Clone, Copy)]
enum HistoryDirection {
    Undo,
    Redo,
}

pub(crate) fn undo(ui: &AppWindow, shared: &Shared) {
    apply_history(ui, shared, HistoryDirection::Undo);
}

pub(crate) fn redo(ui: &AppWindow, shared: &Shared) {
    apply_history(ui, shared, HistoryDirection::Redo);
}

/// Apply one history transaction without resetting the reader's viewport.
///
/// A full rebuild recreates the lazy row model, which makes the overlay
/// scrollbar re-estimate `content-height` after every undo. Common edits use
/// the same incremental single-row path as typing; structural transactions
/// fall back to a rebuild whose source anchor is translated through the net
/// edit. Both paths deliberately keep an off-screen caret out of the scroll
/// calculation, so undo never pulls the viewport back to the restored cursor.
fn apply_history(ui: &AppWindow, shared: &Shared, direction: HistoryDirection) {
    hide_inline_link_completion(ui, shared);
    end_preedit_preview(ui, shared);
    clear_context_menu(ui, shared);
    let (old_selection_rows, old_caret_row) = local_edit_visual_context(shared);
    let change = match direction {
        HistoryDirection::Undo => shared.tabs.borrow_mut().undo_applied(),
        HistoryDirection::Redo => shared.tabs.borrow_mut().redo_applied(),
    };
    let Some(change) = change else {
        super::refresh_ui_status(ui, shared);
        if !ui.get_hidden_focused() {
            ui.invoke_focus_hidden();
        }
        return;
    };
    super::dismiss_all_errors(shared);
    if try_apply_local_edit(
        ui,
        shared,
        &change.range,
        &change.replacement,
        &old_selection_rows,
        old_caret_row,
        false,
    ) {
        return;
    }
    rebuild_inner(
        ui,
        shared,
        RebuildScroll::KeepSourceEdited {
            range: change.range,
            replacement_len: change.replacement.len(),
        },
        false,
    );
    finish_document_change(ui, shared);
}

fn move_or_select(ui: &AppWindow, shared: &Shared, motion: CaretMotion, shift: bool) -> bool {
    let (next, anchor) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let cursor = controller.cursor();
        let selection = controller.selection();
        let next = {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return true;
            };
            let next = if !shift {
                collapse_selection(motion, &selection)
                    .unwrap_or_else(|| layout.move_caret(source, cursor, motion))
            } else {
                layout.move_caret(source, cursor, motion)
            };
            // A plain arrow collapsing a selection can land on table chrome
            // without going through `move_caret`.
            layout.snap_table_caret(next)
        };
        let anchor = if shift { controller.anchor() } else { next };
        (next, anchor)
    };
    shared.tabs.borrow_mut().update_cursor(next, anchor);
    finish_selection(ui, shared);
    true
}

/// Target caret for a plain horizontal arrow over a non-empty selection.
///
/// Left collapses to the first selected character and Right to the right of
/// the last one, independently of whether the mouse or Shift+arrow created
/// the selection (and thus of which end currently owns the focus).
fn collapse_selection(motion: CaretMotion, selection: &Range<usize>) -> Option<usize> {
    if selection.is_empty() {
        return None;
    }
    match motion {
        CaretMotion::Left => Some(selection.start),
        CaretMotion::Right => Some(selection.end),
        _ => None,
    }
}

fn page_move(ui: &AppWindow, shared: &Shared, up: bool, shift: bool) -> bool {
    let (cursor, anchor) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let mut cursor = controller.cursor();
        let motion = if up {
            CaretMotion::Up
        } else {
            CaretMotion::Down
        };
        for _ in 0..12 {
            let next = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or(cursor, |layout| layout.move_caret(source, cursor, motion))
            };
            if next == cursor {
                break;
            }
            cursor = next;
        }
        let anchor = if shift { controller.anchor() } else { cursor };
        (cursor, anchor)
    };
    shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    finish_selection(ui, shared);
    true
}

fn finish_selection(ui: &AppWindow, shared: &Shared) {
    finish_selection_inner(ui, shared, false);
}

/// Apply a click-driven caret/selection change while keeping the viewport
/// under the clicked row. Right-click retargeting and menu actions operate on
/// a visible row, so revealing an average-space caret would scroll away from
/// the menu anchor on tall rows or near the viewport edge.
fn finish_pointer_click(ui: &AppWindow, shared: &Shared) {
    hide_inline_link_completion(ui, shared);
    update_selection(shared);
    sync_caret_after_pointer_click(ui, shared);
    super::refresh_ui_status(ui, shared);
}

/// Selection update for a pointer press/move. The active-row wrap and the
/// caret auto-scroll are deferred so the pressed `TouchArea` is not recycled
/// mid-drag; see [`sync_caret_for_pointer`].
fn finish_pointer_selection(ui: &AppWindow, shared: &Shared) {
    shared.wysiwyg.borrow_mut().pointer_selection_active = true;
    finish_selection_inner(ui, shared, true);
}

fn finish_selection_inner(ui: &AppWindow, shared: &Shared, pointer_gesture: bool) {
    hide_inline_link_completion(ui, shared);
    update_selection(shared);
    if pointer_gesture {
        sync_caret_for_pointer(ui, shared);
    } else {
        sync_caret(ui, shared);
    }
    super::refresh_ui_status(ui, shared);
}

/// Whether the source range touches a WYSIWYG code-block row.
fn layout_touches_code_block(layout: &WysiwygLayout, selection: &Range<usize>) -> bool {
    if selection.is_empty() {
        return layout
            .caret_position(selection.start)
            .is_some_and(|position| layout.row(position.row).kind == RowKind::CodeBlock);
    }
    let first = layout.row_for_offset(selection.start);
    let last = layout.row_for_offset(selection.end.saturating_sub(1));
    layout
        .rows
        .iter_range(first..last + 1)
        .any(|row| row.kind == RowKind::CodeBlock)
}

/// Whether the source offset is on a WYSIWYG code-block row.
fn offset_is_code_block(shared: &Shared, offset: usize) -> bool {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    layout_touches_code_block(layout, &(offset..offset))
}

/// Whether any row touched by the current selection is a code block.
///
/// Block-level list/quote commands must not rewrite fenced or indented code
/// content in Wysiwyg mode.
pub(crate) fn selection_touches_code_block(shared: &Shared) -> bool {
    let selection = shared.tabs.borrow().selection();
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    layout_touches_code_block(layout, &selection)
}

/// Source-mode Backspace/Delete: plain grapheme or selection removal.
///
/// Wysiwyg additionally removes whole list prefixes and table cells; Source
/// must stay byte-literal like the native editor it replaces.
fn source_delete(ui: &AppWindow, shared: &Shared, forward: bool) {
    let (selection, cursor, source) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.document().text().to_owned(),
        )
    };
    let range = if !selection.is_empty() {
        selection
    } else {
        let motion = if forward {
            CaretMotion::Right
        } else {
            CaretMotion::Left
        };
        let next = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .map_or(cursor, |layout| layout.move_caret(&source, cursor, motion))
        };
        if next == cursor {
            return;
        }
        if forward { cursor..next } else { next..cursor }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}

fn delete_backward(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Source {
        source_delete(ui, shared, false);
        return;
    }
    let selection = shared.tabs.borrow().selection();
    if !selection.is_empty() && delete_table_cell_selection(ui, shared, &selection) {
        return;
    }
    let (in_table, table_range) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if !layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some())
        {
            (false, None)
        } else if table_cell_context(layout, cursor).is_some() {
            if !selection.is_empty() {
                (
                    true,
                    layout.is_editable_range(&selection).then_some(selection),
                )
            } else {
                (true, table_delete_range(layout, source, cursor, false))
            }
        } else {
            (true, None)
        }
    };
    if in_table {
        if let Some(range) = table_range {
            let after = range.start;
            apply_range(ui, shared, range, "", after, after);
        }
        return;
    }

    let range = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        if selection.is_empty()
            && !offset_is_code_block(shared, cursor)
            && let Some(range) = wysiwyg::list_prefix_removal(source, cursor)
        {
            range
        } else if selection.is_empty() {
            if cursor == 0 {
                return;
            }
            let boundary = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or(TableBoundaryBackspace::Normal, |layout| {
                        table_boundary_backspace(layout, source, cursor)
                    })
            };
            match boundary {
                TableBoundaryBackspace::Remove(range) => range,
                TableBoundaryBackspace::Ignore => return,
                TableBoundaryBackspace::Normal => {
                    let previous = {
                        let state = shared.wysiwyg.borrow();
                        state.layout.as_ref().map_or(cursor, |layout| {
                            layout.move_caret(source, cursor, CaretMotion::Left)
                        })
                    };
                    previous..cursor
                }
            }
        } else {
            selection
        }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}

fn delete_forward(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Source {
        source_delete(ui, shared, true);
        return;
    }
    let selection = shared.tabs.borrow().selection();
    if !selection.is_empty() && delete_table_cell_selection(ui, shared, &selection) {
        return;
    }
    let (in_table, table_range) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if !layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some())
        {
            (false, None)
        } else if table_cell_context(layout, cursor).is_some() {
            if !selection.is_empty() {
                (
                    true,
                    layout.is_editable_range(&selection).then_some(selection),
                )
            } else {
                (true, table_delete_range(layout, source, cursor, true))
            }
        } else {
            (true, None)
        }
    };
    if in_table {
        if let Some(range) = table_range {
            let after = range.start;
            apply_range(ui, shared, range, "", after, after);
        }
        return;
    }

    let range = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        if selection.is_empty() {
            if cursor >= source.len() {
                return;
            }
            let next = {
                let state = shared.wysiwyg.borrow();
                state.layout.as_ref().map_or(cursor, |layout| {
                    layout.move_caret(source, cursor, CaretMotion::Right)
                })
            };
            cursor..next
        } else {
            selection
        }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}

/// Normalize clipboard/IME text before computing insertion offsets.
///
/// The controller stores LF for every newline. Measuring the caret from the
/// raw clipboard bytes overshoots by one byte per CRLF/CR newline when the
/// paste lands before existing text, leaving the caret inside a following
/// line.
fn normalize_insert_text(text: &str) -> String {
    file_service::normalize_newlines(text).0
}

fn insert_text(ui: &AppWindow, shared: &Shared, text: &str) {
    let normalized = normalize_insert_text(text);
    let text = normalized.as_str();
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let (in_table_row, table_cell, selection_editable) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let in_table_row = layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some());
        (
            in_table_row,
            table_cell_context(layout, cursor),
            layout.is_editable_range(&selection),
        )
    };
    if let Some(cell_range) = table_cell {
        let sanitized = markdown::escape_cell_text(text);
        if sanitized.is_empty() {
            return;
        }
        let range = if selection.is_empty() {
            let at = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or(cursor, |layout| layout.table_snap_editable_offset(cursor))
            };
            let at = at.clamp(cell_range.start, cell_range.end);
            at..at
        } else if selection_editable {
            selection
        } else {
            return;
        };
        let cursor_after = range.start + sanitized.len();
        apply_range(ui, shared, range, &sanitized, cursor_after, cursor_after);
        return;
    }
    if in_table_row {
        return;
    }

    let range = if selection.is_empty() {
        cursor..cursor
    } else {
        selection
    };
    let cursor_after = range.start + text.len();
    apply_range(ui, shared, range, text, cursor_after, cursor_after);
}

fn insert_newline(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Source {
        let (selection, cursor) = {
            let controller = shared.tabs.borrow();
            (controller.selection(), controller.cursor())
        };
        let range = if selection.is_empty() {
            cursor..cursor
        } else {
            selection
        };
        let cursor_after = range.start + 1;
        apply_range(ui, shared, range, "\n", cursor_after, cursor_after);
        return;
    }
    if cursor_in_table_row(shared) {
        // Enter inside a table is owned by [`table_enter`]; keep the generic
        // paragraph split out of table chrome in case this helper is reused.
        return;
    }
    if let Some(edit) = enter_fence_edit(shared) {
        apply_range(
            ui,
            shared,
            edit.range,
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        );
        return;
    }
    let code_context = {
        let selection = shared.tabs.borrow().selection();
        if selection.is_empty() {
            offset_is_code_block(shared, selection.start)
        } else {
            selection_touches_code_block(shared)
        }
    };
    let (range, inserted, cursor_after, anchor_after) = {
        let controller = shared.tabs.borrow();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let source = controller.document().text();
        if code_context {
            if selection.is_empty() {
                let inserted = "
"
                .to_owned();
                let after = cursor + inserted.len();
                (cursor..cursor, inserted, after, after)
            } else {
                let inserted = "
"
                .to_owned();
                let after = selection.start + inserted.len();
                (selection, inserted, after, after)
            }
        } else if !selection.is_empty() {
            let inserted = wysiwyg::block_continuation(source, selection.start)
                .unwrap_or_else(|| "\n".to_owned());
            let after = selection.start + inserted.len();
            (selection, inserted, after, after)
        } else if let Some(edit) = wysiwyg::empty_list_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::empty_footnote_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::empty_quote_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::enter_edit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else {
            let inserted = "\n".to_owned();
            let after = cursor + inserted.len();
            (cursor..cursor, inserted, after, after)
        }
    };
    apply_range(ui, shared, range, &inserted, cursor_after, anchor_after);
}

/// Auto-close edit for Enter on an unclosed code fence opening line.
///
/// Only Wysiwyg with an empty selection outside an active IME composition
/// reaches the fence helper; Source, read-only preview and selections keep the
/// literal newline path.
fn enter_fence_edit(shared: &Shared) -> Option<wysiwyg::FormatEdit> {
    if shared.wysiwyg.borrow().preedit_active {
        return None;
    }
    let controller = shared.tabs.borrow();
    if controller.view_mode() != ViewMode::Wysiwyg || !controller.selection().is_empty() {
        return None;
    }
    wysiwyg::fence_enter(controller.document().text(), controller.cursor())
}

/// Visual rows covered by the current selection and the caret's visual row.
///
/// Local edits notify the old rows so a selection that moved after a row
/// insert/delete cannot keep a stale highlight. Command and history paths
/// share this snapshot instead of duplicating the mapping.
fn local_edit_visual_context(shared: &Shared) -> (Vec<usize>, Option<usize>) {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let caret = controller.cursor();
    let state = shared.wysiwyg.borrow();
    state.layout.as_ref().map_or((Vec::new(), None), |layout| {
        let selection_rows = layout
            .selection_visual_range(&selection)
            .map(|rows| (*rows.start()..=*rows.end()).collect::<Vec<_>>())
            .unwrap_or_default();
        let caret_row = layout
            .caret_position(caret)
            .map(|position| layout.row(position.row).visual_start() + position.line);
        (selection_rows, caret_row)
    })
}

/// Apply one edit without letting `ensure-caret-visible` move the viewport.
fn sync_caret_preserving_viewport(ui: &AppWindow, shared: &Shared) {
    let previous = ui.get_suppress_caret_scroll();
    ui.set_suppress_caret_scroll(true);
    sync_caret(ui, shared);
    ui.set_suppress_caret_scroll(previous);
}

fn apply_range(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
    cursor: usize,
    anchor: usize,
) {
    // Any real document change ends an inline composition first; otherwise
    // the preview bytes would be treated as document text by the range math.
    end_preedit_preview(ui, shared);
    if shared.tabs.borrow().is_read_only() {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
        return;
    }
    let editable = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .is_some_and(|layout| layout.is_editable_range(&range))
    };
    if !editable {
        shared.tabs.borrow_mut().set_error(readonly_block_error());
        super::refresh_ui_status(ui, shared);
        sync_caret(ui, shared);
        return;
    }

    // Capture the old selection/caret rows before the controller changes the
    // document. The local-edit notification path needs the pre-edit visual
    // indices to clear selection painting on rows that are about to shift.
    let (old_selection_rows, old_caret_row) = local_edit_visual_context(shared);

    let applied = shared.tabs.borrow_mut().replace_source_range_applied(
        range.clone(),
        replacement,
        cursor,
        anchor,
    );
    if let Some(applied) = applied {
        super::dismiss_all_errors(shared);
        // Ordered-list renumbering can expand the edit beyond this row; use
        // the controller's actual range/replacement so the local layout path
        // never misses a marker change. Multi-row edits fall back to rebuild.
        if !try_apply_local_edit(
            ui,
            shared,
            &applied.range,
            &applied.replacement,
            &old_selection_rows,
            old_caret_row,
            true,
        ) {
            super::after_edit_with_scroll_edit(
                ui,
                shared,
                applied.range,
                applied.replacement.len(),
            );
        }
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
    refresh_inline_link_completion(ui, shared);
}

/// Apply a single-row edit without reparsing Markdown or resetting the
/// `ListView` model. Returns `false` when the layout says the edit is
/// structural and must take the full rebuild path.
fn try_apply_local_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: &Range<usize>,
    replacement: &str,
    old_selection_rows: &[usize],
    old_caret_row: Option<usize>,
    reveal_caret: bool,
) -> bool {
    let started = Instant::now();
    let (selection, caret, document_key) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            (
                controller.document_serial(),
                controller.document().revision(),
            ),
        )
    };
    let previous_key = (document_key.0, document_key.1.saturating_sub(1));
    // Auto-scrolling edits reveal the caret as usual. History operations pass
    // `false` so an undo never moves a reader who scrolled away from it; the
    // anchor also restores the top row if the active-row wrap resets the model.
    let preserve_anchor = if reveal_caret {
        None
    } else {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| capture_scroll_anchor(ui, layout))
    };
    let scroll_generation = if reveal_caret {
        None
    } else {
        Some(shared.begin_scroll_restore())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let previous_layout = state.layout.clone();
    let Some(mut layout) = state.layout.take() else {
        return false;
    };
    let analysis_window = layout.analysis_edit_window(range, replacement);
    state.rows_model.detach_layout();
    let Some(edit) = Rc::make_mut(&mut layout).apply_local_edit(range.clone(), replacement) else {
        state.rows_model.update_layout_keep_syntax(layout.clone());
        state.layout = Some(layout);
        return false;
    };

    let mut caret_position = layout
        .caret_position(caret)
        .map_or((0, 0), |position| (position.row, position.local));
    let affected = Rc::make_mut(&mut layout).set_marker_focus(
        Some((caret_position.0, caret_position.1)),
        selection.clone(),
    );
    let wrap_changed = !affected.is_empty();
    if wrap_changed {
        caret_position = layout
            .caret_position(caret)
            .map_or((0, 0), |position| (position.row, position.local));
    }
    let content_width = layout.ui_content_width();
    // Table cell edits can change column widths; clamp this table's preserved
    // horizontal offset to the new scroll limit and notify every physical row
    // so the scrollbar max/geometry is rebuilt.
    let table_scroll = edit.table_rows.as_ref().and_then(|rows| {
        let row = layout.rows.get(rows.start)?;
        let info = row.table.as_ref()?;
        Some((info.table_index, layout.table_scroll_limit(&row)))
    });
    let edit_row = edit.row;
    let old_visual_count = edit.old_visual_count;
    let new_visual_count = edit.new_visual_count;
    let byte_delta = edit.byte_delta;
    let tables_changed = edit.tables_changed;
    let table_state = tables_changed.then(|| {
        let readonly = layout.readonly_ranges();
        let offsets = table_scroll_offsets_for_layout(ui, previous_layout.as_deref(), &layout);
        (readonly, offsets)
    });
    state
        .rows_model
        .update_layout_after_edit(layout.clone(), edit_row);
    if wrap_changed {
        let tail_padding = tail_padding_for(ui, &layout);
        state.rows_model.set_tail_padding_silent(tail_padding);
        state
            .rows_model
            .reset(layout.clone(), selection, caret_position);
        reset_first_row_report(ui);
    } else {
        state.rows_model.notify_local_edit(
            edit,
            old_selection_rows,
            old_caret_row,
            selection,
            caret_position,
        );
    }
    state.layout = Some(layout);
    drop(state);

    shared.update_analysis_cache_after_edit(previous_key, document_key, analysis_window);
    if let Some((readonly, offsets)) = table_state {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_wysiwyg_readonly_ranges(readonly);
        ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(offsets)));
    } else {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .shift_wysiwyg_readonly_cache(range.start, byte_delta);
    }
    if let Some((table_index, limit)) = table_scroll {
        let offsets = ui.get_table_scroll_offsets();
        if let Some(current) = offsets.row_data(table_index)
            && current > limit
        {
            offsets.set_row_data(table_index, limit);
        }
    }
    publish_layout_geometry(ui, shared, content_width);
    if reveal_caret {
        sync_caret(ui, shared);
    } else {
        sync_caret_preserving_viewport(ui, shared);
    }
    if let (Some(anchor), Some(generation)) = (preserve_anchor, scroll_generation) {
        restore_scroll_anchor(ui, shared, anchor);
        schedule_scroll_restore(ui, shared, anchor, generation);
    }
    // A local edit can cross the viewport height threshold. Update the
    // scroll-past-end padding after the caret sync so the new row count cannot
    // change the average-height coordinate space under that scroll.
    update_tail_padding(ui, shared);
    super::refresh_ui_status(ui, shared);
    super::schedule_document_meta(ui, shared);
    super::schedule_recovery(ui, shared);
    if !ui.get_hidden_focused() {
        ui.invoke_focus_hidden();
    }
    if std::env::var_os("CHAINNOTE_WYSIWYG_TRACE").is_some() {
        use std::io::Write as _;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/wysiwyg-w1-perf.log")
        {
            let _ = writeln!(
                log,
                "local_edit_ms={:.3} row={} visual_delta={} old_lines={} new_lines={}",
                started.elapsed().as_secs_f64() * 1000.0,
                edit_row,
                new_visual_count as isize - old_visual_count as isize,
                old_visual_count,
                new_visual_count,
            );
        }
    }
    true
}

/// Plain text for search seeding from the current selection.
///
/// Wysiwyg selections use the painted text (Markdown syntax markers removed)
/// while Source mode keeps the exact source bytes. Clipboard/cut uses
/// [`selected_clipboard_text`] instead.
pub(crate) fn selected_display_text(shared: &Shared) -> Option<String> {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let source_text = controller.selected_text().map(str::to_owned);
    if controller.view_mode() != ViewMode::Wysiwyg {
        return source_text;
    }
    let state = shared.wysiwyg.borrow();
    match state.layout.as_ref() {
        Some(layout) => {
            let text = layout.visible_text_for_range(controller.document().text(), &selection);
            (!text.is_empty()).then_some(text)
        }
        None => source_text,
    }
}

/// Markdown source for clipboard/cut from the current selection.
///
/// Wysiwyg selections map back to the Markdown source and complete inline
/// marker runs around whole visible runs, so copying rendered bold/link text
/// keeps the syntax. Block prefixes (heading/list/quote/task) are never added:
/// copying `title` from `# title` yields `title`, while a selection that starts
/// at the source line beginning still keeps the prefix. Source mode keeps its
/// exact-source path. The find bar still uses [`selected_display_text`] so its
/// initial query stays the painted text.
pub(crate) fn selected_clipboard_text(shared: &Shared) -> Option<String> {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    if selection.is_empty() {
        return None;
    }
    if controller.view_mode() != ViewMode::Wysiwyg {
        return controller.selected_text().map(str::to_owned);
    }
    let state = shared.wysiwyg.borrow();
    match state.layout.as_ref() {
        Some(layout) => {
            let text = layout.markdown_text_for_range(controller.document().text(), &selection);
            (!text.is_empty()).then_some(text)
        }
        None => controller.selected_text().map(str::to_owned),
    }
}

fn copy(ui: &AppWindow, shared: &Shared) {
    if let Some(text) = selected_clipboard_text(shared) {
        set_clipboard_text(&text);
    }
    sync_caret_preserving_viewport(ui, shared);
    super::refresh_ui_status(ui, shared);
}

fn close_context_menu(ui: &AppWindow) {
    ui.set_context_menu_visible(false);
    ui.set_context_menu_on_image(false);
    ui.set_context_format_menu_visible(false);
    ui.set_context_insert_menu_visible(false);
}

fn current_context_target(shared: &Shared) -> Option<ContextMenuTarget> {
    shared.wysiwyg.borrow().context.clone()
}

/// Context-menu copy of the selected Markdown source (the normal Ctrl+C path).
pub(crate) fn copy_markdown_from_menu(ui: &AppWindow, shared: &Shared) {
    copy(ui, shared);
    close_context_menu(ui);
    ui.invoke_focus_hidden();
}

/// Context-menu copy of the painted text, without Markdown syntax markers.
pub(crate) fn copy_plain_text(ui: &AppWindow, shared: &Shared) {
    if let Some(text) = selected_display_text(shared) {
        set_clipboard_text(&text);
    }
    close_context_menu(ui);
    sync_caret_preserving_viewport(ui, shared);
    super::refresh_ui_status(ui, shared);
    ui.invoke_focus_hidden();
}

/// Context-menu cut uses the same controller edit path as Ctrl+X.
pub(crate) fn cut_from_menu(ui: &AppWindow, shared: &Shared) {
    close_context_menu(ui);
    cut(ui, shared);
    ui.invoke_focus_hidden();
}

/// Context-menu paste uses the same clipboard/insert path as Ctrl+V.
pub(crate) fn paste_from_menu(ui: &AppWindow, shared: &Shared) {
    close_context_menu(ui);
    paste(ui, shared);
    ui.invoke_focus_hidden();
}

/// Open the link captured by the right-click, not the caret's link.
pub(crate) fn open_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let link = current_context_target(shared).and_then(|target| target.link);
    close_context_menu(ui);
    if let Some(link) = link {
        open_link(ui, shared, &link);
    }
}

/// Copy the destination of the link captured by the right-click.
pub(crate) fn copy_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let destination = current_context_target(shared).and_then(|target| target.link);
    close_context_menu(ui);
    if let Some(target) = destination {
        set_clipboard_text(&target.destination);
    }
    sync_caret_preserving_viewport(ui, shared);
    super::refresh_ui_status(ui, shared);
    ui.invoke_focus_hidden();
}

/// Prefill the link dialog for the link captured by the right-click.
pub(crate) fn edit_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    let Some(offset) = offset else {
        return;
    };
    shared.tabs.borrow_mut().update_cursor(offset, offset);
    finish_pointer_click(ui, shared);
    prepare_link_edit(ui, shared);
}

/// Remove one link's Markdown syntax while keeping its text.
pub(crate) fn remove_link_from_menu(ui: &AppWindow, shared: &Shared) {
    let edit = current_context_target(shared).and_then(|target| {
        let controller = shared.tabs.borrow();
        wysiwyg::remove_link(controller.document().text(), target.offset)
    });
    close_context_menu(ui);
    let Some(edit) = edit else {
        ui.invoke_focus_hidden();
        return;
    };
    apply_range(
        ui,
        shared,
        edit.range,
        &edit.replacement,
        edit.cursor_after,
        edit.anchor_after,
    );
    ui.invoke_focus_hidden();
}

/// Reload one image row in the current document model.
///
/// Only the image cache and the affected row notifications are touched; the
/// controller document, history, dirty state, caret and selection are never
/// read or written.
pub(crate) fn refresh_image_row(shared: &Shared, image: &wysiwyg::ImageInfo) -> Option<String> {
    let rows_model = shared.wysiwyg.borrow().rows_model.clone();
    rows_model.refresh_image(image)
}

/// Force reload the local image row captured by the right-click menu.
pub(crate) fn refresh_image_from_menu(ui: &AppWindow, shared: &Shared) {
    let image = current_context_target(shared).and_then(|target| target.image);
    close_context_menu(ui);
    if let Some(image) = image
        && let Some(error) = refresh_image_row(shared, &image)
    {
        super::set_transient_error(ui, shared, error);
    }
    ui.invoke_focus_hidden();
}

fn cut(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_read_only() {
        return;
    }
    let selection = shared.tabs.borrow().selection();
    if selection.is_empty() {
        return;
    }
    copy(ui, shared);
    if delete_table_cell_selection(ui, shared, &selection) {
        return;
    }
    // Cutting an escaped character also removes its hidden backslash so the
    // remaining source never shows a stray `\`.
    let delete_range = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .map_or_else(|| selection.clone(), |layout| layout.cut_range(&selection))
    };
    let cursor = delete_range.start;
    apply_range(ui, shared, delete_range, "", cursor, cursor);
}

/// Where a pasted image block may land.
enum ImagePasteTarget {
    Editable(Range<usize>),
    Table,
    ReadOnly,
    NotReady,
}

/// Whether an image paste can insert a standalone block at the current caret.
///
/// Image blocks are line-based, so table cells are rejected instead of
/// escaping the Markdown into cell text. Read-only placeholders keep the same
/// guard as `insert_text`/`apply_range`.
fn image_paste_target(shared: &Shared) -> ImagePasteTarget {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let cursor = controller.cursor();
    let range = if selection.is_empty() {
        cursor..cursor
    } else {
        selection
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return ImagePasteTarget::NotReady;
    };
    // `insert_text` decides between block insertion and cell insertion from
    // the caret, while the selection may start outside the table. Reject when
    // either edge or the caret is in a table row so no escaped Markdown is
    // written into a cell.
    if [range.start, range.end.saturating_sub(1), cursor]
        .into_iter()
        .any(|offset| {
            layout
                .rows
                .get(layout.row_for_offset(offset))
                .is_some_and(|row| row.table.is_some())
        })
    {
        return ImagePasteTarget::Table;
    }
    if layout.is_editable_range(&range) {
        ImagePasteTarget::Editable(range)
    } else {
        ImagePasteTarget::ReadOnly
    }
}

/// Report why an image block cannot land at the current caret.
fn image_insert_target(ui: &AppWindow, shared: &Shared) -> Option<Range<usize>> {
    match image_paste_target(shared) {
        ImagePasteTarget::Editable(range) => Some(range),
        ImagePasteTarget::Table => {
            super::set_transient_error(
                ui,
                shared,
                i18n::tr("Images cannot be inserted into table cells"),
            );
            sync_caret(ui, shared);
            None
        }
        ImagePasteTarget::ReadOnly => {
            shared.tabs.borrow_mut().set_error(readonly_block_error());
            super::refresh_ui_status(ui, shared);
            sync_caret(ui, shared);
            None
        }
        ImagePasteTarget::NotReady => {
            sync_caret(ui, shared);
            None
        }
    }
}

/// Insert image sources as standalone Markdown image rows at an already
/// validated caret range.
///
/// Every image is copied or written into `<doc>/assets/` before the Markdown
/// is inserted, so a failed write never changes the document. Unsaved documents
/// run the normal Save As flow first and only continue after a successful save.
fn insert_image_sources_at(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    sources: &[image_paste::ImageSource],
    ignored: usize,
) {
    let Some(document_path) = super::ensure_image_document_path(ui, shared) else {
        sync_caret(ui, shared);
        return;
    };
    match image_paste::paste_image_sources(Some(&document_path), sources) {
        Ok(pasted) => {
            // A pasted copy can fulfill a destination that is cached as
            // missing; drop old placeholders before the rebuild.
            shared.wysiwyg.borrow().rows_model.clear_images();
            let source = shared.tabs.borrow().document().text().to_owned();
            let text = image_paste::isolate_block(&source, &range, &pasted.markdown);
            insert_text(ui, shared, &text);
            if ignored > 0 {
                super::set_transient_error(
                    ui,
                    shared,
                    i18n::trf(
                        "Pasted {count} images; ignored {ignored} non-image files",
                        &[
                            ("count", pasted.count().to_string()),
                            ("ignored", ignored.to_string()),
                        ],
                    ),
                );
            }
        }
        Err(error) => {
            super::set_transient_error(ui, shared, error.user_message());
            sync_caret(ui, shared);
        }
    }
}

/// Insert image sources as standalone Markdown image rows.
fn insert_image_sources(
    ui: &AppWindow,
    shared: &Shared,
    sources: &[image_paste::ImageSource],
    ignored: usize,
) {
    let Some(range) = image_insert_target(ui, shared) else {
        return;
    };
    insert_image_sources_at(ui, shared, range, sources, ignored);
}

/// Insert file-manager image copies as standalone Markdown image rows.
fn insert_image_files(ui: &AppWindow, shared: &Shared, files: &[PathBuf], ignored: usize) {
    let sources: Vec<image_paste::ImageSource> = files
        .iter()
        .cloned()
        .map(image_paste::ImageSource::File)
        .collect();
    insert_image_sources(ui, shared, &sources, ignored);
}

/// Encode a clipboard bitmap to PNG and insert it as a standalone image row.
fn insert_clipboard_bitmap(
    ui: &AppWindow,
    shared: &Shared,
    image: platform_clipboard::ClipboardImage,
) {
    let Some(range) = image_insert_target(ui, shared) else {
        return;
    };
    let png = match image_paste::encode_png_rgba(image.width, image.height, image.rgba) {
        Ok(bytes) => bytes,
        Err(error) => {
            super::set_transient_error(ui, shared, error.user_message());
            sync_caret(ui, shared);
            return;
        }
    };
    let name = image_paste::clipboard_image_name(SystemTime::now());
    let source = image_paste::ImageSource::Bytes { name, bytes: png };
    insert_image_sources_at(ui, shared, range, std::slice::from_ref(&source), 0);
}

/// Context-menu “Insert → Image…” picker.
pub(crate) fn insert_image_from_menu(ui: &AppWindow, shared: &Shared) {
    close_context_menu(ui);
    if shared.tabs.borrow().is_closing() {
        ui.invoke_focus_hidden();
        return;
    }
    // Reject read-only blocks and table cells before opening the native picker.
    if image_insert_target(ui, shared).is_none() {
        ui.invoke_focus_hidden();
        return;
    }
    let window_handle = ui.window().window_handle();
    match chainnote::app::platform::file_dialog::pick_images(Some(&window_handle)) {
        Ok(Some(files)) if !files.is_empty() => {
            insert_image_files(ui, shared, &files, 0);
        }
        Ok(_) => {
            ui.invoke_focus_hidden();
        }
        Err(error) => {
            super::set_transient_error(ui, shared, error.user_message());
            ui.invoke_focus_hidden();
        }
    }
}

fn paste(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_read_only() {
        sync_caret(ui, shared);
        return;
    }
    let mut clipboard = arboard::Clipboard::new().ok();
    let files = clipboard
        .as_mut()
        .and_then(|clipboard| platform_clipboard::read_file_list_from(clipboard).ok())
        .unwrap_or_default();
    let (images, ignored) = image_paste::split_image_files(&files);
    if !images.is_empty() {
        insert_image_files(ui, shared, &images, ignored.len());
        return;
    }
    let mut image_error = None;
    let clipboard_image = clipboard.as_mut().and_then(|clipboard| {
        match platform_clipboard::read_image_from(clipboard) {
            Ok(image) => image,
            Err(error) => {
                image_error = Some(error);
                None
            }
        }
    });
    if let Some(image) = clipboard_image {
        insert_clipboard_bitmap(ui, shared, image);
        return;
    }
    let text = clipboard
        .and_then(|mut clipboard| clipboard.get_text().ok())
        .unwrap_or_default();
    if text.is_empty() {
        if let Some(error) = image_error {
            super::set_transient_error(ui, shared, error.user_message());
        }
        sync_caret(ui, shared);
        return;
    }
    insert_text(ui, shared, &text);
}

/// Distance from the top of a row's text flow to the painted strike line.
///
/// Slint top-aligns the line box at the text-flow origin, so the font ascent
/// is the baseline offset for that origin. The line is centered on the cap
/// body (`cap-height / 2` above the baseline), which matches the reference
/// rendering for mixed `abcABC中文` runs. When the face does not report a cap
/// height, the x-height and finally a design fallback are used. The ascent and
/// cap height are measured from Slint's own text layout so the line follows a
/// fallback font instead of a per-size magic fraction.
fn strike_offset_for_row(row: &LayoutRow) -> f32 {
    /// Typical strikeout position when the face reports neither a cap height
    /// nor an x-height.
    const STRIKE_ABOVE_BASELINE_EM: f32 = 0.30;
    let metrics = row.metrics();
    let above_baseline = if metrics.cap_height > 0.0 {
        metrics.cap_height / 2.0
    } else if metrics.x_height > 0.0 {
        metrics.x_height / 2.0
    } else {
        STRIKE_ABOVE_BASELINE_EM
    };
    row.font_size * (metrics.ascent - above_baseline)
}

/// Distance from the text-flow top to the link underline.
///
/// The line sits just below the baseline, using the same measured ascent as the
/// strikeout and caret box so fallback fonts and font scaling stay aligned.
fn link_offset_for_row(row: &LayoutRow) -> f32 {
    const UNDERLINE_BELOW_BASELINE_EM: f32 = 0.08;
    let offset = row.font_size * (row.metrics().ascent + UNDERLINE_BELOW_BASELINE_EM);
    let max_offset = (row.line_height - 1.0 - text_top_for_row(row)).max(0.0);
    offset.min(max_offset)
}

/// Horizontal segments of decorated runs on one visual line.
///
/// Link underlines, strikethrough lines and footnote pills all measure the
/// same visible-marker geometry; keeping one implementation prevents the
/// decorations from drifting apart when the active row reveals markers or an
/// IME composition replaces the text underneath.
fn decorated_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
    ime: Option<&Range<usize>>,
    decorated: impl Fn(&wysiwyg::StyleSpan) -> bool,
) -> Vec<RichStrike> {
    let visual = row.visual_line(line);
    row.spans
        .iter()
        .filter(|span| decorated(span))
        .filter_map(|span| {
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                return None;
            }
            // The preedit box replaces the hidden selection text, so its
            // decoration must not paint through it.
            if ime.is_some_and(|ime| ime.start < end && ime.end > start) {
                return None;
            }
            let x1 = row.x_at_local_in_line_visible(start, line, visible_markers);
            let x2 = row.x_at_local_in_line_visible(end, line, visible_markers);
            (x2 > x1).then_some(RichStrike { x1, x2 })
        })
        .collect()
}

/// Horizontal segments of openable link text on one visual line.
///
/// Link text already uses the accent color; the underline is a second
/// affordance that does not rely on color alone. Markers and rejected
/// destinations stay undecorated.
fn link_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
    ime: Option<&Range<usize>>,
) -> Vec<RichStrike> {
    decorated_segments_for_line(row, line, visible_markers, ime, |span| {
        span.link && span.url.is_some() && !span.marker
    })
}

/// Horizontal segments of strikethrough runs on one visual line.
///
/// Slint's `Text` has no strikethrough property, so the UI paints a 1 px line
/// over each run.
fn strike_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
    ime: Option<&Range<usize>>,
) -> Vec<RichStrike> {
    decorated_segments_for_line(row, line, visible_markers, ime, |span| {
        span.strikethrough && !span.marker
    })
}

/// Decorative quote-bar positions for one row.
///
/// Bars are hidden while the literal `>` prefix is revealed on the active row,
/// otherwise the same quote level would be painted twice.
fn quote_bars_for_row(row: &LayoutRow, visible_markers: &[Range<usize>]) -> Vec<f32> {
    if wysiwyg::quote_prefix_visible(row, visible_markers) {
        Vec::new()
    } else {
        row.quote_bar_positions()
    }
}

/// Row-local IME replacement range clipped to one visual line.
///
/// `row` offsets are document-wide; the returned range is local to `row.text`.
fn ime_range_on_line(
    row: wysiwyg::RowView<'_>,
    visual: &wysiwyg::VisualLine,
    ime: Option<&Range<usize>>,
) -> Option<Range<usize>> {
    let ime = ime?;
    if ime.is_empty() {
        return None;
    }
    let start = ime
        .start
        .max(row.source_start())
        .saturating_sub(row.source_start())
        .clamp(visual.start, visual.end);
    let end = ime
        .end
        .min(row.source_end())
        .saturating_sub(row.source_start())
        .clamp(visual.start, visual.end);
    (start < end).then_some(start..end)
}

// The row DTO needs the layout cursor plus the IME replacement range; grouping
// them would only add indirection at the single model/test call sites.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_row(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    images: &mut ImageCache,
) -> RichRow {
    build_row_with_preedit(
        layout,
        index,
        line_index,
        selection,
        caret_row,
        caret_local,
        ime_selection,
        None,
        images,
    )
}

/// Test helper for rows without syntax highlighting.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn build_row_with_preedit(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    preedit: Option<&Range<usize>>,
    images: &mut ImageCache,
) -> RichRow {
    build_row_with_preedit_with_syntax(
        layout,
        index,
        line_index,
        selection,
        caret_row,
        caret_local,
        ime_selection,
        preedit,
        images,
        &[],
        app_settings::DEFAULT_INDENT_WIDTH,
    )
}

/// Resolve and decode the hidden inline images of one visual line.
///
/// The row geometry reserves a bounded slot independent of the decoded image,
/// so loading never changes wrapping. Cached failures keep the same slot and
/// show the compact alt/error placeholder.
fn inline_images_for_line(
    row: &LayoutRow,
    line_index: usize,
    visual: &Range<usize>,
    visible_markers: &[Range<usize>],
    images: &mut ImageCache,
) -> Vec<RichInlineImage> {
    let width = row.inline_image_width();
    let height = row.inline_image_height();
    let y = ((row.line_height - height) * 0.5).max(0.0);
    let mut result = Vec::new();
    for span in &row.spans {
        let Some(info) = span.image.as_ref() else {
            continue;
        };
        if !span.marker {
            continue;
        }
        let visible = visible_markers
            .iter()
            .any(|range| range.start <= span.range.start && range.end >= span.range.end);
        if visible || span.range.start < visual.start || span.range.end > visual.end {
            continue;
        }
        let cached = images.get(info);
        let show_image = cached.image.is_some();
        let image = cached.image.unwrap_or_default();
        let x = row.x_at_local_in_line_visible(span.range.start, line_index, visible_markers);
        result.push(RichInlineImage {
            x,
            y,
            width,
            height,
            image,
            show_image,
            alt: info.alt.as_str().into(),
            error: cached.error.unwrap_or_default().into(),
        });
    }
    result
}

/// Vertical guide positions for visible leading indentation on ordinary text
/// rows and whitespace-only blank lines. Each complete indent unit gets one
/// guide at the text edge it introduces.
fn indent_guides_for_row(
    row: &LayoutRow,
    prefix_start: f32,
    indent_width: u8,
    visible_markers: &[Range<usize>],
) -> Vec<f32> {
    if row.plain || !matches!(row.kind, RowKind::Paragraph | RowKind::Blank) {
        return Vec::new();
    }
    let leading = row.text.len() - row.text.trim_start_matches([' ', '\t']).len();
    if leading == 0 {
        return Vec::new();
    }
    let Some(prefix) = row.text.get(..leading) else {
        return Vec::new();
    };
    // Hidden structural indentation (for example the list container indent on
    // a continuation paragraph) occupies no cells, so it must not add a guide.
    // Whitespace-only blank rows still show guides for their Tab spaces even
    // though those marker spans are hidden.
    let visible_prefix = if row.kind == RowKind::Blank {
        prefix.to_owned()
    } else {
        let mut visible = String::with_capacity(leading);
        for offset in 0..leading {
            let hidden = row.spans.iter().any(|span| {
                span.marker
                    && span.range.start <= offset
                    && offset < span.range.end
                    && !visible_markers
                        .iter()
                        .any(|range| range.start <= span.range.start && range.end >= span.range.end)
            });
            if !hidden && let Some(byte) = prefix.as_bytes().get(offset) {
                visible.push(char::from(*byte));
            }
        }
        visible
    };
    let unit = if matches!(indent_width, 2 | 4) {
        f32::from(indent_width)
    } else {
        f32::from(app_settings::DEFAULT_INDENT_WIDTH)
    };
    let metrics = row.metrics();
    let columns = wysiwyg::columns_of(&visible_prefix, &metrics);
    let levels = (columns / unit + 0.001).floor() as usize;
    if levels == 0 {
        return Vec::new();
    }
    let char_width = row.char_width();
    (1..=levels)
        .map(|level| prefix_start + level as f32 * unit * char_width)
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_row_with_preedit_with_syntax(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    preedit: Option<&Range<usize>>,
    images: &mut ImageCache,
    syntax_segments: &[SyntaxSegment],
    indent_width: u8,
) -> RichRow {
    let row = layout.row(index);
    let read_only = layout.is_read_only();
    let diagram_display = layout.diagram_display(index);
    let diagram_hidden = layout.diagram_hidden_member(index);
    let suppress_diagram = diagram_display.is_some() || diagram_hidden;
    let footnote_body = row.footnote_body;
    // Adjacent definitions share the body flag; a row that carries its own
    // `footnote` metadata starts a new card even when the previous row is also
    // part of a definition.
    let footnote_first = footnote_body
        && (index == 0 || !layout.row(index - 1).footnote_body || row.footnote.is_some());
    let footnote_last = footnote_body
        && (index + 1 == layout.rows.len()
            || !layout.row(index + 1).footnote_body
            || layout.row(index + 1).footnote.is_some());
    let visible_markers =
        visible_markers_for_row(layout, row, index, caret_row, caret_local, selection);
    let visual = row.visual_line(line_index);
    // The active heading/list/quote prefix starts on the plain-text column on
    // visual line 0; wrapped continuation lines start after it, and inactive
    // rows use the rich indent.
    let prefix_start = row.visible_text_start(&visible_markers, line_index);
    let indent_guides = if line_index == 0 {
        indent_guides_for_row(&row, prefix_start, indent_width, &visible_markers)
    } else {
        Vec::new()
    };
    let ime_on_line = ime_range_on_line(row, &visual, ime_selection);
    let preedit_on_line = ime_range_on_line(row, &visual, preedit);
    let (preedit_x1, preedit_x2) = preedit_on_line.as_ref().map_or((0.0, 0.0), |range| {
        (
            row.x_at_local_in_line_visible_with_syntax(
                range.start,
                line_index,
                &visible_markers,
                syntax_segments,
            ),
            row.x_at_local_in_line_visible_with_syntax(
                range.end,
                line_index,
                &visible_markers,
                syntax_segments,
            ),
        )
    });
    // While an IME composition replaces a selection, its text is not rendered:
    // the preedit box takes its place on the caret row and the remaining rows
    // show only the unselected parts.
    let spans = if let Some(ime) = ime_on_line.as_ref() {
        let mut spans = ui_spans_for_range_with_syntax(
            &row,
            visual.start..ime.start,
            &visible_markers,
            syntax_segments,
        );
        spans.extend(ui_spans_for_range_with_syntax(
            &row,
            ime.end..visual.end,
            &visible_markers,
            syntax_segments,
        ));
        spans
    } else {
        ui_spans_for_range_with_syntax(
            &row,
            visual.start..visual.end,
            &visible_markers,
            syntax_segments,
        )
    };
    let caret_local = caret_local.min(row.text.len());
    let caret_on_line = index == caret_row && line_index == row.line_for_local(caret_local);
    let (prefix_spans, suffix_spans) = if caret_on_line {
        let suffix_start = ime_on_line
            .as_ref()
            .map_or(caret_local, |ime| ime.end.max(caret_local));
        (
            ui_spans_for_range_with_syntax(
                &row,
                visual.start..caret_local,
                &visible_markers,
                syntax_segments,
            ),
            ui_spans_for_range_with_syntax(
                &row,
                suffix_start..visual.end,
                &visible_markers,
                syntax_segments,
            ),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let geometry = layout.selection_segment_for_line_visible_with_syntax(
        index,
        line_index,
        selection,
        &visible_markers,
        syntax_segments,
    );
    let quote_bars = quote_bars_for_row(&row, &visible_markers);
    let first_line = line_index == 0;
    let metadata = layout
        .metadata()
        .filter(|_| row.kind == RowKind::FrontMatter);
    let metadata_first = metadata.is_some() && index == 0 && first_line;
    let metadata_last = metadata.as_ref().is_some_and(|info| {
        index + 1 == info.visible_lines() && line_index + 1 == row.line_count()
    });
    let metadata_collapsed = metadata.as_ref().is_some_and(|info| info.collapsed);
    let metadata_collapsible = metadata.as_ref().is_some_and(|info| info.collapsible());
    let metadata_lines = metadata.as_ref().map_or(0, |info| info.lines);
    let metadata_label = if metadata_first {
        i18n::trf(
            "Front Matter · {lines} lines",
            &[("lines", metadata_lines.to_string())],
        )
    } else {
        String::new()
    };
    // Both YAML fences are panel chrome: the header title replaces the
    // opening fence, and the closing fence only leaves its bottom padding.
    // Keeping their rows (and text) in the layout preserves byte mapping.
    let metadata_fence = metadata_first
        || metadata
            .as_ref()
            .is_some_and(|info| index + 1 == info.lines);
    // Fence bytes stay in the layout for mapping/copy but are not painted.
    let (spans, prefix_spans, suffix_spans) = if metadata_fence {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        (spans, prefix_spans, suffix_spans)
    };
    let image_info = row.image.as_ref().filter(|_| first_line);
    let image_selected = image_info.is_some()
        && !selection.is_empty()
        && selection.start < row.source_end()
        && selection.end > row.source_start();
    let image_active = image_info.is_some() && (caret_on_line || image_selected) && !read_only;
    let (image_handle, image_error, image_alt) = match image_info {
        Some(info) if !image_active => {
            let cached = images.get(info);
            (
                cached.image,
                cached.error.unwrap_or_default(),
                info.alt.clone(),
            )
        }
        Some(info) => (None, String::new(), info.alt.clone()),
        None => (None, String::new(), String::new()),
    };
    let show_image = image_handle.is_some();
    let show_image_placeholder = image_info.is_some() && !image_active && !show_image;
    let inline_images = inline_images_for_line(
        &row,
        line_index,
        &(visual.start..visual.end),
        &visible_markers,
        images,
    );
    let task = task_state_for_row(&row);
    // A revealed footnote prefix is source too: hide the decorative number
    // chip so the caret row reads `[^label]: body`, not `1 [^label]: body`.
    let footnote_prefix_visible = row.footnote.as_ref().is_some_and(|info| {
        visible_markers
            .iter()
            .any(|range| range.start <= info.prefix.start && range.end >= info.prefix.end)
    });
    // Keep the footnote badge's original hanging position next to the body
    // while shifting the whole definition (card included) right so the badge
    // stays inside the writing column. The editing row reveals its source
    // prefix on the plain-text column like other active block prefixes, so
    // its card returns to the normal block edge.
    let block_left = layout.block_left()
        + if footnote_body && !footnote_prefix_visible {
            row.footnote_indent()
        } else {
            0.0
        };
    let raw_prefix_visible = footnote_prefix_visible
        || (first_line
            && matches!(row.kind, RowKind::List | RowKind::ListItem)
            && leading_block_marker_visible(&row, &visible_markers));
    let bullet = if first_line && !raw_prefix_visible {
        if let Some(footnote) = row.footnote.as_ref() {
            // Inactive definition rows use the number as the margin cue; the
            // caret row reveals the source prefix and hides this chip.
            footnote
                .number
                .map_or_else(|| "·".to_owned(), |number| number.to_string())
        } else if row.kind == RowKind::Table
            && row.list_depth > 0
            && row
                .table
                .as_ref()
                .is_some_and(|info| info.kind() == markdown::TableRowKind::Header)
        {
            // A table can be the first block of a list item; the source list
            // marker is hidden by the table renderer, so keep one bullet or
            // ordered number on the header row (not on every physical row).
            list_bullet(&row.text, RowKind::List, None)
        } else {
            list_bullet(&row.text, row.kind, task)
        }
    } else {
        String::new()
    };
    let table = row.table.as_ref();
    // A table paints its selection per cell inside the cell rectangles. The
    // flat row-wide rectangle uses the raw source line's character grid, so it
    // ignores cell padding/pipes and would show a second, misplaced band (for
    // example a selection in the second cell also appearing inside the first).
    let row_selection = if table.is_some() { None } else { geometry };
    // The checkbox sits where the list bullet would be. Exposing one value for
    // painting and pointer hit-testing keeps the two from drifting apart.
    let task_x = (row.content_x - row.list_indent() + 2.0).max(2.0);
    let table_scroll_limit = table.map_or(0.0, |_| layout.table_scroll_limit(&row));
    let table_visible_width = table.map_or(0.0, |_| layout.table_visible_width(&row));
    let strike_segments = if table.is_some() || image_info.is_some() || metadata_fence {
        Vec::new()
    } else {
        strike_segments_for_line(&row, line_index, &visible_markers, ime_on_line.as_ref())
    };
    let link_segments = if table.is_some() || image_info.is_some() || metadata_fence {
        Vec::new()
    } else {
        link_segments_for_line(&row, line_index, &visible_markers, ime_on_line.as_ref())
    };
    let table_cells = table_cells_for_row(
        row,
        index,
        selection,
        caret_row,
        caret_local,
        ime_on_line.as_ref(),
        read_only,
    );
    // One add-column action spans the whole table. Anchor it to the last
    // non-delimiter row so it paints after the other table rows; negative y
    // reaches the table top and the + icon sits at the true table midpoint.
    let (table_action_table, table_action_center, table_action_y, table_action_height) = table
        .map_or((-1, false, 0.0, 0.0), |info| {
            let table_id = info.grid.range.start as i32;
            let mut total_height = 0.0f32;
            let mut anchor = None;
            for grid_row in &info.grid.rows {
                let row_index = layout.row_for_offset(grid_row.range.start);
                let height = layout
                    .rows
                    .get(row_index)
                    .map_or(0.0, |layout_row| layout_row.line_height);
                if grid_row.kind != markdown::TableRowKind::Delimiter {
                    anchor = Some((row_index, total_height));
                }
                total_height += height;
            }
            let Some((anchor_index, anchor_top)) = anchor else {
                return (table_id, false, 0.0, total_height);
            };
            if index != anchor_index {
                return (table_id, false, 0.0, total_height);
            }
            (table_id, true, -anchor_top, total_height)
        });
    let preedit_visible = preedit_on_line.is_some()
        && table.is_none()
        && (image_info.is_none() || image_active)
        && !suppress_diagram;
    let (
        spans,
        prefix_spans,
        suffix_spans,
        strike_segments,
        link_segments,
        indent_guides,
        quote_bars,
        bullet,
        inline_images,
        row_selection,
        preedit_visible,
    ) = if suppress_diagram {
        (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            String::new(),
            Vec::new(),
            None,
            false,
        )
    } else {
        (
            spans,
            prefix_spans,
            suffix_spans,
            strike_segments,
            link_segments,
            indent_guides,
            quote_bars,
            bullet,
            inline_images,
            row_selection,
            preedit_visible,
        )
    };
    let (
        diagram_card,
        diagram_card_x,
        diagram_card_y,
        diagram_card_width,
        diagram_card_height,
        diagram_x,
        diagram_y,
        diagram_width,
        diagram_height,
        diagram_viewbox_width,
        diagram_viewbox_height,
        diagram_node_commands,
        diagram_palette_fills,
        diagram_node_detail_commands,
        diagram_edge_commands,
        diagram_thick_edge_commands,
        diagram_edge_fill_commands,
        diagram_labels,
    ) = if let Some(display) = diagram_display.as_ref() {
        let geometry = display.geometry;
        let scale = geometry.scale;
        let labels: Vec<DiagramLabel> = display
            .scene
            .labels
            .iter()
            .map(|label| DiagramLabel {
                x: geometry.diagram_x + label.x * scale,
                y: geometry.diagram_y + label.y * scale,
                width: label.width * scale,
                height: label.height * scale,
                text: label.text.as_str().into(),
                font_size: label.font_size * scale,
                edge_label: label.edge_label,
            })
            .collect();
        let palette_fills: Vec<DiagramPaletteFill> = display
            .scene
            .palette_fills
            .iter()
            .map(|fill| DiagramPaletteFill {
                commands: fill.commands.as_str().into(),
                palette_index: i32::from(fill.palette_index),
            })
            .collect();
        (
            true,
            geometry.card_x,
            geometry.card_y,
            geometry.card_width,
            geometry.card_height,
            geometry.diagram_x,
            geometry.diagram_y,
            geometry.diagram_width,
            geometry.diagram_height,
            display.scene.width,
            display.scene.height,
            slint::SharedString::from(display.scene.node_commands.as_str()),
            palette_fills,
            slint::SharedString::from(display.scene.node_detail_commands.as_str()),
            slint::SharedString::from(display.scene.edge_commands.as_str()),
            slint::SharedString::from(display.scene.edge_thick_commands.as_str()),
            slint::SharedString::from(display.scene.edge_fill_commands.as_str()),
            labels,
        )
    } else {
        (
            false,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            1.0,
            slint::SharedString::from(""),
            Vec::new(),
            slint::SharedString::from(""),
            slint::SharedString::from(""),
            slint::SharedString::from(""),
            slint::SharedString::from(""),
            Vec::new(),
        )
    };
    RichRow {
        text: row
            .text
            .get(visual.start..visual.end)
            .unwrap_or_default()
            .into(),
        spans: ModelRc::new(VecModel::from(spans)),
        prefix_spans: ModelRc::new(VecModel::from(prefix_spans)),
        suffix_spans: ModelRc::new(VecModel::from(suffix_spans)),
        strike_segments: ModelRc::new(VecModel::from(strike_segments)),
        strike_offset: strike_offset_for_row(&row),
        link_segments: ModelRc::new(VecModel::from(link_segments)),
        link_offset: link_offset_for_row(&row),
        kind: row.kind.label().into(),
        level: row.level as i32,
        font_size: row.font_size,
        height: if row.hidden { 0.0 } else { row.line_height },
        text_top: text_top_for_row(&row),
        indent: row.content_x,
        block_left,
        prefix_start,
        indent_guides: ModelRc::new(VecModel::from(indent_guides)),
        bullet_offset: if row.footnote.is_some() {
            wysiwyg::FOOTNOTE_BADGE_WIDTH
        } else {
            row.list_indent()
        },
        quote: row.quote_depth as i32,
        quote_bars: ModelRc::new(VecModel::from(quote_bars)),
        readonly: row.readonly,
        metadata: metadata.is_some(),
        metadata_first,
        metadata_last,
        metadata_collapsed,
        metadata_collapsible,
        metadata_label: metadata_label.as_str().into(),
        code_block: row.kind == RowKind::CodeBlock && !suppress_diagram,
        bullet: bullet.into(),
        footnote_link: row
            .footnote
            .as_ref()
            .is_some_and(|info| info.number.is_some()),
        footnote_body,
        footnote_first,
        footnote_last,
        task_x,
        task: task.is_some() && first_line,
        task_checked: task == Some(true),
        show_task: first_line && task.is_some() && !raw_prefix_visible && table.is_none(),
        sel_x1: row_selection.map_or(0.0, |value| value.x1),
        sel_x2: row_selection.map_or(0.0, |value| value.x2),
        sel_visible: row_selection.is_some(),
        preedit_x1,
        preedit_x2,
        preedit_visible,
        source_start: row.source_start() as i32,
        table: table.is_some(),
        table_header: table.is_some_and(|info| info.kind() == markdown::TableRowKind::Header),
        table_delimiter: table.is_some_and(|info| info.kind() == markdown::TableRowKind::Delimiter),
        table_width: table.map_or(0.0, |info| info.total_width),
        table_cells: ModelRc::new(VecModel::from(table_cells)),
        table_scroll_index: table.map_or(-1, |info| info.table_index as i32),
        table_scroll_limit,
        table_visible_width,
        table_scrollbar_row: table.is_some_and(|info| info.is_scrollbar_row()),
        table_action_center: table_action_center && !read_only,
        table_action_table,
        table_action_y,
        table_action_height,
        table_after: row.table_after.is_some() && !read_only,
        table_after_indent: row.table_after.map_or(0.0, |info| info.indent),
        table_after_width: row.table_after.map_or(0.0, |info| info.width),
        table_add_row: row.table_add_row && !read_only,
        image: image_handle.unwrap_or_default(),
        show_image,
        show_image_placeholder,
        inline_images: ModelRc::new(VecModel::from(inline_images)),
        image_row: row.kind == RowKind::Image,
        image_source: image_active,
        image_alt: image_alt.into(),
        image_error: image_error.into(),
        diagram_card,
        diagram_card_x,
        diagram_card_y,
        diagram_card_width,
        diagram_card_height,
        diagram_x,
        diagram_y,
        diagram_width,
        diagram_height,
        diagram_viewbox_width,
        diagram_viewbox_height,
        diagram_node_commands,
        diagram_palette_fills: ModelRc::new(VecModel::from(diagram_palette_fills)),
        diagram_node_detail_commands,
        diagram_edge_commands,
        diagram_thick_edge_commands,
        diagram_edge_fill_commands,
        diagram_labels: ModelRc::new(VecModel::from(diagram_labels)),
    }
}

/// Link underlines inside one rendered table cell.
///
/// Table cells are laid out from their rendered spans (not the row's raw text),
/// so the segments are measured with the same visible spans and alignment that
/// Slint paints. This keeps markers, emphasis and IME-split content from
/// shifting the line.
fn link_segments_for_table_cell(
    row: &LayoutRow,
    alignment: markdown::TableAlignment,
    width: f32,
    spans: &[RichSpan],
) -> Vec<RichStrike> {
    let metrics = row.metrics();
    let char_width = row.char_width();
    let span_width = |text: &str| wysiwyg::columns_of(text, &metrics) * char_width;
    let text_width: f32 = spans.iter().map(|span| span_width(&span.text)).sum();
    let inner = (width - wysiwyg::TABLE_CELL_PADDING_X * 2.0).max(0.0);
    let alignment_offset = match alignment {
        markdown::TableAlignment::Center => (inner - text_width) * 0.5,
        markdown::TableAlignment::Right => inner - text_width,
        markdown::TableAlignment::None | markdown::TableAlignment::Left => 0.0,
    }
    .max(0.0);
    let mut x = wysiwyg::TABLE_CELL_PADDING_X + alignment_offset;
    let mut segments = Vec::new();
    for span in spans {
        let width = span_width(&span.text);
        if span.link && span.openable && !span.marker && width > 0.0 {
            segments.push(RichStrike {
                x1: x,
                x2: x + width,
            });
        }
        x += width;
    }
    segments
}

fn table_alignment_index(alignment: markdown::TableAlignment) -> i32 {
    match alignment {
        markdown::TableAlignment::Center => 1,
        markdown::TableAlignment::Right => 2,
        markdown::TableAlignment::None | markdown::TableAlignment::Left => 0,
    }
}

fn table_cells_for_row(
    row: wysiwyg::RowView<'_>,
    index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    read_only: bool,
) -> Vec<RichTableCell> {
    let Some(info) = row.table.as_ref() else {
        return Vec::new();
    };
    if info.kind() == markdown::TableRowKind::Delimiter {
        return Vec::new();
    }
    let marker_ranges = all_marker_ranges(&row);
    let table_selection = info.grid.cell_selection(selection);
    let active_cell = if index == caret_row {
        row.table_cell_at_offset(row.source_start() + caret_local)
            .map(|(cell, _)| cell)
    } else {
        None
    };
    info.cells()
        .iter()
        .enumerate()
        .map(|(column, cell)| {
            let caret_in_cell = active_cell == Some(column);
            // Read-only preview keeps the rendered cell text (no raw markers)
            // but still highlights a selection anchored in this cell.
            let active = caret_in_cell && !read_only;
            let in_rectangle = table_selection.as_ref().is_some_and(|table_selection| {
                table_selection.rows.contains(&info.row)
                    && table_selection.columns.contains(&column)
            });
            let content_local = row.table_cell_content_local(column).unwrap_or(0..0);
            // Hide the part of the cell text the active composition replaces.
            // `ime_selection` uses the row-local offsets of `caret_local`.
            let ime_local = ime_selection.and_then(|ime| {
                let start = ime.start.clamp(content_local.start, content_local.end);
                let end = ime.end.clamp(content_local.start, content_local.end);
                (start < end).then_some(start..end)
            });
            let spans = if active {
                if let Some(ime) = ime_local.as_ref() {
                    let mut spans =
                        ui_spans_for_range(&row, content_local.start..ime.start, &marker_ranges);
                    spans.extend(ui_spans_for_range(
                        &row,
                        ime.end..content_local.end,
                        &marker_ranges,
                    ));
                    spans
                } else {
                    ui_spans_for_range(&row, content_local.clone(), &marker_ranges)
                }
            } else {
                rich_spans_from_runs(&cell.runs)
            };
            let (prefix_spans, suffix_spans) = if active {
                // Include spaces typed after the content in the preedit
                // prefix so the IME box stays anchored at the visible caret.
                let padded_end = cell
                    .range
                    .end
                    .saturating_sub(row.source_start())
                    .min(row.text.len());
                let local_caret = caret_local
                    .min(row.text.len())
                    .clamp(content_local.start, padded_end);
                let suffix_start = ime_local
                    .as_ref()
                    .map_or(local_caret, |ime| ime.end.max(local_caret));
                (
                    ui_spans_for_range(&row, content_local.start..local_caret, &marker_ranges),
                    if suffix_start < content_local.end {
                        ui_spans_for_range(&row, suffix_start..content_local.end, &marker_ranges)
                    } else {
                        Vec::new()
                    },
                )
            } else {
                (Vec::new(), Vec::new())
            };
            let width = info.widths.get(column).copied().unwrap_or(0.0);
            let link_segments = link_segments_for_table_cell(&row, cell.alignment, width, &spans);
            // A selection that starts before or ends after this cell spans more
            // than one cell, so the whole cell is covered even when
            // `cell_selection` returns None because the endpoints leave the
            // table (for example document-wide Ctrl+A). An exact same-cell
            // content selection keeps the partial highlight below. Partial
            // highlight does not depend on which end owns the caret: a
            // selection dragged into or out of a cell must paint the same text
            // in both directions.
            let cell_fully_selected = !selection.is_empty()
                && selection.start <= cell.content.start
                && selection.end >= cell.content.end
                && (selection.start < cell.content.start || selection.end > cell.content.end);
            let overlaps_cell = !selection.is_empty()
                && selection.start < cell.range.end
                && selection.end > cell.range.start;
            let selected = if table_selection.is_some() {
                in_rectangle
            } else {
                cell_fully_selected || overlaps_cell
            };
            let highlight = if selected {
                if in_rectangle || cell_fully_selected {
                    Some((0.0, width))
                } else {
                    let content_len = content_local.len();
                    let start = selection
                        .start
                        .max(cell.content.start)
                        .saturating_sub(cell.content.start)
                        .min(content_len);
                    // Only painted text is highlighted: selection endpoints in
                    // the unpainted trailing padding stay at the content end.
                    let end = selection
                        .end
                        .min(cell.content.end)
                        .saturating_sub(cell.content.start)
                        .min(content_len);
                    let snap = |local: usize| {
                        row.table_cell_snap_editable_local(column, local)
                            .unwrap_or(local)
                    };
                    let start = snap(start);
                    let end = snap(end);
                    (start < end).then(|| {
                        // The active cell paints raw Markdown (markers
                        // visible); every other cell paints marker-free runs,
                        // so its highlight must use the rendered geometry.
                        let relative_x = |local: usize| {
                            if active {
                                row.table_cell_relative_x(column, local)
                            } else {
                                row.table_cell_relative_x_visible(column, local)
                            }
                            .unwrap_or(0.0)
                        };
                        (relative_x(start), relative_x(end))
                    })
                }
            } else {
                None
            };
            RichTableCell {
                spans: ModelRc::new(VecModel::from(spans)),
                prefix_spans: ModelRc::new(VecModel::from(prefix_spans)),
                suffix_spans: ModelRc::new(VecModel::from(suffix_spans)),
                link_segments: ModelRc::new(VecModel::from(link_segments)),
                width,
                alignment: table_alignment_index(cell.alignment),
                active,
                sel_x1: highlight.map_or(0.0, |value| value.0),
                sel_x2: highlight.map_or(0.0, |value| value.1),
                sel_visible: highlight.is_some(),
            }
        })
        .collect()
}

fn rich_spans_from_runs(runs: &[markdown::StyledRun]) -> Vec<RichSpan> {
    runs.iter()
        .map(|run| RichSpan {
            text: run.text.as_str().into(),
            bold: run.bold,
            italic: run.italic,
            strike: run.strikethrough,
            code: run.code,
            link: run.link_syntax,
            footnote: run.footnote.is_some(),
            chip: false,
            openable: run.link.is_some(),
            marker: false,
            inline_image: false,
            slot_width: 0.0,
            syntax: 0,
        })
        .collect()
}

fn visible_markers_for_row(
    layout: &WysiwygLayout,
    row: wysiwyg::RowView<'_>,
    index: usize,
    caret_row: usize,
    caret_local: usize,
    selection: &Range<usize>,
) -> Vec<Range<usize>> {
    if row.readonly {
        return all_marker_ranges(row.row());
    }
    // Read-only mode is a rendered preview: no row may reveal Markdown source
    // markers, even when the caret or a selection moves onto it.
    if layout.is_read_only() {
        return Vec::new();
    }
    let mut visible = Vec::new();
    if index != caret_row {
        if row.setext_underline && setext_underline_is_active(layout, index, caret_row, selection) {
            return all_marker_ranges(row.row());
        }
    } else {
        visible = visible_markers_at_caret(layout, row.row(), caret_local);
    }
    if !selection.is_empty() {
        let row_start = row.source_start();
        let row_end = row.source_end();
        if selection.start < row_end && selection.end > row_start {
            let start = selection
                .start
                .saturating_sub(row_start)
                .min(row.text.len());
            let end = selection.end.saturating_sub(row_start).min(row.text.len());
            if start < end {
                visible.extend(wysiwyg::visible_markers_for_selection(
                    row.row(),
                    start..end,
                ));
            }
        }
    }
    visible.sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
    visible.dedup();
    visible
}

/// Marker ranges for the caret row, honoring the layout's read-only preview.
fn visible_markers_at_caret(
    layout: &WysiwygLayout,
    row: &LayoutRow,
    local: usize,
) -> Vec<Range<usize>> {
    if layout.is_read_only() && !row.readonly {
        Vec::new()
    } else {
        wysiwyg::visible_markers_for_caret(row, local)
    }
}

/// Show a Setext underline while its heading text row is active or selected.
fn setext_underline_is_active(
    layout: &WysiwygLayout,
    index: usize,
    caret_row: usize,
    selection: &Range<usize>,
) -> bool {
    let Some(owner_index) = index.checked_sub(1) else {
        return false;
    };
    let Some(owner) = layout.rows.get(owner_index) else {
        return false;
    };
    if owner.setext_underline || !matches!(owner.kind, RowKind::Heading(_)) {
        return false;
    }
    caret_row == owner_index
        || (!selection.is_empty()
            && selection.start < owner.source_end()
            && selection.end > owner.source_start())
}

fn all_marker_ranges(row: &LayoutRow) -> Vec<Range<usize>> {
    row.spans
        .iter()
        .filter(|span| span.marker)
        .map(|span| span.range.clone())
        .collect()
}

fn leading_block_marker_visible(row: &LayoutRow, visible: &[Range<usize>]) -> bool {
    row.spans
        .iter()
        .find(|span| span.marker && span.range.start == 0)
        .is_some_and(|span| {
            visible
                .iter()
                .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        })
}

fn ui_spans_for_range(
    row: &LayoutRow,
    range: Range<usize>,
    visible_markers: &[Range<usize>],
) -> Vec<RichSpan> {
    ui_spans_for_range_with_syntax(row, range, visible_markers, &[])
}

/// Convert one row byte range into Slint spans, splitting Source-mode plain
/// rows by their line-local syntax segments. Syntax color never changes the
/// byte ranges or geometry; it only fills the per-span category code.
fn ui_spans_for_range_with_syntax(
    row: &LayoutRow,
    range: Range<usize>,
    visible_markers: &[Range<usize>],
    syntax_segments: &[SyntaxSegment],
) -> Vec<RichSpan> {
    let mut spans = Vec::new();
    let footnote_prefix = row.footnote.as_ref().map(|info| info.prefix.clone());
    for span in &row.spans {
        let visible = visible_markers
            .iter()
            .any(|visible| visible.start <= span.range.start && visible.end >= span.range.end);
        // The definition's revealed `[^label]:` prefix keeps the footnote
        // accent instead of the generic marker gray.
        let footnote_prefix_span = footnote_prefix.as_ref().is_some_and(|prefix| {
            span.marker && span.range.start <= prefix.end && span.range.end >= prefix.start
        });
        let hidden = span.marker && !visible;
        if hidden {
            if span.image.is_some() {
                if span.range.start >= range.start && span.range.end <= range.end {
                    spans.push(RichSpan {
                        text: "".into(),
                        bold: false,
                        italic: false,
                        strike: false,
                        code: false,
                        link: false,
                        footnote: false,
                        chip: false,
                        openable: false,
                        marker: false,
                        inline_image: true,
                        slot_width: row.inline_image_width(),
                        syntax: 0,
                    });
                }
                continue;
            }
            // Inactive citation rows paint the resolved number as a smaller
            // superscript; the source bytes stay in the document.
            if span.footnote
                && let Some(number) = span.footnote_number
                && span.range.start >= range.start
                && span.range.end <= range.end
            {
                spans.push(RichSpan {
                    text: number.to_string().into(),
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    link: false,
                    footnote: true,
                    chip: true,
                    openable: false,
                    marker: false,
                    inline_image: false,
                    slot_width: 0.0,
                    syntax: 0,
                });
            }
            continue;
        }
        let start = span.range.start.max(range.start);
        let end = span.range.end.min(range.end);
        if start >= end {
            continue;
        }
        if syntax_segments.is_empty() || span.marker {
            let Some(text) = row.text.get(start..end) else {
                continue;
            };
            spans.push(rich_span_for_text(row, span, text, footnote_prefix_span, 0));
            continue;
        }
        // Split the painted span at syntax boundaries while keeping any
        // uncovered gap (for example a container prefix that shares the span
        // in a nested code block) in the span's base style.
        let mut cursor = start;
        for segment in syntax_segments {
            let segment_start = segment.range.start.max(start);
            let segment_end = segment.range.end.min(end);
            if segment_start >= segment_end {
                continue;
            }
            if segment_start >= cursor {
                if segment_start > cursor
                    && let Some(text) = row.text.get(cursor..segment_start)
                {
                    spans.push(rich_span_for_text(row, span, text, footnote_prefix_span, 0));
                }
                if let Some(text) = row.text.get(segment_start..segment_end) {
                    spans.push(rich_span_for_text(
                        row,
                        span,
                        text,
                        footnote_prefix_span,
                        syntax_code(segment.kind),
                    ));
                }
                cursor = segment_end;
            } else if segment_end > cursor {
                if let Some(text) = row.text.get(cursor..segment_end) {
                    spans.push(rich_span_for_text(
                        row,
                        span,
                        text,
                        footnote_prefix_span,
                        syntax_code(segment.kind),
                    ));
                }
                cursor = segment_end;
            }
            if cursor >= end {
                break;
            }
        }
        if cursor < end
            && let Some(text) = row.text.get(cursor..end)
        {
            spans.push(rich_span_for_text(row, span, text, footnote_prefix_span, 0));
        }
    }
    spans
}

fn rich_span_for_text(
    row: &LayoutRow,
    span: &wysiwyg::StyleSpan,
    text: &str,
    footnote_prefix_span: bool,
    syntax: i32,
) -> RichSpan {
    // Slint's `Text` paints a literal tab as a missing-glyph box. Source
    // rows geometrically count a tab as four cells, so expand it for
    // painting only; the document and hidden IME input keep the original
    // tab byte.
    let text: slint::SharedString = if row.plain {
        text.replace('\t', "    ").into()
    } else {
        text.into()
    };
    RichSpan {
        text,
        bold: span.bold,
        italic: span.italic,
        strike: span.strikethrough,
        code: span.code,
        link: span.link,
        footnote: span.footnote || footnote_prefix_span,
        chip: false,
        openable: span.url.is_some(),
        marker: span.marker,
        inline_image: false,
        slot_width: 0.0,
        syntax,
    }
}

/// Stable category codes consumed by the Slint row DTO (`syntax-color`).
fn syntax_code(kind: SyntaxKind) -> i32 {
    match kind {
        SyntaxKind::Plain => 0,
        SyntaxKind::Comment => 1,
        SyntaxKind::Keyword => 2,
        SyntaxKind::String => 3,
        SyntaxKind::Number => 4,
        SyntaxKind::Constant => 5,
        SyntaxKind::CommentLine => 6,
        SyntaxKind::CommentBlock => 7,
        SyntaxKind::CommentDoc => 8,
        SyntaxKind::KeywordControl => 9,
        SyntaxKind::KeywordDeclaration => 10,
        SyntaxKind::KeywordImport => 11,
        SyntaxKind::StringEscape => 12,
        SyntaxKind::StringTemplate => 13,
        SyntaxKind::StringRaw => 14,
        SyntaxKind::Heredoc => 15,
        SyntaxKind::Type => 16,
        SyntaxKind::Class => 17,
        SyntaxKind::Interface => 18,
        SyntaxKind::Enum => 19,
        SyntaxKind::TypeParameter => 20,
        SyntaxKind::BuiltinType => 21,
        SyntaxKind::Function => 22,
        SyntaxKind::FunctionDeclaration => 23,
        SyntaxKind::Method => 24,
        SyntaxKind::MethodDeclaration => 25,
        SyntaxKind::Constructor => 26,
        SyntaxKind::Property => 27,
        SyntaxKind::Field => 28,
        SyntaxKind::Variable => 29,
        SyntaxKind::Parameter => 30,
        SyntaxKind::Decorator => 31,
        SyntaxKind::Attribute => 32,
        SyntaxKind::Annotation => 33,
        SyntaxKind::Operator => 34,
        SyntaxKind::Punctuation => 35,
        SyntaxKind::SqlKeyword => 36,
        SyntaxKind::SqlFunction => 37,
        SyntaxKind::CssProperty => 38,
        SyntaxKind::CssSelector => 39,
        SyntaxKind::CssValue => 40,
        SyntaxKind::CssUnit => 41,
        SyntaxKind::CssAtRule => 42,
    }
}

/// Visible list bullet/number for inactive rows (source markers are hidden).
fn list_bullet(text: &str, kind: RowKind, task: Option<bool>) -> String {
    if task.is_some() || !matches!(kind, RowKind::List | RowKind::ListItem) {
        return String::new();
    }
    let trimmed = strip_quote_prefixes(text);
    for marker in ["- ", "* ", "+ "] {
        if trimmed.starts_with(marker) {
            return "•".to_owned();
        }
    }
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() {
        let rest = &trimmed[digits.len()..];
        if rest.starts_with(". ") || rest.starts_with(") ") {
            return format!("{digits}.");
        }
    }
    String::new()
}

fn strip_quote_prefixes(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(next) = rest.strip_prefix('>') {
        rest = next.trim_start();
    }
    rest
}

/// Checkbox state for a rich GFM list row.
///
/// Source rows and literal code/HTML blocks can contain text that looks like
/// `- [ ]`; only parsed list rows may paint or hit-test a task checkbox.
fn task_state_for_row(row: &LayoutRow) -> Option<bool> {
    if row.plain || !matches!(row.kind, RowKind::List | RowKind::ListItem) {
        return None;
    }
    task_state(&row.text)
}

/// Detect GFM task-list source lines. W1 keeps the checkbox read-only.
fn task_state(text: &str) -> Option<bool> {
    let trimmed = strip_quote_prefixes(text);
    let rest = if let Some(value) = trimmed.strip_prefix("- ") {
        value
    } else if let Some(value) = trimmed.strip_prefix("* ") {
        value
    } else if let Some(value) = trimmed.strip_prefix("+ ") {
        value
    } else {
        let dot = trimmed.find(". ")?;
        if !trimmed[..dot]
            .chars()
            .all(|character| character.is_ascii_digit())
        {
            return None;
        }
        &trimmed[dot + 2..]
    };
    if rest.starts_with("[ ]") {
        Some(false)
    } else if rest.starts_with("[x]") || rest.starts_with("[X]") {
        Some(true)
    } else {
        None
    }
}

fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_crlf_caret_uses_the_normalized_text_length() {
        let mut controller = chainnote::app::editor_controller::EditorController::new();
        assert!(controller.on_full_text_edited_with_cursor("line1\nline2\n".to_owned(), 5, 5));
        let pasted = normalize_insert_text("a\r\nb\rc");
        assert_eq!(pasted, "a\nb\nc");
        let range = 5..5;
        let cursor_after = range.start + pasted.len();
        let applied = controller
            .replace_source_range_applied(range, &pasted, cursor_after, cursor_after)
            .expect("paste edit");
        assert_eq!(applied.replacement, "a\nb\nc");
        assert_eq!(controller.document().text(), "line1a\nb\nc\nline2\n");
        // The caret sits after the pasted text, before the existing newline;
        // counting raw CRLF bytes would land two bytes into "line2".
        assert_eq!(cursor_after, 10);
        assert_eq!((controller.cursor(), controller.anchor()), (10, 10));
    }

    #[test]
    fn fence_enter_edit_requires_empty_wysiwyg_selection_and_no_composition() {
        let source = "```rust";
        let mut tabs = chainnote::app::tab_manager::TabManager::new();
        assert!(tabs.active_mut().replace_source_range(0..0, source, 0, 0));
        tabs.active_mut().update_cursor(source.len(), source.len());
        let shared = crate::ui_bridge::Shared::new(
            tabs,
            app_settings::Settings::default(),
            chainnote::app::folder_tree::FolderTree::default(),
            None,
        );

        let edit = enter_fence_edit(&shared).expect("unclosed fence edit");
        assert_eq!(edit.replacement, "\n\n```");
        assert_eq!(edit.cursor_after, source.len() + 1);

        shared.tabs.borrow_mut().update_cursor(0, source.len());
        assert!(
            enter_fence_edit(&shared).is_none(),
            "a selection keeps the literal newline path"
        );
        shared
            .tabs
            .borrow_mut()
            .update_cursor(source.len(), source.len());

        shared.wysiwyg.borrow_mut().preedit_active = true;
        assert!(
            enter_fence_edit(&shared).is_none(),
            "an active IME composition must not auto-close fences"
        );
        shared.wysiwyg.borrow_mut().preedit_active = false;

        shared.tabs.borrow_mut().set_view_mode(ViewMode::Source);
        assert!(enter_fence_edit(&shared).is_none(), "Source stays literal");
    }

    #[test]
    fn double_click_word_range_skips_markdown_markers() {
        let source = "**bold** and [text](url) `code`\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let bold = source.find("bold").unwrap();
        assert_eq!(
            word_range_for_layout(&layout, bold + 1),
            (bold, bold + "bold".len())
        );
        let text = source.find("text").unwrap();
        assert_eq!(
            word_range_for_layout(&layout, text + 1),
            (text, text + "text".len())
        );
        let code = source.find("code").unwrap();
        assert_eq!(
            word_range_for_layout(&layout, code + 1),
            (code, code + "code".len())
        );
    }

    #[test]
    fn double_click_in_a_table_cell_stays_in_the_visible_run() {
        let source = "| **a** | b |\n| - | - |\n| one | two |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let a = source.find('a').unwrap();
        assert_eq!(table_word_range_for_layout(&layout, a), Some((a, a + 1)));
        let two = source.find("two").unwrap();
        assert_eq!(
            table_word_range_for_layout(&layout, two + 1),
            Some((two, two + "two".len()))
        );
    }

    #[test]
    fn select_all_in_a_table_cell_walks_cell_table_document() {
        let source = "before\n\n| a | b |\n| - | - |\n| one | two |\n\nafter\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let one = source.find("one").unwrap();
        let cell = one..one + "one".len();
        let table = table_range_at(&layout, one).expect("table range");
        let document = 0..source.len();

        assert_eq!(
            select_all_range_at(&layout, one, &(one..one), source.len()),
            cell,
            "first press selects the current cell content"
        );
        assert_eq!(
            select_all_range_at(&layout, one + 1, &(one..one + 1), source.len()),
            cell,
            "a partial selection expands to the whole cell first"
        );
        assert_eq!(
            select_all_range_at(&layout, cell.end, &cell, source.len()),
            table,
            "second press expands to the whole table"
        );
        assert_eq!(
            select_all_range_at(&layout, table.end, &table, source.len()),
            document,
            "third press falls back to document select-all"
        );
        assert_eq!(
            select_all_range_at(&layout, one, &(table.start..source.len()), source.len()),
            document,
            "a selection covering the table must not shrink back to its cell"
        );
    }

    #[test]
    fn select_all_outside_a_table_selects_the_document() {
        let source = "before\n\n| a | b |\n| - | - |\n| one | two |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let before = source.find("before").unwrap();
        assert_eq!(
            select_all_range_at(&layout, before, &(before..before), source.len()),
            0..source.len()
        );
    }

    #[test]
    fn select_all_skips_an_empty_table_cell_and_selects_the_table() {
        let source = "| a | b |\n| - | - |\n|  | two |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let two = source.find("two").unwrap();
        let row = layout.row(layout.row_for_offset(two));
        let empty = row.source_start() + row.table_cell_content_local(0).unwrap().start;
        let table = table_range_at(&layout, empty).expect("table range");
        assert_eq!(
            select_all_range_at(&layout, empty, &(empty..empty), source.len()),
            table,
            "an empty cell has nothing to select, so the table comes next"
        );
    }

    #[test]
    fn table_delete_stays_inside_the_cell_instead_of_deleting_chrome() {
        let source = "| a | b | c |\n| - | - | - |\n| 1 |   | 2 |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let a = source.find('a').unwrap();
        let one = source.find('1').unwrap();
        let two = source.find('2').unwrap();

        assert_eq!(
            table_delete_range(&layout, source, one + 1, false),
            Some(one..one + 1),
            "Backspace inside a cell removes the previous grapheme"
        );
        assert_eq!(
            table_delete_range(&layout, source, one, true),
            Some(one..one + 1),
            "Delete inside a cell removes the next grapheme"
        );
        assert_eq!(
            table_delete_range(&layout, source, a, false),
            None,
            "Backspace at the cell start must not delete the pipe/padding"
        );
        assert_eq!(
            table_delete_range(&layout, source, one + 1, true),
            None,
            "Delete at the cell end must not delete the pipe/padding"
        );

        // The middle cell is blank: its content range collapses onto the
        // closing pipe, so every delete direction would cross table chrome.
        let blank = {
            let row = layout.row(layout.row_for_offset(one));
            let info = row.table.as_ref().expect("table row");
            info.grid.rows[info.row].cells[1].content.start
        };
        assert_eq!(table_delete_range(&layout, source, blank, false), None);
        assert_eq!(table_delete_range(&layout, source, blank, true), None);

        // The range the old code passed to `apply_range` crossed the cell
        // edge; the editable guard rejected it and raised the read-only error.
        let previous = layout.move_caret(source, blank, CaretMotion::Left);
        assert!(previous < blank);
        assert!(!layout.is_editable_range(&(previous..blank)));
        assert!(layout.is_editable_range(&(two..two + 1)));
    }

    #[test]
    fn backspace_on_the_line_below_a_table_does_not_report_read_only() {
        // An empty separator row removes its own newline instead of the
        // newline that terminates the table's last row.
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\nnext\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let cursor = source.find("\n\n").unwrap() + 1;
        assert_eq!(
            table_boundary_backspace(&layout, source, cursor),
            TableBoundaryBackspace::Remove(cursor..cursor + 1)
        );
        assert!(
            layout.is_editable_range(&(cursor..cursor + 1)),
            "the blank separator line stays editable"
        );
        assert!(
            !layout.is_editable_range(&(cursor - 1..cursor)),
            "the table's terminating newline stays read-only chrome"
        );
        // The chosen range removes only the blank line and keeps the table
        // bytes intact.
        let mut controller = chainnote::app::editor_controller::EditorController::new();
        assert!(controller.on_full_text_edited_with_cursor(source.to_owned(), cursor, cursor));
        controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());
        assert!(controller.replace_source_range(cursor..cursor + 1, "", cursor, cursor));
        assert_eq!(
            controller.document().text(),
            "| a | b |\n| - | - |\n| 1 | 2 |\nnext\n"
        );

        // Prose directly under the table stays a silent no-op: joining would
        // rewrite the read-only table row.
        let prose = "| a | b |\n| - | - |\n| 1 | 2 |\n**test**\n";
        let prose_layout = WysiwygLayout::build(prose, &markdown::parse(prose));
        let start = prose.find("**test**").unwrap();
        assert_eq!(
            table_boundary_backspace(&prose_layout, prose, start),
            TableBoundaryBackspace::Ignore
        );

        // The virtual empty line after the table's final newline has no
        // newline of its own; stay a no-op instead of deleting the table
        // terminator and parking the caret on table chrome.
        let eof = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let eof_layout = WysiwygLayout::build(eof, &markdown::parse(eof));
        assert_eq!(
            table_boundary_backspace(&eof_layout, eof, eof.len()),
            TableBoundaryBackspace::Ignore
        );

        // Carets inside a cell or in the middle of the line below keep the
        // normal grapheme path.
        assert_eq!(
            table_boundary_backspace(&layout, source, source.find('1').unwrap()),
            TableBoundaryBackspace::Normal
        );
        assert_eq!(
            table_boundary_backspace(&layout, source, cursor + 2),
            TableBoundaryBackspace::Normal
        );
    }
    use chainnote::core::document::LineIndex;

    #[test]
    fn file_candidates_filter_relative_and_absolute_queries() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("workspace/doc.md");
        let workspace = directory.path().join("workspace");
        let candidate =
            |path: PathBuf, title: &str, destination: &str, absolute: &str| FileCandidate {
                path,
                entry: LinkHeadingEntry {
                    text: title.into(),
                    destination: destination.into(),
                    level: 1,
                    directory: false,
                    linkable: true,
                },
                haystack: format!("{destination} {title}").to_lowercase(),
                absolute: absolute.to_lowercase(),
            };
        let candidates = vec![
            candidate(
                workspace.join("notes/alpha.md"),
                "alpha",
                "notes/alpha.md",
                "/workspace/notes/alpha.md",
            ),
            candidate(
                workspace.join("other/beta.md"),
                "beta",
                "other/beta.md",
                "/workspace/other/beta.md",
            ),
            candidate(
                directory.path().join("parent.md"),
                "parent",
                "../parent.md",
                "/workspace/parent.md",
            ),
            candidate(
                workspace.join("notes/sub/deep.md"),
                "deep",
                "notes/sub/deep.md",
                "/workspace/notes/sub/deep.md",
            ),
            candidate(
                workspace.join("child.md"),
                "child",
                "child.md",
                "/workspace/child.md",
            ),
        ];

        let names = |entries: Vec<LinkHeadingEntry>| {
            entries
                .into_iter()
                .map(|entry| entry.text.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(filter_file_candidates(
                &candidates,
                "alpha",
                Some(&document)
            )),
            ["alpha"]
        );
        assert_eq!(
            names(filter_file_candidates(
                &candidates,
                "./other",
                Some(&document)
            )),
            ["beta"]
        );
        assert_eq!(
            names(filter_file_candidates(
                &candidates,
                "/workspace/other/beta.md",
                Some(&document)
            )),
            ["beta"]
        );
        assert_eq!(
            names(filter_file_candidates(&candidates, "../", Some(&document))),
            ["parent"]
        );
        assert_eq!(
            names(filter_file_candidates(
                &candidates,
                "notes/",
                Some(&document)
            )),
            ["alpha"]
        );
        assert!(filter_file_candidates(&candidates, "missing", Some(&document)).is_empty());
    }

    #[test]
    fn directory_candidates_keep_a_trailing_slash() {
        let directory = tempfile::tempdir().expect("tempdir");
        let workspace = directory.path().join("workspace");
        let document = workspace.join("doc.md");
        let notes = workspace.join("notes");
        std::fs::create_dir_all(&notes).expect("mkdir");

        let directory_candidate =
            link_candidate_for_path(notes.clone(), true, Some(&workspace), false)
                .expect("directory");
        assert!(directory_candidate.entry.directory);
        assert_eq!(directory_candidate.entry.destination.as_str(), "notes/");
        assert_eq!(directory_candidate.entry.text.as_str(), "notes");

        let file = workspace.join("note.md");
        std::fs::write(&file, "# note\n").expect("file");
        let file_candidate =
            link_candidate_for_path(file, false, Some(&workspace), false).expect("file");
        assert!(!file_candidate.entry.directory);
        assert_eq!(file_candidate.entry.destination.as_str(), "note.md");
        let _ = document;
    }

    #[test]
    fn suggestion_target_resolves_current_and_cross_file_markdown() {
        assert_eq!(resolve_suggestion_target(None, ""), Some(None));

        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("doc.md");
        let target = directory.path().join("notes/target.md");
        std::fs::create_dir_all(target.parent().expect("target parent")).expect("mkdir");
        std::fs::write(&document, "# Doc\n").expect("write doc");
        std::fs::write(&target, "# Target\n").expect("write target");

        assert_eq!(
            resolve_suggestion_target(Some(&document), "notes/target.md"),
            Some(Some(paths::storage_path(&target)))
        );
        assert_eq!(
            resolve_suggestion_target(Some(&document), "missing.md"),
            None
        );
        assert_eq!(
            resolve_suggestion_target(Some(&document), "notes/target.txt"),
            None
        );

        let promoted = directory.path().join("topic/.topic.md");
        std::fs::create_dir_all(promoted.parent().expect("promoted parent")).expect("mkdir");
        std::fs::write(&promoted, "# Promoted\n").expect("write promoted");
        assert_eq!(
            resolve_suggestion_target(Some(&document), "topic.md"),
            Some(Some(paths::storage_path(&promoted)))
        );
    }

    #[test]
    fn layout_scale_uses_the_design_baseline_not_the_default_size() {
        // The default setting may change without rescaling layout constants.
        assert!((layout_scale(app_settings::DESIGN_FONT_SIZE) - 1.0).abs() < 1e-6);
        assert!((layout_scale(app_settings::DEFAULT_FONT_SIZE) - 16.0 / 14.0).abs() < 1e-6);
    }

    #[test]
    fn metadata_panel_dto_is_one_header_row_plus_zero_height_body() {
        let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---

body
";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        assert!(layout.set_metadata_collapsed(true));
        let mut images = ImageCache::default();
        let header = build_row_with_preedit(&layout, 0, 0, &(0..0), 0, 0, None, None, &mut images);
        assert!(header.metadata);
        assert!(header.metadata_first);
        assert!(header.metadata_last, "collapsed panel is the header row");
        assert!(header.metadata_collapsed);
        assert!(header.metadata_collapsible);
        assert!(header.metadata_label.starts_with("Front Matter"));
        assert!(header.metadata_label.contains('9'));
        assert!(
            header.spans.iter().next().is_none(),
            "the panel title replaces the raw opening fence"
        );
        assert_eq!(
            header.height,
            layout.row(0).line_height,
            "the header keeps its taller panel height"
        );
        assert!(header.height > layout.row(1).line_height);

        for index in 1..9 {
            let hidden =
                build_row_with_preedit(&layout, index, 0, &(0..0), 0, 0, None, None, &mut images);
            assert!(hidden.metadata);
            assert_eq!(hidden.height, 0.0, "line {index} is collapsed");
        }

        let body_row = layout.rows.len() - 2;
        let body =
            build_row_with_preedit(&layout, body_row, 0, &(0..0), 0, 0, None, None, &mut images);
        assert!(!body.metadata);
        assert!(body.height > 0.0);

        assert!(layout.set_metadata_collapsed(false));
        let first_body =
            build_row_with_preedit(&layout, 1, 0, &(0..0), 0, 0, None, None, &mut images);
        assert!(first_body.metadata);
        assert!(!first_body.metadata_first);
        assert!(
            first_body.spans.iter().next().is_some(),
            "expanded YAML body is painted"
        );
        let closing = build_row_with_preedit(&layout, 8, 0, &(0..0), 0, 0, None, None, &mut images);
        assert!(closing.metadata);
        assert!(closing.metadata_last);
        assert!(
            closing.spans.iter().next().is_none(),
            "the closing fence is panel chrome, not body text"
        );
    }

    #[test]
    fn metadata_panel_defaults_to_collapsed_and_keeps_the_caret_visible() {
        let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---

body
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        assert!(metadata_should_collapse(&layout, false));
        assert!(!metadata_should_collapse(&layout, true));

        let boundary = layout.metadata_collapse_end().expect("collapse boundary");
        let hidden_end = layout.metadata().expect("metadata").range.end;
        assert_eq!(
            metadata_collapsed_caret_target(true, 0, boundary, hidden_end),
            None
        );
        assert_eq!(
            metadata_collapsed_caret_target(true, boundary, boundary, hidden_end),
            None
        );
        let hidden_tail = source.find("g: 7").unwrap();
        assert!(hidden_tail > boundary && hidden_tail <= hidden_end);
        assert_eq!(
            metadata_collapsed_caret_target(true, hidden_tail, boundary, hidden_end),
            Some(boundary),
            "a restored caret inside the hidden tail moves to the header"
        );
        let body = source.find("body").unwrap();
        assert_eq!(
            metadata_collapsed_caret_target(true, body, boundary, hidden_end),
            None,
            "a caret in the document body is never moved"
        );
        assert_eq!(
            metadata_collapsed_caret_target(true, hidden_end + 1, boundary, hidden_end),
            None
        );
        assert_eq!(
            metadata_collapsed_caret_target(false, hidden_tail, boundary, hidden_end),
            None,
            "an expanded panel keeps the caret where it is"
        );

        let short = "---
a: 1
---
body
";
        let short_layout = WysiwygLayout::build(short, &markdown::parse(short));
        assert!(
            metadata_should_collapse(&short_layout, false),
            "every front-matter block starts collapsed by default"
        );
    }

    #[test]
    fn code_block_rows_are_detected_for_prefix_command_guards() {
        let source = "```\n1. literal\n```\n\nparagraph\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let code = source.find("literal").unwrap();
        assert!(layout_touches_code_block(&layout, &(code..code + 1)));
        assert!(layout_touches_code_block(&layout, &(0..0)));
        let paragraph = source.find("paragraph").unwrap();
        assert!(!layout_touches_code_block(
            &layout,
            &(paragraph..paragraph + 1)
        ));
        assert!(!layout_touches_code_block(&layout, &(paragraph..paragraph)));
    }

    #[test]
    fn lazy_row_model_builds_rows_on_demand_and_updates_caret() {
        let source = "# 标题\n\n正文 **粗体**\n";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout, 0..0, (0, 0));

        assert_eq!(model.row_count(), LineIndex::new(source).line_count());
        assert!(model.row_data(0).is_some());
        assert!(model.row_data(model.row_count()).is_none());
        let body = model.row_data(2).expect("body row");
        assert!(body.text.contains("粗体"));

        // Moving the caret changes which markers are visible without
        // materializing the whole document.
        model.update(0..0, (2, 0), &[]);
        let body = model.row_data(2).expect("body row");
        assert!(body.text.contains("粗体"));
    }

    #[test]
    fn tail_padding_fills_short_documents_without_making_them_scrollable() {
        let padding = tail_padding_for_viewport(400.0, 600.0, 20.0, 14.0);
        assert_eq!(padding.rows, 10);
        assert!((padding.height - 20.0).abs() < 0.01);
        assert!((padding.font_size - 14.0).abs() < 0.01);
        assert!(
            (400.0 + padding.rows as f32 * padding.height - 600.0).abs() < 0.01,
            "short-document fill rows must end exactly at the viewport bottom"
        );

        let fractional = tail_padding_for_viewport(400.0, 600.0, 30.0, 14.0);
        assert_eq!(fractional.rows, 7);
        assert!(
            (400.0 + fractional.rows as f32 * fractional.height - 600.0).abs() < 0.01,
            "remaining height must be split evenly without overflow"
        );

        assert_eq!(
            tail_padding_for_viewport(600.0, 600.0, 20.0, 14.0),
            TailPadding::default(),
            "a document that exactly fills the viewport has no blank tail"
        );
    }

    #[test]
    fn blank_area_below_text_maps_to_the_tail_row() {
        let source = "first line\nsecond line\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let real = layout.visual_line_count();
        assert_eq!(tail_row_for_viewport_y(&layout, 0, 0.0, 2.0), None);
        assert_eq!(
            tail_row_for_viewport_y(&layout, 0, 0.0, layout.total_height + 80.0),
            Some(real),
            "a click below the last Wysiwyg line targets the UI-only tail"
        );

        let source_layout = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
        let source_real = source_layout.visual_line_count();
        assert_eq!(tail_row_for_viewport_y(&source_layout, 0, 0.0, 2.0), None);
        assert_eq!(
            tail_row_for_viewport_y(&source_layout, 0, 0.0, source_layout.total_height + 80.0,),
            Some(source_real),
            "the same mapping covers Source mode"
        );
    }

    #[test]
    fn tall_document_tail_reserves_half_the_viewport() {
        let padding = tail_padding_for_viewport(1200.0, 600.0, 20.0, 14.0);
        assert_eq!(padding.rows, 15);
        assert!((padding.height - 20.0).abs() < 0.01);
        assert!((padding.font_size - 14.0).abs() < 0.01);
        assert_eq!(
            tail_padding_for_viewport(f32::NAN, 600.0, 20.0, 14.0),
            TailPadding::default(),
            "invalid metrics never create a tail"
        );
    }

    #[test]
    fn lazy_row_model_appends_blank_tail_rows_without_moving_document_rows() {
        let source = "first
second
";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let real = layout.visual_line_count();
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));

        let tail = TailPadding {
            rows: 3,
            height: 21.0,
            font_size: 14.0,
        };
        model.set_tail_padding(tail);
        assert_eq!(model.row_count(), real + 3);
        assert_eq!(model.added.get(), 3);
        let first_tail = model.row_data(real).expect("first tail row");
        assert!(first_tail.text.is_empty());
        assert!((first_tail.height - 21.0).abs() < 0.01);
        assert_eq!(first_tail.source_start, -1);
        assert!(model.row_data(real + 3).is_none());
        assert!(
            model.row_data(real - 1).is_some(),
            "document rows keep their indices and content"
        );

        model.set_tail_padding(TailPadding::default());
        assert_eq!(model.row_count(), real);
        assert_eq!(model.removed.get(), 3);
        assert!(model.row_data(real).is_none());
    }

    #[test]
    fn row_model_total_height_includes_tail_padding() {
        let source = "# title\n\nbody\n";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let document_height = layout.total_height;
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout, 0..0, (0, 0));
        assert!((model.total_height() - document_height).abs() < 0.01);

        model.set_tail_padding(TailPadding {
            rows: 4,
            height: 21.0,
            font_size: 14.0,
        });
        assert!((model.total_height() - (document_height + 84.0)).abs() < 0.01);
    }

    #[test]
    fn clipboard_text_uses_markdown_source_only_in_wysiwyg_mode() {
        let source = "**bold** and [link](https://example.com)\n";
        let mut tabs = chainnote::app::tab_manager::TabManager::new();
        let inserted = tabs.active_mut().replace_source_range(0..0, source, 0, 0);
        assert!(inserted);
        let bold = source.find("bold").unwrap();
        tabs.active_mut().update_cursor(bold + "bold".len(), bold);
        let shared = crate::ui_bridge::Shared::new(
            tabs,
            app_settings::Settings::default(),
            chainnote::app::folder_tree::FolderTree::default(),
            None,
        );
        shared.wysiwyg.borrow_mut().layout = Some(Rc::new(WysiwygLayout::build(
            source,
            &markdown::parse(source),
        )));

        assert_eq!(
            selected_clipboard_text(&shared).as_deref(),
            Some("**bold**")
        );
        assert_eq!(selected_display_text(&shared).as_deref(), Some("bold"));

        shared.tabs.borrow_mut().set_view_mode(ViewMode::Source);
        assert_eq!(
            selected_clipboard_text(&shared).as_deref(),
            Some(&source[bold..bold + "bold".len()])
        );
    }

    #[test]
    fn clipboard_text_omits_heading_prefix_for_word_selection() {
        let source = "# title\n";
        let mut tabs = chainnote::app::tab_manager::TabManager::new();
        let inserted = tabs.active_mut().replace_source_range(0..0, source, 0, 0);
        assert!(inserted);
        let title = source.find("title").unwrap();
        tabs.active_mut()
            .update_cursor(title + "title".len(), title);
        let shared = crate::ui_bridge::Shared::new(
            tabs,
            app_settings::Settings::default(),
            chainnote::app::folder_tree::FolderTree::default(),
            None,
        );
        shared.wysiwyg.borrow_mut().layout = Some(Rc::new(WysiwygLayout::build(
            source,
            &markdown::parse(source),
        )));

        assert_eq!(selected_clipboard_text(&shared).as_deref(), Some("title"));
        assert_eq!(selected_display_text(&shared).as_deref(), Some("title"));
    }

    #[test]
    fn context_target_exposes_link_table_and_task_actions() {
        let source = "- [ ] task

[link](https://example.com)

| a | b |
| - | - |
| 1 | 2 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));

        let link_offset = source.find("link").unwrap();
        let link =
            context_target_for_layout(&layout, link_offset, layout.visual_for_offset(link_offset))
                .expect("link target");
        assert_eq!(
            link.link.as_ref().map(|target| target.destination.as_ref()),
            Some("https://example.com")
        );
        assert!(link.table.is_none());
        assert!(link.task.is_none());

        let task_offset = source.find("task").unwrap();
        let task =
            context_target_for_layout(&layout, task_offset, layout.visual_for_offset(task_offset))
                .expect("task target");
        assert_eq!(task.task, Some(false));
        assert!(task.table.is_none());

        let cell_offset = source.find('1').unwrap();
        let cell =
            context_target_for_layout(&layout, cell_offset, layout.visual_for_offset(cell_offset))
                .expect("table target");
        let table = cell.table.expect("table metadata");
        assert_eq!(table.column, 0);
        assert!(table.row_deletable);
        assert!(table.column_deletable);

        let header_offset = source.find("| a |").unwrap() + 2;
        let header = context_target_for_layout(
            &layout,
            header_offset,
            layout.visual_for_offset(header_offset),
        )
        .expect("header target");
        let header_table = header.table.expect("header table metadata");
        assert!(!header_table.row_deletable);
        assert!(header_table.column_deletable);

        // Source rows are literal text: a task-like line must not expose the
        // Wysiwyg checkbox command there.
        let source_layout = WysiwygLayout::build_source(
            source,
            1.0,
            chainnote::core::wysiwyg::FontMetrics::default(),
            None,
        );
        let task = context_target_for_layout(
            &source_layout,
            task_offset,
            source_layout.visual_for_offset(task_offset),
        )
        .expect("source task target");
        assert!(task.task.is_none());
    }

    #[test]
    fn source_rows_never_paint_a_task_checkbox() {
        let source = "- [ ] task\n\n```\n- [ ] literal\n```\n";
        let layout = WysiwygLayout::build_source(
            source,
            1.0,
            chainnote::core::wysiwyg::FontMetrics::default(),
            None,
        );
        let mut cache = ImageCache::default();
        for index in 0..layout.rows.len() {
            let row = build_row(&layout, index, 0, &(0..0), 0, 0, None, &mut cache);
            assert!(!row.task, "source row {index} must not expose a task");
            assert!(
                !row.show_task,
                "source row {index} must stay literal Markdown"
            );
        }

        // The source row that contains the actual task marker also stays
        // literal even when the caret sits in its text.
        let caret = source.find("task").unwrap();
        let row = build_row(&layout, 0, 0, &(caret..caret), 0, caret, None, &mut cache);
        assert!(!row.task);
        assert!(!row.show_task);
        assert_eq!(row.text, "- [ ] task");
    }

    #[test]
    fn source_rows_render_syntax_only_for_known_non_markdown_paths() {
        let source = "let ok = true; let n = 42; let s = \"hi\"; // note\n";
        let layout = Rc::new(WysiwygLayout::build_source(
            source,
            1.0,
            FontMetrics::default(),
            None,
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);

        model.set_document_path(Some(Path::new("src/main.rs")));
        model.reset(layout.clone(), 0..0, (0, 0));
        let row = model.row_data(0).expect("source row");
        let styled: Vec<(String, i32)> = row
            .spans
            .iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect();
        let keyword_decl = syntax_code(SyntaxKind::KeywordDeclaration);
        assert!(
            styled.contains(&("let".to_owned(), keyword_decl)),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("true".to_owned(), syntax_code(SyntaxKind::Constant))),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("42".to_owned(), syntax_code(SyntaxKind::Number))),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("\"hi\"".to_owned(), syntax_code(SyntaxKind::String))),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("// note".to_owned(), syntax_code(SyntaxKind::CommentLine))),
            "{styled:?}"
        );
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, source.trim_end_matches('\n'));

        // Markdown files, unknown extensions and Untitled documents stay plain.
        for path in [
            Some(Path::new("note.md")),
            Some(Path::new("notes.txt")),
            None,
        ] {
            model.set_document_path(path);
            let row = model.row_data(0).expect("source row");
            assert!(
                row.spans.iter().all(|span| span.syntax == 0),
                "{path:?} must not color Source rows"
            );
        }

        // A rename/save-as path update changes the language without keeping
        // the previous row's tokens.
        model.set_document_path(Some(Path::new("main.py")));
        model.reset(layout.clone(), 0..0, (0, 0));
        let row = model.row_data(0).expect("python row");
        assert!(
            !row.spans.iter().any(|span| {
                span.text.as_str() == "let"
                    && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
            }),
            "the Rust keyword classification must not leak into Python"
        );
        assert!(row.spans.iter().any(|span| {
            span.text.as_str() == "let" && span.syntax == syntax_code(SyntaxKind::Variable)
        }));

        // WYSIWYG rows for the same path have `plain == false` and never get
        // code-file syntax colors.
        let rich = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        model.set_document_path(Some(Path::new("src/main.rs")));
        model.reset(rich, 0..0, (0, 0));
        let row = model.row_data(0).expect("rich row");
        assert!(row.spans.iter().all(|span| span.syntax == 0));

        // An in-place layout replacement invalidates the single-row cache.
        model.set_document_path(Some(Path::new("src/main.rs")));
        model.reset(layout, 0..0, (0, 0));
        let before = model.row_data(0).expect("cached row");
        assert!(before.spans.iter().any(|span| {
            span.text.as_str() == "let"
                && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
        }));
        model.detach_layout();
        let edited = Rc::new(WysiwygLayout::build_source(
            "fn updated() {}\n",
            1.0,
            FontMetrics::default(),
            None,
        ));
        model.update_layout(edited);
        let after = model.row_data(0).expect("edited row");
        assert!(after.spans.iter().any(|span| {
            span.text.as_str() == "fn" && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
        }));
        assert!(!after.spans.iter().any(|span| span.text.as_str() == "let"));
    }

    #[test]
    fn source_rows_keep_syntax_on_ime_prefix_and_suffix() {
        let source = "let ok = \"hello\";\n";
        let layout = Rc::new(WysiwygLayout::build_source(
            source,
            1.0,
            FontMetrics::default(),
            None,
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let hello = source.find("hello").unwrap();
        model.set_document_path(Some(Path::new("main.rs")));
        model.reset(layout.clone(), 0..0, (0, hello));
        model.set_ime_selection(Some(hello..hello + "hello".len()));

        let row = model.row_data(0).expect("composing row");
        let prefix: String = row
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        let suffix: String = row
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(prefix, "let ok = \"");
        assert_eq!(suffix, "\";");
        assert!(row.prefix_spans.iter().any(|span| {
            span.text.as_str() == "let"
                && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
        }));
        assert!(row.prefix_spans.iter().any(|span| {
            span.text.as_str() == "\"" && span.syntax == syntax_code(SyntaxKind::String)
        }));
        assert!(row.suffix_spans.iter().any(|span| {
            span.text.as_str() == "\"" && span.syntax == syntax_code(SyntaxKind::String)
        }));
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, "let ok = \"\";");

        model.set_ime_selection(None);
        let row = model.row_data(0).expect("restored row");
        assert!(row.spans.iter().any(|span| {
            span.text.as_str() == "\"hello\"" && span.syntax == syntax_code(SyntaxKind::String)
        }));
    }

    #[test]
    fn source_rows_keep_multiline_state_across_edits_and_random_access() {
        let source = "/* open\nstill comment\n*/\nlet x = 1;\n";
        let layout = Rc::new(WysiwygLayout::build_source(
            source,
            1.0,
            FontMetrics::default(),
            None,
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_document_path(Some(Path::new("main.rs")));
        model.reset(layout.clone(), 0..0, (0, 0));

        let comment_block = syntax_code(SyntaxKind::CommentBlock);
        let line0 = model.row_data(0).expect("row 0");
        assert!(line0.spans.iter().all(|span| span.syntax == comment_block));
        let line1 = model.row_data(1).expect("row 1");
        assert!(line1.spans.iter().all(|span| span.syntax == comment_block));
        let line2 = model.row_data(2).expect("row 2");
        assert!(line2.spans.iter().all(|span| span.syntax == comment_block));

        // Jumping to a later row reconstructs the state from checkpoints.
        model.reset(layout, 0..0, (0, 0));
        let line3 = model.row_data(3).expect("row 3");
        assert!(line3.spans.iter().any(|span| {
            span.text.as_str() == "let"
                && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
        }));

        // A local edit invalidates checkpoints from the edited row onward.
        let edited = Rc::new(WysiwygLayout::build_source(
            "/* closed */\nstill comment\n// note\nlet x = 1;\n",
            1.0,
            FontMetrics::default(),
            None,
        ));
        model.update_layout_after_edit(edited, 0);
        let line1 = model.row_data(1).expect("edited row 1");
        assert!(
            line1
                .spans
                .iter()
                .all(|span| span.syntax == 0 || span.syntax == syntax_code(SyntaxKind::Variable)),
            "row 1 must no longer inherit the closed block comment: {:?}",
            line1
                .spans
                .iter()
                .map(|span| (span.text.to_string(), span.syntax))
                .collect::<Vec<_>>()
        );
        let line2 = model.row_data(2).expect("edited row 2");
        assert!(line2.spans.iter().any(|span| {
            span.text.as_str() == "// note" && span.syntax == syntax_code(SyntaxKind::CommentLine)
        }));
        let line3 = model.row_data(3).expect("edited row 3");
        assert!(line3.spans.iter().any(|span| {
            span.text.as_str() == "let"
                && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
        }));
    }

    #[test]
    fn source_caret_measure_prefix_spans_match_painted_syntax_spans() {
        let source = "pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0\n";
        let text = source.trim_end_matches('\n');
        let layout = Rc::new(WysiwygLayout::build_source(
            source,
            1.0,
            FontMetrics::default(),
            None,
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_document_path(Some(Path::new("src/main.rs")));
        model.reset(layout.clone(), 0..0, (0, text.len()));
        let painted = model.row_data(0).expect("painted source row");
        let syntax_segments = model.syntax_segments_for_row(&layout, 0);
        assert!(
            syntax_segments.len() > 1,
            "syntax segments must be available for caret measurement"
        );
        let row = layout.row(0);
        let measured: Vec<(String, i32)> =
            ui_spans_for_range_with_syntax(&row, 0..text.len(), &[], &syntax_segments)
                .into_iter()
                .map(|span| (span.text.to_string(), span.syntax))
                .collect();
        let painted_spans: Vec<(String, i32)> = painted
            .spans
            .iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect();
        assert_eq!(
            measured, painted_spans,
            "measured prefix spans must split like the painted spans"
        );
        assert!(
            painted_spans.iter().any(|(_, syntax)| *syntax != 0),
            "source spans carry syntax scopes"
        );
        let prefix_end = text.len() - 1;
        let prefix: String =
            ui_spans_for_range_with_syntax(&row, 0..prefix_end, &[], &syntax_segments)
                .into_iter()
                .map(|span| span.text.to_string())
                .collect();
        assert_eq!(prefix, &text[..prefix_end]);
    }

    #[test]
    fn source_selection_background_uses_painted_syntax_spans() {
        let source = "System.out.println(cache.get(4)); // 4";
        let start = source.find("cache").unwrap();
        let end = start + "cache".len();
        let layout = Rc::new(WysiwygLayout::build_source(
            source,
            1.0,
            FontMetrics::default(),
            None,
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_document_path(Some(Path::new("src/Main.java")));
        model.reset(layout.clone(), start..end, (0, start));
        let row = model.row_data(0).expect("selected source row");
        assert!(row.sel_visible);
        let segments = syntax::highlight_line(Language::Java, source);
        let expected =
            layout.selection_segments_for_row_visible_with_syntax(0, &(start..end), &[], &segments);
        assert_eq!(expected.len(), 1);
        assert!((row.sel_x1 - expected[0].x1).abs() < 0.01);
        assert!((row.sel_x2 - expected[0].x2).abs() < 0.01);
        let unsplit = layout.selection_segments_for_row_visible(0, &(start..end), &[]);
        assert!(
            (row.sel_x1 - unsplit[0].x1).abs() > 0.01 || (row.sel_x2 - unsplit[0].x2).abs() > 0.01,
            "selection background must use syntax-split rounded widths"
        );
    }

    #[test]
    fn source_rows_disable_highlighting_when_setting_is_off() {
        let source = "pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0\n";
        let text = source.trim_end_matches('\n');
        let layout = Rc::new(WysiwygLayout::build_source(
            source,
            1.0,
            FontMetrics::default(),
            None,
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_document_path(Some(Path::new("src/main.rs")));
        model.set_syntax_highlighting(false);
        model.reset(layout.clone(), 0..0, (0, 0));
        let plain = model.row_data(0).expect("plain source row");
        assert!(
            plain.spans.iter().all(|span| span.syntax == 0),
            "disabled highlighting must keep plain spans"
        );
        assert_eq!(
            plain
                .spans
                .iter()
                .map(|span| span.text.to_string())
                .collect::<String>(),
            text
        );
        assert!(model.syntax_segments_for_row(&layout, 0).is_empty());
        // Turning it back on updates the single-row cache without a reset.
        model.set_syntax_highlighting(true);
        let highlighted = model.row_data(0).expect("highlighted source row");
        assert!(
            highlighted
                .spans
                .iter()
                .any(|span| span.syntax == syntax_code(SyntaxKind::KeywordDeclaration))
        );
        assert!(!model.syntax_segments_for_row(&layout, 0).is_empty());
    }

    fn rich_code_model(source: &str) -> (Rc<WysiwygLayout>, WysiwygRowsModel) {
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        (layout, model)
    }

    fn row_styled_text(row: &RichRow) -> Vec<(String, i32)> {
        row.spans
            .iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect()
    }

    #[test]
    fn wysiwyg_fenced_code_blocks_highlight_content_by_fence_language() {
        let source = "```rust\nfn main() { let ok = true; let n = 42; }\n```\n";
        let (_layout, model) = rich_code_model(source);
        let keyword_decl = syntax_code(SyntaxKind::KeywordDeclaration);
        let constant = syntax_code(SyntaxKind::Constant);
        let number = syntax_code(SyntaxKind::Number);

        let opening = model.row_data(0).expect("opening fence");
        assert!(
            opening.spans.iter().all(|span| span.syntax == 0),
            "fence delimiter rows stay uncolored: {:?}",
            row_styled_text(&opening)
        );
        let content = model.row_data(1).expect("code content");
        let styled = row_styled_text(&content);
        assert!(
            styled.contains(&("fn".to_owned(), keyword_decl)),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("let".to_owned(), keyword_decl)),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("true".to_owned(), constant)),
            "{styled:?}"
        );
        assert!(styled.contains(&("42".to_owned(), number)), "{styled:?}");
        let visible: String = content
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "fn main() { let ok = true; let n = 42; }");
        let closing = model.row_data(2).expect("closing fence");
        assert!(closing.spans.iter().all(|span| span.syntax == 0));

        // Unknown/missing fence tags and indented code stay plain even in
        // Wysiwyg.
        let plain_source =
            "```unknown\nfn main() {}\n```\n\n```\nlet x = 1;\n```\n\n    fn indented() {}\n";
        let (_layout, plain_model) = rich_code_model(plain_source);
        for row in 0..6 {
            let built = plain_model.row_data(row).expect("plain row");
            assert!(
                built.spans.iter().all(|span| span.syntax == 0),
                "row {row} must stay plain: {:?}",
                row_styled_text(&built)
            );
        }
    }

    #[test]
    fn wysiwyg_fenced_code_highlight_keeps_container_prefix_uncolored() {
        let quoted = "> ```python\n> def run(x):\n>     return 42  # note\n> ```\n";
        let (_layout, model) = rich_code_model(quoted);
        let def = model.row_data(1).expect("quoted def row");
        let styled = row_styled_text(&def);
        assert!(
            styled
                .iter()
                .any(|(text, syntax)| text == "> " && *syntax == 0),
            "quote marker must stay plain: {styled:?}"
        );
        assert!(
            styled.contains(&(
                "def".to_owned(),
                syntax_code(SyntaxKind::KeywordDeclaration)
            )),
            "{styled:?}"
        );
        assert!(
            styled.contains(&(
                "run".to_owned(),
                syntax_code(SyntaxKind::FunctionDeclaration)
            )),
            "{styled:?}"
        );
        let ret = model.row_data(2).expect("quoted return row");
        let styled = row_styled_text(&ret);
        assert!(
            styled
                .iter()
                .any(|(text, syntax)| text == "> " && *syntax == 0),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("return".to_owned(), syntax_code(SyntaxKind::KeywordControl))),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("42".to_owned(), syntax_code(SyntaxKind::Number))),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("  # note".to_owned(), syntax_code(SyntaxKind::CommentLine)))
                || styled.contains(&("# note".to_owned(), syntax_code(SyntaxKind::CommentLine))),
            "{styled:?}"
        );
        let visible: String = def.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, "> def run(x):");

        let listed = "-   ```rust\n    fn list() {}\n    ```\n";
        let (_layout, list_model) = rich_code_model(listed);
        let body = list_model.row_data(1).expect("listed code row");
        let styled = row_styled_text(&body);
        assert!(
            styled.contains(&("fn".to_owned(), syntax_code(SyntaxKind::KeywordDeclaration))),
            "{styled:?}"
        );
        let visible: String = body
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "  fn list() {}");
    }

    #[test]
    fn wysiwyg_fenced_code_highlight_carries_multiline_state_and_resets_blocks() {
        let mut source = String::from("```rust\n/* open\n");
        for _ in 0..70 {
            source.push_str("still comment\n");
        }
        source.push_str("*/\nlet x = 1;\n```\n\n```python\n# note\nx = 2\n```\n");
        let (_layout, model) = rich_code_model(&source);
        let comment_block = syntax_code(SyntaxKind::CommentBlock);

        // Row 70 lies past the 64-row checkpoint inside the block comment.
        let deep = model.row_data(70).expect("deep comment row");
        assert!(
            deep.spans.iter().all(|span| span.syntax == comment_block),
            "checkpoint jump must keep block-comment state: {:?}",
            row_styled_text(&deep)
        );
        let close = model.row_data(72).expect("closing comment line");
        assert!(
            close.spans.iter().all(|span| span.syntax == comment_block),
            "{:?}",
            row_styled_text(&close)
        );
        let after = model.row_data(73).expect("after block comment");
        let styled = row_styled_text(&after);
        assert!(
            styled.contains(&(
                "let".to_owned(),
                syntax_code(SyntaxKind::KeywordDeclaration)
            )),
            "{styled:?}"
        );
        assert!(
            styled.contains(&("1".to_owned(), syntax_code(SyntaxKind::Number))),
            "{styled:?}"
        );

        // The Python block starts fresh: its comment is a line comment, not
        // the previous Rust block comment state.
        let python = model.row_data(77).expect("python comment row");
        let styled = row_styled_text(&python);
        assert!(
            styled.contains(&("# note".to_owned(), syntax_code(SyntaxKind::CommentLine))),
            "{styled:?}"
        );
        assert!(
            styled.iter().all(|(_, syntax)| *syntax != comment_block),
            "{styled:?}"
        );
    }

    #[test]
    fn wysiwyg_fenced_code_highlight_honors_setting_and_ime_split() {
        let source = "```rust\nlet ok = \"hello\";\n```\n";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let keyword_decl = syntax_code(SyntaxKind::KeywordDeclaration);

        model.set_syntax_highlighting(false);
        model.reset(layout.clone(), 0..0, (0, 0));
        let plain = model.row_data(1).expect("plain code row");
        assert!(plain.spans.iter().all(|span| span.syntax == 0));
        let visible: String = plain
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "let ok = \"hello\";");

        model.set_syntax_highlighting(true);
        let lit = model.row_data(1).expect("highlighted code row");
        assert!(row_styled_text(&lit).contains(&("let".to_owned(), keyword_decl)));
        assert!(!model.syntax_segments_for_row(&layout, 1).is_empty());
        assert!(model.syntax_segments_for_row(&layout, 0).is_empty());

        let hello = layout.row(1).text.find("hello").unwrap();
        let hello_global = layout.row(1).source_start() + hello;
        model.reset(layout.clone(), 0..0, (1, hello));
        model.set_ime_selection(Some(hello_global..hello_global + "hello".len()));
        let composing = model.row_data(1).expect("IME code row");
        assert!(
            composing
                .prefix_spans
                .iter()
                .any(|span| span.text.as_str() == "let" && span.syntax == keyword_decl),
            "{:?}",
            composing
                .prefix_spans
                .iter()
                .map(|span| (span.text.to_string(), span.syntax))
                .collect::<Vec<_>>()
        );
        let suffix: String = composing
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(suffix, "\";");
    }

    #[test]
    fn wysiwyg_code_caret_spans_and_geometry_match_painted_syntax() {
        let source = "```rust\nlet value = \"hi\"; // note\n```\n";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let text = layout.row(1).text.clone();
        model.reset(layout.clone(), 0..0, (0, text.len()));

        let painted = model.row_data(1).expect("painted code row");
        let syntax_segments = model.syntax_segments_for_row(&layout, 1);
        assert!(syntax_segments.len() > 1);
        let measured: Vec<(String, i32)> =
            ui_spans_for_range_with_syntax(&layout.row(1), 0..text.len(), &[], &syntax_segments)
                .into_iter()
                .map(|span| (span.text.to_string(), span.syntax))
                .collect();
        let painted_spans: Vec<(String, i32)> = row_styled_text(&painted);
        assert_eq!(measured, painted_spans);
        let row = layout.row(1);
        for local in 0..=text.len() {
            if !text.is_char_boundary(local) {
                continue;
            }
            let x = row.x_at_local_in_line_visible_with_syntax(local, 0, &[], &syntax_segments);
            let hit = row.local_at_x_in_line_visible_with_syntax(x, 0, &[], &syntax_segments);
            assert_eq!(hit, local, "round-trip at byte {local}");
        }
    }

    #[test]
    fn empty_brackets_without_a_space_stay_literal_list_text() {
        let source = "- []\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        // Keep the list row inactive so the decorative bullet is painted.
        let row = build_row(
            &layout,
            0,
            0,
            &(0..0),
            1,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert!(!row.task);
        assert!(!row.show_task);
        assert_eq!(row.bullet, "•");
        assert_eq!(row.text, "- []");
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, "[]");
    }

    #[test]
    fn code_block_task_like_lines_do_not_paint_a_checkbox() {
        let source = "```\n- [ ] literal\n```\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let offset = source.find("literal").unwrap();
        let index = layout.row_for_offset(offset);
        let local = offset - layout.row(index).source_start();
        let row = build_row(
            &layout,
            index,
            0,
            &(offset..offset),
            index,
            local,
            None,
            &mut ImageCache::default(),
        );
        assert_eq!(row.text, "- [ ] literal");
        assert!(!row.task);
        assert!(!row.show_task);
        let target = context_target_for_layout(&layout, offset, layout.visual_for_offset(offset))
            .expect("code block target");
        assert!(target.task.is_none());
    }

    #[test]
    fn task_checkbox_origin_matches_the_list_geometry() {
        let source = "- [ ] task\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let caret = source.find("task").unwrap();
        let row = build_row(
            &layout,
            0,
            0,
            &(caret..caret),
            0,
            caret,
            None,
            &mut ImageCache::default(),
        );
        assert!(row.task);
        assert!(row.show_task);
        assert!((row.task_x - (row.indent - row.bullet_offset + 2.0)).abs() < 0.01);
    }

    #[test]
    fn selected_display_text_renders_table_cells_without_markup() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let mut tabs = chainnote::app::tab_manager::TabManager::new();
        let inserted = tabs.active_mut().replace_source_range(0..0, source, 0, 0);
        assert!(inserted);
        let first = source.find('a').unwrap();
        let last = source.find('2').unwrap() + 1;
        tabs.active_mut().update_cursor(last, first);
        let shared = crate::ui_bridge::Shared::new(
            tabs,
            app_settings::Settings::default(),
            chainnote::app::folder_tree::FolderTree::default(),
            None,
        );
        shared.wysiwyg.borrow_mut().layout = Some(Rc::new(WysiwygLayout::build(
            source,
            &markdown::parse(source),
        )));

        assert_eq!(
            selected_display_text(&shared).as_deref(),
            Some("a\tb\n1\t2")
        );
    }

    #[test]
    fn table_rows_expose_rendered_cells_without_raw_pipes() {
        let source = "| Left | Center |
| :--- | :---: |
| a | **b** |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));

        let header = build_row(
            &layout,
            0,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert!(header.table);
        assert!(header.table_header);
        assert!(!header.sel_visible);
        let cells: Vec<_> = header.table_cells.iter().collect();
        assert_eq!(cells.len(), 2);
        let first: Vec<_> = cells[0].spans.iter().collect();
        assert_eq!(first[0].text.as_str(), "Left");
        assert_eq!(cells[0].alignment, 0);
        assert_eq!(cells[1].alignment, 1);
        assert_eq!(
            header.table_width,
            layout.row(0).table.as_ref().unwrap().total_width
        );

        let body = build_row(
            &layout,
            2,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert!(body.table);
        assert!(!body.table_header);
        let cells: Vec<_> = body.table_cells.iter().collect();
        let bold: Vec<_> = cells[1].spans.iter().collect();
        assert!(
            bold.iter()
                .any(|span| span.bold && span.text.as_str() == "b")
        );
        assert!(
            cells
                .iter()
                .flat_map(|cell| cell.spans.iter())
                .all(|span| !span.marker)
        );

        let delimiter = build_row(
            &layout,
            1,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert!(delimiter.table);
        assert!(delimiter.table_delimiter);
        assert_eq!(delimiter.table_cells.iter().count(), 0);
    }

    #[test]
    fn table_cell_editing_exposes_active_raw_spans_and_selection() {
        let source = "| **a** | b |
| - | - |
| 1 | 2 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let a = source.find('a').unwrap();
        let caret_local = a + 1 - row.source_start();
        let rich = build_row(
            &layout,
            0,
            0,
            &(a..a + 1),
            0,
            caret_local,
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = rich.table_cells.iter().collect();
        assert_eq!(cells.len(), 2);
        assert!(cells[0].active);
        assert!(!cells[1].active);
        assert!(cells[0].sel_visible);
        assert!(cells[0].sel_x2 > cells[0].sel_x1);
        let active_text: String = cells[0]
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(active_text, "**a**");
        assert!(cells[0].spans.iter().any(|span| span.marker));
        let prefix: String = cells[0]
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        let suffix: String = cells[0]
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(format!("{prefix}{suffix}"), "**a**");
        let inactive_text: String = cells[1]
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(inactive_text, "b");
        assert!(cells[1].spans.iter().all(|span| !span.marker));
    }

    #[test]
    fn table_selection_delete_mode_promotes_full_rows_and_columns() {
        let source = "| a | b | c |
| - | - | - |
| 1 | 2 | 3 |
| 4 | 5 | 6 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let grid = &layout.rows[0].table.as_ref().expect("table grid").grid;

        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 2..3,
                    columns: 0..3,
                },
            ),
            TableSelectionDelete::Rows(2..3),
            "a full body row removes the row"
        );
        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 2..4,
                    columns: 0..3,
                },
            ),
            TableSelectionDelete::Rows(2..4),
            "multiple full body rows remove the rows"
        );
        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 0..4,
                    columns: 1..2,
                },
            ),
            TableSelectionDelete::Columns(1..2),
            "a full column removes the column"
        );
        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 2..4,
                    columns: 0..2,
                },
            ),
            TableSelectionDelete::Clear,
            "a partial rectangle only clears contents"
        );
        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 0..1,
                    columns: 0..3,
                },
            ),
            TableSelectionDelete::Rows(0..1),
            "the header row promotes the next body row"
        );
        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 0..3,
                    columns: 0..3,
                },
            ),
            TableSelectionDelete::Rows(0..3),
            "header plus body rows promote the next remaining row"
        );
        assert_eq!(
            table_selection_delete_mode(
                grid,
                &markdown::TableCellSelection {
                    rows: 0..4,
                    columns: 0..3,
                },
            ),
            TableSelectionDelete::Table,
            "the whole table selection removes the table"
        );
    }

    #[test]
    fn table_rectangle_selection_highlights_every_selected_cell() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let one = source.find('1').unwrap();
        let four = source.find('4').unwrap();
        let selection = one..four + 1;
        let caret_local = one - layout.row(2).source_start();

        let row2 = build_row(
            &layout,
            2,
            0,
            &selection,
            2,
            caret_local,
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = row2.table_cells.iter().collect();
        assert!(cells[0].sel_visible);
        assert!(cells[1].sel_visible);
        assert_eq!(cells[0].sel_x1, 0.0);
        assert!((cells[0].sel_x2 - cells[0].width).abs() < 0.01);

        let row3 = build_row(
            &layout,
            3,
            0,
            &selection,
            2,
            caret_local,
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = row3.table_cells.iter().collect();
        assert!(cells[0].sel_visible);
        assert!(cells[1].sel_visible);

        let header = build_row(
            &layout,
            0,
            0,
            &selection,
            2,
            caret_local,
            None,
            &mut ImageCache::default(),
        );
        assert!(header.table_cells.iter().all(|cell| !cell.sel_visible));

        // A normal text selection inside one cell keeps the partial
        // active-cell highlight instead of selecting the whole cell.
        let single = build_row(
            &layout,
            2,
            0,
            &(one..one + 1),
            2,
            caret_local,
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = single.table_cells.iter().collect();
        assert!(cells[0].sel_visible);
        assert!(!cells[1].sel_visible);
        assert!(cells[0].sel_x1 > 0.0);
    }

    #[test]
    fn table_rows_paint_selection_only_inside_cells() {
        let source = "| a | b |\n| - | - |\n| A | B |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let b = source.find('B').unwrap();
        let row = build_row(
            &layout,
            2,
            0,
            &(b..b + 1),
            2,
            b + 1 - layout.row(2).source_start(),
            None,
            &mut ImageCache::default(),
        );
        assert!(row.table);
        assert!(
            !row.sel_visible,
            "the cell highlight replaces the flat row-wide rectangle"
        );
        let cells: Vec<_> = row.table_cells.iter().collect();
        assert!(!cells[0].sel_visible);
        assert!(cells[1].sel_visible);
    }

    #[test]
    fn partial_table_selection_does_not_depend_on_the_caret_end() {
        let source = "before\n\n| a | b |\n| - | - |\n| 12 | 34 |\n\nafter\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let four = source.find('4').unwrap();
        let after = source.find("after").unwrap();
        // The selection starts on the last character of cell 1 and leaves the
        // table to the right, so only part of that cell is selected.
        let selection = four..after + "after".len();
        let table_row = layout.row_for_offset(four);
        let after_row = layout.row_for_offset(after);
        let forward = build_row(
            &layout,
            table_row,
            0,
            &selection,
            after_row,
            after - layout.row(after_row).source_start(),
            None,
            &mut ImageCache::default(),
        );
        // A reversed drag keeps the same selection but the caret inside the
        // cell; both directions must paint the same text.
        let backward = build_row(
            &layout,
            table_row,
            0,
            &selection,
            table_row,
            four - layout.row(table_row).source_start(),
            None,
            &mut ImageCache::default(),
        );
        let unit = layout.row(table_row).char_width();
        let pad = wysiwyg::TABLE_CELL_PADDING_X;
        let forward_cells: Vec<_> = forward.table_cells.iter().collect();
        let backward_cells: Vec<_> = backward.table_cells.iter().collect();
        assert!(!forward_cells[0].sel_visible);
        assert!(forward_cells[1].sel_visible);
        assert!(backward_cells[1].sel_visible);
        assert!((forward_cells[1].sel_x1 - (pad + unit)).abs() < 0.01);
        assert!((forward_cells[1].sel_x2 - (pad + 2.0 * unit)).abs() < 0.01);
        assert!((forward_cells[1].sel_x1 - backward_cells[1].sel_x1).abs() < 0.01);
        assert!((forward_cells[1].sel_x2 - backward_cells[1].sel_x2).abs() < 0.01);
    }

    #[test]
    fn read_only_partial_table_selection_uses_rendered_text_geometry() {
        let source = "| **a** | b |\n| - | - |\n| 1 | 2 |\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        layout.set_read_only(true);
        let a = source.find('a').unwrap();
        let row = build_row(
            &layout,
            0,
            0,
            &(a..a + 1),
            0,
            a + 1 - layout.row(0).source_start(),
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = row.table_cells.iter().collect();
        assert!(!cells[0].active);
        assert!(cells[0].sel_visible);
        let unit = layout.row(0).char_width();
        let pad = wysiwyg::TABLE_CELL_PADDING_X;
        assert!(
            (cells[0].sel_x1 - pad).abs() < 0.01,
            "the highlight starts at the painted `a`, not after `**`"
        );
        assert!(
            (cells[0].sel_x2 - (pad + unit)).abs() < 0.01,
            "the highlight covers one visible glyph, not the raw markers"
        );
    }

    #[test]
    fn document_selection_highlights_every_table_cell() {
        let source = "intro\n\n| a | b |\n| - | - |\n| 1 | 20 |\n\noutro\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let selection = 0..source.len();
        let caret_row = layout.row_for_offset(source.len());
        let caret_local = source.len() - layout.row(caret_row).source_start();

        let mut saw_table_row = false;
        for index in 0..layout.rows.len() {
            let row = build_row(
                &layout,
                index,
                0,
                &selection,
                caret_row,
                caret_local,
                None,
                &mut ImageCache::default(),
            );
            if !row.table || row.table_delimiter {
                continue;
            }
            saw_table_row = true;
            let cells: Vec<_> = row.table_cells.iter().collect();
            assert_eq!(cells.len(), 2);
            for (column, cell) in cells.iter().enumerate() {
                assert!(
                    cell.sel_visible,
                    "row {index} cell {column} is not selected"
                );
                assert_eq!(cell.sel_x1, 0.0);
                assert!((cell.sel_x2 - cell.width).abs() < 0.01);
            }
        }
        assert!(saw_table_row);

        // A selection that starts before the table still fully highlights the
        // cells it covers; the endpoint cell keeps the partial highlight.
        let two = source.find('2').unwrap();
        let selection = 0..two + 1;
        let row = build_row(
            &layout,
            4,
            0,
            &selection,
            4,
            two + 1 - layout.row(4).source_start(),
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = row.table_cells.iter().collect();
        assert!(cells[0].sel_visible);
        assert_eq!(cells[0].sel_x1, 0.0);
        assert!((cells[0].sel_x2 - cells[0].width).abs() < 0.01);
        assert!(cells[1].sel_visible);
        assert!(cells[1].sel_x1 > 0.0);
        assert!(cells[1].sel_x2 > cells[1].sel_x1);
        assert!(cells[1].sel_x2 < cells[1].width);
    }

    #[test]
    fn table_cell_hidden_input_keeps_a_typed_trailing_space() {
        let source = "| a  | b |
| - | - |
| 1 | 2 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let a = source.find('a').unwrap();
        let caret = a + 2;
        let input = table_cell_input(row, caret).expect("cell input");
        assert_eq!(input.cell, 0);
        assert_eq!(input.start, a);
        assert_eq!(&row.text[input.range.clone()], "a ");
        assert_eq!(input.cursor, 2);

        // The hidden input text and caret must insert after the typed space,
        // before the table's original padding.
        let (range, replacement) = wysiwyg::line_diff("a ", "a b").expect("insert b");
        assert_eq!(range, 2..2);
        assert_eq!(replacement, "b");
        let mut typed = source.to_owned();
        let at = input.start + range.start;
        typed.replace_range(at..at, &replacement);
        assert!(typed.starts_with("| a b | b |"), "{typed:?}");

        // The row model keeps cell 0 active while the caret is in its padding
        // so the caret and the IME preedit stay visible.
        let rich = build_row(
            &layout,
            0,
            0,
            &(0..0),
            0,
            caret - row.source_start(),
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = rich.table_cells.iter().collect();
        assert!(cells[0].active);
        let prefix: String = cells[0]
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        let suffix: String = cells[0]
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        // The preedit prefix includes the typed space so the IME box is
        // anchored at the caret; the normal active spans stay content-only so
        // the table alignment does not shift while the user types.
        assert_eq!(format!("{prefix}{suffix}"), "a ");
        let spans: String = cells[0]
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(spans, "a");
    }

    #[test]
    fn table_cell_caret_measure_uses_raw_marker_spans() {
        let source = "| Left | Center |
| :--- | :---: |
| **a** b | c |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(2);
        let b = source.find("**a** b").unwrap() + "**a** ".len();
        let measure = table_cell_caret_measure(row, b + 1).expect("caret measure");
        let prefix: String = measure
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(prefix, "**a** b");
        assert!(
            measure
                .prefix_spans
                .iter()
                .any(|span| span.marker && span.text.as_str() == "**")
        );
        assert!(
            measure
                .prefix_spans
                .iter()
                .any(|span| span.bold && span.text.as_str() == "a"),
            "the measurement must include the bold run that shifts the painted text"
        );
        assert_eq!(
            measure.prefix_start,
            row.table_cell_x(0).unwrap() + wysiwyg::TABLE_CELL_PADDING_X
        );
        assert_eq!(measure.alignment, 0);
        let cell_text: String = measure
            .cell_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(cell_text, "**a** b");
        assert!(measure.cell_width > 0.0);

        let c = source.rfind('c').unwrap();
        let center = table_cell_caret_measure(row, c + 1).expect("center cell measure");
        assert_eq!(center.alignment, 1);
        assert!(
            center.prefix_start > measure.prefix_start,
            "the second cell starts after the first"
        );
    }

    #[test]
    fn table_cell_caret_measure_keeps_a_typed_trailing_space() {
        let source = "| a  | b |
| - | - |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let a = source.find('a').unwrap();
        let measure = table_cell_caret_measure(row, a + 2).expect("caret measure");
        let prefix: String = measure
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(prefix, "a ");
        assert_eq!(measure.alignment, 0);
    }

    #[test]
    fn table_delete_actions_follow_the_caret_row_and_column_count() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let a = source.find('a').unwrap();
        let one = source.find('1').unwrap();
        let delimiter = source.find("| - |").unwrap();
        assert_eq!(table_delete_actions_at(&layout, a), (false, true));
        assert_eq!(table_delete_actions_at(&layout, one), (true, true));
        assert_eq!(table_delete_actions_at(&layout, delimiter), (false, false));
        assert_eq!(
            table_delete_actions_at(&layout, source.len()),
            (false, false)
        );

        let single = "| a |
| - |
| 1 |
";
        let single_layout = WysiwygLayout::build(single, &markdown::parse(single));
        let single_one = single.find('1').unwrap();
        assert_eq!(
            table_delete_actions_at(&single_layout, single_one),
            (true, false),
            "the last column cannot be deleted"
        );
    }

    #[test]
    fn table_add_column_action_spans_the_table() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let centers: Vec<bool> = (0..4)
            .map(|index| {
                build_row(
                    &layout,
                    index,
                    0,
                    &(0..0),
                    0,
                    0,
                    None,
                    &mut ImageCache::default(),
                )
                .table_action_center
            })
            .collect();
        assert_eq!(centers, vec![false, false, false, true]);
        let anchor = build_row(
            &layout,
            3,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert!(anchor.table_action_y < 0.0);
        assert!((anchor.table_action_height - 91.0).abs() < 0.01);
        let header_row = build_row(
            &layout,
            0,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert_eq!(header_row.table_action_table, anchor.table_action_table);
        assert!((header_row.table_action_height - 91.0).abs() < 0.01);
        assert!(!header_row.table_action_center);

        // A header-only table anchors the action on the header row.
        let header_only = "| a | b |
| - | - |
";
        let header_layout = WysiwygLayout::build(header_only, &markdown::parse(header_only));
        let header = build_row(
            &header_layout,
            0,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        assert!(header.table_action_center);
        assert!((header.table_action_y - 0.0).abs() < 0.01);
        assert!((header.table_action_height - 31.0).abs() < 0.01);
        assert!(
            !build_row(
                &header_layout,
                1,
                0,
                &(0..0),
                0,
                0,
                None,
                &mut ImageCache::default()
            )
            .table_action_center
        );
    }

    #[test]
    fn table_grid_lookup_uses_the_live_source_line() {
        let source = "prefix

| a | b |
| - | - |
| 1 | 2 |
";
        let line_start = source.find("| a").unwrap();
        let grid = table_grid_for_line(source, line_start).expect("table grid");
        assert_eq!(grid.column_count, 2);
        assert_eq!(grid.row_for_line_start(line_start), Some(0));

        let shifted = "a longer prefix

| a | b |
| - | - |
| 1 | 2 |
";
        let line_start = shifted.find("| a").unwrap();
        let grid = table_grid_for_line(shifted, line_start).expect("shifted grid");
        assert_eq!(grid.row_for_line_start(line_start), Some(0));
    }

    #[test]
    fn named_keys_are_not_inserted_as_text() {
        assert!(is_text_input("a"));
        assert!(is_text_input("中"));
        assert!(is_text_input("😀"));
        assert!(is_text_input(" "));
        assert!(!is_text_input(""));
        assert!(!is_text_input("\u{10}"), "Shift");
        assert!(!is_text_input("\u{11}"), "Control");
        assert!(!is_text_input("\u{12}"), "Alt");
        assert!(!is_text_input("\u{14}"), "CapsLock");
        assert!(!is_text_input("\u{15}"), "ShiftR");
        assert!(!is_text_input("\u{F704}"), "F1");
        assert!(!is_text_input("\u{F735}"), "Menu");
    }

    #[test]
    fn plain_arrows_collapse_a_selection_to_its_edges() {
        let selection = 3..9;
        assert_eq!(collapse_selection(CaretMotion::Left, &selection), Some(3));
        assert_eq!(collapse_selection(CaretMotion::Right, &selection), Some(9));
        assert_eq!(collapse_selection(CaretMotion::Up, &selection), None);
        assert_eq!(collapse_selection(CaretMotion::Left, &(3..3)), None);
    }

    #[test]
    fn strike_segments_cover_only_the_styled_run() {
        let source = "~~done~~ and plain";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let segments = strike_segments_for_line(&row, 0, &[], None);
        assert_eq!(segments.len(), 1);
        assert!(segments[0].x2 > segments[0].x1);
        assert!(segments[0].x1 >= row.content_x);

        let visible = wysiwyg::visible_markers_for_caret(&row, 0);
        let active_segments = strike_segments_for_line(&row, 0, &visible, None);
        assert_eq!(active_segments.len(), 1);
        assert!(active_segments[0].x2 > active_segments[0].x1);
    }

    #[test]
    fn selection_reveals_markers_on_non_caret_rows_only_when_touched() {
        let source = "plain\n\n# 标题\n\n**粗体** 尾部\n\n未选 **保留**\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        let heading = source.find("标题").unwrap();
        let bold_text = source.find("粗体").unwrap();
        let selection = heading..bold_text + "粗体".len();

        let selected_heading = build_row(&layout, 2, 0, &selection, 0, 0, None, &mut cache);
        let visible: String = selected_heading
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "# 标题");

        let selected_bold = build_row(&layout, 4, 0, &selection, 0, 0, None, &mut cache);
        let visible: String = selected_bold
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "**粗体** 尾部");

        let untouched = build_row(&layout, 6, 0, &selection, 0, 0, None, &mut cache);
        let visible: String = untouched
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "未选 保留");

        let tail = source.find("尾部").unwrap();
        let plain_tail = build_row(
            &layout,
            4,
            0,
            &(tail..tail + "尾部".len()),
            0,
            0,
            None,
            &mut cache,
        );
        let visible: String = plain_tail
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(
            visible, "粗体 尾部",
            "a selection touching only plain text must not reveal untouched inline markers"
        );

        layout.set_read_only(true);
        let preview = build_row(&layout, 4, 0, &selection, 0, 0, None, &mut cache);
        let visible: String = preview
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(
            visible, "粗体 尾部",
            "read-only preview keeps markers hidden"
        );
    }

    #[test]
    fn selecting_a_standalone_image_row_shows_its_source_unless_read_only() {
        let source = "first\n\n![图](missing.png)\n\nlast\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        let start = source.find("first").unwrap();
        let end = source.find("last").unwrap();
        let selected = build_row(&layout, 2, 0, &(start..end), 0, 0, None, &mut cache);
        assert!(selected.image_source);
        assert!(!selected.show_image);
        assert!(!selected.show_image_placeholder);
        let visible: String = selected
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "![图](missing.png)");

        layout.set_read_only(true);
        let preview = build_row(&layout, 2, 0, &(start..end), 0, 0, None, &mut cache);
        assert!(!preview.image_source);
        assert!(preview.show_image_placeholder);
    }

    #[test]
    fn footnote_citations_render_as_superscript_chips_away_from_the_caret() {
        let source = "text[^a] and [^b]\n\n[^a]: note\n\n[^b]: other\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let spans = ui_spans_for_range(&row, 0..row.text.len(), &[]);
        let chips: Vec<_> = spans.iter().filter(|span| span.chip).collect();
        assert_eq!(chips.len(), 2);
        assert_eq!(chips[0].text.as_str(), "1");
        assert_eq!(chips[1].text.as_str(), "2");

        // The chip is narrower than the `[^a]` source it replaces.
        let footnote = row
            .spans
            .iter()
            .find(|span| span.footnote)
            .expect("footnote span");
        let chip = row.footnote_chip_width(footnote).expect("chip width");
        assert!(chip > 0.0 && chip < row.char_width * 4.0);

        // Only the citation under the caret reveals its source; the other
        // stays a superscript chip.
        let visible = wysiwyg::visible_markers_for_caret(&row, footnote.range.start);
        let spans = ui_spans_for_range(&row, 0..row.text.len(), &visible);
        assert!(
            spans
                .iter()
                .any(|span| !span.chip && span.text.as_str() == "[^a]")
        );
        assert_eq!(spans.iter().filter(|span| span.chip).count(), 1);
        assert_eq!(
            spans
                .iter()
                .find(|span| span.chip)
                .expect("second citation chip")
                .text
                .as_str(),
            "2"
        );
    }

    #[test]
    fn footnote_definition_prefix_uses_the_footnote_color() {
        let source = "ref[^a]\n\n[^a]: note\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));

        let definition = layout
            .rows
            .iter()
            .find(|row| row.footnote.is_some())
            .expect("definition row");
        let visible = wysiwyg::visible_markers_for_caret(&definition, 0);
        let spans = ui_spans_for_range(&definition, 0..definition.text.len(), &visible);
        let prefix = spans
            .iter()
            .find(|span| span.text.as_str().contains("[^a]:"))
            .expect("definition prefix");
        assert!(prefix.footnote);
        assert!(!prefix.chip);

        // A citation revealed by the caret uses the same footnote color.
        let body = &layout.row(0);
        let citation = body
            .spans
            .iter()
            .find(|span| span.footnote)
            .expect("citation span");
        let visible = wysiwyg::visible_markers_for_caret(body, citation.range.start);
        let spans = ui_spans_for_range(body, 0..body.text.len(), &visible);
        assert!(
            spans
                .iter()
                .any(|span| span.footnote && !span.chip && span.text.as_str().contains("[^a]"))
        );
    }

    #[test]
    fn footnote_definition_label_resolves_body_and_separator_rows() {
        let source = "[^a]: first\n    second\n    \n    third\n\n[^b]: other\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        assert_eq!(footnote_definition_label(&layout, 0), Some("a"));
        assert_eq!(footnote_definition_label(&layout, 1), Some("a"));
        // Blank separators are not clickable content; body rows still resolve
        // across them.
        assert_eq!(footnote_definition_label(&layout, 2), None);
        assert_eq!(footnote_definition_label(&layout, 3), Some("a"));
        assert_eq!(footnote_definition_label(&layout, 5), Some("b"));
        assert_eq!(footnote_definition_label(&layout, 6), None);
    }

    #[test]
    fn footnote_definition_target_resolves_content_to_first_citation() {
        let source = "ref[^a]\n\n[^a]: first\n    second\n\n[^b]: orphan\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let citation = source.find("[^a]").expect("citation");
        for needle in ["[^a]:", "first", "second"] {
            let offset = source.find(needle).expect(needle);
            assert_eq!(
                footnote_definition_target_at(&layout, offset),
                Some(citation),
                "definition content {needle:?} must jump to the first citation"
            );
        }
        // Plain text, blank separators and unreferenced definitions have no
        // jump target.
        assert_eq!(
            footnote_definition_target_at(&layout, source.find("ref").unwrap()),
            None
        );
        let separator = source.find("\n\n[^b]").unwrap() + 1;
        assert_eq!(footnote_definition_target_at(&layout, separator), None);
        assert_eq!(
            footnote_definition_target_at(&layout, source.find("orphan").unwrap()),
            None
        );
    }

    #[test]
    fn footnote_definition_rows_form_one_card_and_split_between_definitions() {
        let source = "[^a]: first\n    second\n\n[^b]: other\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();

        let first = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(first.footnote_body);
        assert!(first.footnote_first);
        assert!(!first.footnote_last);
        // The caret row reveals `[^label]:` and hides the number chip.
        assert!(first.bullet.is_empty());

        let inactive = build_row(&layout, 0, 0, &(0..0), 1, 0, None, &mut cache);
        assert!(!inactive.bullet.is_empty());

        let second = build_row(&layout, 1, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(second.footnote_body);
        assert!(!second.footnote_first);
        assert!(second.footnote_last);

        // A new definition starts a new card even though the previous row was
        // also part of a footnote body.
        let next = build_row(&layout, 3, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(next.footnote_body);
        assert!(next.footnote_first);
        assert!(next.footnote_last);
    }

    #[test]
    fn multi_paragraph_footnote_keeps_one_card_across_internal_blank_rows() {
        let source = "[^a]: first\n    \n    second\n\n[^b]: other\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        let first = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
        let separator = build_row(&layout, 1, 0, &(0..0), 0, 0, None, &mut cache);
        let second = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(first.footnote_first && !first.footnote_last);
        assert!(separator.footnote_body && !separator.footnote_first && !separator.footnote_last);
        assert!(!second.footnote_first && second.footnote_last);
    }

    #[test]
    fn footnote_badge_stays_inside_the_writing_column() {
        let source = "[^a]: note\n    more\n\nref[^a]\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        let inactive = build_row(&layout, 0, 0, &(0..0), 3, 0, None, &mut cache);
        assert_eq!(inactive.kind.as_str(), "footnote-definition");
        assert!(inactive.footnote_body);
        assert!(!inactive.bullet.is_empty());
        let badge_x = (inactive.indent - inactive.bullet_offset).max(2.0);
        assert!(
            (badge_x - layout.block_left()).abs() < 0.01,
            "badge x {badge_x} must start at the writing column edge {}",
            layout.block_left()
        );
        assert!(
            (inactive.indent - (badge_x + wysiwyg::FOOTNOTE_BADGE_WIDTH)).abs() < 0.01,
            "the body keeps its original tight position right of the badge"
        );
        assert!(
            (inactive.block_left - (layout.block_left() + wysiwyg::FOOTNOTE_INDENT)).abs() < 0.01,
            "the definition card moves with the badge and body"
        );
        assert!((inactive.prefix_start - inactive.indent).abs() < 0.01);

        let active = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(active.bullet.is_empty());
        assert!(
            (active.prefix_start - layout.block_left()).abs() < 0.01,
            "the revealed prefix starts on the plain-text column"
        );
        assert!(
            (active.block_left - layout.block_left()).abs() < 0.01,
            "the editing definition card returns to the normal block edge"
        );

        let body = build_row(&layout, 1, 0, &(0..0), 3, 0, None, &mut cache);
        assert!(body.footnote_body);
        assert!((body.indent - inactive.indent).abs() < 0.01);
        assert!((body.block_left - inactive.block_left).abs() < 0.01);
    }

    #[test]
    fn strike_offset_follows_the_measured_vertical_metrics() {
        let source = "~~done~~";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        // Default metrics: 0.93 em ascent and 0.70 em cap height center the
        // line 0.58 em below the text-flow top.
        let default_offset = strike_offset_for_row(&row);
        assert!((default_offset - row.font_size * 0.58).abs() < 0.01);

        // A fallback font with a taller ascent must move the line down with its
        // baseline; otherwise lowercase glyphs end up entirely below the line.
        let metrics = FontMetrics {
            ascent: 1.0,
            cap_height: 0.72,
            ..FontMetrics::default()
        };
        let tall = WysiwygLayout::build_with_font(source, &markdown::parse(source), 1.0, metrics);
        let tall_offset = strike_offset_for_row(&tall.row(0));
        assert!((tall_offset - tall.row(0).font_size * 0.64).abs() < 0.01);
        assert!(tall_offset > default_offset + 0.8);

        // Faces without a cap height use the x-height, and a missing x-height
        // falls back to the conventional 0.30 em strikeout offset.
        let x_only = WysiwygLayout::build_with_font(
            source,
            &markdown::parse(source),
            1.0,
            FontMetrics {
                ascent: 0.9,
                x_height: 0.5,
                cap_height: 0.0,
                ..FontMetrics::default()
            },
        );
        assert!((strike_offset_for_row(&x_only.row(0)) - 14.0 * 0.65).abs() < 0.01);

        let no_vertical = WysiwygLayout::build_with_font(
            source,
            &markdown::parse(source),
            1.0,
            FontMetrics {
                ascent: 0.9,
                x_height: 0.0,
                cap_height: 0.0,
                ..FontMetrics::default()
            },
        );
        assert!((strike_offset_for_row(&no_vertical.row(0)) - 14.0 * 0.60).abs() < 0.01);
    }

    #[test]
    fn link_segments_cover_only_openable_link_text() {
        let source = "before [link](https://example.com) after [bad](javascript:alert(1)) and local [a](notes/a.md)";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let segments = link_segments_for_line(&row, 0, &[], None);
        assert_eq!(segments.len(), 2, "external and local links only");
        assert!(segments.iter().all(|segment| segment.x2 > segment.x1));
        assert!(segments.iter().all(|segment| segment.x1 >= row.content_x));

        let visible = wysiwyg::visible_markers_for_caret(&row, source.find("link").unwrap());
        let active = link_segments_for_line(&row, 0, &visible, None);
        assert_eq!(active.len(), 2);
        assert!(
            active.iter().all(|segment| segment.x2 > segment.x1),
            "revealing markers must not underline them"
        );
    }

    #[test]
    fn link_segments_follow_wrapped_visual_lines() {
        let source = "[a long link label across lines](https://example.com/very/long/path)";
        let layout = WysiwygLayout::build_with_font_wrap(
            source,
            &markdown::parse(source),
            1.0,
            FontMetrics::default(),
            Some(120.0),
        );
        let row = layout.row(0);
        assert!(row.line_count() > 1);
        let mut segments = Vec::new();
        for line in 0..row.line_count() {
            segments.extend(link_segments_for_line(&row, line, &[], None));
        }
        assert!(
            segments.len() >= row.line_count(),
            "each wrapped line carrying link text needs its own segment"
        );
        assert!(segments.iter().all(|segment| segment.x2 > segment.x1));
    }

    #[test]
    fn link_offset_sits_below_the_baseline_inside_the_row() {
        let source = "[link](https://example.com)";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let y = text_top_for_row(&row) + link_offset_for_row(&row);
        assert!(y > row.font_size * row.metrics().ascent);
        assert!(y + 1.0 <= row.line_height + 0.01);
    }

    #[test]
    fn table_link_segments_cover_only_link_text() {
        let source =
            "| [a](https://example.com) | [bad](javascript:alert(1)) |\n| - | - |\n| 1 | 2 |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = build_row(
            &layout,
            0,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = row.table_cells.iter().collect();
        assert_eq!(cells[0].link_segments.iter().count(), 1);
        assert!(
            cells[0]
                .link_segments
                .iter()
                .all(|segment| segment.x2 > segment.x1)
        );
        assert_eq!(cells[1].link_segments.iter().count(), 0);
        let y = text_top_for_row(&layout.row(0)) + link_offset_for_row(&layout.row(0));
        assert!(y + 1.0 <= layout.row(0).line_height + 0.01);
    }

    #[test]
    fn quote_bars_follow_depth_and_hide_when_the_prefix_is_visible() {
        let source = "> plain\n> > nested\n> > > deep\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let bars = |index: usize, caret: usize| {
            let row = layout.row(index);
            let visible = wysiwyg::visible_markers_for_caret(&row, caret);
            quote_bars_for_row(&row, &visible)
        };

        // Inactive rows keep the decorative bars.
        let inactive = |index: usize| quote_bars_for_row(&layout.row(index), &[]);
        assert_eq!(inactive(0).len(), 1);
        assert_eq!(inactive(1).len(), 2);
        assert_eq!(inactive(2).len(), 3);

        // The caret row always shows its literal `>` chain, so the bar is
        // hidden even when the caret sits in the quote content.
        let content = layout.row(1).text.find('n').unwrap();
        assert!(bars(0, layout.row(0).text.len()).is_empty());
        assert!(bars(1, content).is_empty());
        assert!(bars(2, layout.row(2).text.find('d').unwrap()).is_empty());
        assert!(bars(1, 0).is_empty(), "revealed `>` must replace the bar");
    }

    #[test]
    fn row_model_marks_selection_on_non_first_rows() {
        let source = "one\ntwo three\nfour";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let row_start = layout.row(1).source_start();
        let row_end = layout.row(1).source_end();
        let caret_local = row_end - row_start;
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout, row_start + 2..row_end, (1, caret_local));

        let selected = model.row_data(1).expect("selected row");
        assert!(selected.sel_visible);
        assert!(selected.sel_x2 > selected.sel_x1);
        assert!(!model.row_data(0).expect("earlier row").sel_visible);
        assert!(!model.row_data(2).expect("later row").sel_visible);
    }

    #[test]
    fn wrapped_row_dto_text_is_bounded_to_the_visual_line() {
        let text = "word ".repeat(20_000);
        let source = format!("{text}\n");
        let doc = markdown::parse(&source);
        let layout = WysiwygLayout::build_with_font_wrap(
            &source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        );
        let row = layout.row(0);
        assert!(row.line_count() > 10);
        let mut cache = ImageCache::default();
        for line in [0usize, row.line_count() / 2, row.line_count() - 1] {
            let built = build_row(&layout, 0, line, &(0..0), 1, 0, None, &mut cache);
            let visual = row.visual_line(line);
            let expected = row
                .text
                .get(visual.start..visual.end)
                .expect("visual line slice");
            assert_eq!(
                built.text.as_str(),
                expected,
                "RichRow.text must carry only the requested visual line"
            );
            assert!(built.text.len() < row.text.len());
        }
    }

    #[test]
    fn visual_row_model_splits_wrapped_rows_and_keeps_markers_per_line() {
        let source = "- one two three four five six seven eight nine ten eleven twelve
";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        ));
        let line_count = layout.row(0).line_count();
        assert!(line_count > 1);
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 5));
        assert_eq!(model.row_count(), layout.visual_line_count());

        let first = model.row_data(0).expect("first visual line");
        let second = model.row_data(1).expect("second visual line");
        assert_eq!(first.height, layout.row(0).line_height);
        assert_eq!(second.height, layout.row(0).line_height);
        // The caret is on this list row, so the literal prefix is inline and
        // the decorative bullet is hidden; the continuation never has a
        // prefix/bullet.
        assert!(
            first.bullet.is_empty(),
            "active row shows the literal prefix"
        );
        assert!(second.bullet.is_empty(), "continuation has no bullet");
        assert!(first.spans.iter().any(|span| span.marker));
        assert!(!second.spans.iter().next().is_none());
        // Continuation rows start after the revealed prefix so their text
        // lines up with the first visual line's text, not under the marker.
        let row = layout.row(0);
        let visible = wysiwyg::visible_markers_for_caret(&row, 5);
        let text_start = row
            .spans
            .iter()
            .find(|span| !span.marker)
            .expect("list text")
            .range
            .start;
        let first_text_x = row.x_at_local_in_line_visible(text_start, 0, &visible);
        assert!(second.prefix_start > first.prefix_start);
        assert!((second.prefix_start - first_text_x).abs() < 0.01);
        assert_eq!(model.row_data(model.row_count()), None);

        // The caret line owns the IME prefix/suffix split; other visual lines
        // of the same source row do not.
        let caret_local = layout.row(0).visual_line(1).start + 2;
        model.update(0..0, (0, caret_local), &[]);
        let first = model.row_data(0).expect("first visual line");
        let second = model.row_data(1).expect("second visual line");
        assert!(first.prefix_spans.iter().next().is_none());
        assert!(!second.prefix_spans.iter().next().is_none());
        // The caret is on a continuation, but the whole item stays active:
        // the prefix remains inline and every visual line keeps its active
        // indentation.
        assert_eq!(first.prefix_start, layout.block_left());
        assert!((second.prefix_start - first_text_x).abs() < 0.01);
    }

    #[test]
    fn clicking_any_wrapped_list_line_indents_the_whole_item() {
        let source = "- one two three four five six seven eight nine ten
plain
";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        ));
        let list = &layout.row(0);
        assert!(list.line_count() > 1);
        let content_x = list.content_x;
        let line1_start = list.visual_line(1).start;
        let text_start = list
            .spans
            .iter()
            .find(|span| !span.marker)
            .expect("list text")
            .range
            .start;
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);

        // Start on the paragraph: both list lines are inactive and share the
        // rich indent.
        model.reset(layout.clone(), 0..0, (1, 0));
        assert_eq!(
            model.row_data(0).expect("first line").prefix_start,
            content_x
        );
        assert_eq!(
            model.row_data(1).expect("second line").prefix_start,
            content_x
        );

        // Clicking any continuation activates the same prefix layout as the
        // first line, so the item shifts as one block.
        model.update(0..0, (0, line1_start), &[]);
        let visible = wysiwyg::visible_markers_for_caret(list, line1_start);
        assert!(!visible.is_empty(), "continuation activates the prefix");
        let first_text_x = list.x_at_local_in_line_visible(text_start, 0, &visible);
        assert_eq!(
            model.row_data(0).expect("first line").prefix_start,
            layout.block_left()
        );
        assert!((model.row_data(1).expect("second line").prefix_start - first_text_x).abs() < 0.01);

        // Clicking the first line keeps the whole-item layout unchanged.
        model.update(0..0, (0, 0), &[]);
        assert_eq!(
            model.row_data(0).expect("first line").prefix_start,
            layout.block_left()
        );
        assert!((model.row_data(1).expect("second line").prefix_start - first_text_x).abs() < 0.01);

        // Leaving from a continuation must refresh every wrapped line so the
        // whole item reverts together instead of keeping a stale indent.
        let before = model.changed.get();
        model.update(0..0, (1, 0), &[]);
        assert!(
            model.changed.get() - before >= list.line_count(),
            "old active wrapped row must refresh all its visual lines: changed {} before {} lines {}",
            model.changed.get(),
            before,
            list.line_count()
        );
        assert_eq!(
            model.row_data(0).expect("first line").prefix_start,
            content_x
        );
        assert_eq!(
            model.row_data(1).expect("second line").prefix_start,
            content_x
        );
    }

    #[test]
    fn selection_marker_wrap_change_notifies_multiple_rows_without_reset() {
        let source = "one [alpha](https://example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) tail\n\nplain\n\ntwo [beta](https://example.com/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb) tail\n";
        let doc = markdown::parse(source);
        let layout = WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(220.0),
        );
        let alpha = source.find("alpha").unwrap();
        let beta_end = source.find("beta").unwrap() + "beta".len();
        let selection = alpha..beta_end;
        let old: Vec<(usize, usize)> = [0usize, 4usize]
            .into_iter()
            .map(|row| (row, layout.row(row).line_count()))
            .collect();
        assert!(
            old.iter().all(|&(_, lines)| lines == 1),
            "hidden link labels must fit on one line: {old:?}"
        );
        let layout = Rc::new(layout);
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        assert_eq!(model.resets.get(), 1);

        let mut next = layout;
        model.detach_layout();
        let affected = Rc::make_mut(&mut next).set_marker_focus(None, selection.clone());
        assert_eq!(
            affected.iter().map(|(row, _)| *row).collect::<Vec<_>>(),
            vec![0, 4],
            "both selected rows must rewrap: {affected:?}"
        );
        assert!(
            (0..3).any(|row| next.row(row).line_count() > 1),
            "revealed link sources must wrap"
        );
        let tail = TailPadding::default();
        model.notify_active_wrap_change(next.clone(), selection, (0, 0), &affected, tail);

        assert_eq!(
            model.resets.get(),
            1,
            "multi-row selection marker wraps must not reset the ListView model"
        );
        assert_eq!(model.row_count(), next.visual_line_count());
        for (source_row, first_visual) in [(0usize, 0usize), (4, next.row(4).visual_start())] {
            let visible: String = (0..next.row(source_row).line_count())
                .flat_map(|line| {
                    model
                        .row_data(first_visual + line)
                        .expect("selected row")
                        .spans
                        .iter()
                        .map(|span| span.text.to_string())
                        .collect::<Vec<_>>()
                })
                .collect();
            assert!(
                visible.contains("https://example.com/"),
                "source row {source_row} must expose its revealed link: {visible:?}"
            );
        }
    }

    #[test]
    fn active_wrap_change_notifies_rows_without_resetting_the_model() {
        let source = "[alpha](https://example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa)\n[beta](https://example.com/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb)\n";
        let doc = markdown::parse(source);
        let mut layout = WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        );
        let alpha = source.find("alpha").unwrap();
        let beta = source.find("beta").unwrap();
        assert!(layout.set_active_caret(0, alpha));
        let old: Vec<(usize, usize)> = (0..2)
            .map(|row| (row, layout.row(row).line_count()))
            .collect();
        assert!(
            old.iter().any(|&(_, lines)| lines > 1),
            "the active link must wrap to multiple visual lines"
        );
        let layout = Rc::new(layout);
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, alpha));
        assert_eq!(model.resets.get(), 1);

        let mut next = layout;
        model.detach_layout();
        assert!(Rc::make_mut(&mut next).set_active_caret(1, beta));
        let tail = TailPadding::default();
        model.notify_active_wrap_change(next.clone(), 0..0, (1, beta), &old, tail);

        assert_eq!(
            model.resets.get(),
            1,
            "an active-row wrap change must not reset the ListView model"
        );
        assert!(
            model.added.get() + model.removed.get() > 0,
            "changing the active link row count must notify structural rows"
        );
        assert_eq!(model.row_count(), next.visual_line_count());
        let active: String = model
            .row_data(next.row(1).visual_start())
            .expect("active link row")
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert!(
            active.contains("[beta]("),
            "the new active link row must expose its full source: {active:?}"
        );
        let inactive: String = model
            .row_data(0)
            .expect("inactive link row")
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert!(
            !inactive.contains("https://"),
            "the old active link row must collapse back to its visible label: {inactive:?}"
        );
    }

    #[test]
    fn caret_row_inline_prefix_spans_follow_the_active_line() {
        let source = "# 标题

- 列表项
";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));

        // The active heading keeps its marker inline at the row's content_x.
        let heading = model.row_data(0).expect("heading row");
        assert_eq!(heading.indent, layout.row(0).content_x);
        assert_eq!(heading.prefix_start, layout.row(0).content_x);
        assert!(
            heading
                .spans
                .iter()
                .any(|span| span.marker && span.text.as_str() == "# "),
            "the active heading exposes its source prefix inline"
        );

        let list_index = 2;
        let list = &layout.row(list_index);

        // Any caret position on the list row reveals the literal prefix; the
        // bullet is hidden and the prefix is part of the inline span flow.
        for caret in [0, list.text.len()] {
            model.update(0..0, (list_index, caret), &[]);
            let item = model.row_data(list_index).expect("active list row");
            assert_eq!(item.indent, list.content_x);
            assert_eq!(item.prefix_start, layout.block_left());
            assert!(
                (item.bullet_offset - wysiwyg::LIST_INDENT * list.font_scale).abs() < 0.01,
                "bullet offset must scale with the editor font"
            );
            assert_eq!(item.bullet.as_str(), "");
            assert!(
                item.spans
                    .iter()
                    .any(|span| span.marker && span.text.as_str() == "- "),
                "the active list row keeps its real prefix inline at caret {caret}"
            );
        }

        // Moving the caret to another row restores the decorative bullet and
        // hides the marker again.
        model.update(0..0, (0, 0), &[]);
        let inactive = model.row_data(list_index).expect("inactive list row");
        assert_eq!(inactive.prefix_start, list.content_x);
        assert!(inactive.bullet.as_str() == "•");
        assert!(!inactive.spans.iter().any(|span| span.marker));
    }

    #[test]
    fn active_link_row_reveals_the_whole_link_source_through_the_row_model() {
        for (source, needle) in [
            ("[**bold** text](https://example.com)\n", "bold"),
            ("[青子链接](./picture.jpg)\n", "青子"),
            ("[bad](javascript:alert(1))\n", "bad"),
        ] {
            let doc = markdown::parse(source);
            let layout = Rc::new(WysiwygLayout::build(source, &doc));
            let data = Rc::new(RefCell::new(RowModelData::default()));
            let model = WysiwygRowsModel::new(data);
            let caret = source.find(needle).unwrap();
            model.reset(layout, 0..0, (0, caret));
            let text: String = model
                .row_data(0)
                .expect("link row")
                .spans
                .iter()
                .map(|span| span.text.to_string())
                .collect();
            assert_eq!(text, source.trim_end(), "source row {source:?}");
        }
    }

    #[test]
    fn active_list_prefix_does_not_reveal_an_adjacent_emphasis_marker() {
        let source = "- *foo* bar";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let visible_text = |model: &WysiwygRowsModel| -> String {
            model
                .row_data(0)
                .expect("list row")
                .spans
                .iter()
                .map(|span| span.text.as_str().to_owned())
                .collect()
        };

        let plain = source.find("bar").unwrap();
        model.reset(layout.clone(), 0..0, (0, plain));
        assert_eq!(visible_text(&model), "- foo bar");

        let italic = source.find('f').unwrap();
        model.update(0..0, (0, italic), &[]);
        assert_eq!(visible_text(&model), "- *foo* bar");
    }

    #[test]
    fn italic_runs_keep_their_font_style_active_and_inactive() {
        let source = "*foo* bar
";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let italic_text = |model: &WysiwygRowsModel| -> String {
            model
                .row_data(0)
                .expect("italic row")
                .spans
                .iter()
                .filter(|span| span.italic)
                .map(|span| span.text.to_string())
                .collect()
        };

        // Inactive row: markers are hidden, the run keeps `font-italic`.
        model.reset(layout.clone(), 0..0, (0, source.find('b').unwrap()));
        assert_eq!(italic_text(&model), "foo");

        // Active row near the left edge: markers are revealed, the styled run
        // itself must not lose italic.
        model.update(0..0, (0, source.find('f').unwrap()), &[]);
        assert_eq!(italic_text(&model), "foo");
        let visible: String = model
            .row_data(0)
            .expect("active row")
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "*foo* bar");
    }

    #[test]
    fn local_edit_notifies_rows_without_resetting_the_model() {
        let source = "alpha\nbeta\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        assert_eq!(model.resets.get(), 1);

        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(2..2, "X")
            .expect("local insert");
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 3..3, (0, 3));

        assert_eq!(model.resets.get(), 1, "local edit must not reset");
        assert_eq!(model.added.get(), 0);
        assert_eq!(model.removed.get(), 0);
        assert!(model.changed.get() > 0);
        assert!(model.row_data(0).expect("row").text.contains("alXpha"));

        let source = "one two three four five six seven eight nine ten\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        assert_eq!(model.resets.get(), 1);
        let before = model.row_count();
        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(9..9, "more words here")
            .expect("wrapped local insert");
        assert!(edit.new_visual_count > edit.old_visual_count);
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 9..9, (0, 9));
        assert_eq!(model.resets.get(), 1);
        assert!(model.added.get() > 0);
        assert_eq!(model.row_count(), before + model.added.get());
    }

    #[test]
    fn block_reparse_edit_notifies_without_resetting_the_model() {
        let source = "alpha\n\nbeta\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        assert_eq!(model.resets.get(), 1);

        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(2..2, "*")
            .expect("block reparse edit");
        assert_eq!(
            (edit.old_visual_count, edit.new_visual_count),
            (1, 1),
            "a single-line marker insert keeps the row count"
        );
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 3..3, (0, 3));
        assert_eq!(model.resets.get(), 1, "block reparse must not reset");
        assert_eq!(model.added.get(), 0);
        assert_eq!(model.removed.get(), 0);
        assert!(model.changed.get() > 0);
        assert_eq!(model.row_data(0).expect("row").text, "al*pha");

        // A multi-row replacement inside one paragraph changes the visual row
        // count and notifies the removed rows without resetting the model.
        let source = "alpha\nbeta\n\ntail\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        let before = model.row_count();
        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(2..9, "X")
            .expect("multi-row paragraph edit");
        assert!(edit.old_visual_count > edit.new_visual_count);
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 3..3, (0, 3));
        assert_eq!(model.resets.get(), 1);
        assert!(model.removed.get() > 0);
        assert_eq!(model.row_count(), before - model.removed.get());
        assert_eq!(model.row_data(0).expect("row").text, "alXa");

        // Splitting one paragraph row inserts a visual row through the same
        // incremental notification path.
        let source = "alpha\n\nbeta\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        let before = model.row_count();
        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(2..2, "\n")
            .expect("paragraph row split");
        assert_eq!(
            (edit.old_visual_count, edit.new_visual_count),
            (1, 2),
            "the split paragraph publishes two rows"
        );
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 3..3, (1, 0));
        assert_eq!(model.resets.get(), 1);
        assert_eq!(model.added.get(), 1);
        assert_eq!(model.row_count(), before + 1);
        assert_eq!(model.row_data(0).expect("row").text, "al");
        assert_eq!(model.row_data(1).expect("row").text, "pha");
    }

    #[test]
    fn wrapped_enter_notifies_at_the_second_half_visual() {
        let source = "one two three four five six seven eight nine ten
";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        let before = model.row_count();

        model.detach_layout();
        let at = source.find("five").unwrap();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(
                at..at,
                "
",
            )
            .expect("wrapped Enter");
        let inserted = edit.inserted_visual.expect("inserted visual");
        let old_count = edit.old_visual_count;
        let new_count = edit.new_visual_count;
        assert_eq!(
            inserted.0,
            layout.row(1).visual_start(),
            "the second half starts after the first half's wrapped lines"
        );
        assert_eq!(inserted.1, layout.row(1).line_count());
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, at + 1..at + 1, (1, 0));

        assert_eq!(
            model.row_count(),
            before - old_count + new_count,
            "the split replaces the old visual range with both halves"
        );
        assert_eq!(model.resets.get(), 1);
    }

    #[test]
    fn table_local_edit_notifies_every_physical_row() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        let before = model.changed.get();

        model.detach_layout();
        let at = source.find('a').unwrap();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(at..at, "X")
            .expect("table cell insert");
        assert_eq!(
            edit.table_rows,
            Some(0..4),
            "the blank line after the table also owns add-row geometry"
        );
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, at + 1..at + 1, (2, 0));

        assert!(
            model.changed.get() >= before + 4,
            "the table rows and the add-row line must be refreshed"
        );
        assert_eq!(model.resets.get(), 1, "table edit must not reset the model");
    }

    #[test]
    fn viewport_top_splits_the_listview_scroll_position() {
        let average = 25.0;
        let (visual, within) = viewport_top_for(average * 40.0 + 3.0, average, None).expect("top");
        assert_eq!(visual, 40);
        assert!((within - 3.0).abs() < 0.01);

        // A viewport exactly on a row boundary has no within-row offset, and
        // the top of the model is a valid viewport position.
        assert_eq!(viewport_top_for(0.0, average, None), Some((0, 0.0)));
        assert_eq!(
            viewport_top_for(average * 2.0, average, None),
            Some((2, 0.0))
        );

        // Degenerate inputs never produce a row: a negative or non-finite
        // scroll position, a non-finite/zero average, or a negative report.
        assert!(viewport_top_for(-1.0, average, None).is_none());
        assert!(viewport_top_for(f32::NAN, average, None).is_none());
        assert!(viewport_top_for(10.0, 0.0, None).is_none());
        assert!(viewport_top_for(10.0, f32::NAN, None).is_none());
    }

    #[test]
    fn stale_first_row_report_does_not_move_the_viewport_top() {
        // The state that used to jump: a 10 MB document scrolled to the end,
        // where `editor-first-row` still named the first section because the
        // rows created by the `ListView` random seek were already on screen
        // and emitted no change event.
        let average = 20.0;
        let scroll = average * 60.0 + 4.0;
        let (visual, within) = viewport_top_for(scroll, average, Some((0, 0.0))).expect("top");
        assert_eq!(visual, 60, "the scroll position names the painted row");
        assert!((within - 4.0).abs() < 0.01);

        let average_top = average * visual as f32 + within;
        assert!(
            (average_top - scroll).abs() < 0.01,
            "a stale report must not change the restored top: {average_top} vs {scroll}"
        );
    }

    #[test]
    fn matching_first_row_report_refines_the_within_row_offset() {
        // The painted row carries the real within-row offset, which differs
        // from the average-space remainder when a tall row sits at the top.
        let average = 20.0;
        let (visual, within) =
            viewport_top_for(average * 60.0 + 3.0, average, Some((61, 18.0))).expect("top");
        assert_eq!(visual, 61);
        assert!((within - 18.0).abs() < 0.01);

        // Beyond the slack the report is stale again.
        let (visual, within) =
            viewport_top_for(average * 60.0, average, Some((0, 0.0))).expect("top");
        assert_eq!(visual, 60);
        assert!((within - 0.0).abs() < 0.01);
    }

    #[test]
    fn row_height_uses_the_count_the_listview_measured() {
        // 10 MB sample after a width rewrap: the model grew to 163_114 rows
        // while `content-height` still describes the 151_437 rows `ListView`
        // measured, so that count is the divisor that reproduces its cached
        // average.
        let content_height = 3_967_809.0;
        let rows_at_estimate = 151_437;
        let model_rows = 163_114;
        let layout_total = 3_700_000.0;
        let measured = average_row_height(
            content_height,
            rows_at_estimate,
            model_rows,
            layout_total,
            model_rows,
        );
        assert!((measured - 26.20).abs() < 0.01);

        // The `ListView` divides the same `content-height` by the same cached
        // count when it seeks, so its anchor target lands on the requested
        // row instead of thousands of rows earlier.
        let target = measured * 87_223.0;
        assert_eq!((target / measured).round() as usize, 87_223);
        let mixed = average_row_height(content_height, 0, model_rows, layout_total, model_rows);
        assert!((mixed - 24.33).abs() < 0.01);
        assert!(
            (target / mixed) as usize - 87_223 > 6_000,
            "dividing by the current model length lands ~6k rows early"
        );

        // Before the first estimate (or with no rows) nothing is divided by
        // zero, and an empty layout reports no average.
        let fallback = average_row_height(0.0, 0, 0, layout_total, model_rows);
        assert!((fallback - layout_total / model_rows as f32).abs() < 0.01);
        assert_eq!(
            average_row_height(content_height, 0, 0, layout_total, 0),
            0.0
        );
        // A missing (negative) report falls back to the current model length
        // instead of dividing by zero.
        let unset = average_row_height(content_height, -1, model_rows, layout_total, model_rows);
        assert!((unset - mixed).abs() < 0.01);
    }

    #[test]
    fn scroll_anchor_keeps_the_reported_first_visual_row_and_offset() {
        let source = "intro\n\n![pic](pic.png)\n\nbravo\n\ncharlie\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let image = layout
            .rows
            .iter()
            .position(|row| row.kind == RowKind::Image)
            .expect("image row");
        let visual = layout.visual_for_row(image + 2);
        let within = 6.0;

        let anchor = scroll_anchor_for_visual(&layout, visual, within).expect("anchor");
        assert_eq!(anchor.source, layout.row(image + 2).source_start());
        assert!((anchor.within - within).abs() < 0.01);

        // The reported row wins over the real cumulative top, which is much
        // lower because of the fixed-height image row above it.
        assert!(layout.visual_top(image + 2, 0) > 100.0);
    }

    #[test]
    fn reported_first_row_anchor_round_trips_in_listview_average_space() {
        let source = "intro\n\n![pic](pic.png)\n\nbravo\n\ncharlie\n\ndelta\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let target = layout.rows.len() - 1;
        let visual = layout.visual_for_row(target);
        let within = 4.0;
        let average = 20.0;
        let top = average * visual as f32 + within;

        let anchor = scroll_anchor_for_visual(&layout, visual, within).expect("anchor");
        let restored = scroll_target_for_anchor(&layout, anchor, average).expect("target");
        assert!(
            (restored - top).abs() < 0.01,
            "the reported row must round-trip through the ListView average space"
        );

        // Interpreting the same average-space top as a real-layout offset
        // resolves a different visual line, which is the scroll jump a rebuild
        // would show if the anchor mixed the two spaces (task toggles).
        let (row, line) = layout.visual_at_content_y(top).expect("real line");
        let real_visual = layout.row(row).visual_start() + line;
        assert_ne!(
            real_visual, visual,
            "content-y must not be mapped through the real row tops"
        );
    }

    #[test]
    fn source_anchor_maps_across_source_and_wysiwyg_layouts() {
        let source = "# Heading\n\nfirst body line\n\nsecond body line\n";
        let doc = markdown::parse(source);
        let rich = WysiwygLayout::build(source, &doc);
        let plain = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
        let row = 4;
        let within = 2.5;
        let visual = rich.visual_for_row(row);
        let anchor = scroll_anchor_for_visual(&rich, visual, within).expect("anchor");
        let rich_height = rich.total_height / rich.visual_line_count() as f32;
        let plain_height = plain.total_height / plain.visual_line_count() as f32;
        let top = rich_height * visual as f32 + within;

        assert_eq!(anchor.source, rich.row(row).source_start());
        let restored = scroll_target_for_anchor(&plain, anchor, plain_height).expect("target");
        assert!(
            (restored - (plain_height * plain.visual_for_row(row) as f32 + within)).abs() < 0.01
        );
        assert!(
            (restored - top).abs() > 1.0,
            "the rich heading row makes the same source line start at a different pixel"
        );
    }

    #[test]
    fn deleting_a_tall_image_line_keeps_the_top_source_line() {
        let source = "alpha\n\n![pic](pic.png)\n\nbravo\n\ncharlie\n";
        let old = WysiwygLayout::build(source, &markdown::parse(source));
        let image = old
            .rows
            .iter()
            .position(|row| row.kind == RowKind::Image)
            .expect("image row");
        let target_row = image + 2;
        let within = 5.0;
        let visual = old.visual_for_row(target_row);
        let anchor = scroll_anchor_for_visual(&old, visual, within).expect("anchor");
        assert_eq!(anchor.source, old.row(target_row).source_start());

        let edit = old.row(image).source_start()..old.row(image).source_end() + 1;
        let shifted = map_anchor_through_edit(anchor, &edit, 0);
        let new_source = source.replacen(&source[edit.clone()], "", 1);
        let new_layout = WysiwygLayout::build(&new_source, &markdown::parse(&new_source));
        let row_height = 20.0;

        // The source line at the new viewport top is still `bravo`, not the
        // later line a stale pixel offset would resolve to.
        assert!(new_source[shifted.source..].starts_with("bravo"));
        let target = scroll_target_for_anchor(&new_layout, shifted, row_height).expect("target");
        assert!(
            (target - (row_height * new_layout.visual_for_offset(shifted.source) as f32 + within))
                .abs()
                < 0.01
        );

        let (row, line) = new_layout
            .visual_at_content_y(old.visual_top(target_row, 0))
            .expect("stale pixel");
        assert_ne!(
            new_layout.row(row).source_start() + new_layout.row(row).visual_line(line).start,
            shifted.source,
            "keeping the old pixel would land on a later source line"
        );
    }

    #[test]
    fn anchor_edit_mapping_handles_insertions_and_containing_deletes() {
        let anchor = |source| ScrollAnchor {
            source,
            within: 7.0,
        };

        // Bytes inserted before the anchor move it by the inserted length.
        let mapped = map_anchor_through_edit(anchor(10), &(2..2), 3);
        assert_eq!((mapped.source, mapped.within), (13, 7.0));

        // Deleted bytes before the anchor pull it back.
        let mapped = map_anchor_through_edit(anchor(20), &(5..12), 1);
        assert_eq!((mapped.source, mapped.within), (14, 7.0));

        // An edit that covers the anchor line returns to the line's top so a
        // pixel offset into the deleted image row does not skip the next line.
        let mapped = map_anchor_through_edit(anchor(20), &(15..30), 0);
        assert_eq!((mapped.source, mapped.within), (15, 0.0));

        // The south edge of a deletion stays after the edit start.
        let mapped = map_anchor_through_edit(anchor(30), &(15..30), 0);
        assert_eq!((mapped.source, mapped.within), (15, 7.0));

        // An insertion exactly at the viewport top keeps showing the inserted
        // content instead of pushing the viewport past it.
        let mapped = map_anchor_through_edit(anchor(10), &(10..10), 3);
        assert_eq!((mapped.source, mapped.within), (10, 7.0));
    }

    // Minimal valid PNG fixtures. 1×1 and 4×2 differ in size; 4×2 and 7×3
    // have the same encoded length so the force path can be separated from a
    // metadata change.
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    const PNG_4X2: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x7f,
        0xa8, 0x7d, 0x63, 0x00, 0x00, 0x00, 0x12, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x19, 0x33, 0xa0, 0x0b, 0x00, 0x00, 0x0f, 0x21, 0x0f, 0xf1, 0x04,
        0x37, 0xc6, 0x9f, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    const PNG_7X3: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x03, 0x08, 0x06, 0x00, 0x00, 0x00, 0x5f,
        0xc3, 0x15, 0xc5, 0x00, 0x00, 0x00, 0x12, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x17, 0x66, 0x20, 0x5b, 0x12, 0x00, 0x1c, 0x9d, 0x29, 0xd7, 0x83,
        0xf0, 0xc4, 0x34, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn write_png(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create image directory");
        }
        std::fs::write(path, bytes).expect("write png fixture");
    }

    #[test]
    fn context_target_marks_standalone_image_rows() {
        let source = "text\n\n![diagram](missing.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let image_offset = source.find("![diagram]").unwrap();
        let target = context_target_for_layout(
            &layout,
            image_offset,
            layout.visual_for_offset(image_offset),
        )
        .expect("image context target");
        assert_eq!(
            target
                .image
                .as_ref()
                .map(|image| image.destination.as_str()),
            Some("missing.png")
        );
        let text_offset = source.find("text").unwrap();
        let text_target =
            context_target_for_layout(&layout, text_offset, layout.visual_for_offset(text_offset))
                .expect("text context target");
        assert!(text_target.image.is_none());
    }

    #[test]
    fn inline_images_render_in_the_text_flow_and_reveal_source_at_the_caret() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        write_png(&directory.path().join("tiny.png"), PNG_1X1);
        let source = "before ![alt](tiny.png) after\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(0);
        let image_span = row
            .spans
            .iter()
            .find(|span| span.image.is_some())
            .expect("inline image span");
        let image_range = image_span.range.clone();
        assert_eq!(&row.text[image_range.clone()], "![alt](tiny.png)");
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));

        let inactive = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
        let inlines: Vec<_> = inactive.inline_images.iter().collect();
        assert_eq!(inlines.len(), 1);
        let inline = &inlines[0];
        assert!(inline.show_image);
        assert!(inline.error.is_empty());
        assert_eq!(inline.alt.as_str(), "alt");
        assert!(inline.width > 0.0 && inline.height > 0.0);
        assert_eq!(inline.width, row.inline_image_width());
        assert_eq!(inline.height, row.inline_image_height());
        assert!(inline.x >= row.content_x);
        let slots: Vec<_> = inactive
            .spans
            .iter()
            .filter(|span| span.inline_image)
            .collect();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].text.as_str(), "");
        assert_eq!(slots[0].slot_width, inline.width);
        let painted: String = inactive
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(painted, "before  after");

        let active = build_row(
            &layout,
            0,
            0,
            &(0..0),
            0,
            image_range.start,
            None,
            &mut cache,
        );
        assert!(active.inline_images.iter().next().is_none());
        let active_text: String = active
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert!(active_text.contains("![alt](tiny.png)"));
    }

    #[test]
    fn inline_images_degrade_to_placeholders_for_missing_and_remote_targets() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        for destination in ["missing.png", "https://example.com/a.png"] {
            let source = format!("see ![alt]({destination}) here\n");
            let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
            let mut cache = ImageCache::default();
            cache.set_document_path(Some(&document));
            let row = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
            let inlines: Vec<_> = row.inline_images.iter().collect();
            assert_eq!(inlines.len(), 1, "{destination}");
            let inline = &inlines[0];
            assert!(!inline.show_image, "{destination}");
            assert!(!inline.error.is_empty(), "{destination}");
            assert_eq!(inline.alt.as_str(), "alt");
        }
    }

    #[test]
    fn context_target_marks_inline_image_spans() {
        let source = "text ![diagram](missing.png) tail\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let image_offset = source.find("![diagram]").unwrap() + 2;
        let target = context_target_for_layout(
            &layout,
            image_offset,
            layout.visual_for_offset(image_offset),
        )
        .expect("inline image context target");
        assert_eq!(
            target
                .image
                .as_ref()
                .map(|image| image.destination.as_str()),
            Some("missing.png")
        );
        let text_offset = source.find("text").unwrap();
        let text_target =
            context_target_for_layout(&layout, text_offset, layout.visual_for_offset(text_offset))
                .expect("text context target");
        assert!(text_target.image.is_none());
    }

    #[test]
    fn inline_image_refresh_notifies_and_reloads_the_affected_row() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        write_png(&directory.path().join("pic.png"), PNG_1X1);
        let source = "before ![pic](pic.png) after\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let info = layout
            .row(0)
            .spans
            .iter()
            .find_map(|span| span.image.as_ref().cloned())
            .expect("inline image info");
        let model = WysiwygRowsModel::new(Rc::new(RefCell::new(RowModelData::default())));
        model.set_document_path(Some(&document));
        model.reset(Rc::new(layout), 0..0, (0, 0));
        let first = model.row_data(0).expect("inline row");
        let first_inline: Vec<_> = first.inline_images.iter().collect();
        assert_eq!(first_inline.len(), 1);
        assert_eq!(first_inline[0].image.size().width, 1);

        write_png(&directory.path().join("pic.png"), PNG_4X2);
        let error = model.refresh_image(&info);
        assert!(error.is_none());
        assert!(model.changed.get() >= 1);
        let after = model.row_data(0).expect("refreshed inline row");
        let after_inline: Vec<_> = after.inline_images.iter().collect();
        assert_eq!(after_inline.len(), 1);
        assert_eq!(after_inline[0].image.size().width, 4);
        assert_eq!(after_inline[0].image.size().height, 2);
    }

    #[test]
    fn image_cache_revalidation_reloads_changed_images_and_keeps_unchanged_entries() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        write_png(&directory.path().join("pic.png"), PNG_1X1);
        let source = "# title\n\n![pic](pic.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));

        let first = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(first.show_image);
        assert_eq!(first.image.size().width, 1);
        assert_eq!(cache.revalidate(), Vec::<String>::new());
        assert!(cache.entries.contains_key("pic.png"));

        write_png(&directory.path().join("pic.png"), PNG_4X2);
        assert_eq!(cache.revalidate(), vec!["pic.png".to_owned()]);
        assert!(!cache.entries.contains_key("pic.png"));
        assert_eq!(cache.decoded_bytes, 0);

        let second = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(second.show_image);
        assert_eq!(second.image.size().width, 4);
        assert_eq!(second.image.size().height, 2);
    }

    #[test]
    fn image_cache_revalidation_recovers_missing_and_marks_deleted_images() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("assets/a.png");
        let source = "# title\n\n![photo](assets/a.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));

        let missing = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(missing.show_image_placeholder);
        assert_eq!(cache.revalidate(), Vec::<String>::new());

        write_png(&image, PNG_4X2);
        assert_eq!(cache.revalidate(), vec!["assets/a.png".to_owned()]);
        let loaded = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(loaded.show_image);
        assert_eq!(loaded.image.size().width, 4);

        std::fs::remove_file(&image).expect("remove image");
        assert_eq!(cache.revalidate(), vec!["assets/a.png".to_owned()]);
        let deleted = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(deleted.show_image_placeholder);
        assert!(!deleted.image_error.is_empty());
    }

    #[test]
    fn forced_image_refresh_reloads_without_a_metadata_change() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("a.png");
        write_png(&image, PNG_4X2);
        let source = "# title\n\n![alt](a.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let info = layout.row(2).image.as_ref().expect("image info").clone();
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));
        let first = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert_eq!(first.image.size().width, 4);

        // Same encoded length keeps the size stamp equal. Align the cached
        // stamp with the new metadata so automatic revalidation would keep the
        // old pixels; only the forced path reloads them.
        write_png(&image, PNG_7X3);
        let current =
            image_service::probe_local_image_with_raw(Some(document.as_path()), "a.png", None).disk;
        cache.entries.get_mut("a.png").expect("entry").disk = current;
        assert_eq!(cache.revalidate(), Vec::<String>::new());
        let (destinations, error) = cache.force_reload(&info);
        assert_eq!(destinations, vec!["a.png".to_owned()]);
        assert!(error.is_none());
        let fresh = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert_eq!(fresh.image.size().width, 7);
    }

    #[test]
    fn forced_image_refresh_invalidates_aliases_to_the_same_local_file() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("a.png");
        write_png(&image, PNG_1X1);
        let source = "![one](a.png)\n\n![two](./a.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let info = layout.row(0).image.as_ref().expect("image info").clone();
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));
        let first = build_row(&layout, 0, 0, &(0..0), 1, 0, None, &mut cache);
        let second = build_row(&layout, 2, 0, &(0..0), 1, 0, None, &mut cache);
        assert!(first.show_image && second.show_image);
        assert_eq!(cache.entries.len(), 2);

        write_png(&image, PNG_4X2);
        let (mut destinations, error) = cache.force_reload(&info);
        destinations.sort();
        assert_eq!(destinations, vec!["./a.png".to_owned(), "a.png".to_owned()]);
        assert!(error.is_none());
        assert!(cache.entries.contains_key("a.png"));
        assert!(!cache.entries.contains_key("./a.png"));

        let reloaded = build_row(&layout, 2, 0, &(0..0), 1, 0, None, &mut cache);
        assert_eq!(reloaded.image.size().width, 4);
    }

    #[test]
    fn model_revalidation_drops_changed_images_lazily_and_refresh_notifies_rows() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("a.png");
        write_png(&image, PNG_1X1);
        let source = "# title\n\n![pic](a.png)\n\nplain\n";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let info = layout.row(2).image.as_ref().expect("image info").clone();
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_document_path(Some(&document));
        model.reset(layout.clone(), 0..0, (0, 0));
        let first = model.row_data(2).expect("image row");
        assert!(first.show_image);
        assert_eq!(first.image.size().width, 1);

        write_png(&image, PNG_4X2);
        let removed = model.revalidate_images_for_document(Some(&document));
        assert_eq!(removed, vec!["a.png".to_owned()]);
        assert!(
            model.data.borrow().images.entries.is_empty(),
            "activation revalidation must not decode offscreen or stale rows"
        );
        let updated = model.row_data(2).expect("updated image row");
        assert_eq!(updated.image.size().width, 4);

        let before_changed = model.changed.get();
        write_png(&image, PNG_7X3);
        let error = model.refresh_image(&info);
        assert!(error.is_none());
        assert!(
            model.changed.get() > before_changed,
            "manual refresh must notify the affected image row"
        );
        {
            let data = model.data.borrow();
            assert_eq!(data.selection, 0..0);
            assert_eq!(data.caret, (0, 0));
        }
        let refreshed = model.row_data(2).expect("refreshed image row");
        assert_eq!(refreshed.image.size().width, 7);
    }

    #[test]
    fn image_cache_revalidation_retries_unknown_metadata_failures() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("assets/a.png");
        std::fs::create_dir_all(&image).expect("directory in place of image");
        let source = "# title\n\n![photo](assets/a.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));

        let failed = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(failed.show_image_placeholder);
        assert_eq!(
            cache.revalidate(),
            vec!["assets/a.png".to_owned()],
            "unknown metadata is dropped so the next activation retries it"
        );
        let retried = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(retried.show_image_placeholder);

        std::fs::remove_dir(&image).expect("remove placeholder directory");
        write_png(&image, PNG_4X2);
        assert_eq!(cache.revalidate(), vec!["assets/a.png".to_owned()]);
        let loaded = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(loaded.show_image);
        assert_eq!(loaded.image.size().width, 4);
    }

    #[test]
    fn read_only_preview_refreshes_image_rows() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("a.png");
        write_png(&image, PNG_1X1);
        let source = "# title\n\n![pic](a.png)\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        layout.set_read_only(true);
        let info = layout.row(2).image.as_ref().expect("image info").clone();
        let layout = Rc::new(layout);
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_document_path(Some(&document));
        model.reset(layout, 0..0, (2, 0));
        let before = model.row_data(2).expect("read-only image row");
        assert!(before.show_image);
        assert_eq!(before.image.size().width, 1);

        write_png(&image, PNG_4X2);
        assert!(model.refresh_image(&info).is_none());
        let after = model.row_data(2).expect("refreshed read-only image row");
        assert!(after.show_image);
        assert_eq!(after.image.size().width, 4);
        assert!(
            model
                .data
                .borrow()
                .layout
                .as_ref()
                .expect("layout")
                .is_read_only()
        );
    }

    #[test]
    fn image_refresh_leaves_document_state_and_history_unchanged() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let image = directory.path().join("a.png");
        write_png(&image, PNG_1X1);
        let source = "# title\n\n![pic](a.png)\n";
        let mut tabs = chainnote::app::tab_manager::TabManager::new();
        assert!(tabs.active_mut().replace_source_range(0..0, source, 0, 0));
        let shared = crate::ui_bridge::Shared::new(
            tabs,
            app_settings::Settings::default(),
            chainnote::app::folder_tree::FolderTree::default(),
            None,
        );
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let info = layout.row(2).image.as_ref().expect("image info").clone();
        shared
            .wysiwyg
            .borrow()
            .rows_model
            .set_document_path(Some(&document));
        shared
            .wysiwyg
            .borrow()
            .rows_model
            .reset(layout, 0..0, (0, 0));
        let first = shared
            .wysiwyg
            .borrow()
            .rows_model
            .row_data(2)
            .expect("image row");
        assert_eq!(first.image.size().width, 1);

        let before = {
            let tabs = shared.tabs.borrow();
            let controller = tabs.active();
            (
                controller.document().text().to_owned(),
                controller.document().revision(),
                controller.is_dirty(),
                controller.can_undo(),
                controller.can_redo(),
                controller.cursor(),
                controller.selection(),
            )
        };
        write_png(&image, PNG_4X2);
        let error = super::refresh_image_row(&shared, &info);
        assert!(error.is_none());
        let after = {
            let tabs = shared.tabs.borrow();
            let controller = tabs.active();
            (
                controller.document().text().to_owned(),
                controller.document().revision(),
                controller.is_dirty(),
                controller.can_undo(),
                controller.can_redo(),
                controller.cursor(),
                controller.selection(),
            )
        };
        assert_eq!(after, before);
        let refreshed = shared
            .wysiwyg
            .borrow()
            .rows_model
            .row_data(2)
            .expect("refreshed image row");
        assert_eq!(refreshed.image.size().width, 4);
    }

    #[test]
    fn plain_pointer_click_keeps_the_viewport_while_a_drag_scrolls() {
        assert_eq!(
            CaretSyncMode::for_pointer_release(false),
            CaretSyncMode::PointerClick,
            "a plain click must not scroll the caret back into view"
        );
        assert_eq!(
            CaretSyncMode::for_pointer_release(true),
            CaretSyncMode::Full,
            "a released drag keeps the existing final caret reveal"
        );
    }

    #[test]
    fn drag_movement_only_marks_the_selection_when_the_cursor_changes() {
        let mut tabs = chainnote::app::tab_manager::TabManager::new();
        assert!(
            tabs.active_mut()
                .replace_source_range(0..0, "**bold** text", 0, 0)
        );
        let shared = crate::ui_bridge::Shared::new(
            tabs,
            app_settings::Settings::default(),
            chainnote::app::folder_tree::FolderTree::default(),
            None,
        );
        update_drag_cursor(&shared, 0);
        assert!(!shared.wysiwyg.borrow().pointer_selection_moved);
        update_drag_cursor(&shared, 2);
        assert!(shared.wysiwyg.borrow().pointer_selection_moved);
        assert_eq!(shared.tabs.borrow().cursor(), 2);
    }

    #[test]
    fn image_cache_loads_relative_png_and_clears_on_document_switch() {
        // 1x1 transparent PNG encoded as bytes so the test needs no image
        // decoder dependency beyond Slint's built-in PNG support.
        const TINY_PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00,
            0x00, 0xb5, 0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78,
            0xda, 0x63, 0x64, 0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66,
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        std::fs::write(directory.path().join("tiny.png"), TINY_PNG).expect("write image");
        let source = "# 标题\n\n![架构图](tiny.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));
        let row = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(row.show_image);
        assert!(!row.show_image_placeholder);
        assert!(row.image_row);
        assert!(!row.readonly);
        assert!(!row.image_source);
        assert_eq!(row.image_alt.as_str(), "架构图");
        assert!(cache.entries.contains_key("tiny.png"));

        // Clicking the image row moves the caret there; the image is replaced
        // by its raw editable Markdown source, like other active Wysiwyg rows.
        let active = build_row(&layout, 2, 0, &(0..0), 2, 0, None, &mut cache);
        assert!(!active.show_image);
        assert!(!active.show_image_placeholder);
        assert!(active.image_row);
        assert!(!active.readonly);
        assert!(active.image_source);
        assert!(active.text.contains("![架构图](tiny.png)"));

        // A different document must not reuse the previous thumbnail.
        cache.set_document_path(Some(&directory.path().join("other.md")));
        assert!(cache.entries.is_empty());
        assert_eq!(cache.decoded_bytes, 0);
    }

    #[test]
    fn clearing_the_image_cache_reloads_a_previously_missing_destination() {
        const TINY_PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00,
            0x00, 0xb5, 0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78,
            0xda, 0x63, 0x64, 0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66,
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        let source = "# title\n\n![photo](assets/photo.png)\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));

        let missing = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(missing.show_image_placeholder);

        let assets = directory.path().join("assets");
        std::fs::create_dir_all(&assets).expect("assets");
        std::fs::write(assets.join("photo.png"), TINY_PNG).expect("write image");
        cache.clear();

        let loaded = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(loaded.show_image);
        assert!(!loaded.show_image_placeholder);
    }

    #[test]
    fn image_cache_loads_an_absolute_png_without_a_document_path() {
        const TINY_PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00,
            0x00, 0xb5, 0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78,
            0xda, 0x63, 0x64, 0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66,
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        let directory = tempfile::tempdir().expect("tempdir");
        let image = directory.path().join("absolute image.png");
        std::fs::write(&image, TINY_PNG).expect("write image");
        // Angle brackets keep the destination together even with spaces. The
        // cache has no document path, so this also proves absolute paths do not
        // depend on a saved Markdown file.
        let source = format!("# 标题\n\n![absolute](<{}>)\n", image.display());
        let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
        let mut cache = ImageCache::default();
        let row = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(row.show_image);
        assert!(!row.show_image_placeholder);
        assert!(row.image_row);
        assert_eq!(row.image_alt.as_str(), "absolute");
    }

    #[test]
    fn missing_and_remote_images_degrade_to_placeholders() {
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, b"").expect("write document");
        for destination in ["missing.png", "https://example.com/a.png"] {
            let source = format!("# 标题\n\n![alt]({destination})\n");
            let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
            let mut cache = ImageCache::default();
            cache.set_document_path(Some(&document));
            let row = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
            assert!(!row.show_image, "{destination}");
            assert!(row.show_image_placeholder, "{destination}");
            assert!(row.image_row, "{destination}");
            assert!(!row.image_error.is_empty(), "{destination}");
        }
    }

    #[test]
    fn table_scroll_reveals_only_off_screen_carets() {
        // Fitting tables never pan.
        assert_eq!(table_scroll_after_caret(40.0, 300.0, 600.0, 500.0), 0.0);
        // A caret past the right edge pans just enough to keep the margin.
        let right = table_scroll_after_caret(0.0, 500.0, 300.0, 1000.0);
        assert!((right - 212.0).abs() < 0.01, "{right}");
        // A caret before the left edge pans back.
        let left = table_scroll_after_caret(600.0, 100.0, 300.0, 1000.0);
        assert!((left - 88.0).abs() < 0.01, "{left}");
        // A visible caret keeps the user's current scroll position.
        assert_eq!(table_scroll_after_caret(200.0, 300.0, 300.0, 1000.0), 200.0);
        // Stale offsets are clamped to the current scroll limit.
        let clamped = table_scroll_after_caret(900.0, 720.0, 300.0, 1000.0);
        assert!((clamped - 700.0).abs() < 0.01, "{clamped}");
    }

    #[test]
    fn ime_composition_hides_the_text_it_replaces() {
        let source = "one\nsay hello world\n";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let row_start = layout.row(1).source_start();
        let hello = source.find("hello").unwrap();
        // The composition collapses the caret to the selection start.
        model.reset(layout.clone(), 0..0, (1, hello - row_start));
        model.set_ime_selection(Some(hello..hello + "hello".len()));

        let row = model.row_data(1).expect("composing row");
        let prefix: String = row
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        let suffix: String = row
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(prefix, "say ");
        assert_eq!(suffix, " world");
        // The hidden text is not rendered anywhere: the preedit box replaces it.
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, "say  world");

        // Ending the composition restores the normal row spans.
        model.set_ime_selection(None);
        let row = model.row_data(1).expect("restored row");
        let suffix: String = row
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(suffix, "hello world");
    }

    #[test]
    fn inline_preedit_marks_the_inserted_range_for_backgrounds() {
        let source = "hello world
";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        let text = "nihaozhongwen";
        layout
            .apply_local_edit(0..0, text)
            .expect("plain preedit insertion");
        assert_eq!(layout.row(0).text, format!("{text}hello world"));
        let mut cache = ImageCache::default();
        let row = build_row_with_preedit(
            &layout,
            0,
            0,
            &(0..0),
            0,
            text.len(),
            None,
            Some(&(0..text.len())),
            &mut cache,
        );
        assert!(row.preedit_visible);
        assert!(row.preedit_x2 > row.preedit_x1);
    }

    #[test]
    fn preedit_reversal_restores_wrap_boundaries() {
        use crate::ui_bridge::wysiwyg::wysiwyg::{FontMetrics, WysiwygLayout};
        let source = include_str!("../../fixtures/files/long-line.md");
        let doc = markdown::parse(source);
        let at = source.find('\n').unwrap();
        for width in [800.0, 900.0, 1000.0, 1100.0, 1200.0] {
            let mut layout = WysiwygLayout::build_with_font_wrap(
                source,
                &doc,
                16.0 / 14.0,
                FontMetrics::default(),
                Some(width),
            );
            layout.set_active_caret(0, at);
            let row = layout.row(0);
            let before: Vec<_> = (0..row.line_count())
                .map(|line| {
                    let v = row.visual_line(line);
                    (v.start, v.end)
                })
                .collect();
            layout
                .apply_local_edit(at..at, "nihaozhongwenshurufashurufahenchangdepinyin")
                .unwrap();
            layout
                .apply_local_edit(
                    at..at + "nihaozhongwenshurufashurufahenchangdepinyin".len(),
                    "",
                )
                .unwrap();
            let row = layout.row(0);
            let after: Vec<_> = (0..row.line_count())
                .map(|line| {
                    let v = row.visual_line(line);
                    (v.start, v.end)
                })
                .collect();
            assert_eq!(before, after, "width {width}");
        }
    }

    #[test]
    fn preedit_diff_handles_append_delete_and_candidate_replacement() {
        assert_eq!(preedit_diff("nihao", "nihaozh"), (5, 0));
        assert_eq!(preedit_diff("nihaozh", "nihao"), (5, 0));
        assert_eq!(preedit_diff("nihao", "nishi"), (2, 0));
        assert_eq!(preedit_diff("abXcd", "abYcd"), (2, 2));
        assert_eq!(preedit_diff("中文", "中文字"), (6, 0));
        assert_eq!(preedit_diff("nihao", "你好"), (0, 0));
    }

    #[test]
    fn inline_preedit_insertion_rewraps_and_reverses() {
        use crate::ui_bridge::wysiwyg::wysiwyg::FontMetrics;

        let source = "one two three four five six seven
next
";
        let doc = markdown::parse(source);
        let mut layout = WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        );
        let original_lines = layout.visual_line_count();
        let original_height = layout.total_height;
        let at = 4;
        let text = "longpinyin";
        let edit = layout
            .apply_local_edit(at..at, text)
            .expect("preedit insertion");
        assert!(edit.new_visual_count > edit.old_visual_count);
        assert!(layout.row(0).text.starts_with("one longpinyin"));
        let reverse = layout
            .apply_local_edit(at..at + text.len(), "")
            .expect("preedit removal");
        assert_eq!(reverse.new_visual_count, edit.old_visual_count);
        assert_eq!(layout.visual_line_count(), original_lines);
        assert!((layout.total_height - original_height).abs() < 0.01);
        assert_eq!(layout.row(0).text, "one two three four five six seven");
    }

    #[test]
    fn selection_preedit_replaces_and_restores_the_document_layout() {
        let source = "say hello world\nnext\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        let hello = source.find("hello").unwrap();
        let selection = hello..hello + "hello".len();
        assert!(layout.supports_preview_replacement(&selection));

        let preedit = "nihao";
        layout
            .apply_local_edit(selection.clone(), preedit)
            .expect("selection preview replacement");
        assert_eq!(layout.row(0).text, "say nihao world");
        assert_eq!(
            layout.row(1).source_start(),
            source.find("next").unwrap() - "hello".len() + preedit.len()
        );

        layout
            .apply_local_edit(hello..hello + preedit.len(), "hello")
            .expect("selection preview reversal");
        assert_eq!(layout.row(0).text, "say hello world");
        assert_eq!(layout.row(1).source_start(), source.find("next").unwrap());
    }

    #[test]
    fn reset_clears_a_pending_ime_replacement() {
        let source = "say hello world\n";
        let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.set_ime_selection(Some(4..9));
        model.reset(layout.clone(), 0..0, (0, 4));
        let row = model.row_data(0).expect("row");
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, "say hello world");
    }

    #[test]
    fn ime_composition_hides_the_selected_cell_text() {
        let source = "| a | b |\n| - | - |\n| say hello world | x |\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row_start = layout.row(2).source_start();
        let hello = source.find("hello").unwrap();
        let rich = build_row(
            &layout,
            2,
            0,
            &(0..0),
            2,
            hello - row_start,
            Some(&(hello..hello + "hello".len())),
            &mut ImageCache::default(),
        );
        let cells: Vec<_> = rich.table_cells.iter().collect();
        let prefix: String = cells[0]
            .prefix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        let suffix: String = cells[0]
            .suffix_spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert!(!prefix.contains("hello"), "{prefix:?}");
        assert!(!suffix.contains("hello"), "{suffix:?}");
        assert!(suffix.contains("world"), "{suffix:?}");
    }

    #[test]
    fn ime_commit_keeps_characters_shared_with_the_selection() {
        // The restored-selection path: committing over `间` must insert all of
        // `时间`, not only the `时` a minimal diff reports.
        assert_eq!(
            ime_selection_replacement("间", "时间", 0, &(0..3)).as_deref(),
            Some("时间")
        );
        assert_eq!(
            ime_selection_replacement("时间", "时时间", 0, &(3..6)).as_deref(),
            Some("时间")
        );
        // Document offsets are converted to line-local offsets first.
        assert_eq!(
            ime_selection_replacement("say 间 world", "say 时间 world", 100, &(104..107))
                .as_deref(),
            Some("时间")
        );
    }

    #[test]
    fn ime_commit_handles_the_collapsed_pending_composition() {
        // The platform commits before the empty-preedit update, so the native
        // input inserted at the collapsed caret and still has the old selected
        // text after the commit.
        assert_eq!(
            ime_selection_replacement("ab间cd", "ab时间间cd", 0, &(2..2)).as_deref(),
            Some("时间")
        );
        assert_eq!(
            ime_selection_replacement("间", "时间间", 0, &(0..0)).as_deref(),
            Some("时间")
        );
        // A selection preview also collapses the hidden caret. The committed
        // bytes stay in front of the original selected text, including when
        // the commit is shorter than the selection.
        assert_eq!(
            ime_commit_text("say hello world", "say nihaohello world", 4, 4).as_deref(),
            Some("nihao")
        );
        assert_eq!(
            ime_commit_text("say hello world", "say hehello world", 4, 4).as_deref(),
            Some("he")
        );
        // A cross-line selection reaching this line from the left starts at
        // its first byte.
        assert_eq!(
            ime_selection_replacement("inner", "新ner", 0, &(0..2)).as_deref(),
            Some("新")
        );
    }

    #[test]
    fn ime_commit_rejects_text_that_dropped_the_line_context() {
        // The fallback diff path takes over when the hidden text no longer
        // starts/ends with the line around the selection.
        assert_eq!(ime_selection_replacement("abc", "abd", 0, &(1..2)), None);
        assert_eq!(ime_selection_replacement("abc", "xabc", 0, &(1..2)), None);
    }

    #[test]
    fn inactive_empty_heading_renders_its_marker() {
        let source = "#\n\nbody\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        let row = build_row(&layout, 0, 0, &(0..0), 2, 0, None, &mut cache);
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(visible, "#", "an empty heading must not paint a blank row");
    }

    #[test]
    fn inactive_heading_hides_its_marker_after_text_is_added() {
        let source = "# 标题\n\nbody\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let mut cache = ImageCache::default();
        let row = build_row(&layout, 0, 0, &(0..0), 2, 0, None, &mut cache);
        let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
        assert_eq!(
            visible, "标题",
            "once the heading has content its marker must hide again"
        );
    }

    #[test]
    fn read_only_rows_hide_active_markers_and_keep_media_rendered() {
        let source = "# 标题 **粗体**\n\n![x](missing.png)\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        let heading = source.find('标').unwrap();
        layout.set_active_caret(0, heading);
        let mut cache = ImageCache::default();
        let active = build_row(&layout, 0, 0, &(0..0), 0, heading, None, &mut cache);
        assert!(
            active.spans.iter().any(|span| span.marker),
            "the editable active row reveals its Markdown markers"
        );

        layout.set_read_only(true);
        let preview = build_row(&layout, 0, 0, &(0..0), 0, heading, None, &mut cache);
        assert!(
            preview.spans.iter().all(|span| !span.marker),
            "read-only rows never reveal marker spans"
        );
        let visible: String = preview
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(visible, "标题 粗体");

        // Clicking the image row keeps the rendered placeholder instead of
        // switching the row back to its raw Markdown source.
        let image = build_row(&layout, 2, 0, &(0..0), 2, 0, None, &mut cache);
        assert!(image.image_row);
        assert!(!image.image_source);
        assert!(image.show_image_placeholder);
    }

    #[test]
    fn read_only_table_cells_render_inline_styles_without_raw_markers() {
        let source = "| **a** | b |\n| - | - |\n| 1 | 2 |\n";
        let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
        layout.set_active_caret(0, 3);
        layout.set_read_only(true);
        let row = build_row(
            &layout,
            0,
            0,
            &(0..0),
            0,
            3,
            None,
            &mut ImageCache::default(),
        );
        assert!(row.table);
        for cell in row.table_cells.iter() {
            assert!(!cell.active);
            assert!(
                cell.spans.iter().all(|span| !span.marker),
                "read-only table cells must not paint source markers"
            );
        }
        let first_cell = row.table_cells.row_data(0).expect("first cell");
        let first: String = first_cell
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(first, "a");
        assert!(first_cell.spans.iter().any(|span| span.bold));
    }

    #[test]
    fn caret_and_text_top_follow_the_measured_font_box() {
        // Cascadia/Maple-like defaults keep the historical 1.2 em caret; the
        // Source text top moves from 0 to the 0.025 em centering offset so it
        // shares the caret's top edge.
        let source = "text";
        let plain = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
        let row = &plain.row(0);
        let caret = caret_height_for_row(row);
        assert!((caret - row.font_size * 1.2).abs() < 1e-4);
        assert!(caret < row.line_height);
        assert!((text_top_for_row(row) * 2.0 + caret - row.line_height).abs() < 1e-4);

        let rich = WysiwygLayout::build(source, &markdown::parse(source));
        let rich_row = &rich.row(0);
        let rich_caret = caret_height_for_row(rich_row);
        assert!((rich_caret - rich_row.font_size * 1.2).abs() < 1e-4);
        assert!(
            (text_top_for_row(rich_row) * 2.0 + rich_caret - rich_row.line_height).abs() < 1e-4
        );

        // A Noto-Sans-CJK-like face (ascent 1.16, descent 0.288) grows the
        // caret to the real 1.448 em box and keeps the text top on the caret
        // top, in both modes.
        let metrics = FontMetrics {
            ascent: 1.16,
            descent: 0.288,
            ..FontMetrics::default()
        };
        let tall_source = WysiwygLayout::build_source(source, 1.0, metrics, None);
        let tall_row = &tall_source.row(0);
        let tall_caret = caret_height_for_row(tall_row);
        assert!((tall_caret - tall_row.font_size * 1.448).abs() < 1e-4);
        assert!((tall_row.line_height - tall_caret).abs() < 1e-4);
        assert!(text_top_for_row(tall_row).abs() < 1e-4);

        let tall_rich =
            WysiwygLayout::build_with_font(source, &markdown::parse(source), 1.0, metrics);
        let tall_rich_row = &tall_rich.row(0);
        let tall_rich_caret = caret_height_for_row(tall_rich_row);
        assert!((tall_rich_caret - tall_rich_row.font_size * 1.448).abs() < 1e-4);
        assert!(tall_rich_caret < tall_rich_row.line_height);
        assert!(
            (text_top_for_row(tall_rich_row) * 2.0 + tall_rich_caret - tall_rich_row.line_height)
                .abs()
                < 1e-4
        );
        assert!(text_top_for_row(tall_rich_row) > 0.0);
    }

    #[test]
    fn indent_guides_mark_leading_spaces_and_whitespace_only_lines() {
        // Four spaces on a paragraph continuation line stay visible ordinary
        // text; after a blank line four spaces would be an indented code block.
        let source = "one\n    text\n\n    \n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let paragraph = layout
            .rows
            .iter()
            .find(|row| row.text == "    text")
            .expect("indented paragraph continuation row");
        assert_eq!(paragraph.kind, RowKind::Paragraph);
        let guides = indent_guides_for_row(&paragraph, paragraph.content_x, 4, &[]);
        assert_eq!(guides.len(), 1);
        assert!(
            (guides[0] - (paragraph.content_x + 4.0 * paragraph.char_width())).abs() < 0.01,
            "four spaces produce one guide at the text edge: {guides:?}"
        );
        let two_space_guides = indent_guides_for_row(&paragraph, paragraph.content_x, 2, &[]);
        assert_eq!(two_space_guides.len(), 2);
        assert!(
            (two_space_guides[1] - (paragraph.content_x + 4.0 * paragraph.char_width())).abs()
                < 0.01
        );

        let blank = layout
            .rows
            .iter()
            .find(|row| row.text == "    ")
            .expect("whitespace-only blank row");
        assert_eq!(blank.kind, RowKind::Blank);
        let blank_guides = indent_guides_for_row(&blank, blank.content_x, 4, &[]);
        assert_eq!(blank_guides.len(), 1);
        assert!(
            (blank_guides[0] - (blank.content_x + 4.0 * blank.char_width())).abs() < 0.01,
            "Tab spaces on an empty line still show an indent guide"
        );
    }

    #[test]
    fn indent_guides_skip_hidden_list_continuation_prefix() {
        let source = "- 123\n    ABC\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = layout.row(1);
        assert_eq!(row.kind, RowKind::Paragraph);
        // Inactive rows hide the full four-space continuation indent so the
        // text aligns with the list item; no hidden space produces a guide.
        let four_space = indent_guides_for_row(&row, row.content_x, 4, &[]);
        assert!(
            four_space.is_empty(),
            "hidden continuation indent must not add a guide: {four_space:?}"
        );
        let two_space = indent_guides_for_row(&row, row.content_x, 2, &[]);
        assert!(
            two_space.is_empty(),
            "hidden continuation indent must not add a guide: {two_space:?}"
        );

        // The caret anywhere on the row reveals the continuation indent, so
        // its four visible spaces produce one guide at the text edge.
        let visible = wysiwyg::visible_markers_for_caret(&row, row.text.len());
        assert!(
            visible.iter().any(|range| range == &(0..4)),
            "caret row reveals the continuation indent: {visible:?}"
        );
        let active = indent_guides_for_row(&row, row.content_x, 4, &visible);
        assert_eq!(active.len(), 1);
        assert!(
            (active[0] - (row.content_x + 4.0 * row.char_width())).abs() < 0.01,
            "active row guide follows the revealed indent: {active:?}"
        );
    }
}

#[cfg(test)]
mod image_insert_tests {
    use super::*;
    use chainnote::app::folder_tree::FolderTree;
    use chainnote::app::settings::Settings;
    use chainnote::app::tab_manager::TabManager;
    use slint::ModelRc;

    fn setup_saved(text: &str, cursor: usize) -> (tempfile::TempDir, PathBuf, AppWindow, Shared) {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().expect("tempdir");
        let document = directory.path().join("note.md");
        std::fs::write(&document, text).expect("write document");
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&document).expect("open document");
        manager.active_mut().update_cursor(cursor, cursor);
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let ui = AppWindow::new().expect("app window");
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        rebuild(&ui, &shared);
        (directory, document, ui, shared)
    }

    #[test]
    fn inserting_image_file_copies_to_assets_and_is_one_undo() {
        let (directory, document, ui, shared) = setup_saved("", 0);
        let source = directory.path().join("photo.png");
        std::fs::write(&source, b"png").expect("write source");

        insert_image_files(&ui, &shared, std::slice::from_ref(&source), 0);

        assert_eq!(
            shared.tabs.borrow().document().text(),
            "![photo](assets/photo.png)"
        );
        let asset = document.parent().expect("parent").join("assets/photo.png");
        assert_eq!(std::fs::read(&asset).expect("read asset"), b"png");
        assert!(shared.tabs.borrow().active().is_dirty());

        undo(&ui, &shared);
        assert_eq!(shared.tabs.borrow().document().text(), "");
        assert!(
            asset.exists(),
            "undo only restores Markdown and keeps the copied asset"
        );
    }

    #[test]
    fn inserting_clipboard_bitmap_encodes_png_and_inserts_image_row() {
        let (directory, document, ui, shared) = setup_saved("", 0);
        let image = platform_clipboard::ClipboardImage {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 255],
        };

        insert_clipboard_bitmap(&ui, &shared, image);

        let text = shared.tabs.borrow().document().text().to_owned();
        let destination = text
            .strip_prefix("![")
            .and_then(|rest| rest.split_once("]("))
            .map(|(_, tail)| tail.strip_suffix(')').expect("closing paren"))
            .expect("image markdown");
        assert!(destination.starts_with("assets/image-"), "{destination}");
        assert!(destination.ends_with(".png"), "{destination}");
        let asset = document.parent().expect("parent").join(destination);
        let bytes = std::fs::read(&asset).expect("read encoded asset");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .expect("decode inserted PNG")
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (1, 1));
        assert_eq!(decoded.into_raw(), vec![255, 0, 0, 255]);
        let _ = directory;
    }

    #[test]
    fn inserting_image_file_into_a_table_cell_is_rejected_without_writing() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let cursor = source.find('1').expect("cell text");
        let (directory, document, ui, shared) = setup_saved(source, cursor);
        let source_image = directory.path().join("photo.png");
        std::fs::write(&source_image, b"png").expect("write source");

        insert_image_files(&ui, &shared, &[source_image], 0);

        assert_eq!(shared.tabs.borrow().document().text(), source);
        assert!(!document.parent().expect("parent").join("assets").exists());
        assert!(ui.get_error_visible());
    }
}

#[cfg(test)]
mod diagram_row_tests {
    use super::*;

    const DIAGRAM: &str =
        "```mermaid\nflowchart LR\n    A[开始] --> B{判断}\n    B --> C[结束]\n```\n";

    fn layout(source: &str) -> WysiwygLayout {
        WysiwygLayout::build(source, &markdown::parse(source))
    }

    fn row_text(row: &RichRow) -> String {
        row.spans.iter().map(|span| span.text.to_string()).collect()
    }

    #[test]
    fn inactive_mermaid_block_builds_a_diagram_card_and_zero_height_body_rows() {
        let source = DIAGRAM;
        let layout = layout(source);
        let mut cache = ImageCache::default();
        let card = build_row(&layout, 0, 0, &(0..0), 99, 0, None, &mut cache);
        assert!(card.diagram_card);
        assert!(!card.code_block);
        assert_eq!(row_text(&card), "");
        assert_eq!(card.height, layout.row(0).line_height);
        assert!(card.diagram_card_height > 40.0);
        assert!(!card.diagram_node_commands.is_empty());
        assert!(!card.diagram_edge_commands.is_empty());
        assert!(!card.diagram_edge_fill_commands.is_empty());
        assert!(card.diagram_labels.iter().count() >= 3);
        assert!(card.diagram_viewbox_width > 0.0);
        for index in 1..=3 {
            let hidden = build_row(&layout, index, 0, &(0..0), 99, 0, None, &mut cache);
            assert_eq!(hidden.height, 0.0, "row {index}");
            assert!(!hidden.diagram_card);
            assert_eq!(row_text(&hidden), "");
        }
    }

    #[test]
    fn caret_inside_mermaid_block_reveals_the_fenced_source_rows() {
        let source = DIAGRAM;
        let mut layout = layout(source);
        let inside = source.find("A[").unwrap();
        let position = layout.caret_position(inside).unwrap();
        layout.set_active_caret(position.row, position.local);
        let mut cache = ImageCache::default();
        let opening = build_row(
            &layout,
            0,
            0,
            &(inside..inside),
            position.row,
            position.local,
            None,
            &mut cache,
        );
        assert!(!opening.diagram_card);
        assert!(opening.code_block);
        assert_eq!(opening.height, layout.row(0).line_height);
        assert!(opening.height < 40.0);
        let body = build_row(
            &layout,
            1,
            0,
            &(inside..inside),
            position.row,
            position.local,
            None,
            &mut cache,
        );
        assert!(!body.diagram_card);
        assert!(body.height > 0.0);
        assert!(row_text(&body).contains("flowchart LR"));
    }

    #[test]
    fn non_flowchart_mermaid_diagrams_build_cards_with_labels() {
        let sources = [
            (
                "```mermaid\npie title 占比\n    \"A\" : 60\n    \"B\" : 40\n```\n",
                4usize,
            ),
            (
                "```mermaid\ngitGraph\n    commit\n    branch test\n    checkout test\n    commit\n    checkout main\n    merge test\n```\n",
                0,
            ),
        ];
        for (source, palette_fills) in sources {
            let layout = layout(source);
            let mut cache = ImageCache::default();
            let card = build_row(&layout, 0, 0, &(0..0), 99, 0, None, &mut cache);
            assert!(card.diagram_card, "must render card: {source:?}");
            assert_eq!(card.diagram_palette_fills.iter().count(), palette_fills);
            if palette_fills == 0 {
                assert!(!card.diagram_node_commands.is_empty());
            } else {
                assert!(card.diagram_node_commands.is_empty());
            }
            assert!(card.diagram_labels.iter().count() >= 2);
            let body = build_row(&layout, 1, 0, &(0..0), 99, 0, None, &mut cache);
            assert_eq!(body.height, 0.0);
        }
    }

    #[test]
    fn read_only_preview_keeps_the_diagram_card_rendered() {
        let source = DIAGRAM;
        let mut layout = layout(source);
        let inside = source.find("A[").unwrap();
        let position = layout.caret_position(inside).unwrap();
        layout.set_active_caret(position.row, position.local);
        layout.set_read_only(true);
        let mut cache = ImageCache::default();
        let card = build_row(
            &layout,
            0,
            0,
            &(inside..inside),
            position.row,
            position.local,
            None,
            &mut cache,
        );
        assert!(card.diagram_card);
        assert_eq!(row_text(&card), "");
        let body = build_row(
            &layout,
            1,
            0,
            &(inside..inside),
            position.row,
            position.local,
            None,
            &mut cache,
        );
        assert_eq!(body.height, 0.0);
    }

    #[test]
    fn invalid_mermaid_renders_as_an_ordinary_code_block() {
        for source in [
            "```mermaid\nxychart-beta\ntitle demo\n```\n",
            "```mermaid\nflowchart TD\nA -x-> B\n```\n",
        ] {
            let layout = layout(source);
            let mut cache = ImageCache::default();
            let opening = build_row(&layout, 0, 0, &(0..0), 99, 0, None, &mut cache);
            assert!(!opening.diagram_card, "must fall back: {source:?}");
            assert!(opening.code_block);
            assert!(opening.height > 0.0 && opening.height < 40.0);
            let body = build_row(&layout, 1, 0, &(0..0), 99, 0, None, &mut cache);
            assert!(body.height > 0.0);
            assert!(!row_text(&body).is_empty());
        }
    }
}
