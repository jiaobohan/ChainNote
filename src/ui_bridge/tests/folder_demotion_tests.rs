use super::*;

#[test]
fn demotion_helper_syncs_tabs_without_refcell_borrow_conflict() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = root.join("topic.md");
    std::fs::write(&source, "[other](other.md)\n").unwrap();
    std::fs::write(root.join("other.md"), "# Other\n").unwrap();
    let created = file_ops::create_child_note(&source, "child").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&created.note).unwrap();
    let mut tree = FolderTree::default();
    tree.open(root).unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, None);
    std::fs::remove_file(&created.child).unwrap();

    let demoted = sync_demoted_folder_after_child_delete(&shared, &created.folder)
        .unwrap()
        .expect("demoted");
    assert_eq!(demoted.restored, source);
    assert_eq!(
        shared.tabs.borrow().path(),
        Some(demoted.restored.as_path())
    );
    assert_eq!(
        shared.tabs.borrow().active().document().text(),
        "[other](other.md)\n"
    );
}
