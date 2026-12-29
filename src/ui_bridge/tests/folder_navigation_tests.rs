use super::*;

fn press(ui: &AppWindow, text: &str) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
}

fn build_ui(shared: &Shared) -> (AppWindow, Rc<Timer>) {
    let ui = AppWindow::new().unwrap();
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, shared, &ime_timer);
    refresh_folder(&ui, shared);
    load_active_tab(&ui, shared);
    ui.set_folder_sidebar_visible(true);
    ui.show().unwrap();
    ui.invoke_focus_folder_tree();
    (ui, ime_timer)
}

fn sample_workspace() -> (tempfile::TempDir, PathBuf, Shared, AppWindow, Rc<Timer>) {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    std::fs::create_dir(root.join("alpha")).unwrap();
    std::fs::write(root.join("alpha/one.md"), "# One\n").unwrap();
    std::fs::write(root.join("beta.md"), "# Beta\n").unwrap();
    std::fs::write(root.join("zeta.md"), "# Zeta\n").unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    // Scan alpha once and collapse it so keyboard expansion can run
    // synchronously without scheduling the background worker.
    let alpha = tree
        .rows()
        .iter()
        .position(|row| row.name == "alpha")
        .unwrap();
    tree.toggle(alpha).unwrap();
    let alpha = tree
        .rows()
        .iter()
        .position(|row| row.name == "alpha")
        .unwrap();
    tree.toggle(alpha).unwrap();
    assert_eq!(tree.row_count(), 3);
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        tree,
        Some(root.clone()),
    );
    let (ui, timer) = build_ui(&shared);
    (directory, root, shared, ui, timer)
}

fn cursor_path(shared: &Shared) -> Option<PathBuf> {
    let selection = shared.folder_selection.borrow();
    selection
        .as_ref()
        .filter(|target| !target.is_root)
        .map(|target| target.path.clone())
}

fn cursor_rows(shared: &Shared) -> Vec<usize> {
    (0..shared.folder_model.row_count())
        .filter(|index| {
            shared
                .folder_model
                .row_data(*index)
                .is_some_and(|entry| entry.cursor)
        })
        .collect()
}

fn row_names(shared: &Shared) -> Vec<String> {
    (0..shared.folder_model.row_count())
        .filter_map(|index| shared.folder_model.row_data(index))
        .map(|entry| entry.name.to_string())
        .collect()
}

#[test]
fn folder_navigation_maps_plain_keys_only() {
    assert_eq!(
        folder_navigation_action("\u{F700}", false, false, false),
        Some(FolderNavigationAction::Up)
    );
    assert_eq!(
        folder_navigation_action("\u{F701}", false, false, false),
        Some(FolderNavigationAction::Down)
    );
    assert_eq!(
        folder_navigation_action("\u{F702}", false, false, false),
        Some(FolderNavigationAction::Left)
    );
    assert_eq!(
        folder_navigation_action("\u{F703}", false, false, false),
        Some(FolderNavigationAction::Right)
    );
    assert_eq!(
        folder_navigation_action("\u{F729}", false, false, false),
        Some(FolderNavigationAction::Home)
    );
    assert_eq!(
        folder_navigation_action("\u{F72B}", false, false, false),
        Some(FolderNavigationAction::End)
    );
    assert_eq!(
        folder_navigation_action("\u{000a}", false, false, false),
        Some(FolderNavigationAction::Activate)
    );
    assert_eq!(
        folder_navigation_action(" ", false, false, false),
        Some(FolderNavigationAction::Toggle)
    );
    assert_eq!(
        folder_navigation_action("\u{001b}", false, false, false),
        Some(FolderNavigationAction::Leave)
    );
    assert_eq!(
        folder_navigation_action("\u{F705}", false, false, false),
        Some(FolderNavigationAction::Rename)
    );
    assert_eq!(
        folder_navigation_action("\u{F735}", false, false, false),
        Some(FolderNavigationAction::OpenMenu)
    );
    assert_eq!(
        folder_navigation_action("\u{F70D}", false, true, false),
        Some(FolderNavigationAction::OpenMenu)
    );
    assert_eq!(
        folder_navigation_action("\u{F70D}", false, false, false),
        None
    );
    assert_eq!(
        folder_navigation_action("\u{F705}", false, true, false),
        None
    );
    assert_eq!(folder_navigation_action("a", false, false, false), None);
    assert_eq!(
        folder_navigation_action("\u{F701}", true, false, false),
        None
    );
    assert_eq!(
        folder_navigation_action("\u{F701}", false, true, false),
        None
    );
    assert_eq!(
        folder_navigation_action("\u{F701}", false, false, true),
        None
    );
    assert_eq!(
        folder_navigation_action("\u{7f}", false, false, false),
        None
    );
}

#[test]
fn arrow_keys_move_cursor_expand_and_collapse_directories() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    assert!(ui.get_folder_tree_focused());
    assert!(cursor_path(&shared).is_none());
    assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);

    press(&ui, "\u{F701}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(cursor_rows(&shared), vec![0]);

    press(&ui, "\u{F700}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(cursor_rows(&shared), vec![0]);

    press(&ui, "\u{F703}");
    assert_eq!(row_names(&shared), ["alpha", "one", "beta", "zeta"]);
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(cursor_rows(&shared), vec![0]);

    press(&ui, "\u{F703}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha/one.md")));
    assert_eq!(cursor_rows(&shared), vec![1]);

    press(&ui, "\u{F702}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(cursor_rows(&shared), vec![0]);

    press(&ui, "\u{F702}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);
    assert_eq!(cursor_rows(&shared), vec![0]);

    // Selecting the cursor row back to the ancestor when a refresh hides
    // the node keeps the path-anchored cursor valid.
    press(&ui, "\u{F703}");
    press(&ui, "\u{F703}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha/one.md")));
    shared.folder.borrow_mut().toggle(0).unwrap();
    refresh_folder(&ui, &shared);
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(cursor_rows(&shared), vec![0]);
    assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);

    press(&ui, " ");
    assert_eq!(row_names(&shared), ["alpha", "one", "beta", "zeta"]);
    press(&ui, " ");
    assert_eq!(row_names(&shared), ["alpha", "beta", "zeta"]);

    press(&ui, "\u{F72B}");
    assert_eq!(cursor_path(&shared), Some(root.join("zeta.md")));
    assert_eq!(cursor_rows(&shared), vec![2]);
    press(&ui, "\u{F729}");
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));
    assert_eq!(cursor_rows(&shared), vec![0]);
    assert!(ui.get_folder_tree_focused());
}

#[test]
fn enter_opens_the_cursor_file_and_escape_returns_focus_to_editor() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    press(&ui, "\u{F729}");
    press(&ui, "\u{F701}");
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

    press(&ui, "\u{000a}");
    assert_eq!(
        shared.tabs.borrow().path(),
        Some(root.join("beta.md").as_path())
    );
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

    press(&ui, "\u{001b}");
    assert!(cursor_path(&shared).is_none());
    assert!(cursor_rows(&shared).is_empty());
    assert!(!ui.get_folder_tree_focused());
    assert!(ui.get_hidden_focused());
}

#[test]
fn keyboard_navigation_crosses_page_boundaries_and_end_reaches_the_last_row() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    for index in 0..300 {
        std::fs::write(
            root.join(format!("file-{index:03}.md")),
            format!("# File {index}\n"),
        )
        .unwrap();
    }
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        tree,
        Some(root.clone()),
    );
    let (ui, _timer) = build_ui(&shared);
    assert_eq!(shared.folder_model.row_count(), FOLDER_PAGE_ROWS);

    assert!(select_folder_cursor_index(
        &ui,
        &shared,
        FOLDER_PAGE_ROWS - 1
    ));
    assert_eq!(
        cursor_path(&shared),
        Some(root.join(format!("file-{:03}.md", FOLDER_PAGE_ROWS - 1)))
    );
    press(&ui, "\u{F701}");
    assert_eq!(
        cursor_path(&shared),
        Some(root.join(format!("file-{FOLDER_PAGE_ROWS:03}.md")))
    );
    assert_eq!(shared.folder_model.row_count(), 300);
    assert_eq!(cursor_rows(&shared), vec![FOLDER_PAGE_ROWS]);

    press(&ui, "\u{F72B}");
    assert_eq!(cursor_path(&shared), Some(root.join("file-299.md")));
    assert_eq!(cursor_rows(&shared), vec![299]);

    press(&ui, "\u{F729}");
    assert_eq!(cursor_path(&shared), Some(root.join("file-000.md")));
    assert_eq!(cursor_rows(&shared), vec![0]);
}

#[test]
fn f2_renames_cursor_node_and_returns_focus_to_tree() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    press(&ui, "\u{F729}");
    press(&ui, "\u{F701}");
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

    press(&ui, "\u{F705}");
    assert!(ui.get_folder_name_visible());
    assert_eq!(ui.get_folder_name_kind(), 2);
    assert!(!ui.get_folder_tree_focused());
    ui.set_folder_name_value("renamed".into());
    confirm_folder_name(&ui, &shared);
    assert!(!ui.get_folder_name_visible());
    assert!(root.join("renamed.md").is_file());
    assert!(!root.join("beta.md").exists());
    assert_eq!(cursor_path(&shared), Some(root.join("renamed.md")));
    assert_eq!(cursor_rows(&shared), vec![1]);
    assert!(ui.get_folder_tree_focused());

    press(&ui, "\u{F705}");
    assert!(ui.get_folder_name_visible());
    cancel_folder_name(&ui, &shared);
    assert!(!ui.get_folder_name_visible());
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(root.join("renamed.md")));

    select_folder_empty_root(&shared);
    focus_folder_tree_if_visible(&ui, &shared);
    assert!(ui.get_folder_root_cursor());
    press(&ui, "\u{F705}");
    assert!(!ui.get_folder_name_visible());
    assert!(ui.get_folder_tree_focused());
    assert!(ui.get_folder_root_cursor());
}

#[test]
fn keyboard_menu_opens_navigates_and_returns_focus_to_tree() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    press(&ui, "\u{F729}");
    press(&ui, "\u{F701}");
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

    press(&ui, "\u{F735}");
    assert!(ui.get_folder_menu_visible());
    assert!(ui.get_folder_menu_on_node());
    assert_eq!(ui.get_folder_menu_selected(), 0);
    press(&ui, "\u{F701}");
    assert_eq!(ui.get_folder_menu_selected(), 1);
    press(&ui, "\u{F700}");
    assert_eq!(ui.get_folder_menu_selected(), 0);
    press(&ui, "\u{F72B}");
    assert_eq!(ui.get_folder_menu_selected(), 12);
    press(&ui, "\u{F729}");
    assert_eq!(ui.get_folder_menu_selected(), 0);
    press(&ui, "\u{001b}");
    assert!(!ui.get_folder_menu_visible());
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));
    assert_eq!(cursor_rows(&shared), vec![1]);

    // Return on the initially selected Open item opens the node file and
    // puts focus back in the tree.
    press(&ui, "\u{F735}");
    assert!(ui.get_folder_menu_visible());
    press(&ui, "\u{000a}");
    assert!(!ui.get_folder_menu_visible());
    assert_eq!(
        shared.tabs.borrow().path(),
        Some(root.join("beta.md").as_path())
    );
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

    // Shift+F10 is the alternative context-menu chord; navigate to Rename
    // and verify the keyboard origin survives the dialog and its cancel.
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: "\u{10}".into(),
    });
    press(&ui, "\u{F70D}");
    ui.window().dispatch_event(WindowEvent::KeyReleased {
        text: "\u{10}".into(),
    });
    assert!(ui.get_folder_menu_visible());
    for _ in 0..20 {
        if ui.get_folder_menu_selected() == 11 {
            break;
        }
        press(&ui, "\u{F701}");
    }
    assert_eq!(ui.get_folder_menu_selected(), 11);
    press(&ui, "\u{000a}");
    assert!(ui.get_folder_name_visible());
    assert_eq!(ui.get_folder_name_kind(), 2);
    cancel_folder_name(&ui, &shared);
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));
}

#[test]
fn file_tree_button_hides_visible_sidebar_even_with_editor_focus() {
    let (_directory, _root, _shared, ui, _timer) = sample_workspace();
    assert!(ui.get_folder_sidebar_visible());
    ui.invoke_focus_editor();
    assert!(!ui.get_folder_tree_focused());

    ui.invoke_file_tree_requested();
    assert!(!ui.get_folder_sidebar_visible());
    assert!(!ui.get_folder_tree_focused());
    assert!(ui.get_hidden_focused());

    ui.invoke_file_tree_requested();
    assert!(ui.get_folder_sidebar_visible());
    assert!(ui.get_folder_tree_focused());
}

#[test]
fn shortcut_enters_visible_tree_and_selects_the_active_row() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    let beta = root.join("beta.md");
    shared.tabs.borrow_mut().open_in_new_tab(&beta).unwrap();
    refresh_folder_active(&shared, true);
    ui.invoke_focus_editor();
    assert!(!ui.get_folder_tree_focused());
    assert!(ui.get_folder_sidebar_visible());

    toggle_folder_sidebar(&ui, &shared);
    assert!(ui.get_folder_sidebar_visible());
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(beta.clone()));
    assert_eq!(cursor_rows(&shared), vec![1]);

    toggle_folder_sidebar(&ui, &shared);
    assert!(!ui.get_folder_sidebar_visible());
    assert!(!ui.get_folder_tree_focused());
    assert!(ui.get_hidden_focused());

    toggle_folder_sidebar(&ui, &shared);
    assert!(ui.get_folder_sidebar_visible());
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(beta));
    assert_eq!(cursor_rows(&shared), vec![1]);
}

#[test]
fn root_cursor_has_a_focus_state_and_keyboard_menu() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    select_folder_empty_root(&shared);
    focus_folder_tree_if_visible(&ui, &shared);
    assert!(ui.get_folder_root_cursor());
    assert!(ui.get_folder_tree_focused());

    press(&ui, "\u{F700}");
    assert!(ui.get_folder_root_cursor());
    press(&ui, "\u{F701}");
    assert!(!ui.get_folder_root_cursor());
    assert_eq!(cursor_path(&shared), Some(root.join("alpha")));

    select_folder_empty_root(&shared);
    focus_folder_tree_if_visible(&ui, &shared);
    press(&ui, "\u{F735}");
    assert!(ui.get_folder_menu_visible());
    assert!(ui.get_folder_menu_on_root());
    assert_eq!(ui.get_folder_menu_selected(), 0);
    press(&ui, "\u{001b}");
    assert!(!ui.get_folder_menu_visible());
    assert!(ui.get_folder_tree_focused());
    assert!(ui.get_folder_root_cursor());
}

#[test]
fn delete_dialog_cancel_and_fallback_keep_keyboard_tree_state() {
    let (_directory, root, shared, ui, _timer) = sample_workspace();
    press(&ui, "\u{F729}");
    press(&ui, "\u{F701}");
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));

    press(&ui, "\u{7f}");
    assert!(ui.get_folder_delete_visible());
    cancel_folder_delete(&ui, &shared);
    assert!(!ui.get_folder_delete_visible());
    assert!(ui.get_folder_tree_focused());
    assert_eq!(cursor_path(&shared), Some(root.join("beta.md")));
    assert_eq!(cursor_rows(&shared), vec![1]);

    select_folder_empty_root(&shared);
    focus_folder_tree_if_visible(&ui, &shared);
    press(&ui, "\u{7f}");
    assert!(!ui.get_folder_delete_visible());
    assert!(ui.get_folder_tree_focused());
    assert!(ui.get_folder_root_cursor());

    // Deleting a top-level node falls back to the workspace root; a
    // nested node falls back to its visible parent directory row.
    clear_folder_selection(&shared);
    select_folder_fallback_after_delete(&shared, &root.join("beta.md"));
    assert!(
        shared
            .folder_selection
            .borrow()
            .as_ref()
            .is_some_and(|t| t.is_root)
    );
    clear_folder_selection(&shared);
    select_folder_fallback_after_delete(&shared, &root.join("alpha/one.md"));
    let target = shared.folder_selection.borrow().clone().unwrap();
    assert_eq!(target.path, root.join("alpha"));
    assert!(target.is_dir);
    assert!(!target.is_root);
    assert_eq!(cursor_rows(&shared), vec![0]);
}
