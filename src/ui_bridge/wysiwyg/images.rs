//! Image row refresh, insertion and clipboard bitmap paste.

use super::*;
/// Reload one image row in the current document model.
///
/// Only the image cache and the affected row notifications are touched; the
/// controller document, history, dirty state, caret and selection are never
/// read or written.
pub(crate) fn refresh_image_row(shared: &Shared, image: &wysiwyg::ImageInfo) -> Option<String> {
    let rows_model = shared.wysiwyg.borrow().rows_model.clone();
    rows_model.refresh_image(image)
}
/// Force reload the local image row captured by the right-click menu.
pub(crate) fn refresh_image_from_menu(ui: &AppWindow, shared: &Shared) {
    let image = current_context_target(shared).and_then(|target| target.image);
    close_context_menu(ui);
    if let Some(image) = image
        && let Some(error) = refresh_image_row(shared, &image)
    {
        super::super::set_transient_error(ui, shared, error);
    }
    ui.invoke_focus_hidden();
}
/// Where a pasted image block may land.
pub(crate) enum ImagePasteTarget {
    Editable(Range<usize>),
    Table,
    ReadOnly,
    NotReady,
}
/// Whether an image paste can insert a standalone block at the current caret.
///
/// Image blocks are line-based, so table cells are rejected instead of
/// escaping the Markdown into cell text. Read-only placeholders keep the same
/// guard as `insert_text`/`apply_range`.
pub(crate) fn image_paste_target(shared: &Shared) -> ImagePasteTarget {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let cursor = controller.cursor();
    let range = if selection.is_empty() {
        cursor..cursor
    } else {
        selection
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return ImagePasteTarget::NotReady;
    };
    // `insert_text` decides between block insertion and cell insertion from
    // the caret, while the selection may start outside the table. Reject when
    // either edge or the caret is in a table row so no escaped Markdown is
    // written into a cell.
    if [range.start, range.end.saturating_sub(1), cursor]
        .into_iter()
        .any(|offset| {
            layout
                .rows
                .get(layout.row_for_offset(offset))
                .is_some_and(|row| row.table.is_some())
        })
    {
        return ImagePasteTarget::Table;
    }
    if layout.is_editable_range(&range) {
        ImagePasteTarget::Editable(range)
    } else {
        ImagePasteTarget::ReadOnly
    }
}
/// Report why an image block cannot land at the current caret.
pub(crate) fn image_insert_target(ui: &AppWindow, shared: &Shared) -> Option<Range<usize>> {
    match image_paste_target(shared) {
        ImagePasteTarget::Editable(range) => Some(range),
        ImagePasteTarget::Table => {
            super::super::set_transient_error(
                ui,
                shared,
                i18n::tr("Images cannot be inserted into table cells"),
            );
            sync_caret(ui, shared);
            None
        }
        ImagePasteTarget::ReadOnly => {
            shared.tabs.borrow_mut().set_error(readonly_block_error());
            super::super::refresh_ui_status(ui, shared);
            sync_caret(ui, shared);
            None
        }
        ImagePasteTarget::NotReady => {
            sync_caret(ui, shared);
            None
        }
    }
}
/// Insert image sources as standalone Markdown image rows at an already
/// validated caret range.
///
/// Every image is copied or written into `<doc>/assets/` before the Markdown
/// is inserted, so a failed write never changes the document. Unsaved documents
/// run the normal Save As flow first and only continue after a successful save.
pub(crate) fn insert_image_sources_at(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    sources: &[image_paste::ImageSource],
    ignored: usize,
) {
    let Some(document_path) = super::super::ensure_image_document_path(ui, shared) else {
        sync_caret(ui, shared);
        return;
    };
    match image_paste::paste_image_sources(Some(&document_path), sources) {
        Ok(pasted) => {
            // A pasted copy can fulfill a destination that is cached as
            // missing; drop old placeholders before the rebuild.
            shared.wysiwyg.borrow().rows_model.clear_images();
            let source = shared.tabs.borrow().document().text().to_owned();
            let text = image_paste::isolate_block(&source, &range, &pasted.markdown);
            insert_text(ui, shared, &text);
            if ignored > 0 {
                super::super::set_transient_error(
                    ui,
                    shared,
                    i18n::trf(
                        "Pasted {count} images; ignored {ignored} non-image files",
                        &[
                            ("count", pasted.count().to_string()),
                            ("ignored", ignored.to_string()),
                        ],
                    ),
                );
            }
        }
        Err(error) => {
            super::super::set_transient_error(ui, shared, error.user_message());
            sync_caret(ui, shared);
        }
    }
}
/// Insert image sources as standalone Markdown image rows.
pub(crate) fn insert_image_sources(
    ui: &AppWindow,
    shared: &Shared,
    sources: &[image_paste::ImageSource],
    ignored: usize,
) {
    let Some(range) = image_insert_target(ui, shared) else {
        return;
    };
    insert_image_sources_at(ui, shared, range, sources, ignored);
}
/// Insert file-manager image copies as standalone Markdown image rows.
pub(crate) fn insert_image_files(
    ui: &AppWindow,
    shared: &Shared,
    files: &[PathBuf],
    ignored: usize,
) {
    let sources: Vec<image_paste::ImageSource> = files
        .iter()
        .cloned()
        .map(image_paste::ImageSource::File)
        .collect();
    insert_image_sources(ui, shared, &sources, ignored);
}
/// Encode a clipboard bitmap to PNG and insert it as a standalone image row.
pub(crate) fn insert_clipboard_bitmap(
    ui: &AppWindow,
    shared: &Shared,
    image: platform_clipboard::ClipboardImage,
) {
    let Some(range) = image_insert_target(ui, shared) else {
        return;
    };
    let png = match image_paste::encode_png_rgba(image.width, image.height, image.rgba) {
        Ok(bytes) => bytes,
        Err(error) => {
            super::super::set_transient_error(ui, shared, error.user_message());
            sync_caret(ui, shared);
            return;
        }
    };
    let name = image_paste::clipboard_image_name(SystemTime::now());
    let source = image_paste::ImageSource::Bytes { name, bytes: png };
    insert_image_sources_at(ui, shared, range, std::slice::from_ref(&source), 0);
}
/// Context-menu “Insert → Image…” picker.
pub(crate) fn insert_image_from_menu(ui: &AppWindow, shared: &Shared) {
    close_context_menu(ui);
    if shared.tabs.borrow().is_closing() {
        ui.invoke_focus_hidden();
        return;
    }
    // Reject read-only blocks and table cells before opening the native picker.
    if image_insert_target(ui, shared).is_none() {
        ui.invoke_focus_hidden();
        return;
    }
    let window_handle = ui.window().window_handle();
    match chainnote::app::platform::file_dialog::pick_images(Some(&window_handle)) {
        Ok(Some(files)) if !files.is_empty() => {
            insert_image_files(ui, shared, &files, 0);
        }
        Ok(_) => {
            ui.invoke_focus_hidden();
        }
        Err(error) => {
            super::super::set_transient_error(ui, shared, error.user_message());
            ui.invoke_focus_hidden();
        }
    }
}
