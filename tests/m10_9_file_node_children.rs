//! M10.9 file-node child creation.
//!
//! A file node is promoted to a folder node only when its first child is
//! created. The logical node keeps its title and content, while the physical
//! storage becomes `<stem>/.<stem>.md` plus the new child.

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::platform::paths;

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

#[test]
fn creating_a_child_promotes_a_file_node_and_updates_the_tree() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let source = root.join("topic.md");
    write(&source, "# Topic\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert_eq!(created.folder, root.join("topic"));
    assert_eq!(created.note, created.folder.join(".topic.md"));
    assert_eq!(created.child, created.folder.join("child.md"));
    assert!(!source.exists());

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    let row = tree
        .rows()
        .into_iter()
        .find(|row| row.name == "topic")
        .expect("promoted folder row");
    assert!(row.is_dir);
    assert_eq!(row.content_path.as_deref(), Some(created.note.as_path()));
    assert_eq!(
        tree.children_of(&created.folder)
            .unwrap()
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["child.md"]
    );
}

#[test]
fn creating_a_child_adopts_an_existing_folder_node() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("topic.md");
    write(&source, "# Topic\n");
    let folder = directory.path().join("topic");
    write(&folder.join("existing.md"), "existing\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert!(!created.created_folder);
    assert_eq!(created.note, folder.join(".topic.md"));
    assert!(folder.join("existing.md").is_file());
    assert_eq!(fs::read(&created.note).unwrap(), b"# Topic\n");
}
