//! External change detection and reload/overwrite prompts.

use super::*;
/// What the external-file-change dialog will do on its primary action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExternalPromptMode {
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
pub(crate) struct ExternalPrompt {
    mode: ExternalPromptMode,
}
/// Whether an external-change dialog currently owns the interaction.
pub(crate) fn external_prompt_active(shared: &Shared) -> bool {
    shared.external_prompt.borrow().is_some()
}
/// Check the active document against its path before loading a tab.
///
/// A clean document is reloaded in place. A dirty document is returned so the
/// caller can show the reload/keep prompt after the tab content is visible.
/// Missing or unreadable files keep the current buffer and surface a banner;
/// the save guard still blocks an accidental overwrite later.
pub(crate) fn prepare_active_disk(shared: &Shared) -> Option<ExternalChange> {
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
/// Move focus into the external-change dialog after the current callback.
///
/// Callers often return focus to the editor after checking a tab; deferring
/// this one tick keeps the modal dialog's Escape/cancel handling reachable.
pub(crate) fn focus_external_after_prompt(ui: &AppWindow) {
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(0), move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_focus_external();
        }
    });
}
pub(crate) fn show_reload_prompt(ui: &AppWindow, shared: &Shared, _change: ExternalChange) {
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
pub(crate) fn show_save_prompt(ui: &AppWindow, shared: &Shared, mode: ExternalPromptMode) {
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
pub(crate) fn reload_active_from_disk(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn keep_local_active(shared: &Shared) {
    shared.tabs.borrow_mut().active_mut().keep_local_changes();
}
/// Force-save the active tab after the user confirmed overwriting. Returns
/// true on success so pending-action callers can continue.
pub(crate) fn save_active_force_with_ui(ui: &AppWindow, shared: &Shared) -> bool {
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
pub(crate) fn save_pending_as(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn resolve_external_primary(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn resolve_external_secondary(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn resolve_external_cancel(ui: &AppWindow, shared: &Shared) {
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
