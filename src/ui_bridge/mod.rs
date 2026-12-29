//! Slint bridge for the multi-document editor.
//!
//! This module is part of the binary crate, so it may use the generated
//! `AppWindow` type. The controller/tab state stays in the Slint-free library.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use slint::fontique_011::fontique;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc,
    SharedString, Timer, VecModel,
};

use chainnote::app::editor_controller::{
    ActionDecision, ExternalChange, PendingAction, UnsavedChoice, UnsavedResolution, ViewMode,
};
use chainnote::app::file_ops;
use chainnote::app::file_service::{self, DiskVersion, FileError, SaveError};
use chainnote::app::folder_tree::{
    ActiveDirectoryCollapse, FolderActivation, FolderError, FolderRow, FolderTree, RevealStep,
    ScannedDirectory, folder_node_for_document, folder_note_path,
    scan_directory_entries_cancellable, scan_root_directory_cancellable,
};
use chainnote::app::i18n::{self, Language};
use chainnote::app::image_service;
use chainnote::app::node_title;
#[cfg(target_os = "linux")]
use chainnote::app::platform::linux_ime::{
    self as linux_ime, CursorRect, EventQueue as ImeEventQueue, Fcitx5Ime, ImeEvent,
};
use chainnote::app::platform::{
    clipboard as platform_clipboard, file_dialog, fonts, opener, paths, reveal, shortcut,
    window_icon,
};
use chainnote::app::preview;
use chainnote::app::recovery;
use chainnote::app::session::{self, WindowBounds};
use chainnote::app::settings::{self, FolderDisplayMode, Settings, ThemeChoice, WorkspaceSettings};
use chainnote::app::tab_manager::{
    CloseScope, CloseStep, SaveAsError, TabId, TabManager, TabViewState,
};
use chainnote::core::analysis::{
    self, AnalysisCache, DocumentAnalysis, HeadingAnchor, OutlineItem,
};
use chainnote::core::encoding::SourceEncoding;
use chainnote::core::wysiwyg::{BlockStyle, FontMetrics, InlineStyle};

#[cfg(target_os = "linux")]
use crate::ImeCandidate;
use crate::{
    AppWindow, ChildEntry, EditorFontMetrics, FolderEntry, FolderSearchEntry, LinkHeadingEntry,
    MenuHost, OutlineEntry, RecoveryEntry, TabEntry, Theme,
};

mod callbacks;
mod document;
mod editor;
mod external;
mod external_watch;
mod folder;
mod folder_search;
mod image_tab;
mod ime_linux;
mod outline;
mod recovery_ui;
mod search;
mod session_ui;
mod settings_ui;
mod status;
mod tabs;
mod wysiwyg;

use self::callbacks::*;
use self::document::*;
use self::editor::*;
use self::external::*;
use self::external_watch::*;
use self::folder::*;
use self::folder_search::*;
use self::image_tab::*;
#[cfg(target_os = "linux")]
use self::ime_linux::*;
use self::outline::*;
use self::recovery_ui::*;
use self::search::*;
use self::session_ui::*;
use self::settings_ui::*;
use self::status::*;
use self::tabs::*;
/// Rewrap the Wysiwyg layout after the editor width settles.
const WYSIWYG_RESIZE_DEBOUNCE_MS: u64 = 100;
/// M7: outline and word statistics refresh after typing settles.
const DOCUMENT_META_DEBOUNCE_MS: u64 = 200;
/// Number of folder/child rows published into one Slint model page. Scrolling
/// near the end requests the next page instead of freezing a huge model.
const FOLDER_PAGE_ROWS: usize = 256;
/// Analysis cache aligned with the document revision it was built from.
pub(crate) struct AnalysisCacheState {
    key: (u64, u64),
    cache: AnalysisCache,
}
#[derive(Clone)]
pub(crate) struct Shared {
    tabs: Rc<RefCell<TabManager>>,
    /// Decoded pixels and typed failure for the active standalone image tab.
    /// `None` while a text document is active.
    active_image: Rc<RefCell<Option<ActiveImage>>>,
    wysiwyg: Rc<RefCell<wysiwyg::WysiwygState>>,
    outline: Rc<RefCell<Vec<OutlineItem>>>,
    outline_collapsed: Rc<RefCell<HashSet<usize>>>,
    outline_model: Rc<VecModel<OutlineEntry>>,
    /// Whether the published outline model belongs to an outline-capable tab
    /// (Markdown Wysiwyg). Mode and path changes clear or restore the list
    /// without running a new analysis.
    outline_published_available: Rc<Cell<bool>>,
    /// Heading anchors captured when the link dialog opens; the URL field only
    /// filters this list on each edit instead of re-parsing the document.
    link_headings: Rc<RefCell<Vec<HeadingAnchor>>>,
    /// `None` = current document, `Some(path)` = cross-file target.
    link_heading_target: Rc<RefCell<Option<PathBuf>>>,
    link_headings_ready: Rc<Cell<bool>>,
    link_heading_model: Rc<VecModel<LinkHeadingEntry>>,
    /// Inline `[text](...)` destination suggestions while typing in Wysiwyg.
    inline_link_model: Rc<VecModel<LinkHeadingEntry>>,
    /// Cached local Markdown files for the open link dialog. Reset each time
    /// the dialog opens so newly created notes are visible without a restart.
    link_file_candidates: Rc<RefCell<Option<Vec<wysiwyg::FileCandidate>>>>,
    folder: Rc<RefCell<FolderTree>>,
    /// Root of the last closed folder, used by the Reopen toolbar action.
    last_folder: Rc<RefCell<Option<PathBuf>>>,
    folder_model: Rc<VecModel<FolderEntry>>,
    /// Folder-wide content search lifecycle and its parallel result rows.
    folder_search: Rc<RefCell<FolderSearchState>>,
    folder_search_model: Rc<VecModel<FolderSearchEntry>>,
    /// Direct child rows of the active folder document. `children_model` is
    /// the Slint DTO; `children_rows` keeps the paths for click handling.
    children_model: Rc<VecModel<ChildEntry>>,
    children_rows: Rc<RefCell<Vec<FolderRow>>>,
    /// Bounded child-file snippets keyed by content path. Cleared on folder
    /// refresh/save so external edits and newly created notes are re-read.
    preview_cache: Rc<RefCell<HashMap<PathBuf, Option<String>>>>,
    /// Monotonic id for preview invalidations; background results from an
    /// older generation are discarded instead of repopulating stale content.
    preview_generation: Rc<Cell<u64>>,
    /// Paths with a queued or in-flight preview read for the current panel.
    preview_pending: Rc<RefCell<HashSet<PathBuf>>>,
    preview_drain_scheduled: Rc<Cell<bool>>,
    /// Generation and pending-path state for background directory scans.
    folder_scan_generation: Rc<Cell<u64>>,
    folder_scan_pending: Rc<RefCell<HashSet<(PathBuf, FolderScanPurpose)>>>,
    folder_scan_drain_scheduled: Rc<Cell<bool>>,
    /// Reveal targets waiting for a scan of the key directory to finish.
    folder_reveal_waiters: Rc<RefCell<HashMap<PathBuf, Vec<PathBuf>>>>,
    /// Whether the pending find-locate action still waits for reveal.
    folder_locate_pending: Rc<Cell<bool>>,
    /// True while an open/restore root scan is in flight; drives the tree
    /// loading placeholder instead of the empty-folder message.
    folder_loading: Rc<Cell<bool>>,
    /// Number of folder rows currently allowed in the Slint model, plus the
    /// workspace root it belongs to so opening another folder resets paging.
    folder_row_limit: Rc<Cell<usize>>,
    folder_published_root: Rc<RefCell<Option<PathBuf>>>,
    /// Paging state for the right-side direct children panel.
    children_row_limit: Rc<Cell<usize>>,
    children_context_folder: Rc<RefCell<Option<PathBuf>>>,
    /// User preference for the right child nodes panel. The panel is only
    /// visible while this is true and the active document is a folder node.
    children_panel_enabled: Rc<Cell<bool>>,
    /// Last active file key used to avoid rebuilding the folder model on every
    /// cursor-only status refresh.
    folder_active_key: Rc<RefCell<Option<PathBuf>>>,
    /// Row highlighted by the folder context menu; independent of `active`.
    folder_context_key: Rc<RefCell<Option<PathBuf>>>,
    folder_menu_target: Rc<RefCell<Option<FolderMenuTarget>>>,
    /// File-tree node selected by the focused tree. Shortcut keys are only
    /// delivered to the tree FocusScope; this state records their target.
    folder_selection: Rc<RefCell<Option<FolderMenuTarget>>>,
    /// True while a keyboard-initiated tree menu or name/delete dialog is in
    /// progress; closing or completing it returns focus to the tree.
    folder_keyboard_flow: Rc<Cell<bool>>,
    /// In-process file-tree clipboard shared by Copy/Cut/Paste menu actions.
    /// Only paths and the cut/copy intent are stored; the source is revalidated
    /// when pasting and nothing is persisted to session or settings.
    file_clipboard: Rc<RefCell<Option<file_ops::FileClipboard>>>,
    /// System file-list clipboard observed when the internal clipboard was
    /// captured. Comparing it later lets a newer system file-manager copy win
    /// while preserving internal Copy/Cut when the OS clipboard is unchanged.
    os_file_clipboard_snapshot: Rc<RefCell<Option<Vec<PathBuf>>>>,
    pending_folder_name: Rc<RefCell<Option<PendingFolderName>>>,
    pending_folder_delete: Rc<RefCell<Option<PathBuf>>>,
    pending_folder_move: Rc<RefCell<Option<PendingFolderMove>>>,
    folder_drag: Rc<RefCell<Option<FolderDrag>>>,
    external_prompt: Rc<RefCell<Option<ExternalPrompt>>>,
    /// Whether the application window currently has OS focus (updated from
    /// Slint's window activation event). External file events wait while it is
    /// false and retry when focus returns.
    window_active: Rc<Cell<bool>>,
    /// Current-tab OS file watch lifecycle and debounce state.
    external_watch: Rc<RefCell<ExternalWatchState>>,
    /// One-shot shell notice that is not owned by a document tab (for example
    /// a file that cannot be opened). Loading another document or dismissing
    /// the strip clears it.
    transient_error: Rc<RefCell<Option<String>>>,
    /// Short status-bar feedback for a no-op or boundary action. It is not an
    /// error banner and clears automatically after a few seconds.
    status_hint: Rc<RefCell<Option<String>>>,
    status_hint_generation: Rc<Cell<u64>>,
    meta_generation: Rc<Cell<u64>>,
    meta_key: Rc<Cell<Option<(u64, u64)>>>,
    /// Last incremental outline/word-count cache (keyed by document serial and
    /// revision) so local edits do not re-parse the whole document.
    analysis_cache: Rc<RefCell<Option<AnalysisCacheState>>>,
    top_scroll_generation: Rc<Cell<u64>>,
    tab_model: Rc<VecModel<TabEntry>>,
    /// Locked tabs rendered in the fixed, always-visible prefix.
    pinned_tab_model: Rc<VecModel<TabEntry>>,
    /// Tab targeted by the tab context menu; independent of the active tab.
    tab_menu_target: Rc<RefCell<Option<TabId>>>,
    /// Tab whose document is currently laid out in the editor surface.
    /// Closing tabs that leave this tab active keeps its viewport instead of
    /// resetting the editor and restoring it from a 0 ms timer.
    displayed_tab_id: Rc<Cell<Option<TabId>>>,
    /// Last rendered tab title/dirty/active/locked key. Avoids resetting the
    /// tab `VecModel` on every keystroke when nothing visible changed.
    tab_entries_key: Rc<RefCell<Vec<TabEntryKey>>>,
    /// Display strings for recently opened workspace folders, newest first.
    recent_model: Rc<VecModel<SharedString>>,
    /// Static labels of the manual display encodings, index 0 is the
    /// "use detected encoding" item in the UI.
    encoding_model: Rc<VecModel<SharedString>>,
    recovery_model: Rc<VecModel<RecoveryEntry>>,
    recovery_entries: Rc<RefCell<Vec<recovery::StoredSnapshot>>>,
    recovery_generation: Rc<Cell<u64>>,
    recovery_refresh_scheduled: Rc<Cell<bool>>,
    /// Last successfully written recovery revision per tab.
    recovery_saved: Rc<RefCell<HashMap<u64, u64>>>,
    /// Revision currently queued or being written by the recovery worker.
    recovery_pending: Rc<RefCell<HashMap<u64, u64>>>,
    settings: Rc<RefCell<Settings>>,
    /// Measured advances (em ratios) of the configured editor font.
    font_metrics: Rc<Cell<FontMetrics>>,
    /// Whether the default family was replaced by the platform monospace
    /// fallback after the configured font resolved to a proportional face.
    font_fallback_applied: Rc<Cell<bool>>,
    /// Whether the user dismissed the non-monospace font warning.
    font_warning_dismissed: Rc<Cell<bool>>,
    /// Last reported Wysiwyg editor viewport width.
    wysiwyg_viewport_width: Rc<Cell<f32>>,
    wysiwyg_resize_generation: Rc<Cell<u64>>,
    /// Cancels deferred scroll-anchor restores after rewrap.
    wysiwyg_scroll_generation: Rc<Cell<u64>>,
    #[cfg(target_os = "linux")]
    ime: Rc<LinuxImeState>,
}
impl Shared {
    /// Cached analysis for exactly `key`, if the incremental cache is aligned.
    pub(crate) fn analysis_cache_analysis(&self, key: (u64, u64)) -> Option<DocumentAnalysis> {
        let state = self.analysis_cache.borrow();
        let state = state.as_ref()?;
        (state.key == key).then(|| state.cache.analysis())
    }

    /// Install an analysis cache built from the same revision as `key`.
    pub(crate) fn store_analysis_cache(&self, key: (u64, u64), cache: AnalysisCache) {
        *self.analysis_cache.borrow_mut() = Some(AnalysisCacheState { key, cache });
    }

    /// Drop the analysis cache (for example after a document switch).
    pub(crate) fn clear_analysis_cache(&self) {
        *self.analysis_cache.borrow_mut() = None;
    }

    /// Advance the analysis cache through one local edit.
    ///
    /// Returns `true` when the cache was updated. Any mismatch (stale key,
    /// oversized window, unsupported block, parse difference) drops the cache
    /// so the debounced meta pass falls back to a full analysis.
    pub(crate) fn update_analysis_cache_after_edit(
        &self,
        previous_key: (u64, u64),
        new_key: (u64, u64),
        window: Option<chainnote::core::wysiwyg::AnalysisEditWindow>,
    ) -> bool {
        let mut state = self.analysis_cache.borrow_mut();
        let Some(current) = state.as_mut() else {
            return false;
        };
        if current.key != previous_key || previous_key.0 != new_key.0 {
            *state = None;
            return false;
        }
        let Some(window) = window else {
            *state = None;
            return false;
        };
        let doc = chainnote::core::markdown::parse(&window.new_source);
        if !current
            .cache
            .apply_window(window.start, window.old_len, &window.new_source, &doc)
        {
            *state = None;
            return false;
        }
        current.key = new_key;
        true
    }
}
impl Shared {
    fn new(
        tabs: TabManager,
        settings: Settings,
        folder: FolderTree,
        last_folder: Option<PathBuf>,
    ) -> Self {
        Self {
            tabs: Rc::new(RefCell::new(tabs)),
            active_image: Rc::new(RefCell::new(None)),
            wysiwyg: Rc::new(RefCell::new(wysiwyg::WysiwygState::new())),
            outline: Rc::new(RefCell::new(Vec::new())),
            outline_collapsed: Rc::new(RefCell::new(HashSet::new())),
            outline_model: Rc::new(VecModel::<OutlineEntry>::default()),
            outline_published_available: Rc::new(Cell::new(false)),
            link_headings: Rc::new(RefCell::new(Vec::new())),
            link_heading_target: Rc::new(RefCell::new(None)),
            link_headings_ready: Rc::new(Cell::new(false)),
            link_heading_model: Rc::new(VecModel::<LinkHeadingEntry>::default()),
            inline_link_model: Rc::new(VecModel::<LinkHeadingEntry>::default()),
            link_file_candidates: Rc::new(RefCell::new(None)),
            folder: Rc::new(RefCell::new(folder)),
            last_folder: Rc::new(RefCell::new(last_folder)),
            folder_model: Rc::new(VecModel::<FolderEntry>::default()),
            folder_search: Rc::new(RefCell::new(FolderSearchState::default())),
            folder_search_model: Rc::new(VecModel::<FolderSearchEntry>::default()),
            children_model: Rc::new(VecModel::<ChildEntry>::default()),
            children_rows: Rc::new(RefCell::new(Vec::new())),
            preview_cache: Rc::new(RefCell::new(HashMap::new())),
            preview_generation: Rc::new(Cell::new(0)),
            preview_pending: Rc::new(RefCell::new(HashSet::new())),
            preview_drain_scheduled: Rc::new(Cell::new(false)),
            folder_scan_generation: Rc::new(Cell::new(0)),
            folder_scan_pending: Rc::new(RefCell::new(HashSet::new())),
            folder_scan_drain_scheduled: Rc::new(Cell::new(false)),
            folder_reveal_waiters: Rc::new(RefCell::new(HashMap::new())),
            folder_locate_pending: Rc::new(Cell::new(false)),
            folder_loading: Rc::new(Cell::new(false)),
            folder_row_limit: Rc::new(Cell::new(FOLDER_PAGE_ROWS)),
            folder_published_root: Rc::new(RefCell::new(None)),
            children_row_limit: Rc::new(Cell::new(FOLDER_PAGE_ROWS)),
            children_context_folder: Rc::new(RefCell::new(None)),
            children_panel_enabled: Rc::new(Cell::new(false)),
            folder_active_key: Rc::new(RefCell::new(None)),
            folder_context_key: Rc::new(RefCell::new(None)),
            folder_menu_target: Rc::new(RefCell::new(None)),
            folder_selection: Rc::new(RefCell::new(None)),
            folder_keyboard_flow: Rc::new(Cell::new(false)),
            file_clipboard: Rc::new(RefCell::new(None)),
            os_file_clipboard_snapshot: Rc::new(RefCell::new(None)),
            pending_folder_name: Rc::new(RefCell::new(None)),
            pending_folder_delete: Rc::new(RefCell::new(None)),
            pending_folder_move: Rc::new(RefCell::new(None)),
            folder_drag: Rc::new(RefCell::new(None)),
            external_prompt: Rc::new(RefCell::new(None)),
            window_active: Rc::new(Cell::new(true)),
            external_watch: Rc::new(RefCell::new(ExternalWatchState::default())),
            transient_error: Rc::new(RefCell::new(None)),
            status_hint: Rc::new(RefCell::new(None)),
            status_hint_generation: Rc::new(Cell::new(0)),
            meta_generation: Rc::new(Cell::new(0)),
            meta_key: Rc::new(Cell::new(None)),
            analysis_cache: Rc::new(RefCell::new(None)),
            top_scroll_generation: Rc::new(Cell::new(0)),
            tab_model: Rc::new(VecModel::<TabEntry>::default()),
            pinned_tab_model: Rc::new(VecModel::<TabEntry>::default()),
            tab_menu_target: Rc::new(RefCell::new(None)),
            displayed_tab_id: Rc::new(Cell::new(None)),
            tab_entries_key: Rc::new(RefCell::new(Vec::new())),
            recent_model: Rc::new(VecModel::<SharedString>::default()),
            encoding_model: Rc::new(VecModel::<SharedString>::default()),
            recovery_model: Rc::new(VecModel::<RecoveryEntry>::default()),
            recovery_entries: Rc::new(RefCell::new(Vec::new())),
            recovery_generation: Rc::new(Cell::new(0)),
            recovery_refresh_scheduled: Rc::new(Cell::new(false)),
            recovery_saved: Rc::new(RefCell::new(HashMap::new())),
            recovery_pending: Rc::new(RefCell::new(HashMap::new())),
            settings: Rc::new(RefCell::new(settings)),
            font_metrics: Rc::new(Cell::new(FontMetrics::default())),
            font_fallback_applied: Rc::new(Cell::new(false)),
            font_warning_dismissed: Rc::new(Cell::new(false)),
            wysiwyg_viewport_width: Rc::new(Cell::new(0.0)),
            wysiwyg_resize_generation: Rc::new(Cell::new(0)),
            wysiwyg_scroll_generation: Rc::new(Cell::new(0)),
            #[cfg(target_os = "linux")]
            ime: Rc::new(LinuxImeState::new()),
        }
    }

    /// Reserve a generation for a deferred viewport restore.
    ///
    /// `Timer::single_shot` cannot be cancelled directly, so the generation
    /// lets a newer layout pass or an explicit navigation invalidate it.
    fn begin_scroll_restore(&self) -> u64 {
        let generation = self.wysiwyg_scroll_generation.get().wrapping_add(1);
        self.wysiwyg_scroll_generation.set(generation);
        generation
    }

    /// Whether a deferred restore still owns the viewport.
    fn scroll_restore_is_current(&self, generation: u64) -> bool {
        self.wysiwyg_scroll_generation.get() == generation
    }

    /// Take the viewport for a caller-computed scroll target.
    ///
    /// Outline and anchor jumps compute their own destination. Invalidating
    /// earlier restores is required because revealing the target row's
    /// Markdown markers can rewrap it and schedule a deferred return to the
    /// pre-jump section.
    fn claim_viewport(&self) {
        self.wysiwyg_scroll_generation
            .set(self.wysiwyg_scroll_generation.get().wrapping_add(1));
    }
}
/// Windows displays one bitmap as the window icon and resamples it for the
/// 16 px title bar. Assigning the executable's multi-size icon resource keeps
/// that surface at its native resolution. The native window does not exist on
/// the first event-loop iteration, so retry briefly until one attempt succeeds.
fn schedule_window_icon(ui: &AppWindow, attempt: u32) {
    const MAX_ATTEMPTS: u32 = 20;
    const RETRY_DELAY: Duration = Duration::from_millis(50);

    let weak = ui.as_weak();
    Timer::single_shot(RETRY_DELAY, move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let window_handle = ui.window().window_handle();
        if !window_icon::apply(&window_handle) && attempt + 1 < MAX_ATTEMPTS {
            schedule_window_icon(&ui, attempt + 1);
        }
    });
}
pub fn run(initial_paths: Vec<PathBuf>) -> Result<(), slint::PlatformError> {
    // Use the system language for startup errors raised before the settings
    // file can be read; a valid settings file overrides this below.
    i18n::set_language(Settings::default().language.resolve());
    let (profile, settings_warnings) = match settings::load() {
        Ok(Some(loaded)) => (loaded.settings, loaded.warnings),
        Ok(None) => (Settings::default(), Vec::new()),
        Err(error) => (Settings::default(), vec![error.user_message()]),
    };
    let language = profile.language.resolve();
    i18n::set_language(language);

    let ui = AppWindow::new()?;
    // Bundled translations are selected after the first component exists.
    let _ = slint::select_bundled_translation(language.slint_tag());
    // Wayland has no window-icon protocol and X11 panels group windows by app id:
    // the id must match `packaging/linux/chainnote.desktop` so the desktop entry's
    // `Icon=chainnote` is found. Without it the dock falls back to a generic icon.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = slint::set_xdg_app_id("chainnote");
    }
    apply_settings_to_ui(&ui, &profile);

    // Session restore is user-controlled. Disabling it never deletes the
    // session file; the next close simply overwrites it.
    let loaded_session = if profile.session.restore {
        session::load()
    } else {
        Ok(None)
    };
    let (
        mut manager,
        window,
        session_warnings,
        workspace_folder,
        folder_sidebar_visible,
        children_panel_enabled,
        last_workspace_folder,
    ) = if initial_paths.is_empty() {
        match loaded_session {
            Ok(Some(dto)) => {
                let restored = session::restore_with_source_for_non_markdown(
                    &dto,
                    profile.editor.source_for_non_markdown,
                );
                let session::RestoredSession {
                    manager,
                    window,
                    warnings,
                    workspace_folder,
                    folder_sidebar_visible,
                    children_panel_enabled,
                    last_workspace_folder,
                } = restored;
                (
                    manager,
                    window,
                    warnings,
                    workspace_folder,
                    folder_sidebar_visible,
                    children_panel_enabled,
                    last_workspace_folder,
                )
            }
            Ok(None) => (
                TabManager::with_source_for_non_markdown(profile.editor.source_for_non_markdown),
                None,
                Vec::new(),
                None,
                false,
                false,
                None,
            ),
            Err(error) => (
                TabManager::with_source_for_non_markdown(profile.editor.source_for_non_markdown),
                None,
                vec![i18n::trf(
                    "Could not read the previous session; started with an empty document: {error}",
                    &[("error", error.user_message())],
                )],
                None,
                false,
                false,
                None,
            ),
        }
    } else {
        let mut manager =
            TabManager::with_source_for_non_markdown(profile.editor.source_for_non_markdown);
        let mut last_folder = None;
        if let Ok(Some(dto)) = &loaded_session {
            manager.set_recent_files(session::recent_files_from(dto));
            manager.set_recent_folders(session::recent_folders_from(dto));
            last_folder = dto.last_workspace_folder.as_deref().map(PathBuf::from);
        }
        let report = manager.open_paths(&initial_paths);
        let mut warnings = report
            .failures
            .iter()
            .map(|(path, error)| {
                i18n::trf(
                    "Could not open {path}: {error}",
                    &[
                        ("path", path.display().to_string()),
                        ("error", error.user_message()),
                    ],
                )
            })
            .collect::<Vec<_>>();
        if report.opened.is_empty() && !initial_paths.is_empty() {
            warnings.push(
                i18n::tr("No command-line files are available; started with an empty document.")
                    .to_owned(),
            );
        }
        (manager, None, warnings, None, false, false, last_folder)
    };
    let mut warnings = settings_warnings;
    warnings.extend(session_warnings);

    let mut folder = FolderTree::default();
    folder.set_document_mode(profile.workspace.folder_display == FolderDisplayMode::Document);
    folder.set_show_folder_notes(profile.workspace.show_folder_notes);
    let mut folder_restore_warning = None;
    let mut folder_root_pending = None;
    if let Some(path) = workspace_folder {
        match folder.open_lazy(&path) {
            Ok(()) => folder_root_pending = folder.root().map(Path::to_path_buf),
            Err(error) => {
                folder_restore_warning = Some(i18n::trf(
                    "Could not restore the folder sidebar ({path}): {error}",
                    &[
                        ("path", path.display().to_string()),
                        ("error", error.user_message()),
                    ],
                ));
            }
        }
    }
    if folder_root_pending.is_none()
        && let Some(path) = manager.active().path()
    {
        folder.reveal(path);
    }
    let last_folder = folder
        .root()
        .map(Path::to_path_buf)
        .or(last_workspace_folder);
    let folder_open = folder.is_open();
    warnings.extend(folder.take_warnings());
    if let Some(warning) = folder_restore_warning {
        warnings.push(warning);
    }
    // Recent files remain session bookkeeping only; the overflow menu now
    // lists workspace folders. Missing folder roots are still pruned so the
    // menu never offers a dead workspace.
    manager.set_recent_limit(profile.recent.max);
    let missing_folders = manager.remove_missing_recent_folders();
    if !missing_folders.is_empty() {
        warnings.push(i18n::trf(
            "Removed {count} missing paths from recent folders.",
            &[("count", missing_folders.len().to_string())],
        ));
    }
    let shared = Shared::new(manager, profile, folder, last_folder);
    // The child nodes panel is a shell preference, so it survives tab switches
    // and is not reset by the per-tab layout. Restore it before the first
    // folder/panel refresh below.
    shared.children_panel_enabled.set(children_panel_enabled);
    if let Some(window) = window {
        apply_window_bounds(&ui, window);
    }

    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_folder_sidebar_visible(folder_open && folder_sidebar_visible);
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    let encoding_labels: Vec<SharedString> = SourceEncoding::display_encodings()
        .iter()
        .map(|encoding| SharedString::from(encoding.label()))
        .collect();
    shared.encoding_model.set_vec(encoding_labels);
    ui.set_encoding_options(ModelRc::new(shared.encoding_model.clone()));
    ui.set_recovery_items(ModelRc::new(shared.recovery_model.clone()));

    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    install_close_handler(&ui, &shared);
    #[cfg(target_os = "linux")]
    install_linux_ime(&ui, &shared, &ime_timer);
    if let Some(root) = folder_root_pending {
        schedule_folder_scan(&ui, &shared, root, FolderScanPurpose::Restore);
    }

    // The font measurement is evaluated after the first layout pass. Apply it
    // once so the initial Wysiwyg geometry uses the measured advances (the
    // design fallbacks keep the UI usable until then).
    {
        let weak = ui.as_weak();
        let shared = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let measured = ui.get_measured_editor_metrics();
            apply_measured_metrics(&ui, &shared, measured);
            // The first layout pass reports the real editor width; rewrap the
            // initial single-line layout without re-parsing the document.
            // `rewrap` is a no-op when the metrics rebuild already used this
            // width, but it repairs the initial layout when the measurement
            // arrived before the width did.
            let width = ui.get_wysiwyg_viewport_width();
            if width.is_finite() && width > 1.0 {
                shared.wysiwyg_viewport_width.set(width);
            }
            if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
                wysiwyg::rewrap_current(&ui, &shared);
            }
        });
    }
    let debug_preedit = std::env::var("CHAINNOTE_WYSIWYG_PREEDIT").ok();
    if let Some(preview) = debug_preedit.as_ref() {
        ui.set_preedit_preview(preview.as_str().into());
    }

    // The window only exists once the event loop shows it, so upgrade the icon
    // from the executable's multi-size resource on the first iteration.
    // Slint's `Window.icon` stays as the fallback for platforms that read a
    // single bitmap (and for the pre-show frame).
    schedule_window_icon(&ui, 0);

    if !warnings.is_empty() {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_error(warnings.join("；"));
    }
    refresh_tabs(&ui, &shared);
    refresh_recent(&shared);
    refresh_folder(&ui, &shared);
    install_external_watch_ui(&ui, &shared);
    load_active_tab(&ui, &shared);
    show_recovery_if_needed(&ui, &shared);

    // Evidence probe: also install the same text as an inline composition
    // after the initial layout and font metrics have settled.
    if let Some(preview) = debug_preedit {
        let weak = ui.as_weak();
        let shared = shared.clone();
        let delay = std::env::var("CHAINNOTE_WYSIWYG_PREEDIT_DELAY_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(250);
        Timer::single_shot(Duration::from_millis(delay), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if std::env::var("CHAINNOTE_WYSIWYG_PREEDIT_AT")
                .ok()
                .as_deref()
                == Some("first-line-end")
            {
                let end = {
                    let controller = shared.tabs.borrow();
                    controller
                        .document()
                        .text()
                        .find('\n')
                        .unwrap_or_else(|| controller.document().text().len())
                };
                shared.tabs.borrow_mut().update_cursor(end, end);
                wysiwyg::sync_caret(&ui, &shared);
            }
            wysiwyg::start_debug_preedit(&ui, &shared, &preview);
            if let Ok(commit_ms) = std::env::var("CHAINNOTE_WYSIWYG_PREEDIT_COMMIT_MS")
                && let Ok(commit_ms) = commit_ms.parse::<u64>()
            {
                let weak = ui.as_weak();
                let shared = shared.clone();
                Timer::single_shot(Duration::from_millis(commit_ms), move || {
                    let Some(ui) = weak.upgrade() else {
                        return;
                    };
                    wysiwyg::debug_commit_preedit(&ui, &shared, "X");
                });
            }
        });
    }

    let result = ui.run();
    uninstall_external_watch_ui(&shared);
    result
}

fn install_callbacks(ui: &AppWindow, shared: &Shared, ime_timer: &Rc<Timer>) {
    install_folder_callbacks(ui, shared, ime_timer);
    install_folder_search_callbacks(ui, shared);
    install_tabs_callbacks(ui, shared);
    install_document_callbacks(ui, shared);
    install_settings_callbacks(ui, shared);
    install_editor_callbacks(ui, shared, ime_timer);
    ui.invoke_scroll_top();
    wysiwyg::update_tail_padding(ui, shared);
    refresh_ui_status(ui, shared);
}

fn install_close_handler(ui: &AppWindow, shared: &Shared) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else {
            return CloseRequestResponse::KeepWindowShown;
        };
        if request_window_close(&ui, &shared) {
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
}
pub(crate) fn set_clipboard_text(text: &str) {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_text(text);
    }
}
#[cfg(test)]
#[path = "tests/analysis_cache_tests.rs"]
mod analysis_cache_tests;
#[cfg(test)]
#[path = "tests/children_panel_tests.rs"]
mod children_panel_tests;
#[cfg(test)]
#[path = "tests/folder_active_refresh_tests.rs"]
mod folder_active_refresh_tests;
#[cfg(test)]
#[path = "tests/folder_async_tests.rs"]
mod folder_async_tests;
#[cfg(test)]
#[path = "tests/folder_click_scroll_tests.rs"]
mod folder_click_scroll_tests;
#[cfg(test)]
#[path = "tests/folder_clipboard_tests.rs"]
mod folder_clipboard_tests;
#[cfg(test)]
#[path = "tests/folder_demotion_tests.rs"]
mod folder_demotion_tests;
#[cfg(test)]
#[path = "tests/folder_navigation_tests.rs"]
mod folder_navigation_tests;
#[cfg(test)]
#[path = "tests/font_fallback_tests.rs"]
mod font_fallback_tests;
#[cfg(test)]
#[path = "tests/image_insert_path_tests.rs"]
mod image_insert_path_tests;
#[cfg(test)]
#[path = "tests/outline_availability_tests.rs"]
mod outline_availability_tests;
#[cfg(test)]
#[path = "tests/search_escape_tests.rs"]
mod search_escape_tests;
#[cfg(test)]
#[path = "tests/search_open_tests.rs"]
mod search_open_tests;
#[cfg(test)]
#[path = "tests/search_prefill_tests.rs"]
mod search_prefill_tests;
#[cfg(test)]
#[path = "tests/tab_behavior_tests.rs"]
mod tab_behavior_tests;
#[cfg(test)]
#[path = "tests/tab_close_viewport_tests.rs"]
mod tab_close_viewport_tests;
#[cfg(test)]
#[path = "tests/tab_rename_tests.rs"]
mod tab_rename_tests;
#[cfg(test)]
#[path = "tests/tab_strip_tests.rs"]
mod tab_strip_tests;
#[cfg(test)]
#[path = "tests/transient_error_tests.rs"]
mod transient_error_tests;
#[cfg(test)]
#[path = "tests/viewport_ownership_tests.rs"]
mod viewport_ownership_tests;
#[cfg(test)]
#[path = "tests/viewport_stability_tests.rs"]
mod viewport_stability_tests;
