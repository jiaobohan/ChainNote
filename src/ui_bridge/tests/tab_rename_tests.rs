use super::*;

#[test]
fn tab_rename_targets_the_file_itself() {
    let directory = tempfile::tempdir().unwrap();
    let note = directory.path().join("note.md");
    std::fs::write(&note, "note").unwrap();
    let mut manager = TabManager::new();
    let id = manager.open_in_new_tab(&note).unwrap();
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);

    assert_eq!(tab_rename_target(&shared, id), Some((note, false)));
}

#[test]
fn folder_document_tab_renames_the_folder() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    let note = folder.join(".notes.md");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&note, "note").unwrap();
    let mut manager = TabManager::new();
    let id = manager.open_in_new_tab(&note).unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, None);

    assert_eq!(tab_rename_target(&shared, id), Some((folder, true)));
}

#[test]
fn untitled_and_workspace_root_tabs_are_not_renameable() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = TabManager::new();
    let untitled = manager.active_id();
    let root_note = folder_note_path(directory.path()).unwrap();
    let root = manager.open_node_in_new_tab(&root_note, true).unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, None);

    assert_eq!(tab_rename_target(&shared, untitled), None);
    assert_eq!(tab_rename_target(&shared, root), None);
}
