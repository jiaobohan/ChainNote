//! Multi-document tab state for M8.
//!
//! Every [`Tab`] owns a complete [`EditorController`], so document text,
//! history, cursor, search state and `Wysiwyg`/`Source` mode never leak between
//! tabs. The manager also owns the per-tab UI view state, recent files/folders
//! and the close-with-unsaved-changes state machine. It has no Slint or filesystem
//! dependencies beyond the controller/file service used for open/save.

use std::collections::HashSet;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::app::editor_controller::{
    ActionDecision, EditorController, PendingAction, UnsavedChoice, UnsavedResolution, ViewMode,
};
use crate::app::file_service::{FileError, SaveError};
use crate::app::i18n;
use crate::app::platform::paths;
use crate::app::recent_files::{MAX_RECENT_FOLDERS, RecentFiles};
use crate::core::document::Document;

/// Stable identity of a tab during one process lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(u64);

impl TabId {
    /// Numeric value used in recovery snapshot file names.
    pub const fn value(self) -> u64 {
        self.0
    }
}

fn next_tab_id() -> TabId {
    static COUNTER: OnceLock<AtomicU64> = OnceLock::new();
    let counter = COUNTER.get_or_init(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        // Mix in the process id so a quick restart cannot collide with
        // recovery snapshots written by the previous process.
        AtomicU64::new(nanos ^ (u64::from(process::id()) << 32) ^ 1)
    });
    TabId(counter.fetch_add(1, Ordering::Relaxed))
}

/// UI state that must survive tab switches and session restarts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabViewState {
    /// Source-mode `ScrollView.content-y` (zero/negative).
    pub editor_scroll: f32,
    /// Wysiwyg ListView `content-y` (zero/negative).
    pub wysiwyg_scroll: f32,
    pub outline_visible: bool,
}

impl Default for TabViewState {
    fn default() -> Self {
        Self {
            editor_scroll: 0.0,
            wysiwyg_scroll: 0.0,
            outline_visible: false,
        }
    }
}

impl TabViewState {
    /// Clamp restored values from a session file to sane ranges.
    pub fn sanitized(self) -> Self {
        Self {
            editor_scroll: finite_or_zero(self.editor_scroll),
            wysiwyg_scroll: finite_or_zero(self.wysiwyg_scroll),
            outline_visible: self.outline_visible,
        }
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() {
        value.min(0.0)
    } else {
        0.0
    }
}

/// One open document.
#[derive(Debug)]
pub struct Tab {
    id: TabId,
    controller: EditorController,
    view: TabViewState,
    /// User-pinned tab. Locked tabs stay visible when the tab strip overflows,
    /// but they can still be closed normally.
    locked: bool,
    /// One-shot heading fragment requested by a link. It is consumed by the
    /// next UI load and never persisted in the session.
    pending_anchor: Option<String>,
}

impl Tab {
    fn new_untitled() -> Self {
        Self {
            id: next_tab_id(),
            controller: EditorController::new(),
            view: TabViewState::default(),
            locked: false,
            pending_anchor: None,
        }
    }

    pub(crate) fn with_controller(controller: EditorController, view: TabViewState) -> Self {
        Self {
            id: next_tab_id(),
            controller,
            view: view.sanitized(),
            locked: false,
            pending_anchor: None,
        }
    }

    pub const fn id(&self) -> TabId {
        self.id
    }

    /// Whether this tab is pinned to the always-visible tab group.
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Restore the lock flag before the tab is published by the manager.
    /// Runtime changes go through [`TabManager::set_tab_locked`] so an active
    /// close flow cannot be bypassed.
    pub(crate) fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    pub fn controller(&self) -> &EditorController {
        &self.controller
    }

    pub fn view(&self) -> TabViewState {
        self.view
    }

    pub fn set_view(&mut self, view: TabViewState) {
        self.view = view.sanitized();
    }

    /// Record a heading fragment to jump to after the next UI load.
    pub fn set_pending_anchor(&mut self, fragment: String) {
        self.pending_anchor = Some(fragment);
    }

    /// Consume the one-shot heading fragment for this tab.
    pub fn take_pending_anchor(&mut self) -> Option<String> {
        self.pending_anchor.take()
    }

    /// Tab label without the application suffix.
    pub fn title(&self) -> String {
        self.controller.display_title()
    }

    fn is_reusable_untitled(&self) -> bool {
        !self.locked
            && self.controller.path().is_none()
            && !self.controller.is_dirty()
            && self.controller.document().text().is_empty()
    }
}

/// Which close operation a close flow is handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseScope {
    Tab(TabId),
    /// Close a batch of tabs while keeping the window open. The manager keeps
    /// at least one empty Untitled tab after the batch completes.
    Tabs(Vec<TabId>),
    Window,
}

/// Result of advancing a close flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseStep {
    /// The tab is dirty; the UI must show Save/Discard/Cancel.
    Prompt(TabId),
    /// Saving would overwrite a file that changed on disk. The close flow is
    /// kept open so the UI can ask Overwrite / Save As / Cancel.
    ExternalChange(TabId),
    /// Saving needs a path; the UI must show the Save As dialog.
    NeedsSaveAs(TabId),
    /// All decisions are complete. A `Tab` scope removed one tab; `Tabs`
    /// removed the listed tabs and kept the window open; `Window` keeps the
    /// tabs in the manager so they can be persisted as the session.
    Done(CloseScope),
    /// A save failed or the Save As path is already open; the whole close flow
    /// was aborted and the window/tab stays open.
    SaveFailed,
    /// The Save As target is already open in another tab.
    Conflict(PathBuf),
    Cancelled,
    /// Another close flow is already running.
    Busy,
}

#[derive(Debug)]
struct CloseFlow {
    scope: CloseScope,
    current: Option<TabId>,
    resolved: HashSet<TabId>,
}

/// Errors from a tab-aware Save As.
#[derive(Debug, Error)]
pub enum SaveAsError {
    #[error("path is already open in another tab: {0}")]
    Conflict(PathBuf),
    #[error(transparent)]
    Save(#[from] SaveError),
}

/// Report from opening command-line paths.
#[derive(Debug, Default)]
pub struct OpenPathsReport {
    pub opened: Vec<TabId>,
    pub failures: Vec<(PathBuf, FileError)>,
}

/// Multi-tab editor state. The manager dereferences to the active controller
/// so read-only call sites can keep using their existing controller API.
#[derive(Debug)]
pub struct TabManager {
    tabs: Vec<Tab>,
    active: usize,
    recent_files: RecentFiles,
    /// Recently opened folder-sidebar roots. Kept separately from recent files
    /// so the overflow menu can switch the workspace without opening a tab.
    recent_folders: RecentFiles,
    /// Settings-controlled default mode for non-Markdown text documents.
    /// Applied to new tabs/controllers and to auto modes after path changes.
    source_for_non_markdown: bool,
    close: Option<CloseFlow>,
}

impl Default for TabManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TabManager {
    /// Create a manager with one clean Untitled tab.
    pub fn new() -> Self {
        Self::with_source_for_non_markdown(true)
    }

    /// Create a manager with the configured non-Markdown view-mode default.
    ///
    /// The flag only affects new opens and auto modes whose path changes
    /// between Markdown and non-Markdown; it never rewrites the initial
    /// Untitled tab or an existing manual choice.
    pub fn with_source_for_non_markdown(source_for_non_markdown: bool) -> Self {
        let mut tab = Tab::new_untitled();
        tab.controller
            .set_source_for_non_markdown(source_for_non_markdown);
        Self {
            tabs: vec![tab],
            active: 0,
            recent_files: RecentFiles::default(),
            recent_folders: RecentFiles::with_max(std::iter::empty(), MAX_RECENT_FOLDERS),
            source_for_non_markdown,
            close: None,
        }
    }

    /// Build a manager around restored tabs. An empty list becomes one
    /// Untitled tab so the active-controller invariant always holds.
    pub fn from_restored(
        tabs: Vec<Tab>,
        active: usize,
        recent_files: RecentFiles,
        source_for_non_markdown: bool,
    ) -> Self {
        let mut tabs = if tabs.is_empty() {
            vec![Tab::new_untitled()]
        } else {
            tabs
        };
        for tab in &mut tabs {
            tab.controller
                .set_source_for_non_markdown(source_for_non_markdown);
        }
        // Session files may predate the pinned-tab grouping or have been
        // produced by another build; keep locked tabs in a stable prefix so
        // the UI can render one fixed group followed by the scrollable group.
        let active_id = tabs
            .get(active.min(tabs.len().saturating_sub(1)))
            .map(Tab::id);
        tabs.sort_by_key(|tab| !tab.is_locked());
        let active = active_id
            .and_then(|id| tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(0);
        Self {
            tabs,
            active,
            recent_files,
            recent_folders: RecentFiles::with_max(std::iter::empty(), MAX_RECENT_FOLDERS),
            source_for_non_markdown,
            close: None,
        }
    }

    /// Update the configured non-Markdown default for every tab.
    ///
    /// Current modes are intentionally left alone: the setting is a default
    /// for future opens and Markdown↔non-Markdown path changes, not a command
    /// that switches the user's open tabs.
    pub fn set_source_for_non_markdown(&mut self, source_for_non_markdown: bool) {
        self.source_for_non_markdown = source_for_non_markdown;
        for tab in &mut self.tabs {
            tab.controller
                .set_source_for_non_markdown(source_for_non_markdown);
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_id(&self) -> TabId {
        self.tab().id
    }

    pub fn tab(&self) -> &Tab {
        // `tabs` is never empty; every close path restores an Untitled tab.
        &self.tabs[self.active]
    }

    pub fn tab_by_id(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Pin or unpin one tab. Locked tabs move to the stable pinned prefix so
    /// they stay visible when the tab strip overflows; unlocking moves the tab
    /// to the first unlocked position. Returns `false` while a close flow is
    /// running or when the id is unknown/already in the requested state.
    pub fn set_tab_locked(&mut self, id: TabId, locked: bool) -> bool {
        if self.close.is_some() {
            return false;
        }
        let Some(index) = self.tab_index(id) else {
            return false;
        };
        if self.tabs[index].locked == locked {
            return false;
        }
        let active_id = self.active_id();
        self.tabs[index].locked = locked;
        self.tabs.sort_by_key(|tab| !tab.is_locked());
        self.active = self.tab_index(active_id).unwrap_or(0);
        true
    }

    pub fn active(&self) -> &EditorController {
        &self.tab().controller
    }

    pub fn active_mut(&mut self) -> &mut EditorController {
        &mut self.tabs[self.active].controller
    }

    pub fn active_view(&self) -> TabViewState {
        self.tab().view
    }

    pub fn view_for(&self, id: TabId) -> Option<TabViewState> {
        self.tab_by_id(id).map(Tab::view)
    }

    pub fn update_active_view(&mut self, view: TabViewState) {
        self.tabs[self.active].set_view(view);
    }

    /// Attach a one-shot heading fragment to the tab that was just opened or
    /// activated. The next `load_active_tab` consumes it instead of restoring
    /// the saved scroll position.
    pub fn set_pending_anchor(&mut self, id: TabId, fragment: String) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
            tab.set_pending_anchor(fragment);
        }
    }

    /// Take the pending heading fragment for the active tab.
    pub fn take_active_pending_anchor(&mut self) -> Option<String> {
        self.tabs[self.active].take_pending_anchor()
    }

    /// Activate a tab. Returns `false` for out-of-range indices or while a
    /// close flow is running.
    pub fn activate(&mut self, index: usize) -> bool {
        if self.is_closing() {
            return false;
        }
        if index >= self.tabs.len() || index == self.active {
            return false;
        }
        self.active = index;
        self.reset_display_encoding_of_active();
        true
    }

    fn reset_display_encoding_of_active(&mut self) {
        let _ = self.tabs[self.active].controller.reset_display_encoding();
    }

    pub fn activate_id(&mut self, id: TabId) -> bool {
        let Some(index) = self.tab_index(id) else {
            return false;
        };
        self.activate(index)
    }

    /// Move a tab to a new index while keeping the active document identity.
    /// Returns `false` for out-of-range indices, a no-op move, or during close.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if self.is_closing() || from >= self.tabs.len() || to >= self.tabs.len() {
            return false;
        }
        // Locked tabs form an always-visible prefix. Dragging must stay inside
        // the source group so a locked tab cannot silently lose its pin or an
        // unlocked tab cannot jump into the fixed group.
        let locked_count = self.tabs.iter().take_while(|tab| tab.is_locked()).count();
        let to = if from < locked_count {
            to.min(locked_count.saturating_sub(1))
        } else {
            to.max(locked_count)
        };
        if from == to {
            return false;
        }
        let active = self.active_id();
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tab_index(active).unwrap_or(0);
        true
    }

    pub fn next_tab(&mut self) -> bool {
        if self.is_closing() || self.tabs.len() < 2 {
            return false;
        }
        self.active = (self.active + 1) % self.tabs.len();
        self.reset_display_encoding_of_active();
        true
    }

    pub fn previous_tab(&mut self) -> bool {
        if self.is_closing() || self.tabs.len() < 2 {
            return false;
        }
        self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        self.reset_display_encoding_of_active();
        true
    }

    /// Create a new empty tab and activate it.
    pub fn new_tab(&mut self) -> TabId {
        let mut tab = Tab::new_untitled();
        tab.controller
            .set_source_for_non_markdown(self.source_for_non_markdown);
        let id = tab.id;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        id
    }

    /// Open a path in a new tab, or activate the existing tab for that path.
    /// Opening never replaces the active document; a single reusable Untitled
    /// tab is removed once the new tab takes its place.
    pub fn open_in_new_tab(&mut self, path: &Path) -> Result<TabId, FileError> {
        self.open_node_in_new_tab(path, false)
    }

    /// Open a workspace node in a new tab.
    ///
    /// `allow_missing` is reserved for folder nodes whose same-name note does
    /// not exist yet. Only a confirmed `NotFound` becomes a clean, path-bound
    /// empty document; every other read error is returned unchanged so an
    /// invalid-UTF-8 or permission failure can never be overwritten on save.
    /// Virtual notes are not added to the recent-file list until a save
    /// actually creates the file on disk.
    pub fn open_node_in_new_tab(
        &mut self,
        path: &Path,
        allow_missing: bool,
    ) -> Result<TabId, FileError> {
        if let Some(index) = self.find_tab_by_path(path) {
            self.active = index;
            self.reset_display_encoding_of_active();
            return Ok(self.tabs[index].id);
        }
        let mut controller = EditorController::new();
        controller.set_source_for_non_markdown(self.source_for_non_markdown);
        let mut record_recent = true;
        match controller.open_path(path) {
            Ok(()) => {}
            // A broken symlink is also `NotFound`, but creating a virtual note
            // there could replace the link itself. Only a genuinely absent
            // directory entry may become a virtual folder note.
            Err(FileError::NotFound(_))
                if allow_missing
                    && path.symlink_metadata().is_err()
                    && path.parent().is_some_and(Path::is_dir) =>
            {
                controller.open_empty_at(path.to_path_buf());
                record_recent = false;
            }
            Err(error) => return Err(error),
        }
        self.remove_initial_untitled();
        let tab = Tab::with_controller(controller, TabViewState::default());
        let id = tab.id;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        if record_recent {
            self.recent_files.record(path);
        }
        Ok(id)
    }

    /// Open command-line files in order. Duplicate arguments are ignored;
    /// failures are reported and skipped. The first opened file becomes active.
    pub fn open_paths(&mut self, input: &[PathBuf]) -> OpenPathsReport {
        let mut report = OpenPathsReport::default();
        let mut seen = HashSet::new();
        let mut first = None;
        for path in input {
            let key = paths::path_key(path);
            if !seen.insert(key) {
                continue;
            }
            match self.open_in_new_tab(path) {
                Ok(id) => {
                    report.opened.push(id);
                    if first.is_none() {
                        first = Some(id);
                    }
                }
                Err(error) => report.failures.push((path.clone(), error)),
            }
        }
        if let Some(id) = first
            && let Some(index) = self.tab_index(id)
        {
            self.active = index;
        }
        report
    }

    pub fn save_active(&mut self) -> Result<(), SaveError> {
        self.active_mut().save()?;
        self.sync_active_recent();
        Ok(())
    }

    /// Save the active tab even when the file changed on disk.
    ///
    /// Only call this after the user explicitly confirmed overwriting the
    /// external version.
    pub fn save_active_force(&mut self) -> Result<(), SaveError> {
        self.active_mut().save_force()?;
        self.sync_active_recent();
        Ok(())
    }

    fn sync_active_recent(&mut self) {
        let path = self.active().path().map(Path::to_path_buf);
        if let Some(path) = path {
            self.sync_recent_for_path(&path);
        }
    }

    /// Keep the recent list in sync with whether a save left a file behind.
    ///
    /// Saving blank text to a folder note intentionally leaves a virtual,
    /// path-bound document without creating a file; recording a nonexistent
    /// path would make the recent entry fail to open, while an existing entry
    /// must be removed after the note is deleted.
    fn sync_recent_for_path(&mut self, path: &Path) {
        if path.is_file() {
            self.recent_files.record(path);
        } else {
            self.recent_files.remove(path);
        }
    }

    /// Save the active tab under a new path. Rejects a path that is already
    /// open in another tab so two tabs can never point at one file.
    pub fn save_active_as(&mut self, path: &Path) -> Result<(), SaveAsError> {
        if let Some(index) = self.find_tab_by_path(path)
            && index != self.active
        {
            let message = i18n::trf(
                "This path is already open in another tab: {path}",
                &[("path", path.display().to_string())],
            );
            self.active_mut().set_error(message);
            return Err(SaveAsError::Conflict(path.to_path_buf()));
        }
        self.active_mut().save_as(path)?;
        self.sync_recent_for_path(path);
        Ok(())
    }

    /// Restore a crash draft. If the path is already open, replace that tab's
    /// document; otherwise create a new tab. The tab stays dirty.
    pub fn restore_draft(
        &mut self,
        document: Document,
        cursor: usize,
        anchor: usize,
        view_mode: ViewMode,
        view_mode_manual: bool,
        view: TabViewState,
    ) -> TabId {
        let existing = document.path().and_then(|path| self.find_tab_by_path(path));
        if let Some(index) = existing {
            let mut controller = std::mem::take(&mut self.tabs[index].controller);
            controller.adopt_document(document);
            controller.restore_view_mode(view_mode, view_mode_manual);
            controller.jump_to(cursor);
            controller.update_cursor(cursor, anchor);
            self.tabs[index].controller = controller;
            self.tabs[index].view = view.sanitized();
            self.active = index;
            return self.tabs[index].id;
        }
        let mut controller = EditorController::from_document(document);
        controller.set_source_for_non_markdown(self.source_for_non_markdown);
        controller.restore_view_mode(view_mode, view_mode_manual);
        controller.jump_to(cursor);
        controller.update_cursor(cursor, anchor);
        let tab = Tab::with_controller(controller, view);
        let id = tab.id;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        id
    }

    // -- recent files ---------------------------------------------------

    pub fn recent_files(&self) -> &[PathBuf] {
        self.recent_files.paths()
    }

    /// Replace the recent list (loaded from a session during CLI startup).
    pub fn set_recent_files(&mut self, recent_files: RecentFiles) {
        self.recent_files = recent_files;
    }

    pub fn recent_path(&self, index: usize) -> Option<&Path> {
        self.recent_files.paths().get(index).map(PathBuf::as_path)
    }

    pub fn remove_missing_recent(&mut self) -> Vec<PathBuf> {
        self.recent_files.remove_missing()
    }

    pub fn remove_recent(&mut self, path: &Path) {
        self.recent_files.remove(path);
    }

    pub fn clear_recent(&mut self) {
        self.recent_files.clear();
    }

    /// Apply the configured recent-entry limit (M9 settings) to both lists.
    pub fn set_recent_limit(&mut self, max: usize) {
        self.recent_files.set_max(max);
        self.recent_folders.set_max(max);
    }

    // -- recent folders -------------------------------------------------

    pub fn recent_folders(&self) -> &[PathBuf] {
        self.recent_folders.paths()
    }

    /// Replace the recent-folder list loaded from a session.
    pub fn set_recent_folders(&mut self, recent_folders: RecentFiles) {
        self.recent_folders = recent_folders;
    }

    /// Record a folder that opened successfully as the newest workspace.
    pub fn record_recent_folder(&mut self, path: &Path) {
        self.recent_folders.record(path);
    }

    pub fn recent_folder_path(&self, index: usize) -> Option<&Path> {
        self.recent_folders.paths().get(index).map(PathBuf::as_path)
    }

    pub fn remove_missing_recent_folders(&mut self) -> Vec<PathBuf> {
        self.recent_folders.remove_missing_folders()
    }

    pub fn remove_recent_folder(&mut self, path: &Path) {
        self.recent_folders.remove(path);
    }

    pub fn clear_recent_folders(&mut self) {
        self.recent_folders.clear();
    }

    // -- close flow -----------------------------------------------------

    pub fn is_closing(&self) -> bool {
        self.close.is_some()
    }

    /// Start closing one tab, a batch of tabs, or the whole window. Clean tabs
    /// are skipped; the first dirty tab produces a prompt.
    pub fn begin_close(&mut self, scope: CloseScope) -> CloseStep {
        if self.close.is_some() {
            return CloseStep::Busy;
        }
        if let CloseScope::Tab(id) = &scope
            && self.tab_index(*id).is_none()
        {
            return CloseStep::Done(CloseScope::Tab(*id));
        }
        self.close = Some(CloseFlow {
            scope,
            current: None,
            resolved: HashSet::new(),
        });
        self.advance_close()
    }

    /// Close every tab except `id`, keeping `id` open. The window stays open.
    /// Clean tabs are skipped; dirty tabs are prompted in tab order.
    pub fn begin_close_others(&mut self, id: TabId) -> CloseStep {
        let ids = if self.tab_index(id).is_some() {
            self.tabs
                .iter()
                .filter(|tab| tab.id != id)
                .map(Tab::id)
                .collect()
        } else {
            Vec::new()
        };
        self.begin_close(CloseScope::Tabs(ids))
    }

    /// Close every tab to the left of `id`. The target tab and all tabs to
    /// its right stay open, including when the target is not active.
    pub fn begin_close_to_left(&mut self, id: TabId) -> CloseStep {
        let ids = self
            .tab_index(id)
            .map(|index| self.tabs[..index].iter().map(Tab::id).collect())
            .unwrap_or_default();
        self.begin_close(CloseScope::Tabs(ids))
    }

    /// Close every tab to the right of `id`. The target tab and all tabs to
    /// its left stay open, including when the target is not active.
    pub fn begin_close_to_right(&mut self, id: TabId) -> CloseStep {
        let ids = self
            .tab_index(id)
            .map(|index| self.tabs[index + 1..].iter().map(Tab::id).collect())
            .unwrap_or_default();
        self.begin_close(CloseScope::Tabs(ids))
    }

    /// Close all tabs while keeping the window open with one Untitled tab.
    pub fn begin_close_all(&mut self) -> CloseStep {
        let ids = self.tabs.iter().map(Tab::id).collect();
        self.begin_close(CloseScope::Tabs(ids))
    }

    pub fn close_prompted_tab(&self) -> Option<TabId> {
        self.close.as_ref().and_then(|flow| flow.current)
    }

    /// Save the currently prompted tab.
    pub fn close_save(&mut self) -> CloseStep {
        let Some(current) = self.close_prompted_tab() else {
            return CloseStep::Cancelled;
        };
        let Some(index) = self.tab_index(current) else {
            return self.finish_current(current);
        };
        match self.tabs[index]
            .controller
            .resolve_unsaved(UnsavedChoice::Save)
        {
            UnsavedResolution::Continue(_) => self.finish_current(current),
            UnsavedResolution::ExternalChange => CloseStep::ExternalChange(current),
            UnsavedResolution::NeedsSaveAs => CloseStep::NeedsSaveAs(current),
            UnsavedResolution::SaveFailed => {
                self.abort_close();
                CloseStep::SaveFailed
            }
            UnsavedResolution::Cancelled => {
                self.abort_close();
                CloseStep::Cancelled
            }
        }
    }

    /// Save the currently prompted tab after the user confirmed overwriting
    /// external changes.
    pub fn close_save_force(&mut self) -> CloseStep {
        let Some(current) = self.close_prompted_tab() else {
            return CloseStep::Cancelled;
        };
        let Some(index) = self.tab_index(current) else {
            return self.finish_current(current);
        };
        if self.tabs[index].controller.save_force().is_err() {
            self.abort_close();
            return CloseStep::SaveFailed;
        }
        self.finish_current(current)
    }

    /// Complete Save As for the currently prompted tab.
    pub fn close_save_as(&mut self, path: &Path) -> CloseStep {
        let Some(current) = self.close_prompted_tab() else {
            return CloseStep::Cancelled;
        };
        if let Some(index) = self.find_tab_by_path(path)
            && Some(self.tabs[index].id) != Some(current)
        {
            let message = i18n::trf(
                "This path is already open in another tab: {path}",
                &[("path", path.display().to_string())],
            );
            if let Some(tab) = self.tab_index(current) {
                self.tabs[tab].controller.set_error(message);
            }
            self.abort_close();
            return CloseStep::Conflict(path.to_path_buf());
        }
        let Some(index) = self.tab_index(current) else {
            return self.finish_current(current);
        };
        match self.tabs[index].controller.save_as(path) {
            Ok(()) => {}
            Err(SaveError::ExternalChange { .. }) => {
                return CloseStep::ExternalChange(current);
            }
            Err(_) => {
                self.abort_close();
                return CloseStep::SaveFailed;
            }
        }
        self.sync_recent_for_path(path);
        self.finish_current(current)
    }

    /// Discard changes for the currently prompted tab.
    pub fn close_discard(&mut self) -> CloseStep {
        let Some(current) = self.close_prompted_tab() else {
            return CloseStep::Cancelled;
        };
        let Some(index) = self.tab_index(current) else {
            return self.finish_current(current);
        };
        let resolution = self.tabs[index]
            .controller
            .resolve_unsaved(UnsavedChoice::Discard);
        let _ = resolution;
        self.finish_current(current)
    }

    /// Cancel the whole close flow; the window/tab stays open.
    pub fn close_cancel(&mut self) -> CloseStep {
        self.abort_close();
        CloseStep::Cancelled
    }

    fn finish_current(&mut self, id: TabId) -> CloseStep {
        if let Some(flow) = self.close.as_mut() {
            flow.resolved.insert(id);
            flow.current = None;
        }
        self.advance_close()
    }

    fn abort_close(&mut self) {
        self.close = None;
        for tab in &mut self.tabs {
            tab.controller.cancel_pending();
        }
    }

    fn advance_close(&mut self) -> CloseStep {
        let Some(scope) = self.close.as_ref().map(|flow| flow.scope.clone()) else {
            return CloseStep::Cancelled;
        };
        let ids: Vec<TabId> = match &scope {
            CloseScope::Tab(id) => vec![*id],
            CloseScope::Tabs(ids) => ids.clone(),
            CloseScope::Window => self.tabs.iter().map(Tab::id).collect(),
        };
        for id in ids {
            if self
                .close
                .as_ref()
                .is_some_and(|flow| flow.resolved.contains(&id))
            {
                continue;
            }
            let Some(index) = self.tab_index(id) else {
                if let Some(flow) = self.close.as_mut() {
                    flow.resolved.insert(id);
                }
                continue;
            };
            if !self.tabs[index].controller.is_dirty() {
                if let Some(flow) = self.close.as_mut() {
                    flow.resolved.insert(id);
                }
                continue;
            }
            self.active = index;
            self.tabs[index].controller.cancel_pending();
            let decision = self.tabs[index]
                .controller
                .request_action(PendingAction::Close);
            if let Some(flow) = self.close.as_mut() {
                flow.current = Some(id);
            }
            return match decision {
                ActionDecision::NeedsDecision => CloseStep::Prompt(id),
                ActionDecision::Proceed => {
                    if let Some(flow) = self.close.as_mut() {
                        flow.resolved.insert(id);
                    }
                    continue;
                }
            };
        }
        self.finalize_close(scope)
    }

    fn finalize_close(&mut self, scope: CloseScope) -> CloseStep {
        self.close = None;
        for tab in &mut self.tabs {
            tab.controller.cancel_pending();
        }
        match scope {
            CloseScope::Tab(id) => {
                let old_active = self.active_id();
                if let Some(index) = self.tab_index(id) {
                    self.tabs.remove(index);
                    if self.tabs.is_empty() {
                        self.tabs.push(Tab::new_untitled());
                        self.active = 0;
                        // Closing the last tab is a window close.
                        return CloseStep::Done(CloseScope::Window);
                    }
                    if self.active >= self.tabs.len() {
                        self.active = self.tabs.len() - 1;
                    } else if index < self.active {
                        self.active -= 1;
                    }
                }
                if self.active_id() != old_active {
                    self.reset_display_encoding_of_active();
                }
                CloseStep::Done(CloseScope::Tab(id))
            }
            CloseScope::Tabs(ids) => {
                self.remove_tabs(&ids);
                CloseStep::Done(CloseScope::Tabs(ids))
            }
            CloseScope::Window => CloseStep::Done(CloseScope::Window),
        }
    }

    /// Remove a batch of tabs and keep the manager invariant (at least one
    /// tab). If the active tab was removed, prefer the tab at its old position;
    /// otherwise preserve the active document identity.
    fn remove_tabs(&mut self, ids: &[TabId]) {
        if ids.is_empty() {
            return;
        }
        let old_active = self.active;
        let active_id = self.active_id();
        self.tabs.retain(|tab| !ids.contains(&tab.id));
        if self.tabs.is_empty() {
            self.tabs.push(Tab::new_untitled());
            self.active = 0;
        } else if let Some(index) = self.tab_index(active_id) {
            self.active = index;
        } else {
            self.active = old_active.min(self.tabs.len() - 1);
        }
        if self.active_id() != active_id {
            self.reset_display_encoding_of_active();
        }
    }

    // -- helpers --------------------------------------------------------

    pub fn find_tab_by_path(&self, path: &Path) -> Option<usize> {
        let key = paths::path_key(path);
        self.tabs.iter().position(|tab| {
            tab.controller
                .path()
                .is_some_and(|p| paths::path_key(p) == key)
        })
    }

    pub fn find_tab_id_by_path(&self, path: &Path) -> Option<TabId> {
        self.find_tab_by_path(path).map(|index| self.tabs[index].id)
    }

    /// Whether any open tab lives at or below `root`.
    pub fn has_tab_under(&self, root: &Path) -> bool {
        self.tabs.iter().any(|tab| {
            tab.controller
                .path()
                .is_some_and(|path| paths::is_within(path, root))
        })
    }

    /// Paths of open tabs at or below `root` that have unsaved changes.
    pub fn dirty_tabs_under(&self, root: &Path) -> Vec<PathBuf> {
        self.tabs
            .iter()
            .filter(|tab| tab.controller.is_dirty())
            .filter_map(|tab| tab.controller.path())
            .filter(|path| paths::is_within(path, root))
            .map(Path::to_path_buf)
            .collect()
    }

    /// Rebase every open tab and recent-file entry after a rename.
    ///
    /// Document text, history and dirty state stay untouched; only the path
    /// used by subsequent saves changes.
    pub fn rename_paths(&mut self, old_root: &Path, new_root: &Path) {
        for tab in &mut self.tabs {
            let rebased = tab
                .controller
                .path()
                .and_then(|path| paths::rebase_path(path, old_root, new_root));
            if let Some(path) = rebased {
                tab.controller.rename_path(path);
            }
        }
        self.recent_files.rename_paths(old_root, new_root);
        self.recent_folders.rename_paths(old_root, new_root);
    }

    /// Synchronize relative references inside the open tab that moved from
    /// `old_path` to `new_path` during node promotion or demotion.
    ///
    /// Call after [`Self::rename_paths`] so the tab already points at the new
    /// path. Returns whether any destination was rewritten.
    pub fn sync_node_move_references(&mut self, old_path: &Path, new_path: &Path) -> bool {
        let Some(index) = self.find_tab_by_path(new_path) else {
            return false;
        };
        self.tabs[index]
            .controller
            .sync_node_move_references(old_path)
    }

    /// Remove clean tabs at or below `root` after a successful delete.
    ///
    /// Returns the removed tab ids, or the dirty paths that prevented the
    /// operation. The caller must not have changed the filesystem yet when this
    /// returns `Err`; deletion checks dirty tabs before moving the target to the
    /// trash.
    pub fn remove_clean_tabs_under(&mut self, root: &Path) -> Result<Vec<TabId>, Vec<PathBuf>> {
        let dirty: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter(|tab| tab.controller.is_dirty())
            .filter_map(|tab| tab.controller.path())
            .filter(|path| paths::is_within(path, root))
            .map(Path::to_path_buf)
            .collect();
        if !dirty.is_empty() {
            return Err(dirty);
        }
        self.recent_files.remove_paths_under(root);
        self.recent_folders.remove_paths_under(root);

        let indexes: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| {
                tab.controller
                    .path()
                    .is_some_and(|path| paths::is_within(path, root))
                    .then_some(index)
            })
            .collect();
        let old_active = self.active_id();
        let mut removed = Vec::with_capacity(indexes.len());
        for index in indexes.into_iter().rev() {
            let tab = self.tabs.remove(index);
            removed.push(tab.id);
            if self.tabs.is_empty() {
                self.tabs.push(Tab::new_untitled());
                self.active = 0;
            } else if index < self.active {
                self.active -= 1;
            } else if self.active >= self.tabs.len() {
                self.active = self.tabs.len() - 1;
            }
        }
        if self.active_id() != old_active {
            self.reset_display_encoding_of_active();
        }
        removed.reverse();
        Ok(removed)
    }

    fn remove_initial_untitled(&mut self) {
        if self.tabs.len() == 1 && self.tabs[0].is_reusable_untitled() {
            self.tabs.clear();
            self.active = 0;
        }
    }
}

impl Deref for TabManager {
    type Target = EditorController;

    fn deref(&self) -> &Self::Target {
        self.active()
    }
}

impl DerefMut for TabManager {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.active_mut()
    }
}
