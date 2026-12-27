//! P20: file-tree Copy/Cut/Paste/Delete keyboard shortcuts.

mod ui_source;

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));

#[test]
fn folder_menu_shows_copy_cut_paste_shortcut_labels() {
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
    assert!(crate::ui_source::window().contains("callback folder-empty-clicked();"));
    assert!(crate::ui_source::window().contains("clicked => { root.folder-empty-clicked(); }"));
}

#[test]
fn file_tree_shortcuts_are_routed_by_the_focus_scope() {
    for needle in [
        "callback folder-key-pressed(string, bool, bool, bool) -> bool;",
        "callback focus-folder-tree();",
        "out property <bool> folder-tree-focused: folder-tree-focus.has-focus;",
        "folder-tree-focus := FocusScope {",
        "focus-on-tab-navigation: false;",
        "if (root.folder-key-pressed(",
        "focus-folder-tree => {\n        folder-pane.focus-tree();\n    }",
        "public function focus-tree() {",
        "folder-tree-focus.focus();",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window misses {needle}"
        );
    }

    for needle in [
        "folder_selection",
        "fn set_folder_selection(",
        "fn clear_folder_selection(",
        "fn select_folder_row_target(",
        "fn rebase_folder_selection(",
        "fn handle_folder_tree_key_event(",
        "fn forward_folder_tree_key_to_editor(",
        "fn handle_editor_key_event(",
        "fn folder_shortcut_action(",
        "fn perform_folder_clipboard(",
        "fn perform_folder_paste(",
        "request_folder_delete(ui, shared, target);",
        "fn request_folder_delete(",
        "fn folder_context_delete(",
        "ui.on_folder_key_pressed(",
        "ui.on_folder_empty_clicked(",
        "fn select_folder_empty_root(",
        "fn select_folder_root_target(",
        "fn is_modifier_key(",
        "fn focus_folder_tree_if_visible(",
    ] {
        assert!(BRIDGE.contains(needle), "ui_bridge misses {needle}");
    }
    assert!(
        !BRIDGE.contains("folder_keyboard_active"),
        "the implicit tree shortcut flag must stay removed"
    );
    assert!(
        !BRIDGE.contains("handle_folder_tree_shortcut"),
        "folder shortcuts must not be intercepted by the editor key handler"
    );

    let editor_start = BRIDGE
        .find("ui.on_editor_key({")
        .expect("editor key wiring");
    let editor_end = editor_start
        + BRIDGE[editor_start..]
            .find("    });")
            .expect("editor key callback end");
    let editor_handler = &BRIDGE[editor_start..editor_end];
    assert!(editor_handler.contains("handle_editor_key_event("));
    assert!(!editor_handler.contains("folder_shortcut"));
    assert!(!editor_handler.contains("folder_selection"));

    let folder_handler_start = BRIDGE
        .find("fn handle_folder_tree_key_event(")
        .expect("folder key handler");
    let folder_handler_end = folder_handler_start
        + BRIDGE[folder_handler_start..]
            .find("\n}\n")
            .expect("end of folder key handler");
    let folder_handler = &BRIDGE[folder_handler_start..folder_handler_end];
    assert!(folder_handler.contains("folder_shortcut_action("));
    assert!(folder_handler.contains("forward_folder_tree_key_to_editor("));
    assert!(folder_handler.contains("focus_folder_tree_if_visible(ui, shared);"));
    for needle in [
        "ui.on_folder_row_clicked({",
        "ui.on_folder_row_toggle_requested({",
        "ui.on_folder_root_open_requested({",
        "ui.on_folder_empty_clicked({",
    ] {
        let start = BRIDGE.find(needle).expect(needle);
        let end = start + BRIDGE[start..].find("    });").expect("callback end");
        assert!(
            BRIDGE[start..end].contains("focus_folder_tree_if_visible(&ui, &shared);"),
            "{needle} must put focus back on the tree"
        );
    }
    let forward_start = BRIDGE
        .find("fn forward_folder_tree_key_to_editor(")
        .expect("key transfer helper");
    let forward_end = forward_start
        + BRIDGE[forward_start..]
            .find("\n}\n")
            .expect("end of key transfer helper");
    let forward = &BRIDGE[forward_start..forward_end];
    assert!(forward.contains("clear_folder_selection(shared);"));
    assert!(forward.contains("ui.invoke_focus_editor();"));
    assert!(forward.contains("handle_editor_key_event("));
    assert!(forward.contains("dispatch_event(WindowEvent::KeyPressed"));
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

#[test]
fn file_tree_keyboard_navigation_is_wired_through_the_focus_scope() {
    for needle in [
        "fn folder_navigation_action(",
        "fn handle_folder_tree_navigation(",
        "fn ensure_folder_row_published(",
        "fn schedule_folder_row_visible(",
        "fn select_folder_cursor_index(",
        "fn reconcile_folder_selection(",
        "fn folder_cursor_row_path(",
        "fn update_folder_cursor_markers(",
        "ui.invoke_ensure_folder_row_visible(index);",
        "fn finish_folder_keyboard_flow(",
        "fn folder_menu_commands(",
        "fn execute_folder_menu_command(",
        "fn handle_folder_menu_key_event(",
        "fn open_folder_menu_from_keyboard(",
        "fn focus_folder_tree_entry(",
        "fn sync_folder_root_cursor(",
        "ui.on_folder_menu_key_pressed(",
    ] {
        assert!(BRIDGE.contains(needle), "ui_bridge misses {needle}");
    }
    for needle in [
        "cursor: bool,",
        "public function ensure-folder-row-visible",
        "root.folder-tree-focused && entry.cursor",
        "callback folder-menu-key-pressed(string, bool, bool, bool) -> bool;",
        "selected: root.folder-menu-selected ==",
        "in-out property <int> folder-menu-selected: -1;",
        "in-out property <bool> folder-root-cursor: false;",
        "root.folder-root-cursor",
        "folder-menu-key-pressed(",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window misses {needle}"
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
