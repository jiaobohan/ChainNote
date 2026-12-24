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
    AppWindow, ChildEntry, EditorFontMetrics, FolderEntry, LinkHeadingEntry, MenuHost,
    OutlineEntry, RecoveryEntry, TabEntry, Theme,
};

mod wysiwyg;

/// Rewrap the Wysiwyg layout after the editor width settles.
const WYSIWYG_RESIZE_DEBOUNCE_MS: u64 = 100;
/// M7: outline and word statistics refresh after typing settles.
const DOCUMENT_META_DEBOUNCE_MS: u64 = 200;
/// Number of folder/child rows published into one Slint model page. Scrolling
/// near the end requests the next page instead of freezing a huge model.
const FOLDER_PAGE_ROWS: usize = 256;

/// Visible fields that require replacing the tab model.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TabEntryKey {
    title: String,
    dirty: bool,
    active: bool,
    locked: bool,
}

/// The file-tree row or blank area that opened the folder context menu.
#[derive(Clone, Debug)]
struct FolderMenuTarget {
    path: PathBuf,
    is_dir: bool,
    is_root: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FolderNameAction {
    CreateFile,
    CreateFolder,
    CreateChild,
    CreateSibling,
    Rename,
}

/// Name-dialog state retained until the user confirms or cancels.
#[derive(Clone, Debug)]
struct PendingFolderName {
    action: FolderNameAction,
    parent: PathBuf,
    old_path: Option<PathBuf>,
    is_dir: bool,
    /// Fixed note suffix for new/renamed notes. `None` means the input is the
    /// complete physical name (folders and attachments).
    suffix: Option<String>,
}

struct FolderNameDialog {
    kind: i32,
    title: String,
    subtitle: String,
    location: String,
    label: String,
    hint: String,
    value: String,
    /// Displayed after the input as a fixed suffix; empty for folders and
    /// attachments.
    suffix: String,
    confirm: String,
}

/// A move confirmed by drag-and-drop and waiting for the user's decision.
#[derive(Clone, Debug)]
struct PendingFolderMove {
    source: PathBuf,
    target_dir: PathBuf,
    is_dir: bool,
}

/// One in-progress folder-tree drag. `checked_target` caches the last hover
/// validation so pointer moves inside the same row do not rescan the target
/// directory on every frame.
#[derive(Clone, Debug)]
struct FolderDrag {
    source: PathBuf,
    is_dir: bool,
    checked_target: Option<PathBuf>,
    target_valid: bool,
}

/// What the external-file-change dialog will do on its primary action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExternalPromptMode {
    /// Dirty document after a tab switch: reload or keep local changes.
    Reload,
    /// Normal Save hit an external change: overwrite or save as.
    Save,
    /// Save triggered by a pending action (New/Open/Quit).
    PendingSave,
    /// Save inside the close-with-unsaved-changes flow.
    CloseSave,
}

#[derive(Clone, Debug)]
struct ExternalPrompt {
    mode: ExternalPromptMode,
}

/// Drop-slot values shared with `ui/app-window.slint`.
const FOLDER_DROP_NONE: i32 = -1;
const FOLDER_DROP_ROOT: i32 = -2;

/// One decoded image shown by a standalone image tab.
///
/// Only the active image is kept: switching tabs drops the previous decoded
/// surface, while the encoded file stays on disk. `disk` is part of the cache
/// key so a metadata change forces a fresh decode instead of showing stale
/// pixels.
#[derive(Clone)]
struct ActiveImage {
    path: PathBuf,
    disk: DiskVersion,
    image: Option<slint::Image>,
    error: Option<String>,
    width: u32,
    height: u32,
    bytes: u64,
}

/// One asynchronous recovery snapshot write.
enum RecoveryJob {
    Save {
        directory: PathBuf,
        snapshot: recovery::RecoverySnapshot,
        revision: u64,
    },
    Flush(mpsc::Sender<()>),
}

static RECOVERY_JOBS: OnceLock<mpsc::Sender<RecoveryJob>> = OnceLock::new();
static RECOVERY_RESULTS: OnceLock<Mutex<Vec<(u64, u64, bool)>>> = OnceLock::new();

/// Lazily start the recovery writer thread.
///
/// Snapshots are built on the UI thread (the text clone is unavoidable), then
/// serialized and written here. A single worker preserves write order; results
/// are drained by the recovery timer so a failed write is retried next tick.
fn recovery_jobs() -> &'static mpsc::Sender<RecoveryJob> {
    RECOVERY_JOBS.get_or_init(|| {
        let results = RECOVERY_RESULTS.get_or_init(|| Mutex::new(Vec::new()));
        let (sender, receiver) = mpsc::channel::<RecoveryJob>();
        let _ = std::thread::Builder::new()
            .name("chainnote-recovery".to_owned())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    match job {
                        RecoveryJob::Save {
                            directory,
                            snapshot,
                            revision,
                        } => {
                            let tab_id = snapshot.tab_id;
                            let ok = recovery::save_snapshot_in(&directory, &snapshot).is_ok();
                            if let Ok(mut results) = results.lock() {
                                results.push((tab_id, revision, ok));
                            }
                        }
                        RecoveryJob::Flush(ack) => {
                            let _ = ack.send(());
                        }
                    }
                }
            });
        sender
    })
}

/// Wait until every queued snapshot write has finished.
///
/// Deletion must not race a queued write, otherwise a closed/saved tab's
/// snapshot could reappear after the worker wakes up.
fn flush_recovery_queue() {
    let Some(sender) = RECOVERY_JOBS.get() else {
        return;
    };
    let (ack, done) = mpsc::channel();
    if sender.send(RecoveryJob::Flush(ack)).is_ok() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
}

fn delete_recovery_snapshot(tab_id: u64) {
    flush_recovery_queue();
    let _ = recovery::delete_for_tab(tab_id);
}

fn clear_recovery_snapshots() {
    flush_recovery_queue();
    let _ = recovery::clear_all();
}

/// One asynchronous child-preview read.
struct PreviewJob {
    generation: u64,
    path: PathBuf,
}

struct PreviewResult {
    generation: u64,
    path: PathBuf,
    preview: Option<String>,
}

static PREVIEW_JOBS: OnceLock<mpsc::Sender<PreviewJob>> = OnceLock::new();
static PREVIEW_RESULTS: OnceLock<Mutex<Vec<PreviewResult>>> = OnceLock::new();

/// Lazily start the child-preview reader thread.
///
/// Previews are pure filesystem reads capped at a small prefix; moving them
/// off the UI thread keeps a folder with many children from blocking tab
/// switches and panel refreshes. Results are drained by a timer on the UI
/// thread and matched by generation so stale reads are ignored.
fn preview_jobs() -> &'static mpsc::Sender<PreviewJob> {
    PREVIEW_JOBS.get_or_init(|| {
        let results = PREVIEW_RESULTS.get_or_init(|| Mutex::new(Vec::new()));
        let (sender, receiver) = mpsc::channel::<PreviewJob>();
        let _ = std::thread::Builder::new()
            .name("chainnote-preview".to_owned())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    let preview = preview::load(&job.path);
                    if let Ok(mut results) = results.lock() {
                        results.push(PreviewResult {
                            generation: job.generation,
                            path: job.path,
                            preview,
                        });
                    }
                }
            });
        sender
    })
}

/// What a background directory scan is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FolderScanPurpose {
    Open,
    Restore,
    Expand,
    Reveal,
    ChildrenPanel,
    Refresh,
}

struct FolderScanJob {
    generation: u64,
    path: PathBuf,
    purpose: FolderScanPurpose,
    show_folder_notes: bool,
    probe_children: bool,
    /// Previously expanded directories to rescan for `Refresh`.
    refresh_targets: Vec<PathBuf>,
    /// Expansion/structural revision when the job was scheduled.
    expected_revision: u64,
}

enum FolderScanOutcome {
    Single(Result<ScannedDirectory, FolderError>),
    Refresh {
        root: Result<ScannedDirectory, FolderError>,
        expanded: Vec<(PathBuf, Result<ScannedDirectory, FolderError>)>,
    },
    Cancelled,
}

static FOLDER_SCAN_ACTIVE_GENERATION: AtomicU64 = AtomicU64::new(0);

struct FolderScanResult {
    generation: u64,
    path: PathBuf,
    purpose: FolderScanPurpose,
    expected_revision: u64,
    outcome: FolderScanOutcome,
}

static FOLDER_SCAN_JOBS: OnceLock<mpsc::Sender<FolderScanJob>> = OnceLock::new();
static FOLDER_SCAN_RESULTS: OnceLock<Mutex<Vec<FolderScanResult>>> = OnceLock::new();

fn run_folder_scan_job(job: FolderScanJob) -> FolderScanResult {
    let generation = job.generation;
    let cancel = || FOLDER_SCAN_ACTIVE_GENERATION.load(Ordering::Relaxed) != generation;
    let outcome = match job.purpose {
        FolderScanPurpose::Open | FolderScanPurpose::Restore => {
            match scan_root_directory_cancellable(
                &job.path,
                job.show_folder_notes,
                job.probe_children,
                &cancel,
            ) {
                Ok(Some(scan)) => FolderScanOutcome::Single(Ok(scan)),
                Ok(None) => FolderScanOutcome::Cancelled,
                Err(error) => FolderScanOutcome::Single(Err(error)),
            }
        }
        FolderScanPurpose::Expand
        | FolderScanPurpose::Reveal
        | FolderScanPurpose::ChildrenPanel => {
            match scan_directory_entries_cancellable(
                &job.path,
                job.show_folder_notes,
                job.probe_children,
                &cancel,
            ) {
                Ok(Some(scan)) => FolderScanOutcome::Single(Ok(scan)),
                Ok(None) => FolderScanOutcome::Cancelled,
                Err(error) => FolderScanOutcome::Single(Err(error)),
            }
        }
        FolderScanPurpose::Refresh => {
            let root = match scan_root_directory_cancellable(
                &job.path,
                job.show_folder_notes,
                job.probe_children,
                &cancel,
            ) {
                Ok(Some(scan)) => Ok(scan),
                Ok(None) => {
                    return FolderScanResult {
                        generation,
                        path: job.path,
                        purpose: job.purpose,
                        expected_revision: job.expected_revision,
                        outcome: FolderScanOutcome::Cancelled,
                    };
                }
                Err(error) => Err(error),
            };
            let expanded = if root.is_ok() {
                let mut scans = Vec::with_capacity(job.refresh_targets.len());
                let mut cancelled = false;
                for path in &job.refresh_targets {
                    match scan_directory_entries_cancellable(
                        path,
                        job.show_folder_notes,
                        job.probe_children,
                        &cancel,
                    ) {
                        Ok(Some(scan)) => scans.push((path.clone(), Ok(scan))),
                        Ok(None) => {
                            cancelled = true;
                            break;
                        }
                        Err(error) => scans.push((path.clone(), Err(error))),
                    }
                }
                if cancelled {
                    return FolderScanResult {
                        generation,
                        path: job.path,
                        purpose: job.purpose,
                        expected_revision: job.expected_revision,
                        outcome: FolderScanOutcome::Cancelled,
                    };
                }
                scans
            } else {
                Vec::new()
            };
            FolderScanOutcome::Refresh { root, expanded }
        }
    };
    FolderScanResult {
        generation,
        path: job.path,
        purpose: job.purpose,
        expected_revision: job.expected_revision,
        outcome,
    }
}

/// Lazily start the directory-scan worker.
///
/// The filesystem walk and document-mode child probes run here so opening a
/// workspace, expanding a folder and loading the child panel never block the
/// UI thread. Results are drained by a timer and applied only when their
/// generation still matches the current tree.
fn folder_scan_jobs() -> &'static mpsc::Sender<FolderScanJob> {
    FOLDER_SCAN_JOBS.get_or_init(|| {
        let results = FOLDER_SCAN_RESULTS.get_or_init(|| Mutex::new(Vec::new()));
        let (sender, receiver) = mpsc::channel::<FolderScanJob>();
        let _ = std::thread::Builder::new()
            .name("chainnote-folder-scan".to_owned())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    let result = run_folder_scan_job(job);
                    if let Ok(mut results) = results.lock() {
                        results.push(result);
                    }
                }
            });
        sender
    })
}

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

#[cfg(target_os = "linux")]
struct LinuxImeState {
    client: RefCell<Option<Fcitx5Ime>>,
    queue: ImeEventQueue,
    timer_running: Cell<bool>,
    last_rect: Cell<Option<CursorRect>>,
    emitting_commit: Cell<bool>,
    focused: Cell<bool>,
    /// fcitx5 has a composition that the editor has not committed/cancelled.
    composing: Cell<bool>,
    last_connect_attempt: Cell<Option<std::time::Instant>>,
    last_key_at: Cell<Option<std::time::Instant>>,
}

#[cfg(target_os = "linux")]
impl LinuxImeState {
    fn new() -> Self {
        Self {
            client: RefCell::new(None),
            queue: std::sync::Arc::new(Mutex::new(std::collections::VecDeque::new())),
            timer_running: Cell::new(false),
            last_rect: Cell::new(None),
            emitting_commit: Cell::new(false),
            focused: Cell::new(false),
            composing: Cell::new(false),
            last_connect_attempt: Cell::new(None),
            last_key_at: Cell::new(None),
        }
    }
}

#[cfg(target_os = "linux")]
fn lock_ime_queue(
    shared: &Shared,
) -> std::sync::MutexGuard<'_, std::collections::VecDeque<ImeEvent>> {
    shared
        .ime
        .queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollTarget {
    Top,
    Caret,
    /// Keep the current viewport instead of resetting to the top.
    KeepViewport,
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

    ui.run()
}

fn install_callbacks(ui: &AppWindow, shared: &Shared, ime_timer: &Rc<Timer>) {
    ui.on_new_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                new_tab(&ui, &shared);
            }
        }
    });

    ui.on_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_action(&ui, &shared, PendingAction::Open);
            }
        }
    });

    ui.on_open_folder_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                choose_workspace_folder(&ui, &shared);
            }
        }
    });

    ui.on_reopen_folder_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                reopen_workspace_folder(&ui, &shared);
            }
        }
    });

    ui.on_folder_row_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                activate_folder_row(&ui, &shared, index);
                focus_folder_tree_if_visible(&ui, &shared);
            }
        }
    });

    ui.on_folder_row_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                toggle_folder_row(&ui, &shared, index);
                focus_folder_tree_if_visible(&ui, &shared);
            }
        }
    });

    ui.on_folder_root_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                open_root_folder_note(&ui, &shared);
                focus_folder_tree_if_visible(&ui, &shared);
            }
        }
    });

    ui.on_folder_empty_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                select_folder_empty_root(&shared);
                focus_folder_tree_if_visible(&ui, &shared);
            }
        }
    });

    ui.on_folder_locate_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                locate_active_folder_node(&ui, &shared);
            }
        }
    });

    ui.on_folder_collapse_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                collapse_active_folder_directory(&ui, &shared);
            }
        }
    });

    ui.on_folder_load_more_requested({
        let shared = shared.clone();
        move || {
            load_more_folder_rows(&shared);
        }
    });

    ui.on_children_panel_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let enabled = !shared.children_panel_enabled.get();
                shared.children_panel_enabled.set(enabled);
                refresh_children_panel(&ui, &shared);
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_children_panel_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shared.children_panel_enabled.set(false);
                refresh_children_panel(&ui, &shared);
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_children_panel_refresh_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                refresh_workspace_folder_async(&ui, &shared);
            }
        }
    });

    ui.on_children_panel_row_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                open_children_panel_row(&ui, &shared, index);
            }
        }
    });

    ui.on_children_panel_create_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                create_child_from_panel(&ui, &shared);
            }
        }
    });

    ui.on_children_load_more_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                load_more_children_rows(&ui, &shared);
            }
        }
    });

    ui.on_folder_refresh_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                refresh_workspace_folder_async(&ui, &shared);
            }
        }
    });

    ui.on_folder_row_context_menu_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index, x, y| {
            if let Some(ui) = weak.upgrade() {
                show_folder_row_menu(&ui, &shared, index, x, y, false);
            }
        }
    });

    ui.on_folder_empty_context_menu_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |x, y| {
            if let Some(ui) = weak.upgrade() {
                show_folder_empty_menu(&ui, &shared, x, y, false);
            }
        }
    });

    ui.on_folder_menu_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift, alt| {
            weak.upgrade().is_some_and(|ui| {
                handle_folder_menu_key_event(&ui, &shared, text.as_str(), control, shift, alt)
            })
        }
    });

    ui.on_folder_menu_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                dismiss_folder_menu(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_open({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_open(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_open_external({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_open_external(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_reveal({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_reveal(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_copy_path({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_copy_path(&ui, &shared, false);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_copy_relative_path({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_copy_path(&ui, &shared, true);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_copy({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_clipboard(&ui, &shared, file_ops::ClipboardAction::Copy);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_cut({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_clipboard(&ui, &shared, file_ops::ClipboardAction::Cut);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_paste({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_paste(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_new_file({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_new(&ui, &shared, FolderNameAction::CreateFile);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_new_folder({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_new(&ui, &shared, FolderNameAction::CreateFolder);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_new_child({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_new(&ui, &shared, FolderNameAction::CreateChild);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_new_sibling({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_new(&ui, &shared, FolderNameAction::CreateSibling);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_rename({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_rename(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_delete({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_delete(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_close_tab({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_close_tab(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_context_refresh({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                folder_context_refresh(&ui, &shared);
                finish_folder_keyboard_flow(&ui, &shared);
            }
        }
    });

    ui.on_folder_name_confirm({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                confirm_folder_name(&ui, &shared);
            }
        }
    });

    ui.on_folder_name_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                cancel_folder_name(&ui, &shared);
            }
        }
    });

    ui.on_folder_delete_confirm({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                confirm_folder_delete(&ui, &shared);
            }
        }
    });

    ui.on_folder_delete_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                cancel_folder_delete(&ui, &shared);
            }
        }
    });

    ui.on_folder_drag_started({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                folder_drag_started(&ui, &shared, index);
            }
        }
    });

    ui.on_folder_drag_moved({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |slot| {
            if let Some(ui) = weak.upgrade() {
                folder_drag_moved(&ui, &shared, slot);
            }
        }
    });

    ui.on_folder_drag_ended({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |slot| {
            if let Some(ui) = weak.upgrade() {
                folder_drag_ended(&ui, &shared, slot);
            }
        }
    });

    ui.on_folder_move_confirm({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                confirm_folder_move(&ui, &shared);
            }
        }
    });

    ui.on_folder_move_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                cancel_folder_move(&ui, &shared);
            }
        }
    });

    ui.on_save_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_current(&ui, &shared);
            }
        }
    });

    ui.on_refresh_document_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                refresh_active_document(&ui, &shared);
            }
        }
    });

    ui.on_save_as_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_as_current(&ui, &shared);
            }
        }
    });

    ui.on_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_close_active_tab(&ui, &shared);
            }
        }
    });

    ui.on_tab_selected({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                select_tab(&ui, &shared, index);
            }
        }
    });

    ui.on_encoding_selected({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |option| {
            if let Some(ui) = weak.upgrade() {
                apply_encoding_choice(&ui, &shared, option);
            }
        }
    });

    ui.on_tabs_viewport_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let active = shared.tabs.borrow().active_index();
            keep_active_tab_visible(&ui, &shared, active);
        }
    });

    ui.on_tabs_wheel_scrolled({
        let weak = ui.as_weak();
        move |delta| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if ui.get_tab_stacking() {
                return;
            }
            let Some(scroll_x) = tab_wheel_target(
                delta,
                ui.get_tabs_scroll_x(),
                ui.get_tabs_visible_width(),
                ui.get_tabs_content_width(),
            ) else {
                return;
            };
            ui.set_tabs_scroll_x(scroll_x);
        }
    });

    ui.on_tab_reorder({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |from, to| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else {
                return;
            };
            dismiss_tab_menu(&ui, &shared);
            if shared.tabs.borrow_mut().move_tab(from, to) {
                refresh_tabs(&ui, &shared);
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_tab_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                request_close_tab_index(&ui, &shared, index);
            }
        }
    });

    ui.on_tab_context_menu_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index, x, y| {
            if let Some(ui) = weak.upgrade() {
                show_tab_menu(&ui, &shared, index, x, y);
            }
        }
    });

    ui.on_tab_context_rename({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_rename(&ui, &shared);
            }
        }
    });

    ui.on_tab_context_toggle_lock({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_toggle_lock(&ui, &shared);
            }
        }
    });

    ui.on_tab_menu_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                dismiss_tab_menu(&ui, &shared);
            }
        }
    });

    ui.on_tab_context_close({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_close(&ui, &shared);
            }
        }
    });

    ui.on_tab_context_close_others({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_close_others(&ui, &shared);
            }
        }
    });

    ui.on_tab_context_close_to_left({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_close_to_left(&ui, &shared);
            }
        }
    });

    ui.on_tab_context_close_to_right({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_close_to_right(&ui, &shared);
            }
        }
    });

    ui.on_tab_context_close_all({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                tab_menu_close_all(&ui, &shared);
            }
        }
    });

    ui.on_recent_folder_selected({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                open_recent_folder(&ui, &shared, index);
            }
        }
    });

    ui.on_recent_folders_clear_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shared.tabs.borrow_mut().clear_recent_folders();
                refresh_recent(&shared);
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_recovery_restore({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                restore_recovery(&ui, &shared, index);
            }
        }
    });

    ui.on_recovery_discard({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                discard_recovery(&ui, &shared, index);
            }
        }
    });

    ui.on_settings_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                open_settings(&ui, &shared);
            }
        }
    });

    ui.on_settings_apply_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                apply_settings_from_ui(&ui, &shared);
            }
        }
    });

    ui.on_settings_cancel_requested({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_settings_visible(false);
                ui.set_settings_language_menu_visible(false);
                ui.set_settings_error("".into());
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_settings_reset_requested({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                reset_settings_dialog(&ui);
            }
        }
    });

    ui.on_editor_metrics_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |measured| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            apply_measured_metrics(&ui, &shared, measured);
        }
    });

    ui.on_font_warning_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            shared.font_warning_dismissed.set(true);
            ui.set_font_warning_visible(false);
            ui.invoke_focus_editor();
        }
    });

    ui.on_undo_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                undo(&ui, &shared);
            }
        }
    });

    ui.on_redo_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                redo(&ui, &shared);
            }
        }
    });

    ui.on_find_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |replace_mode| {
            if let Some(ui) = weak.upgrade() {
                open_search(&ui, &shared, replace_mode);
            }
        }
    });

    ui.on_search_query_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_text| {
            if let Some(ui) = weak.upgrade() {
                apply_search_query(&ui, &shared);
            }
        }
    });

    ui.on_search_options_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_case_sensitive, _whole_word| {
            if let Some(ui) = weak.upgrade() {
                apply_search_query(&ui, &shared);
                ui.invoke_focus_search_input();
            }
        }
    });

    ui.on_search_next_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |backwards| {
            if let Some(ui) = weak.upgrade() {
                step_search(&ui, &shared, backwards);
                ui.invoke_focus_search_input();
            }
        }
    });

    ui.on_search_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                close_search(&ui, &shared);
            }
        }
    });

    ui.on_replace_current_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                replace_current(&ui, &shared);
            }
        }
    });

    ui.on_replace_all_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                replace_all(&ui, &shared);
            }
        }
    });

    ui.on_link_open_confirmed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_link_visible(false);
            let url = shared.tabs.borrow_mut().take_pending_link();
            if let Some(url) = url
                && let Err(error) = opener::open_external(&url)
            {
                shared.tabs.borrow_mut().set_error(error.user_message());
            }
            ui.invoke_focus_editor();
            refresh_ui_status(&ui, &shared);
        }
    });

    ui.on_wysiwyg_viewport_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |height| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !height.is_finite() || height <= 1.0 {
                return;
            }
            // Height changes arrive during layout (window resize, search bar,
            // child nodes panel). Defer the model edit until after the pass
            // so the `ListView` is not mutated while it computes its viewport.
            let weak = ui.as_weak();
            let shared = shared.clone();
            Timer::single_shot(Duration::from_millis(0), move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                wysiwyg::update_tail_padding(&ui, &shared);
            });
        }
    });

    ui.on_wysiwyg_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |width| {
            let Some(_ui) = weak.upgrade() else {
                return;
            };
            let width = width.max(0.0);
            if !width.is_finite() || width <= 1.0 {
                return;
            }
            let previous = shared.wysiwyg_viewport_width.replace(width);
            if !shared.settings.borrow().editor.word_wrap {
                return;
            }
            if (previous - width).abs() < 0.5 {
                return;
            }
            let generation = shared.wysiwyg_resize_generation.get().wrapping_add(1);
            shared.wysiwyg_resize_generation.set(generation);
            let weak = weak.clone();
            let shared = shared.clone();
            Timer::single_shot(
                Duration::from_millis(WYSIWYG_RESIZE_DEBOUNCE_MS),
                move || {
                    if shared.wysiwyg_resize_generation.get() != generation {
                        return;
                    }
                    let Some(ui) = weak.upgrade() else {
                        return;
                    };
                    let width = shared.wysiwyg_viewport_width.get();
                    wysiwyg::rewrap(&ui, &shared, Some(width));
                },
            );
        }
    });

    ui.on_link_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            shared.tabs.borrow_mut().cancel_pending_link();
            ui.set_link_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(&ui, &shared);
        }
    });

    ui.on_search_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            search_key(&ui, &shared, text.as_str(), control, shift)
        }
    });

    ui.on_replace_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            replace_key(&ui, &shared, text.as_str(), control, shift)
        }
    });

    ui.on_error_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                dismiss_all_errors(&shared);
                ui.invoke_focus_editor();
                refresh_ui_status(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_save({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_save(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_discard({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_discard(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_cancel(&ui, &shared);
            }
        }
    });

    ui.on_external_primary({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_external_primary(&ui, &shared);
            }
        }
    });

    ui.on_external_secondary({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_external_secondary(&ui, &shared);
            }
        }
    });

    ui.on_external_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_external_cancel(&ui, &shared);
            }
        }
    });

    ui.on_mode_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_mode(&ui, &shared);
            }
        }
    });

    ui.on_read_only_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                // The checkable button flips the bound property before invoking
                // this callback; apply that value to the controller.
                let read_only = ui.get_read_only();
                wysiwyg::apply_read_only(&ui, &shared, read_only);
            }
        }
    });

    ui.on_format_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |style| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            use chainnote::core::wysiwyg::InlineStyle;
            let style = match style.as_str() {
                "bold" => InlineStyle::Bold,
                "italic" => InlineStyle::Italic,
                "strike" => InlineStyle::Strikethrough,
                "code" => InlineStyle::Code,
                _ => return,
            };
            wysiwyg::toggle_format(&ui, &shared, style);
        }
    });

    ui.on_outline_item_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                jump_to_outline(&ui, &shared, index);
            }
        }
    });

    ui.on_outline_toggle_child({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |source_index| {
            if let Some(ui) = weak.upgrade() {
                toggle_outline_item(&ui, &shared, source_index);
            }
        }
    });

    ui.on_block_format_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |style| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let style = match style.as_str() {
                "ul" => BlockStyle::UnorderedList,
                "ol" => BlockStyle::OrderedList,
                "task" => BlockStyle::TaskList,
                "quote" => BlockStyle::Quote,
                "fence" => BlockStyle::CodeFence,
                "h1" => BlockStyle::Heading(1),
                "h2" => BlockStyle::Heading(2),
                "h3" => BlockStyle::Heading(3),
                "h4" => BlockStyle::Heading(4),
                "h5" => BlockStyle::Heading(5),
                "h6" => BlockStyle::Heading(6),
                "indent" => {
                    apply_indent(&ui, &shared, false);
                    return;
                }
                "outdent" => {
                    apply_indent(&ui, &shared, true);
                    return;
                }
                _ => return,
            };
            apply_block_style(&ui, &shared, style);
        }
    });

    ui.on_link_edit_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::prepare_link_edit(&ui, &shared);
            }
        }
    });

    ui.on_link_edit_confirm({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::confirm_link_edit(&ui, &shared);
            }
        }
    });

    ui.on_link_edit_cancel({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::cancel_link_edit(&ui);
            }
        }
    });

    ui.on_link_heading_move({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |delta| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::move_link_heading(&ui, &shared, delta);
            }
        }
    });

    ui.on_link_heading_chosen({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::choose_link_heading(&ui, &shared, index);
            }
        }
    });

    ui.on_link_url_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::refresh_link_heading_suggestions(&ui, &shared, text.as_str());
            }
        }
    });

    ui.on_inline_link_suggestion_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::apply_inline_link_completion(&ui, &shared, index);
            }
        }
    });

    ui.on_row_pointer({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y, shift, control| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::handle_row_pointer(&ui, &shared, row, x, y, shift, control);
            }
        }
    });

    ui.on_editor_pane_pointer({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |y, shift, control| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::handle_pane_pointer(&ui, &shared, y, shift, control);
            }
        }
    });

    ui.on_task_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::toggle_task_at_visual(&ui, &shared, row);
            }
        }
    });

    ui.on_footnote_definition_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |visual| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::footnote_definition_clicked(&ui, &shared, visual);
            }
        }
    });

    ui.on_row_drag({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_drag(&ui, &shared, row, x, y);
            }
        }
    });

    ui.on_selection_drag_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |x, y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_selection_drag_viewport(&ui, &shared, x, y);
            }
        }
    });

    ui.on_row_hover({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_hover(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_hover_exit({
        let weak = ui.as_weak();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_hover_exit(&ui, row);
            }
        }
    });

    ui.on_row_release({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_release(&ui, &shared);
            }
        }
    });

    ui.on_row_double_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_double_click(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_middle_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_middle_click(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_context_menu_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, window_x, window_y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_context_menu(&ui, &shared, row, x, window_x, window_y);
            }
        }
    });

    // A menu backdrop covers the window so an outside left click can dismiss
    // it. Right clicks on that backdrop (or on a menu row) are routed here so
    // the menu can close and the press can be replayed against the content
    // underneath instead of being swallowed.
    ui.global::<MenuHost>().on_retarget({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |x, y| {
            if let Some(ui) = weak.upgrade() {
                retarget_open_menu(&ui, &shared, x, y);
            }
        }
    });

    ui.on_copy_markdown_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_markdown_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_copy_plain_text_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_plain_text(&ui, &shared);
            }
        }
    });

    ui.on_context_cut_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::cut_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_paste_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::paste_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_select_all_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::select_all_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_find_selected_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                find_selected_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_insert_image_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_image_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_insert_table_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_table_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_open_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::open_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_refresh_image_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::refresh_image_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_copy_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_edit_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::edit_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_remove_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::remove_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_insert_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_table_row_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_insert_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_table_column_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_delete_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_row_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_delete_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_column_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_select_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::select_table_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_task_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::toggle_context_task(&ui, &shared);
            }
        }
    });

    ui.on_table_add_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::add_table_row(&ui, &shared, row);
            }
        }
    });

    ui.on_table_add_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::add_table_column(&ui, &shared, row);
            }
        }
    });

    ui.on_table_delete_row_at_cursor_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_row_at_cursor(&ui, &shared);
            }
        }
    });

    ui.on_table_delete_column_at_cursor_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_column_at_cursor(&ui, &shared);
            }
        }
    });

    ui.on_editor_key({
        let weak = ui.as_weak();
        let shared = shared.clone();
        let ime_timer = ime_timer.clone();
        move |text, control, shift, alt| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            handle_editor_key_event(&ui, &shared, &ime_timer, text.as_str(), control, shift, alt)
        }
    });

    ui.on_folder_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        let ime_timer = ime_timer.clone();
        move |text, control, shift, alt| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            handle_folder_tree_key_event(
                &ui,
                &shared,
                &ime_timer,
                text.as_str(),
                control,
                shift,
                alt,
            )
        }
    });

    ui.on_hidden_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() {
                return;
            }
            wysiwyg::handle_hidden_edited(&ui, &shared, text.as_str());
        }
    });

    ui.on_hidden_preedit_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() {
                return;
            }
            wysiwyg::handle_hidden_preedit(&ui, &shared, text.as_str());
        }
    });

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

#[cfg(target_os = "linux")]
fn install_linux_ime(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) {
    // X11 has a working XIM path through winit; the client-side bridge is only
    // needed on Wayland, where KWin requires an extra virtual-keyboard backend
    // before it forwards `zwp_text_input_v3`.
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        return;
    }
    // Do not add a competing input context when KWin (or another compositor)
    // already forwards text input to the session input method.
    if !linux_ime::bridge_needed() {
        return;
    }
    linux_ime_try_connect(shared);

    ui.on_editor_key_released({
        let shared = shared.clone();
        move |text, control, shift, alt| {
            linux_ime_release_key(&shared, text.as_str(), control, shift, alt);
        }
    });

    ui.on_hidden_focus_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        let timer = timer.clone();
        move |focused| {
            if focused {
                // Focus is claimed by the first key event: that proves the
                // window is active and avoids stealing fcitx5 from the
                // previously focused application at startup.
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            linux_ime_blur(&ui, &shared, &timer);
        }
    });

    ui.on_ime_cursor_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |x, y, width, height| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            linux_ime_set_cursor(&ui, &shared, x, y, width, height);
        }
    });

    ui.on_ime_candidate_clicked({
        let shared = shared.clone();
        move |index| {
            if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
                client.select_candidate(index);
            }
        }
    });
}

#[cfg(target_os = "linux")]
fn linux_ime_try_connect(shared: &Shared) {
    if shared.ime.client.borrow().is_some() {
        return;
    }
    let now = std::time::Instant::now();
    if let Some(last) = shared.ime.last_connect_attempt.get()
        && now.duration_since(last) < Duration::from_secs(2)
    {
        return;
    }
    shared.ime.last_connect_attempt.set(Some(now));
    if let Some(client) = Fcitx5Ime::connect(shared.ime.queue.clone()) {
        *shared.ime.client.borrow_mut() = Some(client);
    }
}

#[cfg(target_os = "linux")]
fn linux_ime_process_key(
    ui: &AppWindow,
    shared: &Shared,
    timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    let Some(event) = linux_ime::key_event(text, control, shift, alt, false) else {
        return false;
    };
    if !shared.ime.focused.get() && !linux_ime_focus(ui, shared, timer) {
        return false;
    }
    shared.ime.last_key_at.set(Some(std::time::Instant::now()));
    if !shared.ime.timer_running.get() {
        arm_linux_ime_timer(ui, shared, timer);
    }
    let mut slot = shared.ime.client.borrow_mut();
    let Some(client) = slot.as_mut() else {
        return false;
    };
    if shared.ime.composing.get() && !shared.wysiwyg.borrow().preedit_active() {
        // The editor cancelled the visible composition (pointer click, mode
        // switch, rebuild) without a commit; drop the stale fcitx5 state so
        // this key starts a new composition at the current caret.
        client.reset();
        shared.ime.composing.set(false);
    }
    let consumed = client.process_key(event);
    if !client.is_focused() {
        shared.ime.focused.set(false);
    }
    consumed
}

#[cfg(target_os = "linux")]
fn linux_ime_focus(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) -> bool {
    linux_ime_try_connect(shared);
    let mut slot = shared.ime.client.borrow_mut();
    let Some(client) = slot.as_mut() else {
        return false;
    };
    if let Some(rect) = shared.ime.last_rect.get() {
        client.set_cursor_rect(rect);
    }
    // `State` belongs to the previously focused application. Do not turn the
    // input method back on when the user explicitly disabled it there.
    let activate = client.state() != Some(1);
    if !client.focus_in(activate) {
        *slot = None;
        return false;
    }
    shared.ime.focused.set(true);
    arm_linux_ime_timer(ui, shared, timer);
    true
}

#[cfg(target_os = "linux")]
fn arm_linux_ime_timer(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) {
    if shared.ime.timer_running.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    let timer_weak = Rc::downgrade(timer);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if lock_ime_queue(&shared).is_empty() {
                let idle = shared
                    .ime
                    .last_key_at
                    .get()
                    .is_none_or(|at| at.elapsed() >= Duration::from_millis(750));
                let composing = shared.wysiwyg.borrow().preedit_active();
                if !shared.ime.focused.get() || (idle && !composing) {
                    if let Some(timer) = timer_weak.upgrade() {
                        timer.stop();
                    }
                    shared.ime.timer_running.set(false);
                    return;
                }
            }
            linux_ime_drain(&ui, &shared);
        },
    );
}

#[cfg(target_os = "linux")]
fn linux_ime_blur(ui: &AppWindow, shared: &Shared, timer: &Rc<Timer>) {
    if !shared.ime.focused.replace(false) {
        return;
    }
    timer.stop();
    shared.ime.timer_running.set(false);
    if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
        client.focus_out();
    }
    lock_ime_queue(shared).clear();
    shared.ime.composing.set(false);
    wysiwyg::handle_client_ime_preedit(ui, shared, "");
    linux_ime_show_candidates(ui, &[], -1);
}

#[cfg(target_os = "linux")]
fn linux_ime_set_cursor(ui: &AppWindow, shared: &Shared, x: f32, y: f32, width: f32, height: f32) {
    let rect = CursorRect {
        x,
        y,
        width: width.max(1.0),
        height: height.max(1.0),
        scale: ui.window().scale_factor(),
    };
    if let Some(last) = shared.ime.last_rect.get()
        && (last.x - rect.x).abs() < 0.5
        && (last.y - rect.y).abs() < 0.5
        && (last.width - rect.width).abs() < 0.5
        && (last.height - rect.height).abs() < 0.5
        && (last.scale - rect.scale).abs() < 0.01
    {
        return;
    }
    shared.ime.last_rect.set(Some(rect));
    if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
        client.set_cursor_rect(rect);
    }
}

#[cfg(target_os = "linux")]
fn linux_ime_release_key(shared: &Shared, text: &str, control: bool, shift: bool, alt: bool) {
    if !shared.ime.focused.get() {
        return;
    }
    let Some(event) = linux_ime::key_event(text, control, shift, alt, true) else {
        return;
    };
    let mut slot = shared.ime.client.borrow_mut();
    if let Some(client) = slot.as_mut() {
        let _ = client.process_key(event);
        if !client.is_focused() {
            shared.ime.focused.set(false);
        }
    }
}

#[cfg(target_os = "linux")]
fn linux_ime_drain(ui: &AppWindow, shared: &Shared) {
    let events: Vec<ImeEvent> = {
        let mut queue = lock_ime_queue(shared);
        queue.drain(..).collect()
    };
    for event in events {
        match event {
            ImeEvent::Preedit(text) => {
                shared.ime.composing.set(!text.is_empty());
                if text.is_empty() {
                    linux_ime_show_candidates(ui, &[], -1);
                }
                wysiwyg::handle_client_ime_preedit(ui, shared, &text);
            }
            ImeEvent::Commit(text) => {
                shared.ime.composing.set(false);
                linux_ime_show_candidates(ui, &[], -1);
                if text.is_empty() {
                    continue;
                }
                if text.contains('\n') || text.chars().any(|ch| ch.is_control()) {
                    // The hidden input only accepts one line at a time; apply
                    // multi-line commits through the regular editor path.
                    wysiwyg::apply_client_ime_commit(ui, shared, &text);
                } else {
                    // Insert through Slint's hidden input so the existing
                    // `edited` pipeline applies the commit with its selection,
                    // table and preview handling.
                    shared.ime.emitting_commit.set(true);
                    ui.window()
                        .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
                    shared.ime.emitting_commit.set(false);
                }
            }
            ImeEvent::Delete { .. } => {
                // fcitx5's pinyin commits are self-contained. Surrounding-text
                // deletion is not advertised beyond the negotiated minimum.
            }
            ImeEvent::Candidates { items, cursor } => {
                linux_ime_show_candidates(ui, &items, cursor);
            }
            ImeEvent::FocusLost => {
                shared.ime.focused.set(false);
                shared.ime.composing.set(false);
                wysiwyg::handle_client_ime_preedit(ui, shared, "");
                linux_ime_show_candidates(ui, &[], -1);
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn linux_ime_show_candidates(ui: &AppWindow, items: &[(String, String)], cursor: i32) {
    if items.is_empty() {
        ui.set_ime_candidates(ModelRc::new(VecModel::<ImeCandidate>::default()));
        ui.set_ime_candidate_cursor(-1);
        return;
    }
    let entries: Vec<ImeCandidate> = items
        .iter()
        .map(|(label, text)| ImeCandidate {
            label: label.as_str().into(),
            text: text.as_str().into(),
        })
        .collect();
    ui.set_ime_candidates(ModelRc::new(VecModel::from(entries)));
    ui.set_ime_candidate_cursor(cursor.clamp(-1, items.len() as i32 - 1));
}

/// Whether an external-change dialog currently owns the interaction.
fn external_prompt_active(shared: &Shared) -> bool {
    shared.external_prompt.borrow().is_some()
}

fn request_window_close(ui: &AppWindow, shared: &Shared) -> bool {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return false;
    }
    dismiss_tab_menu(ui, shared);
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close(CloseScope::Window);
    handle_close_step(ui, shared, step)
}

fn request_close_active_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    let id = shared.tabs.borrow().active_id();
    request_close_tab_id(ui, shared, id);
}

fn request_close_tab_id(ui: &AppWindow, shared: &Shared, id: TabId) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    dismiss_tab_menu(ui, shared);
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close(CloseScope::Tab(id));
    handle_close_step(ui, shared, step);
}

/// Apply a close-flow step. Returns `true` only when the window should hide.
fn handle_close_step(ui: &AppWindow, shared: &Shared, step: CloseStep) -> bool {
    dismiss_tab_menu(ui, shared);
    cleanup_clean_tab_snapshots(shared);
    match step {
        CloseStep::Prompt(_) => {
            load_active_tab_keep_layout(ui, shared);
            show_unsaved(ui, shared, PendingAction::Close);
            false
        }
        CloseStep::ExternalChange(_) => {
            ui.set_unsaved_visible(false);
            show_save_prompt(ui, shared, ExternalPromptMode::CloseSave);
            false
        }
        CloseStep::NeedsSaveAs(_) => {
            let Some(path) = choose_save_path(ui, shared) else {
                let step = shared.tabs.borrow_mut().close_cancel();
                return handle_close_step(ui, shared, step);
            };
            let step = shared.tabs.borrow_mut().close_save_as(&path);
            handle_close_step(ui, shared, step)
        }
        CloseStep::Done(scope) => {
            ui.set_unsaved_visible(false);
            match scope {
                CloseScope::Tab(id) => {
                    delete_recovery_snapshot(id.value());
                    let conflict = prepare_active_disk(shared);
                    reload_after_close(ui, shared);
                    if let Some(change) = conflict {
                        show_reload_prompt(ui, shared, change);
                    }
                    refresh_ui_status(ui, shared);
                    ui.invoke_focus_editor();
                    false
                }
                CloseScope::Tabs(ids) => {
                    for id in ids {
                        delete_recovery_snapshot(id.value());
                    }
                    let conflict = prepare_active_disk(shared);
                    reload_after_close(ui, shared);
                    if let Some(change) = conflict {
                        show_reload_prompt(ui, shared, change);
                    }
                    refresh_ui_status(ui, shared);
                    ui.invoke_focus_editor();
                    false
                }
                CloseScope::Window => {
                    save_session(ui, shared);
                    clear_recovery_snapshots();
                    shared.recovery_entries.borrow_mut().clear();
                    refresh_recovery(ui, shared);
                    ui.set_recovery_visible(false);
                    let _ = ui.hide();
                    true
                }
            }
        }
        CloseStep::SaveFailed | CloseStep::Conflict(_) | CloseStep::Cancelled => {
            ui.set_unsaved_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
            false
        }
        CloseStep::Busy => false,
    }
}

fn cleanup_clean_tab_snapshots(shared: &Shared) {
    let clean_ids: Vec<u64> = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .filter(|tab| !tab.controller().is_dirty())
        .map(|tab| tab.id().value())
        .collect();
    for id in clean_ids {
        delete_recovery_snapshot(id);
    }
}

/// Apply a measurement reported by the hidden Slint `Text` probes.
///
/// Returns true when the advances changed and the Wysiwyg layout was rebuilt.
/// Measurements that are still zero/unsettled are ignored so the design
/// fallbacks stay in place until Slint has laid out the probe texts.
fn apply_measured_metrics(ui: &AppWindow, shared: &Shared, measured: EditorFontMetrics) -> bool {
    if !measured.size.is_finite()
        || measured.size <= 1.0
        || !measured.advance.is_finite()
        || measured.advance <= 1.0
        || !measured.descent.is_finite()
        || !measured.line_box.is_finite()
    {
        return false;
    }
    let mut metrics = FontMetrics::from_advances(
        measured.size,
        [
            measured.advance,
            measured.space,
            measured.narrow,
            measured.wide,
            measured.enclosed,
            measured.emoji,
            measured.zwj,
            measured.flag,
            measured.vs16,
        ],
    );
    metrics.ascent = measured.ascent / measured.size;
    metrics.descent = measured.descent / measured.size;
    metrics.line_box = measured.line_box / measured.size;
    metrics.x_height = measured.x_height / measured.size;
    metrics.cap_height = measured.cap_height / measured.size;
    let metrics = metrics.sanitized();
    // Opt-in probe used by the W2 GUI font-metric evidence script.
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "font_metrics size={:.3} ascent={:.3} descent={:.3} box={:.3} line_box={:.3} x_height={:.3} cap_height={:.3} advance={:.3} space={:.3} narrow={:.3} wide={:.3} emoji={:.3} zwj={:.3} flag={:.3} vs16={:.3} -> {:?}",
            measured.size,
            measured.ascent,
            measured.descent,
            metrics.caret_box() * measured.size,
            measured.line_box,
            measured.x_height,
            measured.cap_height,
            measured.advance,
            measured.space,
            measured.narrow,
            measured.wide,
            measured.emoji,
            measured.zwj,
            measured.flag,
            measured.vs16,
            metrics
        );
    }
    let previous = shared.font_metrics.replace(metrics);
    if apply_default_font_fallback(ui, shared, &metrics) {
        // The fallback changes the hidden probes; wait for their next
        // measurement instead of rebuilding the layout with the proportional
        // metrics that triggered the fallback.
        return false;
    }
    refresh_font_warning(ui, shared, &metrics);
    // Both modes use the measured advances for their row geometry. Rebuilding
    // only Wysiwyg left Source on the design fallback metrics, so the painted
    // glyphs and the caret drifted apart along the line (most visible on CJK
    // text because the first frame is built before Slint reports the probe).
    if metrics.differs(&previous) {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
        true
    } else {
        false
    }
}

/// Swap the configured default family for the platform monospace face when the
/// former resolves to a proportional font.
///
/// The default family is a stylistic choice that may not be installed. Slint
/// then falls back to the platform UI font, and WYSIWYG hit-testing/selection
/// geometry (which assumes a monospace grid) drifts several characters away
/// from the measured caret. An explicitly chosen non-default family keeps its
/// warning and is left alone; only the shipped default self-heals.
fn apply_default_font_fallback(ui: &AppWindow, shared: &Shared, metrics: &FontMetrics) -> bool {
    let font_family = shared.settings.borrow().editor.font_family.clone();
    if !should_apply_default_font_fallback(
        &font_family,
        metrics,
        shared.font_fallback_applied.get(),
    ) {
        return false;
    }
    let fallback = fonts::DEFAULT_MONOSPACE_FALLBACK;
    shared.font_fallback_applied.set(true);
    ui.global::<Theme>()
        .set_editor_font_fallback(fallback.into());
    ui.set_settings_effective_font(fallback.into());
    ui.set_settings_font_substituted(true);
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "default font fallback: {} -> {} (measured metrics were proportional)",
            settings::DEFAULT_FONT_FAMILY,
            fallback
        );
    }
    // The theme change invalidates every hidden probe. Re-read after the next
    // layout pass; in most cases Slint also emits `measured-editor-metrics`,
    // and applying the same values twice is a no-op.
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let measured = ui.get_measured_editor_metrics();
        apply_measured_metrics(&ui, &shared, measured);
    });
    true
}

/// Whether the shipped default family needs the platform monospace fallback.
///
/// Explicit non-default choices keep their current warning instead of being
/// silently replaced, and a family whose measured advances already form a
/// monospace grid needs no fallback.
fn should_apply_default_font_fallback(
    font_family: &str,
    metrics: &FontMetrics,
    already_applied: bool,
) -> bool {
    !already_applied
        && !metrics.looks_monospace()
        && font_family == settings::DEFAULT_FONT_FAMILY
        && fonts::DEFAULT_MONOSPACE_FALLBACK != settings::DEFAULT_FONT_FAMILY
}

/// Show or hide the dismissible non-monospace font warning.
fn refresh_font_warning(ui: &AppWindow, shared: &Shared, metrics: &FontMetrics) {
    let monospace = metrics.looks_monospace();
    if monospace || shared.font_warning_dismissed.get() {
        ui.set_font_warning_visible(false);
        if monospace {
            ui.set_font_warning("".into());
        }
        return;
    }
    ui.set_font_warning(
        i18n::tr(
            "The current font is not monospaced; Source/Wysiwyg caret and selection geometry may drift. Use Cascadia Mono or Consolas.",
        )
        .into(),
    );
    ui.set_font_warning_visible(true);
}

/// Resolve a requested family to the face Slint actually selects.
///
/// Slint queries the requested family followed by the generic sans-serif and
/// system-UI families. If the requested name is not installed, the renderer
/// silently paints the first generic fallback; the settings dialog must show
/// that family instead of echoing the missing name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedFontFamily {
    family: String,
    substituted: bool,
}

fn resolve_effective_font_family(requested: &str) -> ResolvedFontFamily {
    let mut collection = slint::fontique_011::shared_collection();
    let requested_id = collection.family_id(requested);
    let mut source_cache = fontique::SourceCache::default();
    let selected = {
        let mut query = collection.query(&mut source_cache);
        // Same order as Slint's `FontRequest::query_fontique`: the named family
        // first, then the generic sans-serif/system-UI fallbacks.
        query.set_families(
            std::iter::once(fontique::QueryFamily::from(requested)).chain(
                [
                    fontique::GenericFamily::SansSerif,
                    fontique::GenericFamily::SystemUi,
                ]
                .map(fontique::QueryFamily::Generic),
            ),
        );
        let mut selected = None;
        query.matches_with(|font| {
            selected = Some(font.family.0);
            fontique::QueryStatus::Stop
        });
        selected
    };
    let Some(id) = selected else {
        // A backend without system-font metadata cannot resolve the fallback;
        // keep the requested name rather than inventing a family.
        return ResolvedFontFamily {
            family: requested.to_owned(),
            substituted: false,
        };
    };
    let family = collection.family_name(id).unwrap_or(requested).to_owned();
    ResolvedFontFamily {
        family,
        substituted: requested_id != Some(id),
    }
}

/// Refresh the settings-only "effective font" line. The default monospace
/// fallback is already known to the bridge; otherwise resolve the requested
/// family through Slint's shared font collection.
fn refresh_settings_effective_font(ui: &AppWindow, requested: &str) {
    let fallback = ui.global::<Theme>().get_editor_font_fallback();
    let (family, substituted) = if fallback.is_empty() {
        let resolved = resolve_effective_font_family(requested);
        (resolved.family, resolved.substituted)
    } else {
        (fallback.to_string(), true)
    };
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "settings effective font: requested={requested} actual={family} substituted={substituted}"
        );
    }
    ui.set_settings_effective_font(family.into());
    ui.set_settings_font_substituted(substituted);
}

/// Push the persisted profile into the Slint theme global.
fn apply_settings_to_ui(ui: &AppWindow, settings: &Settings) {
    let theme = ui.global::<Theme>();
    ui.set_settings_language_mode(settings.language.as_slint_mode());
    theme.set_mode(settings.theme.as_slint_mode());
    theme.set_configured_font_family(settings.editor.font_family.as_str().into());
    theme.set_configured_font_size(settings.editor.font_size);
    theme.set_word_wrap(settings.editor.word_wrap);
    theme.set_center_layout(settings.editor.center_layout);
    ui.set_tab_stacking(settings.workspace.tab_stacking);
    ui.set_folder_document_mode(settings.workspace.folder_display == FolderDisplayMode::Document);
}

pub(crate) fn open_settings(ui: &AppWindow, shared: &Shared) {
    wysiwyg::hide_inline_link_completion(ui, shared);
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let settings = shared.settings.borrow().clone();
    ui.set_settings_language_menu_visible(false);
    ui.set_settings_language_mode(settings.language.as_slint_mode());
    ui.set_settings_theme_mode(settings.theme.as_slint_mode());
    ui.set_settings_editor_font(settings.editor.font_family.as_str().into());
    ui.set_settings_editor_size(format_font_size(settings.editor.font_size).into());
    ui.set_settings_indent_width(i32::from(settings.editor.indent_width));
    ui.set_settings_word_wrap(settings.editor.word_wrap);
    ui.set_settings_center_layout(settings.editor.center_layout);
    ui.set_settings_source_for_non_markdown(settings.editor.source_for_non_markdown);
    ui.set_settings_syntax_highlighting(settings.editor.syntax_highlighting);
    ui.set_settings_node_mode(settings.workspace.folder_display == FolderDisplayMode::Document);
    ui.set_settings_show_folder_notes(settings.workspace.show_folder_notes);
    ui.set_settings_reveal_on_tab_switch(settings.workspace.reveal_active_on_tab_switch);
    ui.set_settings_tab_stacking(settings.workspace.tab_stacking);
    ui.set_settings_session_restore(settings.session.restore);
    ui.set_settings_recovery_enabled(settings.recovery.enabled);
    ui.set_settings_error("".into());
    refresh_settings_effective_font(ui, settings.editor.font_family.as_str());
    ui.set_settings_visible(true);
    ui.invoke_focus_settings();
}

fn reset_settings_dialog(ui: &AppWindow) {
    let defaults = Settings::default();
    ui.set_settings_language_menu_visible(false);
    ui.set_settings_language_mode(defaults.language.as_slint_mode());
    ui.set_settings_theme_mode(defaults.theme.as_slint_mode());
    ui.set_settings_editor_font(defaults.editor.font_family.as_str().into());
    ui.set_settings_editor_size(format_font_size(defaults.editor.font_size).into());
    ui.set_settings_indent_width(i32::from(defaults.editor.indent_width));
    ui.set_settings_word_wrap(defaults.editor.word_wrap);
    ui.set_settings_center_layout(defaults.editor.center_layout);
    ui.set_settings_source_for_non_markdown(defaults.editor.source_for_non_markdown);
    ui.set_settings_syntax_highlighting(defaults.editor.syntax_highlighting);
    ui.set_settings_node_mode(defaults.workspace.folder_display == FolderDisplayMode::Document);
    ui.set_settings_show_folder_notes(defaults.workspace.show_folder_notes);
    ui.set_settings_reveal_on_tab_switch(defaults.workspace.reveal_active_on_tab_switch);
    ui.set_settings_tab_stacking(defaults.workspace.tab_stacking);
    ui.set_settings_session_restore(defaults.session.restore);
    ui.set_settings_recovery_enabled(defaults.recovery.enabled);
    ui.set_settings_error("".into());
}

fn apply_settings_from_ui(ui: &AppWindow, shared: &Shared) {
    let raw_size = ui.get_settings_editor_size();
    let Ok(font_size) = raw_size.as_str().trim().parse::<f32>() else {
        ui.set_settings_error(
            i18n::trf(
                "Font size must be a number in {min}–{max}",
                &[
                    ("min", settings::MIN_FONT_SIZE.to_string()),
                    ("max", settings::MAX_FONT_SIZE.to_string()),
                ],
            )
            .into(),
        );
        return;
    };
    if !font_size.is_finite()
        || !(settings::MIN_FONT_SIZE..=settings::MAX_FONT_SIZE).contains(&font_size)
    {
        ui.set_settings_error(
            i18n::trf(
                "Font size must be between {min} and {max}",
                &[
                    ("min", settings::MIN_FONT_SIZE.to_string()),
                    ("max", settings::MAX_FONT_SIZE.to_string()),
                ],
            )
            .into(),
        );
        return;
    }

    let current = shared.settings.borrow().clone();
    let settings = Settings {
        language: match ui.get_settings_language_mode() {
            1 => Language::ZhCn,
            2 => Language::En,
            _ => Language::System,
        },
        theme: match ui.get_settings_theme_mode() {
            0 => ThemeChoice::Light,
            1 => ThemeChoice::Dark,
            _ => ThemeChoice::System,
        },
        workspace: WorkspaceSettings {
            folder_display: if ui.get_settings_node_mode() {
                FolderDisplayMode::Document
            } else {
                FolderDisplayMode::Tree
            },
            reveal_active_on_tab_switch: ui.get_settings_reveal_on_tab_switch(),
            show_folder_notes: ui.get_settings_show_folder_notes(),
            tab_stacking: ui.get_settings_tab_stacking(),
        },
        editor: chainnote::app::settings::EditorSettings {
            font_family: ui.get_settings_editor_font().to_string(),
            font_size,
            word_wrap: ui.get_settings_word_wrap(),
            center_layout: ui.get_settings_center_layout(),
            source_for_non_markdown: ui.get_settings_source_for_non_markdown(),
            syntax_highlighting: ui.get_settings_syntax_highlighting(),
            indent_width: u8::try_from(ui.get_settings_indent_width())
                .ok()
                .filter(|width| matches!(width, 2 | 4))
                .unwrap_or(settings::DEFAULT_INDENT_WIDTH),
        },
        session: chainnote::app::settings::SessionSettings {
            restore: ui.get_settings_session_restore(),
        },
        recovery: chainnote::app::settings::RecoverySettings {
            enabled: ui.get_settings_recovery_enabled(),
            interval_secs: current.recovery.interval_secs,
        },
        recent: current.recent,
    };
    apply_settings(ui, shared, settings, true);
    ui.set_settings_visible(false);
    ui.set_settings_language_menu_visible(false);
    ui.set_settings_error("".into());
    ui.invoke_focus_editor();
}

/// Apply a settings value at runtime and optionally persist it.
///
/// Invalid values are sanitized first. A failed write is shown in the error
/// strip but never blocks editing or reverts the in-memory profile.
fn apply_settings(ui: &AppWindow, shared: &Shared, settings: Settings, persist: bool) {
    let previous = shared.settings.borrow().clone();
    let (settings, warnings) = settings.sanitized();
    let family_changed = previous.editor.font_family != settings.editor.font_family;
    let font_changed =
        family_changed || (previous.editor.font_size - settings.editor.font_size).abs() > 0.001;
    let wrap_changed = previous.editor.word_wrap != settings.editor.word_wrap;
    let syntax_changed = previous.editor.syntax_highlighting != settings.editor.syntax_highlighting;
    let indent_changed = previous.editor.indent_width != settings.editor.indent_width;
    let source_default_changed =
        previous.editor.source_for_non_markdown != settings.editor.source_for_non_markdown;
    let recent_changed = previous.recent.max != settings.recent.max;
    let folder_display_changed =
        previous.workspace.folder_display != settings.workspace.folder_display;
    let folder_notes_changed =
        previous.workspace.show_folder_notes != settings.workspace.show_folder_notes;
    let tab_stacking_changed = previous.workspace.tab_stacking != settings.workspace.tab_stacking;

    let recovery_changed = previous.recovery != settings.recovery;

    apply_settings_to_ui(ui, &settings);
    *shared.settings.borrow_mut() = settings.clone();
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .set_syntax_highlighting(settings.editor.syntax_highlighting);
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .set_indent_width(settings.editor.indent_width);
    if tab_stacking_changed {
        if settings.workspace.tab_stacking {
            // The stacked grid has no horizontal offset; drop any stale
            // scroll position so switching back starts from the first tab.
            ui.set_tabs_scroll_x(0.0);
        } else {
            let active = shared.tabs.borrow().active_index();
            keep_active_tab_visible(ui, shared, active);
        }
    }
    if folder_display_changed {
        shared
            .folder
            .borrow_mut()
            .set_document_mode(settings.workspace.folder_display == FolderDisplayMode::Document);
    }
    if folder_notes_changed {
        shared
            .folder
            .borrow_mut()
            .set_show_folder_notes(settings.workspace.show_folder_notes);
        wysiwyg::hide_inline_link_completion(ui, shared);
        *shared.link_file_candidates.borrow_mut() = None;
    }
    shared
        .tabs
        .borrow_mut()
        .set_recent_limit(settings.recent.max);
    if source_default_changed {
        // The setting is a default, not a retroactive switch: open tabs keep
        // their current mode. New opens and auto modes after a file-type
        // change use the new value.
        shared
            .tabs
            .borrow_mut()
            .set_source_for_non_markdown(settings.editor.source_for_non_markdown);
    }

    if recovery_changed {
        if !settings.recovery.enabled {
            shared
                .recovery_generation
                .set(shared.recovery_generation.get().wrapping_add(1));
            shared.recovery_refresh_scheduled.set(false);
            shared.recovery_entries.borrow_mut().clear();
            refresh_recovery(ui, shared);
            ui.set_recovery_visible(false);
        } else if shared.tabs.borrow().active().is_dirty() {
            schedule_recovery(ui, shared);
        }
    }

    let mut errors = warnings;
    if persist && let Err(error) = settings::save(&settings) {
        errors.push(error.user_message());
    }
    if font_changed {
        if family_changed {
            shared.font_warning_dismissed.set(false);
            shared.font_fallback_applied.set(false);
            ui.global::<Theme>().set_editor_font_fallback("".into());
            ui.set_font_warning_visible(false);
        }
        // Rebuild with the previous measured metrics so a size/theme change is
        // immediate. The hidden probes then report the new font's advances and
        // trigger one more rebuild (even when only the family changed). Both
        // Source and Wysiwyg use the virtualized row layout now. Keep the
        // source line at the viewport top across the height change.
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    } else if wrap_changed {
        // Width is unchanged; only the visual-line model needs recomputing.
        wysiwyg::rewrap_current(ui, shared);
    } else if syntax_changed || indent_changed {
        // Same layout/scroll anchor; only display-layer spans or indent
        // guides change.
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    }
    if recent_changed {
        refresh_recent(shared);
    }
    if folder_display_changed || folder_notes_changed {
        schedule_workspace_refresh(ui, shared);
    }
    if !errors.is_empty() {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_error(errors.join("；"));
    }
    refresh_ui_status(ui, shared);
}

fn format_font_size(value: f32) -> String {
    if (value - value.round()).abs() < 0.01 {
        format!("{:.0}", value)
    } else {
        format!("{value:.1}")
    }
}

fn save_session(ui: &AppWindow, shared: &Shared) {
    capture_view(ui, shared);
    let bounds = current_window_bounds(ui);
    let workspace_folder = shared.folder.borrow().root().map(Path::to_path_buf);
    let mut dto = session::to_dto_with_workspace(
        &shared.tabs.borrow(),
        bounds,
        workspace_folder.as_deref(),
        ui.get_folder_sidebar_visible(),
        shared.children_panel_enabled.get(),
    );
    dto.last_workspace_folder = shared
        .last_folder
        .borrow()
        .as_deref()
        .and_then(session::storage_string);
    let _ = session::save(&dto);
}

fn current_window_bounds(ui: &AppWindow) -> WindowBounds {
    let scale = ui.window().scale_factor().max(0.5);
    let size = ui.window().size();
    let position = ui.window().position();
    WindowBounds {
        width: size.width as f32 / scale,
        height: size.height as f32 / scale,
        x: Some((position.x as f32 / scale).round() as i32),
        y: Some((position.y as f32 / scale).round() as i32),
    }
    .sanitized()
}

fn apply_window_bounds(ui: &AppWindow, bounds: WindowBounds) {
    let bounds = bounds.sanitized();
    ui.window()
        .set_size(LogicalSize::new(bounds.width, bounds.height));
    if let (Some(x), Some(y)) = (bounds.x, bounds.y) {
        ui.window()
            .set_position(LogicalPosition::new(x as f32, y as f32));
    }
}

fn capture_view(ui: &AppWindow, shared: &Shared) {
    // Both modes now paint through the same `ListView`; the old
    // `ScrollView` source offset is kept only for session compatibility.
    let scroll = normalize_scroll(ui.get_wysiwyg_scroll_y());
    let view = TabViewState {
        editor_scroll: scroll,
        wysiwyg_scroll: scroll,
        outline_visible: ui.get_outline_visible(),
    };
    shared.tabs.borrow_mut().update_active_view(view);
}

fn normalize_scroll(value: f32) -> f32 {
    if value.is_finite() {
        value.min(0.0)
    } else {
        0.0
    }
}

/// Run a tab load without letting its per-tab layout snapshot change the
/// window-level sidebar controls. Folder and outline visibility are toggles
/// owned by the shell; switching, opening, reloading or closing a tab must
/// keep their rail buttons in the same state.
fn with_shell_layout(ui: &AppWindow, load: impl FnOnce()) {
    let outline_visible = ui.get_outline_visible();
    let folder_sidebar_visible = ui.get_folder_sidebar_visible();
    load();
    ui.set_outline_visible(outline_visible);
    ui.set_folder_sidebar_visible(folder_sidebar_visible);
}

fn load_active_tab_keep_layout(ui: &AppWindow, shared: &Shared) {
    with_shell_layout(ui, || load_active_tab(ui, shared));
}

/// Reload the active tab while keeping the current viewport. Used when the
/// same document is re-opened or refreshed instead of switching tabs.
fn reload_active_tab_keep_layout(ui: &AppWindow, shared: &Shared) {
    with_shell_layout(ui, || reload_active_tab_preserving_viewport(ui, shared));
}

fn new_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    dismiss_tab_menu(ui, shared);
    capture_view(ui, shared);
    shared.tabs.borrow_mut().new_tab();
    reset_search_ui(ui, shared);
    load_active_tab_keep_layout(ui, shared);
    refresh_recent(shared);
    ui.invoke_focus_editor();
}

fn select_tab(ui: &AppWindow, shared: &Shared, index: i32) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    dismiss_tab_menu(ui, shared);
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    if index == shared.tabs.borrow().active_index() {
        // Clicking the active tab is also an explicit refresh: keep the
        // current viewport, then let a clean reload rebuild the rows.
        capture_view(ui, shared);
        let _ = shared
            .tabs
            .borrow_mut()
            .active_mut()
            .reset_display_encoding();
        let conflict = prepare_active_disk(shared);
        reset_search_ui(ui, shared);
        reload_active_tab_keep_layout(ui, shared);
        if let Some(change) = conflict {
            show_reload_prompt(ui, shared, change);
        }
        ui.invoke_focus_editor();
        return;
    }
    capture_view(ui, shared);
    if !shared.tabs.borrow_mut().activate(index) {
        return;
    }
    let conflict = prepare_active_disk(shared);
    reset_search_ui(ui, shared);
    load_active_tab_keep_layout(ui, shared);
    if let Some(change) = conflict {
        show_reload_prompt(ui, shared, change);
    }
    ui.invoke_focus_editor();
}

fn switch_tab(ui: &AppWindow, shared: &Shared, backwards: bool) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    dismiss_tab_menu(ui, shared);
    capture_view(ui, shared);
    let changed = if backwards {
        shared.tabs.borrow_mut().previous_tab()
    } else {
        shared.tabs.borrow_mut().next_tab()
    };
    if changed {
        let conflict = prepare_active_disk(shared);
        reset_search_ui(ui, shared);
        load_active_tab_keep_layout(ui, shared);
        if let Some(change) = conflict {
            show_reload_prompt(ui, shared, change);
        }
        ui.invoke_focus_editor();
    }
}

fn load_active_tab(ui: &AppWindow, shared: &Shared) {
    load_active_tab_with_viewport(ui, shared, false);
}

/// Reload the active tab without resetting the editor to the top first.
///
/// Clicking the current file row, clicking the active tab or reloading a
/// changed file on disk must keep the reading position. Resetting
/// `content-y` to zero and restoring it from a 0 ms timer leaves a frame where
/// the scrollbar jumps upward and the viewport shakes.
fn reload_active_tab_preserving_viewport(ui: &AppWindow, shared: &Shared) {
    load_active_tab_with_viewport(ui, shared, true);
}

/// Refresh the editor after a close flow removed tabs.
///
/// When the closed tabs did not include the active document, its rows and
/// viewport are already current. Rebuilding through `ScrollTarget::Top`
/// resets `content-y` to zero before a deferred timer puts it back, which is
/// visible as viewport shake and an upward scrollbar jump. Keep the viewport
/// in that case; only a changed active document starts from its saved view.
fn reload_after_close(ui: &AppWindow, shared: &Shared) {
    let active_id = shared.tabs.borrow().active_id();
    if shared.displayed_tab_id.get() == Some(active_id) {
        reload_active_tab_keep_layout(ui, shared);
    } else {
        load_active_tab_keep_layout(ui, shared);
    }
}

fn load_active_tab_with_viewport(ui: &AppWindow, shared: &Shared, preserve_viewport: bool) {
    ui.set_encoding_menu_visible(false);
    wysiwyg::hide_inline_link_completion(ui, shared);
    // A notice about a previous open failure belongs to the shell, not to the
    // newly active document. Any document load (switch, close, new, reload)
    // ends its lifetime.
    clear_transient_error(shared);
    reset_search_ui(ui, shared);
    // Per-table scroll offsets belong to the previous document.
    wysiwyg::reset_table_scroll_offsets(ui);
    shared.meta_key.set(None);
    shared.clear_analysis_cache();
    shared.outline_collapsed.borrow_mut().clear();
    let (mode, view, is_image) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active().view_mode(),
            tabs.active_view(),
            tabs.active().is_image(),
        )
    };
    shared
        .displayed_tab_id
        .set(Some(shared.tabs.borrow().active_id()));
    ui.set_image_tab(false);
    if !is_image {
        shared.active_image.borrow_mut().take();
    }
    ui.set_source_mode(!is_image && mode == ViewMode::Source);
    ui.set_outline_visible(view.outline_visible);
    if let Some(row) = refresh_folder_active(shared, false) {
        scroll_folder_to_row(ui, shared, row);
    }
    refresh_children_panel(ui, shared);
    if !is_image {
        let document_path = shared.tabs.borrow().path().map(Path::to_path_buf);
        wysiwyg::revalidate_document_images(shared, document_path.as_deref());
    }
    let pending_anchor = if is_image {
        None
    } else {
        shared.tabs.borrow_mut().take_active_pending_anchor()
    };
    let keep_viewport = preserve_viewport && !is_image && pending_anchor.is_none();
    if keep_viewport {
        load_window(ui, shared, ScrollTarget::KeepViewport);
    } else {
        load_window(ui, shared, ScrollTarget::Top);
    }
    if is_image {
        load_image_tab(ui, shared);
        refresh_tabs(ui, shared);
        refresh_ui_status(ui, shared);
        return;
    }
    let weak = ui.as_weak();
    if let Some(fragment) = pending_anchor {
        // The pending anchor replaces the saved-scroll restore. Running the
        // jump after the same 0 ms tick lets the fresh ListView model settle;
        // a synchronous jump before the timer would be overwritten.
        let tab_id = shared.tabs.borrow().active_id();
        let shared_for_timer = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared_for_timer.tabs.borrow().active_id() != tab_id {
                return;
            }
            jump_to_anchor(&ui, &shared_for_timer, &fragment);
        });
    } else if !keep_viewport {
        let scroll = if view.wysiwyg_scroll.abs() > 0.5 {
            view.wysiwyg_scroll
        } else {
            // Sessions written before Source used the virtual row model only
            // stored `editor_scroll`.
            view.editor_scroll
        };
        if scroll.is_finite() && scroll < -0.5 {
            // Restore before the next paint so closing a prompt tab back to
            // the previously active document does not show a top-of-document
            // frame first. The deferred pass below still reasserts the target
            // after Slint recomputes `content-height` for the new row model.
            ui.set_wysiwyg_scroll_y(scroll);
        }
        Timer::single_shot(Duration::from_millis(0), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_wysiwyg_scroll_y(scroll);
        });
    }
    refresh_tabs(ui, shared);
    refresh_ui_status(ui, shared);
}

/// Decode and show the active standalone image tab.
fn load_image_tab(ui: &AppWindow, shared: &Shared) {
    let Some(path) = shared.tabs.borrow().path().map(Path::to_path_buf) else {
        return;
    };
    let disk = file_service::disk_version(&path);
    if let Some(cached) = shared.active_image.borrow().as_ref()
        && cached.path == path
        && cached.disk == disk
    {
        apply_image_tab(ui, shared);
        return;
    }

    let image = decode_active_image(path, disk);
    *shared.active_image.borrow_mut() = Some(image);
    apply_image_tab(ui, shared);
}

fn decode_active_image(path: PathBuf, disk: DiskVersion) -> ActiveImage {
    let resolved = match image_service::validate_image_path(&path) {
        Ok(resolved) => resolved,
        Err(error) => {
            return ActiveImage {
                path,
                disk,
                image: None,
                error: Some(error.user_message()),
                width: 0,
                height: 0,
                bytes: 0,
            };
        }
    };
    let bytes = match std::fs::read(&resolved.path) {
        Ok(bytes) if bytes.len() as u64 <= image_service::MAX_IMAGE_FILE_BYTES => bytes,
        Ok(_) => {
            return ActiveImage {
                path: resolved.path,
                disk,
                image: None,
                error: Some(i18n::tr("Image file exceeds the 16 MB limit").to_owned()),
                width: 0,
                height: 0,
                bytes: resolved.bytes,
            };
        }
        Err(error) => {
            return ActiveImage {
                path: resolved.path,
                disk,
                image: None,
                error: Some(i18n::trf(
                    "Could not read image file: {error}",
                    &[("error", error.to_string())],
                )),
                width: 0,
                height: 0,
                bytes: resolved.bytes,
            };
        }
    };
    let format = resolved
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    // Decode from bytes with an explicit lowercase format so uppercase
    // extensions (for example `.SVG`) behave like their lowercase spelling.
    let decoded = slint::Image::load_from_data(&bytes, format.as_deref())
        .or_else(|_| slint::Image::load_from_path(&resolved.path));
    let image = match decoded {
        Ok(image) => image,
        Err(_) => {
            return ActiveImage {
                path: resolved.path,
                disk,
                image: None,
                error: Some(
                    i18n::tr(
                        "Could not decode image (PNG, JPEG, GIF, WebP, BMP, ICO, and SVG are supported)",
                    )
                    .to_owned(),
                ),
                width: 0,
                height: 0,
                bytes: resolved.bytes,
            };
        }
    };
    let size = image.size();
    let pixels = u64::from(size.width) * u64::from(size.height);
    if pixels > image_service::MAX_IMAGE_PIXELS {
        return ActiveImage {
            path: resolved.path,
            disk,
            image: None,
            error: Some(
                i18n::tr("Image pixel dimensions are too large; display was skipped").to_owned(),
            ),
            width: size.width,
            height: size.height,
            bytes: resolved.bytes,
        };
    }
    ActiveImage {
        path: resolved.path,
        disk,
        image: Some(image),
        error: None,
        width: size.width,
        height: size.height,
        bytes: resolved.bytes,
    }
}

fn apply_image_tab(ui: &AppWindow, shared: &Shared) {
    let image = shared.active_image.borrow();
    let Some(image) = image.as_ref() else {
        ui.set_image_tab(false);
        return;
    };
    ui.set_image_tab(true);
    ui.set_image_tab_picture(image.image.clone().unwrap_or_default());
    let name = image
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let info = if image.width > 0 && image.height > 0 {
        format!(
            "{} × {} px · {}",
            image.width,
            image.height,
            human_bytes(image.bytes)
        )
    } else if image.bytes > 0 {
        human_bytes(image.bytes)
    } else {
        String::new()
    };
    ui.set_image_tab_name(name.into());
    ui.set_image_tab_info(info.into());
    ui.set_image_tab_error(image.error.clone().unwrap_or_default().into());
}

fn human_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes / KB)
    } else {
        format!("{bytes:.0} B")
    }
}

fn open_recent_folder(ui: &AppWindow, shared: &Shared, index: i32) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(path) = shared
        .tabs
        .borrow()
        .recent_folder_path(index)
        .map(Path::to_path_buf)
    else {
        return;
    };
    if !path.is_dir() {
        shared.tabs.borrow_mut().remove_recent_folder(&path);
        set_transient_error(
            ui,
            shared,
            i18n::trf(
                "Recent folder does not exist: {path}",
                &[("path", path.display().to_string())],
            ),
        );
        refresh_recent(shared);
        return;
    }
    open_workspace_folder(ui, shared, &path);
}

pub(crate) fn request_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    // Opening a document always uses a tab of its own and never replaces the
    // active document, so unsaved changes in the current tab need no decision.
    if action == PendingAction::Open {
        perform_action(ui, shared, action);
        return;
    }
    let decision = shared.tabs.borrow_mut().request_action(action);
    match decision {
        ActionDecision::Proceed => perform_action(ui, shared, action),
        ActionDecision::NeedsDecision => show_unsaved(ui, shared, action),
    }
}

fn perform_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    match action {
        PendingAction::New => new_tab(ui, shared),
        PendingAction::Open => {
            let window_handle = ui.window().window_handle();
            match file_dialog::open_file(Some(&window_handle)) {
                Ok(Some(path)) => open_node_path(ui, shared, &path, false),
                Ok(None) => ui.invoke_focus_editor(),
                Err(error) => {
                    shared.tabs.borrow_mut().set_error(error.user_message());
                    ui.invoke_focus_editor();
                    refresh_ui_status(ui, shared);
                }
            }
        }
        PendingAction::Reload => {
            let can_refresh = shared.tabs.borrow().active().can_refresh_document();
            if can_refresh {
                reload_active_from_disk(ui, shared);
            }
            ui.invoke_focus_editor();
        }
        PendingAction::Close => {
            let id = shared.tabs.borrow().active_id();
            request_close_tab_id(ui, shared, id);
        }
        PendingAction::Quit => {
            let _ = request_window_close(ui, shared);
        }
    }
}

/// Toolbar refresh: reload the active saved text document from disk.
///
/// A dirty document goes through the shared unsaved-changes decision first so
/// refresh can never discard local edits without confirmation.
pub(crate) fn refresh_active_document(ui: &AppWindow, shared: &Shared) {
    if !shared.tabs.borrow().active().can_refresh_document() {
        ui.invoke_focus_editor();
        return;
    }
    request_action(ui, shared, PendingAction::Reload);
}

/// Check the active document against its path before loading a tab.
///
/// A clean document is reloaded in place. A dirty document is returned so the
/// caller can show the reload/keep prompt after the tab content is visible.
/// Missing or unreadable files keep the current buffer and surface a banner;
/// the save guard still blocks an accidental overwrite later.
fn prepare_active_disk(shared: &Shared) -> Option<ExternalChange> {
    let (change, dirty) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active().check_external_change(),
            tabs.active().is_dirty(),
        )
    };
    let change = change?;
    match change {
        ExternalChange::Modified if !dirty => {
            let path = shared
                .tabs
                .borrow()
                .path()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            let result = shared.tabs.borrow_mut().active_mut().reload_from_disk();
            match result {
                Ok(_) => {
                    let id = shared.tabs.borrow().active_id();
                    forget_recovery_for(shared, id);
                    invalidate_preview_cache(shared);
                    None
                }
                Err(error) => {
                    let message = match error {
                        FileError::NotFound(_) => i18n::trf(
                            "The file was deleted from disk: {path}",
                            &[("path", path.display().to_string())],
                        ),
                        other => i18n::trf(
                            "Could not reload the file from disk: {error}",
                            &[("error", other.user_message())],
                        ),
                    };
                    let mut tabs = shared.tabs.borrow_mut();
                    tabs.active_mut().set_error(message);
                    tabs.active_mut().keep_local_changes();
                    None
                }
            }
        }
        ExternalChange::Modified => Some(change),
        ExternalChange::Missing | ExternalChange::Unavailable => {
            let path = shared
                .tabs
                .borrow()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            let message = match change {
                ExternalChange::Missing => i18n::trf(
                    "The file was deleted from disk: {path}. The current content remains in the tab; saving will recreate the file.",
                    &[("path", path.clone())],
                ),
                ExternalChange::Unavailable => i18n::trf(
                    "Could not check whether the file changed on disk: {path}.",
                    &[("path", path.clone())],
                ),
                ExternalChange::Modified => unreachable!("handled above"),
            };
            let mut tabs = shared.tabs.borrow_mut();
            tabs.active_mut().set_error(message);
            tabs.active_mut().keep_local_changes();
            None
        }
    }
}

fn forget_recovery_for(shared: &Shared, id: TabId) {
    let value = id.value();
    delete_recovery_snapshot(value);
    shared.recovery_saved.borrow_mut().remove(&value);
    shared.recovery_pending.borrow_mut().remove(&value);
}

/// Move focus into the external-change dialog after the current callback.
///
/// Callers often return focus to the editor after checking a tab; deferring
/// this one tick keeps the modal dialog's Escape/cancel handling reachable.
fn focus_external_after_prompt(ui: &AppWindow) {
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(0), move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_focus_external();
        }
    });
}

fn show_reload_prompt(ui: &AppWindow, shared: &Shared, _change: ExternalChange) {
    let title = shared.tabs.borrow().active().tab_title();
    *shared.external_prompt.borrow_mut() = Some(ExternalPrompt {
        mode: ExternalPromptMode::Reload,
    });
    ui.set_external_title(i18n::tr("The file changed on disk").into());
    ui.set_external_message(
        i18n::trf(
            "“{title}” was changed by another program. Reloading will discard unsaved changes.",
            &[("title", title)],
        )
        .into(),
    );
    ui.set_external_primary_label(i18n::tr("Reload").into());
    ui.set_external_secondary_label(i18n::tr("Keep local changes").into());
    ui.set_external_visible(true);
    focus_external_after_prompt(ui);
}

fn show_save_prompt(ui: &AppWindow, shared: &Shared, mode: ExternalPromptMode) {
    let title = shared.tabs.borrow().active().tab_title();
    *shared.external_prompt.borrow_mut() = Some(ExternalPrompt { mode });
    let message = match mode {
        ExternalPromptMode::CloseSave => i18n::trf(
            "“{title}” was changed on disk by another program. Saving before closing will overwrite those changes.",
            &[("title", title)],
        ),
        ExternalPromptMode::Save | ExternalPromptMode::PendingSave => i18n::trf(
            "“{title}” was changed on disk by another program. Saving will overwrite those changes.",
            &[("title", title)],
        ),
        ExternalPromptMode::Reload => i18n::trf(
            "“{title}” was changed by another program.",
            &[("title", title)],
        ),
    };
    ui.set_external_title(i18n::tr("Disk file changed").into());
    ui.set_external_message(message.into());
    ui.set_external_primary_label(i18n::tr("Overwrite").into());
    ui.set_external_secondary_label(i18n::tr("Save As…").into());
    ui.set_external_visible(true);
    focus_external_after_prompt(ui);
}

fn reload_active_from_disk(ui: &AppWindow, shared: &Shared) {
    capture_view(ui, shared);
    let (id, path) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active_id(),
            tabs.path()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
        )
    };
    let result = shared.tabs.borrow_mut().active_mut().reload_from_disk();
    match result {
        Ok(_) => {
            forget_recovery_for(shared, id);
            invalidate_preview_cache(shared);
            reload_active_tab_keep_layout(ui, shared);
        }
        Err(error) => {
            let message = match error {
                FileError::NotFound(_) => i18n::trf(
                    "The file was deleted from disk: {path}",
                    &[("path", path.clone())],
                ),
                other => i18n::trf(
                    "Could not reload the file from disk: {error}",
                    &[("error", other.user_message())],
                ),
            };
            let mut tabs = shared.tabs.borrow_mut();
            tabs.active_mut().set_error(message);
            tabs.active_mut().keep_local_changes();
            drop(tabs);
            refresh_ui_status(ui, shared);
        }
    }
}

fn keep_local_active(shared: &Shared) {
    shared.tabs.borrow_mut().active_mut().keep_local_changes();
}

/// Force-save the active tab after the user confirmed overwriting. Returns
/// true on success so pending-action callers can continue.
fn save_active_force_with_ui(ui: &AppWindow, shared: &Shared) -> bool {
    let path = shared.tabs.borrow().path().map(Path::to_path_buf);
    let presence_before = path
        .as_deref()
        .and_then(|path| folder_note_presence(shared, path));
    let id = shared.tabs.borrow().active_id();
    let result = shared.tabs.borrow_mut().save_active_force();
    match result {
        Ok(()) => {
            forget_recovery_for(shared, id);
            invalidate_preview_cache(shared);
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
            refresh_recent(shared);
            if let Some(path) = path.as_deref() {
                refresh_workspace_if_folder_note_presence_changed(
                    ui,
                    shared,
                    path,
                    presence_before,
                );
            }
            true
        }
        Err(_) => {
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
            false
        }
    }
}

fn save_pending_as(ui: &AppWindow, shared: &Shared) {
    ui.set_unsaved_visible(false);
    let Some(path) = choose_save_path(ui, shared) else {
        shared.tabs.borrow_mut().cancel_pending();
        ui.invoke_focus_editor();
        refresh_ui_status(ui, shared);
        return;
    };
    let presence_before = folder_note_presence(shared, &path);
    let result = shared.tabs.borrow_mut().save_active_as(&path);
    if matches!(
        &result,
        Err(SaveAsError::Save(SaveError::ExternalChange { .. }))
    ) {
        show_save_prompt(ui, shared, ExternalPromptMode::PendingSave);
        return;
    }
    if result.is_ok() {
        let id = shared.tabs.borrow().active_id();
        forget_recovery_for(shared, id);
        invalidate_preview_cache(shared);
        refresh_workspace_if_folder_note_presence_changed(ui, shared, &path, presence_before);
        let action = shared.tabs.borrow_mut().take_pending_action();
        if let Some(action) = action {
            perform_action(ui, shared, action);
            return;
        }
    }
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
    refresh_recent(shared);
}

fn resolve_external_primary(ui: &AppWindow, shared: &Shared) {
    let Some(prompt) = shared.external_prompt.borrow_mut().take() else {
        ui.set_external_visible(false);
        return;
    };
    ui.set_external_visible(false);
    match prompt.mode {
        ExternalPromptMode::Reload => reload_active_from_disk(ui, shared),
        ExternalPromptMode::Save => {
            let _ = save_active_force_with_ui(ui, shared);
        }
        ExternalPromptMode::PendingSave => {
            if save_active_force_with_ui(ui, shared) {
                let action = shared.tabs.borrow_mut().take_pending_action();
                if let Some(action) = action {
                    perform_action(ui, shared, action);
                }
            }
        }
        ExternalPromptMode::CloseSave => {
            let step = shared.tabs.borrow_mut().close_save_force();
            handle_close_step(ui, shared, step);
        }
    }
}

fn resolve_external_secondary(ui: &AppWindow, shared: &Shared) {
    let Some(prompt) = shared.external_prompt.borrow_mut().take() else {
        ui.set_external_visible(false);
        return;
    };
    ui.set_external_visible(false);
    match prompt.mode {
        ExternalPromptMode::Reload => {
            keep_local_active(shared);
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
        }
        ExternalPromptMode::Save => save_as_current(ui, shared),
        ExternalPromptMode::PendingSave => save_pending_as(ui, shared),
        ExternalPromptMode::CloseSave => {
            let Some(path) = choose_save_path(ui, shared) else {
                let step = shared.tabs.borrow_mut().close_cancel();
                handle_close_step(ui, shared, step);
                return;
            };
            let step = shared.tabs.borrow_mut().close_save_as(&path);
            handle_close_step(ui, shared, step);
        }
    }
}

fn resolve_external_cancel(ui: &AppWindow, shared: &Shared) {
    let Some(prompt) = shared.external_prompt.borrow_mut().take() else {
        ui.set_external_visible(false);
        return;
    };
    ui.set_external_visible(false);
    match prompt.mode {
        ExternalPromptMode::Reload | ExternalPromptMode::Save => {
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
        }
        ExternalPromptMode::PendingSave => {
            shared.tabs.borrow_mut().cancel_pending();
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
        }
        ExternalPromptMode::CloseSave => {
            let step = shared.tabs.borrow_mut().close_cancel();
            handle_close_step(ui, shared, step);
        }
    }
}

pub(crate) fn save_current(ui: &AppWindow, shared: &Shared) {
    if external_prompt_active(shared) || shared.tabs.borrow().active().is_image() {
        ui.invoke_focus_editor();
        return;
    }
    let path = shared.tabs.borrow().path().map(Path::to_path_buf);
    let Some(path) = path else {
        save_as_current(ui, shared);
        return;
    };
    let presence_before = folder_note_presence(shared, &path);
    let id = shared.tabs.borrow().active_id();
    let result = shared.tabs.borrow_mut().save_active();
    if matches!(&result, Err(SaveError::ExternalChange { .. })) {
        if shared.tabs.borrow().is_dirty() {
            show_save_prompt(ui, shared, ExternalPromptMode::Save);
        } else {
            // A clean buffer must never write over content that changed on
            // disk. Ctrl+S after an external edit reloads instead.
            reload_active_from_disk(ui, shared);
            ui.invoke_focus_editor();
        }
        return;
    }
    if result.is_ok() {
        forget_recovery_for(shared, id);
        invalidate_preview_cache(shared);
    }
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
    refresh_recent(shared);
    if result.is_ok() {
        // Creating or deleting a folder note changes whether the optional
        // hidden-note row exists; a regular save needs no workspace rescan.
        refresh_workspace_if_folder_note_presence_changed(ui, shared, &path, presence_before);
    }
}

fn is_workspace_folder_note(shared: &Shared, path: &Path) -> bool {
    if folder_node_for_document(path).is_none() {
        return false;
    }
    shared
        .folder
        .borrow()
        .root()
        .is_some_and(|root| paths::is_within(path, root))
}

/// Physical presence of a workspace folder note before a save.
///
/// `None` means the path is not a workspace folder note. Comparing the value
/// with `path.is_file()` after a successful save tells the caller whether the
/// workspace tree must be rescanned.
fn folder_note_presence(shared: &Shared, path: &Path) -> Option<bool> {
    is_workspace_folder_note(shared, path).then(|| path.is_file())
}

fn refresh_workspace_if_folder_note_presence_changed(
    ui: &AppWindow,
    shared: &Shared,
    path: &Path,
    present_before: Option<bool>,
) {
    if present_before.is_some_and(|present| present != path.is_file()) {
        let mut dirs = Vec::new();
        push_parent_dir(&mut dirs, path);
        refresh_workspace_paths(ui, shared, &dirs);
    }
}

pub(crate) fn save_as_current(ui: &AppWindow, shared: &Shared) {
    let _ = save_as_current_with_picker(ui, shared, choose_save_path);
}

/// Ensure the active text document has a path before inserting an image.
///
/// An unsaved document reuses the normal Save As flow (including cancel and
/// error handling); the image is inserted only after the document was saved
/// successfully, so the relative `assets/` destination has a real directory.
pub(crate) fn ensure_image_document_path(ui: &AppWindow, shared: &Shared) -> Option<PathBuf> {
    ensure_image_document_path_with_picker(ui, shared, choose_save_path)
}

fn ensure_image_document_path_with_picker(
    ui: &AppWindow,
    shared: &Shared,
    choose_path: impl FnOnce(&AppWindow, &Shared) -> Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = shared.tabs.borrow().path().map(Path::to_path_buf) {
        return Some(path);
    }
    if shared.tabs.borrow().is_closing()
        || external_prompt_active(shared)
        || shared.tabs.borrow().active().is_image()
    {
        return None;
    }
    let active_id = shared.tabs.borrow().active_id();
    let saved = save_as_current_with_picker(ui, shared, choose_path)?;
    // A Save As side effect must never redirect the image into another tab.
    (shared.tabs.borrow().active_id() == active_id).then_some(saved)
}

/// Shared Save As implementation with an injectable path picker.
///
/// Returns the saved path on success and `None` when the dialog was cancelled,
/// another dialog is active, or saving/overwrite confirmation failed.
fn save_as_current_with_picker(
    ui: &AppWindow,
    shared: &Shared,
    choose_path: impl FnOnce(&AppWindow, &Shared) -> Option<PathBuf>,
) -> Option<PathBuf> {
    if shared.tabs.borrow().is_closing()
        || external_prompt_active(shared)
        || shared.tabs.borrow().active().is_image()
    {
        ui.invoke_focus_editor();
        return None;
    }
    if shared.tabs.borrow().active().is_encoding_read_only() {
        // Reuse the typed save rejection so the visible message matches the
        // controller/file-service guard; locked documents have a path.
        let _ = shared.tabs.borrow_mut().save_active();
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return None;
    }
    let id = shared.tabs.borrow().active_id();
    let mode_before = shared.tabs.borrow().view_mode();
    let Some(path) = choose_path(ui, shared) else {
        ui.invoke_focus_editor();
        return None;
    };
    let presence_before = folder_note_presence(shared, &path);
    let result = shared.tabs.borrow_mut().save_active_as(&path);
    if matches!(
        &result,
        Err(SaveAsError::Save(SaveError::ExternalChange { .. }))
    ) {
        show_save_prompt(ui, shared, ExternalPromptMode::Save);
        return None;
    }
    if result.is_ok() {
        forget_recovery_for(shared, id);
        invalidate_preview_cache(shared);
        reveal_active_file(shared);
    }
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
    if let Some(row) = refresh_folder_active(shared, false) {
        scroll_folder_to_row(ui, shared, row);
    }
    refresh_children_panel(ui, shared);
    refresh_recent(shared);
    if result.is_err() {
        return None;
    }
    refresh_workspace_if_folder_note_presence_changed(ui, shared, &path, presence_before);
    // Save As changes the document path, so relative image destinations may
    // resolve against a new directory. Rebuild rows before any pending action
    // so the Wysiwyg pane does not keep the previous document's thumbnails.
    // An auto mode may also switch between Wysiwyg and Source here (for
    // example `.md` -> `.txt`); in that case the old rich rows must not stay
    // on screen while the controller reports Source.
    let mode_after = shared.tabs.borrow().view_mode();
    if mode_after == ViewMode::Wysiwyg || mode_before != mode_after {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    }
    let action = shared.tabs.borrow_mut().take_pending_action();
    if let Some(action) = action {
        ui.set_unsaved_visible(false);
        perform_action(ui, shared, action);
    }
    Some(path)
}

fn choose_save_path(ui: &AppWindow, shared: &Shared) -> Option<PathBuf> {
    let default_name = shared.tabs.borrow().save_default_name();
    let window_handle = ui.window().window_handle();
    match file_dialog::save_file(&default_name, Some(&window_handle)) {
        Ok(path) => path,
        Err(error) => {
            shared.tabs.borrow_mut().set_error(error.user_message());
            refresh_ui_status(ui, shared);
            None
        }
    }
}

fn show_unsaved(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    let label = match action {
        PendingAction::New => i18n::tr("New"),
        PendingAction::Open => i18n::tr("Open"),
        PendingAction::Reload => i18n::tr("Reload"),
        PendingAction::Close => i18n::tr("Close"),
        PendingAction::Quit => i18n::tr("Quit"),
    };
    ui.set_unsaved_action(label.into());
    ui.set_unsaved_visible(true);
    ui.invoke_focus_unsaved();
    refresh_ui_status(ui, shared);
}

fn resolve_save(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        let step = shared.tabs.borrow_mut().close_save();
        handle_close_step(ui, shared, step);
        return;
    }
    let resolution = shared
        .tabs
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Save);
    match resolution {
        UnsavedResolution::Continue(action) => {
            ui.set_unsaved_visible(false);
            perform_action(ui, shared, action);
        }
        UnsavedResolution::NeedsSaveAs => save_pending_as(ui, shared),
        UnsavedResolution::ExternalChange => {
            ui.set_unsaved_visible(false);
            show_save_prompt(ui, shared, ExternalPromptMode::PendingSave);
        }
        UnsavedResolution::SaveFailed | UnsavedResolution::Cancelled => {
            ui.set_unsaved_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
        }
    }
}

fn resolve_discard(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        let step = shared.tabs.borrow_mut().close_discard();
        handle_close_step(ui, shared, step);
        return;
    }
    let resolution = shared
        .tabs
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Discard);
    if let UnsavedResolution::Continue(action) = resolution {
        ui.set_unsaved_visible(false);
        perform_action(ui, shared, action);
    }
}

fn resolve_cancel(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        let step = shared.tabs.borrow_mut().close_cancel();
        handle_close_step(ui, shared, step);
        return;
    }
    shared
        .tabs
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Cancel);
    ui.set_unsaved_visible(false);
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
}

fn undo(ui: &AppWindow, shared: &Shared) {
    // Shared with the editor's Ctrl+Z path and the toolbar/context menu. The
    // rich editor keeps the viewport and uses an incremental row update for
    // ordinary edits instead of reloading the whole document to the caret.
    wysiwyg::undo(ui, shared);
}

fn redo(ui: &AppWindow, shared: &Shared) {
    wysiwyg::redo(ui, shared);
}

pub(crate) fn open_search(ui: &AppWindow, shared: &Shared, replace_mode: bool) {
    if shared.tabs.borrow().active().is_image() {
        ui.invoke_focus_editor();
        return;
    }
    wysiwyg::hide_inline_link_completion(ui, shared);
    let was_visible = ui.get_search_visible();
    if !was_visible {
        let selected = wysiwyg::selected_display_text(shared);
        if let Some(selected) = selected {
            ui.set_search_query(to_single_line_search_display(&selected).into());
        }
    }
    ui.set_search_visible(true);
    ui.set_search_replace_mode(replace_mode);
    if !was_visible {
        apply_search_query(ui, shared);
    }
    ui.invoke_focus_search();
}

/// Context-menu “find selected” updates an already-open find bar instead of
/// leaving its previous query in place. When the bar is hidden, defer to the
/// normal `open_search` seeding path.
fn find_selected_from_menu(ui: &AppWindow, shared: &Shared) {
    if ui.get_search_visible() {
        if let Some(selected) = wysiwyg::selected_display_text(shared) {
            ui.set_search_query(to_single_line_search_display(&selected).into());
            apply_search_query(ui, shared);
        }
        ui.invoke_focus_search();
    } else {
        open_search(ui, shared, false);
    }
}

fn apply_search_query(ui: &AppWindow, shared: &Shared) {
    let needle = search_needle_from_display(&ui.get_search_query());
    let selection_changed = {
        let mut controller = shared.tabs.borrow_mut();
        let before = controller.selection();
        controller.set_search_query(
            needle.clone(),
            ui.get_search_case_sensitive(),
            ui.get_search_whole_word(),
        );
        controller.selection() != before
    };
    if selection_changed {
        // Find navigation only moves the selection; the parsed layout is still
        // valid, so reveal it in place instead of rebuilding the document.
        reveal_search_selection(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
}

fn step_search(ui: &AppWindow, shared: &Shared, backwards: bool) {
    let status = {
        let mut controller = shared.tabs.borrow_mut();
        if backwards {
            controller.find_previous()
        } else {
            controller.find_next()
        }
    };
    if status.total > 0 {
        reveal_search_selection(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
}

/// Reveal a search selection in the current layout without rebuilding it.
///
/// F3/Shift+F3 and query edits never change the document revision. Repainting
/// the existing row model is enough; a full rebuild would also re-parse the
/// whole document.
fn reveal_search_selection(ui: &AppWindow, shared: &Shared) {
    if shared.wysiwyg.borrow().layout.is_none() {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        // The rebuild may have scheduled a deferred restore of the viewport
        // from before the search. The match scroll below owns the viewport, so
        // that restore must not run afterwards.
        shared.claim_viewport();
        scroll_search_match_into_view(ui, shared);
        return;
    }
    // A match inside collapsed front matter would be painted on a zero-height
    // row. Expand the card first; the rebuild keeps the viewport anchored.
    wysiwyg::expand_metadata_for_selection(ui, shared);
    wysiwyg::update_selection(shared);
    // `sync_caret` would scroll with `caret-y`, which lives in the
    // `ListView` average-height space; tall image/table rows make that
    // estimate drift. The match scroll below owns the viewport instead.
    ui.set_suppress_caret_scroll(true);
    wysiwyg::sync_caret(ui, shared);
    // Moving the selection changes the active row and can reveal its Markdown
    // markers. That rewrap makes `sync_caret` schedule a deferred restore of
    // the pre-search viewport. Search navigation owns the viewport: without
    // invalidating the restore, its timer runs after the reveal and pulls the
    // viewport back to the old section, so Enter appears to do nothing even
    // though the match is selected.
    shared.claim_viewport();
    scroll_search_match_into_view(ui, shared);
    ui.set_suppress_caret_scroll(false);
    refresh_ui_status(ui, shared);
}

/// Put the current search match near the viewport top.
///
/// Uses the same source-row anchor as outline jumps: the target row is chosen
/// from the real row heights and the `ListView` anchor is the average-height
/// row index, so fixed-height image rows, tables and headings between the old
/// and new viewport cannot push the match out of view.
fn scroll_search_match_into_view(ui: &AppWindow, shared: &Shared) {
    let scroll = {
        let controller = shared.tabs.borrow();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let offset = controller.selection().start;
        let row = layout.row_for_offset(offset);
        wysiwyg::scroll_top_for_row(ui, layout, row, 120.0)
    };
    ui.invoke_scroll_wysiwyg_to(scroll);
}

fn close_search(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    shared.tabs.borrow_mut().clear_search();
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
}

/// Esc closes the find/replace bar from any editor focus owner, not only while
/// the find or replace input itself has focus.
pub(crate) fn close_search_on_escape(ui: &AppWindow, shared: &Shared, text: &str) -> bool {
    if is_search_escape(text, ui.get_search_visible()) {
        close_search(ui, shared);
        true
    } else {
        false
    }
}

fn is_search_escape(text: &str, search_visible: bool) -> bool {
    text == "\u{001b}" && search_visible
}

/// A single-line `LineEdit` cannot render a raw line break. Multi-line
/// selections are shown with a visible marker while the controller still
/// receives the original newline, so a prefilled search keeps matching
/// multi-line source text.
const SEARCH_LINE_BREAK_MARKER: char = '↵';

fn to_single_line_search_display(text: &str) -> String {
    let mut display = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                display.push(SEARCH_LINE_BREAK_MARKER);
            }
            '\n' => display.push(SEARCH_LINE_BREAK_MARKER),
            other => display.push(other),
        }
    }
    display
}

fn search_needle_from_display(display: &str) -> String {
    let mut needle = String::with_capacity(display.len());
    let mut chars = display.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            SEARCH_LINE_BREAK_MARKER | '\n' => needle.push('\n'),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                needle.push('\n');
            }
            other => needle.push(other),
        }
    }
    needle
}

fn reset_search_ui(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    ui.set_search_replace_mode(false);
    ui.set_search_query("".into());
    ui.set_search_replacement("".into());
    shared.tabs.borrow_mut().clear_search();
}

fn replace_current(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.tabs.borrow_mut().replace_current(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        schedule_recovery(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_search_input();
}

fn replace_all(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.tabs.borrow_mut().replace_all(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        schedule_recovery(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_search_input();
}

fn search_key(ui: &AppWindow, shared: &Shared, text: &str, control: bool, shift: bool) -> bool {
    if close_search_on_escape(ui, shared, text) {
        return true;
    }
    if text == "\n" || text == "\u{F706}" {
        step_search(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        match text.to_lowercase().as_str() {
            "f" => {
                ui.set_search_replace_mode(false);
                ui.invoke_focus_search();
                return true;
            }
            "h" => {
                ui.set_search_replace_mode(true);
                ui.invoke_focus_search();
                return true;
            }
            _ => {}
        }
    }
    false
}

fn replace_key(ui: &AppWindow, shared: &Shared, text: &str, control: bool, shift: bool) -> bool {
    if close_search_on_escape(ui, shared, text) {
        return true;
    }
    if text == "\n" {
        replace_current(ui, shared);
        return true;
    }
    if text == "\u{F706}" {
        step_search(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        match text.to_lowercase().as_str() {
            "f" => {
                ui.set_search_replace_mode(false);
                ui.invoke_focus_search();
                return true;
            }
            "h" => {
                ui.set_search_replace_mode(true);
                ui.invoke_focus_search();
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Recompute the outline and word count for the current document revision.
fn refresh_document_meta(ui: &AppWindow, shared: &Shared) {
    let (key, cached, source) = {
        let controller = shared.tabs.borrow();
        let key = (
            controller.document_serial(),
            controller.document().revision(),
        );
        if shared.meta_key.get() == Some(key) {
            drop(controller);
            sync_outline_availability(ui, shared);
            return;
        }
        let cached = shared.analysis_cache_analysis(key);
        let source = cached
            .is_none()
            .then(|| controller.document().text().to_owned());
        (key, cached, source)
    };
    let document_analysis = match cached {
        Some(analysis) => analysis,
        None => {
            let source = source.unwrap_or_default();
            let document = chainnote::core::markdown::parse(&source);
            let cache = AnalysisCache::from_doc(&document);
            let analysis = cache.analysis();
            shared.store_analysis_cache(key, cache);
            analysis
        }
    };
    apply_document_meta(ui, shared, key, document_analysis);
}

/// Publish an analysis that was computed from the same parsed revision.
///
/// Rich-layout rebuilds already parse the document, so the bridge hands that
/// analysis here instead of letting the debounced meta pass parse the whole
/// document a second time. Source-mode and local-edit paths keep using
/// [`refresh_document_meta`].
pub(crate) fn apply_document_meta(
    ui: &AppWindow,
    shared: &Shared,
    key: (u64, u64),
    document_analysis: DocumentAnalysis,
) {
    if shared.meta_key.get() == Some(key) {
        sync_outline_availability(ui, shared);
        return;
    }
    if shared
        .meta_key
        .get()
        .is_some_and(|(serial, _)| serial != key.0)
    {
        shared.outline_collapsed.borrow_mut().clear();
    }
    let availability_changed =
        shared.outline_published_available.get() != active_outline_available(shared);
    let same_shape = {
        let outline = shared.outline.borrow();
        outline.len() == document_analysis.outline.len()
            && outline
                .iter()
                .zip(&document_analysis.outline)
                .all(|(old, new)| old.level == new.level && old.text == new.text)
    };
    if same_shape {
        // Only source offsets/words changed: keep the outline model entries and
        // remap collapsed keys to the shifted heading starts by index.
        {
            let old_outline = shared.outline.borrow();
            let mut collapsed = shared.outline_collapsed.borrow_mut();
            if !collapsed.is_empty() {
                let mut next = HashSet::with_capacity(collapsed.len());
                for (old, new) in old_outline.iter().zip(&document_analysis.outline) {
                    if collapsed.contains(&old.source_range.start) {
                        next.insert(new.source_range.start);
                    }
                }
                *collapsed = next;
            }
        }
        *shared.outline.borrow_mut() = document_analysis.outline;
        shared.meta_key.set(Some(key));
        set_status_words(ui, &document_analysis.stats);
        if availability_changed {
            refresh_outline_model(ui, shared);
        } else {
            refresh_outline_active(ui, shared);
        }
        return;
    }
    *shared.outline.borrow_mut() = document_analysis.outline;
    shared.meta_key.set(Some(key));
    set_status_words(ui, &document_analysis.stats);
    refresh_outline_model(ui, shared);
}

fn set_status_words(ui: &AppWindow, stats: &analysis::TextStats) {
    ui.set_status_words(
        i18n::trf(
            "{words} words · about {minutes} min",
            &[
                ("words", stats.words.to_string()),
                ("minutes", stats.reading_minutes.to_string()),
            ],
        )
        .into(),
    );
}

/// Rebuild the visible outline rows from the current collapse state.
fn refresh_outline_model(ui: &AppWindow, shared: &Shared) {
    let available = active_outline_available(shared);
    shared.outline_published_available.set(available);
    if !available {
        shared.outline_model.set_vec(Vec::new());
        refresh_outline_active(ui, shared);
        return;
    }
    let collapsed_flags = {
        let outline = shared.outline.borrow();
        let collapsed = shared.outline_collapsed.borrow();
        outline
            .iter()
            .map(|item| collapsed.contains(&item.source_range.start))
            .collect::<Vec<_>>()
    };
    let outline = shared.outline.borrow();
    let visible = analysis::visible_outline_indices(&outline, &collapsed_flags);
    let entries: Vec<OutlineEntry> = visible
        .iter()
        .map(|&index| {
            let item = &outline[index];
            OutlineEntry {
                level: i32::from(item.level),
                text: if item.text.is_empty() {
                    i18n::tr("(Untitled heading)").into()
                } else {
                    item.text.as_str().into()
                },
                source_index: index as i32,
                has_children: analysis::heading_has_children(&outline, index),
                collapsed: collapsed_flags[index],
            }
        })
        .collect();
    drop(outline);
    shared.outline_model.set_vec(entries);
    refresh_outline_active(ui, shared);
}

pub(crate) fn toggle_outline_item(ui: &AppWindow, shared: &Shared, source_index: i32) {
    if !active_outline_available(shared) {
        return;
    }
    let Some(index) = usize::try_from(source_index).ok() else {
        return;
    };
    let Some(start) = shared
        .outline
        .borrow()
        .get(index)
        .map(|item| item.source_range.start)
    else {
        return;
    };
    if !analysis::heading_has_children(&shared.outline.borrow(), index) {
        return;
    }
    {
        let mut collapsed = shared.outline_collapsed.borrow_mut();
        if !collapsed.remove(&start) {
            collapsed.insert(start);
        }
    }
    refresh_outline_model(ui, shared);
}

pub(crate) fn toggle_outline(ui: &AppWindow) {
    let visible = !ui.get_outline_visible();
    ui.set_outline_visible(visible);
}

pub(crate) fn refresh_outline_active(ui: &AppWindow, shared: &Shared) {
    if !active_outline_available(shared) {
        ui.set_outline_active_index(-1);
        return;
    }
    let cursor = shared.tabs.borrow().cursor();
    let outline = shared.outline.borrow();
    let Some(active) = analysis::active_outline_index(&outline, cursor) else {
        ui.set_outline_active_index(-1);
        return;
    };
    let collapsed_flags = {
        let collapsed = shared.outline_collapsed.borrow();
        outline
            .iter()
            .map(|item| collapsed.contains(&item.source_range.start))
            .collect::<Vec<_>>()
    };
    let visible = analysis::visible_outline_indices(&outline, &collapsed_flags);
    let selected = if visible.contains(&active) {
        Some(active)
    } else {
        visible
            .iter()
            .rev()
            .copied()
            .find(|&index| index < active && outline[index].level < outline[active].level)
    };
    ui.set_outline_active_index(selected.map_or(-1, |index| index as i32));
}

fn schedule_document_meta(ui: &AppWindow, shared: &Shared) {
    let generation = shared.meta_generation.get().wrapping_add(1);
    shared.meta_generation.set(generation);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(
        Duration::from_millis(DOCUMENT_META_DEBOUNCE_MS),
        move || {
            if shared.meta_generation.get() != generation {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            refresh_document_meta(&ui, &shared);
        },
    );
}

pub(crate) fn jump_to_outline(ui: &AppWindow, shared: &Shared, index: i32) {
    if !active_outline_available(shared) {
        return;
    }
    let Some(item) = shared.outline.borrow().get(index.max(0) as usize).cloned() else {
        return;
    };
    jump_to_source_offset(ui, shared, item.source_range.start);
}

/// Jump to a percent-decoded heading fragment in the active document.
///
/// A missing anchor is a status-bar notice, not a modal: the caret, selection,
/// viewport and document bytes stay unchanged.
fn jump_to_anchor(ui: &AppWindow, shared: &Shared, fragment: &str) {
    let offset = {
        let controller = shared.tabs.borrow();
        analysis::anchor_offset(controller.document().text(), fragment)
    };
    let Some(offset) = offset else {
        set_transient_error(
            ui,
            shared,
            i18n::trf(
                "The document has no heading anchor: {anchor}",
                &[("anchor", fragment.to_owned())],
            ),
        );
        ui.invoke_focus_editor();
        return;
    };
    jump_to_source_offset(ui, shared, offset);
}

/// Shared outline/anchor navigation: move the caret, reveal the row and keep
/// the existing Source-mode caret scrolling path.
fn jump_to_source_offset(ui: &AppWindow, shared: &Shared, offset: usize) {
    wysiwyg::hide_inline_link_completion(ui, shared);
    // Cancel a top-scroll animation from a previous click before moving.
    shared
        .top_scroll_generation
        .set(shared.top_scroll_generation.get().wrapping_add(1));
    shared.tabs.borrow_mut().jump_to(offset);
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        ui.set_suppress_caret_scroll(true);
        // Jumping changes only the cursor. Rebuilding every row would reset
        // the ListView model and make the jump a two-step scroll; update the
        // selection/caret rows in place instead.
        if shared.wysiwyg.borrow().layout.is_some() {
            wysiwyg::update_selection(shared);
            wysiwyg::sync_caret(ui, shared);
        } else {
            wysiwyg::rebuild(ui, shared);
        }
        // Moving the active caret reveals the Markdown markers of the target
        // row, which can rewrap it and make `sync_caret` schedule a deferred
        // restore of the pre-jump viewport. This navigation owns the
        // viewport: invalidate every pending restore before setting the
        // destination scroll, otherwise the timer moves the viewport back to
        // the old section after the jump (the caret and the visible section
        // disagree).
        shared.claim_viewport();
        let scroll = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().map(|layout| {
                let target_row = layout.row_for_offset(offset);
                (
                    target_row,
                    wysiwyg::scroll_top_for_row(ui, layout, target_row, 120.0),
                )
            })
        };
        match scroll {
            Some((0, _)) => {
                // A single programmatic scroll to content-y 0 leaves the top
                // rows above the viewport because ListView clamps positive
                // content-y. Step towards the top like a wheel scroll so its
                // prepend path reaches offset 0 and the first heading is
                // actually visible.
                start_top_scroll(ui, shared);
            }
            Some((_, scroll_top)) => {
                ui.invoke_scroll_wysiwyg_to(scroll_top);
            }
            None => {}
        }
        // Clicking the outline row can leave Slint focus on the list.
        // Restore the editor's hidden IME input after the jump so arrows and
        // Enter immediately work at the destination.
        ui.invoke_focus_hidden();
        if !matches!(scroll, Some((0, _))) {
            ui.set_suppress_caret_scroll(false);
        }
    } else {
        load_window(ui, shared, ScrollTarget::Caret);
    }
    refresh_outline_active(ui, shared);
    refresh_ui_status(ui, shared);
}

fn start_top_scroll(ui: &AppWindow, shared: &Shared) {
    let generation = shared.top_scroll_generation.get().wrapping_add(1);
    shared.top_scroll_generation.set(generation);
    step_top_scroll(ui.as_weak(), shared.clone(), generation, 0);
}

fn step_top_scroll(weak: slint::Weak<AppWindow>, shared: Shared, generation: u64, attempt: u8) {
    let Some(ui) = weak.upgrade() else {
        return;
    };
    if shared.top_scroll_generation.get() != generation {
        return;
    }
    let current = ui.get_editor_scroll_y();
    if current < -1.0 && attempt < 200 {
        // Halve the remaining distance so long documents converge quickly,
        // but keep wheel-sized steps near the top where ListView's prepend
        // path needs several layout passes to settle at offset 0.
        let step = (-current * 0.5).max(120.0);
        let next = (current + step).min(0.0);
        ui.invoke_scroll_wysiwyg_to(-next);
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(16), move || {
            step_top_scroll(weak, shared, generation, attempt + 1);
        });
        return;
    }
    ui.invoke_scroll_wysiwyg_to(0.0);
    ui.invoke_focus_hidden();
    ui.set_suppress_caret_scroll(false);
}

/// Keyboard commands that stay available while a read-only image tab is active.
///
/// Editing, search, save, mode and formatting shortcuts are intentionally
/// omitted: the hidden input keeps focus for tab/window navigation, but an
/// image must never reach a text edit path.
pub(crate) fn handle_image_tab_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if text == "\u{1b}" && ui.get_more_visible() {
        ui.set_more_visible(false);
        ui.invoke_focus_editor();
        return true;
    }
    if text == "\u{9}" && control {
        switch_tab(ui, shared, shift);
        return true;
    }
    if !shortcut::is_primary(control) {
        return false;
    }
    match text.to_lowercase().as_str() {
        "," if !shift => {
            open_settings(ui, shared);
            true
        }
        "n" if !shift => {
            new_tab(ui, shared);
            true
        }
        "o" if shift => {
            toggle_outline(ui);
            true
        }
        "o" => {
            request_action(ui, shared, PendingAction::Open);
            true
        }
        "k" if shift => {
            choose_workspace_folder(ui, shared);
            true
        }
        "b" if shift => {
            toggle_folder_sidebar(ui, shared);
            true
        }
        "w" if !shift => {
            request_close_active_tab(ui, shared);
            true
        }
        "q" if !shift => {
            request_window_close(ui, shared);
            true
        }
        _ => false,
    }
}

/// Shared block-format keyboard mapping for Wysiwyg and Source.
pub(crate) fn block_shortcut(text: &str, shift: bool) -> Option<BlockStyle> {
    match (text, shift) {
        ("1", false) => Some(BlockStyle::Heading(1)),
        ("2", false) => Some(BlockStyle::Heading(2)),
        ("3", false) => Some(BlockStyle::Heading(3)),
        ("4", false) => Some(BlockStyle::Heading(4)),
        ("5", false) => Some(BlockStyle::Heading(5)),
        ("6", false) => Some(BlockStyle::Heading(6)),
        ("8", true) | ("*", true) => Some(BlockStyle::UnorderedList),
        ("7", true) | ("&", true) => Some(BlockStyle::OrderedList),
        ("9", true) | ("(", true) => Some(BlockStyle::Quote),
        ("t", true) => Some(BlockStyle::TaskList),
        ("`", true) => Some(BlockStyle::CodeFence),
        _ => None,
    }
}

pub(crate) fn apply_block_style(ui: &AppWindow, shared: &Shared, style: BlockStyle) {
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg && wysiwyg::selection_in_table(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error(i18n::tr(
                "Cannot apply block formatting in a table cell; use Tab to move between cells or switch to Source.",
            ));
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg
        && wysiwyg::selection_touches_code_block(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error(i18n::tr(
                "Cannot apply list/quote block formatting inside a code block; leave the code block first.",
            ));
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    let changed = shared.tabs.borrow_mut().toggle_block_style(style);
    if changed {
        after_edit(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}

pub(crate) fn apply_indent(ui: &AppWindow, shared: &Shared, outdent: bool) {
    if shared.tabs.borrow().is_read_only() {
        set_status_hint(ui, shared, i18n::tr("Cannot indent while read-only"));
        ui.invoke_focus_editor();
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg && wysiwyg::selection_in_table(shared)
    {
        set_status_hint(
            ui,
            shared,
            i18n::tr("Cannot indent inside a table cell; use Tab to move between cells."),
        );
        ui.invoke_focus_editor();
        return;
    }
    let indent_width = shared.settings.borrow().editor.indent_width;
    let warn_structure = if !outdent && shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        let tabs = shared.tabs.borrow();
        let controller = tabs.active();
        let selection = controller.selection();
        if selection.is_empty() {
            let source = controller.document().text();
            let cursor = controller.cursor().min(source.len());
            let line_start = source[..cursor].rfind('\n').map_or(0, |index| index + 1);
            let line_end = source[cursor..]
                .find('\n')
                .map_or(source.len(), |index| cursor + index);
            let line = source.get(line_start..line_end).unwrap_or_default();
            let local = cursor.saturating_sub(line_start);
            let first_non_ws = line.len() - line.trim_start_matches([' ', '\t']).len();
            local <= first_non_ws && chainnote::core::wysiwyg::line_starts_structural_marker(line)
        } else {
            false
        }
    } else {
        false
    };
    let changed = shared
        .tabs
        .borrow_mut()
        .indent_selection(outdent, indent_width);
    if changed {
        after_edit(ui, shared);
        if warn_structure {
            set_status_hint(
                ui,
                shared,
                i18n::tr("Indenting before a Markdown marker may change the block type"),
            );
        }
    } else {
        if outdent {
            set_status_hint(ui, shared, i18n::tr("No indentation to remove"));
        }
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}

/// Application-level keyboard shortcuts shared by the native source input and
/// the virtualized editor's hidden IME input.
///
/// Keeping this in one function prevents Source mode from changing Ctrl+N/W
/// (tab vs. document) or losing folder/settings shortcuts when it moves from a
/// native `TextInput` to the Wysiwyg input bridge.
pub(crate) fn handle_shortcut(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if text == "\u{9}" && control {
        switch_tab(ui, shared, shift);
        return true;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if text == "\u{9}" && !control {
        apply_indent(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        let lowered = text.to_lowercase();
        if let Some(style) = block_shortcut(&lowered, shift) {
            apply_block_style(ui, shared, style);
            return true;
        }
        match lowered.as_str() {
            "," if !shift => {
                open_settings(ui, shared);
                true
            }
            "n" if !shift => {
                new_tab(ui, shared);
                true
            }
            "o" if shift => {
                toggle_outline(ui);
                true
            }
            "o" => {
                request_action(ui, shared, PendingAction::Open);
                true
            }
            "k" if shift => {
                choose_workspace_folder(ui, shared);
                true
            }
            "b" if shift => {
                toggle_folder_sidebar(ui, shared);
                true
            }
            "s" if shift => {
                save_as_current(ui, shared);
                true
            }
            "s" => {
                save_current(ui, shared);
                true
            }
            "w" if !shift => {
                request_close_active_tab(ui, shared);
                true
            }
            "q" if !shift => {
                request_window_close(ui, shared);
                true
            }
            "e" if shift => {
                toggle_mode(ui, shared);
                true
            }
            "e" => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Code);
                true
            }
            "`" if !shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Code);
                true
            }
            "b" if !shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Bold);
                true
            }
            "i" if !shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Italic);
                true
            }
            "x" if shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Strikethrough);
                true
            }
            "k" if !shift => {
                wysiwyg::prepare_link_edit(ui, shared);
                true
            }
            "z" if shift => {
                redo(ui, shared);
                true
            }
            "z" => {
                undo(ui, shared);
                true
            }
            "y" => {
                redo(ui, shared);
                true
            }
            "f" if !shift => {
                open_search(ui, shared, false);
                true
            }
            "h" if !shift => {
                open_search(ui, shared, true);
                true
            }
            _ => false,
        }
    } else if text == "\u{F706}" {
        if ui.get_search_visible() {
            step_search(ui, shared, shift);
            true
        } else {
            false
        }
    } else {
        close_search_on_escape(ui, shared, text)
    }
}

pub(crate) fn after_edit(ui: &AppWindow, shared: &Shared) {
    clear_folder_selection(shared);
    wysiwyg::after_document_change(ui, shared);
    schedule_recovery(ui, shared);
}

/// Rebuild after an edit and translate the viewport anchor through its range.
///
/// Structural deletes (for example removing a fixed-height image line) change
/// the byte offsets before the viewport. Passing the controller's applied edit
/// lets the Wysiwyg bridge keep the same source line at the top instead of
/// resolving the stale offset to a later line.
pub(crate) fn after_edit_with_scroll_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: std::ops::Range<usize>,
    replacement_len: usize,
) {
    clear_folder_selection(shared);
    wysiwyg::after_document_change_edited(ui, shared, range, replacement_len);
    schedule_recovery(ui, shared);
}

pub(crate) fn refresh_ui_status(ui: &AppWindow, shared: &Shared) {
    let transient = shared.transient_error.borrow().clone();
    let (is_image, controller_error) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active().is_image(),
            tabs.active().error_message().is_some(),
        )
    };
    if controller_error {
        // A document error is newer than the shell notice and must take over.
        clear_transient_error(shared);
    }
    if is_image {
        refresh_image_status(
            ui,
            shared,
            if controller_error {
                None
            } else {
                transient.as_deref()
            },
        );
    } else {
        refresh_status(
            ui,
            shared,
            if controller_error {
                None
            } else {
                transient.as_deref()
            },
        );
    }
    ui.set_status_hint(
        shared
            .status_hint
            .borrow()
            .as_deref()
            .unwrap_or_default()
            .into(),
    );
    refresh_tabs(ui, shared);
    sync_outline_availability(ui, shared);
}

/// Show a short status-bar hint without turning it into a document error.
/// Repeated calls replace the previous hint and restart the clear timer.
pub(crate) fn set_status_hint(ui: &AppWindow, shared: &Shared, message: impl Into<String>) {
    let generation = shared.status_hint_generation.get().wrapping_add(1);
    shared.status_hint_generation.set(generation);
    let message = message.into();
    *shared.status_hint.borrow_mut() = Some(message.clone());
    ui.set_status_hint(message.into());
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(2600), move || {
        if shared.status_hint_generation.get() != generation {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        shared.status_hint.borrow_mut().take();
        ui.set_status_hint("".into());
    });
}

/// Whether the active tab publishes headings to the outline list.
fn active_outline_available(shared: &Shared) -> bool {
    shared.tabs.borrow().active().supports_outline()
}

/// Clear or restore the outline list after a mode/path change without a new
/// analysis pass, or just update the active heading when availability is
/// unchanged.
fn sync_outline_availability(ui: &AppWindow, shared: &Shared) {
    if shared.outline_published_available.get() != active_outline_available(shared) {
        refresh_outline_model(ui, shared);
    } else {
        refresh_outline_active(ui, shared);
    }
}

/// Apply one manual display-encoding menu selection (0 = detected encoding).
fn apply_encoding_choice(ui: &AppWindow, shared: &Shared, option: i32) {
    ui.set_encoding_menu_visible(false);
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let serial_before = shared.tabs.borrow().active().document_serial();
    let result = {
        let mut tabs = shared.tabs.borrow_mut();
        let controller = tabs.active_mut();
        if option <= 0 {
            controller.reset_display_encoding()
        } else {
            match SourceEncoding::display_encodings()
                .get(usize::try_from(option - 1).unwrap_or(usize::MAX))
                .copied()
            {
                Some(encoding) => controller.select_display_encoding(encoding),
                None => return,
            }
        }
    };
    let serial_after = shared.tabs.borrow().active().document_serial();
    if serial_after != serial_before {
        invalidate_preview_cache(shared);
        reload_active_tab_keep_layout(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    let _ = result;
    ui.invoke_focus_editor();
}

/// Status bar and window title for a standalone image tab.
fn refresh_image_status(ui: &AppWindow, shared: &Shared, transient_error: Option<&str>) {
    ui.set_context_menu_visible(false);
    let (title, path, controller_error) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active().title(),
            tabs.active()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            tabs.active().error_message().map(str::to_owned),
        )
    };
    let (position, chars, encoding, image_error) = {
        let active = shared.active_image.borrow();
        let Some(image) = active.as_ref() else {
            return finish_image_status(
                ui,
                title,
                path,
                String::new(),
                String::new(),
                String::new(),
                controller_error.or_else(|| transient_error.map(str::to_owned)),
            );
        };
        let position = if image.width > 0 && image.height > 0 {
            format!("{} × {} px", image.width, image.height)
        } else {
            String::new()
        };
        let encoding = image
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_uppercase())
            .unwrap_or_default();
        (
            position,
            human_bytes(image.bytes),
            encoding,
            image.error.clone(),
        )
    };
    finish_image_status(
        ui,
        title,
        path,
        position,
        chars,
        encoding,
        controller_error
            .or(image_error)
            .or_else(|| transient_error.map(str::to_owned)),
    );
}

fn finish_image_status(
    ui: &AppWindow,
    title: String,
    path: String,
    position: String,
    chars: String,
    encoding: String,
    error: Option<String>,
) {
    ui.set_window_title(title.into());
    ui.set_status_path(path.into());
    ui.set_status_position(position.into());
    ui.set_status_selection("".into());
    ui.set_status_chars(chars.into());
    ui.set_status_encoding(encoding.into());
    ui.set_encoding_switchable(false);
    ui.set_encoding_manual(false);
    ui.set_encoding_detected("".into());
    ui.set_encoding_current(0);
    ui.set_encoding_menu_visible(false);
    ui.set_status_line_ending("—".into());
    ui.set_can_undo(false);
    ui.set_can_redo(false);
    ui.set_can_refresh_document(false);
    ui.set_read_only(true);
    ui.set_encoding_read_only(false);
    ui.set_search_count("".into());
    ui.set_status_words("".into());
    ui.set_status_dirty(i18n::tr("Read-only").into());
    match error {
        Some(message) => {
            ui.set_error_message(message.into());
            ui.set_error_visible(true);
        }
        None => {
            ui.set_error_message("".into());
            ui.set_error_visible(false);
        }
    }
}

/// Show a shell-level notice that is not owned by any document tab.
fn set_transient_error(ui: &AppWindow, shared: &Shared, message: impl Into<String>) {
    // The notice describes the action the user just attempted; a previous
    // document error must not shadow it.
    shared.tabs.borrow_mut().dismiss_error();
    *shared.transient_error.borrow_mut() = Some(message.into());
    refresh_ui_status(ui, shared);
}

fn clear_transient_error(shared: &Shared) {
    shared.transient_error.borrow_mut().take();
}

/// Dismiss both the shell notice and the active document error.
fn dismiss_all_errors(shared: &Shared) {
    clear_transient_error(shared);
    shared.status_hint.borrow_mut().take();
    shared.tabs.borrow_mut().dismiss_error();
}

/// A document error wins over a shell notice; `refresh_ui_status` clears the
/// notice whenever the active controller reports a newer error.
fn visible_error_message<'a>(
    transient: Option<&'a str>,
    controller: Option<&'a str>,
) -> Option<&'a str> {
    controller.or(transient)
}

fn refresh_tabs(ui: &AppWindow, shared: &Shared) {
    let tabs = shared.tabs.borrow();
    let active = tabs.active_index();
    let mut entries = Vec::new();
    let mut pinned = Vec::new();
    let mut key = Vec::new();
    for (index, tab) in tabs.tabs().iter().enumerate() {
        let entry = TabEntry {
            index: index as i32,
            title: tab.controller().tab_title().into(),
            dirty: tab.controller().is_dirty(),
            active: index == active,
            locked: tab.is_locked(),
        };
        key.push(TabEntryKey {
            title: entry.title.to_string(),
            dirty: entry.dirty,
            active: entry.active,
            locked: entry.locked,
        });
        if entry.locked {
            pinned.push(entry);
        } else {
            entries.push(entry);
        }
    }
    drop(tabs);
    if *shared.tab_entries_key.borrow() == key {
        return;
    }
    *shared.tab_entries_key.borrow_mut() = key;
    shared.pinned_tab_model.set_vec(pinned);
    shared.tab_model.set_vec(entries);
    keep_active_tab_visible(ui, shared, active);
}

fn keep_active_tab_visible(ui: &AppWindow, shared: &Shared, active: usize) {
    // Stacked tabs are all laid out in a wrapping grid; there is no horizontal
    // scroll range to bring the active tab into view.
    if ui.get_tab_stacking() {
        return;
    }
    // Locked tabs live in the fixed prefix and are always visible. The scroll
    // strip only contains the unlocked tabs, so translate the manager index
    // into that group before calculating the scroll offset.
    let pinned_count = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .take_while(|tab| tab.is_locked())
        .count();
    let Some(visual_active) = unlocked_tab_index(active, pinned_count) else {
        return;
    };
    let Some(scroll_x) = tab_scroll_target(
        visual_active,
        ui.get_tab_width(),
        ui.get_tab_pitch(),
        ui.get_tabs_visible_width(),
        ui.get_tabs_scroll_x(),
    ) else {
        return;
    };
    ui.set_tabs_scroll_x(scroll_x);
}

/// Index of an active tab within the scrollable unlocked group.
///
/// Locked tabs live in the fixed prefix and are always visible, so they have no
/// visual index in the scroll strip.
fn unlocked_tab_index(active: usize, pinned_count: usize) -> Option<usize> {
    active.checked_sub(pinned_count)
}

/// Scroll offset that brings `active` into the tab viewport.
///
/// Returns `None` before the first layout pass: a zero/tiny viewport must not
/// be treated as 1 px, otherwise the initial multi-tab strip scrolls right and
/// hides the first active tab. `tabs-viewport-changed` retries after layout.
fn tab_scroll_target(
    active: usize,
    tab_width: f32,
    tab_pitch: f32,
    viewport: f32,
    current_scroll_x: f32,
) -> Option<f32> {
    if !viewport.is_finite() || viewport <= 1.0 {
        return None;
    }
    let tab_width = tab_width.max(1.0);
    let tab_pitch = tab_pitch.max(tab_width);
    let left = active as f32 * tab_pitch;
    let right = left + tab_width;
    let mut offset = (-current_scroll_x).max(0.0);
    if left < offset {
        offset = left;
    } else if right > offset + viewport {
        offset = right - viewport;
    }
    Some(-offset.max(0.0))
}

/// Horizontal tab-strip offset after one mouse-wheel step.
///
/// A vertical wheel over the strip is translated to horizontal movement by
/// the UI. `None` means the strip fits (or the values are not usable yet), so
/// the event should not move the viewport.
fn tab_wheel_target(delta: f32, current_scroll_x: f32, viewport: f32, content: f32) -> Option<f32> {
    if !delta.is_finite() || delta == 0.0 {
        return None;
    }
    if !viewport.is_finite()
        || viewport <= 1.0
        || !content.is_finite()
        || !current_scroll_x.is_finite()
    {
        return None;
    }
    let max_scroll = (content - viewport).max(0.0);
    if max_scroll <= 0.0 {
        return None;
    }
    let next = (current_scroll_x + delta).clamp(-max_scroll, 0.0);
    (next != current_scroll_x).then_some(next)
}

fn refresh_recent(shared: &Shared) {
    let entries: Vec<SharedString> = shared
        .tabs
        .borrow()
        .recent_folders()
        .iter()
        .map(|path| SharedString::from(path.display().to_string()))
        .collect();
    shared.recent_model.set_vec(entries);
}

fn choose_workspace_folder(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let window_handle = ui.window().window_handle();
    match file_dialog::open_folder(Some(&window_handle)) {
        Ok(Some(path)) => open_workspace_folder(ui, shared, &path),
        Ok(None) => ui.invoke_focus_editor(),
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(error.user_message());
            refresh_ui_status(ui, shared);
            ui.invoke_focus_editor();
        }
    }
}

fn open_workspace_folder(ui: &AppWindow, shared: &Shared, path: &Path) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    shared.folder_menu_target.borrow_mut().take();
    shared.folder_context_key.borrow_mut().take();
    clear_folder_selection(shared);
    ui.set_folder_menu_visible(false);
    if shared.folder.borrow().is_open() {
        refresh_folder_context(shared);
    }
    let root = paths::storage_path(&paths::absolute_path(path));
    invalidate_folder_scans(shared);
    schedule_folder_scan(ui, shared, root, FolderScanPurpose::Open);
    ui.invoke_focus_editor();
}

/// Rescan only the affected directories after a file operation.
fn refresh_workspace_paths_data(shared: &Shared, paths: &[PathBuf]) -> Result<(), FolderError> {
    if paths.is_empty() {
        return Ok(());
    }
    invalidate_folder_scans(shared);
    shared.folder.borrow_mut().refresh_paths(paths)
}

fn refresh_workspace_paths(ui: &AppWindow, shared: &Shared, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    match refresh_workspace_paths_data(shared, paths) {
        Ok(()) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not refresh folder: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}

fn push_parent_dir(dirs: &mut Vec<PathBuf>, path: &Path) {
    if let Some(parent) = path.parent() {
        let parent = parent.to_path_buf();
        if !dirs.contains(&parent) {
            dirs.push(parent);
        }
    }
}

fn push_dir(dirs: &mut Vec<PathBuf>, path: &Path) {
    let path = path.to_path_buf();
    if !dirs.contains(&path) {
        dirs.push(path);
    }
}

/// Manual refresh: scan the root and expanded directories on the worker so a
/// huge folder cannot block the UI thread.
fn schedule_workspace_refresh(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some((root, targets)) = current_refresh_request(shared) else {
        return;
    };
    invalidate_folder_scans(shared);
    schedule_folder_refresh(ui, shared, root, targets);
}

fn refresh_workspace_folder_async(ui: &AppWindow, shared: &Shared) {
    schedule_workspace_refresh(ui, shared);
    ui.invoke_focus_editor();
}

fn reopen_workspace_folder(ui: &AppWindow, shared: &Shared) {
    let path = shared.last_folder.borrow().clone();
    let Some(path) = path else {
        return;
    };
    open_workspace_folder(ui, shared, &path);
}

fn toggle_folder_sidebar(ui: &AppWindow, shared: &Shared) {
    if !shared.folder.borrow().is_open() {
        return;
    }
    if !ui.get_folder_sidebar_visible() {
        ui.set_folder_sidebar_visible(true);
        focus_folder_tree_entry(ui, shared);
        return;
    }
    if !ui.get_folder_tree_focused() {
        focus_folder_tree_entry(ui, shared);
        return;
    }
    ui.set_folder_sidebar_visible(false);
    ui.invoke_focus_editor();
}

/// Enter the file tree from the keyboard: prefer the active document's row,
/// then the existing cursor row, then the first row or the workspace root.
fn focus_folder_tree_entry(ui: &AppWindow, shared: &Shared) {
    if !ui.get_folder_visible() || !ui.get_folder_sidebar_visible() {
        ui.invoke_focus_editor();
        return;
    }
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let document_mode = shared.folder.borrow().is_document_mode();
    let active_row = shared.folder.borrow().find_row_index(|row| {
        is_active_folder_row(
            row,
            active_path.as_deref(),
            active_key.as_ref(),
            document_mode,
        )
    });
    let cursor_is_root = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| target.is_root);
    if let Some(index) = active_row {
        select_folder_cursor_index(ui, shared, index);
    } else if let Some(index) = folder_cursor_row_index(shared) {
        select_folder_cursor_index(ui, shared, index);
    } else if cursor_is_root {
        // Preserve a workspace-root cursor when the active document has no
        // visible row in the current tree.
    } else if shared.folder.borrow().row_count() > 0 {
        select_folder_cursor_index(ui, shared, 0);
    } else {
        select_folder_root_target(shared);
    }
    focus_folder_tree_if_visible(ui, shared);
}

fn folder_document_mode(shared: &Shared) -> bool {
    shared.settings.borrow().workspace.folder_display == FolderDisplayMode::Document
}

fn activate_folder_row(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    select_folder_row_target(shared, index);
    if folder_document_mode(shared) {
        let Some(row) = shared.folder.borrow().row(index) else {
            return;
        };
        let (path, allow_missing) = match row.content_path {
            Some(path) => (path, row.is_dir),
            None => (row.path, false),
        };
        open_node_path(ui, shared, &path, allow_missing);
        return;
    }
    let pending_scan = {
        let folder = shared.folder.borrow();
        let Some(row) = folder.row(index) else {
            return;
        };
        row.is_dir
            .then(|| {
                folder
                    .children_scan_needed(&row.path)
                    .unwrap_or(false)
                    .then_some(row.path)
            })
            .flatten()
    };
    if let Some(path) = pending_scan {
        schedule_folder_scan(ui, shared, path, FolderScanPurpose::Expand);
        return;
    }
    let result = shared.folder.borrow_mut().activate(index);
    match result {
        Ok(Some(FolderActivation::Expanded | FolderActivation::Collapsed)) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Ok(Some(FolderActivation::File(path))) => open_folder_file(ui, shared, &path),
        Ok(None) => {}
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not expand folder: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}

fn toggle_folder_row(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    select_folder_row_target(shared, index);
    let pending_scan = {
        let folder = shared.folder.borrow();
        folder.row(index).and_then(|row| {
            (row.is_dir && folder.children_scan_needed(&row.path).unwrap_or(false))
                .then_some(row.path)
        })
    };
    if let Some(path) = pending_scan {
        schedule_folder_scan(ui, shared, path, FolderScanPurpose::Expand);
        return;
    }
    let result = shared.folder.borrow_mut().toggle(index);
    match result {
        Ok(Some(FolderActivation::Expanded | FolderActivation::Collapsed)) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Ok(Some(FolderActivation::File(_)) | None) => {}
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not expand folder: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}

fn select_folder_root_target(shared: &Shared) -> bool {
    let Some(root) = shared.folder.borrow().root().map(Path::to_path_buf) else {
        return false;
    };
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: root,
            is_dir: true,
            is_root: true,
        },
    );
    true
}

fn select_folder_empty_root(shared: &Shared) {
    if shared.tabs.borrow().is_closing() || !select_folder_root_target(shared) {
        return;
    }
    if shared.folder_context_key.borrow_mut().take().is_some() {
        refresh_folder_context(shared);
    }
}

fn open_root_folder_note(ui: &AppWindow, shared: &Shared) {
    if !select_folder_root_target(shared) {
        return;
    }
    let Some(path) = shared.folder.borrow().root_note_path() else {
        return;
    };
    open_node_path(ui, shared, &path, true);
}

fn open_folder_file(ui: &AppWindow, shared: &Shared, path: &Path) {
    open_node_path(ui, shared, path, false);
}

/// Open a file, or a folder note that may not exist yet.
///
/// `allow_missing` must only be true when the caller resolved a folder node.
/// A confirmed `NotFound` becomes a clean path-bound empty document; every
/// other open error still leaves the current document untouched.
fn open_node_path(ui: &AppWindow, shared: &Shared, path: &Path, allow_missing: bool) {
    open_node_path_at(ui, shared, path, allow_missing, None, false);
}

/// Open or activate a Markdown target and, when `fragment` is present, jump to
/// the matching heading after the tab has loaded.
///
/// The fragment is stored on the tab and consumed by `load_active_tab`, which
/// replaces the deferred saved-scroll restore. This avoids the old scroll
/// timer overwriting a jump performed immediately after opening.
fn open_node_path_at(
    ui: &AppWindow,
    shared: &Shared,
    path: &Path,
    allow_missing: bool,
    fragment: Option<&str>,
    force_source: bool,
) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let already_active = shared
        .tabs
        .borrow()
        .active()
        .path()
        .is_some_and(|active| paths::path_key(active) == paths::path_key(path));
    if already_active {
        let id = shared.tabs.borrow().active_id();
        capture_view(ui, shared);
        let _ = shared
            .tabs
            .borrow_mut()
            .active_mut()
            .reset_display_encoding();
        if force_source {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_view_mode(ViewMode::Source);
        }
        let conflict = prepare_active_disk(shared);
        if conflict.is_none()
            && let Some(fragment) = fragment
        {
            shared
                .tabs
                .borrow_mut()
                .set_pending_anchor(id, fragment.to_owned());
        }
        reset_search_ui(ui, shared);
        reveal_active_file_async(ui, shared);
        reload_active_tab_keep_layout(ui, shared);
        if let Some(change) = conflict {
            show_reload_prompt(ui, shared, change);
        }
        ui.invoke_focus_editor();
        return;
    }
    capture_view(ui, shared);
    let result = shared
        .tabs
        .borrow_mut()
        .open_node_in_new_tab(path, allow_missing);
    match result {
        Ok(id) => {
            if force_source {
                shared
                    .tabs
                    .borrow_mut()
                    .active_mut()
                    .set_view_mode(ViewMode::Source);
            }
            let conflict = prepare_active_disk(shared);
            if conflict.is_none()
                && let Some(fragment) = fragment
            {
                shared
                    .tabs
                    .borrow_mut()
                    .set_pending_anchor(id, fragment.to_owned());
            }
            reset_search_ui(ui, shared);
            reveal_active_file_async(ui, shared);
            load_active_tab_keep_layout(ui, shared);
            if let Some(change) = conflict {
                show_reload_prompt(ui, shared, change);
            }
            refresh_recent(shared);
            ui.invoke_focus_editor();
        }
        Err(error) => {
            set_transient_error(
                ui,
                shared,
                i18n::trf(
                    "Could not open {path}: {error}",
                    &[
                        ("path", path.display().to_string()),
                        ("error", error.user_message()),
                    ],
                ),
            );
            ui.invoke_focus_editor();
        }
    }
}

fn open_children_panel_row(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(row) = shared.children_rows.borrow().get(index).cloned() else {
        return;
    };
    let (path, allow_missing) = match row.content_path {
        Some(path) => (path, row.is_dir),
        None => (row.path, false),
    };
    open_node_path(ui, shared, &path, allow_missing);
}

fn show_folder_row_menu(
    ui: &AppWindow,
    shared: &Shared,
    index: i32,
    x: f32,
    y: f32,
    from_keyboard: bool,
) {
    shared.folder_keyboard_flow.set(false);
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(row) = shared.folder.borrow().row(index) else {
        return;
    };
    let has_open_tab = if row.is_dir {
        folder_note_path(&row.path)
            .is_some_and(|note| shared.tabs.borrow().find_tab_by_path(&note).is_some())
    } else {
        shared.tabs.borrow().find_tab_by_path(&row.path).is_some()
    };
    // Use the same rule as `create_child_note`: attachments and dot-prefixed
    // notes (reserved folder-note namespace) have no folder target.
    let can_create_child = row.is_dir || file_ops::note_folder_path(&row.path).is_some();
    let can_paste =
        has_file_paste_source(shared) && folder_paste_target(&row.path, row.is_dir).is_some();
    let menu_target = FolderMenuTarget {
        path: row.path.clone(),
        is_dir: row.is_dir,
        is_root: false,
    };
    set_folder_selection(shared, menu_target.clone());
    *shared.folder_menu_target.borrow_mut() = Some(menu_target);
    *shared.folder_context_key.borrow_mut() = Some(row.path);
    ui.set_folder_menu_on_file(!row.is_dir);
    ui.set_folder_menu_on_dir(row.is_dir);
    ui.set_folder_menu_on_node(true);
    ui.set_folder_menu_on_root(false);
    ui.set_folder_menu_has_open_tab(has_open_tab);
    ui.set_folder_menu_can_create_child(can_create_child);
    ui.set_folder_menu_can_paste(can_paste);
    ui.set_folder_menu_x(x.max(0.0));
    ui.set_folder_menu_y(y.max(0.0));
    ui.set_folder_menu_visible(true);
    wysiwyg::dismiss_context_menu(ui, shared);
    refresh_folder_context(shared);
    shared.folder_keyboard_flow.set(from_keyboard);
    ui.set_folder_menu_selected(if from_keyboard {
        folder_menu_commands(ui)
            .first()
            .map_or(-1, |command| *command as i32)
    } else {
        -1
    });
    ui.invoke_focus_folder_menu();
}

fn show_folder_empty_menu(ui: &AppWindow, shared: &Shared, x: f32, y: f32, from_keyboard: bool) {
    shared.folder_keyboard_flow.set(false);
    if shared.tabs.borrow().is_closing() || ui.get_folder_menu_visible() {
        return;
    }
    let Some(root) = shared.folder.borrow().root().map(Path::to_path_buf) else {
        return;
    };
    let has_open_tab = folder_note_path(&root)
        .is_some_and(|note| shared.tabs.borrow().find_tab_by_path(&note).is_some());
    let can_paste = has_file_paste_source(shared);
    let menu_target = FolderMenuTarget {
        path: root,
        is_dir: true,
        is_root: true,
    };
    set_folder_selection(shared, menu_target.clone());
    *shared.folder_menu_target.borrow_mut() = Some(menu_target);
    shared.folder_context_key.borrow_mut().take();
    ui.set_folder_menu_on_file(false);
    ui.set_folder_menu_on_dir(false);
    ui.set_folder_menu_on_node(false);
    ui.set_folder_menu_on_root(true);
    ui.set_folder_menu_has_open_tab(has_open_tab);
    ui.set_folder_menu_can_create_child(true);
    ui.set_folder_menu_can_paste(can_paste);
    ui.set_folder_menu_x(x.max(0.0));
    ui.set_folder_menu_y(y.max(0.0));
    ui.set_folder_menu_visible(true);
    wysiwyg::dismiss_context_menu(ui, shared);
    refresh_folder_context(shared);
    shared.folder_keyboard_flow.set(from_keyboard);
    ui.set_folder_menu_selected(if from_keyboard {
        folder_menu_commands(ui)
            .first()
            .map_or(-1, |command| *command as i32)
    } else {
        -1
    });
    ui.invoke_focus_folder_menu();
}

pub(crate) fn dismiss_folder_menu(ui: &AppWindow, shared: &Shared) {
    let had_menu = ui.get_folder_menu_visible()
        || shared.folder_menu_target.borrow().is_some()
        || shared.folder_context_key.borrow().is_some();
    shared.folder_menu_target.borrow_mut().take();
    ui.set_folder_menu_visible(false);
    ui.set_folder_menu_selected(-1);
    if shared.folder_context_key.borrow_mut().take().is_some() {
        refresh_folder_context(shared);
    }
    if had_menu {
        finish_folder_keyboard_flow(ui, shared);
    } else {
        shared.folder_keyboard_flow.set(false);
    }
}

fn take_folder_target(ui: &AppWindow, shared: &Shared) -> Option<FolderMenuTarget> {
    let target = shared.folder_menu_target.borrow_mut().take();
    ui.set_folder_menu_visible(false);
    ui.set_folder_menu_selected(-1);
    if shared.folder_context_key.borrow_mut().take().is_some() {
        refresh_folder_context(shared);
    }
    if target.is_none() {
        ui.invoke_focus_editor();
    }
    target
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
enum FolderMenuCommand {
    Open = 0,
    NewChild = 1,
    NewSibling = 2,
    Copy = 3,
    Cut = 4,
    Paste = 5,
    OpenExternal = 6,
    Reveal = 7,
    CopyPath = 8,
    CopyRelativePath = 9,
    Refresh = 10,
    Rename = 11,
    Delete = 12,
    CloseTab = 13,
}

/// Enabled folder-menu commands in visual order. The integer values match the
/// `folder-menu-selected` comparisons in `ui/app-window.slint`.
fn folder_menu_commands(ui: &AppWindow) -> Vec<FolderMenuCommand> {
    let mut commands = Vec::new();
    if ui.get_folder_menu_on_node() {
        commands.push(FolderMenuCommand::Open);
        if ui.get_folder_menu_can_create_child() {
            commands.push(FolderMenuCommand::NewChild);
        }
        commands.push(FolderMenuCommand::NewSibling);
        commands.extend([FolderMenuCommand::Copy, FolderMenuCommand::Cut]);
        if ui.get_folder_menu_can_paste() {
            commands.push(FolderMenuCommand::Paste);
        }
        commands.extend([
            FolderMenuCommand::OpenExternal,
            FolderMenuCommand::Reveal,
            FolderMenuCommand::CopyPath,
            FolderMenuCommand::CopyRelativePath,
            FolderMenuCommand::Refresh,
            FolderMenuCommand::Rename,
            FolderMenuCommand::Delete,
        ]);
        if ui.get_folder_menu_has_open_tab() {
            commands.push(FolderMenuCommand::CloseTab);
        }
    } else if ui.get_folder_menu_on_root() {
        commands.push(FolderMenuCommand::Open);
        commands.push(FolderMenuCommand::NewChild);
        if ui.get_folder_menu_can_paste() {
            commands.push(FolderMenuCommand::Paste);
        }
        commands.extend([
            FolderMenuCommand::OpenExternal,
            FolderMenuCommand::Reveal,
            FolderMenuCommand::CopyPath,
            FolderMenuCommand::CopyRelativePath,
            FolderMenuCommand::Refresh,
        ]);
        if ui.get_folder_menu_has_open_tab() {
            commands.push(FolderMenuCommand::CloseTab);
        }
    }
    commands
}

fn execute_folder_menu_command(ui: &AppWindow, shared: &Shared, command: FolderMenuCommand) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    ui.set_folder_menu_visible(false);
    ui.set_folder_menu_selected(-1);
    match command {
        FolderMenuCommand::Open => folder_context_open(ui, shared),
        FolderMenuCommand::NewChild => {
            folder_context_new(ui, shared, FolderNameAction::CreateChild)
        }
        FolderMenuCommand::NewSibling => {
            folder_context_new(ui, shared, FolderNameAction::CreateSibling)
        }
        FolderMenuCommand::Copy => {
            folder_context_clipboard(ui, shared, file_ops::ClipboardAction::Copy)
        }
        FolderMenuCommand::Cut => {
            folder_context_clipboard(ui, shared, file_ops::ClipboardAction::Cut)
        }
        FolderMenuCommand::Paste => folder_context_paste(ui, shared),
        FolderMenuCommand::OpenExternal => folder_context_open_external(ui, shared),
        FolderMenuCommand::Reveal => folder_context_reveal(ui, shared),
        FolderMenuCommand::CopyPath => folder_context_copy_path(ui, shared, false),
        FolderMenuCommand::CopyRelativePath => folder_context_copy_path(ui, shared, true),
        FolderMenuCommand::Refresh => folder_context_refresh(ui, shared),
        FolderMenuCommand::Rename => folder_context_rename(ui, shared),
        FolderMenuCommand::Delete => folder_context_delete(ui, shared),
        FolderMenuCommand::CloseTab => folder_context_close_tab(ui, shared),
    }
    finish_folder_keyboard_flow(ui, shared);
}

fn handle_folder_menu_key_event(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if !ui.get_folder_menu_visible() {
        return false;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if control || shift || alt {
        return false;
    }
    let commands = folder_menu_commands(ui);
    if commands.is_empty() {
        return false;
    }
    let selected = ui.get_folder_menu_selected();
    let current = commands
        .iter()
        .position(|command| *command as i32 == selected);
    match text {
        "\u{F700}" => {
            let index = match current {
                None | Some(0) => commands.len() - 1,
                Some(index) => index - 1,
            };
            ui.set_folder_menu_selected(commands[index] as i32);
            true
        }
        "\u{F701}" => {
            let index = match current {
                None => 0,
                Some(index) => (index + 1) % commands.len(),
            };
            ui.set_folder_menu_selected(commands[index] as i32);
            true
        }
        "\u{F729}" => {
            ui.set_folder_menu_selected(commands[0] as i32);
            true
        }
        "\u{F72B}" => {
            let last = commands.len() - 1;
            ui.set_folder_menu_selected(commands[last] as i32);
            true
        }
        "\u{000a}" => {
            if let Some(command) = current.map(|index| commands[index]) {
                execute_folder_menu_command(ui, shared, command);
            } else {
                ui.set_folder_menu_selected(commands[0] as i32);
            }
            true
        }
        _ => false,
    }
}

fn folder_tree_dialog_open(ui: &AppWindow) -> bool {
    ui.get_folder_name_visible() || ui.get_folder_delete_visible() || ui.get_folder_move_visible()
}

/// End a file-tree menu/dialog interaction. Keyboard-initiated flows return
/// focus to the tree after the closing dialog/item action; pointer-initiated
/// flows keep the existing editor-focus rule. Dialogs that stay open keep the
/// keyboard origin for their eventual confirm/cancel path.
fn finish_folder_keyboard_flow(ui: &AppWindow, shared: &Shared) {
    if folder_tree_dialog_open(ui) {
        return;
    }
    if ui.get_unsaved_visible() || ui.get_external_visible() {
        shared.folder_keyboard_flow.set(false);
        return;
    }
    if shared.folder_keyboard_flow.replace(false) {
        focus_folder_tree_if_visible(ui, shared);
        if ui.get_folder_visible()
            && ui.get_folder_sidebar_visible()
            && let Some(index) = folder_cursor_row_index(shared)
        {
            schedule_folder_row_visible(ui, index);
        }
    } else {
        ui.invoke_focus_editor();
    }
}

fn sync_folder_root_cursor(ui: &AppWindow, shared: &Shared) {
    let is_root = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| target.is_root);
    ui.set_folder_root_cursor(is_root);
}

fn open_folder_menu_from_keyboard(ui: &AppWindow, shared: &Shared) -> bool {
    if shared.tabs.borrow().is_closing() {
        return false;
    }
    let Some(target) = shared.folder_selection.borrow().clone() else {
        return false;
    };
    if target.is_root {
        let x = ui.get_folder_root_x();
        let y = ui.get_folder_root_bottom_y();
        show_folder_empty_menu(ui, shared, x, y, true);
        return true;
    }
    let Some(index) = ({
        let folder = shared.folder.borrow();
        folder_row_index_for_path(&folder, &target.path)
    }) else {
        return false;
    };
    ensure_folder_row_published(shared, index);
    if let Ok(row) = i32::try_from(index) {
        ui.invoke_ensure_folder_row_visible(row);
    }
    let row_height = ui.get_folder_row_height();
    let list_y = ui.get_folder_view_y();
    let content_y = ui.get_folder_view_content_y();
    let visible_height = ui.get_folder_view_visible_height();
    let row_top = list_y + content_y + index as f32 * row_height;
    let min_y = list_y;
    let max_y = (list_y + visible_height - row_height).max(min_y);
    let y = row_top.clamp(min_y, max_y) + row_height;
    let x = ui.get_folder_view_x() + 32.0;
    show_folder_row_menu(ui, shared, index as i32, x, y, true);
    true
}

fn folder_row_index_for_path(folder: &FolderTree, path: &Path) -> Option<usize> {
    folder.find_row_index(|row| row.path == path).or_else(|| {
        let key = paths::path_key(path);
        folder.find_row_index(|row| paths::path_key(&row.path) == key)
    })
}

fn folder_cursor_row_path(shared: &Shared) -> Option<PathBuf> {
    let selection = shared.folder_selection.borrow();
    let target = selection.as_ref()?;
    (!target.is_root).then(|| target.path.clone())
}

/// Update the visible cursor marker on the model rows touched by a cursor
/// change. Full rebuilds also set this field, so callers that refresh the tree
/// afterwards stay consistent.
fn update_folder_cursor_markers(
    shared: &Shared,
    previous: Option<&FolderMenuTarget>,
    next: Option<&FolderMenuTarget>,
) {
    let old_path = previous
        .filter(|target| !target.is_root)
        .map(|target| target.path.as_path());
    let new_path = next
        .filter(|target| !target.is_root)
        .map(|target| target.path.as_path());
    if old_path == new_path {
        return;
    }
    let folder = shared.folder.borrow();
    let update = |path: &Path, cursor: bool| {
        let Some(index) = folder_row_index_for_path(&folder, path) else {
            return;
        };
        if index >= shared.folder_model.row_count() {
            return;
        }
        let Some(mut entry) = shared.folder_model.row_data(index) else {
            return;
        };
        if entry.cursor != cursor {
            entry.cursor = cursor;
            shared.folder_model.set_row_data(index, entry);
        }
    };
    if let Some(path) = old_path {
        update(path, false);
    }
    if let Some(path) = new_path {
        update(path, true);
    }
}

fn set_folder_selection(shared: &Shared, target: FolderMenuTarget) {
    let previous = shared.folder_selection.borrow().clone();
    update_folder_cursor_markers(shared, previous.as_ref(), Some(&target));
    *shared.folder_selection.borrow_mut() = Some(target);
}

fn clear_folder_selection(shared: &Shared) {
    let previous = shared.folder_selection.borrow_mut().take();
    if let Some(previous) = previous.as_ref() {
        update_folder_cursor_markers(shared, Some(previous), None);
    }
}

fn select_folder_row_target(shared: &Shared, index: usize) {
    let Some(row) = shared.folder.borrow().row(index) else {
        return;
    };
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: row.path,
            is_dir: row.is_dir,
            is_root: false,
        },
    );
}

/// Keep the path-anchored keyboard cursor on a visible row after collapses,
/// rescans, renames or deletions changed the flattened row list.
fn reconcile_folder_selection(shared: &Shared) {
    let mut selection = shared.folder_selection.borrow_mut();
    let Some(target) = selection.as_ref() else {
        return;
    };
    if target.is_root {
        return;
    }
    let target_path = target.path.clone();
    let fallback = {
        let folder = shared.folder.borrow();
        if folder.root().is_none() {
            None
        } else if folder_row_index_for_path(&folder, &target_path).is_some() {
            return;
        } else {
            let mut current = target_path.parent();
            let mut found = None;
            while let Some(path) = current {
                if let Some(index) = folder.find_row_index(|row| row.path == path) {
                    found = folder.row(index).map(|row| (row.path, row.is_dir));
                    break;
                }
                current = path.parent();
            }
            found
        }
    };
    match fallback {
        Some((path, is_dir)) => {
            if let Some(target) = selection.as_mut() {
                target.path = path;
                target.is_dir = is_dir;
                target.is_root = false;
            }
        }
        None => {
            selection.take();
        }
    }
}

fn rebase_folder_selection(shared: &Shared, old_root: &Path, new_root: &Path) {
    let rebased = {
        let target = shared.folder_selection.borrow();
        target.as_ref().and_then(|target| {
            paths::rebase_path(&target.path, old_root, new_root).map(|path| (path, target.is_dir))
        })
    };
    if let Some((path, is_dir)) = rebased {
        *shared.folder_selection.borrow_mut() = Some(FolderMenuTarget {
            path,
            is_dir,
            is_root: false,
        });
    }
}

fn clear_folder_selection_within(shared: &Shared, root: &Path) {
    let within = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| paths::is_within(&target.path, root));
    if within {
        clear_folder_selection(shared);
    }
}

/// Keep keyboard focus in the tree after a tree-origin action so repeated
/// shortcuts work without clicking the row again.
fn focus_folder_tree_if_visible(ui: &AppWindow, shared: &Shared) {
    if ui.get_folder_visible() && ui.get_folder_sidebar_visible() {
        sync_folder_root_cursor(ui, shared);
        ui.invoke_focus_folder_tree();
    } else {
        ui.invoke_focus_editor();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderShortcutAction {
    Copy,
    Cut,
    Paste,
    Delete,
}

fn folder_shortcut_action(
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> Option<FolderShortcutAction> {
    if text == "\u{7f}" && !control && !shift && !alt {
        return Some(FolderShortcutAction::Delete);
    }
    if !shortcut::is_primary(control) || shift || alt {
        return None;
    }
    match text.to_lowercase().as_str() {
        "c" => Some(FolderShortcutAction::Copy),
        "x" => Some(FolderShortcutAction::Cut),
        "v" => Some(FolderShortcutAction::Paste),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderNavigationAction {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Activate,
    Toggle,
    Rename,
    OpenMenu,
    Leave,
}

/// Single-cursor tree navigation keys. Only unmodified keys (plus the
/// conventional Shift+F10 context-menu chord) are consumed so editor and
/// window chords stay untouched when focus is transferred back.
fn folder_navigation_action(
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> Option<FolderNavigationAction> {
    if control || alt {
        return None;
    }
    if text == "\u{F70D}" {
        return (shift && !control && !alt).then_some(FolderNavigationAction::OpenMenu);
    }
    if shift {
        return None;
    }
    match text {
        "\u{F700}" => Some(FolderNavigationAction::Up),
        "\u{F701}" => Some(FolderNavigationAction::Down),
        "\u{F702}" => Some(FolderNavigationAction::Left),
        "\u{F703}" => Some(FolderNavigationAction::Right),
        "\u{F729}" => Some(FolderNavigationAction::Home),
        "\u{F72B}" => Some(FolderNavigationAction::End),
        "\u{000a}" => Some(FolderNavigationAction::Activate),
        " " => Some(FolderNavigationAction::Toggle),
        "\u{F705}" => Some(FolderNavigationAction::Rename),
        "\u{F735}" => Some(FolderNavigationAction::OpenMenu),
        "\u{001b}" => Some(FolderNavigationAction::Leave),
        _ => None,
    }
}

/// Ensure the Slint page model contains the row index while preserving lazy
/// paging for rows the user never reaches.
fn ensure_folder_row_published(shared: &Shared, index: usize) {
    loop {
        let old = shared.folder_model.row_count();
        if old > index {
            break;
        }
        let total = shared.folder.borrow().row_count();
        if old >= total {
            break;
        }
        load_more_folder_rows(shared);
        if shared.folder_model.row_count() == old {
            break;
        }
    }
    let pages = index / FOLDER_PAGE_ROWS + 1;
    let needed = pages.saturating_mul(FOLDER_PAGE_ROWS);
    if shared.folder_row_limit.get() < needed {
        shared.folder_row_limit.set(needed);
    }
}

fn schedule_folder_row_visible(ui: &AppWindow, row: usize) {
    let index = i32::try_from(row).unwrap_or(i32::MAX);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(0), move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_ensure_folder_row_visible(index);
        }
    });
}

fn select_folder_cursor_index(ui: &AppWindow, shared: &Shared, index: usize) -> bool {
    let Some(row) = shared.folder.borrow().row(index) else {
        return false;
    };
    ensure_folder_row_published(shared, index);
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: row.path,
            is_dir: row.is_dir,
            is_root: false,
        },
    );
    ui.set_folder_root_cursor(false);
    schedule_folder_row_visible(ui, index);
    true
}

fn folder_cursor_row_index(shared: &Shared) -> Option<usize> {
    let target = shared.folder_selection.borrow().clone()?;
    if target.is_root {
        return None;
    }
    let folder = shared.folder.borrow();
    folder_row_index_for_path(&folder, &target.path)
}

fn handle_folder_tree_navigation(
    ui: &AppWindow,
    shared: &Shared,
    action: FolderNavigationAction,
) -> bool {
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if !shared.folder.borrow().is_open() {
        return false;
    }
    if action == FolderNavigationAction::Leave {
        clear_folder_selection(shared);
        ui.set_folder_root_cursor(false);
        ui.invoke_focus_editor();
        return true;
    }
    let is_root = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| target.is_root);
    let cursor_index = if is_root {
        None
    } else {
        folder_cursor_row_index(shared)
    };
    let row_count = shared.folder.borrow().row_count();
    match action {
        FolderNavigationAction::Up => {
            if let Some(index) = cursor_index
                && index > 0
            {
                select_folder_cursor_index(ui, shared, index - 1);
            }
        }
        FolderNavigationAction::Down => {
            if let Some(index) = cursor_index {
                if index + 1 < row_count {
                    select_folder_cursor_index(ui, shared, index + 1);
                }
            } else if row_count > 0 {
                select_folder_cursor_index(ui, shared, 0);
            }
        }
        FolderNavigationAction::Home => {
            if row_count > 0 {
                select_folder_cursor_index(ui, shared, 0);
            }
        }
        FolderNavigationAction::End => {
            if row_count > 0 {
                select_folder_cursor_index(ui, shared, row_count - 1);
            }
        }
        FolderNavigationAction::Left => {
            if let Some(index) = cursor_index {
                let Some(row) = shared.folder.borrow().row(index) else {
                    return true;
                };
                if row.is_dir && row.expanded {
                    toggle_folder_row(ui, shared, index as i32);
                    focus_folder_tree_if_visible(ui, shared);
                    return true;
                }
                let Some(parent) = row.path.parent() else {
                    return true;
                };
                let parent_index = shared
                    .folder
                    .borrow()
                    .find_row_index(|candidate| candidate.is_dir && candidate.path == parent);
                if let Some(parent_index) = parent_index {
                    select_folder_cursor_index(ui, shared, parent_index);
                }
            }
        }
        FolderNavigationAction::Right => {
            if let Some(index) = cursor_index {
                let Some(row) = shared.folder.borrow().row(index) else {
                    return true;
                };
                if row.is_dir && !row.expanded {
                    toggle_folder_row(ui, shared, index as i32);
                    focus_folder_tree_if_visible(ui, shared);
                    return true;
                }
                if row.is_dir && row.expanded && index + 1 < row_count {
                    let next_is_child = shared
                        .folder
                        .borrow()
                        .row(index + 1)
                        .is_some_and(|next| next.depth > row.depth);
                    if next_is_child {
                        select_folder_cursor_index(ui, shared, index + 1);
                    }
                }
            } else if row_count > 0 {
                select_folder_cursor_index(ui, shared, 0);
            }
        }
        FolderNavigationAction::Activate => {
            if is_root {
                open_root_folder_note(ui, shared);
                focus_folder_tree_if_visible(ui, shared);
            } else if let Some(index) = cursor_index {
                activate_folder_row(ui, shared, index as i32);
                focus_folder_tree_if_visible(ui, shared);
            } else if row_count > 0 && select_folder_cursor_index(ui, shared, 0) {
                activate_folder_row(ui, shared, 0);
                focus_folder_tree_if_visible(ui, shared);
            }
        }
        FolderNavigationAction::Toggle => {
            if let Some(index) = cursor_index {
                let is_dir = shared
                    .folder
                    .borrow()
                    .row(index)
                    .is_some_and(|row| row.is_dir);
                if is_dir {
                    toggle_folder_row(ui, shared, index as i32);
                    focus_folder_tree_if_visible(ui, shared);
                }
            }
        }
        FolderNavigationAction::Rename => {
            if let Some(index) = cursor_index
                && let Some(row) = shared.folder.borrow().row(index)
            {
                shared.folder_keyboard_flow.set(true);
                show_rename_dialog(ui, shared, row.path, row.is_dir);
            }
        }
        FolderNavigationAction::OpenMenu => {
            open_folder_menu_from_keyboard(ui, shared);
        }
        FolderNavigationAction::Leave => {}
    }
    true
}

/// Route Ctrl+C/X/V and Delete to the selected file-tree node while the tree
/// FocusScope owns the keyboard. Slint reports modifier key presses as private
/// control characters before the actual chord key (for example Control
/// `\u{11}` then `v`); those events must not leave the tree focus.
fn is_modifier_key(text: &str) -> bool {
    matches!(
        text,
        "\u{10}"
            | "\u{11}"
            | "\u{12}"
            | "\u{13}"
            | "\u{14}"
            | "\u{15}"
            | "\u{16}"
            | "\u{17}"
            | "\u{18}"
    )
}

/// Shared editor key handling used by both the focused hidden input and keys
/// transferred out of the file tree, so shortcuts and editing never diverge.
fn handle_editor_key_event(
    ui: &AppWindow,
    shared: &Shared,
    ime_timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    // A client-side IME commit is inserted by dispatching a synthetic key
    // event; let the hidden input handle it without running the editor
    // shortcuts or feeding the text back to fcitx5.
    #[cfg(target_os = "linux")]
    if shared.ime.emitting_commit.get() {
        return false;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    #[cfg(target_os = "linux")]
    if linux_ime_process_key(ui, shared, ime_timer, text, control, shift, alt) {
        return true;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = ime_timer;
    wysiwyg::handle_key(ui, shared, text, control, shift, alt)
}

/// Any key other than the tree shortcuts and navigation keys leaves tree focus
/// and is replayed through the normal editor path, preserving both typing after
/// a tree click and the existing window shortcuts.
fn forward_folder_tree_key_to_editor(
    ui: &AppWindow,
    shared: &Shared,
    ime_timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    clear_folder_selection(shared);
    ui.set_folder_root_cursor(false);
    ui.invoke_focus_editor();
    let handled = handle_editor_key_event(ui, shared, ime_timer, text, control, shift, alt);
    if !handled && !control && !alt {
        // Let the focused hidden TextInput apply the key natively (printable
        // text, native line editing) now that it owns focus again.
        #[cfg(target_os = "linux")]
        let previous = shared.ime.emitting_commit.replace(true);
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        #[cfg(target_os = "linux")]
        shared.ime.emitting_commit.set(previous);
    }
    true
}

fn handle_folder_tree_key_event(
    ui: &AppWindow,
    shared: &Shared,
    ime_timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if text.is_empty() || is_modifier_key(text) {
        return false;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if let Some(action) = folder_navigation_action(text, control, shift, alt)
        && handle_folder_tree_navigation(ui, shared, action)
    {
        return true;
    }
    let Some(action) = folder_shortcut_action(text, control, shift, alt) else {
        return forward_folder_tree_key_to_editor(ui, shared, ime_timer, text, control, shift, alt);
    };
    let Some(target) = shared.folder_selection.borrow().clone() else {
        return forward_folder_tree_key_to_editor(ui, shared, ime_timer, text, control, shift, alt);
    };
    match action {
        FolderShortcutAction::Copy => {
            perform_folder_clipboard(ui, shared, target, file_ops::ClipboardAction::Copy);
        }
        FolderShortcutAction::Cut => {
            perform_folder_clipboard(ui, shared, target, file_ops::ClipboardAction::Cut);
        }
        FolderShortcutAction::Paste => perform_folder_paste(ui, shared, target),
        // Reuse the context-menu delete flow so dirty checks, the trash
        // confirmation dialog, tab closing and parent demotion stay in one path.
        FolderShortcutAction::Delete => {
            shared.folder_keyboard_flow.set(false);
            request_folder_delete(ui, shared, target);
            if ui.get_folder_delete_visible() {
                shared.folder_keyboard_flow.set(true);
                return true;
            }
        }
    }
    focus_folder_tree_if_visible(ui, shared);
    true
}

fn set_folder_error(ui: &AppWindow, shared: &Shared, message: String) {
    shared.tabs.borrow_mut().active_mut().set_error(message);
    refresh_ui_status(ui, shared);
    ui.invoke_focus_editor();
}

fn folder_context_refresh(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let _ = take_folder_target(ui, shared);
    refresh_workspace_folder_async(ui, shared);
}

fn folder_context_open(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    if target.is_dir {
        if let Some(note) = folder_note_path(&target.path) {
            open_node_path(ui, shared, &note, true);
        } else {
            ui.invoke_focus_editor();
        }
    } else {
        open_folder_file(ui, shared, &target.path);
    }
}

fn folder_context_open_external(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    if let Err(error) = opener::open_local_path(&target.path) {
        set_folder_error(ui, shared, error.user_message());
    } else {
        ui.invoke_focus_editor();
    }
}

fn folder_context_reveal(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    let result = if target.is_dir {
        reveal::open_folder(&target.path)
    } else {
        reveal::show_in_folder(&target.path)
    };
    if let Err(error) = result {
        set_folder_error(ui, shared, error.user_message());
    } else {
        ui.invoke_focus_editor();
    }
}

fn folder_context_copy_path(ui: &AppWindow, shared: &Shared, relative: bool) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    let text = if relative {
        if target.is_root {
            ".".to_owned()
        } else {
            let root = shared.folder.borrow().root().map(Path::to_path_buf);
            match root
                .as_deref()
                .and_then(|root| relative_path_text(root, &target.path))
            {
                Some(text) => text,
                None => {
                    set_folder_error(
                        ui,
                        shared,
                        i18n::tr("Could not compute a relative path.").to_owned(),
                    );
                    return;
                }
            }
        }
    } else {
        target.path.display().to_string()
    };
    set_clipboard_text(&text);
    ui.invoke_focus_editor();
}

fn folder_context_clipboard(ui: &AppWindow, shared: &Shared, action: file_ops::ClipboardAction) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    perform_folder_clipboard(ui, shared, target, action);
}

fn perform_folder_clipboard(
    ui: &AppWindow,
    shared: &Shared,
    target: FolderMenuTarget,
    action: file_ops::ClipboardAction,
) {
    if target.is_root {
        ui.invoke_focus_editor();
        return;
    }
    match file_ops::clipboard_entry(&target.path, action) {
        Ok(entry) => {
            if let Some(error) = capture_internal_file_clipboard(shared, entry) {
                set_folder_error(ui, shared, error);
            } else {
                ui.invoke_focus_editor();
            }
        }
        Err(error) => set_folder_error(ui, shared, error.user_message()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FilePasteSource {
    Internal(file_ops::FileClipboard),
    System(Vec<PathBuf>),
}

fn current_system_file_list() -> Option<Vec<PathBuf>> {
    platform_clipboard::read_file_list()
        .ok()
        .filter(|files| !files.is_empty())
}

fn has_file_paste_source(shared: &Shared) -> bool {
    shared.file_clipboard.borrow().is_some() || current_system_file_list().is_some()
}

fn capture_internal_file_clipboard(
    shared: &Shared,
    entry: file_ops::FileClipboard,
) -> Option<String> {
    capture_internal_file_clipboard_with(
        shared,
        entry,
        platform_clipboard::write_file_list,
        current_system_file_list,
    )
}

/// Capture an in-app Copy/Cut entry. Only Copy publishes a system file list;
/// Cut remains an in-process operation because system cut semantics require
/// platform-specific markers and source-file move handling. The system list
/// is read back after a write so the snapshot matches what paste observes.
fn capture_internal_file_clipboard_with(
    shared: &Shared,
    entry: file_ops::FileClipboard,
    write_system: impl FnOnce(&[PathBuf]) -> Result<(), platform_clipboard::FileClipboardError>,
    read_system: impl FnOnce() -> Option<Vec<PathBuf>>,
) -> Option<String> {
    let publish = entry.action == file_ops::ClipboardAction::Copy;
    let source = entry.source.clone();
    *shared.file_clipboard.borrow_mut() = Some(entry);
    let write_error = if publish {
        write_system(std::slice::from_ref(&source))
            .err()
            .map(|error| error.user_message())
    } else {
        None
    };
    *shared.os_file_clipboard_snapshot.borrow_mut() = read_system();
    write_error
}

fn clear_internal_file_clipboard(shared: &Shared) {
    shared.file_clipboard.borrow_mut().take();
    shared.os_file_clipboard_snapshot.borrow_mut().take();
}

fn choose_file_paste_source(
    internal: Option<file_ops::FileClipboard>,
    snapshot: Option<&[PathBuf]>,
    system: Option<Vec<PathBuf>>,
) -> Option<FilePasteSource> {
    match system {
        Some(files) if internal.is_some() && snapshot == Some(files.as_slice()) => {
            internal.map(FilePasteSource::Internal)
        }
        Some(files) => Some(FilePasteSource::System(files)),
        None => internal.map(FilePasteSource::Internal),
    }
}

fn resolve_file_paste_source(shared: &Shared) -> Option<FilePasteSource> {
    let internal = shared.file_clipboard.borrow().clone();
    let snapshot = shared.os_file_clipboard_snapshot.borrow().clone();
    let system = current_system_file_list();
    choose_file_paste_source(internal, snapshot.as_deref(), system)
}

fn folder_context_paste(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    perform_folder_paste(ui, shared, target);
}

fn perform_folder_paste(ui: &AppWindow, shared: &Shared, target: FolderMenuTarget) {
    let Some(paste_target) = folder_paste_target(&target.path, target.is_dir) else {
        ui.invoke_focus_editor();
        return;
    };
    let Some(source) = resolve_file_paste_source(shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if matches!(&source, FilePasteSource::System(_)) {
        clear_internal_file_clipboard(shared);
    }
    match paste_target {
        FolderPasteTarget::Directory(target_dir) => match source {
            FilePasteSource::Internal(clipboard) => {
                match file_ops::paste_entry(&clipboard, &target_dir) {
                    Ok(pasted) => apply_pasted_entry(ui, shared, &clipboard, &pasted),
                    Err(error) => set_folder_error(ui, shared, error.user_message()),
                }
            }
            FilePasteSource::System(sources) => {
                match file_ops::paste_copies(&sources, &target_dir) {
                    Ok(paths) => apply_copied_paths(ui, shared, &paths),
                    Err(error) => set_folder_error(ui, shared, error.user_message()),
                }
            }
        },
        FolderPasteTarget::NoteFile(target_note) => {
            if let Some(note) = file_ops::note_folder_path(&target_note)
                .and_then(|folder| folder_note_path(&folder))
                && paths::path_key(&note) != paths::path_key(&target_note)
                && shared.tabs.borrow().find_tab_by_path(&note).is_some()
            {
                set_folder_error(
                    ui,
                    shared,
                    i18n::tr(
                        "The target folder note is already open in a tab; close it before creating a child node.",
                    )
                    .to_owned(),
                );
                return;
            }
            match source {
                FilePasteSource::Internal(clipboard) => {
                    match file_ops::paste_into_note(&clipboard, &target_note) {
                        Ok(pasted) => apply_pasted_note_child(ui, shared, &clipboard, &pasted),
                        Err(error) => set_folder_error(ui, shared, error.user_message()),
                    }
                }
                FilePasteSource::System(sources) => {
                    match file_ops::paste_copies_into_note(&sources, &target_note) {
                        Ok(pasted) => apply_pasted_note_copies(ui, shared, &pasted),
                        Err(error) => set_folder_error(ui, shared, error.user_message()),
                    }
                }
            }
        }
    }
}

fn clear_file_clipboard_if_matching(shared: &Shared, clipboard: &file_ops::FileClipboard) {
    let mut current = shared.file_clipboard.borrow_mut();
    if current.as_ref() == Some(clipboard) {
        *current = None;
        shared.os_file_clipboard_snapshot.borrow_mut().take();
    }
}

fn apply_copied_paths(ui: &AppWindow, shared: &Shared, paths: &[PathBuf]) {
    for path in paths {
        shared.folder.borrow_mut().reveal(path);
    }
    let mut dirs = Vec::new();
    for path in paths {
        push_parent_dir(&mut dirs, path);
    }
    refresh_workspace_paths(ui, shared, &dirs);
    save_session(ui, shared);
    ui.invoke_focus_editor();
}

fn apply_pasted_entry(
    ui: &AppWindow,
    shared: &Shared,
    clipboard: &file_ops::FileClipboard,
    pasted: &file_ops::PastedEntry,
) {
    if pasted.action == file_ops::ClipboardAction::Cut {
        clear_file_clipboard_if_matching(shared, clipboard);
        apply_moved_entry(ui, shared, &clipboard.source, &pasted.path, pasted.is_dir);
    } else {
        apply_copied_paths(ui, shared, std::slice::from_ref(&pasted.path));
    }
}

fn apply_pasted_note_child(
    ui: &AppWindow,
    shared: &Shared,
    clipboard: &file_ops::FileClipboard,
    pasted: &file_ops::PastedNoteChild,
) {
    if pasted.action == file_ops::ClipboardAction::Cut {
        clear_file_clipboard_if_matching(shared, clipboard);
    }
    let moved = (pasted.action == file_ops::ClipboardAction::Cut).then_some((
        clipboard.source.as_path(),
        pasted.path.as_path(),
        pasted.is_dir,
    ));
    apply_pasted_note_paths(
        ui,
        shared,
        &pasted.target_note,
        &pasted.note,
        std::slice::from_ref(&pasted.path),
        moved,
    );
}

fn apply_pasted_note_copies(ui: &AppWindow, shared: &Shared, pasted: &file_ops::PastedNoteCopies) {
    apply_pasted_note_paths(
        ui,
        shared,
        &pasted.target_note,
        &pasted.note,
        &pasted.paths,
        None,
    );
}

fn apply_pasted_note_paths(
    ui: &AppWindow,
    shared: &Shared,
    target_note: &Path,
    note: &Path,
    pasted_paths: &[PathBuf],
    moved: Option<(&Path, &Path, bool)>,
) {
    if let Some(folder) = note.parent() {
        set_folder_selection(
            shared,
            FolderMenuTarget {
                path: folder.to_path_buf(),
                is_dir: true,
                is_root: false,
            },
        );
    }
    let old_active = shared.tabs.borrow().path().map(Path::to_path_buf);
    shared.tabs.borrow_mut().rename_paths(target_note, note);
    shared
        .tabs
        .borrow_mut()
        .sync_node_move_references(target_note, note);
    let mut warning = None;
    let mut demoted = None;
    if let Some((source, destination, is_dir)) = moved {
        shared.tabs.borrow_mut().rename_paths(source, destination);
        if is_dir {
            shared
                .folder
                .borrow_mut()
                .rebase_expanded(source, destination);
        }
        demoted = demote_source_parent_after_move(shared, source, &mut warning);
    }
    let mut dirs = Vec::new();
    push_parent_dir(&mut dirs, target_note);
    if let Some(folder) = note.parent() {
        push_dir(&mut dirs, folder);
    }
    for path in pasted_paths {
        push_parent_dir(&mut dirs, path);
    }
    if let Some((source, destination, _)) = moved {
        push_parent_dir(&mut dirs, source);
        if let Some(grandparent) = source.parent().and_then(Path::parent) {
            push_dir(&mut dirs, grandparent);
        }
        push_parent_dir(&mut dirs, destination);
    }
    refresh_workspace_paths(ui, shared, &dirs);
    // The folder may have been created or adopted by this promotion, so
    // expand and reveal pasted children after the tree has rescanned.
    for path in pasted_paths {
        shared.folder.borrow_mut().reveal(path);
    }
    refresh_folder(ui, shared);
    refresh_tabs(ui, shared);
    refresh_recent(shared);
    refresh_ui_status(ui, shared);

    let promoted_active = old_active
        .as_deref()
        .is_some_and(|path| paths::path_key(path) == paths::path_key(target_note));
    let demoted_active = demoted.as_ref().is_some_and(|demoted| {
        shared
            .tabs
            .borrow()
            .path()
            .is_some_and(|path| paths::path_key(path) == paths::path_key(&demoted.restored))
    });
    let moved_active = moved.is_some_and(|(source, _, _)| {
        old_active
            .as_deref()
            .is_some_and(|path| paths::is_within(path, source))
    });
    if (promoted_active || demoted_active)
        || (moved_active && shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg)
    {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    }
    schedule_recovery(ui, shared);
    save_session(ui, shared);
    if let Some(warning) = warning {
        set_folder_error(ui, shared, warning);
    } else {
        ui.invoke_focus_editor();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FolderPasteTarget {
    Directory(PathBuf),
    NoteFile(PathBuf),
}

/// Resolve a Paste menu action for a file-tree context target.
///
/// Folder nodes (including the workspace root) paste into themselves. A
/// promotable Markdown file node pastes as its child (promoting the file to a
/// folder node); other leaf files fall back to their containing directory.
fn folder_paste_target(path: &Path, is_dir: bool) -> Option<FolderPasteTarget> {
    if is_dir {
        Some(FolderPasteTarget::Directory(path.to_path_buf()))
    } else if file_ops::note_folder_path(path).is_some() {
        Some(FolderPasteTarget::NoteFile(path.to_path_buf()))
    } else {
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| FolderPasteTarget::Directory(parent.to_path_buf()))
    }
}

fn folder_context_new(ui: &AppWindow, shared: &Shared, action: FolderNameAction) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    show_folder_new_dialog(ui, shared, action, target);
}

fn show_folder_new_dialog(
    ui: &AppWindow,
    shared: &Shared,
    action: FolderNameAction,
    target: FolderMenuTarget,
) {
    if action == FolderNameAction::CreateChild {
        if !target.is_dir && file_ops::note_folder_path(&target.path).is_none() {
            return;
        }
    } else if action == FolderNameAction::CreateSibling {
        if target.is_root || target.path.parent().is_none() {
            return;
        }
    } else if !target.is_dir {
        return;
    }
    let location = if action == FolderNameAction::CreateChild {
        if target.is_dir {
            folder_location_text(shared, &target.path)
        } else {
            target
                .path
                .parent()
                .map(|parent| folder_location_text(shared, parent))
                .unwrap_or_default()
        }
    } else if action == FolderNameAction::CreateSibling {
        target
            .path
            .parent()
            .map(|parent| folder_location_text(shared, parent))
            .unwrap_or_default()
    } else {
        folder_location_text(shared, &target.path)
    };
    let (kind, title, subtitle, label, hint, value, suffix, confirm) = match action {
        FolderNameAction::CreateFile => (
            0,
            i18n::tr("New file").to_owned(),
            i18n::tr("Create a new Markdown note").to_owned(),
            i18n::tr("Node title").to_owned(),
            i18n::tr(
                "Enter a title only; a .md file will be created and existing files will not be overwritten.",
            )
            .to_owned(),
            i18n::tr("Untitled").to_owned(),
            node_title::DEFAULT_NOTE_SUFFIX.to_owned(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::CreateChild => (
            0,
            i18n::tr("New child node").to_owned(),
            i18n::tr("Create a Markdown child node for the current node").to_owned(),
            i18n::tr("Node title").to_owned(),
            i18n::tr(
                "Enter a title only; a .md child node will be created and existing files will not be overwritten.",
            )
            .to_owned(),
            i18n::tr("Untitled").to_owned(),
            node_title::DEFAULT_NOTE_SUFFIX.to_owned(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::CreateSibling => (
            0,
            i18n::tr("New sibling node").to_owned(),
            i18n::tr("Create a Markdown node at the current node's level").to_owned(),
            i18n::tr("Node title").to_owned(),
            i18n::tr(
                "Enter a title only; a .md sibling node will be created and existing files will not be overwritten.",
            )
            .to_owned(),
            i18n::tr("Untitled").to_owned(),
            node_title::DEFAULT_NOTE_SUFFIX.to_owned(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::CreateFolder => (
            1,
            i18n::tr("New folder").to_owned(),
            i18n::tr("Create a folder for organizing notes").to_owned(),
            i18n::tr("Folder name").to_owned(),
            i18n::tr(
                "Existing folders will not be overwritten; the name cannot contain path separators.",
            )
            .to_owned(),
            i18n::tr("New folder").to_owned(),
            String::new(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::Rename => return,
    };
    let parent = if action == FolderNameAction::CreateSibling {
        target
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| target.path.clone())
    } else {
        target.path
    };
    *shared.pending_folder_name.borrow_mut() = Some(PendingFolderName {
        action,
        parent,
        old_path: None,
        is_dir: action == FolderNameAction::CreateFolder,
        suffix: matches!(
            action,
            FolderNameAction::CreateFile
                | FolderNameAction::CreateChild
                | FolderNameAction::CreateSibling
        )
        .then(|| node_title::DEFAULT_NOTE_SUFFIX.to_owned()),
    });
    show_folder_name_dialog(
        ui,
        FolderNameDialog {
            kind,
            title,
            subtitle,
            location,
            label,
            hint,
            value,
            suffix,
            confirm,
        },
    );
}

fn create_child_from_panel(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    shared.folder_keyboard_flow.set(false);
    let Some(folder) = children_panel_context(shared) else {
        return;
    };
    let Some(active) = shared.tabs.borrow().active().path().map(Path::to_path_buf) else {
        return;
    };
    let target = if let Some(folder) = folder {
        if !shared.folder.borrow().is_directory_node(&folder) {
            return;
        }
        FolderMenuTarget {
            path: folder,
            is_dir: true,
            is_root: false,
        }
    } else {
        let within_root = shared
            .folder
            .borrow()
            .root()
            .is_some_and(|root| paths::is_within(&active, root));
        if !within_root || file_ops::note_folder_path(&active).is_none() {
            return;
        }
        FolderMenuTarget {
            path: active,
            is_dir: false,
            is_root: false,
        }
    };
    let action = FolderNameAction::CreateChild;
    show_folder_new_dialog(ui, shared, action, target);
}

fn folder_context_rename(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    if target.is_root {
        return;
    }
    show_rename_dialog(ui, shared, target.path, target.is_dir);
}

/// Open the shared name dialog for an in-place file or folder rename.
fn show_rename_dialog(ui: &AppWindow, shared: &Shared, path: PathBuf, is_dir: bool) {
    let Some(parent) = path.parent().map(Path::to_path_buf) else {
        return;
    };
    let value = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let suffix = (!is_dir).then(|| node_title::note_suffix(&value)).flatten();
    let title = suffix
        .and_then(|suffix| value.strip_suffix(suffix))
        .unwrap_or(&value)
        .to_owned();
    let location = folder_location_text(shared, &parent);
    let subtitle = i18n::trf("Rename “{title}”", &[("title", title.clone())]);
    let label = if suffix.is_some() {
        i18n::tr("Node title").to_owned()
    } else {
        i18n::tr("New name").to_owned()
    };
    let hint = suffix.map_or_else(
        || {
            i18n::tr("Only the name changes; content, location, and open tabs stay the same.")
                .to_owned()
        },
        |suffix| {
            i18n::trf(
                "Only the node title changes; the {suffix} extension stays the same.",
                &[("suffix", suffix.to_owned())],
            )
        },
    );
    *shared.pending_folder_name.borrow_mut() = Some(PendingFolderName {
        action: FolderNameAction::Rename,
        parent,
        old_path: Some(path),
        is_dir,
        suffix: suffix.map(str::to_owned),
    });
    show_folder_name_dialog(
        ui,
        FolderNameDialog {
            kind: 2,
            title: i18n::tr("Rename").to_owned(),
            subtitle,
            location,
            label,
            hint,
            value: title,
            suffix: suffix.unwrap_or("").to_owned(),
            confirm: i18n::tr("Rename").to_owned(),
        },
    );
}

fn show_folder_name_dialog(ui: &AppWindow, dialog: FolderNameDialog) {
    ui.set_folder_name_kind(dialog.kind);
    ui.set_folder_name_title(dialog.title.into());
    ui.set_folder_name_subtitle(dialog.subtitle.into());
    ui.set_folder_name_location(dialog.location.into());
    ui.set_folder_name_label(dialog.label.into());
    ui.set_folder_name_hint(dialog.hint.into());
    ui.set_folder_name_suffix(dialog.suffix.into());
    ui.set_folder_name_confirm_label(dialog.confirm.into());
    ui.set_folder_name_value(dialog.value.into());
    ui.set_folder_name_error("".into());
    ui.set_folder_name_visible(true);
    ui.invoke_focus_folder_name();
}

fn confirm_folder_name(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(pending) = shared.pending_folder_name.borrow().clone() else {
        ui.set_folder_name_visible(false);
        return;
    };
    let value = ui.get_folder_name_value().to_string();
    let physical_value = pending.suffix.as_deref().map_or_else(
        || value.clone(),
        |suffix| node_title::file_name_for_title(&value, suffix),
    );
    if pending.action == FolderNameAction::CreateChild {
        confirm_node_child(ui, shared, &pending, &physical_value);
        return;
    }
    let result = match pending.action {
        FolderNameAction::CreateChild => return,
        FolderNameAction::CreateFile | FolderNameAction::CreateSibling => {
            file_ops::create_file(&pending.parent, &physical_value)
        }
        FolderNameAction::CreateFolder => file_ops::create_folder(&pending.parent, &physical_value),
        FolderNameAction::Rename => pending
            .old_path
            .as_deref()
            .ok_or_else(|| file_ops::FileOpError::NotDirectory(pending.parent.clone()))
            .and_then(|path| {
                if pending.is_dir {
                    file_ops::rename_folder_with_note(path, &physical_value)
                } else {
                    file_ops::rename(path, &physical_value)
                }
            }),
    };
    let new_path = match result {
        Ok(path) => path,
        Err(error) => {
            ui.set_folder_name_error(error.user_message().into());
            ui.invoke_focus_folder_name();
            return;
        }
    };
    shared.pending_folder_name.borrow_mut().take();
    ui.set_folder_name_visible(false);
    match pending.action {
        FolderNameAction::CreateChild => (),
        FolderNameAction::CreateFile
        | FolderNameAction::CreateSibling
        | FolderNameAction::CreateFolder => {
            shared.folder.borrow_mut().reveal(&new_path);
            let mut dirs = Vec::new();
            push_parent_dir(&mut dirs, &new_path);
            refresh_workspace_paths(ui, shared, &dirs);
            if matches!(
                pending.action,
                FolderNameAction::CreateFile | FolderNameAction::CreateSibling
            ) {
                open_folder_file(ui, shared, &new_path);
            }
            save_session(ui, shared);
            finish_folder_keyboard_flow(ui, shared);
        }
        FolderNameAction::Rename => {
            let Some(old_path) = pending.old_path else {
                finish_folder_keyboard_flow(ui, shared);
                return;
            };
            let mode_before = shared.tabs.borrow().view_mode();
            shared.tabs.borrow_mut().rename_paths(&old_path, &new_path);
            rebase_folder_selection(shared, &old_path, &new_path);
            // A folder note's filename also changes with the folder name.
            // The first rebase moved `<old>/.<old>.md` to `<new>/.<old>.md`;
            // move the tab/recent entry to the convention-correct note path.
            if pending.is_dir
                && let (Some(old_note), Some(new_note)) =
                    (folder_note_path(&old_path), folder_note_path(&new_path))
            {
                let rebased_note = old_note
                    .file_name()
                    .map(|name| new_path.join(name))
                    .unwrap_or(old_note);
                shared
                    .tabs
                    .borrow_mut()
                    .rename_paths(&rebased_note, &new_note);
            }
            let active_path = shared.tabs.borrow().path().map(Path::to_path_buf);
            let active_changed = active_path
                .as_deref()
                .is_some_and(|path| paths::is_within(path, &new_path));
            if pending.is_dir {
                shared
                    .folder
                    .borrow_mut()
                    .rebase_expanded(&old_path, &new_path);
            }
            let mut dirs = Vec::new();
            push_parent_dir(&mut dirs, &old_path);
            push_parent_dir(&mut dirs, &new_path);
            let refresh = refresh_workspace_paths_data(shared, &dirs);
            shared.folder.borrow_mut().reveal(&new_path);
            match refresh {
                Ok(()) => {
                    refresh_folder(ui, shared);
                    show_folder_warnings(ui, shared);
                }
                Err(error) => set_folder_error(
                    ui,
                    shared,
                    i18n::trf(
                        "Could not refresh folder: {error}",
                        &[("error", error.user_message())],
                    ),
                ),
            }
            refresh_tabs(ui, shared);
            refresh_recent(shared);
            refresh_ui_status(ui, shared);
            if active_changed {
                let mode_after = shared.tabs.borrow().view_mode();
                if mode_after == ViewMode::Wysiwyg || mode_before != mode_after {
                    wysiwyg::rebuild_preserving_source_anchor(ui, shared);
                }
            }
            schedule_recovery(ui, shared);
            save_session(ui, shared);
            finish_folder_keyboard_flow(ui, shared);
        }
    }
}

fn confirm_node_child(
    ui: &AppWindow,
    shared: &Shared,
    pending: &PendingFolderName,
    physical_value: &str,
) {
    let source = pending.parent.clone();
    if source.is_dir() {
        let new_path = match file_ops::create_file(&source, physical_value) {
            Ok(path) => path,
            Err(error) => {
                ui.set_folder_name_error(error.user_message().into());
                ui.invoke_focus_folder_name();
                return;
            }
        };
        shared.pending_folder_name.borrow_mut().take();
        ui.set_folder_name_visible(false);
        shared.folder.borrow_mut().reveal(&new_path);
        refresh_workspace_paths(ui, shared, std::slice::from_ref(&source));
        open_folder_file(ui, shared, &new_path);
        save_session(ui, shared);
        finish_folder_keyboard_flow(ui, shared);
        return;
    }

    if let Some(target_note) =
        file_ops::note_folder_path(&source).and_then(|folder| folder_note_path(&folder))
        && paths::path_key(&target_note) != paths::path_key(&source)
        && shared
            .tabs
            .borrow()
            .find_tab_by_path(&target_note)
            .is_some()
    {
        ui.set_folder_name_error(
            i18n::tr(
                "The target folder note is already open in a tab; close it before creating a child node.",
            )
            .into(),
        );
        ui.invoke_focus_folder_name();
        return;
    }

    let created = match file_ops::create_child_note(&source, physical_value) {
        Ok(created) => created,
        Err(error) => {
            ui.set_folder_name_error(error.user_message().into());
            ui.invoke_focus_folder_name();
            return;
        }
    };
    shared.pending_folder_name.borrow_mut().take();
    ui.set_folder_name_visible(false);

    shared
        .tabs
        .borrow_mut()
        .rename_paths(&source, &created.note);
    shared
        .tabs
        .borrow_mut()
        .sync_node_move_references(&source, &created.note);
    {
        let mut target = shared.folder_selection.borrow_mut();
        if let Some(target) = target.as_mut()
            && paths::path_key(&target.path) == paths::path_key(&source)
        {
            target.path = created.folder.clone();
            target.is_dir = true;
            target.is_root = false;
        }
    }
    let mut dirs = Vec::new();
    push_parent_dir(&mut dirs, &source);
    push_dir(&mut dirs, &created.folder);
    refresh_workspace_paths(ui, shared, &dirs);
    // The folder may have been created by this operation, so expand it only
    // after the tree has rescanned and the child row exists.
    shared.folder.borrow_mut().reveal(&created.child);
    refresh_folder(ui, shared);
    refresh_tabs(ui, shared);
    refresh_recent(shared);
    refresh_ui_status(ui, shared);
    open_folder_file(ui, shared, &created.child);
    schedule_recovery(ui, shared);
    save_session(ui, shared);
    finish_folder_keyboard_flow(ui, shared);
}

fn cancel_folder_name(ui: &AppWindow, shared: &Shared) {
    shared.pending_folder_name.borrow_mut().take();
    ui.set_folder_name_visible(false);
    ui.set_folder_name_error("".into());
    finish_folder_keyboard_flow(ui, shared);
}

fn folder_context_delete(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    request_folder_delete(ui, shared, target);
}

/// Open the shared delete-to-trash confirmation for a file-tree node. Both the
/// context-menu action and the Delete shortcut call this so dirty checks,
/// dialog copy and the eventual trash/demotion flow have one implementation.
fn request_folder_delete(ui: &AppWindow, shared: &Shared, target: FolderMenuTarget) {
    if shared.tabs.borrow().is_closing() || target.is_root {
        return;
    }
    let dirty = shared.tabs.borrow().dirty_tabs_under(&target.path);
    if !dirty.is_empty() {
        set_folder_error(
            ui,
            shared,
            i18n::trf(
                "Cannot delete: {count} open files have unsaved changes; save or close them first.",
                &[("count", dirty.len().to_string())],
            ),
        );
        return;
    }
    let name = target
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| target.path.display().to_string());
    let has_open_tab = shared.tabs.borrow().has_tab_under(&target.path);
    let message = if target.is_dir {
        i18n::trf(
            "Move folder “{name}” and its contents to the trash?",
            &[("name", name)],
        )
    } else {
        i18n::trf("Move “{name}” to the trash?", &[("name", name)])
    };
    let message = if has_open_tab {
        message
    } else {
        i18n::trf(
            "{message} It can be restored from the system trash.",
            &[("message", message)],
        )
    };
    *shared.pending_folder_delete.borrow_mut() = Some(target.path);
    ui.set_folder_delete_title(i18n::tr("Delete to Trash").into());
    ui.set_folder_delete_message(message.into());
    ui.set_folder_delete_error("".into());
    ui.set_folder_delete_visible(true);
    ui.invoke_focus_folder_delete();
}

fn confirm_folder_delete(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(path) = shared.pending_folder_delete.borrow().clone() else {
        ui.set_folder_delete_visible(false);
        return;
    };
    let dirty = shared.tabs.borrow().dirty_tabs_under(&path);
    if !dirty.is_empty() {
        ui.set_folder_delete_error(
            i18n::trf(
                "{count} open files have unsaved changes; save or close them first.",
                &[("count", dirty.len().to_string())],
            )
            .into(),
        );
        ui.invoke_focus_folder_delete();
        return;
    }
    match file_ops::move_to_trash(&path) {
        Ok(()) => {
            let mut warning = None;
            let removed = match shared.tabs.borrow_mut().remove_clean_tabs_under(&path) {
                Ok(ids) => ids,
                Err(dirty) => {
                    warning = Some(i18n::trf(
                        "The file was moved to the trash, but {count} tabs still have unsaved changes.",
                        &[("count", dirty.len().to_string())],
                    ));
                    Vec::new()
                }
            };
            for id in &removed {
                delete_recovery_snapshot(id.value());
            }
            let mut demoted = None;
            if let Some(parent) = path.parent() {
                match sync_demoted_folder_after_child_delete(shared, parent) {
                    Ok(Some(restored)) => demoted = Some(restored),
                    Ok(None) => {}
                    Err(error) => {
                        let message = i18n::trf(
                            "Deleted, but could not restore the parent note: {error}",
                            &[("error", error.user_message())],
                        );
                        warning = Some(match warning {
                            Some(existing) => format!("{existing} {message}"),
                            None => message,
                        });
                    }
                }
            }
            let active_restored =
                demoted.as_ref().is_some_and(|demoted| {
                    shared.tabs.borrow().path().is_some_and(|path| {
                        paths::path_key(path) == paths::path_key(&demoted.restored)
                    })
                });
            let keyboard_delete = shared.folder_keyboard_flow.get();
            let had_cursor = shared.folder_selection.borrow().is_some();
            shared.pending_folder_delete.borrow_mut().take();
            clear_folder_selection_within(shared, &path);
            let cursor_cleared = had_cursor && shared.folder_selection.borrow().is_none();
            ui.set_folder_delete_visible(false);
            ui.set_folder_delete_error("".into());
            let mut dirs = Vec::new();
            push_parent_dir(&mut dirs, &path);
            if let Some(demoted) = &demoted
                && let Some(parent) = demoted.folder.parent()
            {
                push_dir(&mut dirs, parent);
            }
            refresh_workspace_paths(ui, shared, &dirs);
            if keyboard_delete && cursor_cleared {
                select_folder_fallback_after_delete(shared, &path);
            }
            refresh_tabs(ui, shared);
            refresh_recent(shared);
            if removed.is_empty() && !active_restored {
                refresh_ui_status(ui, shared);
            } else {
                reload_after_close(ui, shared);
            }
            if demoted.is_some() {
                schedule_recovery(ui, shared);
            }
            save_session(ui, shared);
            if let Some(warning) = warning {
                set_folder_error(ui, shared, warning);
            }
            finish_folder_keyboard_flow(ui, shared);
        }
        Err(error) => {
            ui.set_folder_delete_error(error.user_message().into());
            ui.invoke_focus_folder_delete();
        }
    }
}

fn cancel_folder_delete(ui: &AppWindow, shared: &Shared) {
    shared.pending_folder_delete.borrow_mut().take();
    ui.set_folder_delete_visible(false);
    ui.set_folder_delete_error("".into());
    finish_folder_keyboard_flow(ui, shared);
}

/// Pick a visible fallback after a keyboard menu Delete removed the cursor row.
fn select_folder_fallback_after_delete(shared: &Shared, deleted: &Path) {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let Some(root) = root else {
        return;
    };
    if let Some(parent) = deleted.parent()
        && paths::path_key(parent) != paths::path_key(&root)
    {
        let index = shared
            .folder
            .borrow()
            .find_row_index(|row| row.is_dir && row.path == parent);
        if let Some(index) = index
            && let Some(row) = shared.folder.borrow().row(index)
        {
            set_folder_selection(
                shared,
                FolderMenuTarget {
                    path: row.path,
                    is_dir: true,
                    is_root: false,
                },
            );
            return;
        }
    }
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: root,
            is_dir: true,
            is_root: true,
        },
    );
}

/// Restore the parent folder node after a child was moved to the trash, then
/// rebase open tabs and reveal the restored file.
///
/// The workspace root is copied out before mutable folder access so no
/// `RefCell` borrow is held across `reveal`.
fn sync_demoted_folder_after_child_delete(
    shared: &Shared,
    parent: &Path,
) -> Result<Option<file_ops::DemotedFolder>, file_ops::FileOpError> {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let Some(root) = root else {
        return Ok(None);
    };
    let Some(demoted) = file_ops::demote_folder_after_child_delete(parent, &root)? else {
        return Ok(None);
    };
    shared
        .tabs
        .borrow_mut()
        .rename_paths(&demoted.note, &demoted.restored);
    shared
        .tabs
        .borrow_mut()
        .sync_node_move_references(&demoted.note, &demoted.restored);
    {
        let mut target = shared.folder_selection.borrow_mut();
        if let Some(target) = target.as_mut() {
            let key = paths::path_key(&target.path);
            if key == paths::path_key(&demoted.folder) || key == paths::path_key(&demoted.note) {
                target.path = demoted.restored.clone();
                target.is_dir = false;
                target.is_root = false;
            }
        }
    }
    shared.folder.borrow_mut().reveal(&demoted.restored);
    Ok(Some(demoted))
}

/// After a move removes a child from its parent, restore the parent folder
/// node when only its hidden note remains. Failures keep the move successful
/// and are returned as a user-facing warning.
fn demote_source_parent_after_move(
    shared: &Shared,
    moved_source: &Path,
    warning: &mut Option<String>,
) -> Option<file_ops::DemotedFolder> {
    let parent = moved_source.parent()?;
    match sync_demoted_folder_after_child_delete(shared, parent) {
        Ok(demoted) => demoted,
        Err(error) => {
            let message = i18n::trf(
                "Moved, but could not restore the parent note: {error}",
                &[("error", error.user_message())],
            );
            *warning = Some(match warning.take() {
                Some(existing) => format!("{existing} {message}"),
                None => message,
            });
            None
        }
    }
}

/// Resolve a Slint drop-slot value into the directory that would receive the
/// dragged item. A file row is not a valid target; the root slot is.
fn folder_drop_target(shared: &Shared, slot: i32) -> Option<PathBuf> {
    if slot == FOLDER_DROP_ROOT {
        return shared.folder.borrow().root().map(Path::to_path_buf);
    }
    let index = usize::try_from(slot).ok()?;
    let row = shared.folder.borrow().row(index)?;
    row.is_dir.then_some(row.path)
}

fn folder_drag_started(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(row) = shared.folder.borrow().row(index) else {
        return;
    };
    *shared.folder_drag.borrow_mut() = Some(FolderDrag {
        source: row.path,
        is_dir: row.is_dir,
        checked_target: None,
        target_valid: false,
    });
    ui.set_folder_drop_slot(FOLDER_DROP_NONE);
}

/// Validate the folder under the pointer for drop highlighting. The result is
/// cached per target path, so a target directory is not rescanned on every
/// pointer move within the same row.
fn folder_drag_moved(ui: &AppWindow, shared: &Shared, slot: i32) {
    let Some(target) = folder_drop_target(shared, slot) else {
        ui.set_folder_drop_slot(FOLDER_DROP_NONE);
        return;
    };
    let valid = {
        let mut drag = shared.folder_drag.borrow_mut();
        let Some(drag) = drag.as_mut() else {
            ui.set_folder_drop_slot(FOLDER_DROP_NONE);
            return;
        };
        if drag.checked_target.as_deref() != Some(target.as_path()) {
            drag.checked_target = Some(target.clone());
            drag.target_valid = file_ops::check_move(&drag.source, &target).is_ok();
        }
        drag.target_valid
    };
    ui.set_folder_drop_slot(if valid { slot } else { FOLDER_DROP_NONE });
}

fn folder_drag_ended(ui: &AppWindow, shared: &Shared, slot: i32) {
    ui.set_folder_drop_slot(FOLDER_DROP_NONE);
    let Some(drag) = shared.folder_drag.borrow_mut().take() else {
        return;
    };
    let Some(target) = folder_drop_target(shared, slot) else {
        ui.invoke_focus_editor();
        return;
    };
    // Dropping a folder back onto itself cancels the drag silently.
    if target == drag.source {
        ui.invoke_focus_editor();
        return;
    }
    match file_ops::check_move(&drag.source, &target) {
        Ok(_) => show_folder_move_dialog(ui, shared, drag.source, target, drag.is_dir),
        // Dropping back where the item already lives is a harmless cancel.
        Err(file_ops::FileOpError::SameParent) => ui.invoke_focus_editor(),
        Err(error) => set_folder_error(
            ui,
            shared,
            i18n::trf(
                "Could not move: {error}",
                &[("error", error.user_message())],
            ),
        ),
    }
}

fn show_folder_move_dialog(
    ui: &AppWindow,
    shared: &Shared,
    source: PathBuf,
    target_dir: PathBuf,
    is_dir: bool,
) {
    let source_name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| source.display().to_string());
    let target_label = folder_location_text(shared, &target_dir);
    *shared.pending_folder_move.borrow_mut() = Some(PendingFolderMove {
        source,
        target_dir,
        is_dir,
    });
    ui.set_folder_move_title(
        if is_dir {
            i18n::tr("Move folder")
        } else {
            i18n::tr("Move file")
        }
        .into(),
    );
    ui.set_folder_move_message(
        i18n::trf(
            "Move “{source}” to “{target}”?",
            &[("source", source_name), ("target", target_label)],
        )
        .into(),
    );
    ui.set_folder_move_error("".into());
    ui.set_folder_move_visible(true);
    ui.invoke_focus_folder_move();
}

fn confirm_folder_move(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(pending) = shared.pending_folder_move.borrow().clone() else {
        ui.set_folder_move_visible(false);
        return;
    };
    let new_path = match file_ops::move_entry(&pending.source, &pending.target_dir) {
        Ok(path) => path,
        Err(error) => {
            ui.set_folder_move_error(error.user_message().into());
            ui.invoke_focus_folder_move();
            return;
        }
    };
    shared.pending_folder_move.borrow_mut().take();
    ui.set_folder_move_visible(false);
    ui.set_folder_move_error("".into());
    apply_moved_entry(ui, shared, &pending.source, &new_path, pending.is_dir);
}

/// Apply all tab, recent-file, tree-expansion and layout updates after a file
/// or folder already moved on disk. Drag-and-drop and cut/paste share this
/// path so both keep open documents and the sidebar in sync identically.
fn apply_moved_entry(
    ui: &AppWindow,
    shared: &Shared,
    old_path: &Path,
    new_path: &Path,
    is_dir: bool,
) {
    let mode_before = shared.tabs.borrow().view_mode();
    shared.tabs.borrow_mut().rename_paths(old_path, new_path);
    rebase_folder_selection(shared, old_path, new_path);
    let active_path = shared.tabs.borrow().path().map(Path::to_path_buf);
    let active_changed = active_path
        .as_deref()
        .is_some_and(|path| paths::is_within(path, new_path));
    if is_dir {
        shared
            .folder
            .borrow_mut()
            .rebase_expanded(old_path, new_path);
    }
    let mut warning = None;
    let demoted = demote_source_parent_after_move(shared, old_path, &mut warning);
    // Expand the destination before the rebuild. This keeps nested expansion
    // state inside a moved directory when the drop target was collapsed.
    shared.folder.borrow_mut().reveal(new_path);
    let mut dirs = Vec::new();
    push_parent_dir(&mut dirs, old_path);
    push_parent_dir(&mut dirs, new_path);
    if let Some(demoted) = &demoted
        && let Some(parent) = demoted.folder.parent()
    {
        push_dir(&mut dirs, parent);
    }
    let refresh = refresh_workspace_paths_data(shared, &dirs);
    match refresh {
        Ok(()) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => set_folder_error(
            ui,
            shared,
            i18n::trf(
                "Could not refresh folder: {error}",
                &[("error", error.user_message())],
            ),
        ),
    }
    refresh_tabs(ui, shared);
    refresh_recent(shared);
    refresh_ui_status(ui, shared);
    let demoted_active = demoted.as_ref().is_some_and(|demoted| {
        shared
            .tabs
            .borrow()
            .path()
            .is_some_and(|path| paths::path_key(path) == paths::path_key(&demoted.restored))
    });
    if demoted_active {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    } else if active_changed {
        let mode_after = shared.tabs.borrow().view_mode();
        if mode_after == ViewMode::Wysiwyg || mode_before != mode_after {
            wysiwyg::rebuild_preserving_source_anchor(ui, shared);
        }
    }
    schedule_recovery(ui, shared);
    save_session(ui, shared);
    if let Some(warning) = warning {
        set_folder_error(ui, shared, warning);
    } else {
        ui.invoke_focus_editor();
    }
}

fn cancel_folder_move(ui: &AppWindow, shared: &Shared) {
    shared.pending_folder_move.borrow_mut().take();
    ui.set_folder_move_visible(false);
    ui.set_folder_move_error("".into());
    ui.invoke_focus_editor();
}

fn folder_context_close_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    let path = if target.is_dir {
        folder_note_path(&target.path).unwrap_or(target.path)
    } else {
        target.path
    };
    let Some(id) = shared.tabs.borrow().find_tab_id_by_path(&path) else {
        ui.invoke_focus_editor();
        return;
    };
    request_close_tab_id(ui, shared, id);
}

fn folder_location_text(shared: &Shared, path: &Path) -> String {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let Some(root) = root else {
        return i18n::tr("Working folder root").to_owned();
    };
    if let Some(relative) = relative_path_text(&root, path) {
        return relative;
    }
    if paths::path_key(&root) == paths::path_key(path) {
        i18n::tr("Working folder root").to_owned()
    } else {
        path.display().to_string()
    }
}

fn relative_path_text(root: &Path, path: &Path) -> Option<String> {
    let relative = match path.strip_prefix(root) {
        Ok(relative) => relative.to_path_buf(),
        Err(_) => {
            if !paths::is_within(path, root) {
                return None;
            }
            let root_components = root.components().count();
            path.components().skip(root_components).collect()
        }
    };
    if relative.as_os_str().is_empty() {
        return None;
    }
    let mut text = String::new();
    for component in relative.components() {
        if !text.is_empty() {
            text.push('/');
        }
        text.push_str(&component.as_os_str().to_string_lossy());
    }
    (!text.is_empty()).then_some(text)
}

pub(crate) fn set_clipboard_text(text: &str) {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_text(text);
    }
}

fn reveal_active_file(shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    if let Some(path) = active_path {
        shared.folder.borrow_mut().reveal(&path);
    }
}

fn show_folder_warnings(ui: &AppWindow, shared: &Shared) {
    let warnings = shared.folder.borrow_mut().take_warnings();
    if warnings.is_empty() {
        return;
    }
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_error(warnings.join("；"));
    refresh_ui_status(ui, shared);
}

/// Drop pending directory scans after a synchronous tree mutation so stale
/// worker results cannot overwrite the new tree.
fn invalidate_folder_scans(shared: &Shared) {
    let generation = shared.folder_scan_generation.get().wrapping_add(1);
    shared.folder_scan_generation.set(generation);
    FOLDER_SCAN_ACTIVE_GENERATION.store(generation, Ordering::Relaxed);
    shared.folder_scan_pending.borrow_mut().clear();
    shared.folder_reveal_waiters.borrow_mut().clear();
    if let Some(results) = FOLDER_SCAN_RESULTS.get()
        && let Ok(mut results) = results.lock()
    {
        results.clear();
    }
}

fn schedule_folder_scan(
    ui: &AppWindow,
    shared: &Shared,
    path: PathBuf,
    purpose: FolderScanPurpose,
) {
    if !shared
        .folder_scan_pending
        .borrow_mut()
        .insert((path.clone(), purpose))
    {
        return;
    }
    let generation = shared.folder_scan_generation.get();
    let (show_folder_notes, probe_children) = {
        let folder = shared.folder.borrow();
        (folder.show_folder_notes(), folder.is_document_mode())
    };
    if matches!(
        purpose,
        FolderScanPurpose::Open | FolderScanPurpose::Restore
    ) {
        shared.folder_loading.set(true);
    }
    let job = FolderScanJob {
        generation,
        path,
        purpose,
        show_folder_notes,
        probe_children,
        refresh_targets: Vec::new(),
        expected_revision: shared.folder.borrow().expansion_revision(),
    };
    submit_folder_scan_job(ui, shared, job);
}

fn schedule_folder_refresh(
    ui: &AppWindow,
    shared: &Shared,
    root: PathBuf,
    refresh_targets: Vec<PathBuf>,
) {
    if !shared
        .folder_scan_pending
        .borrow_mut()
        .insert((root.clone(), FolderScanPurpose::Refresh))
    {
        return;
    }
    let generation = shared.folder_scan_generation.get();
    let (show_folder_notes, probe_children) = {
        let folder = shared.folder.borrow();
        (folder.show_folder_notes(), folder.is_document_mode())
    };
    let job = FolderScanJob {
        generation,
        path: root,
        purpose: FolderScanPurpose::Refresh,
        show_folder_notes,
        probe_children,
        refresh_targets,
        expected_revision: shared.folder.borrow().expansion_revision(),
    };
    submit_folder_scan_job(ui, shared, job);
}

fn schedule_folder_reveal(ui: &AppWindow, shared: &Shared, directory: PathBuf, target: PathBuf) {
    {
        let mut waiters = shared.folder_reveal_waiters.borrow_mut();
        let targets = waiters.entry(directory.clone()).or_default();
        if !targets.contains(&target) {
            targets.push(target);
        }
    }
    let busy = shared
        .folder_scan_pending
        .borrow()
        .iter()
        .any(|(path, purpose)| *path == directory && *purpose != FolderScanPurpose::Refresh);
    if busy {
        return;
    }
    if !shared
        .folder_scan_pending
        .borrow_mut()
        .insert((directory.clone(), FolderScanPurpose::Reveal))
    {
        return;
    }
    let generation = shared.folder_scan_generation.get();
    let (show_folder_notes, probe_children) = {
        let folder = shared.folder.borrow();
        (folder.show_folder_notes(), folder.is_document_mode())
    };
    let job = FolderScanJob {
        generation,
        path: directory,
        purpose: FolderScanPurpose::Reveal,
        show_folder_notes,
        probe_children,
        refresh_targets: Vec::new(),
        expected_revision: shared.folder.borrow().expansion_revision(),
    };
    submit_folder_scan_job(ui, shared, job);
}

fn reveal_path_async(ui: &AppWindow, shared: &Shared, path: PathBuf) {
    let step = shared.folder.borrow_mut().reveal_step(&path);
    match step {
        RevealStep::Ready { changed } => {
            if changed {
                refresh_folder(ui, shared);
                show_folder_warnings(ui, shared);
            }
            finish_pending_folder_locate(ui, shared);
        }
        RevealStep::NeedsScan { directory, .. } => {
            schedule_folder_reveal(ui, shared, directory, path);
        }
    }
}

fn reveal_active_file_async(ui: &AppWindow, shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    if let Some(path) = active_path {
        reveal_path_async(ui, shared, path);
    }
}

fn continue_reveal_waiters(ui: &AppWindow, shared: &Shared, directory: &Path) {
    let targets = shared.folder_reveal_waiters.borrow_mut().remove(directory);
    let Some(targets) = targets else {
        return;
    };
    for target in targets {
        reveal_path_async(ui, shared, target);
    }
}

fn finish_pending_folder_locate(ui: &AppWindow, shared: &Shared) {
    if !shared.folder_locate_pending.replace(false) {
        return;
    }
    match refresh_folder_active(shared, true) {
        Some(row) => {
            schedule_folder_scroll(ui, shared, row, false);
            show_folder_warnings(ui, shared);
        }
        None => set_transient_error(ui, shared, FolderLocateError::NoVisibleRow.message()),
    }
}

fn current_refresh_request(shared: &Shared) -> Option<(PathBuf, Vec<PathBuf>)> {
    let folder = shared.folder.borrow();
    let root = folder.root()?.to_path_buf();
    let targets = folder
        .refresh_targets()
        .into_iter()
        .filter(|path| *path != root)
        .collect::<Vec<_>>();
    Some((root, targets))
}

fn submit_folder_scan_job(ui: &AppWindow, shared: &Shared, job: FolderScanJob) {
    if let Err(error) = folder_scan_jobs().send(job) {
        // Worker unavailable: perform the same scan synchronously as a last
        // resort instead of dropping the user action.
        let result = run_folder_scan_job(error.0);
        apply_folder_scan_result(ui, shared, result);
        return;
    }
    schedule_folder_scan_drain(ui, shared);
}

fn schedule_folder_scan_drain(ui: &AppWindow, shared: &Shared) {
    if shared.folder_scan_drain_scheduled.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(16), move || {
        shared.folder_scan_drain_scheduled.set(false);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        drain_folder_scan_results(&ui, &shared);
        if !shared.folder_scan_pending.borrow().is_empty() {
            schedule_folder_scan_drain(&ui, &shared);
        }
    });
}

fn drain_folder_scan_results(ui: &AppWindow, shared: &Shared) {
    let Some(results) = FOLDER_SCAN_RESULTS.get() else {
        return;
    };
    let drained: Vec<FolderScanResult> = {
        let Ok(mut results) = results.lock() else {
            return;
        };
        results.drain(..).collect()
    };
    for result in drained {
        if result.generation != shared.folder_scan_generation.get() {
            continue;
        }
        apply_folder_scan_result(ui, shared, result);
    }
}

fn apply_folder_scan_result(ui: &AppWindow, shared: &Shared, result: FolderScanResult) {
    if result.generation != shared.folder_scan_generation.get() {
        return;
    }
    shared
        .folder_scan_pending
        .borrow_mut()
        .remove(&(result.path.clone(), result.purpose));
    if result.purpose == FolderScanPurpose::Refresh
        && result.expected_revision != shared.folder.borrow().expansion_revision()
    {
        // A newer expand/collapse/reveal changed the tree while the refresh
        // worker was running; restart from the current state instead of
        // overwriting the user's action with an old snapshot.
        if let Some((root, targets)) = current_refresh_request(shared) {
            schedule_folder_refresh(ui, shared, root, targets);
        }
        return;
    }
    let error_message = |key: &str, error: &FolderError| match key {
        "open" => i18n::trf(
            "Could not open folder: {error}",
            &[("error", error.user_message())],
        ),
        "expand" => i18n::trf(
            "Could not expand folder: {error}",
            &[("error", error.user_message())],
        ),
        "active" => i18n::trf(
            "Could not expand the active file's folder: {error}",
            &[("error", error.user_message())],
        ),
        "children" => i18n::trf(
            "Could not read child nodes: {error}",
            &[("error", error.user_message())],
        ),
        "refresh" => i18n::trf(
            "Could not refresh folder: {error}",
            &[("error", error.user_message())],
        ),
        _ => i18n::trf(
            "Could not restore the folder sidebar ({path}): {error}",
            &[
                ("path", result.path.display().to_string()),
                ("error", error.user_message()),
            ],
        ),
    };
    match (result.purpose, result.outcome) {
        (FolderScanPurpose::Open, FolderScanOutcome::Single(Ok(scan))) => {
            let opened = shared
                .folder
                .borrow_mut()
                .open_with_scan(&result.path, scan);
            shared.folder_loading.set(false);
            match opened {
                Ok(()) => finish_open_workspace(ui, shared),
                Err(error) => {
                    ui.set_folder_loading(false);
                    shared
                        .folder_reveal_waiters
                        .borrow_mut()
                        .remove(&result.path);
                    let message = error_message("open", &error);
                    set_folder_scan_error(ui, shared, message);
                }
            }
        }
        (FolderScanPurpose::Open, FolderScanOutcome::Single(Err(error))) => {
            shared.folder_loading.set(false);
            ui.set_folder_loading(false);
            shared
                .folder_reveal_waiters
                .borrow_mut()
                .remove(&result.path);
            let message = error_message("open", &error);
            set_folder_scan_error(ui, shared, message);
        }
        (FolderScanPurpose::Restore, FolderScanOutcome::Single(Ok(scan))) => {
            let applied = shared
                .folder
                .borrow_mut()
                .apply_directory_scan(&result.path, scan);
            shared.folder_loading.set(false);
            match applied {
                Ok(_) => {
                    refresh_folder(ui, shared);
                    reveal_active_file_async(ui, shared);
                    shared
                        .folder_reveal_waiters
                        .borrow_mut()
                        .remove(&result.path);
                    show_folder_warnings(ui, shared);
                }
                Err(error) => {
                    ui.set_folder_loading(false);
                    shared
                        .folder_reveal_waiters
                        .borrow_mut()
                        .remove(&result.path);
                    let message = error_message("restore", &error);
                    set_folder_scan_error(ui, shared, message);
                }
            }
        }
        (FolderScanPurpose::Restore, FolderScanOutcome::Single(Err(error))) => {
            shared.folder_loading.set(false);
            ui.set_folder_loading(false);
            shared
                .folder_reveal_waiters
                .borrow_mut()
                .remove(&result.path);
            let message = error_message("restore", &error);
            set_folder_scan_error(ui, shared, message);
        }
        (FolderScanPurpose::Expand, FolderScanOutcome::Single(Ok(scan))) => {
            let applied = shared
                .folder
                .borrow_mut()
                .apply_directory_scan(&result.path, scan);
            match applied {
                Ok(_) => {
                    // A concurrent child-panel scan may have filled the node
                    // first; the user's expand click must still expand it.
                    shared.folder.borrow_mut().expand_path(&result.path);
                    refresh_folder(ui, shared);
                    show_folder_warnings(ui, shared);
                    continue_reveal_waiters(ui, shared, &result.path);
                }
                Err(error) => {
                    shared
                        .folder_reveal_waiters
                        .borrow_mut()
                        .remove(&result.path);
                    let message = error_message("expand", &error);
                    set_folder_scan_error(ui, shared, message);
                }
            }
        }
        (FolderScanPurpose::Expand, FolderScanOutcome::Single(Err(error))) => {
            shared
                .folder_reveal_waiters
                .borrow_mut()
                .remove(&result.path);
            let message = error_message("expand", &error);
            set_folder_scan_error(ui, shared, message);
        }
        (FolderScanPurpose::Reveal, FolderScanOutcome::Single(Ok(scan))) => {
            let applied = shared
                .folder
                .borrow_mut()
                .apply_directory_scan(&result.path, scan);
            match applied {
                Ok(_) => {
                    shared.folder.borrow_mut().expand_path(&result.path);
                    refresh_folder(ui, shared);
                    show_folder_warnings(ui, shared);
                    continue_reveal_waiters(ui, shared, &result.path);
                }
                Err(error) => {
                    shared
                        .folder_reveal_waiters
                        .borrow_mut()
                        .remove(&result.path);
                    shared.folder_locate_pending.set(false);
                    let message = error_message("active", &error);
                    set_folder_scan_error(ui, shared, message);
                }
            }
        }
        (FolderScanPurpose::Reveal, FolderScanOutcome::Single(Err(error))) => {
            shared
                .folder_reveal_waiters
                .borrow_mut()
                .remove(&result.path);
            shared.folder_locate_pending.set(false);
            let message = error_message("active", &error);
            set_folder_scan_error(ui, shared, message);
        }
        (FolderScanPurpose::ChildrenPanel, FolderScanOutcome::Single(Ok(scan))) => {
            let applied = shared
                .folder
                .borrow_mut()
                .apply_directory_scan(&result.path, scan);
            match applied {
                Ok(_) => {
                    refresh_children_panel(ui, shared);
                    show_folder_warnings(ui, shared);
                    continue_reveal_waiters(ui, shared, &result.path);
                }
                Err(error) => {
                    shared
                        .folder_reveal_waiters
                        .borrow_mut()
                        .remove(&result.path);
                    let message = error_message("children", &error);
                    set_folder_scan_error(ui, shared, message);
                }
            }
        }
        (FolderScanPurpose::ChildrenPanel, FolderScanOutcome::Single(Err(error))) => {
            shared
                .folder_reveal_waiters
                .borrow_mut()
                .remove(&result.path);
            let message = error_message("children", &error);
            set_folder_scan_error(ui, shared, message);
        }
        (FolderScanPurpose::Refresh, FolderScanOutcome::Refresh { root, expanded }) => match root {
            Ok(root_scan) => {
                let refreshed = shared.folder.borrow_mut().refresh_with_scans(
                    &result.path,
                    root_scan,
                    expanded,
                );
                match refreshed {
                    Ok(()) => {
                        refresh_folder(ui, shared);
                        show_folder_warnings(ui, shared);
                    }
                    Err(error) => {
                        let message = error_message("refresh", &error);
                        set_folder_scan_error(ui, shared, message);
                    }
                }
            }
            Err(error) => {
                let message = error_message("refresh", &error);
                set_folder_scan_error(ui, shared, message);
            }
        },
        _ => {}
    }
}

fn set_folder_scan_error(ui: &AppWindow, shared: &Shared, message: String) {
    shared.tabs.borrow_mut().active_mut().set_error(message);
    refresh_ui_status(ui, shared);
}

fn finish_open_workspace(ui: &AppWindow, shared: &Shared) {
    shared
        .folder
        .borrow_mut()
        .set_document_mode(folder_document_mode(shared));
    // Opening an explicit folder always reveals the sidebar; a restored
    // workspace keeps the visibility saved in the session.
    *shared.last_folder.borrow_mut() = shared.folder.borrow().root().map(Path::to_path_buf);
    if let Some(root) = shared.last_folder.borrow().clone() {
        shared.tabs.borrow_mut().record_recent_folder(&root);
    }
    ui.set_folder_sidebar_visible(true);
    refresh_folder(ui, shared);
    reveal_active_file_async(ui, shared);
    refresh_recent(shared);
    show_folder_warnings(ui, shared);
}

/// Context for the child nodes panel.
///
/// Any active document with a path can display the panel. Folder nodes query
/// direct children; normal files and empty folders show the empty state. The
/// panel is disabled only when no document path exists, the workspace is
/// closed, or the tree is in its original (non-document) mode.
fn children_panel_context(shared: &Shared) -> Option<Option<PathBuf>> {
    if !folder_document_mode(shared) {
        return None;
    }
    let path = shared.tabs.borrow().active().path()?.to_path_buf();
    let tree = shared.folder.borrow();
    let root = tree.root()?;
    let folder = folder_node_for_document(&path)
        .filter(|folder| paths::is_within(folder, root) && tree.is_directory_node(folder));
    Some(folder)
}

/// Maximum cached child snippets; a large workspace still falls back to a
/// bounded re-read instead of retaining every path ever shown.
const PREVIEW_CACHE_ENTRIES: usize = 4_096;

/// Drop cached previews and invalidate in-flight reads after a file change or
/// a full folder rebuild.
fn invalidate_preview_cache(shared: &Shared) {
    shared.preview_cache.borrow_mut().clear();
    shared
        .preview_generation
        .set(shared.preview_generation.get().wrapping_add(1));
    shared.preview_pending.borrow_mut().clear();
}

fn cache_preview(shared: &Shared, path: &Path, preview: Option<String>) {
    let mut cache = shared.preview_cache.borrow_mut();
    if cache.len() >= PREVIEW_CACHE_ENTRIES && !cache.contains_key(path) {
        cache.clear();
    }
    cache.insert(path.to_path_buf(), preview);
}

/// Queue reads for child rows that have no cached preview yet. The UI thread
/// never reads child files directly; it renders placeholders until the worker
/// reports back.
fn request_child_previews(ui: &AppWindow, shared: &Shared, rows: &[FolderRow]) {
    let generation = shared.preview_generation.get();
    let mut queued = false;
    for path in rows.iter().filter_map(|row| row.content_path.as_deref()) {
        if shared.preview_cache.borrow().contains_key(path) {
            continue;
        }
        if !shared
            .preview_pending
            .borrow_mut()
            .insert(path.to_path_buf())
        {
            continue;
        }
        let job = PreviewJob {
            generation,
            path: path.to_path_buf(),
        };
        if preview_jobs().send(job).is_err() {
            shared.preview_pending.borrow_mut().remove(path);
            continue;
        }
        queued = true;
    }
    if queued {
        schedule_preview_drain(ui, shared);
    }
}

fn schedule_preview_drain(ui: &AppWindow, shared: &Shared) {
    if shared.preview_drain_scheduled.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(16), move || {
        shared.preview_drain_scheduled.set(false);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        drain_preview_results(&shared);
        if !shared.preview_pending.borrow().is_empty() {
            schedule_preview_drain(&ui, &shared);
        }
    });
}

fn drain_preview_results(shared: &Shared) {
    let Some(results) = PREVIEW_RESULTS.get() else {
        return;
    };
    let drained: Vec<PreviewResult> = {
        let Ok(mut results) = results.lock() else {
            return;
        };
        results.drain(..).collect()
    };
    if drained.is_empty() {
        return;
    }
    let current = shared.preview_generation.get();
    let mut changed_paths = HashSet::new();
    for result in drained {
        if result.generation != current {
            continue;
        }
        shared.preview_pending.borrow_mut().remove(&result.path);
        cache_preview(shared, &result.path, result.preview);
        changed_paths.insert(result.path);
    }
    if changed_paths.is_empty() {
        return;
    }
    let rows = shared.children_rows.borrow();
    if rows.len() != shared.children_model.row_count() {
        return;
    }
    for (index, row) in rows.iter().enumerate() {
        let Some(path) = row.content_path.as_deref() else {
            continue;
        };
        if !changed_paths.contains(path) {
            continue;
        }
        let preview = shared
            .preview_cache
            .borrow()
            .get(path)
            .cloned()
            .flatten()
            .unwrap_or_default();
        if let Some(mut entry) = shared.children_model.row_data(index)
            && entry.preview.as_str() != preview
        {
            entry.preview = preview.into();
            shared.children_model.set_row_data(index, entry);
        }
    }
}

fn child_entries(shared: &Shared, rows: &[FolderRow]) -> Vec<ChildEntry> {
    let cache = shared.preview_cache.borrow();
    rows.iter()
        .map(|row| ChildEntry {
            name: row.title.as_str().into(),
            file_name: row.name.as_str().into(),
            preview: row
                .content_path
                .as_deref()
                .and_then(|path| cache.get(path))
                .cloned()
                .flatten()
                .unwrap_or_default()
                .into(),
        })
        .collect()
}

/// Append the next page of child rows without resetting the panel scroll.
fn load_more_children_rows(ui: &AppWindow, shared: &Shared) {
    let Some(context) = children_panel_context(shared) else {
        return;
    };
    if !shared.children_panel_enabled.get() {
        return;
    }
    let Some(folder) = context else {
        return;
    };
    let old = shared.children_model.row_count();
    if old == 0 || shared.children_rows.borrow().len() != old {
        return;
    }
    let end = old.saturating_add(FOLDER_PAGE_ROWS);
    let Ok((rows, _total)) = shared
        .folder
        .borrow_mut()
        .children_of_range(&folder, old, end)
    else {
        return;
    };
    if rows.is_empty() {
        return;
    }
    let entries = child_entries(shared, &rows);
    shared
        .children_rows
        .borrow_mut()
        .extend(rows.iter().cloned());
    shared.children_model.extend(entries);
    shared
        .children_row_limit
        .set(old.saturating_add(rows.len()));
    request_child_previews(ui, shared, &rows);
}

/// Rebuild the child nodes panel for the active document.
///
/// Folder documents list their direct children; normal files (which have no
/// children) keep the panel available and show the empty state. The query
/// never writes document text. Unscanned folders are queued on the background
/// worker; only the current page is published to the Slint model.
fn refresh_children_panel(ui: &AppWindow, shared: &Shared) {
    let context = children_panel_context(shared);
    let enabled = shared.children_panel_enabled.get();
    let available = context.is_some();
    let visible = available && enabled;
    let can_create = visible && children_panel_can_create(shared);
    let title = context
        .as_ref()
        .map(|_| i18n::tr("Child nodes").to_owned())
        .unwrap_or_default();
    let active_folder = context.as_ref().and_then(|folder| folder.clone());
    {
        let mut tracked = shared.children_context_folder.borrow_mut();
        if *tracked != active_folder {
            *tracked = active_folder.clone();
            shared.children_row_limit.set(FOLDER_PAGE_ROWS);
        }
    }
    let mut rows = Vec::new();
    let mut total_children = 0;
    let mut loading = false;
    if visible && let Some(folder) = active_folder.as_deref() {
        let scan_needed = shared.folder.borrow().children_scan_needed(folder);
        match scan_needed {
            Ok(true) => {
                loading = true;
                schedule_folder_scan(
                    ui,
                    shared,
                    folder.to_path_buf(),
                    FolderScanPurpose::ChildrenPanel,
                );
            }
            Ok(false) => {
                match shared.folder.borrow_mut().children_of_range(
                    folder,
                    0,
                    shared.children_row_limit.get(),
                ) {
                    Ok((children, total)) => {
                        rows = children;
                        total_children = total;
                    }
                    Err(error) => {
                        shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                            "Could not read child nodes: {error}",
                            &[("error", error.user_message())],
                        ));
                        refresh_ui_status(ui, shared);
                    }
                }
            }
            Err(error) => {
                shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                    "Could not read child nodes: {error}",
                    &[("error", error.user_message())],
                ));
                refresh_ui_status(ui, shared);
            }
        }
    }
    let entries = child_entries(shared, &rows);
    *shared.children_rows.borrow_mut() = rows;
    shared.children_model.set_vec(entries);
    if visible {
        let rows = shared.children_rows.borrow().clone();
        request_child_previews(ui, shared, &rows);
    }
    ui.set_children_panel_title(title.into());
    ui.set_children_panel_total(i32::try_from(total_children).unwrap_or(i32::MAX));
    ui.set_children_panel_loading(loading);
    ui.set_children_panel_available(available);
    ui.set_children_panel_can_create(can_create);
    ui.set_children_panel_visible(visible);
}

fn children_panel_can_create(shared: &Shared) -> bool {
    if !folder_document_mode(shared) {
        return false;
    }
    let Some(path) = shared.tabs.borrow().active().path().map(Path::to_path_buf) else {
        return false;
    };
    let tree = shared.folder.borrow();
    let Some(root) = tree.root() else {
        return false;
    };
    if folder_node_for_document(&path)
        .is_some_and(|folder| paths::is_within(&folder, root) && tree.is_directory_node(&folder))
    {
        return true;
    }
    paths::is_within(&path, root) && file_ops::note_folder_path(&path).is_some()
}

/// Rebuild the Slint folder rows from the app-level tree. The active file is
/// compared by platform path identity so casing/separator differences do not
/// hide the highlight. Only the current page is published; scrolling near the
/// end appends the next page without rebuilding the model.
fn refresh_folder(ui: &AppWindow, shared: &Shared) {
    // A full folder rebuild follows refresh/open/file operations. Drop the
    // snippet cache so changed or newly created children are re-read.
    invalidate_preview_cache(shared);
    let root_key = {
        let folder = shared.folder.borrow();
        folder.root().map(Path::to_path_buf)
    };
    {
        let mut published = shared.folder_published_root.borrow_mut();
        if *published != root_key {
            *published = root_key;
            shared.folder_row_limit.set(FOLDER_PAGE_ROWS);
        }
    }
    reconcile_folder_selection(shared);
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let (entries, root_name, open) = {
        let folder = shared.folder.borrow();
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode: folder.is_document_mode(),
        };
        let entries = build_folder_entries_range(&folder, 0, shared.folder_row_limit.get(), &flags);
        (entries, folder.root_name().to_owned(), folder.is_open())
    };
    *shared.folder_active_key.borrow_mut() = active_key;
    shared.folder_model.set_vec(entries);
    sync_folder_root_cursor(ui, shared);
    let last_folder = shared.last_folder.borrow().clone();
    ui.set_folder_visible(open);
    ui.set_folder_loading(shared.folder_loading.get());
    ui.set_folder_root_name(root_name.into());
    ui.set_folder_can_reopen(!open && last_folder.is_some());
    ui.set_folder_last_path(
        last_folder
            .map(|path| path.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    if !open {
        ui.set_folder_sidebar_visible(false);
    }
    refresh_children_panel(ui, shared);
}

/// Append the next folder-row page while preserving the current scroll.
fn load_more_folder_rows(shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let old = shared.folder_model.row_count();
    let entries = {
        let folder = shared.folder.borrow();
        let total = folder.row_count();
        if old >= total {
            return;
        }
        let end = old.saturating_add(FOLDER_PAGE_ROWS).min(total);
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode: folder.is_document_mode(),
        };
        let entries = build_folder_entries_range(&folder, old, end, &flags);
        shared.folder_row_limit.set(end.max(FOLDER_PAGE_ROWS));
        entries
    };
    if entries.is_empty() {
        return;
    }
    shared.folder_model.extend(entries);
}

/// Per-row presentation flags shared by all rows in one model snapshot.
struct FolderRowFlags<'a> {
    active_path: Option<&'a Path>,
    active_key: Option<&'a PathBuf>,
    context_path: Option<&'a Path>,
    cursor_path: Option<&'a Path>,
    document_mode: bool,
}

/// Build the Slint DTO rows for a range of the flattened tree.
fn build_folder_entries_range(
    folder: &FolderTree,
    start: usize,
    end: usize,
    flags: &FolderRowFlags<'_>,
) -> Vec<FolderEntry> {
    folder
        .row_range(start, end)
        .into_iter()
        .map(|row| folder_entry(row, flags))
        .collect()
}

fn is_active_folder_row(
    row: &FolderRow,
    active_path: Option<&Path>,
    active_key: Option<&PathBuf>,
    document_mode: bool,
) -> bool {
    // A folder document highlights the folder row in document mode. In tree
    // mode the folder's own reserved note is hidden from the tree, so it has no
    // row to highlight; files always compare by their own path.
    let active_target = if row.is_dir {
        document_mode
            .then_some(row.content_path.as_deref())
            .flatten()
    } else {
        Some(row.path.as_path())
    };
    match (active_target, active_path, active_key) {
        (Some(target), Some(active_path), Some(active_key)) => {
            target == active_path
                || (target.file_name() == active_path.file_name()
                    && paths::path_key(target) == *active_key)
        }
        _ => false,
    }
}

fn folder_entry(row: FolderRow, flags: &FolderRowFlags<'_>) -> FolderEntry {
    let active = is_active_folder_row(
        &row,
        flags.active_path,
        flags.active_key,
        flags.document_mode,
    );
    let context = flags
        .context_path
        .is_some_and(|context| row.path == context);
    let cursor = flags.cursor_path.is_some_and(|cursor| row.path == cursor);
    FolderEntry {
        name: row.title.into(),
        file_name: row.name.into(),
        depth: i32::try_from(row.depth).unwrap_or(i32::MAX),
        is_dir: row.is_dir,
        expanded: row.expanded,
        active,
        context,
        cursor,
    }
}

/// Refresh the active-row flags when the active tab's file identity changed.
///
/// Switching tabs keeps the workspace tree's visible content by default so the
/// sidebar does not jump around. The `reveal_active_on_tab_switch` setting
/// restores the old behaviour for users who want the active file's ancestors
/// expanded automatically. Explicit opens (recent files, dialogs, workspace
/// nodes) always call [`reveal_active_file`] before loading the tab.
///
/// `force` rebuilds the model even when the active path key did not change; the
/// header's manual locate action uses it after revealing collapsed ancestors.
///
/// Returns the visible row index of the active file when it is present in the
/// current tree. [`load_active_tab`] uses it to scroll the sidebar to that row
/// when the setting is enabled.
fn refresh_folder_active(shared: &Shared, force: bool) -> Option<usize> {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    if !force && *shared.folder_active_key.borrow() == active_key {
        return None;
    }
    if !shared.folder.borrow().is_open() {
        *shared.folder_active_key.borrow_mut() = active_key;
        return None;
    }
    if shared
        .settings
        .borrow()
        .workspace
        .reveal_active_on_tab_switch
        && let Some(path) = active_path.as_deref()
    {
        shared.folder.borrow_mut().reveal(path);
    }
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let (active_row, entries) = {
        let folder = shared.folder.borrow();
        let document_mode = folder.is_document_mode();
        let active_row = folder.find_row_index(|row| {
            is_active_folder_row(
                row,
                active_path.as_deref(),
                active_key.as_ref(),
                document_mode,
            )
        });
        if let Some(index) = active_row {
            let limit = shared.folder_row_limit.get();
            if index >= limit {
                let pages = index / FOLDER_PAGE_ROWS + 1;
                shared
                    .folder_row_limit
                    .set(pages.saturating_mul(FOLDER_PAGE_ROWS));
            }
        }
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode,
        };
        let entries = build_folder_entries_range(&folder, 0, shared.folder_row_limit.get(), &flags);
        (active_row.filter(|index| *index < entries.len()), entries)
    };
    if shared.folder_model.row_count() == entries.len() {
        for (index, entry) in entries.into_iter().enumerate() {
            if shared.folder_model.row_data(index).is_none_or(|old| {
                old.active != entry.active
                    || old.context != entry.context
                    || old.cursor != entry.cursor
            }) {
                shared.folder_model.set_row_data(index, entry);
            }
        }
    } else {
        shared.folder_model.set_vec(entries);
    }
    *shared.folder_active_key.borrow_mut() = active_key;
    active_row
}

/// Center a folder row after the tree model/layout has updated.
///
/// `require_setting` is true for automatic tab-switch scrolling, which is
/// disabled unless `reveal_active_on_tab_switch` is on. The header's explicit
/// locate button passes false and always scrolls. A zero-delay timer lets
/// `ListView` finish laying out newly revealed rows before
/// `scroll-folder-to-index` computes the target.
fn schedule_folder_scroll(ui: &AppWindow, shared: &Shared, row: usize, require_setting: bool) {
    let index = i32::try_from(row).unwrap_or(i32::MAX);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if require_setting
            && !shared
                .settings
                .borrow()
                .workspace
                .reveal_active_on_tab_switch
        {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.invoke_scroll_folder_to_index(index);
    });
}

fn scroll_folder_to_row(ui: &AppWindow, shared: &Shared, row: usize) {
    if !shared
        .settings
        .borrow()
        .workspace
        .reveal_active_on_tab_switch
    {
        return;
    }
    schedule_folder_scroll(ui, shared, row, true);
}

/// Why the header's locate action has no row to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FolderLocateError {
    NoWorkspace,
    Untitled,
    OutsideWorkspace,
    NoVisibleRow,
}

impl FolderLocateError {
    fn message(self) -> &'static str {
        match self {
            Self::NoWorkspace => i18n::tr("No file tree is open."),
            Self::Untitled => {
                i18n::tr("The current tab is not saved, so there is no node to reveal.")
            }
            Self::OutsideWorkspace => {
                i18n::tr("The current tab is outside the open file tree and cannot be revealed.")
            }
            Self::NoVisibleRow => i18n::tr(
                "The current tab has no visible node in the file tree and cannot be revealed.",
            ),
        }
    }
}

/// Reveal the active file and rebuild the tree so its row exists.
///
/// This is the model half of the header's locate action; it works regardless
/// of the tab-switch setting. A missing workspace, an untitled tab, a path
/// outside the workspace, and a target without a visible row all report a
/// distinct error so the caller can show a useful notice instead of silently
/// doing nothing.
fn folder_locate_target(shared: &Shared) -> Result<PathBuf, FolderLocateError> {
    let Some(path) = shared.tabs.borrow().active().path().map(Path::to_path_buf) else {
        return Err(FolderLocateError::Untitled);
    };
    let (root, document_mode) = {
        let folder = shared.folder.borrow();
        let Some(root) = folder.root().map(Path::to_path_buf) else {
            return Err(FolderLocateError::NoWorkspace);
        };
        (root, folder.is_document_mode())
    };
    let target = if document_mode {
        folder_node_for_document(&path).unwrap_or(path)
    } else {
        path
    };
    if !paths::is_within(&target, &root) {
        return Err(FolderLocateError::OutsideWorkspace);
    }
    Ok(target)
}

#[cfg(test)]
fn prepare_folder_locate(shared: &Shared) -> Result<usize, FolderLocateError> {
    folder_locate_target(shared)?;
    reveal_active_file(shared);
    refresh_folder_active(shared, true).ok_or(FolderLocateError::NoVisibleRow)
}

/// Header action: expand the active file's ancestors and scroll to its row.
fn locate_active_folder_node(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    match folder_locate_target(shared) {
        Ok(target) => {
            shared.folder_locate_pending.set(true);
            reveal_path_async(ui, shared, target);
        }
        Err(error) => set_transient_error(ui, shared, error.message()),
    }
    ui.invoke_focus_editor();
}

/// Why the header's collapse action folded nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FolderCollapseError {
    NoWorkspace,
    Untitled,
    OutsideWorkspace,
    NothingExpanded,
}

impl FolderCollapseError {
    fn message(self) -> &'static str {
        match self {
            Self::NoWorkspace => i18n::tr("No file tree is open."),
            Self::Untitled => {
                i18n::tr("The current tab is not saved, so there is no folder to collapse.")
            }
            Self::OutsideWorkspace => i18n::tr(
                "The current tab is outside the open file tree and cannot collapse folders.",
            ),
            Self::NothingExpanded => i18n::tr(
                "All folders for the current tab are already collapsed; there is no parent folder to collapse.",
            ),
        }
    }
}

/// Fold the closest expanded directory above the active document.
///
/// The tree walks at most one level per call, so consecutive clicks keep
/// folding parents until the top-level folder row is collapsed. The bridge only
/// translates the tree outcome into a user-facing notice; it never reimplements
/// the ancestor walk.
fn prepare_folder_collapse(shared: &Shared) -> Result<PathBuf, FolderCollapseError> {
    let Some(path) = shared.tabs.borrow().active().path().map(Path::to_path_buf) else {
        return Err(FolderCollapseError::Untitled);
    };
    match shared.folder.borrow_mut().collapse_active_directory(&path) {
        ActiveDirectoryCollapse::Collapsed(path) => Ok(path),
        ActiveDirectoryCollapse::NoWorkspace => Err(FolderCollapseError::NoWorkspace),
        ActiveDirectoryCollapse::OutsideWorkspace => Err(FolderCollapseError::OutsideWorkspace),
        ActiveDirectoryCollapse::NothingExpanded => Err(FolderCollapseError::NothingExpanded),
    }
}

/// Header action: collapse the active document's directory, then its parents.
fn collapse_active_folder_directory(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    match prepare_folder_collapse(shared) {
        Ok(_) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => set_transient_error(ui, shared, error.message()),
    }
    ui.invoke_focus_editor();
}

/// Update only the context-menu highlight. The active row and scroll position
/// are untouched, so right-clicking never jumps the tree.
fn refresh_folder_context(shared: &Shared) {
    if !shared.folder.borrow().is_open() {
        return;
    }
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let entries = {
        let folder = shared.folder.borrow();
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode: folder.is_document_mode(),
        };
        build_folder_entries_range(&folder, 0, shared.folder_row_limit.get(), &flags)
    };
    if shared.folder_model.row_count() == entries.len() {
        for (index, entry) in entries.into_iter().enumerate() {
            if shared
                .folder_model
                .row_data(index)
                .is_none_or(|old| old.context != entry.context || old.cursor != entry.cursor)
            {
                shared.folder_model.set_row_data(index, entry);
            }
        }
    } else {
        shared.folder_model.set_vec(entries);
    }
}

fn request_close_tab_index(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let id = shared.tabs.borrow().tabs().get(index).map(|tab| tab.id());
    if let Some(id) = id {
        request_close_tab_id(ui, shared, id);
    }
}

/// Open the tab context menu without switching the active document.
fn show_tab_menu(ui: &AppWindow, shared: &Shared, index: i32, x: f32, y: f32) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let (id, locked) = {
        let tabs = shared.tabs.borrow();
        let Some(tab) = tabs.tabs().get(index) else {
            return;
        };
        (tab.id(), tab.is_locked())
    };
    *shared.tab_menu_target.borrow_mut() = Some(id);
    ui.set_tab_menu_can_rename(tab_rename_target(shared, id).is_some());
    ui.set_tab_menu_locked(locked);
    ui.set_tab_menu_x(x.max(0.0));
    ui.set_tab_menu_y(y.max(0.0));
    ui.set_tab_menu_visible(true);
    // Only one context surface may be open at a time. The tab menu owns the
    // target tab, so opening it must not leave a stale editor/folder target.
    ui.set_more_visible(false);
    wysiwyg::dismiss_context_menu(ui, shared);
    dismiss_folder_menu(ui, shared);
    ui.invoke_focus_tab_menu();
}

fn dismiss_tab_menu(ui: &AppWindow, shared: &Shared) {
    let had_menu = ui.get_tab_menu_visible() || shared.tab_menu_target.borrow().is_some();
    *shared.tab_menu_target.borrow_mut() = None;
    ui.set_tab_menu_visible(false);
    if had_menu {
        ui.invoke_focus_editor();
    }
}

/// Close every context surface and replay the right-button press at the same
/// window position on the next event-loop turn.
///
/// The replay is deferred so Slint has applied the visibility changes before
/// hit-testing; delivering it synchronously would keep the event inside the
/// closing backdrop's mouse handling. The closing backdrop still owns the
/// right-button grab from the original press (the folder/tab overlays use
/// `visible`, so their items stay alive), and Slint would route the replayed
/// press back to that backdrop without hit-testing. Releasing the button first
/// drops the grab. The press then hits the content underneath, and the final
/// release clears the new target's grab even if the physical release already
/// happened before this deferred replay. The content underneath decides which
/// menu (row, tree or tab) to open, keeping the same single hit-testing path as
/// a normal right click.
fn retarget_open_menu(ui: &AppWindow, shared: &Shared, x: f32, y: f32) {
    ui.set_more_visible(false);
    wysiwyg::dismiss_context_menu(ui, shared);
    dismiss_folder_menu(ui, shared);
    dismiss_tab_menu(ui, shared);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(0), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let position = LogicalPosition::new(x, y);
        let _ = ui
            .window()
            .dispatch_event_with_result(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Right,
            });
        let _ = ui
            .window()
            .dispatch_event_with_result(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Right,
            });
        let _ = ui
            .window()
            .dispatch_event_with_result(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Right,
            });
    });
}

fn take_tab_menu_target(ui: &AppWindow, shared: &Shared) -> Option<TabId> {
    let target = shared.tab_menu_target.borrow_mut().take();
    ui.set_tab_menu_visible(false);
    target
}

/// Resolve the file or folder that a tab rename should target.
///
/// A folder-document tab shows the folder name but is backed by the hidden
/// folder note, so renaming it must rename the folder itself to keep the
/// `<folder>/.<folder>.md` convention intact. The workspace root has no parent
/// name to rename and is therefore not renameable from a tab.
fn tab_rename_target(shared: &Shared, id: TabId) -> Option<(PathBuf, bool)> {
    let tabs = shared.tabs.borrow();
    let path = tabs.tab_by_id(id)?.controller().path()?;
    if let Some(folder) = folder_node_for_document(path) {
        let root = shared.folder.borrow().root().map(Path::to_path_buf);
        if root
            .as_deref()
            .is_some_and(|root| paths::path_key(root) == paths::path_key(&folder))
        {
            return None;
        }
        Some((folder, true))
    } else {
        Some((path.to_path_buf(), false))
    }
}

fn tab_menu_rename(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some((path, is_dir)) = tab_rename_target(shared, id) else {
        ui.invoke_focus_editor();
        return;
    };
    show_rename_dialog(ui, shared, path, is_dir);
}

fn tab_menu_toggle_lock(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(locked) = shared
        .tabs
        .borrow()
        .tab_by_id(id)
        .map(|tab| !tab.is_locked())
    else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow_mut().set_tab_locked(id, locked) {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_editor();
}

fn tab_menu_close(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    request_close_tab_id(ui, shared, id);
}

fn tab_menu_close_others(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close_others(id);
    handle_close_step(ui, shared, step);
}

fn tab_menu_close_to_left(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close_to_left(id);
    handle_close_step(ui, shared, step);
}

fn tab_menu_close_to_right(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close_to_right(id);
    handle_close_step(ui, shared, step);
}

fn tab_menu_close_all(ui: &AppWindow, shared: &Shared) {
    if take_tab_menu_target(ui, shared).is_none() {
        ui.invoke_focus_editor();
        return;
    }
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close_all();
    handle_close_step(ui, shared, step);
}

fn show_recovery_if_needed(ui: &AppWindow, shared: &Shared) {
    if !shared.settings.borrow().recovery.enabled {
        return;
    }
    let entries = match recovery::scan() {
        Ok(entries) => entries,
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not scan recovery drafts: {error}",
                &[("error", error.user_message())],
            ));
            return;
        }
    };
    if entries.is_empty() {
        return;
    }
    *shared.recovery_entries.borrow_mut() = entries;
    refresh_recovery(ui, shared);
    ui.set_recovery_visible(true);
    refresh_ui_status(ui, shared);
}

fn refresh_recovery(ui: &AppWindow, shared: &Shared) {
    let entries: Vec<RecoveryEntry> = shared
        .recovery_entries
        .borrow()
        .iter()
        .map(|stored| {
            let path = stored
                .snapshot
                .path
                .as_deref()
                .unwrap_or(i18n::tr("Untitled"));
            let preview = stored
                .snapshot
                .text
                .replace('\n', " ")
                .chars()
                .take(120)
                .collect::<String>();
            RecoveryEntry {
                title: path.to_owned().into(),
                saved_at: recovery::format_saved_at(stored.snapshot.saved_at_ms).into(),
                preview: preview.into(),
                conflict: stored.disk_conflict,
            }
        })
        .collect();
    shared.recovery_model.set_vec(entries);
    let _ = ui;
}

fn remove_recovery_entry(ui: &AppWindow, shared: &Shared, index: usize) {
    let mut entries = shared.recovery_entries.borrow_mut();
    if index < entries.len() {
        entries.remove(index);
    }
    drop(entries);
    refresh_recovery(ui, shared);
    if shared.recovery_entries.borrow().is_empty() {
        ui.set_recovery_visible(false);
        ui.invoke_focus_editor();
    }
}

fn restore_recovery(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let stored = shared.recovery_entries.borrow().get(index).cloned();
    let Some(stored) = stored else {
        return;
    };
    let conflict = stored.disk_conflict;
    let restored = {
        let mut tabs = shared.tabs.borrow_mut();
        recovery::restore_into(&mut tabs, &stored)
    };
    match restored {
        Ok(_) => {
            if conflict {
                shared.tabs.borrow_mut().active_mut().set_error(
                    i18n::tr(
                        "Draft recovered, but the original file on disk changed after the crash; saving will overwrite it. Please confirm first.",
                    )
                        .to_owned(),
                );
            }
            remove_recovery_entry(ui, shared, index);
            reset_search_ui(ui, shared);
            reveal_active_file_async(ui, shared);
            load_active_tab_keep_layout(ui, shared);
            refresh_recent(shared);
            schedule_recovery(ui, shared);
            ui.invoke_focus_editor();
        }
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not recover draft: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}

fn discard_recovery(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let stored = shared.recovery_entries.borrow().get(index).cloned();
    let Some(stored) = stored else {
        return;
    };
    flush_recovery_queue();
    if let Err(error) = recovery::delete_snapshot(&stored) {
        shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
            "Could not delete recovery snapshot: {error}",
            &[("error", error.user_message())],
        ));
        refresh_ui_status(ui, shared);
        return;
    }
    remove_recovery_entry(ui, shared, index);
    refresh_ui_status(ui, shared);
}

fn schedule_recovery(ui: &AppWindow, shared: &Shared) {
    if !shared.settings.borrow().recovery.enabled {
        return;
    }
    if !shared.tabs.borrow().active().is_dirty() {
        return;
    }
    let generation = shared.recovery_generation.get().wrapping_add(1);
    shared.recovery_generation.set(generation);
    shared.recovery_refresh_scheduled.set(true);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(
        Duration::from_millis(recovery::RECOVERY_DEBOUNCE_MS),
        move || {
            repeat_recovery(weak, shared, generation);
        },
    );
}

fn drain_recovery_results(shared: &Shared) {
    let Some(results) = RECOVERY_RESULTS.get() else {
        return;
    };
    let Ok(mut results) = results.lock() else {
        return;
    };
    if results.is_empty() {
        return;
    }
    let mut saved = shared.recovery_saved.borrow_mut();
    let mut pending = shared.recovery_pending.borrow_mut();
    for (tab_id, revision, ok) in results.drain(..) {
        if pending.get(&tab_id) == Some(&revision) {
            pending.remove(&tab_id);
        }
        if ok {
            saved.insert(tab_id, revision);
        }
    }
}

fn repeat_recovery(weak: slint::Weak<AppWindow>, shared: Shared, generation: u64) {
    if shared.recovery_generation.get() != generation {
        return;
    }
    let Some(_ui) = weak.upgrade() else {
        return;
    };
    if !shared.settings.borrow().recovery.enabled {
        shared.recovery_refresh_scheduled.set(false);
        return;
    }
    let interval = shared.settings.borrow().recovery.interval_ms();
    drain_recovery_results(&shared);
    {
        let tabs = shared.tabs.borrow();
        for tab in tabs.tabs() {
            let controller = tab.controller();
            if !controller.is_dirty() {
                continue;
            }
            // Snapshot text only changes with the revision. Rewriting the same
            // 10 MB JSON every five seconds burns disk and UI time without
            // improving crash recovery.
            let tab_id = tab.id().value();
            let revision = controller.document().revision();
            {
                let saved = shared.recovery_saved.borrow();
                let pending = shared.recovery_pending.borrow();
                if saved.get(&tab_id) == Some(&revision) || pending.get(&tab_id) == Some(&revision)
                {
                    continue;
                }
            }
            let Some(snapshot) = recovery::snapshot_for_tab(tab) else {
                continue;
            };
            let directory = recovery::recovery_dir();
            let job = RecoveryJob::Save {
                directory: directory.clone(),
                snapshot,
                revision,
            };
            match recovery_jobs().send(job) {
                Ok(()) => {
                    shared
                        .recovery_pending
                        .borrow_mut()
                        .insert(tab_id, revision);
                }
                Err(error) => {
                    // The worker is unavailable; keep the old synchronous
                    // behavior instead of dropping the snapshot.
                    if let RecoveryJob::Save {
                        directory,
                        snapshot,
                        revision,
                    } = error.0
                        && recovery::save_snapshot_in(&directory, &snapshot).is_ok()
                    {
                        shared.recovery_saved.borrow_mut().insert(tab_id, revision);
                    }
                }
            }
        }
    }
    let dirty = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .any(|tab| tab.controller().is_dirty());
    if !dirty {
        shared.recovery_refresh_scheduled.set(false);
        return;
    }
    Timer::single_shot(Duration::from_millis(interval), move || {
        repeat_recovery(weak, shared, generation);
    });
}

pub(crate) fn refresh_status(ui: &AppWindow, shared: &Shared, transient_error: Option<&str>) {
    let tabs = shared.tabs.borrow();
    let controller = tabs.active();
    if controller.selection().is_empty() {
        ui.set_context_menu_visible(false);
    }
    let status = controller.status();
    ui.set_window_title(controller.title().into());
    ui.set_status_path(status.path_label.into());
    ui.set_status_position(
        i18n::trf(
            "Ln {line}, Col {column}",
            &[
                ("line", status.line.to_string()),
                ("column", status.column.to_string()),
            ],
        )
        .into(),
    );
    ui.set_status_selection(
        i18n::trf(
            "Sel {count}",
            &[("count", status.selection_chars.to_string())],
        )
        .into(),
    );
    ui.set_status_chars(
        i18n::trf("{count} chars", &[("count", status.char_count.to_string())]).into(),
    );
    ui.set_status_encoding(status.encoding.into());
    let encoding_switchable = controller.is_encoding_switchable();
    ui.set_encoding_switchable(encoding_switchable);
    ui.set_encoding_manual(controller.is_display_encoding_manual());
    ui.set_encoding_detected(controller.document().source_encoding().label().into());
    if encoding_switchable {
        let current = if controller.is_display_encoding_manual() {
            SourceEncoding::display_encodings()
                .iter()
                .position(|encoding| *encoding == controller.display_encoding())
                .map_or(0, |index| index as i32 + 1)
        } else {
            0
        };
        ui.set_encoding_current(current);
    } else {
        ui.set_encoding_current(0);
        ui.set_encoding_menu_visible(false);
    }
    ui.set_status_line_ending(status.line_ending.into());
    ui.set_can_undo(controller.can_undo());
    ui.set_can_redo(controller.can_redo());
    ui.set_can_refresh_document(controller.can_refresh_document());
    ui.set_read_only(controller.is_read_only());
    ui.set_encoding_read_only(controller.is_encoding_read_only());
    ui.set_search_count(controller.search_status().label().into());
    ui.set_status_dirty(
        if status.dirty {
            i18n::tr("Modified")
        } else {
            i18n::tr("Saved")
        }
        .into(),
    );
    match visible_error_message(transient_error, controller.error_message()) {
        Some(message) => {
            ui.set_error_message(message.into());
            ui.set_error_visible(true);
        }
        None => {
            ui.set_error_message("".into());
            ui.set_error_visible(false);
        }
    }
}

pub(crate) fn toggle_mode(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().active().is_image()
        || shared.tabs.borrow().active().is_encoding_read_only()
    {
        ui.invoke_focus_editor();
        return;
    }
    wysiwyg::hide_inline_link_completion(ui, shared);
    let mode = shared.tabs.borrow_mut().toggle_view_mode();
    ui.set_source_mode(mode == ViewMode::Source);
    // Both modes share the virtualized row surface. Switching only swaps the
    // layout builder (plain source rows vs. rich Markdown rows), so the full
    // document is never handed to a monolithic native text control. Keep the
    // source line at the viewport top: row heights differ between modes, and
    // revealing the caret would move a reader who scrolled away from it.
    wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    ui.invoke_focus_hidden();
}

fn load_window(ui: &AppWindow, shared: &Shared, target: ScrollTarget) {
    load_window_with_focus(ui, shared, target, true);
}

fn load_window_with_focus(
    ui: &AppWindow,
    shared: &Shared,
    target: ScrollTarget,
    focus_editor: bool,
) {
    wysiwyg::hide_inline_link_completion(ui, shared);
    let mode = shared.tabs.borrow().view_mode();
    ui.set_source_mode(mode == ViewMode::Source);
    match target {
        ScrollTarget::Top => {
            wysiwyg::rebuild(ui, shared);
            ui.invoke_reset_wysiwyg_scroll();
        }
        ScrollTarget::Caret => {
            wysiwyg::rebuild(ui, shared);
            ui.invoke_scroll_to_caret();
        }
        ScrollTarget::KeepViewport => wysiwyg::rebuild_keeping_viewport(ui, shared),
    }
    if focus_editor {
        ui.invoke_focus_editor();
    }
    refresh_document_meta(ui, shared);
}

#[cfg(test)]
mod font_fallback_tests {
    use super::{FontMetrics, settings, should_apply_default_font_fallback};

    #[test]
    fn only_the_shipped_default_switches_to_the_platform_fallback() {
        let proportional = FontMetrics {
            space: FontMetrics::default().cell * 0.25,
            narrow: FontMetrics::default().cell * 0.3,
            ..FontMetrics::default()
        };
        assert!(!proportional.looks_monospace());
        assert!(should_apply_default_font_fallback(
            settings::DEFAULT_FONT_FAMILY,
            &proportional,
            false
        ));
        assert!(!should_apply_default_font_fallback(
            "Noto Sans CJK SC",
            &proportional,
            false
        ));
        assert!(!should_apply_default_font_fallback(
            settings::DEFAULT_FONT_FAMILY,
            &FontMetrics::default(),
            false
        ));
        assert!(!should_apply_default_font_fallback(
            settings::DEFAULT_FONT_FAMILY,
            &proportional,
            true
        ));
    }
}

#[cfg(test)]
mod analysis_cache_tests {
    use super::*;
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::WysiwygLayout;

    #[test]
    fn shared_analysis_cache_advances_through_local_edits() {
        let source = "# Title\n\nbody **bold** text\n\ntail\n";
        let doc = markdown::parse(source);
        let mut layout = WysiwygLayout::build(source, &doc);
        let cache = AnalysisCache::from_doc(&doc);
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            FolderTree::default(),
            None,
        );
        shared.store_analysis_cache((1, 0), cache);
        assert_eq!(
            shared.analysis_cache_analysis((1, 0)),
            Some(analysis::analyze_source(source))
        );

        let at = source.find("bold").unwrap();
        let window = layout.analysis_edit_window(&(at..at), "*");
        layout.apply_local_edit(at..at, "*").expect("local edit");
        let edited = source.replacen("bold", "*bold", 1);
        assert!(shared.update_analysis_cache_after_edit((1, 0), (1, 1), window));
        assert_eq!(
            shared.analysis_cache_analysis((1, 1)),
            Some(analysis::analyze_source(&edited))
        );

        // A mismatched revision drops the cache instead of serving stale data.
        assert!(!shared.update_analysis_cache_after_edit((1, 0), (1, 2), None));
        assert_eq!(shared.analysis_cache_analysis((1, 1)), None);
    }
}

#[cfg(test)]
mod outline_availability_tests {
    use std::fs;

    use super::*;

    #[test]
    fn outline_list_is_empty_for_source_and_non_markdown_tabs() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let markdown = directory.path().join("note.md");
        fs::write(&markdown, "# One\n\nbody\n\n## Two\n").unwrap();
        let text = directory.path().join("note.txt");
        fs::write(&text, "# Not an outline heading\n").unwrap();

        let mut manager = TabManager::new();
        manager.open_in_new_tab(&markdown).unwrap();
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let ui = AppWindow::new().unwrap();
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));

        refresh_document_meta(&ui, &shared);
        assert_eq!(shared.outline_model.row_count(), 2);

        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_view_mode(ViewMode::Source);
        refresh_ui_status(&ui, &shared);
        assert_eq!(shared.outline_model.row_count(), 0);
        assert_eq!(ui.get_outline_active_index(), -1);
        assert_eq!(
            shared.outline.borrow().len(),
            2,
            "Source keeps the cached Markdown outline for toggling back"
        );

        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_view_mode(ViewMode::Wysiwyg);
        refresh_ui_status(&ui, &shared);
        assert_eq!(shared.outline_model.row_count(), 2);

        shared.tabs.borrow_mut().open_in_new_tab(&text).unwrap();
        shared.meta_key.set(None);
        shared.clear_analysis_cache();
        refresh_document_meta(&ui, &shared);
        assert_eq!(shared.outline_model.row_count(), 0);
        assert_eq!(
            shared.outline.borrow().len(),
            1,
            "analysis still runs for the word count"
        );

        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_view_mode(ViewMode::Wysiwyg);
        refresh_ui_status(&ui, &shared);
        assert_eq!(
            shared.outline_model.row_count(),
            0,
            "non-Markdown stays empty in manual Wysiwyg"
        );
        assert_eq!(ui.get_outline_active_index(), -1);

        let markdown_index = shared
            .tabs
            .borrow()
            .tabs()
            .iter()
            .position(|tab| tab.controller().path() == Some(markdown.as_path()))
            .expect("markdown tab");
        shared.tabs.borrow_mut().activate(markdown_index);
        shared.meta_key.set(None);
        shared.clear_analysis_cache();
        refresh_document_meta(&ui, &shared);
        assert_eq!(shared.outline_model.row_count(), 2);
    }

    #[test]
    fn outline_model_lists_blockquote_headings_and_folds_by_level() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let markdown = directory.path().join("note.md");
        fs::write(
            &markdown,
            "# One\n\n> ## Quoted\n>\n> > ### Nested quote\n\n## Two\n",
        )
        .unwrap();

        let mut manager = TabManager::new();
        manager.open_in_new_tab(&markdown).unwrap();
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let ui = AppWindow::new().unwrap();
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));

        refresh_document_meta(&ui, &shared);
        let entries = |shared: &Shared| {
            (0..shared.outline_model.row_count())
                .map(|index| shared.outline_model.row_data(index).unwrap())
                .collect::<Vec<_>>()
        };
        let initial = entries(&shared);
        let texts: Vec<&str> = initial.iter().map(|entry| entry.text.as_str()).collect();
        let levels: Vec<i32> = initial.iter().map(|entry| entry.level).collect();
        let source_indices: Vec<i32> = initial.iter().map(|entry| entry.source_index).collect();
        assert_eq!(texts, vec!["One", "Quoted", "Nested quote", "Two"]);
        assert_eq!(levels, vec![1, 2, 3, 2]);
        assert_eq!(source_indices, vec![0, 1, 2, 3]);
        assert!(initial[1].has_children);

        // Collapsing the quoted H2 hides only its nested H3 child.
        toggle_outline_item(&ui, &shared, 1);
        let collapsed = entries(&shared);
        let texts: Vec<&str> = collapsed.iter().map(|entry| entry.text.as_str()).collect();
        assert_eq!(texts, vec!["One", "Quoted", "Two"]);
        assert!(collapsed[1].collapsed);

        toggle_outline_item(&ui, &shared, 1);
        assert_eq!(shared.outline_model.row_count(), 4);
    }
}

#[cfg(test)]
mod viewport_ownership_tests {
    use super::*;

    #[test]
    fn outline_jump_cancels_a_pending_layout_scroll_restore() {
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            FolderTree::default(),
            None,
        );
        // `refresh_active_wrap` schedules a deferred restore of the pre-jump
        // viewport after it rewraps the target heading.
        let pending = shared.begin_scroll_restore();
        assert!(shared.scroll_restore_is_current(pending));

        // The jump computes and applies its own target; the timer must not run.
        shared.claim_viewport();
        assert!(!shared.scroll_restore_is_current(pending));

        let next_layout_pass = shared.begin_scroll_restore();
        assert!(shared.scroll_restore_is_current(next_layout_pass));
    }

    #[test]
    fn jump_path_claims_the_viewport_before_setting_the_target_scroll() {
        let source = include_str!("mod.rs");
        let start = source.find("fn jump_to_source_offset").unwrap();
        let body = &source[start..=start + source[start..].find("\n}\n").unwrap()];
        let sync = body.find("wysiwyg::sync_caret").unwrap();
        let claim = body.find("shared.claim_viewport()").unwrap();
        let target = body.find("wysiwyg::scroll_top_for_row").unwrap();
        assert!(
            sync < claim && claim < target,
            "the jump must cancel pending layout restores after sync_caret and before scrolling"
        );
    }

    #[test]
    fn search_reveal_cancels_a_pending_layout_scroll_restore() {
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            FolderTree::default(),
            None,
        );
        // Moving the search selection to another row reveals that row's
        // markers, so `sync_caret` schedules a restore of the pre-search
        // viewport.
        let pending = shared.begin_scroll_restore();
        assert!(shared.scroll_restore_is_current(pending));

        shared.claim_viewport();
        assert!(!shared.scroll_restore_is_current(pending));
    }

    #[test]
    fn search_reveal_claims_the_viewport_before_the_match_scroll() {
        let source = include_str!("mod.rs");
        let start = source.find("fn reveal_search_selection").unwrap();
        let body = &source[start..=start + source[start..].find("\n}\n").unwrap()];
        let sync = body.find("wysiwyg::sync_caret").unwrap();
        let claim = sync + body[sync..].find("shared.claim_viewport()").unwrap();
        let target = claim + body[claim..].find("scroll_search_match_into_view").unwrap();
        assert!(
            sync < claim && claim < target,
            "search must cancel pending layout restores after sync_caret and before revealing the match"
        );
    }
}

#[cfg(test)]
mod transient_error_tests {
    use super::*;

    #[test]
    fn shell_notice_is_not_stored_on_the_active_tab() {
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            FolderTree::default(),
            None,
        );
        *shared.transient_error.borrow_mut() = Some("无法打开图片.png".to_owned());
        assert!(shared.tabs.borrow().active().error_message().is_none());
        assert_eq!(
            visible_error_message(
                shared.transient_error.borrow().as_deref(),
                shared.tabs.borrow().active().error_message(),
            ),
            Some("无法打开图片.png")
        );

        clear_transient_error(&shared);
        assert!(shared.transient_error.borrow().is_none());
        assert!(visible_error_message(None, None).is_none());
    }

    #[test]
    fn controller_error_remains_visible_without_a_shell_notice() {
        assert_eq!(
            visible_error_message(None, Some("保存失败")),
            Some("保存失败")
        );
        assert_eq!(
            visible_error_message(Some("打开失败"), Some("保存失败")),
            Some("保存失败")
        );
    }
}

#[cfg(test)]
mod search_escape_tests {
    use super::is_search_escape;

    #[test]
    fn escape_closes_only_an_open_find_bar() {
        assert!(is_search_escape("\u{001b}", true));
        assert!(!is_search_escape("\u{001b}", false));
        assert!(!is_search_escape("f", true));
    }
}

#[cfg(test)]
mod search_open_tests {
    #[test]
    fn open_search_never_scrolls_by_itself() {
        let source = include_str!("mod.rs");
        let start = source.find("pub(crate) fn open_search").unwrap();
        let body = &source[start..=start + source[start..].find("\n}\n").unwrap()];
        assert!(
            !body.contains("Timer::single_shot") && !body.contains("scroll_to_caret"),
            "opening find must not move the viewport; search navigation owns scrolling"
        );
    }
}

#[cfg(test)]
mod search_prefill_tests {
    use super::{search_needle_from_display, to_single_line_search_display};

    #[test]
    fn multiline_selection_is_shown_on_one_line() {
        assert_eq!(to_single_line_search_display("a\nb"), "a↵b");
        assert_eq!(to_single_line_search_display("a\r\nb\rc"), "a↵b↵c");
        assert_eq!(to_single_line_search_display("single line"), "single line");
    }

    #[test]
    fn display_markers_decode_back_to_literal_newlines() {
        assert_eq!(search_needle_from_display("a↵b"), "a\nb");
        assert_eq!(
            search_needle_from_display(&to_single_line_search_display("😀\n你好")),
            "😀\n你好"
        );
    }
}

#[cfg(test)]
mod tab_strip_tests {
    use super::{tab_scroll_target, tab_wheel_target, unlocked_tab_index};

    #[test]
    fn zero_viewport_is_ignored_before_the_first_layout() {
        assert_eq!(tab_scroll_target(0, 154.0, 156.0, 0.0, 0.0), None);
        assert_eq!(tab_scroll_target(0, 154.0, 156.0, 1.0, -153.0), None);
    }

    #[test]
    fn locked_tabs_have_no_scroll_index() {
        assert_eq!(unlocked_tab_index(0, 2), None);
        assert_eq!(unlocked_tab_index(2, 2), Some(0));
        assert_eq!(unlocked_tab_index(5, 2), Some(3));
    }

    #[test]
    fn first_tab_resets_a_stale_initial_scroll() {
        assert_eq!(tab_scroll_target(0, 154.0, 156.0, 800.0, -153.0), Some(0.0));
    }

    #[test]
    fn active_tab_is_scrolled_into_view() {
        let scroll = tab_scroll_target(7, 154.0, 156.0, 600.0, 0.0).unwrap();
        let left = 7.0 * 156.0;
        assert!(scroll < 0.0);
        assert!(left + 154.0 <= -scroll + 600.0 + 0.01);
        assert!(left >= -scroll - 0.01);
    }

    #[test]
    fn wheel_ignores_a_tab_strip_that_fits() {
        assert_eq!(tab_wheel_target(-60.0, 0.0, 800.0, 400.0), None);
        assert_eq!(tab_wheel_target(-60.0, 0.0, 0.0, 400.0), None);
        assert_eq!(tab_wheel_target(0.0, 0.0, 600.0, 1000.0), None);
    }

    #[test]
    fn wheel_scrolls_the_overflowing_tab_strip_horizontally() {
        assert_eq!(tab_wheel_target(-60.0, 0.0, 600.0, 1000.0), Some(-60.0));
        assert_eq!(tab_wheel_target(60.0, -60.0, 600.0, 1000.0), Some(0.0));
    }

    #[test]
    fn wheel_clamps_to_the_tab_strip_bounds() {
        assert_eq!(
            tab_wheel_target(-100.0, -350.0, 600.0, 1000.0),
            Some(-400.0)
        );
        assert_eq!(tab_wheel_target(-60.0, -400.0, 600.0, 1000.0), None);
        assert_eq!(tab_wheel_target(100.0, -20.0, 600.0, 1000.0), Some(0.0));
    }
}

#[cfg(test)]
mod folder_async_tests {
    use super::*;
    use chainnote::app::folder_tree::scan_directory_entries;
    use chainnote::app::settings::{FolderDisplayMode, WorkspaceSettings};

    fn tree_mode_settings() -> Settings {
        Settings {
            workspace: WorkspaceSettings {
                folder_display: FolderDisplayMode::Tree,
                ..WorkspaceSettings::default()
            },
            ..Settings::default()
        }
    }

    #[test]
    fn reveal_scan_result_expands_ancestor_and_completes_waiters() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let chapter = root.join("chapter");
        let note = chapter.join("note.md");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(&note, "# Note\n").unwrap();
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&note).unwrap();
        let shared = Shared::new(manager, tree_mode_settings(), tree, None);
        shared
            .folder_reveal_waiters
            .borrow_mut()
            .insert(chapter.clone(), vec![note.clone()]);
        let scan = scan_directory_entries(&chapter, false, false).unwrap();
        let result = FolderScanResult {
            generation: shared.folder_scan_generation.get(),
            path: chapter,
            purpose: FolderScanPurpose::Reveal,
            expected_revision: shared.folder.borrow().expansion_revision(),
            outcome: FolderScanOutcome::Single(Ok(scan)),
        };
        let ui = AppWindow::new().unwrap();
        apply_folder_scan_result(&ui, &shared, result);

        let rows = shared.folder.borrow().rows();
        assert!(
            rows.iter()
                .find(|row| row.name == "chapter")
                .unwrap()
                .expanded,
            "reveal scan result must expand the scanned ancestor"
        );
        assert!(rows.iter().any(|row| row.name == "note.md"));
        assert!(shared.folder_reveal_waiters.borrow().is_empty());
    }

    #[test]
    fn localized_refresh_updates_changed_parent_and_keeps_other_expansion() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        std::fs::create_dir_all(root.join("alpha")).unwrap();
        std::fs::create_dir_all(root.join("beta")).unwrap();
        std::fs::write(root.join("alpha/one.md"), "# One\n").unwrap();
        std::fs::write(root.join("beta/two.md"), "# Two\n").unwrap();
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        tree.toggle(0).unwrap();
        let rows = tree.rows();
        let beta_index = rows.iter().position(|row| row.name == "beta").unwrap();
        tree.toggle(beta_index).unwrap();
        let shared = Shared::new(TabManager::new(), tree_mode_settings(), tree, None);
        let ui = AppWindow::new().unwrap();
        refresh_folder(&ui, &shared);
        assert_eq!(shared.folder_model.row_count(), 4);

        std::fs::write(root.join("alpha/three.md"), "# Three\n").unwrap();
        refresh_workspace_paths(&ui, &shared, &[root.join("alpha")]);
        let names: Vec<String> = (0..shared.folder_model.row_count())
            .filter_map(|index| shared.folder_model.row_data(index))
            .map(|row| row.name.to_string())
            .collect();
        assert_eq!(names, ["alpha", "one", "three", "beta", "two"]);
        assert!(shared.folder.borrow_mut().take_warnings().is_empty());
    }
}

#[cfg(test)]
mod children_panel_tests {
    use super::*;
    use chainnote::app::folder_tree::root_note_path;
    use chainnote::app::settings::{FolderDisplayMode, WorkspaceSettings};

    fn shared(manager: TabManager, folder: FolderTree) -> Shared {
        let settings = Settings {
            workspace: WorkspaceSettings {
                folder_display: FolderDisplayMode::Document,
                ..WorkspaceSettings::default()
            },
            ..Settings::default()
        };
        Shared::new(manager, settings, folder, None)
    }

    fn open_tree(root: &Path) -> FolderTree {
        let mut tree = FolderTree::default();
        tree.open(root).unwrap();
        tree.set_document_mode(true);
        tree
    }

    #[test]
    fn normal_file_keeps_the_panel_available() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("ordinary.md");
        std::fs::write(&file, "body").unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&file).unwrap();
        let shared = shared(manager, open_tree(directory.path()));
        assert!(children_panel_can_create(&shared));
        let folder = children_panel_context(&shared).expect("panel context");
        assert!(folder.is_none(), "ordinary files have no child folder");
    }

    #[test]
    fn attachment_cannot_create_child_nodes() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("photo.png");
        std::fs::write(&file, b"png").unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&file).unwrap();
        let shared = shared(manager, open_tree(directory.path()));
        assert!(!children_panel_can_create(&shared));
    }

    #[test]
    fn empty_folder_still_has_a_panel_context() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        std::fs::create_dir(&folder).unwrap();
        let mut manager = TabManager::new();
        manager
            .open_node_in_new_tab(&folder_note_path(&folder).unwrap(), true)
            .unwrap();
        let shared = shared(manager, open_tree(directory.path()));
        let context_folder = children_panel_context(&shared).expect("panel context");
        assert_eq!(context_folder.as_deref(), Some(folder.as_path()));
        assert!(
            shared
                .folder
                .borrow_mut()
                .children_of(&folder)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn root_node_uses_the_hidden_dot_note_and_has_a_panel_context() {
        let directory = tempfile::tempdir().unwrap();
        let mut manager = TabManager::new();
        let root_note = root_note_path(directory.path()).unwrap();
        manager.open_node_in_new_tab(&root_note, true).unwrap();
        let shared = shared(manager, open_tree(directory.path()));
        let folder = children_panel_context(&shared).expect("panel context");
        assert_eq!(folder.as_deref(), Some(directory.path()));
        assert!(!root_note.exists());
    }

    #[test]
    fn invalidation_drops_cached_previews_and_pending_scans() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("note.md");
        std::fs::write(&file, "# Note\n").unwrap();
        let shared = shared(TabManager::new(), open_tree(directory.path()));
        shared
            .preview_cache
            .borrow_mut()
            .insert(file.clone(), Some("cached".to_owned()));
        shared.preview_pending.borrow_mut().insert(file.clone());
        let preview_generation = shared.preview_generation.get();
        invalidate_preview_cache(&shared);
        assert!(shared.preview_cache.borrow().is_empty());
        assert!(shared.preview_pending.borrow().is_empty());
        assert_eq!(
            shared.preview_generation.get(),
            preview_generation.wrapping_add(1)
        );

        shared
            .folder_scan_pending
            .borrow_mut()
            .insert((file, FolderScanPurpose::ChildrenPanel));
        let scan_generation = shared.folder_scan_generation.get();
        invalidate_folder_scans(&shared);
        assert!(shared.folder_scan_pending.borrow().is_empty());
        assert_eq!(
            shared.folder_scan_generation.get(),
            scan_generation.wrapping_add(1)
        );
    }

    #[test]
    fn children_panel_refresh_reuses_scanned_folder_without_borrow_conflict() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let folder = root.join("notes");
        std::fs::create_dir_all(&folder).unwrap();
        let note = folder.join(".notes.md");
        std::fs::write(&note, "# Notes\n").unwrap();
        std::fs::write(folder.join("child.md"), "# Child\n").unwrap();

        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        tree.set_document_mode(true);
        assert_eq!(tree.children_of(&folder).unwrap().len(), 1);
        let mut manager = TabManager::new();
        manager.open_node_in_new_tab(&note, true).unwrap();
        let shared = shared(manager, tree);
        shared.children_panel_enabled.set(true);
        let ui = AppWindow::new().unwrap();
        ui.set_children_items(ModelRc::new(shared.children_model.clone()));

        refresh_children_panel(&ui, &shared);
        assert_eq!(shared.children_model.row_count(), 1);
    }

    #[test]
    fn untitled_document_has_no_panel_context() {
        let directory = tempfile::tempdir().unwrap();
        let shared = shared(TabManager::new(), open_tree(directory.path()));
        assert!(children_panel_context(&shared).is_none());
    }
}

#[cfg(test)]
mod folder_active_refresh_tests {
    use super::*;
    use chainnote::app::settings::{FolderDisplayMode, WorkspaceSettings};

    fn shared_with_settings(manager: TabManager, folder: FolderTree) -> Shared {
        let settings = Settings {
            workspace: WorkspaceSettings {
                folder_display: FolderDisplayMode::Tree,
                ..WorkspaceSettings::default()
            },
            ..Settings::default()
        };
        Shared::new(manager, settings, folder, None)
    }

    fn opened_root(directory: &tempfile::TempDir) -> PathBuf {
        paths::storage_path(&paths::absolute_path(directory.path()))
    }

    /// Root file active, nested file in a second tab, `sub/` collapsed.
    fn switching_setup() -> (tempfile::TempDir, PathBuf, Shared) {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        let root_file = root.join("root.md");
        let nested = root.join("sub");
        let nested_file = nested.join("note.md");
        std::fs::create_dir(&nested).unwrap();
        std::fs::write(&root_file, "root").unwrap();
        std::fs::write(&nested_file, "nested").unwrap();

        let mut manager = TabManager::new();
        manager.open_in_new_tab(&root_file).unwrap();
        manager.open_in_new_tab(&nested_file).unwrap();
        manager.activate(0);

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();

        let shared = shared_with_settings(manager, tree);
        let root_key = paths::path_key(&root_file);
        let flags = FolderRowFlags {
            active_path: Some(root_file.as_path()),
            active_key: Some(&root_key),
            context_path: None,
            cursor_path: None,
            document_mode: false,
        };
        let entries = build_folder_entries_range(&shared.folder.borrow(), 0, usize::MAX, &flags);
        shared.folder_model.set_vec(entries);
        *shared.folder_active_key.borrow_mut() = Some(root_key);
        (directory, nested, shared)
    }

    fn visible_rows(shared: &Shared) -> Vec<(String, i32, bool, bool)> {
        (0..shared.folder_model.row_count())
            .filter_map(|index| shared.folder_model.row_data(index))
            .map(|row| (row.name.to_string(), row.depth, row.is_dir, row.expanded))
            .collect()
    }

    #[test]
    fn switching_to_a_nested_tab_keeps_the_tree_collapsed() {
        let (_directory, nested, shared) = switching_setup();
        assert!(
            shared
                .folder
                .borrow()
                .rows()
                .iter()
                .all(|row| !row.expanded),
            "subdirectory starts collapsed"
        );
        let before = visible_rows(&shared);

        shared.tabs.borrow_mut().activate(1);
        assert_eq!(
            refresh_folder_active(&shared, false),
            None,
            "the hidden active row has no scroll target"
        );

        let rows = shared.folder.borrow().rows();
        let sub = rows.iter().find(|row| row.path == nested).expect("sub row");
        assert!(
            !sub.expanded,
            "switching tabs must preserve the collapsed subdirectory"
        );
        assert_eq!(
            before,
            visible_rows(&shared),
            "the visible tree rows must not change"
        );
        assert!(
            (0..shared.folder_model.row_count())
                .filter_map(|index| shared.folder_model.row_data(index))
                .all(|row| !row.active),
            "a hidden active file must not highlight a different row"
        );
    }

    #[test]
    fn tab_switch_setting_reveals_the_nested_file_when_enabled() {
        let (_directory, nested, shared) = switching_setup();
        shared
            .settings
            .borrow_mut()
            .workspace
            .reveal_active_on_tab_switch = true;

        shared.tabs.borrow_mut().activate(1);
        let active_row = refresh_folder_active(&shared, false).expect("visible active row");
        assert!(active_row > 0, "the active row must be a nested row");

        let rows = shared.folder.borrow().rows();
        let sub = rows.iter().find(|row| row.path == nested).expect("sub row");
        assert!(sub.expanded, "the enabled setting must reveal ancestors");
        assert!(
            (0..shared.folder_model.row_count())
                .filter_map(|index| shared.folder_model.row_data(index))
                .any(|row| row.active && row.name == "note"),
            "the nested row must be highlighted"
        );
    }

    #[test]
    fn manual_locate_reveals_the_tree_even_when_the_setting_is_off() {
        let (_directory, nested, shared) = switching_setup();
        assert!(
            !shared
                .settings
                .borrow()
                .workspace
                .reveal_active_on_tab_switch
        );
        shared.tabs.borrow_mut().activate(1);

        let active_row = prepare_folder_locate(&shared).expect("visible active row");
        assert!(active_row > 0, "the active row must be a nested row");
        let rows = shared.folder.borrow().rows();
        let sub = rows.iter().find(|row| row.path == nested).expect("sub row");
        assert!(sub.expanded, "manual locate must expand the ancestors");
        assert!(
            (0..shared.folder_model.row_count())
                .filter_map(|index| shared.folder_model.row_data(index))
                .any(|row| row.active && row.name == "note"),
            "the active node must be highlighted"
        );
    }

    #[test]
    fn collapse_action_walks_up_the_active_file_ancestors() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        let nested = root.join("alpha").join("beta");
        let note = nested.join("note.md");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(&note, "nested").unwrap();

        let mut manager = TabManager::new();
        manager.open_in_new_tab(&note).unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.reveal(&note);
        let shared = shared_with_settings(manager, tree);

        assert_eq!(prepare_folder_collapse(&shared), Ok(nested.clone()));
        assert_eq!(prepare_folder_collapse(&shared), Ok(root.join("alpha")));
        assert_eq!(
            prepare_folder_collapse(&shared),
            Err(FolderCollapseError::NothingExpanded)
        );
    }

    #[test]
    fn collapse_action_reports_untitled_and_outside_workspace_tabs() {
        let directory = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("outside.md");
        std::fs::write(&outside_file, "outside").unwrap();

        let mut manager = TabManager::new();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = shared_with_settings(manager, tree);
        assert_eq!(
            prepare_folder_collapse(&shared),
            Err(FolderCollapseError::Untitled)
        );

        manager = TabManager::new();
        manager.open_in_new_tab(&outside_file).unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = shared_with_settings(manager, tree);
        assert_eq!(
            prepare_folder_collapse(&shared),
            Err(FolderCollapseError::OutsideWorkspace)
        );
    }

    #[test]
    fn locate_reports_untitled_and_outside_workspace_tabs() {
        let directory = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("outside.md");
        std::fs::write(&outside_file, "outside").unwrap();

        let mut manager = TabManager::new();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = shared_with_settings(manager, tree);
        assert_eq!(
            prepare_folder_locate(&shared),
            Err(FolderLocateError::Untitled)
        );

        manager = TabManager::new();
        manager.open_in_new_tab(&outside_file).unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = shared_with_settings(manager, tree);
        assert_eq!(
            prepare_folder_locate(&shared),
            Err(FolderLocateError::OutsideWorkspace)
        );
    }

    #[test]
    fn locate_reports_a_hidden_folder_note_without_a_visible_row() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        let hidden = folder.join(".notes.md");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&hidden, "hidden").unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&hidden).unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = shared_with_settings(manager, tree);
        assert_eq!(
            prepare_folder_locate(&shared),
            Err(FolderLocateError::NoVisibleRow)
        );
    }
}

#[cfg(test)]
mod tab_rename_tests {
    use super::*;

    #[test]
    fn tab_rename_targets_the_file_itself() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("note.md");
        std::fs::write(&note, "note").unwrap();
        let mut manager = TabManager::new();
        let id = manager.open_in_new_tab(&note).unwrap();
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);

        assert_eq!(tab_rename_target(&shared, id), Some((note, false)));
    }

    #[test]
    fn folder_document_tab_renames_the_folder() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        let note = folder.join(".notes.md");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&note, "note").unwrap();
        let mut manager = TabManager::new();
        let id = manager.open_in_new_tab(&note).unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = Shared::new(manager, Settings::default(), tree, None);

        assert_eq!(tab_rename_target(&shared, id), Some((folder, true)));
    }

    #[test]
    fn untitled_and_workspace_root_tabs_are_not_renameable() {
        let directory = tempfile::tempdir().unwrap();
        let mut manager = TabManager::new();
        let untitled = manager.active_id();
        let root_note = folder_note_path(directory.path()).unwrap();
        let root = manager.open_node_in_new_tab(&root_note, true).unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let shared = Shared::new(manager, Settings::default(), tree, None);

        assert_eq!(tab_rename_target(&shared, untitled), None);
        assert_eq!(tab_rename_target(&shared, root), None);
    }
}

#[cfg(test)]
mod folder_demotion_tests {
    use super::*;

    #[test]
    fn demotion_helper_syncs_tabs_without_refcell_borrow_conflict() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let source = root.join("topic.md");
        std::fs::write(&source, "[other](other.md)\n").unwrap();
        std::fs::write(root.join("other.md"), "# Other\n").unwrap();
        let created = file_ops::create_child_note(&source, "child").unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&created.note).unwrap();
        let mut tree = FolderTree::default();
        tree.open(root).unwrap();
        let shared = Shared::new(manager, Settings::default(), tree, None);
        std::fs::remove_file(&created.child).unwrap();

        let demoted = sync_demoted_folder_after_child_delete(&shared, &created.folder)
            .unwrap()
            .expect("demoted");
        assert_eq!(demoted.restored, source);
        assert_eq!(
            shared.tabs.borrow().path(),
            Some(demoted.restored.as_path())
        );
        assert_eq!(
            shared.tabs.borrow().active().document().text(),
            "[other](other.md)\n"
        );
    }
}

#[cfg(test)]
mod folder_clipboard_tests {
    use super::*;

    #[test]
    fn folder_rows_paste_into_themselves_and_note_files_paste_as_children() {
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let folder = root.join("notes");
        let note = folder.join("note.md");
        let attachment = folder.join("photo.png");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&note, "# Note\n").unwrap();
        std::fs::write(&attachment, "png").unwrap();

        assert_eq!(
            folder_paste_target(&root, true),
            Some(FolderPasteTarget::Directory(root.clone()))
        );
        assert_eq!(
            folder_paste_target(&folder, true),
            Some(FolderPasteTarget::Directory(folder.clone()))
        );
        assert_eq!(
            folder_paste_target(&note, false),
            Some(FolderPasteTarget::NoteFile(note.clone()))
        );
        assert_eq!(
            folder_paste_target(&attachment, false),
            Some(FolderPasteTarget::Directory(folder))
        );
        assert_eq!(folder_paste_target(Path::new("photo.png"), false), None);
    }

    #[test]
    fn newer_system_file_lists_override_internal_clipboard_but_same_snapshot_keeps_cut() {
        let internal = Some(file_ops::FileClipboard {
            source: PathBuf::from("local.md"),
            action: file_ops::ClipboardAction::Cut,
        });
        let old_snapshot = [PathBuf::from("os-old.md")];

        let same = choose_file_paste_source(
            internal.clone(),
            Some(&old_snapshot),
            Some(old_snapshot.to_vec()),
        )
        .unwrap();
        assert!(
            matches!(same, FilePasteSource::Internal(entry) if entry.source == Path::new("local.md") && entry.action == file_ops::ClipboardAction::Cut)
        );

        let newer = vec![PathBuf::from("os-new.md")];
        assert_eq!(
            choose_file_paste_source(internal.clone(), Some(&old_snapshot), Some(newer.clone()),),
            Some(FilePasteSource::System(newer.clone()))
        );
        assert_eq!(
            choose_file_paste_source(internal.clone(), Some(&old_snapshot), None),
            internal.map(FilePasteSource::Internal)
        );
        assert_eq!(
            choose_file_paste_source(None, None, Some(newer.clone())),
            Some(FilePasteSource::System(newer))
        );
        assert_eq!(choose_file_paste_source(None, None, None), None);
    }

    #[test]
    fn internal_copy_publishes_system_files_but_cut_does_not() {
        let manager = TabManager::new();
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let source = PathBuf::from("note.md");
        let mut published = Vec::new();
        let error = capture_internal_file_clipboard_with(
            &shared,
            file_ops::FileClipboard {
                source: source.clone(),
                action: file_ops::ClipboardAction::Copy,
            },
            |paths| {
                published.extend_from_slice(paths);
                Ok(())
            },
            || Some(vec![source.clone()]),
        );
        assert!(error.is_none());
        assert_eq!(published, vec![source.clone()]);
        assert_eq!(
            *shared.os_file_clipboard_snapshot.borrow(),
            Some(vec![source.clone()])
        );
        assert_eq!(
            shared.file_clipboard.borrow().as_ref().unwrap().action,
            file_ops::ClipboardAction::Copy
        );

        let cut_source = PathBuf::from("cut.md");
        let error = capture_internal_file_clipboard_with(
            &shared,
            file_ops::FileClipboard {
                source: cut_source.clone(),
                action: file_ops::ClipboardAction::Cut,
            },
            |_| panic!("in-app Cut must not publish system clipboard files"),
            || None,
        );
        assert!(error.is_none());
        assert_eq!(
            shared.file_clipboard.borrow().as_ref().unwrap().action,
            file_ops::ClipboardAction::Cut
        );
        assert_eq!(*shared.os_file_clipboard_snapshot.borrow(), None);

        let failing_source = PathBuf::from("fail.md");
        let error = capture_internal_file_clipboard_with(
            &shared,
            file_ops::FileClipboard {
                source: failing_source.clone(),
                action: file_ops::ClipboardAction::Copy,
            },
            |_| Err(platform_clipboard::FileClipboardError::Write("busy".into())),
            || None,
        );
        assert!(error.unwrap().contains("busy"));
        assert_eq!(
            shared.file_clipboard.borrow().as_ref().unwrap().source,
            failing_source
        );
    }

    #[test]
    fn folder_shortcuts_map_chords_without_shift_or_alt() {
        assert_eq!(
            folder_shortcut_action("c", true, false, false),
            Some(FolderShortcutAction::Copy)
        );
        assert_eq!(
            folder_shortcut_action("X", true, false, false),
            Some(FolderShortcutAction::Cut)
        );
        assert_eq!(
            folder_shortcut_action("V", true, false, false),
            Some(FolderShortcutAction::Paste)
        );
        assert_eq!(folder_shortcut_action("c", false, false, false), None);
        assert_eq!(folder_shortcut_action("c", true, true, false), None);
        assert_eq!(folder_shortcut_action("c", true, false, true), None);
        assert_eq!(folder_shortcut_action("z", true, false, false), None);
        assert_eq!(
            folder_shortcut_action("\u{7f}", false, false, false),
            Some(FolderShortcutAction::Delete)
        );
        assert_eq!(folder_shortcut_action("\u{7f}", true, false, false), None);
        assert_eq!(folder_shortcut_action("\u{7f}", false, true, false), None);
        assert_eq!(folder_shortcut_action("\u{7f}", false, false, true), None);
        assert_eq!(folder_shortcut_action("\u{8}", false, false, false), None);
    }

    #[test]
    fn modifier_key_events_are_not_treated_as_editor_input() {
        for modifier in [
            "\u{10}", "\u{11}", "\u{12}", "\u{13}", "\u{14}", "\u{15}", "\u{16}", "\u{17}",
            "\u{18}",
        ] {
            assert!(is_modifier_key(modifier), "{modifier:?}");
        }
        assert!(!is_modifier_key("v"));
        assert!(!is_modifier_key("\u{1b}"));
    }

    #[test]
    fn folder_selection_rebases_and_clears_within_paths() {
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            FolderTree::default(),
            None,
        );
        let source = root.join("drafts/note.md");
        set_folder_selection(
            &shared,
            FolderMenuTarget {
                path: source,
                is_dir: false,
                is_root: false,
            },
        );
        rebase_folder_selection(&shared, &root.join("drafts"), &root.join("archive"));
        assert_eq!(
            shared.folder_selection.borrow().as_ref().unwrap().path,
            root.join("archive/note.md")
        );
        clear_folder_selection_within(&shared, &root.join("drafts"));
        assert!(shared.folder_selection.borrow().is_some());
        clear_folder_selection_within(&shared, &root.join("archive"));
        assert!(shared.folder_selection.borrow().is_none());
    }

    #[test]
    fn blank_tree_area_selects_the_workspace_root_for_shortcut_paste() {
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);
        assert!(select_folder_root_target(&shared));
        let target = shared.folder_selection.borrow().clone().unwrap();
        assert_eq!(target.path, root);
        assert!(target.is_dir);
        assert!(target.is_root);
    }

    #[test]
    fn folder_tree_focus_scope_owns_keyboard_focus_until_editor_takes_it_back() {
        i_slint_backend_testing::init_no_event_loop();
        use slint::ModelRc;

        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        let shared = Shared::new(TabManager::new(), Settings::default(), tree, Some(root));
        let ui = AppWindow::new().unwrap();
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        let ime_timer = Rc::new(Timer::default());
        install_callbacks(&ui, &shared, &ime_timer);
        refresh_folder(&ui, &shared);
        load_active_tab(&ui, &shared);
        ui.set_folder_sidebar_visible(true);
        ui.show().unwrap();

        assert!(ui.get_folder_visible());
        assert!(ui.get_hidden_focused());
        ui.invoke_focus_folder_tree();
        assert!(ui.get_folder_tree_focused());
        assert!(!ui.get_hidden_focused());
        ui.invoke_focus_editor();
        assert!(!ui.get_folder_tree_focused());
        assert!(ui.get_hidden_focused());

        assert!(select_folder_root_target(&shared));
        ui.invoke_focus_folder_tree();
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: "\u{7f}".into(),
        });
        assert!(ui.get_folder_tree_focused());
        assert!(shared.folder_selection.borrow().is_some());

        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
        assert!(!ui.get_folder_tree_focused());
        assert!(ui.get_hidden_focused());
        assert!(shared.folder_selection.borrow().is_none());
        assert_eq!(shared.tabs.borrow().document().text(), "a");
    }

    #[test]
    fn moving_the_sole_child_out_restores_the_parent_file_node() {
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let source = root.join("topic.md");
        let other = root.join("other.md");
        std::fs::write(&source, "[other](other.md)\n").unwrap();
        std::fs::write(&other, "# Other\n").unwrap();
        let created = file_ops::create_child_note(&source, "child").unwrap();
        let destination = root.join("dest");
        std::fs::create_dir(&destination).unwrap();

        let mut manager = TabManager::new();
        manager.open_in_new_tab(&created.note).unwrap();
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        tree.set_document_mode(true);
        tree.refresh().unwrap();
        let shared = Shared::new(manager, Settings::default(), tree, None);
        set_folder_selection(
            &shared,
            FolderMenuTarget {
                path: created.folder.clone(),
                is_dir: true,
                is_root: false,
            },
        );

        let moved = file_ops::move_entry(&created.child, &destination).unwrap();
        assert_eq!(moved, destination.join("child.md"));
        let mut warning = None;
        let demoted = demote_source_parent_after_move(&shared, &created.child, &mut warning)
            .expect("parent folder demoted");
        assert!(warning.is_none());
        assert_eq!(demoted.restored, source);
        assert!(!created.folder.exists());
        assert_eq!(
            std::fs::read_to_string(&source).unwrap(),
            "[other](other.md)\n"
        );
        assert_eq!(shared.tabs.borrow().path(), Some(source.as_path()));
        let target = shared.folder_selection.borrow().clone().unwrap();
        assert_eq!(target.path, source);
        assert!(!target.is_dir);
        assert!(!target.is_root);
        shared.folder.borrow_mut().refresh().unwrap();
        let row = shared
            .folder
            .borrow()
            .rows()
            .into_iter()
            .find(|row| row.name == "topic.md")
            .expect("restored file row");
        assert!(!row.is_dir);
    }

    #[test]
    fn moving_one_child_keeps_a_parent_that_still_has_children() {
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let source = root.join("topic.md");
        std::fs::write(&source, "# Topic\n").unwrap();
        let created = file_ops::create_child_note(&source, "child").unwrap();
        let second = file_ops::create_file(&created.folder, "second").unwrap();
        let destination = root.join("dest");
        std::fs::create_dir(&destination).unwrap();
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);

        file_ops::move_entry(&created.child, &destination).unwrap();
        let mut warning = None;
        assert!(demote_source_parent_after_move(&shared, &created.child, &mut warning).is_none());
        assert!(warning.is_none());
        assert!(created.folder.is_dir());
        assert!(created.note.is_file());
        assert!(second.is_file());
        assert!(!source.exists());
    }
}

#[cfg(test)]
mod folder_click_scroll_tests {
    use super::*;

    #[test]
    fn clicking_active_folder_row_and_link_text_keeps_editor_viewport() {
        i_slint_backend_testing::init_integration_test_with_mock_time();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        let note = root.join("note.md");
        std::fs::write(&note, "line\n".repeat(200)).unwrap();
        let rich = root.join("rich.md");
        let mut source = String::new();
        for index in 0..130 {
            if index % 5 == 0 {
                source.push_str(&format!("## Heading {index}\n"));
            } else if index == 11 {
                source.push_str("[first long link](https://example.com/one/two/three/four/five/six/seven/eight/nine/ten/eleven/twelve/thirteen/fourteen/fifteen/sixteen/seventeen/eighteen/nineteen/twenty/twentyone/twentytwo/twentythree/twentyfour/twentyfive/twentysix/twentyseven/twentyeight/twentynine/thirty/one/two/three/four/five/six/seven/eight/nine/ten/eleven/twelve/thirteen/fourteen/fifteen/sixteen/seventeen/eighteen/nineteen/twenty/twentyone/twentytwo/twentythree/twentyfour/twentyfive/twentysix/twentyseven/twentyeight/twentynine/thirty)\n");
            } else if index == 52 {
                source.push_str("see [second long link](https://example.com/some/very/long/url/that/wraps-around/on/a/narrow/viewport/and/more/very/long/path/segments/to/force/multiple/wrapped/lines/for/test)\n");
            } else {
                source.push_str(&format!("plain line {index}\n"));
            }
        }
        std::fs::write(&rich, &source).unwrap();
        let meta = root.join("meta.md");
        let mut meta_source = String::from("---\ntitle: demo\ntags:\n  - a\n  - b\n---\n");
        for index in 0..80 {
            meta_source.push_str(&format!("body line {index}\n"));
        }
        std::fs::write(&meta, &meta_source).unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&note).unwrap();
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        tree.reveal(&note);
        let shared = Shared::new(manager, Settings::default(), tree, Some(root.clone()));
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(LogicalSize::new(700.0, 800.0));
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
        ui.set_children_items(ModelRc::new(shared.children_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
        let ime_timer = Rc::new(Timer::default());
        install_callbacks(&ui, &shared, &ime_timer);
        refresh_folder(&ui, &shared);
        load_active_tab(&ui, &shared);
        ui.show().unwrap();
        assert!(
            ui.get_editor_content_height() > ui.get_editor_visible_height(),
            "the test document must be scrollable"
        );
        ui.set_wysiwyg_scroll_y(-500.0);
        let row = (0..shared.folder_model.row_count())
            .find(|index| shared.folder_model.row_data(*index).unwrap().active)
            .expect("active row");
        activate_folder_row(&ui, &shared, row as i32);
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            -500.0,
            "clicking the active file must keep the editor viewport"
        );
        assert_eq!(shared.tabs.borrow().active_view().wysiwyg_scroll, -500.0);

        // Clicking a link reflows that active row and collapses the previously
        // active link above the viewport. The row model must adjust in place
        // instead of resetting and restoring an average-height scroll target.
        shared.tabs.borrow_mut().open_in_new_tab(&rich).unwrap();
        let first_link = source.find("first long").unwrap();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(first_link, first_link);
        load_active_tab(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        let viewport_anchor = |ui: &AppWindow, shared: &Shared| -> (usize, f32) {
            let state = shared.wysiwyg.borrow();
            let layout = state.layout.as_ref().unwrap();
            let rows_at = ui.get_editor_estimate_rows().max(1) as f32;
            let average = (ui.get_editor_content_height() / rows_at).max(1.0);
            let scroll = -ui.get_wysiwyg_scroll_y();
            let derived = (scroll / average).floor().max(0.0) as usize;
            let reported = ui.get_editor_first_row();
            let (visual, within) =
                if reported >= 0 && (reported as f32 - derived as f32).abs() <= 2.0 {
                    (reported as usize, ui.get_editor_first_offset().max(0.0))
                } else {
                    (derived, (scroll - average * derived as f32).max(0.0))
                };
            let (source_row, line) = layout.row_for_visual(visual).unwrap();
            let info = layout.row(source_row);
            (info.source_start() + info.visual_line(line).start, within)
        };
        ui.set_wysiwyg_scroll_y(-1200.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        let before = viewport_anchor(&ui, &shared);
        let target = source.find("second long").unwrap();
        let (target_visual, x) = {
            let state = shared.wysiwyg.borrow();
            let layout = state.layout.as_ref().unwrap();
            let row = layout.row_for_offset(target);
            let info = layout.row(row);
            let local = target - info.source_start();
            (info.visual_start(), info.x_at_local_visible(local + 2, &[]))
        };
        wysiwyg::handle_row_pointer(&ui, &shared, target_visual as i32, x, 0.0, false, false);
        wysiwyg::handle_row_release(&ui, &shared);
        let cursor = shared.tabs.borrow().cursor();
        assert!(
            cursor >= target && cursor <= target + "second long".len(),
            "the click must place the caret inside the target link"
        );
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let after = viewport_anchor(&ui, &shared);
        assert_eq!(
            after.0, before.0,
            "clicking a link must keep the viewport top source line"
        );
        assert!(
            (after.1 - before.1).abs() < 0.5,
            "clicking a link must not shift the viewport within-row offset: {before:?} -> {after:?}"
        );

        // Right-clicking a visible row near the bottom of the viewport moves
        // the caret for the context menu. It must not run the caret-reveal
        // scroll (which uses the average-height coordinate space).
        ui.set_wysiwyg_scroll_y(-1200.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        let before_context = viewport_anchor(&ui, &shared);
        let context_visual = {
            let state = shared.wysiwyg.borrow();
            let layout = state.layout.as_ref().unwrap();
            let rows_at = ui.get_editor_estimate_rows().max(1) as f32;
            let average = (ui.get_editor_content_height() / rows_at).max(1.0);
            let top = (-ui.get_wysiwyg_scroll_y() / average).floor() as usize;
            let visible_rows = (ui.get_editor_visible_height() / average).floor() as usize;
            (top + visible_rows.saturating_sub(1)).min(layout.visual_line_count() - 1)
        };
        wysiwyg::handle_row_context_menu(&ui, &shared, context_visual as i32, 30.0, 100.0, 300.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let after_context = viewport_anchor(&ui, &shared);
        assert_eq!(
            after_context.0, before_context.0,
            "right-clicking a visible row must keep the viewport top source line"
        );
        assert!(
            (after_context.1 - before_context.1).abs() < 0.5,
            "right-clicking a visible row must not scroll the caret into view"
        );
        assert!(ui.get_context_menu_visible());
        wysiwyg::copy_link_from_menu(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let after_menu_copy = viewport_anchor(&ui, &shared);
        assert_eq!(
            after_menu_copy.0, before_context.0,
            "context-menu copy must keep the viewport top source line"
        );
        assert!(
            (after_menu_copy.1 - before_context.1).abs() < 0.5,
            "context-menu copy must not scroll the caret into view"
        );
        wysiwyg::dismiss_context_menu(&ui, &shared);

        // Clicking the front-matter header while the caret is far below the
        // viewport toggles the card without scrolling to that caret.
        shared.tabs.borrow_mut().open_in_new_tab(&meta).unwrap();
        let meta_cursor = meta_source.find("body line 60").unwrap();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(meta_cursor, meta_cursor);
        load_active_tab(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        assert_eq!(ui.get_wysiwyg_scroll_y(), 0.0);
        wysiwyg::handle_row_pointer(&ui, &shared, 0, 20.0, 0.0, false, false);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            0.0,
            "clicking the front-matter header must not jump to an off-screen caret"
        );
        assert!(
            !shared
                .wysiwyg
                .borrow()
                .layout
                .as_ref()
                .unwrap()
                .metadata()
                .unwrap()
                .collapsed,
            "the header click must expand the front-matter card"
        );

        // Clicking a tall diagram card partially scrolled above the viewport
        // must keep the viewport document position. Resetting the lazy row
        // model here would clear the visible instances while Slint keeps its
        // cached average height, triggering a random seek and scroll jump.
        let diagram_note = root.join("diagram.md");
        let mut diagram = String::from("flowchart TD\n");
        for index in 0..40 {
            diagram.push_str(&format!("    N{index}[节点 {index}]\n"));
            if index > 0 {
                diagram.push_str(&format!("    N{} --> N{index}\n", index - 1));
            }
        }
        diagram.push_str("    N0 --> N39\n");
        let diagram_source = format!(
            "intro\n```mermaid\n{}```\n{}",
            diagram,
            "below\n".repeat(200)
        );
        std::fs::write(&diagram_note, &diagram_source).unwrap();
        shared
            .tabs
            .borrow_mut()
            .open_in_new_tab(&diagram_note)
            .unwrap();
        load_active_tab(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        let card_row = {
            let state = shared.wysiwyg.borrow();
            let layout = state.layout.as_ref().unwrap();
            (0..layout.row_count())
                .find(|&row| layout.diagram_display(row).is_some())
                .expect("rendered diagram card")
        };
        let card_visual = shared
            .wysiwyg
            .borrow()
            .layout
            .as_ref()
            .unwrap()
            .visual_for_row(card_row);
        ui.set_wysiwyg_scroll_y(-1100.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        let viewport_visual_top = |ui: &AppWindow, shared: &Shared| -> (usize, f32, f32) {
            let state = shared.wysiwyg.borrow();
            let layout = state.layout.as_ref().unwrap();
            let visual = ui.get_editor_first_row().max(0) as usize;
            let offset = ui.get_editor_first_offset();
            let (row, _line) = layout.row_for_visual(visual).expect("visible row");
            let top = layout.row(row).top();
            (row, offset, top + offset)
        };
        let (before_row, before_offset, before_y) = viewport_visual_top(&ui, &shared);
        assert_eq!(before_row, card_row, "viewport top must be inside the card");
        assert!(
            before_offset > 0.0,
            "card row must be partially above the viewport"
        );
        let resets_before = shared.wysiwyg.borrow().rows_model.reset_count();
        wysiwyg::handle_row_pointer(&ui, &shared, card_visual as i32, 20.0, 0.0, false, false);
        wysiwyg::handle_row_release(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        assert!(
            shared
                .wysiwyg
                .borrow()
                .layout
                .as_ref()
                .unwrap()
                .diagram_display(card_row)
                .is_none(),
            "clicking the card must expand its source rows"
        );
        assert_eq!(
            shared.wysiwyg.borrow().rows_model.reset_count(),
            resets_before,
            "toggling a diagram card must update rows incrementally, not reset the ListView model"
        );
        let (_, _, after_y) = viewport_visual_top(&ui, &shared);
        assert!(
            (after_y - before_y).abs() <= 1.0,
            "clicking a partially visible diagram card must keep the viewport document position: {before_y} -> {after_y}"
        );
    }
}

#[cfg(test)]
mod tab_behavior_tests {
    use super::*;

    fn setup(text: &str, cursor: usize) -> (AppWindow, Shared) {
        i_slint_backend_testing::init_no_event_loop();
        let mut manager = TabManager::new();
        {
            let controller = manager.active_mut();
            assert!(controller.on_full_text_edited_with_cursor(text.to_owned(), cursor, cursor));
            controller.update_cursor(cursor, cursor);
        }
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let ui = AppWindow::new().unwrap();
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        wysiwyg::rebuild(&ui, &shared);
        (ui, shared)
    }

    fn press_tab(ui: &AppWindow, shared: &Shared, shift: bool) -> bool {
        wysiwyg::handle_key(ui, shared, "\t", false, shift, false)
    }

    #[test]
    fn selecting_multiple_paragraphs_reveals_markdown_markers_without_editing() {
        let source = "first\n\n# 标题\n\n**粗体** 结尾\n";
        let (ui, shared) = setup(source, 0);
        let before = shared.tabs.borrow().document().text().to_owned();
        let heading = source.find("标题").unwrap();
        let bold_text = source.find("粗体").unwrap();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(bold_text + "粗体".len(), heading);
        wysiwyg::update_selection(&shared);
        wysiwyg::sync_caret(&ui, &shared);

        let rows = shared.wysiwyg.borrow().rows_model.clone();
        let visible = |index: usize| -> String {
            rows.row_data(index)
                .expect("row")
                .spans
                .iter()
                .map(|span| span.text.to_string())
                .collect()
        };
        assert_eq!(visible(2), "# 标题");
        assert_eq!(visible(4), "**粗体** 结尾");
        assert_eq!(shared.tabs.borrow().document().text(), before);

        shared.tabs.borrow_mut().active_mut().update_cursor(0, 0);
        wysiwyg::update_selection(&shared);
        wysiwyg::sync_caret(&ui, &shared);
        assert_eq!(visible(2), "标题");
        assert_eq!(visible(4), "粗体 结尾");
    }

    #[test]
    fn tab_at_a_normal_line_start_after_a_blank_line_creates_indented_code() {
        let (ui, shared) = setup("first\n\nsecond\n", "first\n\n".len());
        assert!(press_tab(&ui, &shared, false));
        assert_eq!(
            shared.tabs.borrow().active().document().text(),
            "first\n\n    second\n"
        );
        assert!(ui.get_status_hint().is_empty());
        let row = shared.wysiwyg.borrow().rows_model.row_data(2).unwrap();
        assert_eq!(row.kind.as_str(), "code");
        assert_eq!(row.indent_guides.row_count(), 0);
        assert!(press_tab(&ui, &shared, true));
        assert_eq!(
            shared.tabs.borrow().active().document().text(),
            "first\n\nsecond\n"
        );
    }

    #[test]
    fn tab_on_a_whitespace_only_line_keeps_a_visible_indent_guide() {
        let (ui, shared) = setup("first\n\nsecond\n", "first\n".len());
        assert!(press_tab(&ui, &shared, false));
        assert_eq!(
            shared.tabs.borrow().active().document().text(),
            "first\n    \nsecond\n"
        );
        let row = shared.wysiwyg.borrow().rows_model.row_data(1).unwrap();
        assert_eq!(row.indent_guides.row_count(), 1);
    }

    #[test]
    fn tab_in_a_read_only_view_is_reported_without_changing_text() {
        let (ui, shared) = setup("plain\n", 0);
        assert!(shared.tabs.borrow_mut().active_mut().set_read_only(true));
        wysiwyg::rebuild(&ui, &shared);
        assert!(press_tab(&ui, &shared, false));
        assert_eq!(shared.tabs.borrow().active().document().text(), "plain\n");
        assert!(!ui.get_status_hint().is_empty());
    }

    #[test]
    fn tab_before_a_structural_marker_warns_about_block_change() {
        let (ui, shared) = setup("- item\n", 0);
        assert!(press_tab(&ui, &shared, false));
        assert_eq!(
            shared.tabs.borrow().active().document().text(),
            "    - item\n"
        );
        assert!(!ui.get_status_hint().is_empty());
    }

    #[test]
    fn tab_at_the_last_table_cell_reports_the_boundary_without_editing() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let cursor = source.find('2').unwrap();
        let (ui, shared) = setup(source, cursor);
        assert!(press_tab(&ui, &shared, false));
        assert_eq!(shared.tabs.borrow().active().document().text(), source);
        assert!(!ui.get_status_hint().is_empty());
    }

    #[test]
    fn tab_accepts_inline_completion_as_one_action() {
        let source = "# Heading\n\n[x](#";
        let (ui, shared) = setup(source, source.len());
        wysiwyg::refresh_inline_link_completion(&ui, &shared);
        assert!(shared.inline_link_model.row_count() > 0);
        assert!(press_tab(&ui, &shared, false));
        assert_eq!(
            shared.tabs.borrow().active().document().text(),
            "# Heading\n\n[x](#heading"
        );
        assert_eq!(shared.inline_link_model.row_count(), 0);
    }

    #[test]
    fn outdent_without_indentation_reports_a_hint_without_a_transaction() {
        let (ui, shared) = setup("plain\n", 0);
        let undo = shared.tabs.borrow().active().can_undo();
        assert!(press_tab(&ui, &shared, true));
        assert_eq!(shared.tabs.borrow().active().document().text(), "plain\n");
        assert_eq!(shared.tabs.borrow().active().can_undo(), undo);
        assert!(!ui.get_status_hint().is_empty());
    }
}

#[cfg(test)]
mod image_insert_path_tests {
    use super::*;
    use slint::ModelRc;

    fn setup_ui(shared: &Shared) -> AppWindow {
        let ui = AppWindow::new().expect("app window");
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
        ui.set_children_items(ModelRc::new(shared.children_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
        ui
    }

    #[test]
    fn unsaved_document_saves_as_before_image_insert_continues() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("saved.md");
        let mut manager = TabManager::new();
        assert!(
            manager
                .active_mut()
                .on_full_text_edited_with_cursor("hello\n".to_owned(), 6, 6)
        );
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let ui = setup_ui(&shared);

        let saved =
            ensure_image_document_path_with_picker(&ui, &shared, |_, _| Some(target.clone()));

        assert_eq!(saved.as_deref(), Some(target.as_path()));
        assert_eq!(shared.tabs.borrow().path(), Some(target.as_path()));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello\n");
        assert!(!shared.tabs.borrow().active().is_dirty());
    }

    #[test]
    fn cancelled_save_as_aborts_image_insert_without_changes() {
        i_slint_backend_testing::init_no_event_loop();
        let mut manager = TabManager::new();
        assert!(
            manager
                .active_mut()
                .on_full_text_edited_with_cursor("draft\n".to_owned(), 6, 6)
        );
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        let ui = setup_ui(&shared);

        let saved = ensure_image_document_path_with_picker(&ui, &shared, |_, _| None);

        assert!(saved.is_none());
        assert!(shared.tabs.borrow().path().is_none());
        assert_eq!(shared.tabs.borrow().active().document().text(), "draft\n");
    }
}

#[cfg(test)]
mod folder_navigation_tests {
    use super::*;

    fn press(ui: &AppWindow, text: &str) {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    }

    fn build_ui(shared: &Shared) -> (AppWindow, Rc<Timer>) {
        let ui = AppWindow::new().unwrap();
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
        ui.set_children_items(ModelRc::new(shared.children_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
        let ime_timer = Rc::new(Timer::default());
        install_callbacks(&ui, shared, &ime_timer);
        refresh_folder(&ui, shared);
        load_active_tab(&ui, shared);
        ui.set_folder_sidebar_visible(true);
        ui.show().unwrap();
        ui.invoke_focus_folder_tree();
        (ui, ime_timer)
    }

    fn sample_workspace() -> (tempfile::TempDir, PathBuf, Shared, AppWindow, Rc<Timer>) {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        std::fs::create_dir(root.join("alpha")).unwrap();
        std::fs::write(root.join("alpha/one.md"), "# One\n").unwrap();
        std::fs::write(root.join("beta.md"), "# Beta\n").unwrap();
        std::fs::write(root.join("zeta.md"), "# Zeta\n").unwrap();
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        // Scan alpha once and collapse it so keyboard expansion can run
        // synchronously without scheduling the background worker.
        let alpha = tree
            .rows()
            .iter()
            .position(|row| row.name == "alpha")
            .unwrap();
        tree.toggle(alpha).unwrap();
        let alpha = tree
            .rows()
            .iter()
            .position(|row| row.name == "alpha")
            .unwrap();
        tree.toggle(alpha).unwrap();
        assert_eq!(tree.row_count(), 3);
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            tree,
            Some(root.clone()),
        );
        let (ui, timer) = build_ui(&shared);
        (directory, root, shared, ui, timer)
    }

    fn cursor_path(shared: &Shared) -> Option<PathBuf> {
        let selection = shared.folder_selection.borrow();
        selection
            .as_ref()
            .filter(|target| !target.is_root)
            .map(|target| target.path.clone())
    }

    fn cursor_rows(shared: &Shared) -> Vec<usize> {
        (0..shared.folder_model.row_count())
            .filter(|index| {
                shared
                    .folder_model
                    .row_data(*index)
                    .is_some_and(|entry| entry.cursor)
            })
            .collect()
    }

    fn row_names(shared: &Shared) -> Vec<String> {
        (0..shared.folder_model.row_count())
            .filter_map(|index| shared.folder_model.row_data(index))
            .map(|entry| entry.name.to_string())
            .collect()
    }

    #[test]
    fn folder_navigation_maps_plain_keys_only() {
        assert_eq!(
            folder_navigation_action("\u{F700}", false, false, false),
            Some(FolderNavigationAction::Up)
        );
        assert_eq!(
            folder_navigation_action("\u{F701}", false, false, false),
            Some(FolderNavigationAction::Down)
        );
        assert_eq!(
            folder_navigation_action("\u{F702}", false, false, false),
            Some(FolderNavigationAction::Left)
        );
        assert_eq!(
            folder_navigation_action("\u{F703}", false, false, false),
            Some(FolderNavigationAction::Right)
        );
        assert_eq!(
            folder_navigation_action("\u{F729}", false, false, false),
            Some(FolderNavigationAction::Home)
        );
        assert_eq!(
            folder_navigation_action("\u{F72B}", false, false, false),
            Some(FolderNavigationAction::End)
        );
        assert_eq!(
            folder_navigation_action("\u{000a}", false, false, false),
            Some(FolderNavigationAction::Activate)
        );
        assert_eq!(
            folder_navigation_action(" ", false, false, false),
            Some(FolderNavigationAction::Toggle)
        );
        assert_eq!(
            folder_navigation_action("\u{001b}", false, false, false),
            Some(FolderNavigationAction::Leave)
        );
        assert_eq!(
            folder_navigation_action("\u{F705}", false, false, false),
            Some(FolderNavigationAction::Rename)
        );
        assert_eq!(
            folder_navigation_action("\u{F735}", false, false, false),
            Some(FolderNavigationAction::OpenMenu)
        );
        assert_eq!(
            folder_navigation_action("\u{F70D}", false, true, false),
            Some(FolderNavigationAction::OpenMenu)
        );
        assert_eq!(
            folder_navigation_action("\u{F70D}", false, false, false),
            None
        );
        assert_eq!(
            folder_navigation_action("\u{F705}", false, true, false),
            None
        );
        assert_eq!(folder_navigation_action("a", false, false, false), None);
        assert_eq!(
            folder_navigation_action("\u{F701}", true, false, false),
            None
        );
        assert_eq!(
            folder_navigation_action("\u{F701}", false, true, false),
            None
        );
        assert_eq!(
            folder_navigation_action("\u{F701}", false, false, true),
            None
        );
        assert_eq!(
            folder_navigation_action("\u{7f}", false, false, false),
            None
        );
    }

    #[test]
    fn arrow_keys_move_cursor_expand_and_collapse_directories() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        assert!(ui.get_folder_tree_focused());
        assert!(cursor_path(&shared).is_none());
        assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);

        press(&ui, "\u{F701}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(cursor_rows(&shared), vec![0]);

        press(&ui, "\u{F700}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(cursor_rows(&shared), vec![0]);

        press(&ui, "\u{F703}");
        assert_eq!(row_names(&shared), ["alpha", "one", "beta", "zeta"]);
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(cursor_rows(&shared), vec![0]);

        press(&ui, "\u{F703}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha/one.md")));
        assert_eq!(cursor_rows(&shared), vec![1]);

        press(&ui, "\u{F702}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(cursor_rows(&shared), vec![0]);

        press(&ui, "\u{F702}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);
        assert_eq!(cursor_rows(&shared), vec![0]);

        // Selecting the cursor row back to the ancestor when a refresh hides
        // the node keeps the path-anchored cursor valid.
        press(&ui, "\u{F703}");
        press(&ui, "\u{F703}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha/one.md")));
        shared.folder.borrow_mut().toggle(0).unwrap();
        refresh_folder(&ui, &shared);
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(cursor_rows(&shared), vec![0]);
        assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);

        press(&ui, " ");
        assert_eq!(row_names(&shared), ["alpha", "one", "beta", "zeta"]);
        press(&ui, " ");
        assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);

        press(&ui, "\u{F72B}");
        assert_eq!(cursor_path(&shared), Some(root.join("zeta.md")));
        assert_eq!(cursor_rows(&shared), vec![2]);
        press(&ui, "\u{F729}");
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
        assert_eq!(cursor_rows(&shared), vec![0]);
        assert!(ui.get_folder_tree_focused());
    }

    #[test]
    fn enter_opens_the_cursor_file_and_escape_returns_focus_to_editor() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        press(&ui, "\u{F729}");
        press(&ui, "\u{F701}");
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

        press(&ui, "\u{000a}");
        assert_eq!(
            shared.tabs.borrow().path(),
            Some(root.join("beta.md").as_path())
        );
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

        press(&ui, "\u{001b}");
        assert!(cursor_path(&shared).is_none());
        assert!(cursor_rows(&shared).is_empty());
        assert!(!ui.get_folder_tree_focused());
        assert!(ui.get_hidden_focused());
    }

    #[test]
    fn keyboard_navigation_crosses_page_boundaries_and_end_reaches_the_last_row() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        for index in 0..300 {
            std::fs::write(
                root.join(format!("file-{index:03}.md")),
                format!("# File {index}\n"),
            )
            .unwrap();
        }
        let mut tree = FolderTree::default();
        tree.open(&root).unwrap();
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            tree,
            Some(root.clone()),
        );
        let (ui, _timer) = build_ui(&shared);
        assert_eq!(shared.folder_model.row_count(), FOLDER_PAGE_ROWS);

        assert!(select_folder_cursor_index(
            &ui,
            &shared,
            FOLDER_PAGE_ROWS - 1
        ));
        assert_eq!(
            cursor_path(&shared),
            Some(root.join(format!("file-{:03}.md", FOLDER_PAGE_ROWS - 1)))
        );
        press(&ui, "\u{F701}");
        assert_eq!(
            cursor_path(&shared),
            Some(root.join(format!("file-{FOLDER_PAGE_ROWS:03}.md")))
        );
        assert_eq!(shared.folder_model.row_count(), 300);
        assert_eq!(cursor_rows(&shared), vec![FOLDER_PAGE_ROWS]);

        press(&ui, "\u{F72B}");
        assert_eq!(cursor_path(&shared), Some(root.join("file-299.md")));
        assert_eq!(cursor_rows(&shared), vec![299]);

        press(&ui, "\u{F729}");
        assert_eq!(cursor_path(&shared), Some(root.join("file-000.md")));
        assert_eq!(cursor_rows(&shared), vec![0]);
    }

    #[test]
    fn f2_renames_cursor_node_and_returns_focus_to_tree() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        press(&ui, "\u{F729}");
        press(&ui, "\u{F701}");
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

        press(&ui, "\u{F705}");
        assert!(ui.get_folder_name_visible());
        assert_eq!(ui.get_folder_name_kind(), 2);
        assert!(!ui.get_folder_tree_focused());
        ui.set_folder_name_value("renamed".into());
        confirm_folder_name(&ui, &shared);
        assert!(!ui.get_folder_name_visible());
        assert!(root.join("renamed.md").is_file());
        assert!(!root.join("beta.md").exists());
        assert_eq!(cursor_path(&shared), Some(root.join("renamed.md")));
        assert_eq!(cursor_rows(&shared), vec![1]);
        assert!(ui.get_folder_tree_focused());

        press(&ui, "\u{F705}");
        assert!(ui.get_folder_name_visible());
        cancel_folder_name(&ui, &shared);
        assert!(!ui.get_folder_name_visible());
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(root.join("renamed.md")));

        select_folder_empty_root(&shared);
        focus_folder_tree_if_visible(&ui, &shared);
        assert!(ui.get_folder_root_cursor());
        press(&ui, "\u{F705}");
        assert!(!ui.get_folder_name_visible());
        assert!(ui.get_folder_tree_focused());
        assert!(ui.get_folder_root_cursor());
    }

    #[test]
    fn keyboard_menu_opens_navigates_and_returns_focus_to_tree() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        press(&ui, "\u{F729}");
        press(&ui, "\u{F701}");
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

        press(&ui, "\u{F735}");
        assert!(ui.get_folder_menu_visible());
        assert!(ui.get_folder_menu_on_node());
        assert_eq!(ui.get_folder_menu_selected(), 0);
        press(&ui, "\u{F701}");
        assert_eq!(ui.get_folder_menu_selected(), 1);
        press(&ui, "\u{F700}");
        assert_eq!(ui.get_folder_menu_selected(), 0);
        press(&ui, "\u{F72B}");
        assert_eq!(ui.get_folder_menu_selected(), 12);
        press(&ui, "\u{F729}");
        assert_eq!(ui.get_folder_menu_selected(), 0);
        press(&ui, "\u{001b}");
        assert!(!ui.get_folder_menu_visible());
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));
        assert_eq!(cursor_rows(&shared), vec![1]);

        // Return on the initially selected Open item opens the node file and
        // puts focus back in the tree.
        press(&ui, "\u{F735}");
        assert!(ui.get_folder_menu_visible());
        press(&ui, "\u{000a}");
        assert!(!ui.get_folder_menu_visible());
        assert_eq!(
            shared.tabs.borrow().path(),
            Some(root.join("beta.md").as_path())
        );
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

        // Shift+F10 is the alternative context-menu chord; navigate to Rename
        // and verify the keyboard origin survives the dialog and its cancel.
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: "\u{10}".into(),
        });
        press(&ui, "\u{F70D}");
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: "\u{10}".into(),
        });
        assert!(ui.get_folder_menu_visible());
        for _ in 0..20 {
            if ui.get_folder_menu_selected() == 11 {
                break;
            }
            press(&ui, "\u{F701}");
        }
        assert_eq!(ui.get_folder_menu_selected(), 11);
        press(&ui, "\u{000a}");
        assert!(ui.get_folder_name_visible());
        assert_eq!(ui.get_folder_name_kind(), 2);
        cancel_folder_name(&ui, &shared);
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));
    }

    #[test]
    fn shortcut_enters_visible_tree_and_selects_the_active_row() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        let beta = root.join("beta.md");
        shared.tabs.borrow_mut().open_in_new_tab(&beta).unwrap();
        refresh_folder_active(&shared, true);
        ui.invoke_focus_editor();
        assert!(!ui.get_folder_tree_focused());
        assert!(ui.get_folder_sidebar_visible());

        toggle_folder_sidebar(&ui, &shared);
        assert!(ui.get_folder_sidebar_visible());
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(beta.clone()));
        assert_eq!(cursor_rows(&shared), vec![1]);

        toggle_folder_sidebar(&ui, &shared);
        assert!(!ui.get_folder_sidebar_visible());
        assert!(!ui.get_folder_tree_focused());
        assert!(ui.get_hidden_focused());

        toggle_folder_sidebar(&ui, &shared);
        assert!(ui.get_folder_sidebar_visible());
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(beta));
        assert_eq!(cursor_rows(&shared), vec![1]);
    }

    #[test]
    fn root_cursor_has_a_focus_state_and_keyboard_menu() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        select_folder_empty_root(&shared);
        focus_folder_tree_if_visible(&ui, &shared);
        assert!(ui.get_folder_root_cursor());
        assert!(ui.get_folder_tree_focused());

        press(&ui, "\u{F700}");
        assert!(ui.get_folder_root_cursor());
        press(&ui, "\u{F701}");
        assert!(!ui.get_folder_root_cursor());
        assert_eq!(cursor_path(&shared), Some(root.join("alpha")));

        select_folder_empty_root(&shared);
        focus_folder_tree_if_visible(&ui, &shared);
        press(&ui, "\u{F735}");
        assert!(ui.get_folder_menu_visible());
        assert!(ui.get_folder_menu_on_root());
        assert_eq!(ui.get_folder_menu_selected(), 0);
        press(&ui, "\u{001b}");
        assert!(!ui.get_folder_menu_visible());
        assert!(ui.get_folder_tree_focused());
        assert!(ui.get_folder_root_cursor());
    }

    #[test]
    fn delete_dialog_cancel_and_fallback_keep_keyboard_tree_state() {
        let (_directory, root, shared, ui, _timer) = sample_workspace();
        press(&ui, "\u{F729}");
        press(&ui, "\u{F701}");
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

        press(&ui, "\u{7f}");
        assert!(ui.get_folder_delete_visible());
        cancel_folder_delete(&ui, &shared);
        assert!(!ui.get_folder_delete_visible());
        assert!(ui.get_folder_tree_focused());
        assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));
        assert_eq!(cursor_rows(&shared), vec![1]);

        select_folder_empty_root(&shared);
        focus_folder_tree_if_visible(&ui, &shared);
        press(&ui, "\u{7f}");
        assert!(!ui.get_folder_delete_visible());
        assert!(ui.get_folder_tree_focused());
        assert!(ui.get_folder_root_cursor());

        // Deleting a top-level node falls back to the workspace root; a
        // nested node falls back to its visible parent directory row.
        clear_folder_selection(&shared);
        select_folder_fallback_after_delete(&shared, &root.join("beta.md"));
        assert!(
            shared
                .folder_selection
                .borrow()
                .as_ref()
                .is_some_and(|t| t.is_root)
        );
        clear_folder_selection(&shared);
        select_folder_fallback_after_delete(&shared, &root.join("alpha/one.md"));
        let target = shared.folder_selection.borrow().clone().unwrap();
        assert_eq!(target.path, root.join("alpha"));
        assert!(target.is_dir);
        assert!(!target.is_root);
        assert_eq!(cursor_rows(&shared), vec![0]);
    }
}

#[cfg(test)]
mod tab_close_viewport_tests {
    use super::*;

    fn setup_three_tabs() -> (tempfile::TempDir, AppWindow, Shared, TabId) {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        std::fs::create_dir_all(&root).unwrap();
        let mut manager = TabManager::new();
        for name in ["a.md", "b.md", "c.md"] {
            let path = root.join(name);
            std::fs::write(&path, "line\n".repeat(240)).unwrap();
            manager.open_in_new_tab(&path).unwrap();
        }
        let active_id = manager.active_id();
        let shared = Shared::new(
            manager,
            Settings::default(),
            FolderTree::default(),
            Some(root),
        );
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(LogicalSize::new(700.0, 800.0));
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
        ui.set_children_items(ModelRc::new(shared.children_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
        let ime_timer = Rc::new(Timer::default());
        install_callbacks(&ui, &shared, &ime_timer);
        refresh_tabs(&ui, &shared);
        ui.show().unwrap();
        load_active_tab(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        assert!(
            ui.get_editor_content_height() > ui.get_editor_visible_height(),
            "the test document must be scrollable"
        );
        (directory, ui, shared, active_id)
    }

    #[test]
    fn closing_other_tabs_keeps_the_active_editor_viewport() {
        let (_directory, ui, shared, active_id) = setup_three_tabs();
        ui.set_wysiwyg_scroll_y(-500.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));

        *shared.tab_menu_target.borrow_mut() = Some(active_id);
        tab_menu_close_others(&ui, &shared);

        assert_eq!(shared.tabs.borrow().tab_count(), 1);
        assert_eq!(shared.tabs.borrow().active_id(), active_id);
        assert_viewport(&ui, -500.0, "closing other tabs");
        assert!((shared.tabs.borrow().active_view().wysiwyg_scroll + 500.0).abs() < 0.5);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        assert_viewport(&ui, -500.0, "closing other tabs after timers settle");
    }

    #[test]
    fn resolving_a_dirty_close_prompt_keeps_the_origin_editor_viewport() {
        let (_directory, ui, shared, active_id) = setup_three_tabs();
        let dirty_id = shared.tabs.borrow().tabs()[0].id();
        {
            let mut tabs = shared.tabs.borrow_mut();
            assert!(tabs.activate(0));
            tabs.on_full_text_edited_with_cursor("dirty\n".to_owned(), 6, 6);
            assert!(tabs.activate(2));
        }
        ui.set_wysiwyg_scroll_y(-500.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));

        *shared.tab_menu_target.borrow_mut() = Some(active_id);
        tab_menu_close_others(&ui, &shared);
        assert_eq!(shared.tabs.borrow().active_id(), dirty_id);
        assert!(ui.get_unsaved_visible());

        resolve_discard(&ui, &shared);

        assert_eq!(shared.tabs.borrow().tab_count(), 1);
        assert_eq!(shared.tabs.borrow().active_id(), active_id);
        assert_viewport(&ui, -500.0, "resolving a dirty close prompt");
    }

    #[test]
    fn closing_an_inactive_tab_keeps_the_active_editor_viewport() {
        let (_directory, ui, shared, active_id) = setup_three_tabs();
        ui.set_wysiwyg_scroll_y(-500.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let inactive_index = shared
            .tabs
            .borrow()
            .tabs()
            .iter()
            .position(|tab| tab.id() != active_id)
            .expect("inactive tab");

        request_close_tab_index(&ui, &shared, inactive_index as i32);

        assert_eq!(shared.tabs.borrow().tab_count(), 2);
        assert_eq!(shared.tabs.borrow().active_id(), active_id);
        assert_viewport(&ui, -500.0, "closing an inactive tab");
    }

    fn assert_viewport(ui: &AppWindow, expected: f32, action: &str) {
        let actual = ui.get_wysiwyg_scroll_y();
        assert!(
            (actual - expected).abs() < 0.5,
            "{action} must keep the active viewport: expected {expected}, got {actual}"
        );
    }
}

#[cfg(test)]
mod viewport_stability_tests {
    use super::*;

    fn setup_document(
        text: &str,
        cursor: usize,
    ) -> (tempfile::TempDir, AppWindow, Shared, PathBuf) {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let root = paths::storage_path(&paths::absolute_path(directory.path()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("note.md");
        std::fs::write(&path, text).unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&path).unwrap();
        {
            let controller = manager.active_mut();
            controller.update_cursor(cursor, cursor);
        }
        let shared = Shared::new(
            manager,
            Settings::default(),
            FolderTree::default(),
            Some(root),
        );
        let ui = AppWindow::new().unwrap();
        ui.window().set_size(LogicalSize::new(700.0, 800.0));
        ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
        ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
        ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
        ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
        ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
        ui.set_children_items(ModelRc::new(shared.children_model.clone()));
        ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
        ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
        ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
        let ime_timer = Rc::new(Timer::default());
        install_callbacks(&ui, &shared, &ime_timer);
        refresh_tabs(&ui, &shared);
        ui.show().unwrap();
        load_active_tab(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        assert!(
            ui.get_editor_content_height() > ui.get_editor_visible_height(),
            "the test document must be scrollable"
        );
        (directory, ui, shared, path)
    }

    #[test]
    fn rewrapping_at_the_top_does_not_pull_the_caret_into_view() {
        let (_directory, ui, shared, _path) = setup_document(&"line\n".repeat(240), 0);
        let end = shared.tabs.borrow().document().text().len();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(end, end);
        ui.set_wysiwyg_scroll_y(0.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));

        wysiwyg::rewrap(&ui, &shared, Some(420.0));

        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            0.0,
            "rewrapping at the top must not scroll to an off-screen caret"
        );
    }

    #[test]
    fn save_as_keeps_the_reading_position() {
        let (directory, ui, shared, _path) = setup_document(&"line\n".repeat(240), 0);
        ui.set_wysiwyg_scroll_y(-500.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let destination = directory.path().join("saved-as.md");

        let saved = save_as_current_with_picker(&ui, &shared, |_, _| Some(destination.clone()));

        assert_eq!(saved, Some(destination));
        assert!(
            (ui.get_wysiwyg_scroll_y() + 500.0).abs() < 1.0,
            "Save As must keep the reading position, got {}",
            ui.get_wysiwyg_scroll_y()
        );
    }

    #[test]
    fn changing_font_size_keeps_the_top_source_row() {
        let (_directory, ui, shared, _path) = setup_document(&"line\n".repeat(240), 0);
        let end = shared.tabs.borrow().document().text().len();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(end, end);
        ui.set_wysiwyg_scroll_y(-500.0);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        let before = viewport_source_row(&ui, &shared);
        let mut settings = shared.settings.borrow().clone();
        settings.editor.font_size = 18.0;

        apply_settings(&ui, &shared, settings, false);

        let after = viewport_source_row(&ui, &shared);
        assert_eq!(
            after, before,
            "changing font size must keep the top source row, and must not jump to the off-screen caret"
        );
    }

    fn viewport_source_row(ui: &AppWindow, shared: &Shared) -> usize {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().expect("layout");
        let rows_at = ui.get_editor_estimate_rows().max(1) as f32;
        let average = (ui.get_editor_content_height() / rows_at).max(1.0);
        let scroll = -ui.get_wysiwyg_scroll_y();
        let derived = (scroll / average).floor().max(0.0) as usize;
        let reported = ui.get_editor_first_row();
        let visual = if reported >= 0 && (reported as f32 - derived as f32).abs() <= 2.0 {
            reported as usize
        } else {
            derived
        };
        let (row, _line) = layout.row_for_visual(visual).expect("visible row");
        layout.row(row).source_start()
    }
}
