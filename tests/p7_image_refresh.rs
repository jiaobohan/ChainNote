//! P7 image refresh wiring and guarantees.
//!
//! Behaviour is covered by unit tests in `src/app/image_service.rs` and
//! `src/ui_bridge/wysiwyg.rs`; this suite guards the Slint/bridge wiring and
//! keeps the refresh path free of stale path-loaded image caches.

const WINDOW: &str = include_str!("../ui/app-window.slint");
const BRIDGE: &str = include_str!("../src/ui_bridge/mod.rs");
const WYSIWYG: &str = include_str!("../src/ui_bridge/wysiwyg.rs");
const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

#[test]
fn refresh_command_is_wired_to_standalone_image_rows() {
    assert!(WINDOW.contains("in-out property <bool> context-menu-on-image: false;"));
    assert!(WINDOW.contains("if root.context-menu-on-image : Rectangle"));
    assert!(WINDOW.contains("if root.context-menu-on-image : MenuItem"));
    assert!(WINDOW.contains("text: @tr(\"Refresh image\")"));
    assert!(WINDOW.contains("root.context-refresh-image-requested();"));
    assert!(WINDOW.contains("callback context-refresh-image-requested();"));
    assert!(BRIDGE.contains("ui.on_context_refresh_image_requested"));
    assert!(BRIDGE.contains("wysiwyg::refresh_image_from_menu(&ui, &shared)"));
    assert!(WYSIWYG.contains("ui.set_context_menu_on_image(context.image.is_some())"));
    assert!(WYSIWYG.contains("image: row.image.as_deref().cloned()"));
    assert!(WYSIWYG.contains("pub(crate) fn refresh_image_from_menu"));
}

#[test]
fn activation_revalidation_runs_before_the_document_rebuild() {
    let start = BRIDGE
        .find("fn load_active_tab(ui: &AppWindow, shared: &Shared)")
        .expect("load_active_tab");
    let body = &BRIDGE[start..];
    let end = body
        .find("fn load_image_tab(")
        .expect("load_image_tab boundary");
    let body = &body[..end];
    assert!(body.contains("if !is_image"));
    let revalidate = body
        .find("wysiwyg::revalidate_document_images(shared, document_path.as_deref())")
        .expect("activation revalidation call");
    let rebuild = body
        .find("load_window(ui, shared, ScrollTarget::Top)")
        .expect("activation rebuild");
    assert!(
        revalidate < rebuild,
        "image metadata must be revalidated before the activation rebuild paints rows"
    );
}

#[test]
fn refresh_decodes_fresh_bytes_and_revalidates_from_metadata() {
    assert!(WYSIWYG.contains("image_service::read_image_bytes(&resolved.path)"));
    assert!(WYSIWYG.contains("slint::Image::load_from_data(&bytes, format.as_deref())"));
    assert!(WYSIWYG.contains("image_service::probe_local_image_with_raw("));
    assert!(WYSIWYG.contains("fn revalidate(&mut self) -> Vec<String>"));
    assert!(WYSIWYG.contains("fn force_reload(&mut self"));
    assert!(WYSIWYG.contains("DiskVersion::Unknown"));
    // A forced refresh bypasses the metadata comparison and reloads at once.
    assert!(WYSIWYG.contains("data.images.force_reload(info)"));
}

#[test]
fn refresh_menu_copy_is_translated() {
    let po = PO.replace("\r\n", "\n");
    assert!(po.contains("msgid \"Refresh image\"\nmsgstr \"刷新图片\""));
}
