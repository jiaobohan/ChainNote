//! M10.8 UI wiring checks.
//!
//! The Slint window cannot be instantiated in a headless test, so these tests
//! assert the stable property/callback names that connect the external-change
//! state machine to the dialog and the bridge.

#[test]
fn external_change_dialog_and_callbacks_are_wired() {
    let ui = include_str!("../ui/app-window.slint");
    for needle in [
        "in-out property <bool> external-visible: false;",
        "in-out property <string> external-title: \"\";",
        "callback external-primary();",
        "callback external-secondary();",
        "callback external-cancel();",
        "root.external-primary();",
        "root.external-secondary();",
        "root.external-cancel();",
        "external-focus := FocusScope",
    ] {
        assert!(ui.contains(needle), "missing UI wiring: {needle}");
    }

    let bridge = include_str!("../src/ui_bridge/mod.rs");
    for needle in [
        "fn prepare_active_disk",
        "fn show_reload_prompt",
        "fn show_save_prompt",
        "fn reload_active_from_disk",
        "ExternalPromptMode::PendingSave",
        "ExternalPromptMode::CloseSave",
        "save_active_force",
        "close_save_force",
    ] {
        assert!(bridge.contains(needle), "missing bridge wiring: {needle}");
    }

    let controller = include_str!("../src/app/editor_controller.rs");
    for needle in [
        "pub fn check_external_change",
        "pub fn reload_from_disk",
        "pub fn keep_local_changes",
        "pub fn save_force",
        "SaveError::ExternalChange",
    ] {
        assert!(
            controller.contains(needle),
            "missing controller wiring: {needle}"
        );
    }

    let tabs = include_str!("../src/app/tab_manager.rs");
    for needle in [
        "pub fn save_active_force",
        "pub fn close_save_force",
        "CloseStep::ExternalChange",
    ] {
        assert!(tabs.contains(needle), "missing tab wiring: {needle}");
    }
}
