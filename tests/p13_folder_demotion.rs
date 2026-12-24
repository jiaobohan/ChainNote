//! P13 folder-node demotion after deleting the last child.
//!
//! Removing the last child from a folder node restores `<folder>/.<folder>.md`
//! to `<folder>.md`, removes the now-empty folder and keeps references and open
//! tabs coherent.

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::link_service::resolve_local_link;
use chainnote::app::platform::paths;
use chainnote::app::tab_manager::TabManager;

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

#[test]
fn demoting_after_last_child_restores_file_rewrites_refs_and_keeps_fallbacks() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let source = root.join("topic.md");
    let other = root.join("other.md");
    write(&source, "# Topic\n\n[other](other.md)\n[self](topic.md)\n");
    write(&other, "# Other\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert_eq!(
        fs::read_to_string(&created.note).unwrap(),
        "# Topic\n\n[other](../other.md)\n[self](.topic.md)\n"
    );
    fs::remove_file(&created.child).unwrap();

    let demoted = file_ops::demote_folder_after_child_delete(&created.folder, &root)
        .unwrap()
        .expect("folder demoted");
    assert_eq!(demoted.folder, created.folder);
    assert_eq!(demoted.note, created.note);
    assert_eq!(demoted.restored, source);
    assert!(!created.folder.exists());
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "# Topic\n\n[other](other.md)\n[self](topic.md)\n"
    );

    for destination in ["topic.md", "topic", "topic/.topic.md", "topic#Section"] {
        let resolved = resolve_local_link(Some(&other), destination)
            .unwrap_or_else(|error| panic!("{destination}: {error}"));
        assert_eq!(resolved.path, paths::storage_path(&source));
        if destination == "topic#Section" {
            assert_eq!(resolved.fragment.as_deref(), Some("Section"));
        }
    }

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    let row = tree
        .rows()
        .into_iter()
        .find(|row| row.name == "topic.md")
        .expect("restored file row");
    assert!(!row.is_dir);
    assert_eq!(row.path, source);
}

#[test]
fn demotion_syncs_a_clean_open_hidden_note_tab_and_keeps_history() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = root.join("topic.md");
    let other = root.join("other.md");
    write(&source, "[other](other.md)\n");
    write(&other, "# Other\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&created.note).unwrap();
    manager
        .active_mut()
        .replace_source_range(0..0, "prefix ", 7, 7);
    manager.active_mut().save().unwrap();
    assert!(!manager.active().is_dirty());
    assert!(manager.active().can_undo());

    fs::remove_file(&created.child).unwrap();
    let demoted = file_ops::demote_folder_after_child_delete(&created.folder, root)
        .unwrap()
        .expect("folder demoted");
    manager.rename_paths(&demoted.note, &demoted.restored);
    assert!(manager.sync_node_move_references(&demoted.note, &demoted.restored));
    assert_eq!(manager.path(), Some(demoted.restored.as_path()));
    assert_eq!(
        manager.active().document().text(),
        "prefix [other](other.md)\n"
    );
    assert!(!manager.active().is_dirty());
    assert!(manager.active().can_undo());

    assert!(manager.active_mut().undo());
    assert_eq!(
        manager.active().document().text(),
        "prefix [other](../other.md)\n"
    );
    assert!(manager.active().is_dirty());
    assert!(manager.active_mut().redo());
    assert!(!manager.active().is_dirty());
}

#[test]
fn demotion_syncs_a_dirty_hidden_note_buffer_and_saves_without_conflict() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = root.join("topic.md");
    let other = root.join("other.md");
    write(&source, "[disk](other.md)\n");
    write(&other, "# Other\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&created.note).unwrap();
    let end = manager.active().document().text().len();
    manager.active_mut().replace_source_range(
        end..end,
        "\n[extra](../extra.md)\n",
        end + 24,
        end + 24,
    );
    assert!(manager.active().is_dirty());

    fs::remove_file(&created.child).unwrap();
    let demoted = file_ops::demote_folder_after_child_delete(&created.folder, root)
        .unwrap()
        .expect("folder demoted");
    manager.rename_paths(&demoted.note, &demoted.restored);
    assert!(manager.sync_node_move_references(&demoted.note, &demoted.restored));
    assert_eq!(
        manager.active().document().text(),
        "[disk](other.md)\n\n[extra](extra.md)\n"
    );
    assert!(manager.active().is_dirty());
    manager.active_mut().save().unwrap();
    assert_eq!(
        fs::read_to_string(&demoted.restored).unwrap(),
        "[disk](other.md)\n\n[extra](extra.md)\n"
    );
    assert!(!manager.active().is_dirty());
}

#[test]
fn delete_flow_wires_demotion_and_restore_warning() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
    assert!(BRIDGE.contains("sync_demoted_folder_after_child_delete(shared, parent)"));
    assert!(BRIDGE.contains("demote_folder_after_child_delete(parent, &root)"));
    assert!(BRIDGE.contains("sync_node_move_references(&demoted.note, &demoted.restored)"));
    assert!(BRIDGE.contains("Deleted, but could not restore the parent note: {error}"));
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
