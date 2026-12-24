//! Folder, children-panel and recent-folder UI callbacks.

use super::*;

pub(crate) fn install_folder_callbacks(ui: &AppWindow, shared: &Shared, ime_timer: &Rc<Timer>) {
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
}
