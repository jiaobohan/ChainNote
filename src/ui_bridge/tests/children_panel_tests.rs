use super::*;
use chainnote::app::folder_tree::root_note_path;
use chainnote::app::settings::{FolderDisplayMode, WorkspaceSettings};

fn shared(manager: TabManager, folder: FolderTree) -> Shared {
    let settings = Settings {
        workspace: WorkspaceSettings {
            folder_display: FolderDisplayMode::Document,
            ..WorkspaceSettings::default()
        },
        ..Settings::default()
    };
    Shared::new(manager, settings, folder, None)
}

fn open_tree(root: &Path) -> FolderTree {
    let mut tree = FolderTree::default();
    tree.open(root).unwrap();
    tree.set_document_mode(true);
    tree
}

#[test]
fn normal_file_keeps_the_panel_available() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("ordinary.md");
    std::fs::write(&file, "body").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&file).unwrap();
    let shared = shared(manager, open_tree(directory.path()));
    assert!(children_panel_can_create(&shared));
    let folder = children_panel_context(&shared).expect("panel context");
    assert!(folder.is_none(), "ordinary files have no child folder");
}

#[test]
fn attachment_cannot_create_child_nodes() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("photo.png");
    std::fs::write(&file, b"png").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&file).unwrap();
    let shared = shared(manager, open_tree(directory.path()));
    assert!(!children_panel_can_create(&shared));
}

#[test]
fn empty_folder_still_has_a_panel_context() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    std::fs::create_dir(&folder).unwrap();
    let mut manager = TabManager::new();
    manager
        .open_node_in_new_tab(&folder_note_path(&folder).unwrap(), true)
        .unwrap();
    let shared = shared(manager, open_tree(directory.path()));
    let context_folder = children_panel_context(&shared).expect("panel context");
    assert_eq!(context_folder.as_deref(), Some(folder.as_path()));
    assert!(
        shared
            .folder
            .borrow_mut()
            .children_of(&folder)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn root_node_uses_the_hidden_dot_note_and_has_a_panel_context() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = TabManager::new();
    let root_note = root_note_path(directory.path()).unwrap();
    manager.open_node_in_new_tab(&root_note, true).unwrap();
    let shared = shared(manager, open_tree(directory.path()));
    let folder = children_panel_context(&shared).expect("panel context");
    assert_eq!(folder.as_deref(), Some(directory.path()));
    assert!(!root_note.exists());
}

#[test]
fn invalidation_drops_cached_previews_and_pending_scans() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("note.md");
    std::fs::write(&file, "# Note\n").unwrap();
    let shared = shared(TabManager::new(), open_tree(directory.path()));
    shared
        .preview_cache
        .borrow_mut()
        .insert(file.clone(), Some("cached".to_owned()));
    shared.preview_pending.borrow_mut().insert(file.clone());
    let preview_generation = shared.preview_generation.get();
    invalidate_preview_cache(&shared);
    assert!(shared.preview_cache.borrow().is_empty());
    assert!(shared.preview_pending.borrow().is_empty());
    assert_eq!(
        shared.preview_generation.get(),
        preview_generation.wrapping_add(1)
    );

    shared
        .folder_scan_pending
        .borrow_mut()
        .insert((file, FolderScanPurpose::ChildrenPanel));
    let scan_generation = shared.folder_scan_generation.get();
    invalidate_folder_scans(&shared);
    assert!(shared.folder_scan_pending.borrow().is_empty());
    assert_eq!(
        shared.folder_scan_generation.get(),
        scan_generation.wrapping_add(1)
    );
}

#[test]
fn children_panel_refresh_reuses_scanned_folder_without_borrow_conflict() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let folder = root.join("notes");
    std::fs::create_dir_all(&folder).unwrap();
    let note = folder.join(".notes.md");
    std::fs::write(&note, "# Notes\n").unwrap();
    std::fs::write(folder.join("child.md"), "# Child\n").unwrap();

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    assert_eq!(tree.children_of(&folder).unwrap().len(), 1);
    let mut manager = TabManager::new();
    manager.open_node_in_new_tab(&note, true).unwrap();
    let shared = shared(manager, tree);
    shared.children_panel_enabled.set(true);
    let ui = AppWindow::new().unwrap();
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));

    refresh_children_panel(&ui, &shared);
    assert_eq!(shared.children_model.row_count(), 1);
}

#[test]
fn untitled_document_has_no_panel_context() {
    let directory = tempfile::tempdir().unwrap();
    let shared = shared(TabManager::new(), open_tree(directory.path()));
    assert!(children_panel_context(&shared).is_none());
}
