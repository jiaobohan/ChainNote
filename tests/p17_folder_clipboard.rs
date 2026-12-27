//! P17: file-tree Copy/Cut/Paste operations, tab/tree synchronization and
//! static context-menu wiring.

mod ui_source;

use std::fs;
use std::path::Path;

use chainnote::app::file_ops::{self, ClipboardAction};
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::platform::paths;
use chainnote::app::tab_manager::TabManager;

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn copy_entry_preserves_bytes_and_uses_numbered_names() {
    let directory = tempfile::tempdir().unwrap();
    let raw = b"\xEF\xBB\xBF# Draft\r\n\xE4\xB8\xAD\r\n";
    let note = directory.path().join("note.md");
    write(&note, raw);

    let first = file_ops::copy_entry(&note, directory.path()).unwrap();
    assert_eq!(first, directory.path().join("note-2.md"));
    assert_eq!(fs::read(&first).unwrap(), raw);

    let second = file_ops::copy_entry(&note, directory.path()).unwrap();
    assert_eq!(second, directory.path().join("note-3.md"));
    assert_eq!(fs::read(&second).unwrap(), raw);
    assert_eq!(fs::read(&note).unwrap(), raw);

    let target = directory.path().join("target");
    fs::create_dir(&target).unwrap();
    let copied = file_ops::copy_entry(&note, &target).unwrap();
    assert_eq!(copied, target.join("note.md"));
    assert_eq!(fs::read(&copied).unwrap(), raw);
    assert_eq!(fs::read(&note).unwrap(), raw);
}

#[test]
fn copying_a_folder_keeps_children_and_renames_the_top_level_folder_note() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("docs");
    let hidden_note = b"# Docs\r\n\r\nbody";
    write(&source.join(".docs.md"), hidden_note);
    write(&source.join("sub/child.md"), b"# Child\n");
    write(&source.join("asset.bin"), &[0, 159, 146, 150, 255]);
    fs::create_dir(source.join("empty")).unwrap();

    let copied = file_ops::copy_entry(&source, directory.path()).unwrap();
    assert_eq!(copied, directory.path().join("docs-2"));
    assert!(copied.is_dir());
    assert!(!copied.join(".docs.md").exists());
    assert_eq!(fs::read(copied.join(".docs-2.md")).unwrap(), hidden_note);
    assert_eq!(fs::read(copied.join("sub/child.md")).unwrap(), b"# Child\n");
    assert_eq!(
        fs::read(copied.join("asset.bin")).unwrap(),
        [0, 159, 146, 150, 255]
    );
    assert!(copied.join("empty").is_dir());
    assert_eq!(fs::read(source.join(".docs.md")).unwrap(), hidden_note);
    assert!(!source.join(".docs-2.md").exists());

    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    tree.refresh().unwrap();
    let rows = tree.rows();
    let copied_row = rows
        .iter()
        .find(|row| row.name == "docs-2")
        .expect("copied folder node");
    assert!(copied_row.is_dir);
    assert_eq!(
        paths::path_key(copied_row.content_path.as_deref().unwrap()),
        paths::path_key(&copied.join(".docs-2.md"))
    );

    let target = directory.path().join("target");
    fs::create_dir(&target).unwrap();
    let same_name = file_ops::copy_entry(&source, &target).unwrap();
    assert_eq!(same_name, target.join("docs"));
    assert_eq!(fs::read(same_name.join(".docs.md")).unwrap(), hidden_note);
    assert!(!same_name.join(".docs-2.md").exists());
    assert_eq!(
        fs::read(same_name.join("sub/child.md")).unwrap(),
        b"# Child\n"
    );
}

#[test]
fn copy_rejects_invalid_targets_and_the_reserved_folder_note() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("foo");
    let nested = folder.join("child");
    fs::create_dir_all(&nested).unwrap();
    write(&folder.join("note.md"), b"# Note\n");

    assert!(matches!(
        file_ops::copy_entry(&folder, &folder),
        Err(file_ops::FileOpError::CopyIntoSelf)
    ));
    assert!(matches!(
        file_ops::copy_entry(&folder, &nested),
        Err(file_ops::FileOpError::CopyIntoSelf)
    ));
    assert!(matches!(
        file_ops::copy_entry(&folder.join("missing.md"), directory.path()),
        Err(file_ops::FileOpError::Missing(_))
    ));

    let notes = directory.path().join("notes");
    fs::create_dir(&notes).unwrap();
    let reserved = directory.path().join(".notes.md");
    write(&reserved, b"reserved");
    assert!(matches!(
        file_ops::copy_entry(&reserved, &notes),
        Err(file_ops::FileOpError::ReservedNote(_))
    ));
    assert_eq!(fs::read(&reserved).unwrap(), b"reserved");
    assert!(!notes.join(".notes.md").exists());

    let not_a_dir = directory.path().join("plain.md");
    write(&not_a_dir, b"plain");
    assert!(matches!(
        file_ops::copy_entry(&folder, &not_a_dir),
        Err(file_ops::FileOpError::NotDirectory(_))
    ));
    assert!(folder.is_dir());
}

#[cfg(unix)]
#[test]
fn copy_rolls_back_a_folder_when_a_nested_symlink_is_encountered() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    write(&source.join("a.md"), b"a");
    symlink(source.join("a.md"), source.join("link.md")).unwrap();

    assert!(matches!(
        file_ops::copy_entry(&source, directory.path()),
        Err(file_ops::FileOpError::Symlink(_))
    ));
    assert!(!directory.path().join("source-2").exists());
    assert!(source.join("a.md").is_file());
}

#[test]
fn paste_copy_reuses_the_clipboard_and_cut_moves_with_existing_move_rules() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("target");
    fs::create_dir(&target).unwrap();
    let note = directory.path().join("note.md");
    write(&note, b"# Note\n");

    let copy = file_ops::clipboard_entry(&note, ClipboardAction::Copy).unwrap();
    let first = file_ops::paste_entry(&copy, &target).unwrap();
    assert_eq!(first.action, ClipboardAction::Copy);
    assert_eq!(first.source, note);
    assert_eq!(first.path, target.join("note.md"));
    assert!(!first.is_dir);
    assert_eq!(fs::read(&first.path).unwrap(), b"# Note\n");
    assert!(note.is_file());

    let second = file_ops::paste_entry(&copy, &target).unwrap();
    assert_eq!(second.path, target.join("note-2.md"));
    assert_eq!(fs::read(&second.path).unwrap(), b"# Note\n");
    assert_eq!(fs::read(&first.path).unwrap(), b"# Note\n");

    let cut_target = directory.path().join("cut-target");
    fs::create_dir(&cut_target).unwrap();
    let cut = file_ops::clipboard_entry(&note, ClipboardAction::Cut).unwrap();
    let moved = file_ops::paste_entry(&cut, &cut_target).unwrap();
    assert_eq!(moved.action, ClipboardAction::Cut);
    assert_eq!(moved.path, cut_target.join("note.md"));
    assert!(!note.exists());
    assert_eq!(fs::read(&moved.path).unwrap(), b"# Note\n");

    let same_parent = file_ops::clipboard_entry(&moved.path, ClipboardAction::Cut).unwrap();
    assert!(matches!(
        file_ops::paste_entry(&same_parent, &cut_target),
        Err(file_ops::FileOpError::SameParent)
    ));
    assert!(moved.path.is_file());

    let collision_source = directory.path().join("collision");
    write(&collision_source.join("note.md"), b"source");
    write(&cut_target.join("collision/note.md"), b"existing");
    let collision_clip =
        file_ops::clipboard_entry(&collision_source, ClipboardAction::Cut).unwrap();
    assert!(matches!(
        file_ops::paste_entry(&collision_clip, &cut_target),
        Err(file_ops::FileOpError::AlreadyExists(_))
    ));
    assert!(collision_source.join("note.md").is_file());
    assert_eq!(
        fs::read(cut_target.join("collision/note.md")).unwrap(),
        b"existing"
    );

    assert!(matches!(
        file_ops::clipboard_entry(&directory.path().join("missing.md"), ClipboardAction::Copy),
        Err(file_ops::FileOpError::Missing(_))
    ));
}

#[test]
fn cut_paste_syncs_open_tabs_recent_files_and_tree_like_drag_move() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let source_folder = root.join("drafts");
    let note = source_folder.join("note.md");
    write(&note, b"# Note\n");
    let target = root.join("archive");
    fs::create_dir(&target).unwrap();

    let mut tabs = TabManager::new();
    tabs.open_in_new_tab(&note).unwrap();
    tabs.active_mut()
        .replace_source_range(0..0, "unsaved ", 8, 8);
    assert!(tabs.active().is_dirty());

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.reveal(&note);
    tree.refresh().unwrap();

    let clipboard = file_ops::clipboard_entry(&source_folder, ClipboardAction::Cut).unwrap();
    let pasted = file_ops::paste_entry(&clipboard, &target).unwrap();
    assert_eq!(pasted.path, target.join("drafts"));
    assert!(pasted.is_dir);
    assert!(!source_folder.exists());

    tabs.rename_paths(&clipboard.source, &pasted.path);
    tree.rebase_expanded(&clipboard.source, &pasted.path);
    tree.reveal(&pasted.path.join("note.md"));
    tree.refresh().unwrap();

    let expected = target.join("drafts/note.md");
    assert_eq!(tabs.active().path(), Some(expected.as_path()));
    assert!(tabs.active().is_dirty());
    assert_eq!(
        tabs.active().document().text(),
        "unsaved # Note\n",
        "cut moves the path without changing content or dirty state"
    );
    assert_eq!(tabs.recent_files(), std::slice::from_ref(&expected));
    let rows = tree.rows();
    assert!(rows.iter().any(|row| row.name == "archive" && row.expanded));
    assert!(
        rows.iter()
            .any(|row| row.name == "drafts" && row.depth == 1 && row.expanded)
    );
    assert!(
        rows.iter()
            .any(|row| row.name == "note.md" && row.depth == 2)
    );
}

#[test]
fn folder_context_menu_exposes_copy_cut_paste_and_translations() {
    for needle in [
        "in-out property <bool> folder-menu-can-paste",
        "callback folder-context-copy();",
        "callback folder-context-cut();",
        "callback folder-context-paste();",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "missing Slint hook {needle}"
        );
    }

    let start = crate::ui_source::window()
        .find("folder-menu-content := VerticalLayout")
        .expect("folder menu content");
    let root_start = start
        + crate::ui_source::window()[start..]
            .find("if root.folder-menu-on-root")
            .expect("root section of folder menu");
    let node_menu = &crate::ui_source::window()[start..root_start];
    let root_menu = &crate::ui_source::window()[root_start..];

    for needle in [
        "root.folder-context-copy()",
        "root.folder-context-cut()",
        "root.folder-context-paste()",
        "root.folder-menu-can-paste",
        "@tr(\"Copy\")",
        "@tr(\"Cut\")",
        "@tr(\"Paste\")",
        "Icons.copy",
        "Icons.cut",
        "Icons.paste",
    ] {
        assert!(node_menu.contains(needle), "node menu misses {needle}");
    }
    for needle in [
        "root.folder-context-paste()",
        "root.folder-menu-can-paste",
        "@tr(\"Paste\")",
    ] {
        assert!(root_menu.contains(needle), "root menu misses {needle}");
    }
    assert!(!root_menu.contains("root.folder-context-copy()"));
    assert!(!root_menu.contains("root.folder-context-cut()"));
    assert!(!root_menu.contains("root.folder-menu-on-file"));
    assert!(!root_menu.contains("root.folder-menu-on-dir"));

    for needle in [
        "file_clipboard",
        "ui.on_folder_context_copy(",
        "ui.on_folder_context_cut(",
        "ui.on_folder_context_paste(",
        "fn folder_context_clipboard(",
        "fn folder_context_paste(",
        "file_ops::clipboard_entry",
        "file_ops::paste_entry",
        "file_ops::paste_into_note",
        "folder_paste_target(&row.path, row.is_dir)",
        "folder_paste_target(&target.path, target.is_dir)",
        "apply_pasted_note_child(",
        "apply_moved_entry(",
    ] {
        assert!(BRIDGE.contains(needle), "bridge misses {needle}");
    }

    let po = PO.replace("\r\n", "\n");
    for msgid in [
        "Copy",
        "Cut",
        "Paste",
        "Cannot paste an item into itself",
        "Cannot copy a folder into itself or its subfolder",
        "Symbolic links are not supported: {path}",
        "This entry type is not supported: {path}",
        "Could not find an available name in {dir}: {name}",
        "Could not inspect {path}: {source}",
        "Could not copy to {path}: {error}",
    ] {
        assert!(
            po.contains(&format!("msgid \"{msgid}\"")),
            "translation catalog misses {msgid}"
        );
    }
}

#[test]
fn pasting_into_a_note_file_promotes_it_and_places_the_entry_as_a_child() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("topic.md");
    write(&target, b"# Topic\n[other](other.md)\n");
    write(&root.join("other.md"), b"# Other\n");
    let source = root.join("draft.md");
    write(&source, b"\xEF\xBB\xBF# Draft\r\n");

    let clipboard = file_ops::clipboard_entry(&source, ClipboardAction::Copy).unwrap();
    let pasted = file_ops::paste_into_note(&clipboard, &target).unwrap();

    assert_eq!(pasted.target_note, target);
    assert_eq!(pasted.folder, root.join("topic"));
    assert_eq!(pasted.note, root.join("topic/.topic.md"));
    assert_eq!(pasted.path, root.join("topic/draft.md"));
    assert_eq!(pasted.action, ClipboardAction::Copy);
    assert!(!pasted.is_dir);
    assert!(pasted.created_folder);
    assert!(!target.exists());
    assert_eq!(
        fs::read(&pasted.note).unwrap(),
        b"# Topic\n[other](../other.md)\n"
    );
    assert_eq!(fs::read(&pasted.path).unwrap(), b"\xEF\xBB\xBF# Draft\r\n");
    assert_eq!(fs::read(&source).unwrap(), b"\xEF\xBB\xBF# Draft\r\n");

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    tree.refresh().unwrap();
    let row = tree
        .rows()
        .into_iter()
        .find(|row| row.name == "topic")
        .expect("promoted folder row");
    assert!(row.is_dir);
    assert_eq!(
        paths::path_key(row.content_path.as_deref().unwrap()),
        paths::path_key(&pasted.note)
    );
    let children = tree.children_of(&pasted.folder).unwrap();
    assert!(children.iter().any(|child| child.name == "draft.md"));
    assert!(!children.iter().any(|child| child.name == ".topic.md"));
}

#[test]
fn cutting_into_a_blank_note_promotes_it_without_keeping_a_blank_hidden_note() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("parent.md");
    write(&target, b" \n\t");
    let source = root.join("child.md");
    write(&source, b"# Child\n");

    let clipboard = file_ops::clipboard_entry(&source, ClipboardAction::Cut).unwrap();
    let pasted = file_ops::paste_into_note(&clipboard, &target).unwrap();

    assert_eq!(pasted.action, ClipboardAction::Cut);
    assert_eq!(pasted.folder, root.join("parent"));
    assert_eq!(pasted.note, root.join("parent/.parent.md"));
    assert_eq!(pasted.path, root.join("parent/child.md"));
    assert!(pasted.created_folder);
    assert!(!target.exists());
    assert!(!source.exists());
    assert!(!pasted.note.exists());
    assert_eq!(fs::read(&pasted.path).unwrap(), b"# Child\n");
}

#[test]
fn failed_child_paste_rolls_back_the_promotion_and_rejects_self_targets() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("topic.md");
    write(&target, b"# Topic\n");
    write(&root.join("topic/child.md"), b"existing");
    let source_folder = root.join("source");
    let source = source_folder.join("child.md");
    write(&source, b"new");

    let clipboard = file_ops::clipboard_entry(&source, ClipboardAction::Cut).unwrap();
    assert!(matches!(
        file_ops::paste_into_note(&clipboard, &target),
        Err(file_ops::FileOpError::AlreadyExists(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"# Topic\n");
    assert!(!root.join("topic/.topic.md").exists());
    assert_eq!(fs::read(root.join("topic/child.md")).unwrap(), b"existing");
    assert_eq!(fs::read(&source).unwrap(), b"new");

    let self_copy = file_ops::clipboard_entry(&target, ClipboardAction::Copy).unwrap();
    assert!(matches!(
        file_ops::paste_into_note(&self_copy, &target),
        Err(file_ops::FileOpError::PasteIntoSelf)
    ));
    assert_eq!(fs::read(&target).unwrap(), b"# Topic\n");
    assert!(!root.join("topic/.topic.md").exists());

    let folder_copy =
        file_ops::clipboard_entry(&root.join("topic"), ClipboardAction::Copy).unwrap();
    assert!(matches!(
        file_ops::paste_into_note(&folder_copy, &target),
        Err(file_ops::FileOpError::CopyIntoSelf)
    ));
    let folder_cut = file_ops::clipboard_entry(&root.join("topic"), ClipboardAction::Cut).unwrap();
    assert!(matches!(
        file_ops::paste_into_note(&folder_cut, &target),
        Err(file_ops::FileOpError::MoveIntoSelf)
    ));
    assert_eq!(fs::read(&target).unwrap(), b"# Topic\n");
    assert_eq!(fs::read(root.join("topic/child.md")).unwrap(), b"existing");
}

#[test]
fn child_paste_promotion_syncs_open_tabs_and_relative_references() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("topic.md");
    write(&target, b"# Topic\n[other](other.md)\n");
    write(&root.join("other.md"), b"# Other\n");
    let source = root.join("draft.md");
    write(&source, b"# Draft\n");

    let mut tabs = TabManager::new();
    tabs.open_in_new_tab(&target).unwrap();
    tabs.active_mut()
        .replace_source_range(0..0, "unsaved ", 8, 8);
    assert!(tabs.active().is_dirty());

    let clipboard = file_ops::clipboard_entry(&source, ClipboardAction::Copy).unwrap();
    let pasted = file_ops::paste_into_note(&clipboard, &target).unwrap();
    tabs.rename_paths(&pasted.target_note, &pasted.note);
    tabs.sync_node_move_references(&pasted.target_note, &pasted.note);

    assert_eq!(tabs.active().path(), Some(pasted.note.as_path()));
    assert!(tabs.active().is_dirty());
    assert_eq!(
        tabs.active().document().text(),
        "unsaved # Topic\n[other](../other.md)\n"
    );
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
