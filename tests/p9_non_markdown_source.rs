//! P9: non-Markdown files open in Source by default, with Auto/Manual modes.

mod ui_source;

use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::app::recovery::{self, RecoverySnapshot};
use chainnote::app::session::{self, SessionDto, SessionTabDto, WindowBounds};
use chainnote::app::tab_manager::TabManager;

fn write_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

fn mode_after_open(path: &Path) -> ViewMode {
    let mut controller = EditorController::new();
    controller.open_path(path).unwrap();
    controller.view_mode()
}

#[test]
fn file_kind_chooses_the_default_mode() {
    let directory = tempfile::tempdir().unwrap();
    for name in [
        "note.md",
        "note.markdown",
        "note.mdown",
        "README.MD",
        "Notes.Markdown",
    ] {
        let path = write_file(&directory, name, "# heading\n");
        assert_eq!(mode_after_open(&path), ViewMode::Wysiwyg, "{name}");
    }
    for name in ["note.txt", "note.json", "README", "no-extension"] {
        let path = write_file(&directory, name, "plain\n");
        assert_eq!(mode_after_open(&path), ViewMode::Source, "{name}");
    }

    assert_eq!(EditorController::new().view_mode(), ViewMode::Wysiwyg);
}

#[test]
fn settings_switch_only_affects_later_opens() {
    let directory = tempfile::tempdir().unwrap();
    let markdown = write_file(&directory, "note.md", "text\n");
    let text = write_file(&directory, "note.txt", "text\n");

    let mut controller = EditorController::new();
    controller.open_path(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);

    // The setting is a default, not a command that flips open tabs.
    controller.set_source_for_non_markdown(false);
    assert_eq!(controller.view_mode(), ViewMode::Source);
    controller.open_path(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    controller.open_path(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);

    controller.set_source_for_non_markdown(true);
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    controller.open_path(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
}

#[test]
fn auto_mode_follows_markdown_kind_on_rename() {
    let directory = tempfile::tempdir().unwrap();
    let text = write_file(&directory, "note.txt", "text\n");

    let mut controller = EditorController::new();
    controller.open_path(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);

    controller.rename_path(directory.path().join("note.md"));
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    // Same kind: a rename inside Markdown formats must not move the viewport.
    controller.rename_path(directory.path().join("note.markdown"));
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);

    controller.rename_path(directory.path().join("note.json"));
    assert_eq!(controller.view_mode(), ViewMode::Source);

    controller.rename_path(directory.path().join("notes.md"));
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
}

#[test]
fn manual_mode_survives_kind_changes() {
    let directory = tempfile::tempdir().unwrap();
    let text = write_file(&directory, "note.txt", "text\n");
    let markdown = write_file(&directory, "note.md", "text\n");

    let mut controller = EditorController::new();
    controller.open_path(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
    controller.set_view_mode(ViewMode::Wysiwyg);
    assert!(controller.view_mode_is_manual());
    controller.rename_path(directory.path().join("renamed.md"));
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);

    // Explicitly choosing the default mode is still a manual choice.
    let mut controller = EditorController::new();
    controller.open_path(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    assert!(!controller.set_view_mode(ViewMode::Wysiwyg));
    assert!(controller.view_mode_is_manual());
    controller.rename_path(directory.path().join("renamed.txt"));
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);

    let mut controller = EditorController::new();
    controller.open_path(&text).unwrap();
    controller.set_view_mode(ViewMode::Source);
    controller.rename_path(directory.path().join("renamed.md"));
    assert_eq!(controller.view_mode(), ViewMode::Source);
}

#[test]
fn save_as_applies_the_default_to_untitled_and_auto_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let text = directory.path().join("untitled.txt");
    let markdown = directory.path().join("untitled.md");

    let mut controller = EditorController::new();
    controller.on_full_text_edited_with_cursor("plain\n".to_owned(), 6, 6);
    controller.save_as(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);

    let mut controller = EditorController::new();
    controller.on_full_text_edited_with_cursor("plain\n".to_owned(), 6, 6);
    controller.save_as(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);

    // A manual choice wins over the target extension.
    let mut controller = EditorController::new();
    controller.set_view_mode(ViewMode::Source);
    controller.on_full_text_edited_with_cursor("plain\n".to_owned(), 6, 6);
    controller.save_as(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
}

#[test]
fn auto_mode_follows_save_as_between_kinds() {
    let directory = tempfile::tempdir().unwrap();
    let markdown = write_file(&directory, "note.md", "text\n");
    let text = directory.path().join("export.txt");

    let mut controller = EditorController::new();
    controller.open_path(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    controller.save_as(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);

    // Re-saving inside the same kind keeps the mode.
    let other_text = directory.path().join("export.json");
    controller.save_as(&other_text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
}

#[test]
fn external_reload_keeps_auto_origin() {
    let directory = tempfile::tempdir().unwrap();
    let path = write_file(&directory, "note.txt", "one\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "two\n").unwrap();
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        chainnote::app::editor_controller::ReloadOutcome::Reloaded
    );
    assert_eq!(controller.view_mode(), ViewMode::Source);
    controller.rename_path(directory.path().join("note.md"));
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
}

#[test]
fn tab_manager_applies_defaults_and_keeps_manual_modes() {
    let directory = tempfile::tempdir().unwrap();
    let markdown = write_file(&directory, "note.md", "text\n");
    let text = write_file(&directory, "note.txt", "text\n");

    let mut manager = TabManager::with_source_for_non_markdown(true);
    let markdown_id = manager.open_in_new_tab(&markdown).unwrap();
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active().view_mode(), ViewMode::Wysiwyg);

    // Ctrl+O opens a new tab; the new file type wins there.
    let text_id = manager.open_in_new_tab(&text).unwrap();
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active().view_mode(), ViewMode::Source);

    // Switching back to the clean Markdown tab keeps its automatic mode.
    manager.activate_id(markdown_id);
    assert_eq!(manager.active().view_mode(), ViewMode::Wysiwyg);

    // Opening an already open path activates it without touching its mode.
    manager.active_mut().set_view_mode(ViewMode::Source);
    manager.activate_id(text_id);
    manager.active_mut().set_view_mode(ViewMode::Wysiwyg);

    assert_eq!(manager.open_in_new_tab(&markdown).unwrap(), markdown_id);
    assert_eq!(
        manager.active().view_mode(),
        ViewMode::Source,
        "the manual Markdown tab keeps its mode"
    );
    assert_eq!(manager.open_in_new_tab(&text).unwrap(), text_id);
    assert_eq!(
        manager.active().view_mode(),
        ViewMode::Wysiwyg,
        "the manual text tab keeps its mode"
    );

    // New tabs created after a settings change use the new default.
    let mut manager = TabManager::with_source_for_non_markdown(false);
    manager.open_in_new_tab(&text).unwrap();
    assert_eq!(manager.active().view_mode(), ViewMode::Wysiwyg);
}

#[test]
fn session_roundtrip_preserves_mode_and_origin() {
    let directory = tempfile::tempdir().unwrap();
    let text = write_file(&directory, "note.txt", "text\n");
    let markdown = write_file(&directory, "note.md", "text\n");

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&text).unwrap();
    manager.open_in_new_tab(&markdown).unwrap();
    // The Markdown tab gets an explicit Source choice.
    manager.active_mut().set_view_mode(ViewMode::Source);

    let dto = session::to_dto(&manager, WindowBounds::default());
    assert_eq!(dto.tabs[0].view_mode, "source");
    assert!(!dto.tabs[0].view_mode_manual);
    assert_eq!(dto.tabs[1].view_mode, "source");
    assert!(dto.tabs[1].view_mode_manual);

    let mut restored = session::restore_with_source_for_non_markdown(&dto, true).manager;
    assert_eq!(
        restored.tabs()[0].controller().view_mode(),
        ViewMode::Source
    );
    assert!(!restored.tabs()[0].controller().view_mode_is_manual());
    assert!(restored.tabs()[1].controller().view_mode_is_manual());

    // The restored auto tab still follows the file kind; the manual one does not.
    restored.activate(0);
    restored
        .active_mut()
        .rename_path(directory.path().join("renamed.md"));
    assert_eq!(restored.active().view_mode(), ViewMode::Wysiwyg);
    restored.activate(1);
    restored
        .active_mut()
        .rename_path(directory.path().join("renamed.txt"));
    assert_eq!(restored.active().view_mode(), ViewMode::Source);
}

#[test]
fn old_session_without_origin_defaults_to_auto() {
    let dto: SessionDto =
        serde_json::from_str(r#"{"version":1,"tabs":[{"path":"note.txt","view_mode":"source"}]}"#)
            .unwrap();
    assert!(!dto.tabs[0].view_mode_manual);

    let tab = SessionTabDto::default();
    assert!(!tab.view_mode_manual);
}

#[test]
fn recovery_snapshot_preserves_mode_and_origin() {
    let snapshot = RecoverySnapshot {
        view_mode: "source".to_owned(),
        view_mode_manual: true,
        ..Default::default()
    };
    let (mode, manual, _) = recovery::view_from_snapshot(&snapshot);
    assert_eq!(mode, ViewMode::Source);
    assert!(manual);

    let directory = tempfile::tempdir().unwrap();
    let path = write_file(&directory, "note.txt", "text\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&path).unwrap();
    manager.active_mut().set_view_mode(ViewMode::Wysiwyg);
    manager
        .active_mut()
        .on_full_text_edited_with_cursor("draft\n".to_owned(), 6, 6);
    let snapshot = recovery::snapshot_for_tab(&manager.tabs()[0]).expect("dirty tab snapshot");
    assert_eq!(snapshot.view_mode, "wysiwyg");
    assert!(snapshot.view_mode_manual);
}

#[test]
fn settings_and_startup_wiring_is_present() {
    let bridge = source_tree("src/ui_bridge");
    for needle in [
        "set_settings_source_for_non_markdown(settings.editor.source_for_non_markdown)",
        "set_settings_source_for_non_markdown(defaults.editor.source_for_non_markdown)",
        "source_for_non_markdown: ui.get_settings_source_for_non_markdown()",
        "set_source_for_non_markdown(settings.editor.source_for_non_markdown)",
        "restore_with_source_for_non_markdown",
        "TabManager::with_source_for_non_markdown(profile.editor.source_for_non_markdown)",
    ] {
        assert!(bridge.contains(needle), "ui_bridge is missing {needle}");
    }
    let window = crate::ui_source::window();
    assert!(
        window.contains("checked <=> root.settings-source-for-non-markdown;"),
        "settings dialog must bind the non-Markdown toggle"
    );
}

#[test]
fn path_changes_refresh_the_layout_after_an_auto_mode_switch() {
    let bridge = source_tree("src/ui_bridge");
    assert_eq!(
        bridge.matches("mode_before != mode_after").count(),
        3,
        "Save As, rename and move must refresh a Wysiwyg -> Source switch"
    );
    assert!(
        bridge
            .matches("wysiwyg::rebuild_preserving_source_anchor(ui, shared);")
            .count()
            >= 4,
        "the mode switch must rebuild through the source-anchor path"
    );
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
