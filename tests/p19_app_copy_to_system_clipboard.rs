//! P19: publish an in-app file-tree Copy to the system file clipboard so the
//! operating system file manager can paste a copy.

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const PLATFORM_CLIPBOARD: &str = include_str!("../src/app/platform/clipboard.rs");
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

#[test]
fn app_copy_publishes_only_copy_paths_to_the_system_clipboard() {
    for needle in [
        "platform_clipboard::write_file_list",
        "entry.action == file_ops::ClipboardAction::Copy",
        "capture_internal_file_clipboard_with",
        "std::slice::from_ref(&source)",
    ] {
        assert!(BRIDGE.contains(needle), "ui_bridge misses {needle}");
    }
    for needle in [
        "pub fn write_file_list(",
        ".file_list(&paths)",
        "pub fn write_file_list_with(",
        "FileClipboardError::Write",
    ] {
        assert!(
            PLATFORM_CLIPBOARD.contains(needle),
            "platform clipboard misses {needle}"
        );
    }

    let po = PO.replace("\r\n", "\n");
    assert!(
        po.contains("msgid \"Could not write clipboard files: {error}\""),
        "translation catalog misses the system clipboard write error"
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
