//! Folder-wide content search: background job lifecycle, debounce, streaming
//! result model and result jump.
//!
//! The search itself lives in `app::folder_search`; this module only owns
//! thread coordination, generation checks, DTO rows and focus/jump glue.

use std::collections::VecDeque;
use std::ops::Range;

use chainnote::app::folder_search::{
    FolderSearchConfig, FolderSearchEvent, FolderSearchFile, FolderSearchOutcome,
    FolderSearchOverride, FolderSearchStats, search_folder,
};
use chainnote::core::document::LineIndex;
use chainnote::core::search::{LiteralMatcher, SearchQuery};

use super::*;

/// Debounce before a typed query starts a background scan.
pub(crate) const FOLDER_SEARCH_DEBOUNCE_MS: u64 = 180;
/// UI model drain cadence while a scan is running.
const FOLDER_SEARCH_DRAIN_MS: u64 = 16;
/// Maximum result rows appended to the UI model in one drain tick. Larger
/// batches stay queued and flush over the next 16 ms frames so a burst of
/// results cannot stall a frame.
pub(crate) const FOLDER_SEARCH_DRAIN_MAX_ROWS: usize = 256;

/// A result row target kept parallel to the Slint `FolderSearchEntry` model.
#[derive(Clone, Debug)]
pub(crate) struct FolderSearchRowTarget {
    path: PathBuf,
    line: usize,
    column: usize,
}

/// A search-result jump waiting for the fresh ListView content-height pass.
#[derive(Clone)]
struct PendingFolderSearchScroll {
    tab_id: TabId,
    range: Range<usize>,
    generation: u64,
}

/// One prepared result row waiting for the per-frame model budget.
struct PendingFolderSearchRow {
    target: FolderSearchRowTarget,
    entry: FolderSearchEntry,
}

/// UI-thread state of the folder search pane.
pub(crate) struct FolderSearchState {
    generation: u64,
    query: SearchQuery,
    root: Option<PathBuf>,
    /// Search match limit captured for the current query.
    result_limit: usize,
    rows: Vec<FolderSearchRowTarget>,
    pending_rows: VecDeque<PendingFolderSearchRow>,
    stats: FolderSearchStats,
    pending_scroll: Option<PendingFolderSearchScroll>,
    /// Query accepted and waiting for the debounce timer.
    scheduled: bool,
    /// Background worker currently owns the current generation.
    running: bool,
    /// Current generation finished and `stats` is final.
    done: bool,
    truncated: bool,
    drain_scheduled: bool,
}

impl Default for FolderSearchState {
    fn default() -> Self {
        Self {
            generation: 0,
            query: SearchQuery::default(),
            root: None,
            result_limit: chainnote::app::settings::DEFAULT_SEARCH_MAX_RESULTS,
            rows: Vec::new(),
            pending_rows: VecDeque::new(),
            stats: FolderSearchStats::default(),
            pending_scroll: None,
            scheduled: false,
            running: false,
            done: false,
            truncated: false,
            drain_scheduled: false,
        }
    }
}

struct FolderSearchJob {
    generation: u64,
    root: PathBuf,
    query: SearchQuery,
    overrides: Vec<FolderSearchOverride>,
    config: FolderSearchConfig,
}

enum FolderSearchMessageKind {
    File(FolderSearchFile),
    Progress(FolderSearchStats),
    Done(FolderSearchOutcome),
}

struct FolderSearchMessage {
    generation: u64,
    kind: FolderSearchMessageKind,
}

static FOLDER_SEARCH_ACTIVE_GENERATION: AtomicU64 = AtomicU64::new(0);
static FOLDER_SEARCH_JOBS: OnceLock<mpsc::Sender<FolderSearchJob>> = OnceLock::new();
static FOLDER_SEARCH_RESULTS: OnceLock<Mutex<Vec<FolderSearchMessage>>> = OnceLock::new();

fn folder_search_results() -> &'static Mutex<Vec<FolderSearchMessage>> {
    FOLDER_SEARCH_RESULTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn push_folder_search_message(message: FolderSearchMessage) {
    if let Ok(mut results) = folder_search_results().lock() {
        results.push(message);
    }
}

/// Lazily start the single folder-search worker.
///
/// One job runs at a time; superseded jobs stop as soon as the active
/// generation check fails. Results are drained by a UI-thread timer and
/// filtered by generation before they reach the model.
fn folder_search_jobs() -> &'static mpsc::Sender<FolderSearchJob> {
    FOLDER_SEARCH_JOBS.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<FolderSearchJob>();
        let _ = std::thread::Builder::new()
            .name("chainnote-folder-search".to_owned())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    run_folder_search_job(job);
                }
            });
        sender
    })
}

fn run_folder_search_job(job: FolderSearchJob) {
    let generation = job.generation;
    let active = || FOLDER_SEARCH_ACTIVE_GENERATION.load(Ordering::Relaxed) == generation;
    let outcome = search_folder(
        &job.root,
        &job.query,
        &job.overrides,
        &job.config,
        || !active(),
        |event| {
            if !active() {
                return;
            }
            let kind = match event {
                FolderSearchEvent::File(file) => FolderSearchMessageKind::File(file),
                FolderSearchEvent::Progress(stats) => FolderSearchMessageKind::Progress(stats),
            };
            push_folder_search_message(FolderSearchMessage { generation, kind });
        },
    );
    if active() {
        push_folder_search_message(FolderSearchMessage {
            generation,
            kind: FolderSearchMessageKind::Done(outcome),
        });
    }
}

/// Cancel the current search generation and drop queued stale batches.
pub(crate) fn cancel_folder_search(shared: &Shared) -> u64 {
    let generation = {
        let mut state = shared.folder_search.borrow_mut();
        state.generation = state.generation.wrapping_add(1);
        state.scheduled = false;
        state.running = false;
        state.done = false;
        state.truncated = false;
        state.stats = FolderSearchStats::default();
        state.pending_rows.clear();
        state.pending_scroll = None;
        state.generation
    };
    FOLDER_SEARCH_ACTIVE_GENERATION.store(generation, Ordering::Relaxed);
    if let Ok(mut results) = folder_search_results().lock() {
        results.clear();
    }
    generation
}

fn reset_folder_search_rows(ui: &AppWindow, shared: &Shared) {
    let mut state = shared.folder_search.borrow_mut();
    state.rows.clear();
    state.pending_rows.clear();
    drop(state);
    shared
        .folder_search_model
        .set_vec(Vec::<FolderSearchEntry>::new());
    let _ = ui;
}

pub(crate) fn update_folder_search_status(ui: &AppWindow, shared: &Shared) {
    let text = {
        let state = shared.folder_search.borrow();
        if state.query.is_empty() {
            String::new()
        } else if state.scheduled || state.running {
            if state.stats.matches > 0 {
                i18n::trf(
                    "Searching… {matches} results",
                    &[("matches", state.stats.matches.to_string())],
                )
            } else {
                i18n::tr("Searching…").to_owned()
            }
        } else if state.done {
            let base = if state.stats.matches == 0 {
                i18n::tr("No matches").to_owned()
            } else {
                i18n::trf(
                    "{matches} results in {files} files",
                    &[
                        ("matches", state.stats.matches.to_string()),
                        ("files", state.stats.matched_files.to_string()),
                    ],
                )
            };
            let mut parts = vec![base];
            if state.truncated {
                parts.push(i18n::trf(
                    "Showing first {count} matches; scan stopped at the limit",
                    &[("count", state.result_limit.to_string())],
                ));
            }
            let skipped = state
                .stats
                .skipped_binary
                .saturating_add(state.stats.skipped_large)
                .saturating_add(state.stats.skipped_encoding)
                .saturating_add(state.stats.read_errors);
            if skipped > 0 {
                parts.push(i18n::trf(
                    "skipped {count} files",
                    &[("count", skipped.to_string())],
                ));
            }
            parts.join(" · ")
        } else {
            String::new()
        }
    };
    ui.set_folder_search_status(text.into());
}

/// Rebuild the active query, cancel any previous generation and start the
/// debounce timer. Empty queries clear results without touching the worker.
pub(crate) fn schedule_folder_search(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let query = SearchQuery::new(
        ui.get_folder_search_query().to_string(),
        ui.get_folder_search_case_sensitive(),
        ui.get_folder_search_whole_word(),
    );
    let generation = cancel_folder_search(shared);
    reset_folder_search_rows(ui, shared);
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let result_limit = shared.settings.borrow().search.max_results;
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = query.clone();
        state.root = root.clone();
        state.result_limit = result_limit;
    }
    if query.is_empty() || root.is_none() || !ui.get_folder_search_visible() {
        update_folder_search_status(ui, shared);
        return;
    }
    shared.folder_search.borrow_mut().scheduled = true;
    update_folder_search_status(ui, shared);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(
        Duration::from_millis(FOLDER_SEARCH_DEBOUNCE_MS),
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let current = {
                let state = shared.folder_search.borrow();
                state.generation == generation && state.scheduled
            };
            if !current || !ui.get_folder_search_visible() {
                return;
            }
            start_folder_search(&ui, &shared, generation);
        },
    );
}

fn collect_dirty_overrides(shared: &Shared, root: &Path) -> Vec<FolderSearchOverride> {
    let tabs = shared.tabs.borrow();
    let mut overrides = Vec::new();
    for tab in tabs.tabs() {
        let controller = tab.controller();
        if controller.is_image() || !controller.is_dirty() {
            continue;
        }
        let Some(path) = controller.path() else {
            continue;
        };
        if !paths::is_within(path, root) {
            continue;
        }
        overrides.push(FolderSearchOverride {
            path: path.to_path_buf(),
            text: controller.document().text_snapshot(),
        });
    }
    overrides
}

fn start_folder_search(ui: &AppWindow, shared: &Shared, generation: u64) {
    let (root, query, result_limit) = {
        let state = shared.folder_search.borrow();
        if state.generation != generation || !state.scheduled {
            return;
        }
        let Some(root) = state.root.clone() else {
            return;
        };
        (root, state.query.clone(), state.result_limit)
    };
    let overrides = collect_dirty_overrides(shared, &root);
    {
        let mut state = shared.folder_search.borrow_mut();
        if state.generation != generation {
            return;
        }
        state.scheduled = false;
        state.running = true;
        state.done = false;
        state.truncated = false;
        state.stats = FolderSearchStats::default();
    }
    update_folder_search_status(ui, shared);
    let job = FolderSearchJob {
        generation,
        root,
        query,
        overrides,
        config: FolderSearchConfig {
            max_results: result_limit,
            ..FolderSearchConfig::default()
        },
    };
    match folder_search_jobs().send(job) {
        Ok(()) => {}
        Err(error) => {
            // Worker unavailable: run the same job synchronously so the user
            // still gets results instead of a silently dead pane.
            run_folder_search_job(error.0);
        }
    }
    schedule_folder_search_drain(ui, shared);
}

fn folder_search_has_pending_work(shared: &Shared) -> bool {
    let state = shared.folder_search.borrow();
    state.running || !state.pending_rows.is_empty()
}

fn schedule_folder_search_drain(ui: &AppWindow, shared: &Shared) {
    {
        let mut state = shared.folder_search.borrow_mut();
        if state.drain_scheduled {
            return;
        }
        state.drain_scheduled = true;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(FOLDER_SEARCH_DRAIN_MS), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        shared.folder_search.borrow_mut().drain_scheduled = false;
        drain_folder_search_results(&ui, &shared);
        if folder_search_has_pending_work(&shared) {
            schedule_folder_search_drain(&ui, &shared);
        }
    });
}

fn relative_display_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative.display().to_string().replace('\\', "/")
}

fn apply_folder_search_message(shared: &Shared, message: &FolderSearchMessage) {
    let mut state = shared.folder_search.borrow_mut();
    match &message.kind {
        FolderSearchMessageKind::File(file) => {
            let Some(first) = file.matches.first() else {
                return;
            };
            let root = state.root.clone().unwrap_or_default();
            let path_text = relative_display_path(&root, &file.path);
            state.pending_rows.push_back(PendingFolderSearchRow {
                target: FolderSearchRowTarget {
                    path: file.path.clone(),
                    line: first.line,
                    column: first.column,
                },
                entry: FolderSearchEntry {
                    kind: 0,
                    relative_path: path_text.into(),
                    line: "".into(),
                    prefix: "".into(),
                    matched: "".into(),
                    suffix: "".into(),
                    unsaved: file.from_buffer,
                },
            });
            for matched in &file.matches {
                state.pending_rows.push_back(PendingFolderSearchRow {
                    target: FolderSearchRowTarget {
                        path: file.path.clone(),
                        line: matched.line,
                        column: matched.column,
                    },
                    entry: FolderSearchEntry {
                        kind: 1,
                        relative_path: "".into(),
                        line: (matched.line + 1).to_string().into(),
                        prefix: matched.preview_prefix.as_str().into(),
                        matched: matched.preview_match.as_str().into(),
                        suffix: matched.preview_suffix.as_str().into(),
                        unsaved: file.from_buffer,
                    },
                });
            }
            state.stats.matched_files = state.stats.matched_files.saturating_add(1);
            state.stats.matches = state.stats.matches.saturating_add(file.matches.len());
        }
        FolderSearchMessageKind::Progress(stats) => {
            state.stats = *stats;
        }
        FolderSearchMessageKind::Done(outcome) => {
            state.running = false;
            state.done = true;
            state.truncated = outcome.truncated;
            state.stats = outcome.stats;
        }
    }
}

pub(crate) fn drain_folder_search_results(ui: &AppWindow, shared: &Shared) {
    let drained: Vec<FolderSearchMessage> = {
        let Ok(mut results) = folder_search_results().lock() else {
            return;
        };
        results.drain(..).collect()
    };
    if drained.is_empty() && shared.folder_search.borrow().pending_rows.is_empty() {
        return;
    }
    let current_generation = shared.folder_search.borrow().generation;
    for message in drained {
        if message.generation == current_generation {
            apply_folder_search_message(shared, &message);
        }
    }
    let entries = {
        let mut state = shared.folder_search.borrow_mut();
        let mut entries = Vec::new();
        while entries.len() < FOLDER_SEARCH_DRAIN_MAX_ROWS {
            let Some(pending) = state.pending_rows.pop_front() else {
                break;
            };
            state.rows.push(pending.target);
            entries.push(pending.entry);
        }
        entries
    };
    if !entries.is_empty() {
        shared.folder_search_model.extend(entries);
    }
    update_folder_search_status(ui, shared);
}

/// Sync the search state with the workspace root after a folder open/close.
pub(crate) fn sync_folder_search_root(ui: &AppWindow, shared: &Shared) {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let changed = {
        let mut state = shared.folder_search.borrow_mut();
        if state.root == root {
            false
        } else {
            state.root = root.clone();
            true
        }
    };
    if !changed {
        return;
    }
    cancel_folder_search(shared);
    reset_folder_search_rows(ui, shared);
    if root.is_none() {
        ui.set_folder_search_visible(false);
        shared.folder_search.borrow_mut().query = SearchQuery::default();
        update_folder_search_status(ui, shared);
        return;
    }
    if ui.get_folder_search_visible() && !ui.get_folder_search_query().is_empty() {
        schedule_folder_search(ui, shared);
    } else {
        update_folder_search_status(ui, shared);
    }
}

fn folder_search_unavailable(ui: &AppWindow, shared: &Shared) {
    set_status_hint(ui, shared, i18n::tr("Open a folder to search inside it."));
    ui.invoke_focus_editor();
}

pub(crate) fn open_folder_search(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    if !shared.folder.borrow().is_open() {
        folder_search_unavailable(ui, shared);
        return;
    }
    ui.set_folder_search_visible(true);
    schedule_folder_search(ui, shared);
    ui.invoke_focus_folder_search();
}

pub(crate) fn close_folder_search(ui: &AppWindow, shared: &Shared) {
    cancel_folder_search(shared);
    ui.set_folder_search_visible(false);
    update_folder_search_status(ui, shared);
    ui.invoke_focus_editor();
}

pub(crate) fn toggle_folder_search(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    if !shared.folder.borrow().is_open() {
        folder_search_unavailable(ui, shared);
        return;
    }
    if ui.get_folder_search_visible() {
        close_folder_search(ui, shared);
    } else {
        open_folder_search(ui, shared);
    }
}

/// Activity-rail file-tree button click: a visible sidebar closes on the
/// first click regardless of which panel owns focus. The keyboard shortcut
/// keeps its three-state semantics in `toggle_folder_sidebar`.
pub(crate) fn toggle_file_tree(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    if !shared.folder.borrow().is_open() {
        choose_workspace_folder(ui, shared);
        return;
    }
    if restore_file_tree_from_search(ui, shared) {
        return;
    }
    if ui.get_folder_sidebar_visible() {
        hide_folder_sidebar(ui);
        return;
    }
    show_folder_sidebar(ui, shared);
}

fn locate_folder_search_match(
    text: &str,
    line_index: &LineIndex,
    target: &FolderSearchRowTarget,
    matcher: &LiteralMatcher,
) -> Option<Range<usize>> {
    let line_number = target.line + 1;
    if let (Some(line_start), Some(line_text)) = (
        line_index.line_start(line_number),
        line_index.line_text(text, line_number),
    ) {
        let mut first_on_line = None;
        for range in matcher.matches_in(line_text) {
            let absolute = (line_start + range.start)..(line_start + range.end);
            if range.start <= target.column && target.column < range.end {
                return Some(absolute);
            }
            if first_on_line.is_none() {
                first_on_line = Some(absolute);
            }
        }
        if first_on_line.is_some() {
            return first_on_line;
        }
    }
    // The buffer changed since the scan. Pick the closest remaining match by
    // line distance, then by column distance, so the click still lands nearby.
    let mut best: Option<(usize, usize, Range<usize>)> = None;
    for range in matcher.matches_in(text) {
        let Some(position) = line_index.line_col(text, range.start) else {
            continue;
        };
        let line_distance = position.line.abs_diff(line_number);
        let match_column = line_index
            .line_start(position.line)
            .map_or(range.start, |start| range.start - start);
        let column_distance = match_column.abs_diff(target.column);
        let candidate = (line_distance, column_distance, range);
        if best
            .as_ref()
            .is_none_or(|current| (candidate.0, candidate.1) < (current.0, current.1))
        {
            best = Some(candidate);
        }
    }
    best.map(|(_, _, range)| range)
}

pub(crate) fn activate_folder_search_result(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let (target, query) = {
        let state = shared.folder_search.borrow();
        let Some(target) = state.rows.get(index).cloned() else {
            return;
        };
        (target, state.query.clone())
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    // Clicking another result in the already-active file is pure navigation:
    // do not reopen/reload the tab (which rebuilds the row model and jitters
    // the viewport before jumping to the new match).
    let target_key = paths::path_key(&target.path);
    let already_active = shared
        .tabs
        .borrow()
        .active()
        .path()
        .is_some_and(|path| paths::path_key(path) == target_key);
    if !already_active {
        open_node_path(ui, shared, &target.path, false);
        if external_prompt_active(shared) {
            return;
        }
    }
    let active_matches = shared
        .tabs
        .borrow()
        .active()
        .path()
        .is_some_and(|path| paths::path_key(path) == target_key);
    if !active_matches || shared.tabs.borrow().active().is_image() {
        return;
    }
    let range = {
        let tabs = shared.tabs.borrow();
        let controller = tabs.active();
        let Some(matcher) = LiteralMatcher::new(&query) else {
            return;
        };
        locate_folder_search_match(
            controller.document().text(),
            controller.document().line_index(),
            &target,
            &matcher,
        )
    };
    let Some(range) = range else {
        set_status_hint(
            ui,
            shared,
            i18n::tr("The match is no longer present in this file."),
        );
        ui.invoke_focus_editor();
        return;
    };
    if already_active && shared.tabs.borrow().active().selection() == range {
        let vertical_settled = {
            let settled = shared.wysiwyg.borrow();
            settled.layout.as_ref().is_some_and(|layout| {
                let Some((current_visual, _)) = wysiwyg::viewport_top(ui, layout) else {
                    return false;
                };
                let match_visual = layout.visual_for_offset(range.start);
                let desired_anchor = layout.anchor_visual_for_context(match_visual, 120.0);
                current_visual.abs_diff(desired_anchor) <= 3
            })
        };
        let horizontal_settled = vertical_settled
            && if shared.settings.borrow().editor.word_wrap {
                true
            } else {
                wysiwyg::horizontal_scroll_for_offset(ui, shared, &range)
                    .is_none_or(|target| (-ui.get_wysiwyg_scroll_x() - target).abs() <= 2.0)
            };
        if horizontal_settled {
            refresh_ui_status(ui, shared);
            ui.invoke_focus_editor();
            return;
        }
    }
    let previous_scroll = -ui.get_editor_scroll_y();
    let previous_anchor = if already_active && shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg
    {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| wysiwyg::capture_scroll_anchor(ui, layout))
    } else {
        None
    };
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .update_cursor(range.end, range.start);
    if shared.wysiwyg.borrow().layout.is_some() {
        ui.set_suppress_caret_scroll(true);
        if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
            wysiwyg::expand_metadata_for_selection(ui, shared);
        }
        wysiwyg::update_selection(shared);
        wysiwyg::sync_caret(ui, shared);
        ui.set_suppress_caret_scroll(false);
    } else {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    }
    if already_active && shared.wysiwyg.borrow().layout.is_some() {
        // Let the active-row marker/diagram reflow settle before moving the
        // viewport. Correcting from inside the content-height callback
        // re-enters ListView layout and produces a second viewport shift;
        // deferring once makes the near-target jump land with the real layout
        // delta in a single stable update.
        let scroll_generation = shared.begin_scroll_restore();
        let tab_id = shared.tabs.borrow().active_id();
        let range = range.clone();
        let weak = ui.as_weak();
        let shared_for_timer = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            if !shared_for_timer.scroll_restore_is_current(scroll_generation) {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let matches = shared_for_timer.tabs.borrow().active_id() == tab_id
                && shared_for_timer.tabs.borrow().active().selection() == range;
            if !matches {
                return;
            }
            if let Some(target) = search_match_scroll_target_from_previous(
                &ui,
                &shared_for_timer,
                previous_scroll,
                previous_anchor,
            ) {
                ui.invoke_scroll_wysiwyg_to(target);
            }
            super::search::update_search_match_horizontal_scroll(&ui, &shared_for_timer);
        });
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    let scroll_generation = shared.begin_scroll_restore();
    let tab_id = shared.tabs.borrow().active_id();
    shared.folder_search.borrow_mut().pending_scroll = Some(PendingFolderSearchScroll {
        tab_id,
        range: range.clone(),
        generation: scroll_generation,
    });
    let shared_for_timer = shared.clone();
    Timer::single_shot(Duration::from_millis(100), move || {
        let mut state = shared_for_timer.folder_search.borrow_mut();
        if state
            .pending_scroll
            .as_ref()
            .is_some_and(|pending| pending.generation == scroll_generation)
        {
            state.pending_scroll = None;
        }
    });
    scroll_search_match_into_view(ui, shared);
    refresh_ui_status(ui, shared);
    ui.invoke_focus_editor();
}

pub(crate) fn folder_search_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if text == "\u{1b}" && ui.get_folder_search_visible() {
        close_folder_search(ui, shared);
        return true;
    }
    if text == "\n" || text == "\u{F706}" {
        if !shared.folder_search.borrow().rows.is_empty() {
            activate_folder_search_result(ui, shared, 0);
        }
        return true;
    }
    if shortcut::is_primary(control) && shift && text.eq_ignore_ascii_case("f") {
        ui.invoke_focus_folder_search();
        return true;
    }
    false
}

#[cfg(test)]
#[path = "tests/folder_search_tests.rs"]
mod tests;

/// Whether a folder-search jump is waiting for the ListView layout pass.
pub(crate) fn has_pending_folder_search_scroll(shared: &Shared) -> bool {
    shared.folder_search.borrow().pending_scroll.is_some()
}

/// Re-apply a pending result-jump scroll after the fresh ListView model has
/// recomputed its content height. Without this pass the synchronous jump is
/// clamped to the old one-row content height and the viewport stays at top.
pub(crate) fn on_editor_content_resized(ui: &AppWindow, shared: &Shared) {
    let pending = shared.folder_search.borrow().pending_scroll.clone();
    let Some(pending) = pending else {
        return;
    };
    let matches_selection = shared.scroll_restore_is_current(pending.generation)
        && shared.tabs.borrow().active_id() == pending.tab_id
        && shared.tabs.borrow().active().selection() == pending.range;
    if !matches_selection {
        shared.folder_search.borrow_mut().pending_scroll = None;
        return;
    }
    let Some(target) = search_match_scroll_target(ui, shared) else {
        shared.folder_search.borrow_mut().pending_scroll = None;
        return;
    };
    let current = -ui.get_editor_scroll_y();
    if (current - target).abs() > 0.25 {
        ui.invoke_scroll_wysiwyg_to(target);
    }
    let weak = ui.as_weak();
    let shared_for_settle = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let matches = shared_for_settle.scroll_restore_is_current(pending.generation)
            && shared_for_settle.tabs.borrow().active_id() == pending.tab_id
            && shared_for_settle.tabs.borrow().active().selection() == pending.range;
        if !matches {
            return;
        }
        let Some(target) = search_match_scroll_target(&ui, &shared_for_settle) else {
            return;
        };
        if (-ui.get_editor_scroll_y() - target).abs() <= 0.5 {
            shared_for_settle.folder_search.borrow_mut().pending_scroll = None;
        }
    });
}

pub(crate) fn install_folder_search_callbacks(ui: &AppWindow, shared: &Shared) {
    ui.on_folder_search_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_folder_search(&ui, &shared);
            }
        }
    });
    ui.on_open_folder_search_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !shared.folder.borrow().is_open() {
                folder_search_unavailable(&ui, &shared);
            } else if ui.get_folder_search_visible() {
                ui.invoke_focus_folder_search();
            } else {
                open_folder_search(&ui, &shared);
            }
        }
    });
    ui.on_file_tree_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_file_tree(&ui, &shared);
            }
        }
    });
    ui.on_folder_search_query_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_text| {
            if let Some(ui) = weak.upgrade() {
                schedule_folder_search(&ui, &shared);
            }
        }
    });
    ui.on_folder_search_options_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_case_sensitive, _whole_word| {
            if let Some(ui) = weak.upgrade() {
                schedule_folder_search(&ui, &shared);
                ui.invoke_focus_folder_search();
            }
        }
    });
    ui.on_folder_search_refresh_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                schedule_folder_search(&ui, &shared);
                ui.invoke_focus_folder_search();
            }
        }
    });
    ui.on_folder_search_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                close_folder_search(&ui, &shared);
            }
        }
    });
    ui.on_folder_search_result_activated({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                activate_folder_search_result(&ui, &shared, index);
            }
        }
    });
    ui.on_folder_search_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            folder_search_key(&ui, &shared, text.as_str(), control, shift)
        }
    });
}
