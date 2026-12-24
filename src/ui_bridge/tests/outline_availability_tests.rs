use std::fs;

use super::*;

#[test]
fn outline_list_is_empty_for_source_and_non_markdown_tabs() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let markdown = directory.path().join("note.md");
    fs::write(&markdown, "# One\n\nbody\n\n## Two\n").unwrap();
    let text = directory.path().join("note.txt");
    fs::write(&text, "# Not an outline heading\n").unwrap();

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&markdown).unwrap();
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let ui = AppWindow::new().unwrap();
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));

    refresh_document_meta(&ui, &shared);
    assert_eq!(shared.outline_model.row_count(), 2);

    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_view_mode(ViewMode::Source);
    refresh_ui_status(&ui, &shared);
    assert_eq!(shared.outline_model.row_count(), 0);
    assert_eq!(ui.get_outline_active_index(), -1);
    assert_eq!(
        shared.outline.borrow().len(),
        2,
        "Source keeps the cached Markdown outline for toggling back"
    );

    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_view_mode(ViewMode::Wysiwyg);
    refresh_ui_status(&ui, &shared);
    assert_eq!(shared.outline_model.row_count(), 2);

    shared.tabs.borrow_mut().open_in_new_tab(&text).unwrap();
    shared.meta_key.set(None);
    shared.clear_analysis_cache();
    refresh_document_meta(&ui, &shared);
    assert_eq!(shared.outline_model.row_count(), 0);
    assert_eq!(
        shared.outline.borrow().len(),
        1,
        "analysis still runs for the word count"
    );

    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_view_mode(ViewMode::Wysiwyg);
    refresh_ui_status(&ui, &shared);
    assert_eq!(
        shared.outline_model.row_count(),
        0,
        "non-Markdown stays empty in manual Wysiwyg"
    );
    assert_eq!(ui.get_outline_active_index(), -1);

    let markdown_index = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .position(|tab| tab.controller().path() == Some(markdown.as_path()))
        .expect("markdown tab");
    shared.tabs.borrow_mut().activate(markdown_index);
    shared.meta_key.set(None);
    shared.clear_analysis_cache();
    refresh_document_meta(&ui, &shared);
    assert_eq!(shared.outline_model.row_count(), 2);
}

#[test]
fn outline_model_lists_blockquote_headings_and_folds_by_level() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let markdown = directory.path().join("note.md");
    fs::write(
        &markdown,
        "# One\n\n> ## Quoted\n>\n> > ### Nested quote\n\n## Two\n",
    )
    .unwrap();

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&markdown).unwrap();
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let ui = AppWindow::new().unwrap();
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));

    refresh_document_meta(&ui, &shared);
    let entries = |shared: &Shared| {
        (0..shared.outline_model.row_count())
            .map(|index| shared.outline_model.row_data(index).unwrap())
            .collect::<Vec<_>>()
    };
    let initial = entries(&shared);
    let texts: Vec<&str> = initial.iter().map(|entry| entry.text.as_str()).collect();
    let levels: Vec<i32> = initial.iter().map(|entry| entry.level).collect();
    let source_indices: Vec<i32> = initial.iter().map(|entry| entry.source_index).collect();
    assert_eq!(texts, vec!["One", "Quoted", "Nested quote", "Two"]);
    assert_eq!(levels, vec![1, 2, 3, 2]);
    assert_eq!(source_indices, vec![0, 1, 2, 3]);
    assert!(initial[1].has_children);

    // Collapsing the quoted H2 hides only its nested H3 child.
    toggle_outline_item(&ui, &shared, 1);
    let collapsed = entries(&shared);
    let texts: Vec<&str> = collapsed.iter().map(|entry| entry.text.as_str()).collect();
    assert_eq!(texts, vec!["One", "Quoted", "Two"]);
    assert!(collapsed[1].collapsed);

    toggle_outline_item(&ui, &shared, 1);
    assert_eq!(shared.outline_model.row_count(), 4);
}
