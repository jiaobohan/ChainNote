use super::*;

fn setup_window(text: &str, cursor: usize) -> (tempfile::TempDir, AppWindow, Shared, PathBuf) {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("note.md");
    std::fs::write(&path, text).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&path).unwrap();
    {
        let controller = manager.active_mut();
        controller.update_cursor(cursor, cursor);
    }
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
    (directory, ui, shared, path)
}

fn setup_document(text: &str, cursor: usize) -> (tempfile::TempDir, AppWindow, Shared, PathBuf) {
    let document = setup_window(text, cursor);
    assert!(
        document.1.get_editor_content_height() > document.1.get_editor_visible_height(),
        "the test document must be scrollable"
    );
    document
}

#[test]
fn rewrapping_at_the_top_does_not_pull_the_caret_into_view() {
    let (_directory, ui, shared, _path) = setup_document(&"line\n".repeat(240), 0);
    let end = shared.tabs.borrow().document().text().len();
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .update_cursor(end, end);
    ui.set_wysiwyg_scroll_y(0.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));

    wysiwyg::rewrap(&ui, &shared, Some(420.0));

    assert_eq!(
        ui.get_wysiwyg_scroll_y(),
        0.0,
        "rewrapping at the top must not scroll to an off-screen caret"
    );
}

#[test]
fn save_as_keeps_the_reading_position() {
    let (directory, ui, shared, _path) = setup_document(&"line\n".repeat(240), 0);
    ui.set_wysiwyg_scroll_y(-500.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let destination = directory.path().join("saved-as.md");

    let saved = save_as_current_with_picker(&ui, &shared, |_, _| Some(destination.clone()));

    assert_eq!(saved, Some(destination));
    assert!(
        (ui.get_wysiwyg_scroll_y() + 500.0).abs() < 1.0,
        "Save As must keep the reading position, got {}",
        ui.get_wysiwyg_scroll_y()
    );
}

#[test]
fn changing_font_size_keeps_the_top_source_row() {
    let (_directory, ui, shared, _path) = setup_document(&"line\n".repeat(240), 0);
    let end = shared.tabs.borrow().document().text().len();
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .update_cursor(end, end);
    ui.set_wysiwyg_scroll_y(-500.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let before = viewport_source_row(&ui, &shared);
    let mut settings = shared.settings.borrow().clone();
    settings.editor.font_size = 18.0;

    apply_settings(&ui, &shared, settings, false);

    let after = viewport_source_row(&ui, &shared);
    assert_eq!(
        after, before,
        "changing font size must keep the top source row, and must not jump to the off-screen caret"
    );
}

fn viewport_source_row(ui: &AppWindow, shared: &Shared) -> usize {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref().expect("layout");
    let rows_at = ui.get_editor_estimate_rows().max(1) as f32;
    let average = (ui.get_editor_content_height() / rows_at).max(1.0);
    let scroll = -ui.get_wysiwyg_scroll_y();
    let derived = (scroll / average).floor().max(0.0) as usize;
    let reported = ui.get_editor_first_row();
    let visual = if reported >= 0 && (reported as f32 - derived as f32).abs() <= 2.0 {
        reported as usize
    } else {
        derived
    };
    let (row, _line) = layout.row_for_visual(visual).expect("visible row");
    layout.row(row).source_start()
}

#[test]
fn editing_a_short_document_keeps_the_scrollbar_hidden_and_scroll_at_zero() {
    let (_directory, ui, shared, _path) = setup_window("short doc\n", 0);
    let assert_at_top = |ui: &AppWindow, label: &str| {
        let visible = ui.get_editor_visible_height();
        let model_height = ui.get_editor_scroll_content_height();
        assert!(
            model_height <= visible + 0.5,
            "{label}: row model must fit the viewport ({model_height} > {visible})"
        );
        ui.invoke_scroll_bottom();
        ui.invoke_scroll_wysiwyg_to(40.0);
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            0.0,
            "{label}: a short document must stay at the top"
        );
    };

    assert_at_top(&ui, "initial");
    let mut saw_estimate_over_viewport = false;
    for step in 0..10 {
        let end = shared.tabs.borrow().document().text().len();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(end, end);
        wysiwyg::insert_newline(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        saw_estimate_over_viewport |=
            ui.get_editor_content_height() > ui.get_editor_visible_height();
        assert_at_top(&ui, &format!("insert {step}"));
    }
    assert!(
        saw_estimate_over_viewport,
        "the fixture must exercise ListView estimate float rounding"
    );
    for step in 0..10 {
        let end = shared.tabs.borrow().document().text().len();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(end, end);
        wysiwyg::delete_backward(&ui, &shared);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
        assert_at_top(&ui, &format!("delete {step}"));
    }
}

#[test]
fn content_above_three_quarters_of_the_viewport_is_scrollable() {
    let (_directory, ui, shared, _path) = setup_window("short doc\n", 0);
    let visible = ui.get_editor_visible_height();
    let mut inserted = 0;
    loop {
        let content_height = shared
            .wysiwyg
            .borrow()
            .layout
            .as_ref()
            .expect("layout")
            .total_height;
        if content_height > visible * 0.75 {
            break;
        }
        let end = shared.tabs.borrow().document().text().len();
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .update_cursor(end, end);
        wysiwyg::insert_newline(&ui, &shared);
        inserted += 1;
        assert!(
            inserted < 100,
            "fixture grew without crossing the threshold"
        );
    }
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let content_height = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .expect("layout")
        .total_height;
    assert!(
        content_height > visible * 0.75 && content_height < visible,
        "fixture must sit between three quarters and the full viewport"
    );
    assert!(
        ui.get_editor_scroll_content_height() > visible + 0.5,
        "row model must gain the scroll-past-end tail above the threshold"
    );
    ui.invoke_scroll_bottom();
    assert!(
        ui.get_wysiwyg_scroll_y() < -1.0,
        "a document above three quarters of the viewport must scroll, got {}",
        ui.get_wysiwyg_scroll_y()
    );
}
