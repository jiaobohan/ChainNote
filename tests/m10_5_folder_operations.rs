//! M10.5 folder context-menu operations: file creation/rename, tab path
//! rebasing and clean-tab cleanup after a delete. Recycle-bin calls are covered
//! by the Windows GUI script; these tests never touch the user's trash.

mod ui_source;

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::platform::paths;
use chainnote::app::tab_manager::{CloseScope, TabManager};

fn write(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, "# Note\n").unwrap();
}

#[test]
fn creating_and_renaming_a_note_is_visible_in_the_tree() {
    let directory = tempfile::tempdir().unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();

    let note = file_ops::create_file(directory.path(), "draft").unwrap();
    assert_eq!(note.file_name().unwrap(), "draft.md");
    tree.refresh().unwrap();
    assert!(tree.rows().iter().any(|row| row.name == "draft.md"));

    let renamed = file_ops::rename(&note, "final.md").unwrap();
    tree.refresh().unwrap();
    assert!(tree.rows().iter().any(|row| row.name == "final.md"));
    assert!(!tree.rows().iter().any(|row| row.name == "draft.md"));
    assert_eq!(fs::read_to_string(renamed).unwrap(), "");
}

#[test]
fn refreshing_after_a_delete_drops_the_removed_row() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("gone.md");
    write(&note);
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    assert!(tree.rows().iter().any(|row| row.name == "gone.md"));

    fs::remove_file(&note).unwrap();
    tree.refresh().unwrap();
    assert!(!tree.rows().iter().any(|row| row.name == "gone.md"));
}

#[test]
fn a_new_folder_and_note_expand_the_selected_directory() {
    let directory = tempfile::tempdir().unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let folder = file_ops::create_folder(directory.path(), "notes").unwrap();
    let note = file_ops::create_file(&folder, "one").unwrap();

    tree.refresh().unwrap();
    assert!(!tree.rows().iter().any(|row| row.name == "one.md"));
    tree.reveal(&note);
    tree.refresh().unwrap();
    let rows = tree.rows();
    let folder_row = rows.iter().find(|row| row.name == "notes").unwrap();
    assert!(folder_row.expanded);
    assert!(rows.iter().any(|row| row.name == "one.md"));
}

#[test]
fn renaming_a_folder_rebases_open_tabs_and_recent_files() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("drafts/one.md");
    write(&note);

    let mut tabs = TabManager::new();
    tabs.open_in_new_tab(&note).unwrap();
    tabs.active_mut()
        .replace_source_range(0..0, "unsaved ", 8, 8);
    assert!(tabs.active().is_dirty());

    let old_folder = directory.path().join("drafts");
    let new_folder = file_ops::rename(&old_folder, "notes").unwrap();
    tabs.rename_paths(&old_folder, &new_folder);

    let expected = new_folder.join("one.md");
    assert_eq!(tabs.active().path(), Some(expected.as_path()));
    assert!(tabs.active().is_dirty());
    assert_eq!(tabs.recent_files(), std::slice::from_ref(&expected));
    assert_eq!(
        tabs.active().document().text(),
        "unsaved # Note\n",
        "renaming only changes the path"
    );
}

#[test]
fn deleting_a_folder_removes_clean_tabs_but_keeps_other_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let inside = directory.path().join("workspace/inside.md");
    let recent_only = directory.path().join("workspace/recent.md");
    let outside = directory.path().join("outside.md");
    write(&inside);
    write(&recent_only);
    write(&outside);

    let mut tabs = TabManager::new();
    let inside_id = tabs.open_in_new_tab(&inside).unwrap();
    let recent_id = tabs.open_in_new_tab(&recent_only).unwrap();
    assert!(matches!(
        tabs.begin_close(CloseScope::Tab(recent_id)),
        chainnote::app::tab_manager::CloseStep::Done(CloseScope::Tab(_))
    ));
    assert!(tabs.recent_files().iter().any(|path| path == &recent_only));
    let outside_id = tabs.open_in_new_tab(&outside).unwrap();
    assert_eq!(tabs.active_id(), outside_id);

    let removed = tabs
        .remove_clean_tabs_under(&directory.path().join("workspace"))
        .unwrap();
    assert_eq!(removed, vec![inside_id]);
    assert_eq!(tabs.tab_count(), 1);
    assert_eq!(tabs.active_id(), outside_id);
    assert!(!tabs.recent_files().iter().any(|path| path == &inside));
    assert!(!tabs.recent_files().iter().any(|path| path == &recent_only));
    assert!(tabs.recent_files().iter().any(|path| path == &outside));
}

#[test]
fn a_dirty_tab_blocks_removing_its_folder() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("workspace/note.md");
    write(&note);

    let mut tabs = TabManager::new();
    tabs.open_in_new_tab(&note).unwrap();
    tabs.active_mut().replace_source_range(0..0, "x", 1, 1);

    let result = tabs.remove_clean_tabs_under(&directory.path().join("workspace"));
    assert_eq!(result, Err(vec![note.clone()]));
    assert_eq!(tabs.tab_count(), 1);
    assert_eq!(tabs.active().path(), Some(note.as_path()));
}

#[test]
fn rebasing_expanded_folders_keeps_nested_folders_open() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("drafts").join("deep").join("one.md");
    write(&note);

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.reveal(&note);
    tree.refresh().unwrap();
    assert!(
        tree.rows()
            .iter()
            .any(|row| row.name == "one.md" && row.depth == 2)
    );

    let old_folder = root.join("drafts");
    let new_folder = file_ops::rename(&old_folder, "notes").unwrap();
    tree.rebase_expanded(&old_folder, &new_folder);
    tree.refresh().unwrap();
    let rows = tree.rows();
    assert!(rows.iter().any(|row| row.name == "notes" && row.expanded));
    assert!(rows.iter().any(|row| row.name == "deep" && row.expanded));
    assert!(
        rows.iter()
            .any(|row| row.name == "one.md" && row.depth == 2)
    );
}

#[test]
fn folder_context_menu_ui_hooks_stay_wired() {
    for needle in [
        "export struct FolderEntry",
        "context: bool,",
        "folder-row-context-menu-requested",
        "folder-empty-context-menu-requested",
        "folder-menu-on-file",
        "folder-menu-on-dir",
        "folder-menu-on-node",
        "folder-menu-on-root",
        "folder-context-open-external",
        "@tr(\"Open\")",
        "folder-context-reveal",
        "folder-context-copy-path",
        "folder-context-copy-relative-path",
        "folder-context-new-file",
        "folder-context-new-child",
        "folder-context-new-sibling",
        "folder-menu-can-create-child",
        "@tr(\"New child node…\")",
        "@tr(\"New sibling node…\")",
        "folder-context-new-folder",
        "folder-context-rename",
        "folder-context-delete",
        "folder-context-close-tab",
        "folder-name-visible",
        "folder-name-kind",
        "folder-name-subtitle",
        "folder-name-location",
        "folder-name-hint",
        "folder-name-suffix",
        "folder-name-error",
        "@tr(\"Location\")",
        "@tr(\"Esc to cancel\")",
        "Icons.alert-circle",
        "folder-delete-visible",
        "folder-delete-error",
        "text: @tr(\"Delete\");",
        "focus-folder-menu",
        "focus-folder-name",
        "focus-folder-delete",
        "entry.context",
        "Icons.external-link",
        "Icons.pencil",
        "Icons.trash",
        "Icons.folder-plus",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
}

#[test]
fn file_and_folder_rows_share_one_node_menu() {
    let start = crate::ui_source::window()
        .find("folder-menu-content := VerticalLayout")
        .expect("folder menu content");
    let end = start
        + crate::ui_source::window()[start..]
            .find("if root.folder-menu-on-root")
            .expect("root menu after node menu");
    let node_menu = &crate::ui_source::window()[start..end];
    assert!(node_menu.contains("root.folder-menu-on-node"));
    assert!(!node_menu.contains("root.folder-menu-on-file"));
    assert!(!node_menu.contains("root.folder-menu-on-dir"));
    for needle in [
        "folder-context-open",
        "folder-context-new-child",
        "folder-context-new-sibling",
        "folder-context-open-external",
        "folder-context-reveal",
        "folder-context-copy-path",
        "folder-context-copy-relative-path",
        "folder-context-refresh",
        "folder-context-rename",
        "folder-context-delete",
        "folder-context-close-tab",
    ] {
        assert!(node_menu.contains(needle), "node menu is missing {needle}");
    }
}

#[test]
fn blank_area_menu_matches_the_node_menu_actions() {
    let start = crate::ui_source::window()
        .find("if root.folder-menu-on-root")
        .expect("root menu");
    let node_menu = &crate::ui_source::window()[start..];
    for needle in [
        "folder-context-open",
        "folder-context-new-child",
        "folder-context-open-external",
        "folder-context-reveal",
        "folder-context-copy-path",
        "folder-context-copy-relative-path",
        "folder-context-refresh",
        "folder-context-close-tab",
    ] {
        assert!(
            node_menu.contains(needle),
            "blank-area menu is missing {needle}"
        );
    }
    assert!(!node_menu.contains("folder-context-new-file"));
    assert!(!node_menu.contains("folder-context-new-folder"));
    assert!(!node_menu.contains("folder-context-new-sibling"));
    assert!(!node_menu.contains("folder-context-close-folder"));
    assert!(!node_menu.contains("folder-context-rename"));
    assert!(!node_menu.contains("folder-context-delete"));
}
