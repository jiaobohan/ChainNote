//! M10.8 UI wiring checks.
//!
//! The Slint window cannot be instantiated in a headless test, so these tests
//! assert the stable property/callback names that connect the external-change
//! state machine to the dialog and the bridge.

mod ui_source;

#[test]
fn external_change_dialog_and_callbacks_are_wired() {
    let ui = crate::ui_source::window();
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

    let bridge = source_tree("src/ui_bridge");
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

fn source_tree(relative: &str) -> String {
    fn visit(dir: &std::path::Path, out: &mut String) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("source directory")
            .map(|entry| entry.expect("source entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push_str(&std::fs::read_to_string(&path).expect("source file"));
                out.push('\n');
            }
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let mut out = String::new();
    visit(&dir, &mut out);
    out
}
