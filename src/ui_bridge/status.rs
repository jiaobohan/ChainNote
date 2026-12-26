//! Status bar, shell notices and error presentation.

use super::*;
pub(crate) fn set_status_words(ui: &AppWindow, stats: &analysis::TextStats) {
    ui.set_status_words(
        i18n::trf(
            "{words} words · about {minutes} min",
            &[
                ("words", stats.words.to_string()),
                ("minutes", stats.reading_minutes.to_string()),
            ],
        )
        .into(),
    );
}
pub(crate) fn refresh_ui_status(ui: &AppWindow, shared: &Shared) {
    let transient = shared.transient_error.borrow().clone();
    let (is_image, controller_error) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active().is_image(),
            tabs.active().error_message().is_some(),
        )
    };
    if controller_error {
        // A document error is newer than the shell notice and must take over.
        clear_transient_error(shared);
    }
    if is_image {
        refresh_image_status(
            ui,
            shared,
            if controller_error {
                None
            } else {
                transient.as_deref()
            },
        );
    } else {
        refresh_status(
            ui,
            shared,
            if controller_error {
                None
            } else {
                transient.as_deref()
            },
        );
    }
    ui.set_status_hint(
        shared
            .status_hint
            .borrow()
            .as_deref()
            .unwrap_or_default()
            .into(),
    );
    refresh_tabs(ui, shared);
    sync_outline_availability(ui, shared);
    sync_external_watch(shared);
}
/// Show a short status-bar hint without turning it into a document error.
/// Repeated calls replace the previous hint and restart the clear timer.
pub(crate) fn set_status_hint(ui: &AppWindow, shared: &Shared, message: impl Into<String>) {
    let generation = shared.status_hint_generation.get().wrapping_add(1);
    shared.status_hint_generation.set(generation);
    let message = message.into();
    *shared.status_hint.borrow_mut() = Some(message.clone());
    ui.set_status_hint(message.into());
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(2600), move || {
        if shared.status_hint_generation.get() != generation {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        shared.status_hint.borrow_mut().take();
        ui.set_status_hint("".into());
    });
}
/// Show a shell-level notice that is not owned by any document tab.
pub(crate) fn set_transient_error(ui: &AppWindow, shared: &Shared, message: impl Into<String>) {
    // The notice describes the action the user just attempted; a previous
    // document error must not shadow it.
    shared.tabs.borrow_mut().dismiss_error();
    *shared.transient_error.borrow_mut() = Some(message.into());
    refresh_ui_status(ui, shared);
}
pub(crate) fn clear_transient_error(shared: &Shared) {
    shared.transient_error.borrow_mut().take();
}
/// Dismiss both the shell notice and the active document error.
pub(crate) fn dismiss_all_errors(shared: &Shared) {
    clear_transient_error(shared);
    shared.status_hint.borrow_mut().take();
    shared.tabs.borrow_mut().dismiss_error();
}
/// A document error wins over a shell notice; `refresh_ui_status` clears the
/// notice whenever the active controller reports a newer error.
pub(crate) fn visible_error_message<'a>(
    transient: Option<&'a str>,
    controller: Option<&'a str>,
) -> Option<&'a str> {
    controller.or(transient)
}
pub(crate) fn refresh_status(ui: &AppWindow, shared: &Shared, transient_error: Option<&str>) {
    let tabs = shared.tabs.borrow();
    let controller = tabs.active();
    if controller.selection().is_empty() {
        ui.set_context_menu_visible(false);
    }
    let status = controller.status();
    ui.set_window_title(controller.title().into());
    ui.set_status_path(status.path_label.into());
    ui.set_status_position(
        i18n::trf(
            "Ln {line}, Col {column}",
            &[
                ("line", status.line.to_string()),
                ("column", status.column.to_string()),
            ],
        )
        .into(),
    );
    ui.set_status_selection(
        i18n::trf(
            "Sel {count}",
            &[("count", status.selection_chars.to_string())],
        )
        .into(),
    );
    ui.set_status_chars(
        i18n::trf("{count} chars", &[("count", status.char_count.to_string())]).into(),
    );
    ui.set_status_encoding(status.encoding.into());
    let encoding_switchable = controller.is_encoding_switchable();
    ui.set_encoding_switchable(encoding_switchable);
    ui.set_encoding_manual(controller.is_display_encoding_manual());
    ui.set_encoding_detected(controller.document().source_encoding().label().into());
    if encoding_switchable {
        let current = if controller.is_display_encoding_manual() {
            SourceEncoding::display_encodings()
                .iter()
                .position(|encoding| *encoding == controller.display_encoding())
                .map_or(0, |index| index as i32 + 1)
        } else {
            0
        };
        ui.set_encoding_current(current);
    } else {
        ui.set_encoding_current(0);
        ui.set_encoding_menu_visible(false);
    }
    ui.set_status_line_ending(status.line_ending.into());
    ui.set_can_undo(controller.can_undo());
    ui.set_can_redo(controller.can_redo());
    ui.set_can_refresh_document(controller.can_refresh_document());
    ui.set_read_only(controller.is_read_only());
    ui.set_encoding_read_only(controller.is_encoding_read_only());
    ui.set_search_count(controller.search_status().label().into());
    ui.set_status_dirty(
        if status.dirty {
            i18n::tr("Modified")
        } else {
            i18n::tr("Saved")
        }
        .into(),
    );
    match visible_error_message(transient_error, controller.error_message()) {
        Some(message) => {
            ui.set_error_message(message.into());
            ui.set_error_visible(true);
        }
        None => {
            ui.set_error_message("".into());
            ui.set_error_visible(false);
        }
    }
}
