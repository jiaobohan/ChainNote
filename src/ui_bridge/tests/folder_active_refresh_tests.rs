use super::*;
use chainnote::app::settings::{FolderDisplayMode, WorkspaceSettings};

fn shared_with_settings(manager: TabManager, folder: FolderTree) -> Shared {
    let settings = Settings {
        workspace: WorkspaceSettings {
            folder_display: FolderDisplayMode::Tree,
            ..WorkspaceSettings::default()
        },
        ..Settings::default()
    };
    Shared::new(manager, settings, folder, None)
}

fn opened_root(directory: &tempfile::TempDir) -> PathBuf {
    paths::storage_path(&paths::absolute_path(directory.path()))
}

/// Root file active, nested file in a second tab, `sub/` collapsed.
fn switching_setup() -> (tempfile::TempDir, PathBuf, Shared) {
    let directory = tempfile::tempdir().unwrap();
    let root = opened_root(&directory);
    let root_file = root.join("root.md");
    let nested = root.join("sub");
    let nested_file = nested.join("note.md");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(&root_file, "root").unwrap();
    std::fs::write(&nested_file, "nested").unwrap();

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&root_file).unwrap();
    manager.open_in_new_tab(&nested_file).unwrap();
    manager.activate(0);

    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();

    let shared = shared_with_settings(manager, tree);
    let root_key = paths::path_key(&root_file);
    let flags = FolderRowFlags {
        active_path: Some(root_file.as_path()),
        active_key: Some(&root_key),
        context_path: None,
        cursor_path: None,
        document_mode: false,
    };
    let entries = build_folder_entries_range(&shared.folder.borrow(), 0, usize::MAX, &flags);
    shared.folder_model.set_vec(entries);
    *shared.folder_active_key.borrow_mut() = Some(root_key);
    (directory, nested, shared)
}

fn visible_rows(shared: &Shared) -> Vec<(String, i32, bool, bool)> {
    (0..shared.folder_model.row_count())
        .filter_map(|index| shared.folder_model.row_data(index))
        .map(|row| (row.name.to_string(), row.depth, row.is_dir, row.expanded))
        .collect()
}

#[test]
fn switching_to_a_nested_tab_keeps_the_tree_collapsed() {
    let (_directory, nested, shared) = switching_setup();
    assert!(
        shared
            .folder
            .borrow()
            .rows()
            .iter()
            .all(|row| !row.expanded),
        "subdirectory starts collapsed"
    );
    let before = visible_rows(&shared);

    shared.tabs.borrow_mut().activate(1);
    assert_eq!(
        refresh_folder_active(&shared, false),
        None,
        "the hidden active row has no scroll target"
    );

    let rows = shared.folder.borrow().rows();
    let sub = rows.iter().find(|row| row.path == nested).expect("sub row");
    assert!(
        !sub.expanded,
        "switching tabs must preserve the collapsed subdirectory"
    );
    assert_eq!(
        before,
        visible_rows(&shared),
        "the visible tree rows must not change"
    );
    assert!(
        (0..shared.folder_model.row_count())
            .filter_map(|index| shared.folder_model.row_data(index))
            .all(|row| !row.active),
        "a hidden active file must not highlight a different row"
    );
}

#[test]
fn tab_switch_setting_reveals_the_nested_file_when_enabled() {
    let (_directory, nested, shared) = switching_setup();
    shared
        .settings
        .borrow_mut()
        .workspace
        .reveal_active_on_tab_switch = true;

    shared.tabs.borrow_mut().activate(1);
    let active_row = refresh_folder_active(&shared, false).expect("visible active row");
    assert!(active_row > 0, "the active row must be a nested row");

    let rows = shared.folder.borrow().rows();
    let sub = rows.iter().find(|row| row.path == nested).expect("sub row");
    assert!(sub.expanded, "the enabled setting must reveal ancestors");
    assert!(
        (0..shared.folder_model.row_count())
            .filter_map(|index| shared.folder_model.row_data(index))
            .any(|row| row.active && row.name == "note"),
        "the nested row must be highlighted"
    );
}

#[test]
fn manual_locate_reveals_the_tree_even_when_the_setting_is_off() {
    let (_directory, nested, shared) = switching_setup();
    assert!(
        !shared
            .settings
            .borrow()
            .workspace
            .reveal_active_on_tab_switch
    );
    shared.tabs.borrow_mut().activate(1);

    let active_row = prepare_folder_locate(&shared).expect("visible active row");
    assert!(active_row > 0, "the active row must be a nested row");
    let rows = shared.folder.borrow().rows();
    let sub = rows.iter().find(|row| row.path == nested).expect("sub row");
    assert!(sub.expanded, "manual locate must expand the ancestors");
    assert!(
        (0..shared.folder_model.row_count())
            .filter_map(|index| shared.folder_model.row_data(index))
            .any(|row| row.active && row.name == "note"),
        "the active node must be highlighted"
    );
}

#[test]
fn collapse_action_walks_up_the_active_file_ancestors() {
    let directory = tempfile::tempdir().unwrap();
    let root = opened_root(&directory);
    let nested = root.join("alpha").join("beta");
    let note = nested.join("note.md");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(&note, "nested").unwrap();

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    tree.reveal(&note);
    let shared = shared_with_settings(manager, tree);

    assert_eq!(prepare_folder_collapse(&shared), Ok(nested.clone()));
    assert_eq!(prepare_folder_collapse(&shared), Ok(root.join("alpha")));
    assert_eq!(
        prepare_folder_collapse(&shared),
        Err(FolderCollapseError::NothingExpanded)
    );
}

#[test]
fn collapse_action_reports_untitled_and_outside_workspace_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("outside.md");
    std::fs::write(&outside_file, "outside").unwrap();

    let mut manager = TabManager::new();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = shared_with_settings(manager, tree);
    assert_eq!(
        prepare_folder_collapse(&shared),
        Err(FolderCollapseError::Untitled)
    );

    manager = TabManager::new();
    manager.open_in_new_tab(&outside_file).unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = shared_with_settings(manager, tree);
    assert_eq!(
        prepare_folder_collapse(&shared),
        Err(FolderCollapseError::OutsideWorkspace)
    );
}

#[test]
fn locate_reports_untitled_and_outside_workspace_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("outside.md");
    std::fs::write(&outside_file, "outside").unwrap();

    let mut manager = TabManager::new();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = shared_with_settings(manager, tree);
    assert_eq!(
        prepare_folder_locate(&shared),
        Err(FolderLocateError::Untitled)
    );

    manager = TabManager::new();
    manager.open_in_new_tab(&outside_file).unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = shared_with_settings(manager, tree);
    assert_eq!(
        prepare_folder_locate(&shared),
        Err(FolderLocateError::OutsideWorkspace)
    );
}

#[test]
fn locate_reports_a_hidden_folder_note_without_a_visible_row() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    let hidden = folder.join(".notes.md");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&hidden, "hidden").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&hidden).unwrap();
    let mut tree = FolderTree::default();
    tree.open(directory.path()).unwrap();
    let shared = shared_with_settings(manager, tree);
    assert_eq!(
        prepare_folder_locate(&shared),
        Err(FolderLocateError::NoVisibleRow)
    );
}
