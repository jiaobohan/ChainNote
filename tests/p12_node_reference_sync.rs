//! P12 node reference synchronization and fallback resolution.
//!
//! Promoting a file node to a folder node rewrites relative destinations in
//! the promoted document and keeps open tabs coherent; older links to the
//! pre-promotion file path resolve to the hidden folder note as a fallback.

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::link_service::resolve_local_link;
use chainnote::app::platform::paths;
use chainnote::app::tab_manager::TabManager;

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn promotion_rewrites_the_document_and_old_links_resolve_through_fallback() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("topic.md");
    let other = directory.path().join("other.md");
    write(
        &source,
        "# Topic\n\n## Section\n\n[other](other.md \"T\")\n![pic](assets/pic.png)\n[ref][id]\n\n[id]: other.md\n",
    );
    write(&other, "# Other\n");
    write_bytes(&directory.path().join("assets/pic.png"), b"png");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert_eq!(
        fs::read_to_string(&created.note).unwrap(),
        "# Topic\n\n## Section\n\n[other](../other.md \"T\")\n![pic](../assets/pic.png)\n[ref][id]\n\n[id]: ../other.md\n"
    );
    assert!(!source.exists());
    assert!(created.child.is_file());

    assert_eq!(
        resolve_local_link(Some(&created.note), "../other.md")
            .expect("rewritten link")
            .path,
        paths::storage_path(&other)
    );
    let fallback = resolve_local_link(Some(&other), "topic.md#Section").expect("fallback link");
    assert_eq!(fallback.path, paths::storage_path(&created.note));
    assert_eq!(fallback.fragment.as_deref(), Some("Section"));
    let old_markdown = resolve_local_link(Some(&other), "topic.markdown").expect("old target");
    assert_eq!(old_markdown.path, paths::storage_path(&created.note));
    assert!(resolve_local_link(Some(&other), "missing.md").is_err());
}

#[test]
fn clean_open_tab_stays_clean_and_keeps_history_after_promotion_sync() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("topic.md");
    let other = directory.path().join("other.md");
    write(&source, "[other](other.md)\n");
    write(&other, "# Other\n");

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&source).unwrap();
    manager
        .active_mut()
        .replace_source_range(0..0, "prefix ", 7, 7);
    manager.active_mut().save().unwrap();
    assert!(!manager.active().is_dirty());
    assert!(manager.active().can_undo());

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert_eq!(
        fs::read_to_string(&created.note).unwrap(),
        "prefix [other](../other.md)\n"
    );
    manager.rename_paths(&source, &created.note);
    assert!(manager.sync_node_move_references(&source, &created.note));
    assert_eq!(manager.path(), Some(created.note.as_path()));
    assert_eq!(
        manager.active().document().text(),
        "prefix [other](../other.md)\n"
    );
    assert!(!manager.active().is_dirty());
    assert!(manager.active().can_undo());

    assert!(manager.active_mut().undo());
    assert_eq!(
        manager.active().document().text(),
        "prefix [other](other.md)\n"
    );
    assert!(manager.active().is_dirty());
    assert!(manager.active_mut().redo());
    assert_eq!(
        manager.active().document().text(),
        "prefix [other](../other.md)\n"
    );
    assert!(!manager.active().is_dirty());
}

#[test]
fn dirty_open_tab_rewrites_unsaved_text_and_saves_without_external_conflict() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("topic.md");
    let other = directory.path().join("other.md");
    write(&source, "[disk](other.md)\n");
    write(&other, "# Other\n");

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&source).unwrap();
    let end = manager.active().document().text().len();
    manager.active_mut().replace_source_range(
        end..end,
        "\n[unsaved](topic/child.md)\n",
        end + 25,
        end + 25,
    );
    assert!(manager.active().is_dirty());

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert_eq!(
        fs::read_to_string(&created.note).unwrap(),
        "[disk](../other.md)\n"
    );
    manager.rename_paths(&source, &created.note);
    assert!(manager.sync_node_move_references(&source, &created.note));
    assert_eq!(
        manager.active().document().text(),
        "[disk](../other.md)\n\n[unsaved](child.md)\n"
    );
    assert!(manager.active().is_dirty());
    manager.active_mut().save().unwrap();
    assert_eq!(
        fs::read_to_string(&created.note).unwrap(),
        "[disk](../other.md)\n\n[unsaved](child.md)\n"
    );
    assert!(!manager.active().is_dirty());
}

#[test]
fn promotion_rewrites_crlf_and_bom_documents_without_changing_their_style() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("topic.md");
    let bytes = b"\xEF\xBB\xBF[other](other.md)\r\n";
    write_bytes(&source, bytes);
    write(&directory.path().join("other.md"), "# Other\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    let rewritten = fs::read(&created.note).unwrap();
    assert_eq!(rewritten, b"\xEF\xBB\xBF[other](../other.md)\r\n");
}

#[test]
fn tab_without_rewrites_still_refreshes_disk_stamps_after_promotion() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("topic.md");
    write(&source, "# Topic\n");

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&source).unwrap();
    let created = file_ops::create_child_note(&source, "child").unwrap();
    manager.rename_paths(&source, &created.note);
    assert!(!manager.sync_node_move_references(&source, &created.note));
    assert_eq!(manager.path(), Some(created.note.as_path()));
    assert_eq!(manager.active().document().text(), "# Topic\n");
    assert!(!manager.active().is_dirty());
    manager.active_mut().save().unwrap();
}
