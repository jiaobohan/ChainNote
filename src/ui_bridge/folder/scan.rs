//! Asynchronous folder scanning, reveal and locate scheduling.

use super::*;
/// What a background directory scan is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum FolderScanPurpose {
    Open,
    Restore,
    Expand,
    Reveal,
    ChildrenPanel,
    Refresh,
}
pub(crate) struct FolderScanJob {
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
pub(crate) enum FolderScanOutcome {
    Single(Result<ScannedDirectory, FolderError>),
    Refresh {
        root: Result<ScannedDirectory, FolderError>,
        expanded: Vec<(PathBuf, Result<ScannedDirectory, FolderError>)>,
    },
    Cancelled,
}
pub(crate) static FOLDER_SCAN_ACTIVE_GENERATION: AtomicU64 = AtomicU64::new(0);
pub(crate) struct FolderScanResult {
    pub(crate) generation: u64,
    pub(crate) path: PathBuf,
    pub(crate) purpose: FolderScanPurpose,
    pub(crate) expected_revision: u64,
    pub(crate) outcome: FolderScanOutcome,
}
pub(crate) static FOLDER_SCAN_JOBS: OnceLock<mpsc::Sender<FolderScanJob>> = OnceLock::new();
pub(crate) static FOLDER_SCAN_RESULTS: OnceLock<Mutex<Vec<FolderScanResult>>> = OnceLock::new();
pub(crate) fn run_folder_scan_job(job: FolderScanJob) -> FolderScanResult {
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
pub(crate) fn folder_scan_jobs() -> &'static mpsc::Sender<FolderScanJob> {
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
/// Drop pending directory scans after a synchronous tree mutation so stale
/// worker results cannot overwrite the new tree.
pub(crate) fn invalidate_folder_scans(shared: &Shared) {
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
pub(crate) fn schedule_folder_scan(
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
pub(crate) fn schedule_folder_refresh(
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
pub(crate) fn schedule_folder_reveal(
    ui: &AppWindow,
    shared: &Shared,
    directory: PathBuf,
    target: PathBuf,
) {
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
pub(crate) fn reveal_path_async(ui: &AppWindow, shared: &Shared, path: PathBuf) {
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
pub(crate) fn reveal_active_file_async(ui: &AppWindow, shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    if let Some(path) = active_path {
        reveal_path_async(ui, shared, path);
    }
}
pub(crate) fn continue_reveal_waiters(ui: &AppWindow, shared: &Shared, directory: &Path) {
    let targets = shared.folder_reveal_waiters.borrow_mut().remove(directory);
    let Some(targets) = targets else {
        return;
    };
    for target in targets {
        reveal_path_async(ui, shared, target);
    }
}
pub(crate) fn finish_pending_folder_locate(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn current_refresh_request(shared: &Shared) -> Option<(PathBuf, Vec<PathBuf>)> {
    let folder = shared.folder.borrow();
    let root = folder.root()?.to_path_buf();
    let targets = folder
        .refresh_targets()
        .into_iter()
        .filter(|path| *path != root)
        .collect::<Vec<_>>();
    Some((root, targets))
}
pub(crate) fn submit_folder_scan_job(ui: &AppWindow, shared: &Shared, job: FolderScanJob) {
    if let Err(error) = folder_scan_jobs().send(job) {
        // Worker unavailable: perform the same scan synchronously as a last
        // resort instead of dropping the user action.
        let result = run_folder_scan_job(error.0);
        apply_folder_scan_result(ui, shared, result);
        return;
    }
    schedule_folder_scan_drain(ui, shared);
}
pub(crate) fn schedule_folder_scan_drain(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn drain_folder_scan_results(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn apply_folder_scan_result(ui: &AppWindow, shared: &Shared, result: FolderScanResult) {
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
pub(crate) fn set_folder_scan_error(ui: &AppWindow, shared: &Shared, message: String) {
    shared.tabs.borrow_mut().active_mut().set_error(message);
    refresh_ui_status(ui, shared);
}
/// Header action: expand the active file's ancestors and scroll to its row.
pub(crate) fn locate_active_folder_node(ui: &AppWindow, shared: &Shared) {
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
