//! Tab strip, tab context menu and recovery UI callbacks.

use super::*;

pub(crate) fn install_tabs_callbacks(ui: &AppWindow, shared: &Shared) {
    ui.on_new_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                new_tab(&ui, &shared);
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
}
