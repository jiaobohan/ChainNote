//! P19: publish an in-app file-tree Copy to the system file clipboard so the
//! operating system file manager can paste a copy.

const BRIDGE: &str = include_str!("../src/ui_bridge/mod.rs");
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
