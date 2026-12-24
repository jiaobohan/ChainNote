//! Document open/save/save-as flows and unsaved-changes state machine.

use super::*;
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
pub(crate) fn perform_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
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
pub(crate) fn is_workspace_folder_note(shared: &Shared, path: &Path) -> bool {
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
pub(crate) fn folder_note_presence(shared: &Shared, path: &Path) -> Option<bool> {
    is_workspace_folder_note(shared, path).then(|| path.is_file())
}
pub(crate) fn refresh_workspace_if_folder_note_presence_changed(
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
pub(crate) fn ensure_image_document_path_with_picker(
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
pub(crate) fn save_as_current_with_picker(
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
pub(crate) fn choose_save_path(ui: &AppWindow, shared: &Shared) -> Option<PathBuf> {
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
pub(crate) fn show_unsaved(ui: &AppWindow, shared: &Shared, action: PendingAction) {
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
pub(crate) fn resolve_save(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn resolve_discard(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn resolve_cancel(ui: &AppWindow, shared: &Shared) {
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
/// Apply one manual display-encoding menu selection (0 = detected encoding).
pub(crate) fn apply_encoding_choice(ui: &AppWindow, shared: &Shared, option: i32) {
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
