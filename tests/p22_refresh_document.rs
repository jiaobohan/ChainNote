//! P22: toolbar refresh reloads the active saved text document from disk.

mod ui_source;

use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::{
    ActionDecision, EditorController, PendingAction, ReloadOutcome, UnsavedChoice,
    UnsavedResolution, ViewMode,
};
use chainnote::app::file_service::FileError;

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const CONTROLLER: &str = include_str!("../src/app/editor_controller.rs");
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

fn temp_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn refresh_button_is_wired_next_to_save_and_translated() {
    let toolbar = crate::ui_source::file("regions/toolbar.slint");
    let save_icon = toolbar
        .find("icon: Icons.save;")
        .expect("save toolbar button");
    let refresh_icon = save_icon
        + toolbar[save_icon..]
            .find("icon: Icons.refresh;")
            .expect("refresh toolbar button after save");
    let between = &toolbar[save_icon..refresh_icon];
    assert!(
        between.contains("tooltip: @tr(\"Save document (Ctrl+S)\");"),
        "save button must stay directly before refresh"
    );
    assert!(
        between.contains("clicked => { root.save-requested(); }"),
        "save button wiring must stay immediately before refresh"
    );
    assert!(
        between.matches("icon: Icons.").count() == 1,
        "refresh button must be adjacent to the save button"
    );

    for needle in [
        "in-out property <bool> can-refresh-document: false;",
        "callback refresh-document-requested();",
        "icon: Icons.refresh;",
        "tooltip: @tr(\"Refresh document\");",
        "enabled: root.can-refresh-document;",
        "clicked => { root.refresh-document-requested(); }",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "missing UI hook: {needle}"
        );
    }
    for needle in [
        "ui.on_refresh_document_requested({",
        "fn refresh_active_document(",
        "request_action(ui, shared, PendingAction::Reload);",
        "PendingAction::Reload => i18n::tr(\"Reload\"),",
        "PendingAction::Reload => {",
        "reload_active_from_disk(ui, shared);",
        "ui.set_can_refresh_document(controller.can_refresh_document());",
        "ui.set_can_refresh_document(false);",
    ] {
        assert!(BRIDGE.contains(needle), "missing bridge hook: {needle}");
    }
    assert!(CONTROLLER.contains("pub fn can_refresh_document(&self) -> bool {"));

    let po = PO.replace("\r\n", "\n");
    assert!(po.contains("msgid \"Refresh document\"\nmsgstr \"刷新文档\""));
}

#[test]
fn clean_document_refresh_reloads_disk_content_and_preserves_view() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "first\nline\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert!(controller.set_view_mode(ViewMode::Source));
    controller.update_cursor(2, 2);

    // Same-length replacement immediately after the open; a clean refresh
    // must read the current disk bytes instead of only comparing metadata.
    fs::write(&path, "other\ncontent\n").unwrap();

    assert!(controller.can_refresh_document());
    assert_eq!(
        controller.request_action(PendingAction::Reload),
        ActionDecision::Proceed
    );
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Reloaded
    );
    assert_eq!(controller.document().text(), "other\ncontent\n");
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.is_dirty());
    assert_eq!(controller.cursor(), 2);
    assert!(!controller.can_undo());
}

#[test]
fn dirty_document_refresh_reuses_unsaved_decision_and_reloads_after_discard() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    assert_eq!(
        controller.request_action(PendingAction::Reload),
        ActionDecision::NeedsDecision
    );
    assert_eq!(controller.pending_action(), Some(PendingAction::Reload));

    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Cancel),
        UnsavedResolution::Cancelled
    );
    assert_eq!(controller.pending_action(), None);
    assert!(controller.is_dirty());
    assert_eq!(controller.document().text(), "local\n");

    assert_eq!(
        controller.request_action(PendingAction::Reload),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Discard),
        UnsavedResolution::Continue(PendingAction::Reload)
    );
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Reloaded
    );
    assert_eq!(controller.document().text(), "disk\n");
    assert!(!controller.is_dirty());
    assert!(!controller.can_undo());

    controller.on_full_text_edited_with_cursor("local2\n".to_owned(), 7, 7);
    assert_eq!(
        controller.request_action(PendingAction::Reload),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Save),
        UnsavedResolution::Continue(PendingAction::Reload)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "local2\n");
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Unchanged
    );
    assert_eq!(controller.document().text(), "local2\n");
    assert!(!controller.is_dirty());
}

#[test]
fn dirty_refresh_save_keeps_external_change_guard_before_reload() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    std::thread::sleep(std::time::Duration::from_millis(25));
    fs::write(&path, "external\n").unwrap();

    assert_eq!(
        controller.request_action(PendingAction::Reload),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Save),
        UnsavedResolution::ExternalChange
    );
    assert_eq!(controller.pending_action(), Some(PendingAction::Reload));
    assert_eq!(fs::read_to_string(&path).unwrap(), "external\n");

    controller.save_force().unwrap();
    assert_eq!(
        controller.take_pending_action(),
        Some(PendingAction::Reload)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "local\n");
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Unchanged
    );
    assert_eq!(controller.document().text(), "local\n");
    assert!(!controller.is_dirty());
}

#[test]
fn missing_file_refresh_keeps_buffer_and_reports_typed_error() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("unsaved\n".to_owned(), 8, 8);
    fs::remove_file(&path).unwrap();

    assert!(matches!(
        controller.reload_from_disk(),
        Err(FileError::NotFound(_))
    ));
    assert_eq!(controller.document().text(), "unsaved\n");
    assert!(controller.is_dirty());
}

#[test]
fn refresh_is_disabled_for_untitled_and_image_tabs_but_available_for_readonly_text() {
    let untitled = EditorController::new();
    assert!(!untitled.can_refresh_document());

    let directory = tempfile::tempdir().unwrap();
    let image = directory.path().join("picture.png");
    fs::write(&image, b"png").unwrap();
    let mut image_controller = EditorController::new();
    image_controller.open_path(&image).unwrap();
    assert!(image_controller.is_image());
    assert!(!image_controller.can_refresh_document());

    let saved = temp_file(&directory, "note.md", "text\n");
    let mut text_controller = EditorController::new();
    text_controller.open_path(&saved).unwrap();
    assert!(text_controller.can_refresh_document());

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join("gbk.md");
    let gbk = directory.path().join("gbk.md");
    fs::copy(fixture, &gbk).unwrap();
    let mut readonly_controller = EditorController::new();
    readonly_controller.open_path(&gbk).unwrap();
    assert!(readonly_controller.is_encoding_read_only());
    assert!(readonly_controller.can_refresh_document());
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
