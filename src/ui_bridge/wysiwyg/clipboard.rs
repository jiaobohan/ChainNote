//! Selection display text, copy/cut/paste and clipboard actions.

use super::*;
pub(crate) fn selection_editable(shared: &Shared) -> bool {
    let controller = shared.tabs.borrow();
    if controller.view_mode() != ViewMode::Wysiwyg {
        return true;
    }
    let selection = controller.selection();
    let state = shared.wysiwyg.borrow();
    state
        .layout
        .as_ref()
        .is_some_and(|layout| layout.is_editable_range(&selection))
}
/// Plain text for search seeding from the current selection.
///
/// Wysiwyg selections use the painted text (Markdown syntax markers removed)
/// while Source mode keeps the exact source bytes. Clipboard/cut uses
/// [`selected_clipboard_text`] instead.
pub(crate) fn selected_display_text(shared: &Shared) -> Option<String> {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let source_text = controller.selected_text().map(str::to_owned);
    if controller.view_mode() != ViewMode::Wysiwyg {
        return source_text;
    }
    let state = shared.wysiwyg.borrow();
    match state.layout.as_ref() {
        Some(layout) => {
            let text = layout.visible_text_for_range(controller.document().text(), &selection);
            (!text.is_empty()).then_some(text)
        }
        None => source_text,
    }
}
/// Markdown source for clipboard/cut from the current selection.
///
/// Wysiwyg selections map back to the Markdown source and complete inline
/// marker runs around whole visible runs, so copying rendered bold/link text
/// keeps the syntax. Block prefixes (heading/list/quote/task) are never added:
/// copying `title` from `# title` yields `title`, while a selection that starts
/// at the source line beginning still keeps the prefix. Source mode keeps its
/// exact-source path. The find bar still uses [`selected_display_text`] so its
/// initial query stays the painted text.
pub(crate) fn selected_clipboard_text(shared: &Shared) -> Option<String> {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    if selection.is_empty() {
        return None;
    }
    if controller.view_mode() != ViewMode::Wysiwyg {
        return controller.selected_text().map(str::to_owned);
    }
    let state = shared.wysiwyg.borrow();
    match state.layout.as_ref() {
        Some(layout) => {
            let text = layout.markdown_text_for_range(controller.document().text(), &selection);
            (!text.is_empty()).then_some(text)
        }
        None => controller.selected_text().map(str::to_owned),
    }
}
pub(crate) fn copy(ui: &AppWindow, shared: &Shared) {
    if let Some(text) = selected_clipboard_text(shared) {
        set_clipboard_text(&text);
    }
    sync_caret_preserving_viewport(ui, shared);
    super::super::refresh_ui_status(ui, shared);
}
/// Context-menu copy of the selected Markdown source (the normal Ctrl+C path).
pub(crate) fn copy_markdown_from_menu(ui: &AppWindow, shared: &Shared) {
    copy(ui, shared);
    close_context_menu(ui);
    ui.invoke_focus_hidden();
}
/// Context-menu copy of the painted text, without Markdown syntax markers.
pub(crate) fn copy_plain_text(ui: &AppWindow, shared: &Shared) {
    if let Some(text) = selected_display_text(shared) {
        set_clipboard_text(&text);
    }
    close_context_menu(ui);
    sync_caret_preserving_viewport(ui, shared);
    super::super::refresh_ui_status(ui, shared);
    ui.invoke_focus_hidden();
}
/// Context-menu cut uses the same controller edit path as Ctrl+X.
pub(crate) fn cut_from_menu(ui: &AppWindow, shared: &Shared) {
    close_context_menu(ui);
    cut(ui, shared);
    ui.invoke_focus_hidden();
}
/// Context-menu paste uses the same clipboard/insert path as Ctrl+V.
pub(crate) fn paste_from_menu(ui: &AppWindow, shared: &Shared) {
    close_context_menu(ui);
    paste(ui, shared);
    ui.invoke_focus_hidden();
}
pub(crate) fn cut(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_read_only() {
        return;
    }
    let selection = shared.tabs.borrow().selection();
    if selection.is_empty() {
        return;
    }
    copy(ui, shared);
    if delete_table_cell_selection(ui, shared, &selection) {
        return;
    }
    // Cutting an escaped character also removes its hidden backslash so the
    // remaining source never shows a stray `\`.
    let delete_range = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .map_or_else(|| selection.clone(), |layout| layout.cut_range(&selection))
    };
    let cursor = delete_range.start;
    apply_range(ui, shared, delete_range, "", cursor, cursor);
}
pub(crate) fn paste(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_read_only() {
        sync_caret(ui, shared);
        return;
    }
    let mut clipboard = arboard::Clipboard::new().ok();
    let files = clipboard
        .as_mut()
        .and_then(|clipboard| platform_clipboard::read_file_list_from(clipboard).ok())
        .unwrap_or_default();
    let (images, ignored) = image_paste::split_image_files(&files);
    if !images.is_empty() {
        insert_image_files(ui, shared, &images, ignored.len());
        return;
    }
    let mut image_error = None;
    let clipboard_image = clipboard.as_mut().and_then(|clipboard| {
        match platform_clipboard::read_image_from(clipboard) {
            Ok(image) => image,
            Err(error) => {
                image_error = Some(error);
                None
            }
        }
    });
    if let Some(image) = clipboard_image {
        insert_clipboard_bitmap(ui, shared, image);
        return;
    }
    let text = clipboard
        .and_then(|mut clipboard| clipboard.get_text().ok())
        .unwrap_or_default();
    if text.is_empty() {
        if let Some(error) = image_error {
            super::super::set_transient_error(ui, shared, error.user_message());
        }
        sync_caret(ui, shared);
        return;
    }
    insert_text(ui, shared, &text);
}
