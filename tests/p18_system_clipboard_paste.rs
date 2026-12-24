//! P18: copy-only paste of files copied in the system file manager.

use std::fs;
use std::path::Path;

use chainnote::app::file_ops;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::platform::paths;

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const PLATFORM_MOD: &str = include_str!("../src/app/platform/mod.rs");
const PLATFORM_CLIPBOARD: &str = include_str!("../src/app/platform/clipboard.rs");
const FILE_OPS: &str = include_str!("../src/app/file_ops.rs");
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn paste_copies_copies_multiple_files_and_folders_without_touching_sources() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("target");
    fs::create_dir(&target).unwrap();

    let first = root.join("one/note.md");
    let second = root.join("two/note.md");
    write(&first, b"first");
    write(&second, b"second");
    let folder = root.join("docs");
    write(&folder.join(".docs.md"), b"# Docs\n");
    write(&folder.join("sub/child.md"), b"child");

    let copied = file_ops::paste_copies(
        &[first.clone(), second.clone(), folder.clone(), first.clone()],
        &target,
    )
    .unwrap();

    assert_eq!(
        copied,
        vec![
            target.join("note.md"),
            target.join("note-2.md"),
            target.join("docs"),
        ]
    );
    assert_eq!(fs::read(target.join("note.md")).unwrap(), b"first");
    assert_eq!(fs::read(target.join("note-2.md")).unwrap(), b"second");
    assert_eq!(fs::read(target.join("docs/.docs.md")).unwrap(), b"# Docs\n");
    assert_eq!(
        fs::read(target.join("docs/sub/child.md")).unwrap(),
        b"child"
    );
    assert_eq!(fs::read(&first).unwrap(), b"first");
    assert_eq!(fs::read(&second).unwrap(), b"second");
    assert_eq!(fs::read(folder.join(".docs.md")).unwrap(), b"# Docs\n");
}

#[test]
fn paste_copies_validates_all_sources_before_copying_anything() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("target");
    fs::create_dir(&target).unwrap();
    let valid = root.join("valid.md");
    write(&valid, b"valid");
    let missing = root.join("missing.md");

    assert!(matches!(
        file_ops::paste_copies(&[valid.clone(), missing], &target),
        Err(file_ops::FileOpError::Missing(_))
    ));
    assert!(!target.join("valid.md").exists());

    let notes = root.join("notes");
    fs::create_dir(&notes).unwrap();
    let reserved = root.join(".notes.md");
    write(&reserved, b"reserved");
    assert!(matches!(
        file_ops::paste_copies(&[valid.clone(), reserved], &notes),
        Err(file_ops::FileOpError::ReservedNote(_))
    ));
    assert!(!notes.join("valid.md").exists());

    let tree = root.join("tree");
    let nested = tree.join("nested");
    fs::create_dir_all(&nested).unwrap();
    assert!(matches!(
        file_ops::paste_copies(std::slice::from_ref(&tree), &nested),
        Err(file_ops::FileOpError::CopyIntoSelf)
    ));
    assert!(!nested.join("tree").exists());

    assert!(matches!(
        file_ops::paste_copies(&[], &target),
        Err(file_ops::FileOpError::NoFilesInClipboard)
    ));
}

#[cfg(unix)]
#[test]
fn paste_copies_rolls_back_earlier_copies_when_a_later_source_fails() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("target");
    fs::create_dir(&target).unwrap();
    let good = root.join("good.md");
    write(&good, b"good");
    let bad = root.join("bad");
    write(&bad.join("inside.md"), b"inside");
    symlink(bad.join("inside.md"), bad.join("link.md")).unwrap();

    assert!(matches!(
        file_ops::paste_copies(&[good, bad], &target),
        Err(file_ops::FileOpError::Symlink(_))
    ));
    assert!(!target.join("good.md").exists());
    assert!(!target.join("bad").exists());
}

#[test]
fn paste_copies_into_note_promotes_once_and_rewrites_references() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("topic.md");
    write(&target, b"# Topic\n[other](other.md)\n");
    write(&root.join("other.md"), b"# Other\n");
    let first = root.join("src1/note.md");
    let second = root.join("src2/note.md");
    write(&first, b"first");
    write(&second, b"second");
    let folder = root.join("folder");
    write(&folder.join("child.md"), b"child");

    let pasted =
        file_ops::paste_copies_into_note(&[first.clone(), second.clone(), folder.clone()], &target)
            .unwrap();

    assert_eq!(pasted.target_note, target);
    assert_eq!(pasted.folder, root.join("topic"));
    assert_eq!(pasted.note, root.join("topic/.topic.md"));
    assert_eq!(
        pasted.paths,
        vec![
            root.join("topic/note.md"),
            root.join("topic/note-2.md"),
            root.join("topic/folder"),
        ]
    );
    assert_eq!(pasted.sources.len(), 3);
    assert!(pasted.created_folder);
    assert!(!target.exists());
    assert_eq!(
        fs::read(&pasted.note).unwrap(),
        b"# Topic\n[other](../other.md)\n"
    );
    assert_eq!(fs::read(pasted.paths[0].as_path()).unwrap(), b"first");
    assert_eq!(fs::read(pasted.paths[1].as_path()).unwrap(), b"second");
    assert_eq!(
        fs::read(root.join("topic/folder/child.md")).unwrap(),
        b"child"
    );
    assert_eq!(fs::read(&first).unwrap(), b"first");
    assert_eq!(fs::read(&second).unwrap(), b"second");
    assert!(folder.join("child.md").is_file());

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    tree.refresh().unwrap();
    let row = tree
        .rows()
        .into_iter()
        .find(|row| row.name == "topic")
        .expect("promoted folder row");
    assert_eq!(
        paths::path_key(row.content_path.as_deref().unwrap()),
        paths::path_key(&pasted.note)
    );
    let children = tree.children_of(&pasted.folder).unwrap();
    for name in ["note.md", "note-2.md", "folder"] {
        assert!(
            children.iter().any(|child| child.name == name),
            "missing child {name}"
        );
    }
}

#[test]
fn paste_copies_into_note_rejects_self_conflicts_without_changing_target() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("topic.md");
    write(&target, b"# Topic\n");
    let source = root.join("draft.md");
    write(&source, b"# Draft\n");

    assert!(matches!(
        file_ops::paste_copies_into_note(&[source.clone(), target.clone()], &target),
        Err(file_ops::FileOpError::PasteIntoSelf)
    ));
    assert_eq!(fs::read(&target).unwrap(), b"# Topic\n");
    assert!(!root.join("topic/.topic.md").exists());
    assert!(!root.join("topic/draft.md").exists());
    assert!(source.is_file());

    let container = root.join("container");
    let nested_target = container.join("topic.md");
    write(&nested_target, b"# Nested\n");
    assert!(matches!(
        file_ops::paste_copies_into_note(std::slice::from_ref(&container), &nested_target),
        Err(file_ops::FileOpError::CopyIntoSelf)
    ));
    assert_eq!(fs::read(&nested_target).unwrap(), b"# Nested\n");
    assert!(!container.join("topic").exists());

    let conflict = root.join("conflict.md");
    write(&conflict, b"# Conflict\n");
    fs::create_dir(root.join("conflict")).unwrap();
    write(&root.join("conflict/.conflict.md"), b"existing");
    assert!(matches!(
        file_ops::paste_copies_into_note(std::slice::from_ref(&source), &conflict),
        Err(file_ops::FileOpError::AlreadyExists(_))
    ));
    assert_eq!(fs::read(&conflict).unwrap(), b"# Conflict\n");
    assert_eq!(
        fs::read(root.join("conflict/.conflict.md")).unwrap(),
        b"existing"
    );
}

#[cfg(unix)]
#[test]
fn paste_copies_into_note_rolls_back_promotion_and_children_on_failure() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let target = root.join("topic.md");
    write(&target, b"# Topic\n[other](other.md)\n");
    write(&root.join("other.md"), b"# Other\n");
    let good = root.join("good.md");
    write(&good, b"good");
    let bad = root.join("bad");
    write(&bad.join("inside.md"), b"inside");
    symlink(bad.join("inside.md"), bad.join("link.md")).unwrap();

    assert!(matches!(
        file_ops::paste_copies_into_note(&[good, bad], &target),
        Err(file_ops::FileOpError::Symlink(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"# Topic\n[other](other.md)\n");
    assert!(!root.join("topic").exists());
    assert!(!root.join("topic/.topic.md").exists());
    assert!(!root.join("topic/good.md").exists());
}

#[test]
fn system_clipboard_paste_is_wired_and_translated() {
    for needle in [
        "platform_clipboard::read_file_list()",
        "os_file_clipboard_snapshot",
        "fn has_file_paste_source(",
        "fn capture_internal_file_clipboard(",
        "fn choose_file_paste_source(",
        "fn resolve_file_paste_source(",
        "file_ops::paste_copies(",
        "file_ops::paste_copies_into_note(",
        "fn apply_pasted_note_copies(",
    ] {
        assert!(BRIDGE.contains(needle), "ui_bridge misses {needle}");
    }
    assert!(PLATFORM_MOD.contains("pub mod clipboard;"));
    assert!(PLATFORM_CLIPBOARD.contains("pub fn read_file_list()"));
    assert!(PLATFORM_CLIPBOARD.contains(".file_list()"));
    assert!(FILE_OPS.contains("pub fn paste_copies("));
    assert!(FILE_OPS.contains("pub fn paste_copies_into_note("));

    let po = PO.replace("\r\n", "\n");
    for msgid in [
        "No files in the clipboard",
        "Clipboard is unavailable: {error}",
        "Could not read clipboard files: {error}",
    ] {
        assert!(
            po.contains(&format!("msgid \"{msgid}\"")),
            "translation catalog misses {msgid}"
        );
    }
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
