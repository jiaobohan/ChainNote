//! Tab lifecycle, tab strip model and tab context menu.

use super::*;
/// Visible fields that require replacing the tab model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TabEntryKey {
    title: String,
    dirty: bool,
    active: bool,
    locked: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollTarget {
    Top,
    Caret,
    /// Keep the current viewport instead of resetting to the top.
    KeepViewport,
}
pub(crate) fn request_window_close(ui: &AppWindow, shared: &Shared) -> bool {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return false;
    }
    dismiss_tab_menu(ui, shared);
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close(CloseScope::Window);
    handle_close_step(ui, shared, step)
}
pub(crate) fn request_close_active_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    let id = shared.tabs.borrow().active_id();
    request_close_tab_id(ui, shared, id);
}
pub(crate) fn request_close_tab_id(ui: &AppWindow, shared: &Shared, id: TabId) {
    if shared.tabs.borrow().is_closing() || external_prompt_active(shared) {
        return;
    }
    dismiss_tab_menu(ui, shared);
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close(CloseScope::Tab(id));
    handle_close_step(ui, shared, step);
}
/// Apply a close-flow step. Returns `true` only when the window should hide.
pub(crate) fn handle_close_step(ui: &AppWindow, shared: &Shared, step: CloseStep) -> bool {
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
pub(crate) fn cleanup_clean_tab_snapshots(shared: &Shared) {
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
/// Run a tab load without letting its per-tab layout snapshot change the
/// window-level sidebar controls. Folder and outline visibility are toggles
/// owned by the shell; switching, opening, reloading or closing a tab must
/// keep their rail buttons in the same state.
pub(crate) fn with_shell_layout(ui: &AppWindow, load: impl FnOnce()) {
    let outline_visible = ui.get_outline_visible();
    let folder_sidebar_visible = ui.get_folder_sidebar_visible();
    load();
    ui.set_outline_visible(outline_visible);
    ui.set_folder_sidebar_visible(folder_sidebar_visible);
}
pub(crate) fn load_active_tab_keep_layout(ui: &AppWindow, shared: &Shared) {
    with_shell_layout(ui, || load_active_tab(ui, shared));
}
/// Reload the active tab while keeping the current viewport. Used when the
/// same document is re-opened or refreshed instead of switching tabs.
pub(crate) fn reload_active_tab_keep_layout(ui: &AppWindow, shared: &Shared) {
    with_shell_layout(ui, || reload_active_tab_preserving_viewport(ui, shared));
}
/// Reload the active tab from changed disk content while keeping the current
/// viewport and leaving keyboard focus where it was. Used by the automatic
/// file watcher so an external edit never pulls focus out of the sidebar or a
/// search/dialog interaction.
pub(crate) fn reload_active_tab_keep_layout_without_focus(ui: &AppWindow, shared: &Shared) {
    with_shell_layout(ui, || {
        load_active_tab_with_viewport(ui, shared, true, false);
    });
}
pub(crate) fn new_tab(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn select_tab(ui: &AppWindow, shared: &Shared, index: i32) {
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
pub(crate) fn switch_tab(ui: &AppWindow, shared: &Shared, backwards: bool) {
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
pub(crate) fn load_active_tab(ui: &AppWindow, shared: &Shared) {
    load_active_tab_with_viewport(ui, shared, false, true);
}
/// Reload the active tab without resetting the editor to the top first.
///
/// Clicking the current file row, clicking the active tab or reloading a
/// changed file on disk must keep the reading position. Resetting
/// `content-y` to zero and restoring it from a 0 ms timer leaves a frame where
/// the scrollbar jumps upward and the viewport shakes.
pub(crate) fn reload_active_tab_preserving_viewport(ui: &AppWindow, shared: &Shared) {
    load_active_tab_with_viewport(ui, shared, true, true);
}
/// Refresh the editor after a close flow removed tabs.
///
/// When the closed tabs did not include the active document, its rows and
/// viewport are already current. Rebuilding through `ScrollTarget::Top`
/// resets `content-y` to zero before a deferred timer puts it back, which is
/// visible as viewport shake and an upward scrollbar jump. Keep the viewport
/// in that case; only a changed active document starts from its saved view.
pub(crate) fn reload_after_close(ui: &AppWindow, shared: &Shared) {
    let active_id = shared.tabs.borrow().active_id();
    if shared.displayed_tab_id.get() == Some(active_id) {
        reload_active_tab_keep_layout(ui, shared);
    } else {
        load_active_tab_keep_layout(ui, shared);
    }
}
pub(crate) fn load_active_tab_with_viewport(
    ui: &AppWindow,
    shared: &Shared,
    preserve_viewport: bool,
    focus_editor: bool,
) {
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
        load_window_with_focus(ui, shared, ScrollTarget::KeepViewport, focus_editor);
    } else if focus_editor {
        load_window(ui, shared, ScrollTarget::Top);
    } else {
        load_window_with_focus(ui, shared, ScrollTarget::Top, false);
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
        // A later navigation (search result, outline or anchor jump) claims
        // the viewport by bumping this generation. Without the guard the
        // deferred restore below would overwrite that jump after the new
        // layout has settled.
        let scroll_generation = shared.begin_scroll_restore();
        let shared_for_timer = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            if !shared_for_timer.scroll_restore_is_current(scroll_generation) {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_wysiwyg_scroll_y(scroll);
        });
    }
    refresh_tabs(ui, shared);
    refresh_ui_status(ui, shared);
}
pub(crate) fn refresh_tabs(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn keep_active_tab_visible(ui: &AppWindow, shared: &Shared, active: usize) {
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
pub(crate) fn unlocked_tab_index(active: usize, pinned_count: usize) -> Option<usize> {
    active.checked_sub(pinned_count)
}
/// Scroll offset that brings `active` into the tab viewport.
///
/// Returns `None` before the first layout pass: a zero/tiny viewport must not
/// be treated as 1 px, otherwise the initial multi-tab strip scrolls right and
/// hides the first active tab. `tabs-viewport-changed` retries after layout.
pub(crate) fn tab_scroll_target(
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
pub(crate) fn tab_wheel_target(
    delta: f32,
    current_scroll_x: f32,
    viewport: f32,
    content: f32,
) -> Option<f32> {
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
pub(crate) fn request_close_tab_index(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let id = shared.tabs.borrow().tabs().get(index).map(|tab| tab.id());
    if let Some(id) = id {
        request_close_tab_id(ui, shared, id);
    }
}
/// Open the tab context menu without switching the active document.
pub(crate) fn show_tab_menu(ui: &AppWindow, shared: &Shared, index: i32, x: f32, y: f32) {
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
pub(crate) fn dismiss_tab_menu(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn retarget_open_menu(ui: &AppWindow, shared: &Shared, x: f32, y: f32) {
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
pub(crate) fn take_tab_menu_target(ui: &AppWindow, shared: &Shared) -> Option<TabId> {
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
pub(crate) fn tab_rename_target(shared: &Shared, id: TabId) -> Option<(PathBuf, bool)> {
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
pub(crate) fn tab_menu_rename(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn tab_menu_toggle_lock(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn tab_menu_close(ui: &AppWindow, shared: &Shared) {
    let Some(id) = take_tab_menu_target(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if shared.tabs.borrow().is_closing() {
        return;
    }
    request_close_tab_id(ui, shared, id);
}
pub(crate) fn tab_menu_close_others(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn tab_menu_close_to_left(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn tab_menu_close_to_right(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn tab_menu_close_all(ui: &AppWindow, shared: &Shared) {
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
pub(crate) fn load_window(ui: &AppWindow, shared: &Shared, target: ScrollTarget) {
    load_window_with_focus(ui, shared, target, true);
}
pub(crate) fn load_window_with_focus(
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
