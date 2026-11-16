//! M10.7 folder documents and the bottom child panel.
//!
//! The feature is intentionally split: `app::folder_tree` owns the path
//! convention and direct-child query, `TabManager` owns the path-bound empty
//! document, and the Slint bridge only maps the active folder node to a
//! read-only DTO. These tests cover the shared pieces without requiring a GUI.

use std::fs;
use std::path::Path;

use chainnote::app::folder_tree::{FolderTree, folder_node_for_document, folder_note_path};
use chainnote::app::session::{self, WindowBounds};
use chainnote::app::settings::{self, FolderDisplayMode, Settings, WorkspaceSettings};
use chainnote::app::tab_manager::TabManager;

const WINDOW: &str = include_str!("../ui/app-window.slint");

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn row_index(tree: &FolderTree, name: &str) -> usize {
    tree.rows()
        .iter()
        .position(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing row {name}"))
}

#[test]
fn folder_document_opens_its_same_name_note_and_lists_direct_children() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    write(&folder.join("notes.md"), "# Notes\n");
    write(&folder.join("one.md"), "# One\n");
    write(&folder.join("nested/two.md"), "# Two\n");

    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    tree.set_document_mode(true);
    let index = row_index(&tree, "notes");
    let row = tree.row(index).unwrap();
    let note = folder_note_path(&folder).unwrap();
    assert_eq!(row.content_path.as_deref(), Some(note.as_path()));
    assert_eq!(
        folder_node_for_document(&note).as_deref(),
        Some(folder.as_path())
    );

    let children = tree.children_of(&folder).unwrap();
    assert_eq!(
        children
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["nested", "one.md"]
    );
    assert!(
        children.iter().all(|row| row.name != "notes.md"),
        "the folder's own note must not be one of its children"
    );
}

#[test]
fn folder_without_a_note_opens_a_virtual_document_and_save_creates_it() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("drafts");
    fs::create_dir_all(&folder).unwrap();
    write(&folder.join("child.md"), "child");

    let note = folder_note_path(&folder).unwrap();
    let mut manager = TabManager::new();
    manager.open_node_in_new_tab(&note, true).unwrap();
    assert!(!note.exists());
    assert_eq!(manager.document().text(), "");
    assert!(!manager.is_dirty());
    assert_eq!(manager.tab_title(), "drafts");
    assert_eq!(manager.title(), "drafts — ChainNote");

    manager.save_active().unwrap();
    assert!(note.is_file());
    assert_eq!(fs::read_to_string(&note).unwrap(), "");
}

#[test]
fn document_mode_roundtrips_through_settings_without_changing_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let settings = Settings {
        workspace: WorkspaceSettings {
            folder_display: FolderDisplayMode::Document,
        },
        ..Settings::default()
    };
    settings::save_to(&path, &settings).unwrap();
    let loaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(loaded.settings, settings);
    assert!(loaded.warnings.is_empty());

    let old = directory.path().join("old-config.json");
    fs::write(&old, br#"{"version": 1}"#).unwrap();
    let loaded = settings::load_from(&old).unwrap().unwrap();
    assert_eq!(
        loaded.settings.workspace.folder_display,
        FolderDisplayMode::Tree
    );
}

#[test]
fn a_missing_folder_note_session_restores_as_a_virtual_document() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir_all(&folder).unwrap();
    let note = folder_note_path(&folder).unwrap();
    let mut manager = TabManager::new();
    manager.open_node_in_new_tab(&note, true).unwrap();
    let dto = session::to_dto(&manager, WindowBounds::default());
    let restored = session::restore(&dto);
    assert!(restored.warnings.is_empty());
    assert_eq!(restored.manager.active().path(), Some(note.as_path()));
    assert_eq!(restored.manager.active().document().text(), "");
    assert!(!note.exists());
}

#[test]
fn folder_note_ui_hooks_are_wired() {
    for needle in [
        "export struct ChildEntry",
        "children-items",
        "children-panel-visible",
        "children-panel-available",
        "children-panel-toggle-requested",
        "children-panel-row-clicked",
        "preview: string",
        "entry.preview",
        "title-text := Text",
        "children-panel-title-width",
        "width: children-list-area.title-width;",
        "split-touch := TouchArea",
        "拖动调整标题/摘要宽度，双击恢复居中",
        "folder-document-mode",
        "folder-row-toggle-requested",
        "folder-root-open-requested",
        "settings-folder-display-mode",
        "text: \"文档节点\";",
        "text: \"当前文件没有子节点\";",
    ] {
        assert!(
            WINDOW.contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
}
