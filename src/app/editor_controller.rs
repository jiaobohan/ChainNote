//! Headless single-document editor controller.
//!
//! The controller owns the complete [`Document`] and the line window exposed to
//! Slint. It is deliberately free of Slint types so the state machine, offset
//! mapping and data-safety behaviour can be tested with `cargo test`.

use std::ops::Range;
use std::path::Path;

use crate::app::file_service::{self, FileError, SaveError};
use crate::core::document::{Document, LineCol};
use crate::core::editor_window::EditorWindow;

/// Default number of lines loaded into the native editor control (ADR-0001).
pub const DEFAULT_WINDOW_LINES: usize = 500;

/// Lines shared by adjacent windows so scroll/caret swaps keep context.
pub const DEFAULT_WINDOW_OVERLAP_LINES: usize = 20;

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

/// An action that may need an unsaved-changes decision first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingAction {
    New,
    Open,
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
    /// The user cancelled; nothing changed.
    Cancelled,
}

/// Single-document editor state.
#[derive(Debug)]
pub struct EditorController {
    document: Document,
    window: EditorWindow,
    window_lines: usize,
    overlap_lines: usize,
    cursor: usize,
    anchor: usize,
    error: Option<String>,
    pending: Option<PendingAction>,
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
            window,
            window_lines,
            overlap_lines,
            cursor: 0,
            anchor: 0,
            error: None,
            pending: None,
        }
    }

    // -- document state -------------------------------------------------

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn path(&self) -> Option<&Path> {
        self.document.path()
    }

    pub fn is_dirty(&self) -> bool {
        self.document.is_dirty()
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
        self.document.text().chars().count()
    }

    pub fn title(&self) -> String {
        let marker = if self.is_dirty() { "* " } else { "" };
        format!("{marker}{} — ChainNote", self.display_name())
    }

    pub fn status(&self) -> EditorStatus {
        let position = self.line_col();
        let line_ending = if self.document.mixed_line_endings() {
            "Mixed→LF".to_owned()
        } else {
            self.document.line_ending().label().to_owned()
        };
        EditorStatus {
            path_label: self
                .document
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "Untitled".to_owned()),
            line: position.line,
            column: position.column,
            selection_chars: self.selection_char_count(),
            char_count: self.char_count(),
            encoding: "UTF-8",
            line_ending,
            dirty: self.is_dirty(),
        }
    }

    /// Default file name proposed by the Save As dialog.
    pub fn save_default_name(&self) -> String {
        self.document
            .path()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Untitled.md".to_owned())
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
    /// can avoid redundant status updates and revision bumps.
    pub fn on_text_edited(&mut self, window_text: String) -> bool {
        // Slint may preserve CRLF from a clipboard paste; the document model
        // always stores LF, so normalize through the same algorithm used by
        // `file_service::read`.
        let (window_text, _, _) = file_service::normalize_newlines(&window_text);
        let Some(updated) = self.window.updated(&mut self.document, &window_text) else {
            return false;
        };
        self.window = updated;
        self.clamp_cursors_to_document();
        true
    }

    pub fn update_cursor(&mut self, cursor: usize, anchor: usize) {
        let text = self.document.text();
        self.cursor = clamp_to_char_boundary(text, cursor.min(text.len()));
        self.anchor = clamp_to_char_boundary(text, anchor.min(text.len()));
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

    pub fn line_col(&self) -> LineCol {
        self.document
            .line_index()
            .line_col(self.document.text(), self.cursor)
            .unwrap_or_else(|| LineCol::new(1, 1))
    }

    // -- file actions ---------------------------------------------------

    pub fn new_document(&mut self) {
        self.document = Document::untitled();
        self.reset_view();
    }

    pub fn open_path(&mut self, path: &Path) -> Result<(), FileError> {
        match file_service::read(path) {
            Ok(content) => {
                self.document = Document::from_file(path.to_path_buf(), content);
                self.reset_view();
                Ok(())
            }
            Err(error) => {
                self.error = Some(file_error_message(&error));
                Err(error)
            }
        }
    }

    pub fn save(&mut self) -> Result<(), SaveError> {
        match file_service::save_document(&mut self.document) {
            Ok(()) => {
                self.error = None;
                Ok(())
            }
            Err(error) => {
                self.error = Some(save_error_message(&error));
                Err(error)
            }
        }
    }

    pub fn save_as(&mut self, path: &Path) -> Result<(), SaveError> {
        match file_service::save_document_as(&mut self.document, path) {
            Ok(()) => {
                self.error = None;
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
        self.document
            .path()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Untitled".to_owned())
    }

    fn reset_view(&mut self) {
        self.window = EditorWindow::at_line(&self.document, 1, self.window_lines);
        self.cursor = 0;
        self.anchor = 0;
        self.pending = None;
        self.error = None;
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

fn file_error_message(error: &FileError) -> String {
    match error {
        FileError::NotFound(path) => format!("找不到文件：{}", path.display()),
        FileError::IsDirectory(path) => {
            format!("这是一个目录，无法作为文档打开：{}", path.display())
        }
        FileError::ReadOnly(path) => format!("文件只读，无法保存：{}", path.display()),
        FileError::PermissionDenied { path, .. } => {
            format!("没有访问权限：{}", path.display())
        }
        FileError::InvalidUtf8 {
            path,
            offset,
            error_len,
        } => format!(
            "文件不是有效的 UTF-8：{}（字节偏移 {}，错误长度 {}）",
            path.display(),
            offset,
            error_len.map_or_else(|| "未知".to_owned(), |len| len.to_string())
        ),
        FileError::InvalidPath(path) => format!("路径无效：{}", path.display()),
        FileError::Io { path, source } => {
            format!("文件读写失败：{}（{source}）", path.display())
        }
    }
}

fn save_error_message(error: &SaveError) -> String {
    match error {
        SaveError::NoPath => "当前文档还没有保存路径，请使用“另存为”。".to_owned(),
        SaveError::File(error) => file_error_message(error),
    }
}
