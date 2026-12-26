//! OS file watching for the active saved text tab.
//!
//! Only the current tab's saved text path is watched. The watcher lives behind
//! `app::platform::watch`; this module owns the UI-thread lifecycle, debounce,
//! foreground/modal deferral and the hand-off to the existing external-change
//! state machine.

use super::*;
use chainnote::app::editor_controller::{ExternalChange, ExternalEventOutcome};
use chainnote::app::platform::watch::{self, FileWatch};

/// Quiet period after the last filesystem event before a recheck runs.
const EXTERNAL_WATCH_DEBOUNCE_MS: u64 = 250;
/// Retry only while a deferred event is waiting for a modal/drag/IME to end.
const EXTERNAL_WATCH_RETRY_MS: u64 = 150;

#[derive(Default)]
pub(crate) struct ExternalWatchState {
    generation: u64,
    watched_path: Option<PathBuf>,
    failed_path: Option<PathBuf>,
    watch: Option<FileWatch>,
    debounce_token: u64,
    pending: bool,
}

impl ExternalWatchState {
    fn stop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.watched_path = None;
        self.failed_path = None;
        self.watch = None;
        self.debounce_token = self.debounce_token.wrapping_add(1);
        self.pending = false;
    }
}

thread_local! {
    static EXTERNAL_WATCH_UI: RefCell<Option<(slint::Weak<AppWindow>, Shared)>> =
        const { RefCell::new(None) };
    static PREVIOUS_WINDOW_HOOK: RefCell<Option<i_slint_core::context::WindowEventHook>> =
        const { RefCell::new(None) };
    static WINDOW_HOOK_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Install the UI-only watcher context and window focus hook.
///
/// Called by `run` before the initial tab load; unit tests that instantiate
/// `AppWindow` directly never install this context and therefore never create
/// real OS watches.
pub(crate) fn install_external_watch_ui(ui: &AppWindow, shared: &Shared) {
    EXTERNAL_WATCH_UI.with(|slot| *slot.borrow_mut() = Some((ui.as_weak(), shared.clone())));
    install_window_focus_hook(ui, shared);
}

/// Stop watching and remove all UI-thread references after the event loop ends.
pub(crate) fn uninstall_external_watch_ui(shared: &Shared) {
    shared.external_watch.borrow_mut().stop();
    restore_window_focus_hook();
    EXTERNAL_WATCH_UI.with(|slot| *slot.borrow_mut() = None);
}

fn install_window_focus_hook(ui: &AppWindow, shared: &Shared) {
    let weak = ui.as_weak();
    let hook_shared = shared.clone();
    let hook: i_slint_core::context::WindowEventHook = Box::new(move |_adapter, event, _result| {
        let active = match event {
            slint::platform::WindowEvent::WindowActiveChanged(active) => Some(*active),
            _ => None,
        };
        if let Some(active) = active {
            hook_shared.window_active.set(active);
        }
        // A pending event that was deferred while the window was
        // unfocused/minimized is retried on focus gain or window restore.
        // Ordinary window events only schedule this when a deferred event
        // already exists, so idle CPU stays untouched.
        let should_retry =
            active == Some(true) || matches!(event, slint::platform::WindowEvent::Resized { .. });
        let pending = should_retry && hook_shared.external_watch.borrow().pending;
        if pending && let Some(ui) = weak.upgrade() {
            schedule_pending_watch_retry(&ui, &hook_shared);
        }
    });
    if let Ok(previous) = i_slint_core::context::set_window_event_hook(Some(hook)) {
        PREVIOUS_WINDOW_HOOK.with(|slot| *slot.borrow_mut() = previous);
        WINDOW_HOOK_INSTALLED.with(|installed| installed.set(true));
    }
}

fn restore_window_focus_hook() {
    if !WINDOW_HOOK_INSTALLED.with(|installed| installed.replace(false)) {
        return;
    }
    let previous = PREVIOUS_WINDOW_HOOK.with(|slot| slot.borrow_mut().take());
    let _ = i_slint_core::context::set_window_event_hook(previous);
}

/// Keep the OS watch aligned with the active tab path.
///
/// Called from `refresh_ui_status`, which runs after every tab switch,
/// save-as, rename/move and reload. The common case (same path) does no
/// allocation and no watcher work.
pub(crate) fn sync_external_watch(shared: &Shared) {
    if !EXTERNAL_WATCH_UI.with(|slot| slot.borrow().is_some()) {
        return;
    }
    let unchanged = {
        let tabs = shared.tabs.borrow();
        let state = shared.external_watch.borrow();
        if tabs.active().is_image() {
            state.watched_path.is_none() && state.failed_path.is_none()
        } else {
            match tabs.path() {
                Some(path) => {
                    state.watched_path.as_deref() == Some(path)
                        || state.failed_path.as_deref() == Some(path)
                }
                None => state.watched_path.is_none() && state.failed_path.is_none(),
            }
        }
    };
    if unchanged {
        return;
    }
    let desired = {
        let tabs = shared.tabs.borrow();
        if tabs.active().is_image() {
            None
        } else {
            tabs.path().map(Path::to_path_buf)
        }
    };

    let (generation, path) = {
        let mut state = shared.external_watch.borrow_mut();
        state.generation = state.generation.wrapping_add(1);
        state.watched_path = None;
        state.failed_path = None;
        state.watch = None;
        state.debounce_token = state.debounce_token.wrapping_add(1);
        state.pending = false;
        (state.generation, desired)
    };

    let Some(path) = path else {
        return;
    };
    let watch_target = paths::storage_path(&path);
    let event_generation = generation;
    let result = watch::watch_file(&watch_target, move || {
        notify_external_watch_event(event_generation);
    });
    let mut state = shared.external_watch.borrow_mut();
    if state.generation != generation {
        // A newer sync won the race; dropping `result` at the end of this
        // scope releases the temporary watcher.
        return;
    }
    match result {
        Ok(watch) => {
            state.watched_path = Some(path);
            state.watch = Some(watch);
        }
        Err(_) => {
            // Degrade to the existing activation/refresh/save checks without
            // repeated OS watch attempts or user-facing error spam for the
            // same path.
            state.failed_path = Some(path);
        }
    }
}

fn notify_external_watch_event(generation: u64) {
    let _ = slint::invoke_from_event_loop(move || {
        let context = EXTERNAL_WATCH_UI.with(|slot| slot.borrow().clone());
        let Some((weak, shared)) = context else {
            return;
        };
        let Some(ui) = weak.upgrade() else {
            return;
        };
        handle_external_watch_signal(&ui, &shared, generation);
    });
}

fn handle_external_watch_signal(ui: &AppWindow, shared: &Shared, generation: u64) {
    let token = {
        let mut state = shared.external_watch.borrow_mut();
        if state.generation != generation || state.watched_path.is_none() {
            return;
        }
        if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
            // A modal or close flow owns the interaction. Drop this signal;
            // a later external change or the next activation/refresh check
            // still catches up without stacking prompts.
            state.pending = false;
            state.debounce_token = state.debounce_token.wrapping_add(1);
            return;
        }
        state.pending = true;
        state.debounce_token = state.debounce_token.wrapping_add(1);
        state.debounce_token
    };
    schedule_watch_timer(ui, shared, generation, token, EXTERNAL_WATCH_DEBOUNCE_MS);
}

fn schedule_pending_watch_retry(ui: &AppWindow, shared: &Shared) {
    let schedule = {
        let state = shared.external_watch.borrow();
        if !state.pending || state.watched_path.is_none() {
            None
        } else {
            Some((state.generation, state.debounce_token))
        }
    };
    if let Some((generation, token)) = schedule {
        schedule_watch_timer(ui, shared, generation, token, 0);
    }
}

fn schedule_watch_timer(
    ui: &AppWindow,
    shared: &Shared,
    generation: u64,
    token: u64,
    delay_ms: u64,
) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(delay_ms), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let current = {
            let state = shared.external_watch.borrow();
            state.generation == generation
                && state.pending
                && state.debounce_token == token
                && state.watched_path.is_some()
        };
        if !current {
            return;
        }
        if shared.tabs.borrow().is_closing() || external_prompt_active(&shared) {
            let mut state = shared.external_watch.borrow_mut();
            state.pending = false;
            state.debounce_token = state.debounce_token.wrapping_add(1);
            return;
        }
        if !window_is_foreground(&ui, &shared) {
            // Keep pending without a polling timer. The window focus hook
            // retries when the window becomes active or is restored.
            return;
        }
        if !external_apply_safe(&ui, &shared) {
            schedule_watch_timer(&ui, &shared, generation, token, EXTERNAL_WATCH_RETRY_MS);
            return;
        }
        apply_external_watch_recheck(&ui, &shared, generation, token);
    });
}

fn window_is_foreground(ui: &AppWindow, shared: &Shared) -> bool {
    shared.window_active.get() && !ui.window().is_minimized()
}

/// Whether an automatic reload/prompt can run without interrupting input,
/// a drag or another modal interaction.
fn external_apply_safe(ui: &AppWindow, shared: &Shared) -> bool {
    if shared.tabs.borrow().is_closing()
        || external_prompt_active(shared)
        || shared.wysiwyg.borrow().preedit_active()
        || ui.get_selection_drag_active()
        || ui.get_folder_drag_active()
        || shared.wysiwyg.borrow().pointer_selection_active()
    {
        return false;
    }
    #[cfg(target_os = "linux")]
    if shared.ime.composing.get() {
        return false;
    }
    if ui.get_unsaved_visible()
        || ui.get_external_visible()
        || ui.get_search_visible()
        || ui.get_link_visible()
        || ui.get_link_edit_visible()
        || ui.get_settings_visible()
        || ui.get_recovery_visible()
        || ui.get_encoding_menu_visible()
        || ui.get_more_visible()
        || ui.get_context_menu_visible()
        || ui.get_context_format_menu_visible()
        || ui.get_context_insert_menu_visible()
        || ui.get_folder_menu_visible()
        || ui.get_folder_name_visible()
        || ui.get_folder_delete_visible()
        || ui.get_folder_move_visible()
        || ui.get_tab_menu_visible()
    {
        return false;
    }
    true
}

fn apply_external_watch_recheck(ui: &AppWindow, shared: &Shared, generation: u64, token: u64) {
    {
        let state = shared.external_watch.borrow();
        if state.generation != generation || state.debounce_token != token {
            return;
        }
    }
    let (watched_path, active_path, is_image) = {
        let state = shared.external_watch.borrow();
        let tabs = shared.tabs.borrow();
        (
            state.watched_path.clone(),
            tabs.path().map(Path::to_path_buf),
            tabs.active().is_image(),
        )
    };
    let (Some(watched_path), Some(active_path)) = (watched_path, active_path) else {
        return;
    };
    if is_image || watched_path != active_path {
        return;
    }

    // Clear pending before acting so timers queued by this action cannot
    // re-enter, and invalidate any earlier debounce timers.
    {
        let mut state = shared.external_watch.borrow_mut();
        state.pending = false;
        state.debounce_token = state.debounce_token.wrapping_add(1);
    }

    capture_view(ui, shared);
    let dirty_before = shared.tabs.borrow().active().is_dirty();
    let result = shared
        .tabs
        .borrow_mut()
        .active_mut()
        .recheck_external_event();
    match result {
        Ok(ExternalEventOutcome::Unchanged) => {}
        Ok(ExternalEventOutcome::Reloaded) => {
            let id = shared.tabs.borrow().active_id();
            forget_recovery_for(shared, id);
            invalidate_preview_cache(shared);
            reload_active_tab_keep_layout_without_focus(ui, shared);
        }
        Ok(ExternalEventOutcome::DirtyModified) => {
            show_reload_prompt(ui, shared, ExternalChange::Modified);
        }
        Err(error) => {
            report_watch_recheck_error(ui, shared, &error, dirty_before);
        }
    }
}

fn report_watch_recheck_error(
    ui: &AppWindow,
    shared: &Shared,
    error: &FileError,
    dirty_before: bool,
) {
    let path = shared
        .tabs
        .borrow()
        .path()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let message = match error {
        FileError::NotFound(_) if dirty_before => i18n::trf(
            "The file was deleted from disk: {path}. The current content remains in the tab; saving will recreate the file.",
            &[("path", path)],
        ),
        FileError::NotFound(_) => {
            i18n::trf("The file was deleted from disk: {path}", &[("path", path)])
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use chainnote::app::folder_tree::FolderTree;
    use chainnote::app::settings::Settings;

    #[test]
    fn safe_gate_defers_unfocused_modal_and_drag_states() {
        i_slint_backend_testing::init_no_event_loop();
        let shared = Shared::new(
            TabManager::new(),
            Settings::default(),
            FolderTree::default(),
            None,
        );
        let ui = AppWindow::new().expect("app window");

        assert!(window_is_foreground(&ui, &shared));
        assert!(external_apply_safe(&ui, &shared));

        shared.window_active.set(false);
        assert!(!window_is_foreground(&ui, &shared));
        shared.window_active.set(true);

        ui.set_unsaved_visible(true);
        assert!(!external_apply_safe(&ui, &shared));
        ui.set_unsaved_visible(false);

        ui.set_folder_name_visible(true);
        assert!(!external_apply_safe(&ui, &shared));
        ui.set_folder_name_visible(false);

        ui.set_context_menu_visible(true);
        assert!(!external_apply_safe(&ui, &shared));
        ui.set_context_menu_visible(false);

        ui.set_selection_drag_active(true);
        assert!(!external_apply_safe(&ui, &shared));
        ui.set_selection_drag_active(false);

        ui.set_folder_drag_active(true);
        assert!(!external_apply_safe(&ui, &shared));
        ui.set_folder_drag_active(false);

        assert!(external_apply_safe(&ui, &shared));
    }

    #[test]
    fn dirty_watch_event_opens_existing_reload_prompt_without_replacing_text() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.md");
        std::fs::write(&path, "disk\n").unwrap();
        let mut manager = TabManager::new();
        manager.open_in_new_tab(&path).unwrap();
        manager
            .active_mut()
            .on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);
        let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
        {
            let mut state = shared.external_watch.borrow_mut();
            state.watched_path = Some(path.clone());
            state.generation = 7;
            state.debounce_token = 11;
            state.pending = true;
        }
        let ui = AppWindow::new().expect("app window");
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, "external\n").unwrap();

        apply_external_watch_recheck(&ui, &shared, 7, 11);

        assert!(external_prompt_active(&shared));
        assert!(ui.get_external_visible());
        assert_eq!(shared.tabs.borrow().active().document().text(), "local\n");
        assert!(shared.tabs.borrow().active().is_dirty());
        assert!(
            !shared.tabs.borrow().active().error_message().is_some(),
            "a dirty conflict uses the reload prompt, not an error banner"
        );
    }
}
