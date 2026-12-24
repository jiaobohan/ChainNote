//! M10.7 folder documents and the child nodes panel.
//!
//! The feature is intentionally split: `app::folder_tree` owns the path
//! convention and direct-child query, `TabManager` owns the path-bound empty
//! document, and the Slint bridge only maps the active folder node to a
//! read-only DTO. These tests cover the shared pieces without requiring a GUI.

use std::fs;
use std::path::Path;

use chainnote::app::folder_tree::{FolderTree, folder_node_for_document, folder_note_path};
use chainnote::app::platform::paths;
use chainnote::app::session::{self, SessionDto, WindowBounds};
use chainnote::app::settings::{self, FolderDisplayMode, Settings, WorkspaceSettings};
use chainnote::app::tab_manager::TabManager;

const WINDOW: &str = include_str!("../ui/app-window.slint");
const CONTROLS: &str = include_str!("../ui/controls.slint");
static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const RUST_I18N: &str = include_str!("../src/app/i18n.rs");

fn icon_path(name: &str) -> String {
    let prefix = format!("out property <string> {name}: \"");
    CONTROLS
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .and_then(|value| value.strip_suffix("\";"))
        .unwrap_or_else(|| panic!("controls.slint is missing icon {name}"))
        .to_owned()
}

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
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let folder = root.join("notes");
    write(&folder.join(".notes.md"), "# Notes\n");
    write(&folder.join("one.md"), "# One\n");
    write(&folder.join("nested/two.md"), "# Two\n");

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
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
        children.iter().all(|row| row.name != ".notes.md"),
        "the folder's own note must not be one of its children"
    );
}

#[test]
fn hidden_folder_note_is_skipped_in_tree_and_document_modes() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    write(&folder.join(".notes.md"), "# Notes\n");
    write(&folder.join(".draft.md"), "# Draft\n");
    write(&folder.join("one.md"), "# One\n");

    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    assert_eq!(
        tree.rows()
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["notes"]
    );
    // Only the folder's own reserved note is hidden; other dot-prefixed notes
    // are ordinary children.
    assert_eq!(
        tree.children_of(&folder)
            .unwrap()
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        [".draft.md", "one.md"]
    );

    tree.set_document_mode(true);
    assert_eq!(
        tree.rows()
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["notes"]
    );
    assert_eq!(folder_note_path(&folder), Some(folder.join(".notes.md")));
}

#[test]
fn folder_without_a_note_stays_virtual_when_saved_without_content() {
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
    assert!(!note.exists(), "an empty save must leave the note absent");
    assert!(!manager.is_dirty());
    assert_eq!(manager.path(), Some(note.as_path()));
}

#[test]
fn saving_blank_text_removes_an_existing_folder_note() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("drafts");
    fs::create_dir_all(&folder).unwrap();
    let note = folder_note_path(&folder).unwrap();
    write(&note, "# Drafts\n");

    let mut manager = TabManager::new();
    manager.open_node_in_new_tab(&note, true).unwrap();
    manager.on_full_text_edited_with_cursor(" \n\t".to_owned(), 3, 3);
    manager.save_active().unwrap();

    assert!(!note.exists(), "blank text must remove the hidden note");
    assert!(!manager.is_dirty());
    assert_eq!(manager.path(), Some(note.as_path()));
    assert_eq!(manager.document().text(), " \n\t");
    assert!(manager.recent_files().is_empty());
}

#[test]
fn document_mode_roundtrips_through_settings_and_is_the_default() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let settings = Settings {
        workspace: WorkspaceSettings {
            folder_display: FolderDisplayMode::Document,
            ..WorkspaceSettings::default()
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
        FolderDisplayMode::Document
    );
    assert!(!loaded.settings.workspace.reveal_active_on_tab_switch);
    assert!(!loaded.settings.workspace.show_folder_notes);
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
fn child_nodes_panel_preference_roundtrips_through_the_session() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir_all(&folder).unwrap();
    let note = folder_note_path(&folder).unwrap();
    let mut manager = TabManager::new();
    manager.open_node_in_new_tab(&note, true).unwrap();

    let dto = session::to_dto_with_workspace(
        &manager,
        WindowBounds::default(),
        Some(directory.path()),
        true,
        true,
    );
    assert!(dto.children_panel_enabled);

    let restored = session::restore(&dto);
    assert!(restored.warnings.is_empty());
    assert!(restored.children_panel_enabled);

    // Sessions written before the preference existed keep the panel closed.
    let legacy: SessionDto = serde_json::from_str(r#"{"version": 1}"#).unwrap();
    assert!(!legacy.children_panel_enabled);
}

#[test]
fn folder_note_ui_hooks_are_wired() {
    for needle in [
        "export struct ChildEntry",
        "file-name: string,",
        "accessible-label: entry.file-name",
        "children-items",
        "children-panel-visible",
        "children-panel-available",
        "children-panel-toggle-requested",
        "children-panel-create-requested",
        "children-panel-can-create",
        "children-panel-row-clicked",
        "children-panel-total",
        "callback children-load-more-requested();",
        "root.children-load-more-requested();",
        "preview: string",
        "entry.preview",
        "title-text := Text",
        "children-panel-title-width",
        "width: children-list-area.title-width;",
        "split-touch := TouchArea",
        "Drag to resize the title/summary; double-click to recenter",
        "folder-document-mode",
        "folder-row-toggle-requested",
        "folder-root-open-requested",
        "settings-node-mode",
        "in-out property <bool> settings-node-mode: true;",
        "label: @tr(\"Node mode\");",
        "checked <=> root.settings-node-mode;",
        "settings-show-folder-notes",
        "@tr(\"This file has no child nodes\")",
        "children-panel-loading",
        "@tr(\"Loading…\")",
        "icon: Icons.child-nodes;",
    ] {
        assert!(
            WINDOW.contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
}

#[test]
fn child_nodes_toggle_lives_in_the_activity_rail_with_a_distinct_icon() {
    let rail = WINDOW
        .find("activity-rail := Rectangle")
        .expect("activity rail");
    let rail_end = rail
        + WINDOW[rail..]
            .find("folder-pane := Rectangle")
            .expect("folder pane after the activity rail");
    let rail_source = &WINDOW[rail..rail_end];
    assert!(rail_source.contains("icon: Icons.child-nodes;"));
    assert!(rail_source.contains("children-panel-toggle-requested"));

    let folder = WINDOW
        .find("folder-pane := Rectangle")
        .expect("folder pane");
    let folder_end = folder
        + WINDOW[folder..]
            .find("folder-drag := Rectangle")
            .expect("folder drag handle after the folder pane");
    assert!(
        !WINDOW[folder..folder_end].contains("children-panel-toggle-requested"),
        "the child-node toggle must not live inside the file-structure pane"
    );

    let child_nodes = icon_path("child-nodes");
    assert_ne!(child_nodes, icon_path("outline"));
    assert_ne!(child_nodes, icon_path("list"));
    assert_ne!(child_nodes, icon_path("file-tree"));
}

#[test]
fn child_nodes_panel_shares_the_right_sidebar_with_the_outline() {
    let child_start = WINDOW
        .find("// M10.7 child nodes panel.")
        .expect("child nodes panel block");
    let child_end = child_start
        + WINDOW[child_start..]
            .find("// Drag the split between")
            .expect("child nodes panel end");
    let child = &WINDOW[child_start..child_end];

    for needle in [
        "x: root.width - root.outline-width;",
        "y: root.side-panel-height - root.children-panel-effective-height;",
        "width: root.outline-width;",
        "height: root.children-panel-effective-height;",
    ] {
        assert!(
            child.contains(needle),
            "the child nodes panel must use the shared right sidebar: {needle}"
        );
    }
    assert!(
        !child.contains("parent.height - root.children-panel-effective-height"),
        "the child nodes panel must not stay anchored to the editor column"
    );

    for needle in [
        "property <bool> right-panel-visible: root.outline-visible || root.children-panel-visible;",
        "property <length> outline-offset: root.right-panel-visible ? root.outline-width + 5px : 0px;",
        "property <length> outline-pane-height:",
        "height: root.outline-pane-height;",
        "root.outline-visible && root.children-panel-visible : Rectangle",
        "root.children-panel-drag-start-height = root.children-panel-effective-height;",
        "max(120px, root.side-panel-height - 120px)",
        "double-clicked => { root.children-panel-height = 0px; }",
    ] {
        assert!(
            WINDOW.contains(needle),
            "the shared right sidebar is missing {needle}"
        );
    }
}

#[test]
fn child_nodes_panel_title_does_not_repeat_the_node_name() {
    assert!(
        BRIDGE.contains("i18n::tr(\"Child nodes\").to_owned()"),
        "the child nodes panel title must be a fixed label"
    );
    assert!(
        !BRIDGE.contains("{title} · child nodes"),
        "the child nodes panel title must not include the active node name"
    );
    assert!(
        RUST_I18N.contains("\"Child nodes\" => \"子节点\""),
        "the fixed child nodes label needs a zh_CN translation"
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
