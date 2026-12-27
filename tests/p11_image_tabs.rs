//! P11: standalone image tabs share the tab/session plumbing but never enter
//! the text editing/save path.

mod ui_source;

use std::path::Path;

use chainnote::app::editor_controller::EditorController;
use chainnote::app::file_service::SaveError;
use chainnote::app::session::{self, WindowBounds};
use chainnote::app::tab_manager::TabManager;

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create image directory");
    }
    std::fs::write(path, bytes).expect("write image fixture");
}

fn image_fixture(directory: &Path, name: &str) -> std::path::PathBuf {
    let path = directory.join(name);
    write_file(&path, b"png");
    path
}

#[test]
fn opening_an_image_creates_a_read_only_image_controller() {
    let directory = tempfile::tempdir().expect("tempdir");
    let image = image_fixture(directory.path(), "picture.PNG");
    let mut controller = EditorController::new();

    controller.open_path(&image).expect("open image");

    assert!(controller.is_image());
    assert_eq!(controller.path(), Some(image.as_path()));
    assert!(controller.is_read_only());
    assert!(!controller.is_dirty());
    assert_eq!(controller.tab_title(), "picture.PNG");
    assert_eq!(controller.document().text(), "");
    assert!(matches!(controller.save(), Err(SaveError::Image { .. })));
    assert!(!controller.set_read_only(false));
    assert!(controller.is_read_only());
}

#[test]
fn image_tabs_participate_in_path_lookup_rename_and_delete() {
    let directory = tempfile::tempdir().expect("tempdir");
    let image = image_fixture(directory.path(), "notes/photo.jpg");
    let mut manager = TabManager::new();

    let id = manager.open_in_new_tab(&image).expect("open image tab");
    assert_eq!(manager.active_id(), id);
    assert!(manager.active().is_image());
    assert_eq!(manager.find_tab_id_by_path(&image), Some(id));
    assert!(manager.has_tab_under(directory.path()));

    let renamed_root = directory.path().join("renamed");
    let renamed_image = renamed_root.join("notes/photo.jpg");
    manager.rename_paths(directory.path(), &renamed_root);
    assert_eq!(manager.active().path(), Some(renamed_image.as_path()));
    assert_eq!(manager.find_tab_id_by_path(&renamed_image), Some(id));

    let removed = manager
        .remove_clean_tabs_under(&renamed_root)
        .expect("image tabs are always clean");
    assert_eq!(removed, vec![id]);
    assert_eq!(manager.tab_count(), 1);
}

#[test]
fn image_tabs_round_trip_through_the_session_schema() {
    let directory = tempfile::tempdir().expect("tempdir");
    let image = image_fixture(directory.path(), "assets/diagram.svg");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&image).expect("open image tab");

    let dto = session::to_dto(&manager, WindowBounds::default());
    assert_eq!(dto.tabs.len(), 1);
    assert_eq!(dto.tabs[0].path.as_deref(), image.to_str());
    let restored = session::restore(&dto);
    assert!(restored.warnings.is_empty());
    assert_eq!(restored.manager.tab_count(), 1);
    assert!(restored.manager.active().is_image());
    assert_eq!(restored.manager.active().path(), Some(image.as_path()));
}

#[test]
fn missing_image_is_a_typed_error_instead_of_a_virtual_text_note() {
    let directory = tempfile::tempdir().expect("tempdir");
    let missing = directory.path().join("missing.png");
    let mut manager = TabManager::new();

    assert!(manager.open_in_new_tab(&missing).is_err());
    assert_eq!(manager.tab_count(), 1);
    assert!(!manager.active().is_image());
}

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
static WYSIWYG: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
const FILE_DIALOG: &str = include_str!("../src/app/platform/file_dialog.rs");

#[test]
fn image_dialog_and_folder_tree_open_paths_are_wired() {
    assert!(FILE_DIALOG.contains("Images ("));
    for extension in chainnote::app::image_service::IMAGE_EXTENSIONS {
        assert!(
            FILE_DIALOG.contains(&format!("\"{extension}\"")),
            "file dialog image filter must include {extension}"
        );
    }
    assert!(BRIDGE.contains("fn activate_folder_row"));
    assert!(BRIDGE.contains("open_folder_file(ui, shared, &path)"));
    assert!(BRIDGE.contains("fn decode_active_image"));
    assert!(BRIDGE.contains("fn apply_image_tab"));
    assert!(crate::ui_source::window().contains("image-fit: ImageFit.contain"));
    assert!(crate::ui_source::window().contains("root.image-tab-error"));
    assert!(crate::ui_source::window().contains("root.image-tab-name"));
    assert!(crate::ui_source::window().contains("root.image-tab-info"));
}

#[test]
fn image_tab_ui_is_read_only_and_keeps_global_shortcuts() {
    assert!(crate::ui_source::window().contains("in-out property <bool> image-tab: false;"));
    assert!(crate::ui_source::window().contains("if root.image-tab : image-tab := ImageTab"));
    assert!(
        crate::ui_source::window()
            .matches("enabled: !root.image-tab")
            .count()
            >= 4,
        "save, format, lock and mode controls must be disabled for image tabs"
    );
    assert!(BRIDGE.contains("fn load_image_tab"));
    assert!(BRIDGE.contains("fn handle_image_tab_key"));
    assert!(WYSIWYG.contains("super::handle_image_tab_key"));
}

#[test]
fn enabled_decoders_cover_png_and_svg_without_a_window() {
    // 1×1 PNG (gray+alpha). Kept inline so the test has no fixture path or
    // network dependency.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xb5,
        0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64,
        0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let png = slint::Image::load_from_data(PNG, Some("png")).expect("PNG decoder");
    assert_eq!(png.size().width, 1);
    assert_eq!(png.size().height, 1);

    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="3"></svg>"#;
    let svg = slint::Image::load_from_data(svg, Some("svg")).expect("SVG decoder");
    assert_eq!(svg.size().width, 2);
    assert_eq!(svg.size().height, 3);
}

#[test]
fn enabled_decoders_cover_the_paste_whitelist() {
    // Minimal 1×1 / 16×16 fixtures generated once and embedded so decoder
    // feature unification cannot silently regress to PNG/JPEG only.
    const GIF: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x37, 0x61, 0x01, 0x00, 0x01, 0x00, 0x81, 0x00, 0x00, 0xff, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0x08, 0x04, 0x00, 0x01, 0x04, 0x04, 0x00, 0x3b,
    ];
    const WEBP: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0x3c, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x20, 0x30, 0x00, 0x00, 0x00, 0xd0, 0x01, 0x00, 0x9d, 0x01, 0x2a, 0x01, 0x00, 0x01, 0x00,
        0x01, 0x40, 0x26, 0x25, 0xa0, 0x02, 0x74, 0xba, 0x01, 0xf8, 0x00, 0x03, 0xb0, 0x00, 0xfe,
        0xf2, 0xeb, 0x7f, 0xfc, 0xd8, 0x15, 0xcd, 0x73, 0xef, 0xf7, 0xff, 0xd2, 0xe0, 0xfd, 0x2e,
        0x0f, 0xd2, 0xe0, 0xff, 0xd2, 0x90, 0x00, 0x00,
    ];
    const BMP: &[u8] = &[
        0x42, 0x4d, 0x3a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x36, 0x00, 0x00, 0x00, 0x28,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x20, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0xc4, 0x0e, 0x00, 0x00, 0xc4, 0x0e, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
    ];
    const ICO: &[u8] = &[
        0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x10, 0x10, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x5e,
        0x00, 0x00, 0x00, 0x16, 0x00, 0x00, 0x00, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
        0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00,
        0x10, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0xf3, 0xff, 0x61, 0x00, 0x00, 0x00, 0x25, 0x49,
        0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xfc, 0xcf, 0xc0, 0xf0, 0x9f, 0x81, 0x02, 0xc0, 0x44,
        0x89, 0xe6, 0x51, 0x03, 0x20, 0x80, 0x89, 0x81, 0x42, 0xc0, 0x34, 0x6a, 0x00, 0xc3, 0x68,
        0x18, 0x30, 0x50, 0x1e, 0x06, 0x00, 0x58, 0x6d, 0x02, 0x1e, 0xe6, 0x53, 0xbc, 0xfc, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    for (format, bytes, size) in [
        ("gif", GIF, 1),
        ("webp", WEBP, 1),
        ("bmp", BMP, 1),
        ("ico", ICO, 16),
    ] {
        let image = slint::Image::load_from_data(bytes, Some(format))
            .unwrap_or_else(|_| panic!("{format} decoder"));
        assert_eq!(image.size().width, size, "{format} width");
        assert_eq!(image.size().height, size, "{format} height");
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
