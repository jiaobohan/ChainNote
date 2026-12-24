use super::*;
use slint::ModelRc;

fn setup_ui(shared: &Shared) -> AppWindow {
    let ui = AppWindow::new().expect("app window");
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui
}

#[test]
fn unsaved_document_saves_as_before_image_insert_continues() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("saved.md");
    let mut manager = TabManager::new();
    assert!(
        manager
            .active_mut()
            .on_full_text_edited_with_cursor("hello\n".to_owned(), 6, 6)
    );
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let ui = setup_ui(&shared);

    let saved = ensure_image_document_path_with_picker(&ui, &shared, |_, _| Some(target.clone()));

    assert_eq!(saved.as_deref(), Some(target.as_path()));
    assert_eq!(shared.tabs.borrow().path(), Some(target.as_path()));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello\n");
    assert!(!shared.tabs.borrow().active().is_dirty());
}

#[test]
fn cancelled_save_as_aborts_image_insert_without_changes() {
    i_slint_backend_testing::init_no_event_loop();
    let mut manager = TabManager::new();
    assert!(
        manager
            .active_mut()
            .on_full_text_edited_with_cursor("draft\n".to_owned(), 6, 6)
    );
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let ui = setup_ui(&shared);

    let saved = ensure_image_document_path_with_picker(&ui, &shared, |_, _| None);

    assert!(saved.is_none());
    assert!(shared.tabs.borrow().path().is_none());
    assert_eq!(shared.tabs.borrow().active().document().text(), "draft\n");
}
