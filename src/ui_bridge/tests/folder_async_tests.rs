use super::*;
use chainnote::app::folder_tree::scan_directory_entries;
use chainnote::app::settings::{FolderDisplayMode, WorkspaceSettings};

fn tree_mode_settings() -> Settings {
    Settings {
        workspace: WorkspaceSettings {
            folder_display: FolderDisplayMode::Tree,
            ..WorkspaceSettings::default()
        },
        ..Settings::default()
    }
}

#[test]
fn reveal_scan_result_expands_ancestor_and_completes_waiters() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let chapter = root.join("chapter");
    let note = chapter.join("note.md");
    std::fs::create_dir_all(&chapter).unwrap();
    std::fs::write(&note, "# Note\n").unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let shared = Shared::new(manager, tree_mode_settings(), tree, None);
    shared
        .folder_reveal_waiters
        .borrow_mut()
        .insert(chapter.clone(), vec![note.clone()]);
    let scan = scan_directory_entries(&chapter, false, false).unwrap();
    let result = FolderScanResult {
        generation: shared.folder_scan_generation.get(),
        path: chapter,
        purpose: FolderScanPurpose::Reveal,
        expected_revision: shared.folder.borrow().expansion_revision(),
        outcome: FolderScanOutcome::Single(Ok(scan)),
    };
    let ui = AppWindow::new().unwrap();
    apply_folder_scan_result(&ui, &shared, result);

    let rows = shared.folder.borrow().rows();
    assert!(
        rows.iter()
            .find(|row| row.name == "chapter")
            .unwrap()
            .expanded,
        "reveal scan result must expand the scanned ancestor"
    );
    assert!(rows.iter().any(|row| row.name == "note.md"));
    assert!(shared.folder_reveal_waiters.borrow().is_empty());
}

#[test]
fn localized_refresh_updates_changed_parent_and_keeps_other_expansion() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    std::fs::create_dir_all(root.join("alpha")).unwrap();
    std::fs::create_dir_all(root.join("beta")).unwrap();
    std::fs::write(root.join("alpha/one.md"), "# One\n").unwrap();
    std::fs::write(root.join("beta/two.md"), "# Two\n").unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.toggle(0).unwrap();
    let rows = tree.rows();
    let beta_index = rows.iter().position(|row| row.name == "beta").unwrap();
    tree.toggle(beta_index).unwrap();
    let shared = Shared::new(TabManager::new(), tree_mode_settings(), tree, None);
    let ui = AppWindow::new().unwrap();
    refresh_folder(&ui, &shared);
    assert_eq!(shared.folder_model.row_count(), 4);

    std::fs::write(root.join("alpha/three.md"), "# Three\n").unwrap();
    refresh_workspace_paths(&ui, &shared, &[root.join("alpha")]);
    let names: Vec<String> = (0..shared.folder_model.row_count())
        .filter_map(|index| shared.folder_model.row_data(index))
        .map(|row| row.name.to_string())
        .collect();
    assert_eq!(names, ["alpha", "one", "three", "beta", "two"]);
    assert!(shared.folder.borrow_mut().take_warnings().is_empty());
}
