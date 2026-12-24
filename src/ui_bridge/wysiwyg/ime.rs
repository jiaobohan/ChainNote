//! Hidden-input IME composition and preedit preview.

use super::*;
/// Track the hidden input's IME composition.
///
/// Slint inserts the preedit at the hidden cursor and leaves the selection
/// untouched, so a composition started over selected text would draw the
/// pinyin after that text. A plain single-line selection is first replaced in
/// the real layout by [`start_preedit_preview`]; only fallback cases hide the
/// selected text, move the caret to its start and defer the replacement to the
/// IME commit (restoring the selection when the user cancels).
///
/// Windows delivers `Preedit("")` before `Commit`, so the common path restores
/// the selection and lets [`handle_hidden_edited`] apply the commit with the
/// existing selection branch; platforms that commit straight from a non-empty
/// preedit are handled by the pending branch there.
pub(crate) fn handle_hidden_preedit(ui: &AppWindow, shared: &Shared, preedit: &str) {
    if !preedit.is_empty() {
        hide_inline_link_completion(ui, shared);
    }
    if shared.tabs.borrow().is_read_only() {
        end_preedit_preview(ui, shared);
        let active = {
            let mut state = shared.wysiwyg.borrow_mut();
            std::mem::replace(&mut state.preedit_active, false)
        };
        if active {
            cancel_ime_replacement(shared);
            sync_caret(ui, shared);
        }
        #[cfg(target_os = "linux")]
        super::super::linux_ime_show_candidates(ui, &[], -1);
        return;
    }
    let active = !preedit.is_empty();
    let was_active = {
        let mut state = shared.wysiwyg.borrow_mut();
        std::mem::replace(&mut state.preedit_active, active)
    };
    if !active {
        end_preedit_preview(ui, shared);
        if was_active {
            end_ime_replacement(ui, shared);
        }
        return;
    }
    if shared.wysiwyg.borrow().preedit_preview.is_some() {
        update_preedit_preview(ui, shared, preedit);
        return;
    }
    // An overlay composition is already active; the hidden input owns the
    // preedit text and no layout edit is needed until it ends.
    if shared.wysiwyg.borrow().ime.is_some() {
        return;
    }
    // Retry the inline path even when a previous update was active: a rebuild
    // can drop the preview while the composition is still running, and the
    // next preedit update should restore it from the real selection.
    if start_preedit_preview(ui, shared, preedit) {
        return;
    }
    begin_ime_replacement(ui, shared);
}
/// Preedit arriving from the built-in fcitx5 client on Wayland.
///
/// The platform path receives preedit through the hidden `TextInput`; the
/// client-side bridge has no platform preedit, so the visible overlay text is
/// supplied here. The inline preview already inserts the composition into the
/// layout and hides the overlay, so the property stays empty in that case.
#[cfg(target_os = "linux")]
pub(crate) fn handle_client_ime_preedit(ui: &AppWindow, shared: &Shared, preedit: &str) {
    if preedit.is_empty() {
        handle_hidden_preedit(ui, shared, "");
        ui.set_preedit_preview("".into());
        return;
    }
    if shared.tabs.borrow().is_read_only() {
        ui.set_preedit_preview("".into());
        return;
    }
    handle_hidden_preedit(ui, shared, preedit);
    if ui.get_preedit_inline() {
        ui.set_preedit_preview("".into());
    } else {
        ui.set_preedit_preview(preedit.into());
    }
}
/// Commit arriving from the built-in fcitx5 client for text the hidden input
/// cannot accept as one key event (newlines and other control characters).
#[cfg(target_os = "linux")]
pub(crate) fn apply_client_ime_commit(ui: &AppWindow, shared: &Shared, text: &str) {
    if text.is_empty() || shared.tabs.borrow().is_read_only() {
        return;
    }
    // Restore the selection and remove any inline composition before inserting.
    handle_hidden_preedit(ui, shared, "");
    ui.set_preedit_preview("".into());
    insert_text(ui, shared, text);
}
/// Overlay fallback: collapse the selection behind the first preedit update
/// when the inline preview cannot replace it (table cells, cross-line or
/// structured selections, rejected layout edits).
pub(crate) fn begin_ime_replacement(ui: &AppWindow, shared: &Shared) {
    if ui.get_suppress_input() {
        return;
    }
    let (selection, cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.anchor(),
        )
    };
    if selection.is_empty() {
        return;
    }
    {
        let state = shared.wysiwyg.borrow();
        if state.ime.is_some() {
            return;
        }
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        // Rectangular table selections are cleared by Delete, not replaced by
        // typed text; keep the old behavior for them and for read-only rows.
        let row_index = layout.row_for_offset(selection.start);
        let table_rectangle = (row_index < layout.rows.len())
            && layout
                .row(row_index)
                .table
                .as_ref()
                .and_then(|info| info.grid.cell_selection(&selection))
                .is_some();
        if table_rectangle || !layout.is_editable_range(&selection) {
            return;
        }
    }
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.ime = Some(ImeReplacement {
            selection: selection.clone(),
            restore: (cursor, anchor),
        });
        state.rows_model.set_ime_selection(Some(selection.clone()));
    }
    shared
        .tabs
        .borrow_mut()
        .update_cursor(selection.start, selection.start);
    sync_caret(ui, shared);
}
/// Put the selection back when the composition ended without committing text
/// (Esc/cancel), or when the platform reports the end before the commit.
pub(crate) fn end_ime_replacement(ui: &AppWindow, shared: &Shared) {
    let pending = shared.wysiwyg.borrow_mut().ime.take();
    let Some(pending) = pending else {
        return;
    };
    shared.wysiwyg.borrow().rows_model.set_ime_selection(None);
    let still_at_start = {
        let controller = shared.tabs.borrow();
        controller.cursor() == pending.selection.start
            && controller.anchor() == pending.selection.start
    };
    if still_at_start {
        let (cursor, anchor) = pending.restore;
        shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    }
    sync_caret(ui, shared);
}
/// Reset the built-in fcitx5 interface when the editor cancels a composition
/// through a pointer gesture or mode switch. The platform IME path is not
/// affected: `composing` is only set by the client-side bridge.
#[cfg(target_os = "linux")]
pub(crate) fn reset_client_ime(shared: &Shared) {
    if !shared.ime.composing.get() {
        return;
    }
    if let Some(client) = shared.ime.client.borrow_mut().as_mut() {
        client.reset();
    }
    shared.ime.composing.set(false);
}
/// Drop a pending IME replacement without restoring the old selection, e.g.
/// when a pointer gesture moves the caret during a composition.
pub(crate) fn cancel_ime_replacement(shared: &Shared) {
    let mut state = shared.wysiwyg.borrow_mut();
    if state.ime.take().is_some() {
        state.rows_model.set_ime_selection(None);
    }
    drop(state);
    #[cfg(target_os = "linux")]
    reset_client_ime(shared);
}
/// Insert the composition into a temporary layout so it wraps and shifts the
/// following text like real document text. Collapsed compositions and plain
/// single-visual-line selections take this path; table cells, cross-line
/// selections and edits that `apply_local_edit` rejects keep the overlay
/// fallback.
pub(crate) fn start_preedit_preview(ui: &AppWindow, shared: &Shared, preedit: &str) -> bool {
    if ui.get_suppress_input() {
        return false;
    }
    let (selection, cursor, anchor, document_read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.anchor(),
            controller.is_read_only(),
        )
    };
    if document_read_only {
        return false;
    }
    let replacing_selection = !selection.is_empty();
    let mut selected_text = String::new();
    if replacing_selection {
        // Rectangular table selections are cleared by Delete, not replaced by
        // typed text; keep the overlay for them and read-only rows.
        let supported = {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return false;
            };
            let row_index = layout.row_for_offset(selection.start);
            let table_rectangle = (row_index < layout.rows.len())
                && layout
                    .row(row_index)
                    .table
                    .as_ref()
                    .and_then(|info| info.grid.cell_selection(&selection))
                    .is_some();
            !table_rectangle
                && layout.is_editable_range(&selection)
                && layout.supports_preview_replacement(&selection)
        };
        if !supported {
            return false;
        }
        // The preview removes the selected text from the layout, so the
        // caret must move to its start exactly like the overlay fallback.
        selected_text = shared
            .tabs
            .borrow()
            .document()
            .text()
            .get(selection.clone())
            .unwrap_or_default()
            .to_owned();
        shared
            .tabs
            .borrow_mut()
            .update_cursor(selection.start, selection.start);
    } else if cursor != anchor {
        return false;
    }
    // The first composition after launch can arrive before the debounced
    // viewport rewrap. Capture the line after the current wrap is applied so
    // the preview edit does not immediately trigger a width rewrap and fall
    // back to the overlay.
    refresh_active_wrap(ui, shared);
    let preview_offset = if replacing_selection {
        selection.start
    } else {
        cursor
    };
    let preview = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .filter(|layout| !layout.is_read_only())
            .and_then(|layout| capture_preedit_preview(layout, preview_offset))
    };
    let Some(preview) = preview else {
        if replacing_selection {
            shared.tabs.borrow_mut().update_cursor(cursor, anchor);
            sync_caret(ui, shared);
        }
        return false;
    };
    let start = preview.start;
    let replaced = if replacing_selection {
        selection.clone()
    } else {
        start..start
    };
    if apply_preedit_layout_edit(ui, shared, replaced, preedit).is_none() {
        if replacing_selection {
            // Restore the user's selection before the overlay fallback tries
            // the same composition again.
            shared.tabs.borrow_mut().update_cursor(cursor, anchor);
            sync_caret(ui, shared);
        }
        return false;
    }
    let mut preview = preview;
    preview.text = preedit.to_owned();
    if replacing_selection {
        preview.replaced = selection.clone();
        preview.replaced_text = selected_text;
        preview.restore = Some((cursor, anchor));
    }
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.preedit_preview = Some(preview);
        state
            .rows_model
            .set_preedit(Some(start..start + preedit.len()));
    }
    ui.set_preedit_inline(true);
    sync_caret(ui, shared);
    true
}
/// Capture the hidden input state before the preview layout is mutated.
pub(crate) fn capture_preedit_preview(
    layout: &WysiwygLayout,
    cursor: usize,
) -> Option<PreeditPreview> {
    let position = layout.caret_position(cursor)?;
    let row = layout.rows.get(position.row)?;
    // Table and image rows have their own renderers (cell grid / fixed-height
    // image source), so composition text uses the overlay fallback there.
    if row.table.is_some() || row.readonly || row.image.is_some() {
        return None;
    }
    let visual = row.visual_line(position.line);
    let line_text = row.text.get(visual.start..visual.end)?.to_owned();
    let line_cursor = position
        .local
        .saturating_sub(visual.start)
        .min(line_text.len());
    Some(PreeditPreview {
        text: String::new(),
        replaced: cursor..cursor,
        replaced_text: String::new(),
        restore: None,
        start: cursor,
        hidden_line_text: line_text,
        hidden_line_start: row.source_start() + visual.start,
        hidden_line_cursor: line_cursor,
        hidden_line_anchor: line_cursor,
        hidden_offset: row.column_in_line(position.local) * row.char_width(),
        hidden_width: row.column_in_line(visual.end) * row.char_width() + 240.0,
        hidden_height: row.line_height,
        hidden_font_size: row.font_size,
    })
}
/// Apply one temporary layout edit for the inline composition.
pub(crate) fn apply_preedit_layout_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
) -> Option<LayoutEdit> {
    let (selection, caret) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let mut layout = state.layout.take()?;
    state.rows_model.detach_layout();
    let Some(edit) = Rc::make_mut(&mut layout).apply_local_preedit(range, replacement) else {
        state.rows_model.update_layout_keep_syntax(layout.clone());
        state.layout = Some(layout);
        return None;
    };
    let caret_position = layout
        .caret_position(caret)
        .map_or((0, 0), |position| (position.row, position.local));
    let content_width = layout.ui_content_width();
    state
        .rows_model
        .update_layout_after_edit(layout.clone(), edit.row);
    state
        .rows_model
        .notify_local_edit(edit.clone(), &[], None, selection, caret_position);
    state.layout = Some(layout);
    drop(state);
    publish_layout_geometry(ui, shared, content_width);
    Some(edit)
}
/// Debug probe for the `CHAINNOTE_WYSIWYG_PREEDIT` layout preview.
pub(crate) fn start_debug_preedit(ui: &AppWindow, shared: &Shared, text: &str) {
    if text.is_empty() || shared.wysiwyg.borrow().preedit_preview.is_some() {
        return;
    }
    let _ = start_preedit_preview(ui, shared, text);
}
/// Debug probe: commit the active preview as if the IME inserted `suffix`
/// at the saved hidden line end. Debug tooling only.
pub(crate) fn debug_commit_preedit(ui: &AppWindow, shared: &Shared, suffix: &str) {
    let text = {
        let state = shared.wysiwyg.borrow();
        let Some(preview) = state.preedit_preview.as_ref() else {
            return;
        };
        format!("{}{}", preview.hidden_line_text, suffix)
    };
    handle_hidden_edited(ui, shared, &text);
    ui.set_preedit_preview("".into());
}
/// Update the inline composition after the IME reports a new preedit string.
pub(crate) fn update_preedit_preview(ui: &AppWindow, shared: &Shared, preedit: &str) {
    let (start, old) = {
        let state = shared.wysiwyg.borrow();
        let Some(preview) = state.preedit_preview.as_ref() else {
            return;
        };
        (preview.start, preview.text.clone())
    };
    if old == preedit {
        return;
    }
    let (prefix, suffix) = preedit_diff(&old, preedit);
    let range_start = start + prefix;
    let range_end = start + old.len() - suffix;
    let replacement = &preedit[prefix..preedit.len() - suffix];
    if apply_preedit_layout_edit(ui, shared, range_start..range_end, replacement).is_some() {
        {
            let mut state = shared.wysiwyg.borrow_mut();
            if let Some(preview) = state.preedit_preview.as_mut() {
                preview.text = preedit.to_owned();
            }
            state
                .rows_model
                .set_preedit(Some(start..start + preedit.len()));
        }
        sync_caret(ui, shared);
    } else {
        // The layout edit was rejected (for example, an IME inserted Markdown
        // syntax). The helper restored the previous preview, so remove that
        // preview too and fall back to the overlay for the rest of this
        // composition. A selection preview restored the real selection above;
        // collapse it again so the overlay starts at the same anchor.
        end_preedit_preview(ui, shared);
        begin_ime_replacement(ui, shared);
    }
}
/// Remove the temporary composition text without touching the hidden input.
///
/// Returns `Some(true)` when the layout was restored in place, `Some(false)`
/// when a full rebuild was needed, and `None` when no preview was active.
/// Commit calls this before reading the line so the hidden input's old text is
/// not re-synchronized in the middle of Slint's edit callback.
pub(crate) fn take_preedit_preview(
    ui: &AppWindow,
    shared: &Shared,
) -> Option<(PreeditPreview, bool)> {
    let preview = shared.wysiwyg.borrow_mut().preedit_preview.take();
    let Some(preview) = preview else {
        ui.set_preedit_inline(false);
        return None;
    };
    let range = preview.start..preview.start + preview.text.len();
    let restored =
        apply_preedit_layout_edit(ui, shared, range, preview.replaced_text.as_str()).is_some();
    shared.wysiwyg.borrow().rows_model.set_preedit(None);
    ui.set_preedit_inline(false);
    // A selection preview collapsed the controller caret at composition start.
    // Restore the real selection before commit/cancel reads it, and before a
    // rebuild so the rebuilt layout includes the selection again.
    if let Some((cursor, anchor)) = preview.restore {
        shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    }
    if !restored {
        // The reverse edit failed; rebuild from the unchanged controller
        // document instead of leaving preview bytes in the layout.
        rebuild(ui, shared);
    }
    Some((preview, restored))
}
pub(crate) fn remove_preedit_preview_layout(ui: &AppWindow, shared: &Shared) -> Option<bool> {
    take_preedit_preview(ui, shared).map(|(_, restored)| restored)
}
/// Remove the temporary composition text and restore the real layout.
pub(crate) fn end_preedit_preview(ui: &AppWindow, shared: &Shared) {
    match remove_preedit_preview_layout(ui, shared) {
        Some(true) => sync_caret(ui, shared),
        Some(false) => {}
        None => ui.set_preedit_inline(false),
    }
}
/// End an inline composition before a pointer action and map an offset from
/// the preview layout back to the unchanged document.
pub(crate) fn end_preedit_preview_for_offset(
    ui: &AppWindow,
    shared: &Shared,
    offset: usize,
) -> usize {
    #[cfg(target_os = "linux")]
    if shared.ime.composing.get() {
        reset_client_ime(shared);
        super::super::linux_ime_show_candidates(ui, &[], -1);
    }
    let mapped = {
        let state = shared.wysiwyg.borrow();
        state.preedit_preview.as_ref().map_or(offset, |preview| {
            let end = preview.start + preview.text.len();
            if offset <= preview.start {
                offset
            } else if offset >= end {
                offset - preview.text.len() + preview.replaced.len()
            } else {
                preview.start
            }
        })
    };
    if shared.wysiwyg.borrow().preedit_preview.is_some() {
        end_preedit_preview(ui, shared);
    }
    mapped
}
/// Visual line containing a source offset in the current layout.
pub(crate) fn visual_for_source_offset(shared: &Shared, offset: usize) -> Option<usize> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    let row = layout.row_for_offset(offset);
    let info = layout.rows.get(row)?;
    Some(info.visual_start() + info.line_for_local(offset.saturating_sub(info.source_start())))
}
/// Common UTF-8 prefix/suffix lengths for one preedit replacement.
///
/// Preedit updates usually append one letter or delete the last one, but some
/// IMEs replace the whole composition while the user picks candidates. The
/// common prefix/suffix keeps every update a single local layout edit.
pub(crate) fn preedit_diff(old: &str, new: &str) -> (usize, usize) {
    let mut prefix = 0;
    for ((index, old_char), (_, new_char)) in old.char_indices().zip(new.char_indices()) {
        if old_char != new_char {
            break;
        }
        prefix = index + old_char.len_utf8();
    }
    let old_rest = old.get(prefix..).unwrap_or_default();
    let new_rest = new.get(prefix..).unwrap_or_default();
    let mut suffix = 0;
    for ((index, old_char), (_, new_char)) in old_rest
        .char_indices()
        .rev()
        .zip(new_rest.char_indices().rev())
    {
        if old_char != new_char {
            break;
        }
        suffix = old_rest.len() - index;
    }
    (prefix, suffix)
}
/// Text committed by the hidden input over `start..end` of its old line.
///
/// The hidden input only edits the visual line under the caret, so its text
/// before the commit was `line_text` with `start..end` selected and the commit
/// sits between the unchanged prefix and suffix. A minimal diff cannot be used
/// here: selecting `间` and committing `时间` reports only `时` as inserted,
/// because the trailing `间` matches the selected text that is about to be
/// removed, and replacing the selection with that fragment would drop the
/// committed `间`.
pub(crate) fn ime_commit_text(
    line_text: &str,
    new_text: &str,
    start: usize,
    end: usize,
) -> Option<String> {
    let start = clamp_to_char_boundary(line_text, start);
    let end = clamp_to_char_boundary(line_text, end);
    let (start, end) = if start <= end {
        (start, end)
    } else {
        (end, start)
    };
    let prefix = line_text.get(..start)?;
    let suffix = line_text.get(end..)?;
    if !new_text.starts_with(prefix) || !new_text.ends_with(suffix) {
        return None;
    }
    let new_end = new_text.len().checked_sub(suffix.len())?;
    (new_end >= start).then(|| new_text[start..new_end].to_owned())
}
/// Text that replaces `selection` when the hidden input commits `new_text`.
///
/// `selection` is the document selection the composition started over and
/// `line_start` is the document offset of the hidden input's visual line. A
/// collapsed selection at either endpoint resolves the pending-composition
/// path, where the native input inserted at its collapsed caret.
pub(crate) fn ime_selection_replacement(
    line_text: &str,
    new_text: &str,
    line_start: usize,
    selection: &Range<usize>,
) -> Option<String> {
    let start = clamp_to_char_boundary(line_text, selection.start.saturating_sub(line_start));
    let end = clamp_to_char_boundary(line_text, selection.end.saturating_sub(line_start));
    ime_commit_text(line_text, new_text, start, end)
}
