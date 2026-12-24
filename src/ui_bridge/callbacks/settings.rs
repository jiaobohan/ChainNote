//! Settings dialog, font metrics and font warning callbacks.

use super::*;

pub(crate) fn install_settings_callbacks(ui: &AppWindow, shared: &Shared) {
    ui.on_settings_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                open_settings(&ui, &shared);
            }
        }
    });

    ui.on_settings_apply_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                apply_settings_from_ui(&ui, &shared);
            }
        }
    });

    ui.on_settings_cancel_requested({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_settings_visible(false);
                ui.set_settings_language_menu_visible(false);
                ui.set_settings_error("".into());
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_settings_reset_requested({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                reset_settings_dialog(&ui);
            }
        }
    });

    ui.on_editor_metrics_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |measured| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            apply_measured_metrics(&ui, &shared, measured);
        }
    });

    ui.on_font_warning_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            shared.font_warning_dismissed.set(true);
            ui.set_font_warning_visible(false);
            ui.invoke_focus_editor();
        }
    });
}
