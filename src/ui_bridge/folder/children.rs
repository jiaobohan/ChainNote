//! Child-nodes panel, preview cache and background preview jobs.

use super::*;
/// One asynchronous child-preview read.
pub(crate) struct PreviewJob {
    generation: u64,
    path: PathBuf,
}
pub(crate) struct PreviewResult {
    generation: u64,
    path: PathBuf,
    preview: Option<String>,
}
pub(crate) static PREVIEW_JOBS: OnceLock<mpsc::Sender<PreviewJob>> = OnceLock::new();
pub(crate) static PREVIEW_RESULTS: OnceLock<Mutex<Vec<PreviewResult>>> = OnceLock::new();
/// Lazily start the child-preview reader thread.
///
/// Previews are pure filesystem reads capped at a small prefix; moving them
/// off the UI thread keeps a folder with many children from blocking tab
/// switches and panel refreshes. Results are drained by a timer on the UI
/// thread and matched by generation so stale reads are ignored.
pub(crate) fn preview_jobs() -> &'static mpsc::Sender<PreviewJob> {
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
pub(crate) fn open_children_panel_row(ui: &AppWindow, shared: &Shared, index: i32) {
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
pub(crate) fn create_child_from_panel(ui: &AppWindow, shared: &Shared) {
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
/// Context for the child nodes panel.
///
/// Any active document with a path can display the panel. Folder nodes query
/// direct children; normal files and empty folders show the empty state. The
/// panel is disabled only when no document path exists, the workspace is
/// closed, or the tree is in its original (non-document) mode.
pub(crate) fn children_panel_context(shared: &Shared) -> Option<Option<PathBuf>> {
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
pub(crate) const PREVIEW_CACHE_ENTRIES: usize = 4_096;
/// Drop cached previews and invalidate in-flight reads after a file change or
/// a full folder rebuild.
pub(crate) fn invalidate_preview_cache(shared: &Shared) {
    shared.preview_cache.borrow_mut().clear();
    shared
        .preview_generation
        .set(shared.preview_generation.get().wrapping_add(1));
    shared.preview_pending.borrow_mut().clear();
}
pub(crate) fn cache_preview(shared: &Shared, path: &Path, preview: Option<String>) {
    let mut cache = shared.preview_cache.borrow_mut();
    if cache.len() >= PREVIEW_CACHE_ENTRIES && !cache.contains_key(path) {
        cache.clear();
    }
    cache.insert(path.to_path_buf(), preview);
}
/// Queue reads for child rows that have no cached preview yet. The UI thread
/// never reads child files directly; it renders placeholders until the worker
/// reports back.
pub(crate) fn request_child_previews(ui: &AppWindow, shared: &Shared, rows: &[FolderRow]) {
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
pub(crate) fn schedule_preview_drain(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn drain_preview_results(shared: &Shared) {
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
pub(crate) fn child_entries(shared: &Shared, rows: &[FolderRow]) -> Vec<ChildEntry> {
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
pub(crate) fn load_more_children_rows(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn refresh_children_panel(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn children_panel_can_create(shared: &Shared) -> bool {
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
