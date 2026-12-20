//! P20: file-tree Copy/Cut/Paste/Delete keyboard shortcuts.

const WINDOW: &str = include_str!("../ui/app-window.slint");
const BRIDGE: &str = include_str!("../src/ui_bridge/mod.rs");

#[test]
fn folder_menu_shows_copy_cut_paste_shortcut_labels() {
    let start = WINDOW
        .find("folder-menu-content := VerticalLayout")
        .expect("folder menu content");
    let root_start = start
        + WINDOW[start..]
            .find("if root.folder-menu-on-root")
            .expect("root section of folder menu");
    let node_menu = &WINDOW[start..root_start];
    let root_menu = &WINDOW[root_start..];

    for needle in [
        "shortcut: \"Ctrl+C\";",
        "shortcut: \"Ctrl+X\";",
        "shortcut: \"Ctrl+V\";",
        "shortcut: \"Delete\";",
    ] {
        assert!(node_menu.contains(needle), "node menu misses {needle}");
    }
    assert!(root_menu.contains("shortcut: \"Ctrl+V\";"));
    assert!(!root_menu.contains("shortcut: \"Ctrl+C\";"));
    assert!(!root_menu.contains("shortcut: \"Ctrl+X\";"));
    assert!(!root_menu.contains("shortcut: \"Delete\";"));
    assert!(WINDOW.contains("callback folder-empty-clicked();"));
    assert!(WINDOW.contains("clicked => { root.folder-empty-clicked(); }"));
}

#[test]
fn file_tree_shortcuts_are_wired_before_ime_and_cleared_by_editor_input() {
    for needle in [
        "folder_keyboard_target",
        "folder_keyboard_active",
        "fn set_folder_keyboard_target(",
        "fn clear_folder_keyboard_selection(",
        "fn select_folder_row_target(",
        "fn rebase_folder_keyboard_target(",
        "fn handle_folder_tree_shortcut(",
        "fn folder_shortcut_action(",
        "fn perform_folder_clipboard(",
        "fn perform_folder_paste(",
        "FolderShortcutAction::Delete => request_folder_delete(ui, shared, target),",
        "fn request_folder_delete(",
        "fn folder_context_delete(",
        "if handle_folder_tree_shortcut(",
        "set_folder_keyboard_target(shared, menu_target.clone());",
        "ui.on_folder_empty_clicked(",
        "fn select_folder_empty_root(",
        "fn select_folder_root_target(",
        "fn is_modifier_key(",
    ] {
        assert!(BRIDGE.contains(needle), "ui_bridge misses {needle}");
    }
    let shortcut_pos = BRIDGE
        .find("if handle_folder_tree_shortcut(")
        .expect("shortcut call");
    let ime_pos = BRIDGE
        .find("if linux_ime_process_key(&ui, &shared, &ime_timer")
        .expect("IME call");
    assert!(
        shortcut_pos < ime_pos,
        "file-tree shortcuts must run before IME composition handling"
    );
}

#[test]
fn delete_shortcut_reuses_the_context_delete_flow() {
    let context_start = BRIDGE
        .find("fn folder_context_delete(")
        .expect("context delete function");
    let request_start = BRIDGE
        .find("fn request_folder_delete(")
        .expect("shared delete request function");
    let confirm_start = BRIDGE
        .find("fn confirm_folder_delete(")
        .expect("confirm delete function");
    assert!(context_start < request_start && request_start < confirm_start);
    let context_body = &BRIDGE[context_start..request_start];
    assert!(context_body.contains("request_folder_delete(ui, shared, target);"));
    let request_body = &BRIDGE[request_start..confirm_start];
    for needle in [
        "if shared.tabs.borrow().is_closing() || target.is_root {",
        "dirty_tabs_under(&target.path)",
        "pending_folder_delete",
        "set_folder_delete_visible(true)",
        "invoke_focus_folder_delete()",
    ] {
        assert!(
            request_body.contains(needle),
            "shared delete request misses {needle}"
        );
    }
}
