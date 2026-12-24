//! P21: moving the sole child out of a folder node restores the parent file
//! node, with the same reference and tab synchronization as deletion.

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::platform::paths;

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

#[test]
fn moving_the_last_child_away_allows_parent_demotion_with_references_and_tree() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let source = root.join("topic.md");
    let other = root.join("other.md");
    let destination = root.join("dest");
    fs::create_dir(&destination).unwrap();
    write(&source, "# Topic\n[other](other.md)\n[self](topic.md)\n");
    write(&other, "# Other\n");

    let created = file_ops::create_child_note(&source, "child").unwrap();
    assert_eq!(
        fs::read_to_string(&created.note).unwrap(),
        "# Topic\n[other](../other.md)\n[self](.topic.md)\n"
    );
    assert!(created.child.is_file());

    let moved = file_ops::move_entry(&created.child, &destination).unwrap();
    assert_eq!(moved, destination.join("child.md"));
    assert!(!created.child.exists());
    let demoted = file_ops::demote_folder_after_child_delete(&created.folder, &root)
        .unwrap()
        .expect("parent folder demoted after child move");
    assert_eq!(demoted.folder, created.folder);
    assert_eq!(demoted.note, created.note);
    assert_eq!(demoted.restored, source);
    assert!(!created.folder.exists());
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "# Topic\n[other](other.md)\n[self](topic.md)\n"
    );

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    let rows = tree.rows();
    let parent = rows
        .iter()
        .find(|row| row.name == "topic.md")
        .expect("restored parent file row");
    assert!(!parent.is_dir);
    assert_eq!(parent.path, source);
    assert!(rows.iter().any(|row| row.name == "dest"));
}

#[test]
fn move_demotion_is_wired_for_directory_and_file_node_pastes() {
    for needle in [
        "demote_source_parent_after_move(shared, old_path, &mut warning)",
        "demote_source_parent_after_move(shared, source, &mut warning)",
        "fn demote_source_parent_after_move(",
        "Moved, but could not restore the parent note: {error}",
    ] {
        assert!(BRIDGE.contains(needle), "ui_bridge misses {needle}");
    }
    let po = PO.replace("\r\n", "\n");
    assert!(po.contains("msgid \"Moved, but could not restore the parent note: {error}\""));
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
