//! M10.6 drag-to-move: move validation, tab/recent rebasing and folder-tree
//! reveal. The Slint drag geometry is covered by the static UI-hook test and
//! the Windows GUI script; these tests never open a window.

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::platform::paths;
use chainnote::app::tab_manager::TabManager;

const WINDOW: &str = include_str!("../ui/app-window.slint");

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

#[test]
fn moving_a_note_updates_its_tab_recent_entry_and_tree_position() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("one.md");
    write(&note, "# One\n");
    let target = directory.path().join("notes");
    fs::create_dir(&target).unwrap();

    let mut tabs = TabManager::new();
    tabs.open_in_new_tab(&note).unwrap();
    tabs.active_mut()
        .replace_source_range(0..0, "unsaved ", 8, 8);
    assert!(tabs.active().is_dirty());

    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();

    let moved = file_ops::move_entry(&note, &target).unwrap();
    tabs.rename_paths(&note, &moved);
    tree.reveal(&moved);
    tree.refresh().unwrap();

    assert_eq!(tabs.active().path(), Some(moved.as_path()));
    assert_eq!(tabs.recent_files(), std::slice::from_ref(&moved));
    assert_eq!(tabs.active().document().text(), "unsaved # One\n");
    assert!(tabs.active().is_dirty());
    let rows = tree.rows();
    assert!(rows.iter().any(|row| row.name == "notes" && row.expanded));
    assert!(
        rows.iter()
            .any(|row| row.name == "one.md" && row.depth == 1)
    );
    assert!(!note.exists());
}

#[test]
fn moving_a_folder_keeps_nested_expansion_and_open_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("drafts").join("deep").join("one.md");
    write(&note, "# One\n");
    let source = root.join("drafts");
    let target = root.join("notes");
    fs::create_dir(&target).unwrap();

    let mut tabs = TabManager::new();
    tabs.open_in_new_tab(&note).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.reveal(&note);
    tree.refresh().unwrap();

    let moved = file_ops::move_entry(&source, &target).unwrap();
    tabs.rename_paths(&source, &moved);
    tree.rebase_expanded(&source, &moved);
    tree.reveal(&moved.join("deep/one.md"));
    tree.refresh().unwrap();

    let opened = target.join("drafts/deep/one.md");
    assert_eq!(tabs.active().path(), Some(opened.as_path()));
    let rows = tree.rows();
    for name in ["notes", "drafts", "deep"] {
        assert!(
            rows.iter().any(|row| row.name == name && row.expanded),
            "{name} should stay expanded: {rows:?}"
        );
    }
    assert!(
        rows.iter()
            .any(|row| row.name == "one.md" && row.depth == 3)
    );
}

#[test]
fn drag_move_validation_rejects_unsafe_targets() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("drafts");
    write(&source.join("one.md"), "# One\n");
    let child = source.join("deep");
    fs::create_dir(&child).unwrap();
    let sibling = directory.path().join("notes");
    fs::create_dir(&sibling).unwrap();

    assert!(matches!(
        file_ops::check_move(&source, &child),
        Err(file_ops::FileOpError::MoveIntoSelf)
    ));
    assert!(matches!(
        file_ops::check_move(&source, &source),
        Err(file_ops::FileOpError::MoveIntoSelf)
    ));
    assert!(matches!(
        file_ops::check_move(&source, directory.path()),
        Err(file_ops::FileOpError::SameParent)
    ));
    assert!(source.is_dir());
    assert!(child.is_dir());
}

#[test]
fn folder_drag_move_ui_hooks_stay_wired() {
    for needle in [
        "folder-drag-active",
        "folder-drag-suppress-click",
        "folder-drag-index",
        "folder-drop-slot",
        "folder-drag-start-x",
        "folder-drag-moved",
        "folder-drag-started",
        "folder-drag-ended",
        "folder-drop-slot-at",
        "opacity: root.folder-drag-active",
        "Theme.color.accent-subtle",
        "folder-move-visible",
        "folder-move-title",
        "folder-move-message",
        "folder-move-error",
        "folder-move-confirm",
        "folder-move-cancel",
        "focus-folder-move",
        "@tr(\"Move\")",
        "Moving does not change file contents",
        "Icons.folder-open",
        "Icons.alert-circle",
        "MouseCursor.grabbing",
    ] {
        assert!(
            WINDOW.contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
}
