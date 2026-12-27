//! P23: image insertion entry, unsaved-document save flow and clipboard bitmaps.
//!
//! The insertion pipeline, PNG encoding and clipboard validation are covered by
//! unit tests in `src/app/image_paste.rs`, `src/app/platform/clipboard.rs`,
//! `src/app/platform/file_dialog.rs` and `src/ui_bridge/`. This suite guards
//! the Slint/bridge/translation wiring and the paste priority order.

mod ui_source;

const CONTROLS: &str = include_str!("../ui/controls.slint");
static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
static WYSIWYG: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
const FILE_DIALOG: &str = include_str!("../src/app/platform/file_dialog.rs");
const IMAGE_PASTE: &str = include_str!("../src/app/image_paste.rs");
const I18N: &str = include_str!("../src/app/i18n.rs");
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

#[test]
fn insert_image_menu_entry_is_wired_to_the_picker_and_translated() {
    for needle in [
        "callback context-insert-image-requested();",
        "icon: Icons.image;",
        "text: @tr(\"Image…\");",
        "root.context-insert-image-requested();",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "missing UI hook: {needle}"
        );
    }
    assert!(CONTROLS.contains("out property <string> image:"));
    assert!(BRIDGE.contains("ui.on_context_insert_image_requested({"));
    assert!(BRIDGE.contains("wysiwyg::insert_image_from_menu(&ui, &shared);"));
    assert!(WYSIWYG.contains("pub(crate) fn insert_image_from_menu"));
    assert!(WYSIWYG.contains("file_dialog::pick_images(Some(&window_handle))"));
    assert!(FILE_DIALOG.contains("pub fn pick_images("));
    assert!(FILE_DIALOG.contains(".pick_files()"));
    assert!(FILE_DIALOG.contains("i18n::tr(\"Insert image\")"));

    let po = PO.replace("\r\n", "\n");
    assert!(
        po.contains("msgid \"Image…\"\nmsgstr \"图片…\""),
        "missing Image… translation"
    );
    assert!(I18N.contains("\"Insert image\" => \"插入图片\""));
}

#[test]
fn unified_pipeline_supports_files_and_encoded_bytes_with_one_markdown_mapping() {
    assert!(IMAGE_PASTE.contains("pub enum ImageSource"));
    assert!(IMAGE_PASTE.contains("pub fn paste_image_sources("));
    assert!(IMAGE_PASTE.contains("pub fn encode_png_rgba("));
    assert!(IMAGE_PASTE.contains("pub fn clipboard_image_name("));
    assert!(IMAGE_PASTE.contains("file_service::write_bytes_to_new"));
    assert!(WYSIWYG.contains("image_paste::ImageSource::Bytes"));
    assert!(WYSIWYG.contains("image_paste::paste_image_sources"));
}

#[test]
fn clipboard_paste_order_is_files_then_bitmap_then_text() {
    let paste = WYSIWYG
        .find("fn paste(ui: &AppWindow, shared: &Shared) {")
        .expect("paste function");
    let body = &WYSIWYG[paste..];
    let files = body
        .find("platform_clipboard::read_file_list_from")
        .expect("file list read");
    let image = body
        .find("platform_clipboard::read_image_from")
        .expect("bitmap read");
    let text = body.find("get_text()").expect("text read");
    assert!(
        files < image && image < text,
        "paste priority must be files, bitmap, then text"
    );
    assert!(WYSIWYG.contains("fn insert_clipboard_bitmap("));
    assert!(WYSIWYG.contains("insert_image_files(ui, shared, &images, ignored.len())"));
}

#[test]
fn unsaved_documents_reuse_save_as_before_image_insertion() {
    assert!(WYSIWYG.contains("super::ensure_image_document_path(ui, shared)"));
    assert!(BRIDGE.contains("pub(crate) fn ensure_image_document_path("));
    assert!(BRIDGE.contains("save_as_current_with_picker(ui, shared, choose_path)"));
    assert!(BRIDGE.contains("save_active_as(&path)"));
}

#[test]
fn new_image_messages_have_zh_cn_catalog_entries() {
    for (source, translation) in [
        ("Insert image", "插入图片"),
        (
            "Images cannot be inserted into table cells",
            "表格单元格内不能插入图片",
        ),
        ("Clipboard image data is invalid", "剪贴板图片数据无效"),
        (
            "Clipboard image dimensions are invalid",
            "剪贴板图片尺寸无效",
        ),
        (
            "Image exceeds the 32 MP pixel limit",
            "图片超过 32 MP 像素上限",
        ),
        (
            "Could not read clipboard image: {error}",
            "无法读取剪贴板图片：{error}",
        ),
        (
            "Could not encode clipboard image: {error}",
            "无法编码剪贴板图片：{error}",
        ),
        (
            "Could not write image to {path}: {source}",
            "无法写入图片 {path}：{source}",
        ),
        (
            "Image data exceeds the 16 MB limit: {name}",
            "图片数据超过 16 MB 上限：{name}",
        ),
        (
            "Invalid image file name: {name}",
            "无效的图片文件名：{name}",
        ),
    ] {
        let entry = format!("\"{source}\" => \"{translation}\"");
        assert!(I18N.contains(&entry), "missing Rust i18n mapping: {entry}");
    }
    let po = PO.replace("\r\n", "\n");
    for msgid in [
        "Insert image",
        "Images cannot be inserted into table cells",
        "Clipboard image data is invalid",
        "Clipboard image dimensions are invalid",
        "Image exceeds the 32 MP pixel limit",
        "Could not read clipboard image: {error}",
        "Could not encode clipboard image: {error}",
        "Could not write image to {path}: {source}",
        "Image data exceeds the 16 MB limit: {name}",
        "Invalid image file name: {name}",
    ] {
        assert!(
            po.contains(&format!("msgid \"{msgid}\"")),
            "translation catalog misses {msgid}"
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
