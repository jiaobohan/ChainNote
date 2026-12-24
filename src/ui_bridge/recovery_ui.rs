//! Crash-recovery snapshot queue and recovery dialog actions.

use super::*;
/// One asynchronous recovery snapshot write.
pub(crate) enum RecoveryJob {
    Save {
        directory: PathBuf,
        snapshot: recovery::RecoverySnapshot,
        revision: u64,
    },
    Flush(mpsc::Sender<()>),
}
pub(crate) static RECOVERY_JOBS: OnceLock<mpsc::Sender<RecoveryJob>> = OnceLock::new();
pub(crate) static RECOVERY_RESULTS: OnceLock<Mutex<Vec<(u64, u64, bool)>>> = OnceLock::new();
/// Lazily start the recovery writer thread.
///
/// Snapshots are built on the UI thread (the text clone is unavoidable), then
/// serialized and written here. A single worker preserves write order; results
/// are drained by the recovery timer so a failed write is retried next tick.
pub(crate) fn recovery_jobs() -> &'static mpsc::Sender<RecoveryJob> {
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
pub(crate) fn flush_recovery_queue() {
    let Some(sender) = RECOVERY_JOBS.get() else {
        return;
    };
    let (ack, done) = mpsc::channel();
    if sender.send(RecoveryJob::Flush(ack)).is_ok() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
}
pub(crate) fn delete_recovery_snapshot(tab_id: u64) {
    flush_recovery_queue();
    let _ = recovery::delete_for_tab(tab_id);
}
pub(crate) fn clear_recovery_snapshots() {
    flush_recovery_queue();
    let _ = recovery::clear_all();
}
pub(crate) fn forget_recovery_for(shared: &Shared, id: TabId) {
    let value = id.value();
    delete_recovery_snapshot(value);
    shared.recovery_saved.borrow_mut().remove(&value);
    shared.recovery_pending.borrow_mut().remove(&value);
}
pub(crate) fn show_recovery_if_needed(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn refresh_recovery(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn remove_recovery_entry(ui: &AppWindow, shared: &Shared, index: usize) {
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
pub(crate) fn restore_recovery(ui: &AppWindow, shared: &Shared, index: i32) {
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
pub(crate) fn discard_recovery(ui: &AppWindow, shared: &Shared, index: i32) {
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
pub(crate) fn schedule_recovery(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn drain_recovery_results(shared: &Shared) {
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
pub(crate) fn repeat_recovery(weak: slint::Weak<AppWindow>, shared: Shared, generation: u64) {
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
