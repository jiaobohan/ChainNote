//! P1 local Markdown link navigation tests.

mod ui_source;

use std::fs;
use std::path::PathBuf;

use chainnote::app::editor_controller::EditorController;
use chainnote::app::link_service::{
    LinkError, is_supported_local_link, prepare_local_link_destination, resolve_local_link,
};
use chainnote::app::tab_manager::TabManager;
use chainnote::core::markdown::{LinkKind, classify_link};

fn write_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn parser_classifies_relative_paths_as_local_targets() {
    let target = classify_link("../notes/a.md#heading").expect("local target");
    assert_eq!(target.kind, LinkKind::Local);
    assert_eq!(
        target.destination.as_ref(),
        "../notes/a.md#heading",
        "the parser keeps the fragment for P2"
    );
    assert!(classify_link("javascript:alert(1)").is_none());
    let anchor = classify_link("#heading").expect("anchor target");
    assert_eq!(anchor.kind, LinkKind::Anchor);
    assert_eq!(anchor.fragment.as_deref(), Some("heading"));
    assert!(classify_link("file:///C:/a.md").is_none());
}

#[test]
fn relative_links_open_the_markdown_target_once() {
    let directory = tempfile::tempdir().expect("tempdir");
    let first = write_file(&directory, "notes/first.md", "# first\n");
    let second = write_file(&directory, "notes/second.md", "# second\n");

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&first).expect("first tab");
    manager.open_in_new_tab(&second).expect("second tab");
    assert_eq!(manager.tab_count(), 2);

    let resolved = resolve_local_link(Some(&second), "first.md").expect("resolve");
    manager
        .open_in_new_tab(&resolved.path)
        .expect("activate first");

    assert_eq!(manager.tab_count(), 2, "existing target is not duplicated");
    assert_eq!(manager.path(), Some(first.as_path()));
}

#[test]
fn unsaved_documents_and_existing_non_markdown_targets_are_handled() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = write_file(&directory, "doc.md", "");
    let text = write_file(&directory, "notes.txt", "text");

    assert!(matches!(
        resolve_local_link(None, "other.md"),
        Err(LinkError::NoDocumentPath)
    ));
    assert_eq!(
        resolve_local_link(Some(&document), "notes.txt")
            .expect("text file")
            .path,
        chainnote::app::platform::paths::storage_path(&text)
    );
    assert_eq!(
        resolve_local_link(Some(&document), text.to_string_lossy().as_ref())
            .expect("absolute text file")
            .path,
        chainnote::app::platform::paths::storage_path(&text)
    );
}

#[test]
fn controller_inserts_local_links_as_bare_destinations() {
    let mut controller = EditorController::new();
    let source = "see text";
    assert!(controller.on_full_text_edited_with_cursor(source.to_owned(), 8, 4));
    assert!(controller.apply_link("text", "notes/a b.md"));
    assert_eq!(controller.document().text(), "see [text](notes/a%20b.md)");

    let linked = controller.document().text().to_owned();
    assert!(!controller.apply_link("x", "notes/a.txt"));
    assert_eq!(controller.document().text(), linked);
    assert!(
        controller
            .error_message()
            .is_some_and(|message| message.contains("file") || message.contains("文件"))
    );
}

#[test]
fn link_dialog_destinations_are_bare_markdown_paths() {
    assert_eq!(
        prepare_local_link_destination("notes/a b.md").expect("space"),
        "notes/a%20b.md"
    );
    assert!(is_supported_local_link("notes/a.md"));
    assert!(!is_supported_local_link("notes/a.txt"));
    assert!(prepare_local_link_destination("notes/a.txt").is_err());
}

#[test]
fn only_existing_regular_markdown_files_are_opened() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = write_file(&directory, "doc.md", "");
    let folder = directory.path().join("folder.md");
    fs::create_dir(&folder).unwrap();

    assert!(matches!(
        resolve_local_link(Some(&document), "missing.md"),
        Err(LinkError::Missing(_))
    ));
    assert!(matches!(
        resolve_local_link(Some(&document), "folder.md"),
        Err(LinkError::Missing(path)) if path.ends_with(".folder.md.md")
    ));
    assert!(matches!(
        resolve_local_link(Some(&document), "file:///C:/a.md"),
        Err(LinkError::UnsupportedPath)
    ));
}

#[test]
fn ui_bridge_routes_local_links_without_the_external_confirmation() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
    assert!(BRIDGE.contains("LinkKind::External =>"));
    assert!(BRIDGE.contains("request_link(&target.destination)"));
    assert!(BRIDGE.contains("LinkKind::Local =>"));
    assert!(BRIDGE.contains("LinkKind::Anchor =>"));
    assert!(BRIDGE.contains("link_service::resolve_target"));
    assert!(BRIDGE.contains("super::open_node_path_at"));
}

#[test]
fn middle_click_is_wired_to_link_opening() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
    static MOD: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));

    assert!(crate::ui_source::window().contains("callback row-middle-clicked(int, length);"));
    assert!(crate::ui_source::window().contains("event.button == PointerEventButton.middle"));
    assert!(crate::ui_source::window().contains("root.row-middle-clicked(index, content-x);"));
    assert!(BRIDGE.contains("pub(crate) fn handle_row_middle_click"));
    assert!(BRIDGE.contains("if link_at(offset).is_none()"));
    assert!(BRIDGE.contains("open_link(ui, shared, &target);"));
    assert!(MOD.contains("ui.on_row_middle_clicked"));
    assert!(MOD.contains("wysiwyg::handle_row_middle_click"));
}

#[test]
fn link_underline_is_drawn_for_rows_and_table_cells() {
    assert!(crate::ui_source::window().contains("link-segments: [RichStrike]"));
    assert!(crate::ui_source::window().contains("link-offset: length"));
    assert!(crate::ui_source::window().contains("for link in row.link-segments"));
    assert!(crate::ui_source::window().contains("for link in cell.link-segments"));
    assert!(crate::ui_source::window().contains("row.link-offset"));
}

#[test]
fn opened_paths_are_stable_across_relative_spellings() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = write_file(&directory, "notes/doc.md", "");
    let target = write_file(&directory, "shared.md", "");

    let resolved = resolve_local_link(Some(&document), "../shared.md").expect("resolve");
    assert_eq!(
        resolved.path,
        chainnote::app::platform::paths::storage_path(&target)
    );
    assert!(
        !resolved.path.to_string_lossy().contains(".."),
        "lexical normalization keeps display paths clean: {}",
        resolved.path.display()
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
