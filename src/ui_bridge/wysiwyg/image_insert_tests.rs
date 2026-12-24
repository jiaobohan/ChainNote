use super::*;
use chainnote::app::folder_tree::FolderTree;
use chainnote::app::settings::Settings;
use chainnote::app::tab_manager::TabManager;
use slint::ModelRc;

fn setup_saved(text: &str, cursor: usize) -> (tempfile::TempDir, PathBuf, AppWindow, Shared) {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, text).expect("write document");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&document).expect("open document");
    manager.active_mut().update_cursor(cursor, cursor);
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let ui = AppWindow::new().expect("app window");
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    rebuild(&ui, &shared);
    (directory, document, ui, shared)
}

#[test]
fn inserting_image_file_copies_to_assets_and_is_one_undo() {
    let (directory, document, ui, shared) = setup_saved("", 0);
    let source = directory.path().join("photo.png");
    std::fs::write(&source, b"png").expect("write source");

    insert_image_files(&ui, &shared, std::slice::from_ref(&source), 0);

    assert_eq!(
        shared.tabs.borrow().document().text(),
        "![photo](assets/photo.png)"
    );
    let asset = document.parent().expect("parent").join("assets/photo.png");
    assert_eq!(std::fs::read(&asset).expect("read asset"), b"png");
    assert!(shared.tabs.borrow().active().is_dirty());

    undo(&ui, &shared);
    assert_eq!(shared.tabs.borrow().document().text(), "");
    assert!(
        asset.exists(),
        "undo only restores Markdown and keeps the copied asset"
    );
}

#[test]
fn inserting_clipboard_bitmap_encodes_png_and_inserts_image_row() {
    let (directory, document, ui, shared) = setup_saved("", 0);
    let image = platform_clipboard::ClipboardImage {
        width: 1,
        height: 1,
        rgba: vec![255, 0, 0, 255],
    };

    insert_clipboard_bitmap(&ui, &shared, image);

    let text = shared.tabs.borrow().document().text().to_owned();
    let destination = text
        .strip_prefix("![")
        .and_then(|rest| rest.split_once("]("))
        .map(|(_, tail)| tail.strip_suffix(')').expect("closing paren"))
        .expect("image markdown");
    assert!(destination.starts_with("assets/image-"), "{destination}");
    assert!(destination.ends_with(".png"), "{destination}");
    let asset = document.parent().expect("parent").join(destination);
    let bytes = std::fs::read(&asset).expect("read encoded asset");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .expect("decode inserted PNG")
        .to_rgba8();
    assert_eq!(decoded.dimensions(), (1, 1));
    assert_eq!(decoded.into_raw(), vec![255, 0, 0, 255]);
    let _ = directory;
}

#[test]
fn inserting_image_file_into_a_table_cell_is_rejected_without_writing() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let cursor = source.find('1').expect("cell text");
    let (directory, document, ui, shared) = setup_saved(source, cursor);
    let source_image = directory.path().join("photo.png");
    std::fs::write(&source_image, b"png").expect("write source");

    insert_image_files(&ui, &shared, &[source_image], 0);

    assert_eq!(shared.tabs.borrow().document().text(), source);
    assert!(!document.parent().expect("parent").join("assets").exists());
    assert!(ui.get_error_visible());
}
