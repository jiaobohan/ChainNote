//! Headless single-document editor controller.
//!
//! The controller owns the complete [`Document`] and the line window exposed to
//! Slint. It is deliberately free of Slint types so the state machine, offset
//! mapping and data-safety behaviour can be tested with `cargo test`.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::app::file_service::{self, FileError, SaveError};
use crate::app::folder_tree::folder_node_for_document;
use crate::app::i18n;
use crate::app::image_service;
use crate::app::link_service;
use crate::app::node_title;
use crate::app::platform::paths;
use crate::app::reference_sync;
use crate::core::analysis::{self as doc_analysis, DocumentAnalysis};
use crate::core::document::{Document, FileContent, LineCol, LineEnding};
use crate::core::editor_window::EditorWindow;
use crate::core::encoding::SourceEncoding;
use crate::core::history::{Edit, EditHistory, EditKind, HistorySelection};
use crate::core::markdown;
use crate::core::search::{self, SearchQuery, SearchSession, SearchStatus};
use crate::core::wysiwyg::{self, BlockStyle, InlineStyle};
use xxhash_rust::xxh3::Xxh3;

/// Default number of lines loaded into the native editor control (ADR-0001).
pub const DEFAULT_WINDOW_LINES: usize = 500;

/// Lines shared by adjacent windows so scroll/caret swaps keep context.
pub const DEFAULT_WINDOW_OVERLAP_LINES: usize = 20;

/// Error shown when a Wysiwyg edit touches a read-only placeholder block.
///
/// Tables and YAML front matter are edited in Source mode. Keeping one string
/// here stops the controller and the UI bridge from describing the same
/// rejection differently. Image, raw HTML, reference-definition and footnote
/// rows are editable Wysiwyg lines, so they are not part of this guard.
pub fn readonly_block_error() -> &'static str {
    i18n::tr("This block is read-only; switch to Source to edit front matter or tables.")
}

/// UI-facing status values derived from the document and cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorStatus {
    pub path_label: String,
    pub line: usize,
    pub column: usize,
    pub selection_chars: usize,
    pub char_count: usize,
    pub encoding: &'static str,
    pub line_ending: String,
    pub dirty: bool,
}

/// Per-document view mode (ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Rich text editing in one page (W1 default).
    #[default]
    Wysiwyg,
    /// Existing windowed Markdown source editor.
    Source,
}

/// Coarse file kind used to decide whether a path change updates an auto view
/// mode. Untitled is its own kind so saving a path-less document as `.txt`
/// still applies the non-Markdown default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DocumentKind {
    Untitled,
    Markdown,
    Other,
}

impl DocumentKind {
    fn of(path: Option<&Path>) -> Self {
        match path {
            None => Self::Untitled,
            Some(path) if node_title::is_markdown_path(path) => Self::Markdown,
            Some(_) => Self::Other,
        }
    }
}

/// Actual edit recorded by [`EditorController::replace_source_range_applied`].
///
/// Automatic ordered-list renumbering can expand the requested range, so the
/// Wysiwyg bridge uses this result instead of assuming its own range/replacement
/// was applied byte-for-byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedSourceEdit {
    pub range: Range<usize>,
    pub replacement: String,
}

/// An action that may need an unsaved-changes decision first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingAction {
    New,
    Open,
    /// Reload the saved active document from disk after handling unsaved edits.
    Reload,
    Close,
    Quit,
}

/// Result of asking whether an action may proceed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionDecision {
    Proceed,
    NeedsDecision,
}

/// User's answer to the unsaved-changes prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

/// Result of asking whether an external link may be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkDecision {
    /// The link passed the whitelist and is waiting for user confirmation.
    Confirm,
    /// The link protocol is not allowed; nothing was queued.
    Rejected,
}

/// Result of resolving an unsaved-changes prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedResolution {
    /// Saving succeeded (or changes were discarded); execute this action.
    Continue(PendingAction),
    /// The document has no path yet; ask for one, then call
    /// [`EditorController::take_pending_action`].
    NeedsSaveAs,
    /// Saving failed. The pending action and dirty state are kept.
    SaveFailed,
    /// The file changed on disk since it was loaded or last saved. The
    /// pending action and dirty state are kept so the UI can ask whether to
    /// overwrite, save as, or cancel.
    ExternalChange,
    /// The user cancelled; nothing changed.
    Cancelled,
}

/// A change made to the file on disk after the document was loaded or saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChange {
    /// The file exists but its stamp differs from the loaded version.
    Modified,
    /// The file no longer exists.
    Missing,
    /// Metadata could not be read (permission or transient I/O failure).
    Unavailable,
}

/// Result of reloading a document from disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// The document text or encoding metadata changed and was replaced.
    Reloaded,
    /// The file's stamp changed but the normalized content is identical.
    Unchanged,
}

/// Result of rechecking a saved document after an OS file event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalEventOutcome {
    /// The disk content matches the loaded baseline; metadata stamps were refreshed.
    Unchanged,
    /// A clean document was replaced by the current disk content.
    Reloaded,
    /// A dirty document differs from the disk baseline and needs a user decision.
    DirtyModified,
}

/// Metadata for a standalone image tab.
///
/// The encoded bytes stay on disk; the UI bridge resolves and decodes the path
/// when the tab becomes active. Keeping only the path here means the app layer
/// never holds `slint::Image` values or decoded pixel buffers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageDocument {
    pub path: PathBuf,
    pub bytes: u64,
}

/// Single-document editor state.
#[derive(Debug)]
pub struct EditorController {
    document: Document,
    /// `Some` turns this tab into a read-only image viewer. The text document
    /// is kept empty so cursor/search/history call sites stay valid.
    image: Option<ImageDocument>,
    window: EditorWindow,
    window_lines: usize,
    overlap_lines: usize,
    cursor: usize,
    anchor: usize,
    history: EditHistory,
    search: SearchSession,
    pending_link: Option<String>,
    error: Option<String>,
    pending: Option<PendingAction>,
    view_mode: ViewMode,
    /// True when the user picked the mode explicitly. Auto modes follow the
    /// file type when a path changes between Markdown and non-Markdown.
    view_mode_manual: bool,
    /// Settings-controlled default for non-Markdown text documents.
    source_for_non_markdown: bool,
    /// Per-tab read-only mode. The document, history and save path stay intact;
    /// every edit entry point rejects changes until the mode is turned off.
    read_only: bool,
    document_serial: u64,
    /// Read-only source ranges cached from the current Wysiwyg layout.
    /// `formatting/link` commands use this instead of rebuilding the layout
    /// just to reject table/image/HTML placeholder rows.
    wysiwyg_readonly_cache: Option<(u64, Vec<Range<usize>>)>,
    /// Disk version this document text is based on. `Unknown` for Untitled.
    disk_base: file_service::DiskVersion,
    /// Last disk version the user has acknowledged (reloaded or chose to keep
    /// local changes). Prevents the same external edit from prompting twice.
    disk_seen: file_service::DiskVersion,
    /// Fingerprint of the on-disk content baseline for `disk_base`. Used by
    /// event-driven checks to detect replacements that keep the same `mtime`
    /// and length. `None` when no decoded baseline is available yet.
    base_fingerprint: Option<u64>,
    /// An event-driven content check found external content differing from a
    /// dirty document's baseline. Kept until reload or overwrite so a later
    /// normal save still reports the external change even if the metadata
    /// stamp happens to be unchanged.
    external_event_conflict: bool,
}

impl Default for EditorController {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorController {
    pub fn new() -> Self {
        Self::with_window_lines(DEFAULT_WINDOW_LINES, DEFAULT_WINDOW_OVERLAP_LINES)
    }

    /// Create a controller with a custom window size (used by tests and tuning).
    pub fn with_window_lines(window_lines: usize, overlap_lines: usize) -> Self {
        let window_lines = window_lines.max(1);
        let overlap_lines = overlap_lines.min(window_lines.saturating_sub(1));
        let document = Document::untitled();
        let window = EditorWindow::at_line(&document, 1, window_lines);
        Self {
            document,
            image: None,
            window,
            window_lines,
            overlap_lines,
            cursor: 0,
            anchor: 0,
            history: EditHistory::new(),
            search: SearchSession::default(),
            pending_link: None,
            error: None,
            pending: None,
            view_mode: ViewMode::default(),
            view_mode_manual: false,
            source_for_non_markdown: true,
            read_only: false,
            document_serial: 0,
            wysiwyg_readonly_cache: None,
            disk_base: file_service::DiskVersion::Unknown,
            disk_seen: file_service::DiskVersion::Unknown,
            base_fingerprint: None,
            external_event_conflict: false,
        }
    }

    // -- document state -------------------------------------------------

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn path(&self) -> Option<&Path> {
        self.image
            .as_ref()
            .map(|image| image.path.as_path())
            .or_else(|| self.document.path())
    }

    /// The standalone image represented by this tab, if any.
    pub fn image(&self) -> Option<&ImageDocument> {
        self.image.as_ref()
    }

    pub fn is_image(&self) -> bool {
        self.image.is_some()
    }

    pub fn is_dirty(&self) -> bool {
        !self.is_image() && self.document.is_dirty()
    }

    /// Whether the on-disk file has changed since the document was loaded or
    /// last saved/acknowledged.
    ///
    /// This only reads metadata. Callers should reload a clean document or ask
    /// the user before touching a dirty one.
    pub fn check_external_change(&self) -> Option<ExternalChange> {
        let path = self.path()?;
        let current = file_service::disk_version(path);
        if current == self.disk_seen {
            return None;
        }
        match current {
            file_service::DiskVersion::Unknown => Some(ExternalChange::Unavailable),
            file_service::DiskVersion::Missing => Some(ExternalChange::Missing),
            file_service::DiskVersion::Present(_) => Some(ExternalChange::Modified),
        }
    }

    /// Acknowledge the current disk version without changing the local text.
    ///
    /// Used after the user chooses "keep local changes" or after a missing /
    /// unreadable file has been reported, so the same state does not prompt on
    /// every tab switch. A later save still detects `disk_base != disk_seen`
    /// and asks before overwriting the external version.
    pub fn keep_local_changes(&mut self) {
        self.disk_seen = self.path().map_or(
            file_service::DiskVersion::Unknown,
            file_service::disk_version,
        );
    }

    /// Recheck the saved document after an OS filesystem event.
    ///
    /// Unlike [`Self::check_external_change`], this reads the current file so a
    /// replacement that keeps the same `mtime` and length is still detected.
    /// Clean documents are reloaded in place; a dirty document is compared by
    /// content/metadata against its baseline and never modified here. Missing
    /// or unreadable files return the typed error and keep the buffer intact.
    pub fn recheck_external_event(&mut self) -> Result<ExternalEventOutcome, FileError> {
        if self.image.is_some() {
            return Ok(ExternalEventOutcome::Unchanged);
        }
        let Some(path) = self.document.path().map(Path::to_path_buf) else {
            return Ok(ExternalEventOutcome::Unchanged);
        };
        if self.is_dirty() {
            let (content, stamp) = file_service::read_with_stamp(&path)?;
            let current = file_service::DiskVersion::Present(stamp);
            let fingerprint = file_content_fingerprint(&content);
            if self.base_fingerprint == Some(fingerprint) {
                self.disk_base = current;
                self.disk_seen = current;
                self.external_event_conflict = false;
                return Ok(ExternalEventOutcome::Unchanged);
            }
            // A recovered draft may not have a baseline fingerprint; fall back
            // to the metadata comparison in that narrow case.
            if self.base_fingerprint.is_none() && current == self.disk_seen {
                return Ok(ExternalEventOutcome::Unchanged);
            }
            // The user already acknowledged this exact disk version via
            // `keep_local_changes`; do not prompt for the same version again.
            if self.disk_base != self.disk_seen && current == self.disk_seen {
                return Ok(ExternalEventOutcome::Unchanged);
            }
            self.external_event_conflict = true;
            return Ok(ExternalEventOutcome::DirtyModified);
        }
        match self.reload_from_disk()? {
            ReloadOutcome::Reloaded => Ok(ExternalEventOutcome::Reloaded),
            ReloadOutcome::Unchanged => Ok(ExternalEventOutcome::Unchanged),
        }
    }

    /// Replace the document with the current file contents.
    ///
    /// User read-only state, cursor and selection are preserved (offsets are
    /// clamped to the new text); undo/redo history and search state are reset
    /// because they refer to the old text. Encoding lock and forced Source
    /// mode are re-derived from the freshly decoded file: a non-UTF-8 file
    /// becomes locked Source, while a formerly locked file that is now valid
    /// UTF-8 returns to normal editable mode rules.
    pub fn reload_from_disk(&mut self) -> Result<ReloadOutcome, FileError> {
        if self.is_image() {
            let path = self.path().map(Path::to_path_buf).unwrap_or_default();
            let resolved = image_service::validate_image_path(&path)?;
            self.image = Some(ImageDocument {
                path: resolved.path.clone(),
                bytes: resolved.bytes,
            });
            self.disk_base = file_service::disk_version(&resolved.path);
            self.disk_seen = self.disk_base;
            self.base_fingerprint = None;
            self.external_event_conflict = false;
            self.error = None;
            return Ok(ReloadOutcome::Reloaded);
        }
        let Some(path) = self.document.path().map(Path::to_path_buf) else {
            return Ok(ReloadOutcome::Unchanged);
        };
        let (content, stamp) = file_service::read_with_stamp(&path)?;
        Ok(self.apply_auto_content(path, content, stamp))
    }

    fn apply_auto_content(
        &mut self,
        path: PathBuf,
        content: FileContent,
        stamp: file_service::FileStamp,
    ) -> ReloadOutcome {
        let fingerprint = file_content_fingerprint(&content);
        let same_text = content.text == self.document.text();
        let same_metadata = content.line_ending == self.document.line_ending()
            && content.has_bom == self.document.has_bom()
            && content.mixed_line_endings == self.document.mixed_line_endings()
            && content.encoding == self.document.source_encoding()
            && !self.document.is_display_encoding_manual()
            && content.decode_errors == self.document.decode_errors();
        self.disk_base = file_service::DiskVersion::Present(stamp);
        self.disk_seen = self.disk_base;
        self.base_fingerprint = Some(fingerprint);
        self.external_event_conflict = false;
        self.error = decode_warning(self.document.decode_errors());
        if same_text && same_metadata {
            return ReloadOutcome::Unchanged;
        }

        let was_encoding_locked = self.is_encoding_read_only();
        let cursor = self.cursor;
        let anchor = self.anchor;
        self.document = Document::from_file(path, content);
        let now_encoding_locked = self.is_encoding_read_only();
        if now_encoding_locked {
            self.view_mode = ViewMode::Source;
            self.view_mode_manual = false;
        } else if was_encoding_locked {
            self.view_mode_manual = false;
            self.view_mode = self.default_view_mode();
        }
        self.document_serial = self.document_serial.saturating_add(1);
        self.history.reset(&self.document);
        self.search.clear();
        self.pending_link = None;
        self.pending = None;
        self.error = decode_warning(self.document.decode_errors());
        self.wysiwyg_readonly_cache = None;
        self.cursor = cursor;
        self.anchor = anchor;
        self.clamp_cursors_to_document();
        let line = self
            .document
            .line_index()
            .line_col(self.document.text(), self.cursor)
            .map_or(1, |position| position.line);
        self.window = EditorWindow::around_line(&self.document, line, self.window_lines);
        ReloadOutcome::Reloaded
    }

    /// Restore the automatically detected source encoding for the currently
    /// displayed document. No-op unless a manual display override is active.
    pub fn reset_display_encoding(&mut self) -> Result<bool, FileError> {
        if self.image.is_some() || !self.document.is_display_encoding_manual() {
            return Ok(false);
        }
        let Some(path) = self.document.path().map(Path::to_path_buf) else {
            return Ok(false);
        };
        match file_service::read_with_stamp(&path) {
            Ok((content, stamp)) => {
                self.apply_auto_content(path, content, stamp);
                Ok(true)
            }
            Err(error) => {
                self.error = Some(file_error_message(&error));
                Err(error)
            }
        }
    }

    /// Decode the current non-UTF-8 document with an explicitly selected
    /// display encoding. Source bytes, read-only state and dirty state never
    /// change; failure keeps the previous display intact.
    pub fn select_display_encoding(&mut self, encoding: SourceEncoding) -> Result<bool, FileError> {
        if self.image.is_some() || !self.is_encoding_read_only() || !encoding.is_read_only() {
            return Ok(false);
        }
        if self.document.display_encoding() == encoding {
            return Ok(false);
        }
        let Some(path) = self.document.path().map(Path::to_path_buf) else {
            return Ok(false);
        };
        // Synchronize external changes first so the displayed bytes and the
        // detected encoding used for later reset both describe one snapshot.
        for _ in 0..2 {
            if self.check_external_change().is_some() {
                if let Err(error) = self.reload_from_disk() {
                    self.error = Some(file_error_message(&error));
                    return Err(error);
                }
                if !self.is_encoding_read_only() {
                    return Ok(false);
                }
                if self.document.display_encoding() == encoding {
                    return Ok(false);
                }
            }
            let (content, stamp) =
                match file_service::read_display_with_encoding_with_stamp(&path, encoding) {
                    Ok(value) => value,
                    Err(error) => {
                        self.error = Some(file_error_message(&error));
                        return Err(error);
                    }
                };
            if file_service::DiskVersion::Present(stamp) == self.disk_base {
                let source_encoding = self.document.source_encoding();
                self.apply_display_content(path, source_encoding, content, stamp);
                return Ok(true);
            }
        }
        self.error = Some(
            i18n::tr("The file changed while switching the display encoding; try again.")
                .to_owned(),
        );
        Ok(false)
    }

    fn apply_display_content(
        &mut self,
        path: PathBuf,
        source_encoding: SourceEncoding,
        content: FileContent,
        stamp: file_service::FileStamp,
    ) {
        let cursor = self.cursor;
        let anchor = self.anchor;
        self.document = Document::from_file_with_source_encoding(path, source_encoding, content);
        self.disk_base = file_service::DiskVersion::Present(stamp);
        self.disk_seen = self.disk_base;
        // The displayed text uses a manual display encoding, not the detected
        // source baseline. A later auto reload restores the baseline.
        self.base_fingerprint = None;
        self.external_event_conflict = false;
        if self.is_encoding_read_only() {
            self.view_mode = ViewMode::Source;
            self.view_mode_manual = false;
        }
        self.document_serial = self.document_serial.saturating_add(1);
        self.history.reset(&self.document);
        self.search.clear();
        self.pending_link = None;
        self.pending = None;
        self.error = decode_warning(self.document.decode_errors());
        self.wysiwyg_readonly_cache = None;
        self.cursor = cursor;
        self.anchor = anchor;
        self.clamp_cursors_to_document();
        let line = self
            .document
            .line_index()
            .line_col(self.document.text(), self.cursor)
            .map_or(1, |position| position.line);
        self.window = EditorWindow::around_line(&self.document, line, self.window_lines);
    }

    pub fn can_undo(&self) -> bool {
        !self.is_read_only() && self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        !self.is_read_only() && self.history.can_redo()
    }

    /// Whether the toolbar refresh action can reload this tab from disk.
    ///
    /// Only saved text documents are supported: standalone image tabs are
    /// read-only viewers and an untitled document has no source path.
    pub fn can_refresh_document(&self) -> bool {
        !self.is_image() && self.path().is_some()
    }

    pub fn has_bom(&self) -> bool {
        self.document.has_bom()
    }

    pub fn mixed_line_endings(&self) -> bool {
        self.document.mixed_line_endings()
    }

    pub fn line_count(&self) -> usize {
        self.document.line_index().line_count()
    }

    pub fn char_count(&self) -> usize {
        self.document.char_count()
    }

    /// Identity of the currently loaded document (new/open increments it).
    ///
    /// The UI uses this together with [`Document::revision`] to avoid
    /// recomputing the outline/word count on cursor-only changes.
    pub fn document_serial(&self) -> u64 {
        self.document_serial
    }

    /// Parse the document once for the M7 outline and word statistics.
    pub fn analysis(&self) -> DocumentAnalysis {
        doc_analysis::analyze_source(self.document.text())
    }

    pub fn title(&self) -> String {
        format!("{} — ChainNote", self.display_title())
    }

    /// Tab label without the dirty marker. The UI renders the dirty state as
    /// its own dot next to the title, matching the Obsidian-style tab strip.
    pub fn tab_title(&self) -> String {
        self.display_name()
    }

    /// Tab/window title without the application suffix, including the dirty
    /// marker.
    pub fn display_title(&self) -> String {
        let marker = if self.is_dirty() { "* " } else { "" };
        format!("{marker}{}", self.display_name())
    }

    pub fn status(&self) -> EditorStatus {
        if self.is_image() {
            return EditorStatus {
                path_label: self
                    .path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
                line: 1,
                column: 1,
                selection_chars: 0,
                char_count: 0,
                encoding: "—",
                line_ending: "—".to_owned(),
                dirty: false,
            };
        }
        let position = self.line_col();
        let line_ending = if self.document.mixed_line_endings() {
            if self.document.is_encoding_read_only() {
                "Mixed".to_owned()
            } else {
                "Mixed→LF".to_owned()
            }
        } else {
            self.document.line_ending().label().to_owned()
        };
        EditorStatus {
            path_label: self
                .document
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| i18n::tr("Untitled").to_owned()),
            line: position.line,
            column: position.column,
            selection_chars: self.selection_char_count(),
            char_count: self.char_count(),
            encoding: self.document.display_encoding().label(),
            line_ending,
            dirty: self.is_dirty(),
        }
    }

    /// Default file name proposed by the Save As dialog.
    pub fn save_default_name(&self) -> String {
        self.path()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Untitled.md".to_owned())
    }

    // -- view mode ------------------------------------------------------

    /// Current per-document view mode. Switching mode never edits the document.
    pub fn view_mode(&self) -> ViewMode {
        self.view_mode
    }

    /// Whether the user chose the current mode explicitly.
    ///
    /// Auto modes are derived from the file type and are re-derived when a
    /// Save As or rename switches between Markdown and non-Markdown.
    pub fn view_mode_is_manual(&self) -> bool {
        self.view_mode_manual
    }

    /// Whether the outline panel should list headings for this tab.
    ///
    /// The outline is a Markdown Wysiwyg navigation aid. Source mode and
    /// non-Markdown files keep the panel shell with an empty list; an
    /// untitled draft counts as Markdown until it is saved with another path.
    pub fn supports_outline(&self) -> bool {
        self.view_mode == ViewMode::Wysiwyg
            && !self.is_image()
            && self
                .document
                .path()
                .is_none_or(node_title::is_markdown_path)
    }

    /// Change the view mode and report whether it changed.
    ///
    /// Calling this is an explicit user choice, so the mode stops following
    /// the file type even when the requested mode equals the current one.
    pub fn set_view_mode(&mut self, mode: ViewMode) -> bool {
        if self.is_image() || self.is_encoding_read_only() {
            return false;
        }
        self.view_mode_manual = true;
        if self.view_mode == mode {
            return false;
        }
        self.view_mode = mode;
        true
    }

    /// Toggle between Wysiwyg and Source. Returns the new mode.
    pub fn toggle_view_mode(&mut self) -> ViewMode {
        if self.is_image() || self.is_encoding_read_only() {
            return self.view_mode;
        }
        self.view_mode = match self.view_mode {
            ViewMode::Wysiwyg => ViewMode::Source,
            ViewMode::Source => ViewMode::Wysiwyg,
        };
        self.view_mode_manual = true;
        self.view_mode
    }

    /// Restore the mode saved in a session or recovery snapshot.
    ///
    /// `manual` records whether the user had chosen the mode explicitly; auto
    /// modes keep following the file type after a restart.
    pub fn restore_view_mode(&mut self, mode: ViewMode, manual: bool) {
        if self.is_image() {
            self.view_mode = ViewMode::Wysiwyg;
            self.view_mode_manual = false;
            return;
        }
        if self.is_encoding_read_only() {
            self.view_mode = ViewMode::Source;
            self.view_mode_manual = false;
            return;
        }
        self.view_mode = mode;
        self.view_mode_manual = manual;
    }

    /// Update the file-type default used for future opens and auto mode path
    /// changes.
    ///
    /// The current tab keeps its mode: the setting is a default, not a
    /// retroactive switch.
    pub fn set_source_for_non_markdown(&mut self, enabled: bool) {
        self.source_for_non_markdown = enabled;
    }

    /// Current per-tab effective read-only mode.
    ///
    /// User read-only preview and the immutable encoding lock are combined
    /// here so every edit and save guard reads one predicate.
    pub fn is_read_only(&self) -> bool {
        self.read_only || self.is_encoding_read_only()
    }

    /// True when non-UTF-8 source bytes lock the document to read-only display.
    pub fn is_encoding_read_only(&self) -> bool {
        self.document.is_encoding_read_only()
    }

    /// Active display encoding (detected unless manually overridden).
    pub fn display_encoding(&self) -> SourceEncoding {
        self.document.display_encoding()
    }

    /// Whether the active display encoding differs from the detected source.
    pub fn is_display_encoding_manual(&self) -> bool {
        self.document.is_display_encoding_manual()
    }

    /// Whether this tab exposes the manual display-encoding selector.
    pub fn is_encoding_switchable(&self) -> bool {
        self.image.is_none() && self.is_encoding_read_only() && self.document.path().is_some()
    }

    /// Enable or disable user read-only preview mode. Returns `true` when it
    /// changed.
    ///
    /// Encoding read-only documents cannot be unlocked. Enabling read-only
    /// dismisses any pending link prompt but keeps the document, undo history,
    /// cursor and save point untouched. Disabling it restores editing and the
    /// existing history.
    pub fn set_read_only(&mut self, read_only: bool) -> bool {
        // Image tabs and non-UTF-8 documents are view-only; the user cannot
        // unlock them.
        if self.is_image() || self.is_encoding_read_only() {
            return false;
        }
        if self.read_only == read_only {
            return false;
        }
        self.read_only = read_only;
        if read_only {
            self.pending_link = None;
        }
        true
    }

    // -- window state ---------------------------------------------------

    pub fn window_text(&self) -> &str {
        self.window.text(&self.document)
    }

    pub fn window_start_line(&self) -> usize {
        self.window.start_line()
    }

    pub fn window_line_count(&self) -> usize {
        self.window.line_count()
    }

    pub fn window_last_line(&self) -> usize {
        self.window.last_line()
    }

    /// Upper bound before the bridge re-centres the window after a large edit.
    pub fn window_capacity(&self) -> usize {
        self.window_lines.saturating_add(self.overlap_lines)
    }

    /// Re-centre an oversized window around the cursor.
    ///
    /// A paste can grow the active window far beyond the configured size.
    /// Returns `true` when the window changed and the UI must reload its text.
    /// Selections are left untouched; the caller should collapse them first.
    pub fn rebalance_window(&mut self) -> bool {
        if self.window.line_count() <= self.window_capacity() || !self.selection().is_empty() {
            return false;
        }
        let line = self.line_col().line;
        self.window = EditorWindow::around_line(&self.document, line, self.window_lines);
        self.clamp_cursor_to_window();
        true
    }

    pub fn can_previous_window(&self) -> bool {
        self.window.start_line() > 1
    }

    pub fn can_next_window(&self) -> bool {
        self.window.last_line() < self.line_count()
    }

    /// Load a window containing `line`, preserving the global cursor.
    pub fn relocate_window_to_line(&mut self, line: usize) -> bool {
        self.set_window(EditorWindow::around_line(
            &self.document,
            line,
            self.window_lines,
        ))
    }

    /// Move the window forward by one overlap-adjusted page.
    pub fn next_window(&mut self) -> bool {
        if !self.can_next_window() {
            return false;
        }
        let advance = self
            .window
            .line_count()
            .saturating_sub(self.overlap_lines)
            .max(1);
        let start = self.window.start_line().saturating_add(advance);
        self.set_window(EditorWindow::at_line(
            &self.document,
            start,
            self.window_lines,
        ))
    }

    /// Move the window backward by one overlap-adjusted page.
    pub fn previous_window(&mut self) -> bool {
        if !self.can_previous_window() {
            return false;
        }
        let advance = self
            .window
            .line_count()
            .saturating_sub(self.overlap_lines)
            .max(1);
        let start = self.window.start_line().saturating_sub(advance).max(1);
        self.set_window(EditorWindow::at_line(
            &self.document,
            start,
            self.window_lines,
        ))
    }

    /// Scroll the window to a specific 1-based starting line.
    pub fn set_window_start_line(&mut self, start_line: usize) -> bool {
        self.set_window(EditorWindow::at_line(
            &self.document,
            start_line,
            self.window_lines,
        ))
    }

    fn set_window(&mut self, window: EditorWindow) -> bool {
        if window == self.window {
            return false;
        }
        self.window = window;
        self.clamp_cursor_to_window();
        true
    }

    pub fn window_global_start(&self) -> usize {
        self.window.byte_range(&self.document).start
    }

    pub fn window_global_end(&self) -> usize {
        self.window.byte_range(&self.document).end
    }

    /// Map a byte offset inside the editor control to the full document.
    pub fn window_local_to_global(&self, local: usize) -> usize {
        let range = self.window.byte_range(&self.document);
        let local = local.min(range.len());
        let offset = range.start.saturating_add(local).min(range.end);
        clamp_to_char_boundary(self.document.text(), offset)
    }

    /// Map a full-document offset into the editor control (clamped).
    pub fn global_to_window_local(&self, global: usize) -> usize {
        let range = self.window.byte_range(&self.document);
        let offset = global.clamp(range.start, range.end);
        clamp_to_char_boundary(self.document.text(), offset) - range.start
    }

    // -- editing --------------------------------------------------------

    /// Apply the editor control's window text back to the full document.
    ///
    /// Returns `false` when the window text is unchanged, so the Slint bridge
    /// can avoid redundant status updates and revision bumps. This variant is
    /// used by headless tests; the bridge uses
    /// [`Self::on_text_edited_with_cursor`] to record the real post-edit caret.
    pub fn on_text_edited(&mut self, window_text: String) -> bool {
        self.apply_window_edit(window_text, None)
    }

    /// Apply a window edit and map the control's post-edit caret back to the
    /// full document.
    pub fn on_text_edited_with_cursor(
        &mut self,
        window_text: String,
        local_cursor: usize,
        local_anchor: usize,
    ) -> bool {
        self.apply_window_edit(window_text, Some((local_cursor, local_anchor)))
    }

    fn apply_window_edit(
        &mut self,
        window_text: String,
        cursor_after: Option<(usize, usize)>,
    ) -> bool {
        // Slint may preserve CRLF from a clipboard paste; the document model
        // always stores LF, so normalize through the same algorithm used by
        // `file_service::read`.
        let (window_text, _, _) = file_service::normalize_newlines(&window_text);
        let Some(diff) = self.window.diff(&self.document, &window_text) else {
            return false;
        };
        let selection_before = HistorySelection {
            cursor: self.cursor,
            anchor: self.anchor,
        };
        let window_start = self.window_global_start();
        let selection_after = cursor_after.map_or_else(
            || map_selection_through_edit(selection_before, &diff.edit),
            |(cursor, anchor)| HistorySelection {
                cursor: window_start + clamp_local_offset(&window_text, cursor),
                anchor: window_start + clamp_local_offset(&window_text, anchor),
            },
        );
        let kind = classify_edit(&diff.edit, selection_before);
        let new_window = EditorWindow::from_parts(self.window.start_line(), diff.line_count);
        if !self.record_edit(diff.edit, selection_before, selection_after, kind) {
            return false;
        }
        self.window = new_window;
        true
    }

    /// Apply a WYSIWYG/editor-control edit covering the **full** document.
    ///
    /// The M5.5 prototype and W1 keep the source text in the editor control
    /// rather than in a 500-line window. The diff is still produced by the one
    /// [`EditorWindow`] implementation; the controller then moves the source
    /// window around the resulting caret so Source mode stays usable.
    pub fn on_full_text_edited_with_cursor(
        &mut self,
        text: String,
        cursor: usize,
        anchor: usize,
    ) -> bool {
        let (text, _, _) = file_service::normalize_newlines(&text);
        let line_count = self.document.line_index().line_count().max(1);
        let full = EditorWindow::at_line(&self.document, 1, line_count);
        let Some(diff) = full.diff(&self.document, &text) else {
            return false;
        };
        let selection_before = HistorySelection {
            cursor: self.cursor,
            anchor: self.anchor,
        };
        let selection_after = HistorySelection {
            cursor: clamp_local_offset(&text, cursor),
            anchor: clamp_local_offset(&text, anchor),
        };
        let kind = classify_edit(&diff.edit, selection_before);
        if !self.record_edit(diff.edit, selection_before, selection_after, kind) {
            return false;
        }
        self.window = self.window_around_cursor();
        true
    }

    /// Move the caret to a source offset without creating history or dirtying
    /// the document. Used by outline navigation.
    pub fn jump_to(&mut self, offset: usize) {
        self.update_cursor(offset, offset);
        self.reveal_selection();
    }

    /// Toggle a block-level Markdown style over the selected complete lines.
    ///
    /// The pure command returns one contiguous edit; rejecting read-only
    /// Wysiwyg placeholders and recording history happen here.
    pub fn toggle_block_style(&mut self, style: BlockStyle) -> bool {
        let source = self.document.text();
        let selection = self.selection();
        let Some(edit) = wysiwyg::toggle_block_style(source, selection, style) else {
            return false;
        };
        if !self.wysiwyg_range_editable(&edit.range) {
            return false;
        }
        self.replace_source_range(
            edit.range,
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        )
    }

    /// Toggle a task-list checkbox without moving the caret.
    ///
    /// The task marker is edited as one controller transaction, so undo/redo
    /// and the save point behave like any other Markdown edit.
    pub fn toggle_task_at(&mut self, offset: usize) -> bool {
        if self.view_mode != ViewMode::Wysiwyg {
            return false;
        }
        let source = self.document.text();
        let Some(edit) = wysiwyg::task_toggle(source, offset) else {
            return false;
        };
        if !self.wysiwyg_range_editable(&edit.range) {
            return false;
        }
        let cursor = self.cursor;
        let anchor = self.anchor;
        let changed = self.replace_source_range(edit.range, &edit.replacement, cursor, anchor);
        if changed {
            self.error = None;
        }
        changed
    }

    /// Indent or outdent selected lines (M7 Tab/Shift+Tab).
    pub fn indent_selection(&mut self, outdent: bool, indent_width: u8) -> bool {
        let source = self.document.text();
        let selection = self.selection();
        let Some(edit) = wysiwyg::indent_selection(source, selection, outdent, indent_width) else {
            return false;
        };
        if !self.wysiwyg_range_editable(&edit.range) {
            return false;
        }
        self.replace_source_range(
            edit.range,
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        )
    }

    /// Toggle an inline Markdown style around the current selection.
    ///
    /// Formatting is one controller edit, so a single undo restores the text
    /// and the selection from before the command.
    pub fn toggle_inline_style(&mut self, style: InlineStyle) -> bool {
        if !self.wysiwyg_selection_editable() {
            return false;
        }
        let source = self.document.text();
        let selection = self.selection();
        let Some(edit) = wysiwyg::toggle_inline_style(source, selection, style) else {
            return false;
        };
        self.replace_source_range(
            edit.range,
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        )
    }

    /// Insert or update a link in Markdown syntax as one undoable edit.
    ///
    /// External links use the same http/https/mailto whitelist as rendering;
    /// local links are limited to Markdown file paths and are normalized to a
    /// bare Markdown destination. Anchor-only links are normalized to the
    /// shared GitHub-style heading slug.
    pub fn apply_link(&mut self, text: &str, url: &str) -> bool {
        if !self.wysiwyg_selection_editable() {
            return false;
        }
        let url = url.trim();
        if url.is_empty() {
            return false;
        }
        let destination = match markdown::classify_link(url) {
            Some(target) if target.kind == markdown::LinkKind::External => {
                target.destination.to_string()
            }
            Some(target) if target.kind == markdown::LinkKind::Local => {
                match link_service::prepare_local_link_destination_at(
                    self.document.path(),
                    &target.destination,
                ) {
                    Ok(destination) => destination,
                    Err(_) => {
                        self.error = Some(
                            i18n::tr(
                                "Cannot insert link: only http, https, mailto, existing file or folder paths, and heading anchors are supported.",
                            )
                            .to_owned(),
                        );
                        return false;
                    }
                }
            }
            Some(target) if target.kind == markdown::LinkKind::Anchor => {
                let fragment = target.fragment.as_deref().unwrap_or_default();
                match link_service::prepare_anchor_destination(fragment) {
                    Ok(destination) => destination,
                    Err(_) => {
                        self.error = Some(
                            i18n::tr(
                                "Cannot insert link: only http, https, mailto, existing file or folder paths, and heading anchors are supported.",
                            )
                            .to_owned(),
                        );
                        return false;
                    }
                }
            }
            _ => {
                self.error = Some(
                    i18n::tr(
                        "Cannot insert link: only http, https, mailto, existing file or folder paths, and heading anchors are supported.",
                    )
                    .to_owned(),
                );
                return false;
            }
        };
        let source = self.document.text();
        let selection = self.selection();
        let Some(edit) = wysiwyg::link_edit(source, selection, text, &destination) else {
            self.error = Some(
                i18n::tr("Cannot insert link: select text or enter link text first.").to_owned(),
            );
            return false;
        };
        let changed = self.replace_source_range(
            edit.range,
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        );
        if changed {
            self.error = None;
        }
        changed
    }

    /// Apply one explicit source-range edit and record it in the shared history.
    ///
    /// This is the editing entry point for the custom rich-text prototype:
    /// formatting, deletion, paste and line joins all go through this method so
    /// a single undo restores the change.
    pub fn replace_source_range(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        cursor_after: usize,
        anchor_after: usize,
    ) -> bool {
        self.replace_source_range_applied(range, replacement, cursor_after, anchor_after)
            .is_some()
    }

    /// Like [`Self::replace_source_range`] but reports the exact edit recorded.
    ///
    /// In Wysiwyg mode an ordered-list edit may also renumber later sibling
    /// items. The combined edit is still one history transaction; returning its
    /// actual range/replacement lets the UI refresh the layout with the same
    /// bytes the controller stored.
    pub fn replace_source_range_applied(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        cursor_after: usize,
        anchor_after: usize,
    ) -> Option<AppliedSourceEdit> {
        if self.is_read_only() {
            return None;
        }
        let text = self.document.text();
        if range.start > range.end
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return None;
        }
        let removed = text[range.clone()].to_owned();
        let (inserted, _, _) = file_service::normalize_newlines(replacement);
        if removed == inserted {
            return None;
        }

        let renumber = if self.view_mode == ViewMode::Wysiwyg {
            wysiwyg::renumber_ordered_lists_after_edit(text, range.clone(), &inserted)
        } else {
            Vec::new()
        };
        let (applied_range, applied_inserted, cursor_after, anchor_after) = if renumber.is_empty() {
            (range, inserted, cursor_after, anchor_after)
        } else {
            let mut updated = String::with_capacity(text.len() + inserted.len() - removed.len());
            updated.push_str(&text[..range.start]);
            updated.push_str(&inserted);
            updated.push_str(&text[range.end..]);
            let number_edits: Vec<Edit> = renumber
                .into_iter()
                .map(|change| Edit {
                    removed: updated
                        .get(change.range.clone())
                        .unwrap_or_default()
                        .to_owned(),
                    range: change.range,
                    inserted: change.replacement,
                })
                .collect();
            let cursor_after = map_offset_through_number_edits(cursor_after, &number_edits);
            let anchor_after = map_offset_through_number_edits(anchor_after, &number_edits);
            let mut sorted = number_edits;
            sorted.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
            for change in sorted {
                updated.replace_range(change.range, &change.inserted);
            }
            let (start, old_end, new_end) = minimal_text_diff(text, &updated);
            if start == old_end && new_end == start {
                // Automatic renumbering can cancel the requested marker edit.
                return None;
            }
            let applied = updated.get(start..new_end).unwrap_or_default().to_owned();
            (start..old_end, applied, cursor_after, anchor_after)
        };

        let selection_before = HistorySelection {
            cursor: self.cursor,
            anchor: self.anchor,
        };
        let selection_after = HistorySelection {
            cursor: clamp_after_edit(text, &applied_range, &applied_inserted, cursor_after),
            anchor: clamp_after_edit(text, &applied_range, &applied_inserted, anchor_after),
        };
        let edit = Edit {
            removed: text
                .get(applied_range.clone())
                .unwrap_or_default()
                .to_owned(),
            range: applied_range.clone(),
            inserted: applied_inserted.clone(),
        };
        let kind = classify_edit(&edit, selection_before);
        if !self.record_edit(edit, selection_before, selection_after, kind) {
            return None;
        }
        self.window = self.window_around_cursor();
        self.reveal_selection();
        Some(AppliedSourceEdit {
            range: applied_range,
            replacement: applied_inserted,
        })
    }

    /// Read-only placeholder blocks (table/image/raw HTML) reject Wysiwyg
    /// formatting/link/replace edits; Source mode can still edit them.
    fn wysiwyg_selection_editable(&mut self) -> bool {
        let selection = self.selection();
        self.wysiwyg_range_editable(&selection)
    }

    fn wysiwyg_range_editable(&mut self, range: &Range<usize>) -> bool {
        self.wysiwyg_ranges_editable(std::slice::from_ref(range))
    }

    fn wysiwyg_ranges_editable(&mut self, ranges: &[Range<usize>]) -> bool {
        if self.view_mode != ViewMode::Wysiwyg {
            return true;
        }
        if let Some((revision, readonly)) = &self.wysiwyg_readonly_cache
            && *revision == self.document.revision()
        {
            if ranges
                .iter()
                .all(|range| !range_touches_readonly(range, readonly))
            {
                self.error = None;
                return true;
            }
            self.error = Some(readonly_block_error().to_owned());
            return false;
        }

        // Fallback for callers that did not publish a cached layout (tests and
        // future non-UI callers). The UI publishes the cache on every rebuild.
        let source = self.document.text();
        let layout = wysiwyg::WysiwygLayout::build_owned(source, markdown::parse(source));
        let editable = ranges.iter().all(|range| layout.is_editable_range(range));
        self.wysiwyg_readonly_cache = Some((self.document.revision(), layout.readonly_ranges()));
        if editable {
            self.error = None;
            true
        } else {
            self.error = Some(readonly_block_error().to_owned());
            false
        }
    }

    /// Publish the read-only ranges from the current Wysiwyg layout.
    pub fn set_wysiwyg_readonly_ranges(&mut self, ranges: Vec<Range<usize>>) {
        self.wysiwyg_readonly_cache = Some((self.document.revision(), ranges));
    }

    /// Keep the cached read-only ranges valid after a local edit that cannot
    /// change which blocks are read-only. Ranges after the edit shift by the
    /// byte delta; ranges before it stay unchanged.
    pub fn shift_wysiwyg_readonly_cache(&mut self, edit_start: usize, delta: isize) {
        let Some((_, ranges)) = self.wysiwyg_readonly_cache.take() else {
            return;
        };
        let mut ranges = ranges;
        if delta != 0 {
            for range in &mut ranges {
                if range.start >= edit_start {
                    range.start = (range.start as isize + delta).max(0) as usize;
                    range.end = (range.end as isize + delta).max(0) as usize;
                }
            }
        }
        self.wysiwyg_readonly_cache = Some((self.document.revision(), ranges));
    }

    fn record_edit(
        &mut self,
        edit: Edit,
        selection_before: HistorySelection,
        selection_after: HistorySelection,
        kind: EditKind,
    ) -> bool {
        if self.is_read_only() {
            return false;
        }
        let recorded = self.history.record(
            &mut self.document,
            vec![edit],
            selection_before,
            selection_after,
            kind,
            Instant::now(),
        );
        if recorded.is_err() {
            return false;
        }
        self.cursor = selection_after.cursor;
        self.anchor = selection_after.anchor;
        self.clamp_cursors_to_document();
        self.refresh_search_matches();
        true
    }

    fn window_around_cursor(&self) -> EditorWindow {
        let line = self
            .document
            .line_index()
            .line_col(self.document.text(), self.cursor)
            .map_or(1, |position| position.line);
        EditorWindow::around_line(&self.document, line, self.window_lines)
    }

    pub fn update_cursor(&mut self, cursor: usize, anchor: usize) {
        let text = self.document.text();
        self.cursor = clamp_to_char_boundary(text, cursor.min(text.len()));
        self.anchor = clamp_to_char_boundary(text, anchor.min(text.len()));
        self.search.sync_cursor(self.cursor);
    }

    pub fn update_cursor_from_window(&mut self, local_cursor: usize, local_anchor: usize) {
        self.update_cursor(
            self.window_local_to_global(local_cursor),
            self.window_local_to_global(local_anchor),
        );
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn selection(&self) -> Range<usize> {
        if self.cursor <= self.anchor {
            self.cursor..self.anchor
        } else {
            self.anchor..self.cursor
        }
    }

    pub fn selection_char_count(&self) -> usize {
        let range = self.selection();
        self.document
            .text()
            .get(range)
            .map_or(0, |text| text.chars().count())
    }

    /// Text currently selected in the editor, if any.
    ///
    /// The find bar uses this as its initial query so opening search with a
    /// word/phrase selected searches for that text immediately.
    pub fn selected_text(&self) -> Option<&str> {
        let range = self.selection();
        if range.is_empty() {
            return None;
        }
        self.document.text().get(range)
    }

    pub fn line_col(&self) -> LineCol {
        self.document
            .line_index()
            .line_col(self.document.text(), self.cursor)
            .unwrap_or_else(|| LineCol::new(1, 1))
    }

    // -- history --------------------------------------------------------

    pub fn undo(&mut self) -> bool {
        if self.is_read_only() {
            return false;
        }
        let Some(selection) = self.history.undo(&mut self.document) else {
            return false;
        };
        self.restore_history_selection(selection);
        true
    }

    /// Undo and report the exact text change applied to the document.
    ///
    /// The Wysiwyg bridge uses this to run undo through the same incremental
    /// single-row path as typing. Falling back to a full rebuild is still the
    /// caller's decision when the change is structural.
    pub fn undo_applied(&mut self) -> Option<AppliedSourceEdit> {
        if self.is_read_only() {
            return None;
        }
        let change = self.history.undo_change(&mut self.document)?;
        self.restore_history_selection(change.selection);
        Some(AppliedSourceEdit {
            range: change.range,
            replacement: change.replacement,
        })
    }

    pub fn redo(&mut self) -> bool {
        if self.is_read_only() {
            return false;
        }
        let Some(selection) = self.history.redo(&mut self.document) else {
            return false;
        };
        self.restore_history_selection(selection);
        true
    }

    /// Redo and report the exact text change applied to the document.
    pub fn redo_applied(&mut self) -> Option<AppliedSourceEdit> {
        if self.is_read_only() {
            return None;
        }
        let change = self.history.redo_change(&mut self.document)?;
        self.restore_history_selection(change.selection);
        Some(AppliedSourceEdit {
            range: change.range,
            replacement: change.replacement,
        })
    }

    fn restore_history_selection(&mut self, selection: HistorySelection) {
        self.cursor = selection.cursor;
        self.anchor = selection.anchor;
        self.clamp_cursors_to_document();
        self.reveal_selection();
        self.refresh_search_matches();
    }

    // -- search ---------------------------------------------------------

    pub fn search_query(&self) -> &SearchQuery {
        self.search.query()
    }

    pub fn search_status(&self) -> SearchStatus {
        self.search.status()
    }

    /// Replace the query and select the current match, if any.
    pub fn set_search_query(
        &mut self,
        needle: String,
        case_sensitive: bool,
        whole_word: bool,
    ) -> SearchStatus {
        let query = SearchQuery {
            needle,
            case_sensitive,
            whole_word,
        };
        let previous_match = self.search.current_match();
        let previous_selection = self.selection();
        if query.is_empty() {
            // Clearing an active query must drop the stale match highlight. If
            // the bar was opened with an empty query, keep the editor selection.
            self.search.clear();
            self.collapse_stale_search_selection(previous_match, previous_selection);
            return self.search.status();
        }
        let status = self
            .search
            .set_query(self.document.text(), query, self.cursor);
        if status.total == 0 {
            // A new query/option set can invalidate the previous match. Collapse
            // only if the editor still holds that search-created selection.
            self.collapse_stale_search_selection(previous_match, previous_selection);
        } else {
            self.select_current_search_match();
        }
        status
    }

    /// Recompute matches after an external change without moving the caret.
    pub fn refresh_search(&mut self) -> SearchStatus {
        self.refresh_search_matches();
        self.search.status()
    }

    pub fn find_next(&mut self) -> SearchStatus {
        if let Some(range) = self.search.next_from(self.cursor) {
            self.select_search_range(range);
        }
        self.search.status()
    }

    pub fn find_previous(&mut self) -> SearchStatus {
        if let Some(range) = self.search.previous_from(self.cursor) {
            self.select_search_range(range);
        }
        self.search.status()
    }

    pub fn clear_search(&mut self) {
        self.search.clear();
    }

    /// Replace the current match; returns 1 when a replacement was recorded.
    pub fn replace_current(&mut self, replacement: &str) -> usize {
        let Some(range) = self.search.current_match() else {
            return 0;
        };
        if !self.wysiwyg_range_editable(&range) {
            return 0;
        }
        let Some(removed) = self.document.text().get(range.clone()) else {
            return 0;
        };
        if removed == replacement {
            self.find_next();
            return 0;
        }
        let inserted_end = range.start + replacement.len();
        // Search may have moved the match selection without moving the editor
        // cursor; make the current match the controller selection before the
        // shared (renumber-aware) edit path records history.
        self.update_cursor(range.end, range.start);
        if self
            .replace_source_range_applied(range, replacement, inserted_end, inserted_end)
            .is_none()
        {
            return 0;
        }
        let cursor = self.cursor;
        let status = self.search.refresh_after(self.document.text(), cursor);
        if status.current > 0 {
            self.select_current_search_match();
        } else {
            self.reveal_selection();
        }
        1
    }

    /// Replace every match as one undoable transaction; returns the count.
    pub fn replace_all(&mut self, replacement: &str) -> usize {
        if self.is_read_only() {
            return 0;
        }
        let matches = self.search.matches().to_vec();
        if matches.is_empty() {
            return 0;
        }
        if !self.wysiwyg_ranges_editable(&matches) {
            return 0;
        }
        let edits = search::replacement_edits(self.document.text(), &matches, replacement);
        if edits.is_empty() {
            return 0;
        }
        let count = edits.len();
        let selection_before = HistorySelection {
            cursor: self.cursor,
            anchor: self.anchor,
        };

        if self.view_mode == ViewMode::Wysiwyg {
            let text = self.document.text();
            let (mut updated, post_ranges) = text_after_edits(text, &edits);
            let number_edits = wysiwyg::renumber_ordered_lists_after_ranges(&updated, &post_ranges);
            if !number_edits.is_empty() {
                let number_edits: Vec<Edit> = number_edits
                    .into_iter()
                    .map(|change| Edit {
                        removed: updated
                            .get(change.range.clone())
                            .unwrap_or_default()
                            .to_owned(),
                        range: change.range,
                        inserted: change.replacement,
                    })
                    .collect();
                let after_search = HistorySelection {
                    cursor: map_offset_through_edits(self.cursor, &edits),
                    anchor: map_offset_through_edits(self.anchor, &edits),
                };
                let selection_after = HistorySelection {
                    cursor: map_offset_through_number_edits(after_search.cursor, &number_edits),
                    anchor: map_offset_through_number_edits(after_search.anchor, &number_edits),
                };
                let mut sorted = number_edits;
                sorted.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
                for edit in sorted {
                    updated.replace_range(edit.range, &edit.inserted);
                }
                let (start, old_end, new_end) = minimal_text_diff(text, &updated);
                if start == old_end && new_end == start {
                    return 0;
                }
                let combined = Edit {
                    removed: text.get(start..old_end).unwrap_or_default().to_owned(),
                    range: start..old_end,
                    inserted: updated.get(start..new_end).unwrap_or_default().to_owned(),
                };
                let recorded = self.history.record(
                    &mut self.document,
                    vec![combined],
                    selection_before,
                    selection_after,
                    EditKind::ReplaceAll,
                    Instant::now(),
                );
                if recorded.is_err() {
                    return 0;
                }
                self.cursor = selection_after.cursor;
                self.anchor = selection_after.anchor;
                self.clamp_cursors_to_document();
                self.reveal_selection();
                self.refresh_search_matches();
                return count;
            }
        }

        let selection_after = HistorySelection {
            cursor: map_offset_through_edits(self.cursor, &edits),
            anchor: map_offset_through_edits(self.anchor, &edits),
        };
        let recorded = self.history.record(
            &mut self.document,
            edits,
            selection_before,
            selection_after,
            EditKind::ReplaceAll,
            Instant::now(),
        );
        if recorded.is_err() {
            return 0;
        }
        self.cursor = selection_after.cursor;
        self.anchor = selection_after.anchor;
        self.clamp_cursors_to_document();
        self.reveal_selection();
        self.refresh_search_matches();
        count
    }

    fn select_current_search_match(&mut self) {
        if let Some(range) = self.search.current_match() {
            // Opening find with the selection already equal to the match must
            // not normalise/rewrite the user's selection: doing so forces a
            // reload and can make the highlight disappear until the next F3.
            if self.selection() != range {
                self.select_search_range(range);
            }
        }
    }

    fn collapse_stale_search_selection(
        &mut self,
        previous_match: Option<Range<usize>>,
        previous_selection: Range<usize>,
    ) {
        if previous_match.is_some_and(|range| range == previous_selection) {
            self.anchor = self.cursor;
        }
    }

    fn select_search_range(&mut self, range: Range<usize>) {
        self.anchor = range.start;
        self.cursor = range.end;
        self.clamp_cursors_to_document();
        self.reveal_selection();
    }

    fn refresh_search_matches(&mut self) {
        if self.search.query().is_empty() {
            self.search.clear();
            return;
        }
        self.search
            .refresh(self.document.text(), self.selection().start);
    }

    fn reveal_selection(&mut self) {
        let range = self.selection();
        if self.window.contains_offset(&self.document, range.start)
            && self.window.contains_offset(&self.document, range.end)
        {
            return;
        }
        let line = self
            .document
            .line_index()
            .line_col(self.document.text(), range.start)
            .map_or(1, |position| position.line);
        self.window = EditorWindow::around_line(&self.document, line, self.window_lines);
    }

    // -- file actions ---------------------------------------------------

    /// Create a controller around an already-loaded document (session/recovery
    /// restore). Undo history starts empty, which is an accepted M8 limitation.
    pub fn from_document(document: Document) -> Self {
        let mut controller = Self::new();
        controller.adopt_document(document);
        controller
    }

    /// Replace the loaded document and reset all per-document view state.
    pub fn adopt_document(&mut self, document: Document) {
        let disk = document.path().map_or(
            file_service::DiskVersion::Unknown,
            file_service::disk_version,
        );
        self.disk_base = disk;
        self.disk_seen = disk;
        self.base_fingerprint = document
            .path()
            .and_then(|path| file_service::read_with_stamp(path).ok())
            .map(|(content, _stamp)| file_content_fingerprint(&content));
        self.external_event_conflict = false;
        self.document = document;
        self.document_serial = self.document_serial.saturating_add(1);
        self.reset_view();
    }

    pub fn new_document(&mut self) {
        self.document = Document::untitled();
        self.disk_base = file_service::DiskVersion::Unknown;
        self.disk_seen = file_service::DiskVersion::Unknown;
        self.base_fingerprint = None;
        self.external_event_conflict = false;
        self.document_serial = self.document_serial.saturating_add(1);
        self.reset_view();
    }

    pub fn open_path(&mut self, path: &Path) -> Result<(), FileError> {
        if image_service::is_image_path(path) {
            return self.open_image(path);
        }
        match file_service::read_with_stamp(path) {
            Ok((content, stamp)) => {
                let fingerprint = file_content_fingerprint(&content);
                self.document = Document::from_file(path.to_path_buf(), content);
                self.disk_base = file_service::DiskVersion::Present(stamp);
                self.disk_seen = self.disk_base;
                self.base_fingerprint = Some(fingerprint);
                self.external_event_conflict = false;
                self.document_serial = self.document_serial.saturating_add(1);
                self.reset_view();
                self.error = decode_warning(self.document.decode_errors());
                Ok(())
            }
            Err(error) => {
                self.error = Some(file_error_message(&error));
                Err(error)
            }
        }
    }

    /// Open a standalone image as a read-only tab.
    ///
    /// The path is validated here (regular file, existing, within
    /// [`image_service::MAX_IMAGE_FILE_BYTES`]); pixel decoding stays in the UI
    /// bridge. The text document is replaced by an empty Untitled document so
    /// cursor and search call sites remain valid, and read-only mode prevents
    /// every edit path from changing it.
    fn open_image(&mut self, path: &Path) -> Result<(), FileError> {
        match image_service::validate_image_path(path) {
            Ok(resolved) => {
                self.document = Document::untitled();
                self.document_serial = self.document_serial.saturating_add(1);
                self.reset_view();
                self.read_only = true;
                self.image = Some(ImageDocument {
                    path: resolved.path.clone(),
                    bytes: resolved.bytes,
                });
                self.disk_base = file_service::disk_version(&resolved.path);
                self.disk_seen = self.disk_base;
                self.base_fingerprint = None;
                self.external_event_conflict = false;
                Ok(())
            }
            Err(error) => {
                let error = FileError::from(error);
                self.error = Some(file_error_message(&error));
                Err(error)
            }
        }
    }

    /// Open a clean empty document bound to a path that does not exist yet.
    ///
    /// The first non-blank save creates the file through the normal atomic
    /// save path. Saving while the text is still empty leaves the file absent
    /// (and removes an existing folder note), so closing or saving the clean
    /// document without editing never creates clutter. Callers must only use
    /// this for a confirmed `NotFound` (for example a folder's same-name note),
    /// never for invalid UTF-8 or a permission failure.
    pub fn open_empty_at(&mut self, path: PathBuf) {
        self.document = Document::empty_at(path);
        self.disk_base = file_service::DiskVersion::Missing;
        self.disk_seen = self.disk_base;
        self.base_fingerprint = None;
        self.external_event_conflict = false;
        self.document_serial = self.document_serial.saturating_add(1);
        self.reset_view();
    }

    /// Update only the document path after an on-disk rename. Dirty state,
    /// history and view state are intentionally preserved.
    ///
    /// An auto view mode follows the new file type when the rename switches
    /// between Markdown and non-Markdown; a manually chosen mode is kept.
    pub fn rename_path(&mut self, path: PathBuf) {
        if self.image.is_some() {
            self.image = Some(ImageDocument {
                path: path.clone(),
                bytes: self.image.as_ref().map_or(0, |image| image.bytes),
            });
            self.disk_base = file_service::disk_version(&path);
            self.disk_seen = self.disk_base;
            self.base_fingerprint = None;
            self.external_event_conflict = false;
            return;
        }
        let previous_kind = DocumentKind::of(self.document.path());
        // The rename/move was performed by this application, so the loaded
        // stamp carries over to the new path. A later external edit still
        // differs and is detected normally.
        self.document.rename_path(path);
        self.refresh_auto_view_mode(previous_kind);
    }

    /// Apply relative destination edits after a node move (promotion or
    /// demotion) changed the document from `old_path` to its current path.
    ///
    /// The edits form one history transaction so earlier undo steps remain
    /// coherent. A clean document stays clean because the matching disk rewrite
    /// already ran; a dirty document stays dirty with its unsaved text rewritten
    /// on top. Disk stamps are refreshed for the new path so the next save does
    /// not report a false external change.
    pub fn sync_node_move_references(&mut self, old_path: &Path) -> bool {
        if self.is_encoding_read_only() {
            return false;
        }
        let Some(new_path) = self.document.path().map(Path::to_path_buf) else {
            return false;
        };
        let was_clean = !self.document.is_dirty();
        let edits = reference_sync::document_move_edits(self.document.text(), old_path, &new_path);
        let mut applied = false;
        if !edits.is_empty() {
            let text = self.document.text();
            let mut history_edits = Vec::with_capacity(edits.len());
            for edit in &edits {
                let Some(removed) = text.get(edit.range.clone()).map(str::to_owned) else {
                    return false;
                };
                history_edits.push(Edit {
                    range: edit.range.clone(),
                    removed,
                    inserted: edit.replacement.clone(),
                });
            }
            let selection_before = HistorySelection {
                cursor: self.cursor,
                anchor: self.anchor,
            };
            let selection_after = HistorySelection {
                cursor: map_offset_through_number_edits(self.cursor, &history_edits),
                anchor: map_offset_through_number_edits(self.anchor, &history_edits),
            };
            if self
                .history
                .record(
                    &mut self.document,
                    history_edits,
                    selection_before,
                    selection_after,
                    EditKind::Other,
                    Instant::now(),
                )
                .is_err()
            {
                return false;
            }
            self.cursor = selection_after.cursor;
            self.anchor = selection_after.anchor;
            self.clamp_cursors_to_document();
            self.refresh_search_matches();
            self.window = self.window_around_cursor();
            if was_clean {
                self.document.mark_saved();
            }
            self.wysiwyg_readonly_cache = None;
            applied = true;
        }
        self.history.break_merge();
        self.refresh_disk_after_node_move();
        applied
    }

    fn refresh_disk_after_node_move(&mut self) {
        let disk = self.document.path().map_or(
            file_service::DiskVersion::Unknown,
            file_service::disk_version,
        );
        self.disk_base = disk;
        self.disk_seen = disk;
        self.external_event_conflict = false;
        self.base_fingerprint = if self.document.is_dirty() {
            self.document
                .path()
                .and_then(|path| file_service::read_with_stamp(path).ok())
                .map(|(content, _stamp)| file_content_fingerprint(&content))
        } else {
            Some(document_baseline_fingerprint(&self.document))
        };
    }

    pub fn save(&mut self) -> Result<(), SaveError> {
        self.save_inner(false)
    }

    /// Save even when the file changed on disk. Only call this after the user
    /// explicitly confirmed overwriting the external version.
    pub fn save_force(&mut self) -> Result<(), SaveError> {
        self.save_inner(true)
    }

    fn save_inner(&mut self, force: bool) -> Result<(), SaveError> {
        if let Some(path) = self.path().map(Path::to_path_buf)
            && self.is_image()
        {
            return Err(SaveError::Image { path });
        }
        if self.is_encoding_read_only() {
            let path = self.path().map(Path::to_path_buf).unwrap_or_default();
            let error = SaveError::ReadOnlyEncoding { path };
            self.error = Some(save_error_message(&error));
            return Err(error);
        }
        if !force && let Some(path) = self.document.path().map(Path::to_path_buf) {
            let current = file_service::disk_version(&path);
            if current != self.disk_base || self.external_event_conflict {
                return Err(SaveError::ExternalChange { path });
            }
        }
        match file_service::save_document(&mut self.document) {
            Ok(()) => {
                self.history.break_merge();
                self.error = None;
                self.refresh_disk_after_save();
                Ok(())
            }
            Err(error) => {
                self.error = Some(save_error_message(&error));
                Err(error)
            }
        }
    }

    fn refresh_disk_after_save(&mut self) {
        let disk = self.document.path().map_or(
            file_service::DiskVersion::Unknown,
            file_service::disk_version,
        );
        self.disk_base = disk;
        self.disk_seen = disk;
        self.base_fingerprint = Some(document_baseline_fingerprint(&self.document));
        self.external_event_conflict = false;
    }

    pub fn save_as(&mut self, path: &Path) -> Result<(), SaveError> {
        if self.is_image() {
            return Err(SaveError::Image {
                path: self.path().map(Path::to_path_buf).unwrap_or_default(),
            });
        }
        if self.is_encoding_read_only() {
            let error = SaveError::ReadOnlyEncoding {
                path: path.to_path_buf(),
            };
            self.error = Some(save_error_message(&error));
            return Err(error);
        }
        if self
            .document
            .path()
            .is_some_and(|current| paths::path_key(current) == paths::path_key(path))
        {
            return self.save();
        }
        let previous_kind = DocumentKind::of(self.document.path());
        match file_service::save_document_as(&mut self.document, path) {
            Ok(()) => {
                self.history.break_merge();
                self.error = None;
                self.refresh_disk_after_save();
                self.refresh_auto_view_mode(previous_kind);
                Ok(())
            }
            Err(error) => {
                self.error = Some(save_error_message(&error));
                Err(error)
            }
        }
    }

    // -- unsaved-changes state machine ----------------------------------

    pub fn request_action(&mut self, action: PendingAction) -> ActionDecision {
        if self.is_dirty() {
            self.pending = Some(action);
            ActionDecision::NeedsDecision
        } else {
            self.pending = None;
            ActionDecision::Proceed
        }
    }

    pub fn pending_action(&self) -> Option<PendingAction> {
        self.pending
    }

    pub fn resolve_unsaved(&mut self, choice: UnsavedChoice) -> UnsavedResolution {
        let Some(action) = self.pending else {
            return UnsavedResolution::Cancelled;
        };
        match choice {
            UnsavedChoice::Cancel => {
                self.pending = None;
                UnsavedResolution::Cancelled
            }
            UnsavedChoice::Discard => {
                self.pending = None;
                UnsavedResolution::Continue(action)
            }
            UnsavedChoice::Save => {
                if self.document.path().is_none() {
                    UnsavedResolution::NeedsSaveAs
                } else {
                    match self.save() {
                        Ok(()) => {
                            self.pending = None;
                            UnsavedResolution::Continue(action)
                        }
                        Err(SaveError::ExternalChange { .. }) => UnsavedResolution::ExternalChange,
                        Err(_) => UnsavedResolution::SaveFailed,
                    }
                }
            }
        }
    }

    /// Take the pending action after a successful Save As.
    ///
    /// Returns `None` while the document is still dirty or no action is pending.
    pub fn take_pending_action(&mut self) -> Option<PendingAction> {
        if self.is_dirty() {
            return None;
        }
        self.pending.take()
    }

    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }

    /// Ask to open an external link. Safe protocols are queued for the UI
    /// confirmation dialog; other protocols are rejected with an error.
    ///
    /// Local links never reach this method: the bridge resolves them through
    /// [`link_service`] and opens a Markdown tab directly.
    pub fn request_link(&mut self, url: &str) -> LinkDecision {
        let url = url.trim();
        if markdown::is_allowed_link(url) {
            self.pending_link = Some(url.to_owned());
            LinkDecision::Confirm
        } else {
            self.error = Some(
                i18n::tr("Cannot open link: only http, https, and mailto are supported.")
                    .to_owned(),
            );
            LinkDecision::Rejected
        }
    }

    pub fn pending_link(&self) -> Option<&str> {
        self.pending_link.as_deref()
    }

    /// Take the confirmed link and clear the pending state.
    pub fn take_pending_link(&mut self) -> Option<String> {
        self.pending_link.take()
    }

    pub fn cancel_pending_link(&mut self) {
        self.pending_link = None;
    }

    // -- errors ---------------------------------------------------------

    pub fn error_message(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Show an application-level error (for example a failed native dialog).
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    // -- helpers --------------------------------------------------------

    fn display_name(&self) -> String {
        if let Some(image) = &self.image
            && let Some(name) = image.path.file_name()
        {
            let name = node_title::node_title(&name.to_string_lossy(), false);
            if !name.is_empty() {
                return name;
            }
        }
        if let Some(path) = self.document.path()
            && let Some(folder) = folder_node_for_document(path)
            && let Some(name) = folder.file_name()
        {
            let name = name.to_string_lossy().into_owned();
            if !name.is_empty() {
                return name;
            }
        }
        self.document
            .path()
            .and_then(|path| path.file_name())
            .map(|name| node_title::node_title(&name.to_string_lossy(), false))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| i18n::tr("Untitled").to_owned())
    }

    fn reset_view(&mut self) {
        self.image = None;
        self.window = EditorWindow::at_line(&self.document, 1, self.window_lines);
        self.cursor = 0;
        self.anchor = 0;
        self.history.reset(&self.document);
        self.search.clear();
        self.pending_link = None;
        self.pending = None;
        self.error = None;
        self.view_mode = self.default_view_mode();
        self.view_mode_manual = false;
        self.read_only = false;
        self.wysiwyg_readonly_cache = None;
    }

    /// Default mode derived from the path and the settings-controlled flag.
    ///
    /// A path-less Untitled document never starts in Source; the user can
    /// still choose Source manually before the first save.
    fn default_view_mode(&self) -> ViewMode {
        if self.is_encoding_read_only() {
            return ViewMode::Source;
        }
        match self.document.path() {
            Some(path) if self.source_for_non_markdown && !node_title::is_markdown_path(path) => {
                ViewMode::Source
            }
            _ => ViewMode::Wysiwyg,
        }
    }

    /// Re-derive an auto mode after Save As/rename changed the document kind.
    ///
    /// Only Markdown↔non-Markdown transitions (including Untitled→file)
    /// change the mode; a move or a rename inside the same kind keeps the
    /// current view, so the viewport does not jump on unrelated path changes.
    fn refresh_auto_view_mode(&mut self, previous_kind: DocumentKind) {
        if self.is_encoding_read_only() {
            self.view_mode = ViewMode::Source;
            self.view_mode_manual = false;
            return;
        }
        if self.view_mode_manual || DocumentKind::of(self.document.path()) == previous_kind {
            return;
        }
        self.view_mode = self.default_view_mode();
    }

    fn clamp_cursors_to_document(&mut self) {
        let text = self.document.text();
        self.cursor = clamp_to_char_boundary(text, self.cursor.min(text.len()));
        self.anchor = clamp_to_char_boundary(text, self.anchor.min(text.len()));
    }

    fn clamp_cursor_to_window(&mut self) {
        let range = self.window.byte_range(&self.document);
        let text = self.document.text();
        self.cursor = clamp_to_char_boundary(text, self.cursor.clamp(range.start, range.end));
        self.anchor = clamp_to_char_boundary(text, self.anchor.clamp(range.start, range.end));
    }
}

fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn clamp_local_offset(text: &str, offset: usize) -> usize {
    clamp_to_char_boundary(text, offset)
}

/// Clamp a post-edit byte offset against the edited text without cloning the
/// whole document.
///
/// `text` is the pre-edit source, `range` the replaced range and `inserted`
/// the normalized replacement. Offsets inside the inserted text are clamped
/// against it; offsets in the unchanged prefix/suffix reuse the original
/// string's char boundaries.
fn clamp_after_edit(text: &str, range: &Range<usize>, inserted: &str, offset: usize) -> usize {
    let removed = range.end - range.start;
    if offset <= range.start {
        return clamp_to_char_boundary(text, offset);
    }
    let inserted_end = range.start + inserted.len();
    if offset < inserted_end {
        return range.start + clamp_to_char_boundary(inserted, offset - range.start);
    }
    let old_offset = offset - inserted.len() + removed;
    let clamped_old = clamp_to_char_boundary(text, old_offset);
    clamped_old - removed + inserted.len()
}

fn range_touches_readonly(range: &Range<usize>, readonly: &[Range<usize>]) -> bool {
    if range.is_empty() {
        readonly
            .iter()
            .any(|block| block.start <= range.start && range.start < block.end)
    } else {
        readonly
            .iter()
            .any(|block| block.start < range.end && range.start < block.end)
    }
}

fn map_selection_through_edit(selection: HistorySelection, edit: &Edit) -> HistorySelection {
    HistorySelection {
        cursor: map_offset_through_edit(selection.cursor, edit),
        anchor: map_offset_through_edit(selection.anchor, edit),
    }
}

fn map_offset_through_edit(offset: usize, edit: &Edit) -> usize {
    if offset < edit.range.start {
        offset
    } else if offset > edit.range.end {
        let delta = edit.inserted.len() as isize - edit.removed.len() as isize;
        (offset as isize + delta).max(0) as usize
    } else {
        edit.range.start + edit.inserted.len()
    }
}

fn map_offset_through_edits(offset: usize, edits: &[Edit]) -> usize {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|edit| edit.range.start);
    let mut delta: isize = 0;
    for edit in sorted {
        if offset < edit.range.start {
            break;
        }
        if offset <= edit.range.end {
            return (edit.range.start as isize + delta + edit.inserted.len() as isize).max(0)
                as usize;
        }
        delta += edit.inserted.len() as isize - edit.removed.len() as isize;
    }
    (offset as isize + delta).max(0) as usize
}

/// Apply multiple non-overlapping edits and return post-edit ranges of the
/// inserted text (used to locate affected ordered-list runs).
fn text_after_edits(source: &str, edits: &[Edit]) -> (String, Vec<Range<usize>>) {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|edit| edit.range.start);
    let mut updated = String::with_capacity(source.len());
    let mut post_ranges = Vec::with_capacity(sorted.len());
    let mut position = 0;
    for edit in sorted {
        if edit.range.start < position || edit.range.end > source.len() {
            continue;
        }
        updated.push_str(&source[position..edit.range.start]);
        let start = updated.len();
        updated.push_str(&edit.inserted);
        post_ranges.push(start..updated.len());
        position = edit.range.end;
    }
    updated.push_str(&source[position..]);
    (updated, post_ranges)
}

/// Minimal changed span between two valid UTF-8 strings.
///
/// Returns `(old_start, old_end, new_end)`: the common prefix is kept, the
/// suffix is aligned, and `old[old_start..old_end]` is replaced by
/// `new[old_start..new_end]`. Both ends stay on character boundaries.
fn minimal_text_diff(old: &str, new: &str) -> (usize, usize, usize) {
    let mut prefix = 0;
    for ((offset, left), (_, right)) in old.char_indices().zip(new.char_indices()) {
        if left != right {
            break;
        }
        prefix = offset + left.len_utf8();
    }
    let old_tail = old.get(prefix..).unwrap_or_default();
    let new_tail = new.get(prefix..).unwrap_or_default();
    let mut suffix = 0;
    for (left, right) in old_tail.chars().rev().zip(new_tail.chars().rev()) {
        if left != right {
            break;
        }
        suffix += left.len_utf8();
    }
    (prefix, old.len() - suffix, new.len() - suffix)
}

/// Map a caret through number-only edits with left affinity at marker starts.
///
/// A caret sitting immediately before a renumbered item must stay before that
/// marker (for example after inserting the previous line), while a caret inside
/// the digits follows the replacement.
fn map_offset_through_number_edits(offset: usize, edits: &[Edit]) -> usize {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|edit| edit.range.start);
    let mut delta: isize = 0;
    for edit in sorted {
        if offset < edit.range.start {
            break;
        }
        if offset == edit.range.start {
            return (edit.range.start as isize + delta).max(0) as usize;
        }
        if offset > edit.range.end {
            delta += edit.inserted.len() as isize - edit.removed.len() as isize;
            continue;
        }
        return (edit.range.start as isize + delta + edit.inserted.len() as isize).max(0) as usize;
    }
    (offset as isize + delta).max(0) as usize
}

fn classify_edit(edit: &Edit, selection_before: HistorySelection) -> EditKind {
    let removed = edit.removed.chars().count();
    let inserted = edit.inserted.chars().count();
    if !selection_before.is_collapsed() {
        return if removed > 0 {
            EditKind::Replace
        } else {
            EditKind::Paste
        };
    }
    if removed == 0 && inserted == 1 {
        EditKind::Typing
    } else if removed == 1 && inserted == 0 {
        if selection_before.cursor == edit.range.end {
            EditKind::Backspace
        } else {
            EditKind::DeleteForward
        }
    } else if removed == 0 && inserted > 1 {
        EditKind::Paste
    } else if removed > 0 && inserted > 0 {
        EditKind::Replace
    } else {
        EditKind::Other
    }
}

fn file_error_message(error: &FileError) -> String {
    error.user_message()
}

fn content_fingerprint(
    text: &str,
    line_ending: LineEnding,
    has_bom: bool,
    mixed_line_endings: bool,
    encoding: SourceEncoding,
    decode_errors: usize,
) -> u64 {
    let mut hasher = Xxh3::new();
    hasher.update(text.as_bytes());
    hasher.update(line_ending.as_str().as_bytes());
    hasher.update(&[u8::from(has_bom), u8::from(mixed_line_endings)]);
    hasher.update(encoding.label().as_bytes());
    hasher.update(&(decode_errors as u64).to_le_bytes());
    hasher.digest()
}

fn file_content_fingerprint(content: &FileContent) -> u64 {
    content_fingerprint(
        &content.text,
        content.line_ending,
        content.has_bom,
        content.mixed_line_endings,
        content.encoding,
        content.decode_errors,
    )
}

fn document_baseline_fingerprint(document: &Document) -> u64 {
    content_fingerprint(
        document.text(),
        document.line_ending(),
        document.has_bom(),
        document.mixed_line_endings(),
        document.source_encoding(),
        document.decode_errors(),
    )
}

fn save_error_message(error: &SaveError) -> String {
    error.user_message()
}

fn decode_warning(decode_errors: usize) -> Option<String> {
    (decode_errors > 0).then(|| i18n::tr("Some bytes could not be decoded with this file's encoding and were replaced with U+FFFD; the file is read-only.").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_after_edit_handles_multibyte_insert_and_delete() {
        let text = "a😀b";
        assert_eq!(clamp_after_edit(text, &(1..5), "XY", 1), 1);
        assert_eq!(clamp_after_edit(text, &(1..5), "XY", 2), 2);
        assert_eq!(clamp_after_edit(text, &(1..5), "XY", 5), 4);
        assert_eq!(clamp_after_edit(text, &(1..5), "", 1), 1);
        assert_eq!(clamp_after_edit(text, &(1..5), "", 9), 2);
        assert_eq!(clamp_after_edit(text, &(1..1), "😀", 2), 1);
        assert_eq!(clamp_after_edit(text, &(1..1), "😀", 5), 5);
    }

    #[test]
    fn clamp_after_edit_matches_the_materialized_expected_text() {
        fn next(seed: &mut u64) -> u64 {
            *seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *seed >> 33
        }

        let base = "a😀b中文\nsecond line\n\nend";
        let replacements = ["", "x", "中文", "😀", "a\nb", "\n", "longer text"];
        let mut seed = 0xabcdef_u64;
        for _ in 0..500 {
            let boundaries = base
                .char_indices()
                .map(|(offset, _)| offset)
                .chain(std::iter::once(base.len()))
                .collect::<Vec<_>>();
            let start = boundaries[(next(&mut seed) as usize) % boundaries.len()];
            let end = boundaries[(next(&mut seed) as usize) % boundaries.len()];
            let (start, end) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            let replacement = replacements[(next(&mut seed) as usize) % replacements.len()];
            let mut expected = base.to_owned();
            expected.replace_range(start..end, replacement);
            for offset in 0..=expected.len() + 2 {
                let actual = clamp_after_edit(base, &(start..end), replacement, offset);
                let expected_offset = clamp_to_char_boundary(&expected, offset.min(expected.len()));
                assert_eq!(
                    actual, expected_offset,
                    "base={base:?} range={start}..{end} replacement={replacement:?} offset={offset}"
                );
            }
        }
    }

    #[test]
    fn read_only_blocks_edits_and_undo_but_keeps_history() {
        let mut controller = EditorController::new();
        assert!(!controller.is_read_only());
        assert!(controller.replace_source_range(0..0, "a", 1, 1));
        assert!(controller.can_undo());

        assert!(controller.set_read_only(true));
        assert!(controller.is_read_only());
        assert!(!controller.can_undo());
        assert!(!controller.can_redo());
        assert!(!controller.replace_source_range(0..1, "b", 1, 1));
        assert!(!controller.on_text_edited("changed".to_owned()));
        assert!(!controller.on_full_text_edited_with_cursor("changed".to_owned(), 0, 0));
        assert!(!controller.undo());
        assert!(!controller.redo());
        assert_eq!(controller.document().text(), "a");

        assert!(controller.set_read_only(false));
        assert!(controller.can_undo());
        assert!(controller.undo());
        assert_eq!(controller.document().text(), "");
    }

    #[test]
    fn read_only_resets_when_a_different_document_is_adopted() {
        let mut controller = EditorController::new();
        controller.set_read_only(true);
        controller.adopt_document(Document::from_text("new".to_owned()));
        assert!(!controller.is_read_only());
        assert!(controller.replace_source_range(0..0, "x", 1, 1));
        assert_eq!(controller.document().text(), "xnew");
    }

    #[test]
    fn readonly_cache_includes_line_end_and_excludes_next_line_start() {
        let source = "---\ntitle: raw\n---\n\nnext\n";
        let layout = wysiwyg::WysiwygLayout::build(source, &markdown::parse(source));
        let readonly = layout.readonly_ranges();
        assert_eq!(readonly.len(), 1);
        let block = readonly[0].clone();
        let mut controller =
            EditorController::from_document(Document::from_text(source.to_owned()));
        controller.set_wysiwyg_readonly_ranges(readonly);

        assert!(!controller.wysiwyg_range_editable(&(block.start..block.start)));
        let line_end = block.end - 1;
        assert!(!controller.wysiwyg_range_editable(&(line_end..line_end)));
        assert!(
            controller.wysiwyg_range_editable(&(block.end..block.end)),
            "the line after a readonly block must stay editable"
        );
        assert!(!controller.wysiwyg_range_editable(&(block.start..block.start + 1)));
    }

    #[test]
    fn image_rows_and_the_newline_after_them_stay_editable() {
        let source = "before\n![x](y.png)\nafter\n";
        let layout = wysiwyg::WysiwygLayout::build(source, &markdown::parse(source));
        let image = source.find("![").unwrap();
        let row = layout.row(layout.row_for_offset(image));
        let newline = row.source_end()..row.source_end() + 1;
        let mut controller =
            EditorController::from_document(Document::from_text(source.to_owned()));
        controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());

        assert!(!row.readonly);
        assert!(
            controller.wysiwyg_range_editable(&(image..image + 1)),
            "image source is editable in Wysiwyg"
        );
        assert!(
            controller.wysiwyg_range_editable(&newline),
            "Backspace from the next line may cross the image line end"
        );
        assert!(
            controller
                .replace_source_range_applied(newline.clone(), "", newline.start, newline.start,)
                .is_some()
        );
        assert_eq!(controller.document().text(), "before\n![x](y.png)after\n");
    }

    #[test]
    fn readonly_cache_shifts_after_a_local_edit() {
        let source = "---
title: raw
---

next
";
        let layout = wysiwyg::WysiwygLayout::build(source, &markdown::parse(source));
        let readonly = layout.readonly_ranges();
        let block = readonly[0].clone();
        let mut controller =
            EditorController::from_document(Document::from_text(source.to_owned()));
        controller.set_wysiwyg_readonly_ranges(readonly);

        controller.shift_wysiwyg_readonly_cache(0, 2);
        assert!(
            controller.wysiwyg_range_editable(&(1..1)),
            "text before the shifted block stays editable"
        );
        assert!(
            !controller.wysiwyg_range_editable(&(block.start + 2..block.start + 2)),
            "an edit before the block shifts its cached range"
        );
        assert!(
            controller.wysiwyg_range_editable(&(block.end + 2..block.end + 2)),
            "the line after the shifted block stays editable"
        );
    }

    #[test]
    fn incomplete_table_prefix_is_not_in_the_readonly_cache() {
        let source = "|";
        let layout = wysiwyg::WysiwygLayout::build(source, &markdown::parse(source));
        let mut controller =
            EditorController::from_document(Document::from_text(source.to_owned()));
        controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());

        assert!(controller.wysiwyg_range_editable(&(1..1)));
        assert!(controller.wysiwyg_range_editable(&(0..1)));
        assert!(controller.error_message().is_none());
    }

    #[test]
    fn table_cell_padding_stays_editable_after_a_typed_space() {
        let source = "| a  | b |
| - | - |
| 1 | 2 |
";
        let layout = wysiwyg::WysiwygLayout::build(source, &markdown::parse(source));
        let mut controller =
            EditorController::from_document(Document::from_text(source.to_owned()));
        controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());
        let typed_space = source.find('a').unwrap() + 1;
        let caret = typed_space + 1;

        assert!(controller.wysiwyg_range_editable(&(caret..caret)));
        assert!(
            controller.wysiwyg_range_editable(&(typed_space..caret)),
            "backspace over the typed trailing space must be allowed"
        );
    }
}
