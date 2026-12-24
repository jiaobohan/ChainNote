use super::*;

fn setup_three_tabs() -> (tempfile::TempDir, AppWindow, Shared, TabId) {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    std::fs::create_dir_all(&root).unwrap();
    let mut manager = TabManager::new();
    for name in ["a.md", "b.md", "c.md"] {
        let path = root.join(name);
        std::fs::write(&path, "line\n".repeat(240)).unwrap();
        manager.open_in_new_tab(&path).unwrap();
    }
    let active_id = manager.active_id();
    let shared = Shared::new(
        manager,
        Settings::default(),
        FolderTree::default(),
        Some(root),
    );
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(700.0, 800.0));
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
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_tabs(&ui, &shared);
    ui.show().unwrap();
    load_active_tab(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert!(
        ui.get_editor_content_height() > ui.get_editor_visible_height(),
        "the test document must be scrollable"
    );
    (directory, ui, shared, active_id)
}

#[test]
fn closing_other_tabs_keeps_the_active_editor_viewport() {
    let (_directory, ui, shared, active_id) = setup_three_tabs();
    ui.set_wysiwyg_scroll_y(-500.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));

    *shared.tab_menu_target.borrow_mut() = Some(active_id);
    tab_menu_close_others(&ui, &shared);

    assert_eq!(shared.tabs.borrow().tab_count(), 1);
    assert_eq!(shared.tabs.borrow().active_id(), active_id);
    assert_viewport(&ui, -500.0, "closing other tabs");
    assert!((shared.tabs.borrow().active_view().wysiwyg_scroll + 500.0).abs() < 0.5);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert_viewport(&ui, -500.0, "closing other tabs after timers settle");
}

#[test]
fn resolving_a_dirty_close_prompt_keeps_the_origin_editor_viewport() {
    let (_directory, ui, shared, active_id) = setup_three_tabs();
    let dirty_id = shared.tabs.borrow().tabs()[0].id();
    {
        let mut tabs = shared.tabs.borrow_mut();
        assert!(tabs.activate(0));
        tabs.on_full_text_edited_with_cursor("dirty\n".to_owned(), 6, 6);
        assert!(tabs.activate(2));
    }
    ui.set_wysiwyg_scroll_y(-500.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));

    *shared.tab_menu_target.borrow_mut() = Some(active_id);
    tab_menu_close_others(&ui, &shared);
    assert_eq!(shared.tabs.borrow().active_id(), dirty_id);
    assert!(ui.get_unsaved_visible());

    resolve_discard(&ui, &shared);

    assert_eq!(shared.tabs.borrow().tab_count(), 1);
    assert_eq!(shared.tabs.borrow().active_id(), active_id);
    assert_viewport(&ui, -500.0, "resolving a dirty close prompt");
}

#[test]
fn closing_an_inactive_tab_keeps_the_active_editor_viewport() {
    let (_directory, ui, shared, active_id) = setup_three_tabs();
    ui.set_wysiwyg_scroll_y(-500.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let inactive_index = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .position(|tab| tab.id() != active_id)
        .expect("inactive tab");

    request_close_tab_index(&ui, &shared, inactive_index as i32);

    assert_eq!(shared.tabs.borrow().tab_count(), 2);
    assert_eq!(shared.tabs.borrow().active_id(), active_id);
    assert_viewport(&ui, -500.0, "closing an inactive tab");
}

fn assert_viewport(ui: &AppWindow, expected: f32, action: &str) {
    let actual = ui.get_wysiwyg_scroll_y();
    assert!(
        (actual - expected).abs() < 0.5,
        "{action} must keep the active viewport: expected {expected}, got {actual}"
    );
}
