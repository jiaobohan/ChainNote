//! Source text input, deletion, newline and local edit application.

use super::*;
/// Apply the hidden input's line text to the controller.
pub(crate) fn handle_hidden_edited(ui: &AppWindow, shared: &Shared, text: &str) {
    // A commit replaces any client-side composition overlay. The platform path
    // leaves this property empty, so clearing is harmless there.
    ui.set_preedit_preview("".into());
    if shared.tabs.borrow().is_read_only() {
        // A read-only hidden input should never emit `edited`, but a stale
        // platform callback must not bypass the controller guard.
        remove_preedit_preview_layout(ui, shared);
        sync_caret(ui, shared);
        return;
    }
    // Some platforms commit straight from a non-empty preedit; restore the
    // real layout before reading the line the commit applies to. Do not
    // re-sync the hidden input in the middle of its own edit callback.
    let removed_preview = take_preedit_preview(ui, shared);
    shared.wysiwyg.borrow_mut().preedit_active = false;
    let (selection, cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.anchor(),
        )
    };
    if ui.get_suppress_input() {
        return;
    }
    if !selection.is_empty() {
        let table_rectangle = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().is_some_and(|layout| {
                let row_index = layout.row_for_offset(selection.start);
                row_index < layout.rows.len()
                    && layout.rows[row_index]
                        .table
                        .as_ref()
                        .and_then(|info| info.grid.cell_selection(&selection))
                        .is_some()
            })
        };
        if table_rectangle {
            sync_caret(ui, shared);
            return;
        }
    }

    let (line_start, line_text, readonly, table_cell) =
        if let Some((preview, _)) = removed_preview.as_ref() {
            // The inline preview may have re-wrapped the row, so the layout's
            // current visual line no longer necessarily matches the hidden
            // input's line. The preview captured the original line before the
            // insertion; use its offsets for the commit diff.
            (
                preview.hidden_line_start,
                preview.hidden_line_text.clone(),
                false,
                false,
            )
        } else {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return;
            };
            let Some(position) = layout.caret_position(cursor) else {
                return;
            };
            let row = layout.row(position.row);
            let table_values = if row
                .table
                .as_ref()
                .is_some_and(|info| info.kind() != markdown::TableRowKind::Delimiter)
                && let Some(input) = table_cell_input(row, row.source_start() + position.local)
            {
                Some((
                    input.start,
                    row.text.get(input.range).unwrap_or_default().to_owned(),
                    false,
                    true,
                ))
            } else {
                None
            };
            table_values.unwrap_or_else(|| {
                let visual = row.visual_line(position.line);
                (
                    row.source_start() + visual.start,
                    row.text
                        .get(visual.start..visual.end)
                        .unwrap_or_default()
                        .to_owned(),
                    row.readonly,
                    false,
                )
            })
        };
    if readonly {
        sync_caret(ui, shared);
        return;
    }
    if line_text == text {
        sync_caret(ui, shared);
        return;
    }

    // A selection preview collapsed the hidden input at the composition start,
    // so a platform that commits straight from a non-empty preedit reports the
    // committed bytes inserted at that offset while the real selection is
    // still restored in the controller. Apply the whole original selection
    // once instead of using the normal hidden-line replacement branch.
    if let Some((preview, _)) = removed_preview.as_ref()
        && preview.restore.is_some()
    {
        let selection = preview.replaced.clone();
        let local_start = selection.start.saturating_sub(preview.hidden_line_start);
        let inserted = ime_commit_text(&line_text, text, local_start, local_start)
            .or_else(|| wysiwyg::line_diff(&line_text, text).map(|(_, inserted)| inserted));
        let Some(inserted) = inserted else {
            sync_caret(ui, shared);
            return;
        };
        let cursor_after = selection.start + inserted.len();
        apply_range(ui, shared, selection, &inserted, cursor_after, cursor_after);
        return;
    }

    let sanitized = if table_cell {
        markdown::escape_cell_text(text)
    } else {
        String::new()
    };
    if table_cell && sanitized == line_text {
        sync_caret(ui, shared);
        return;
    }

    // A commit that arrives while no empty-preedit update was seen (platform
    // order differs) replaces the selection the composition started over. The
    // controller is still collapsed there; anything else means the caret moved
    // after the composition started, so the pending state is stale.
    let pending = {
        let mut state = shared.wysiwyg.borrow_mut();
        match state.ime.take() {
            Some(pending)
                if cursor == pending.selection.start && anchor == pending.selection.start =>
            {
                Some(pending)
            }
            Some(_) => {
                state.rows_model.set_ime_selection(None);
                None
            }
            None => None,
        }
    };
    if let Some(pending) = pending {
        shared.wysiwyg.borrow().rows_model.set_ime_selection(None);
        // The platform committed straight from a non-empty preedit; the next
        // composition must be treated as a new one.
        shared.wysiwyg.borrow_mut().preedit_active = false;
        let source = if table_cell { sanitized.as_str() } else { text };
        // The collapsed composition inserts at `selection.start`, so the old
        // hidden selection is empty and the commit is the whole middle slice.
        let collapsed = pending.selection.start..pending.selection.start;
        let inserted = ime_selection_replacement(&line_text, source, line_start, &collapsed)
            .or_else(|| wysiwyg::line_diff(&line_text, source).map(|(_, inserted)| inserted));
        let Some(inserted) = inserted else {
            sync_caret(ui, shared);
            return;
        };
        // Reinstall the original caret/anchor before the edit so history's
        // "selection before" matches what the user actually had selected.
        let (restore_cursor, restore_anchor) = pending.restore;
        shared
            .tabs
            .borrow_mut()
            .update_cursor(restore_cursor, restore_anchor);
        let cursor_after = pending.selection.start + inserted.len();
        apply_range(
            ui,
            shared,
            pending.selection,
            &inserted,
            cursor_after,
            cursor_after,
        );
        return;
    }

    if table_cell {
        let hidden_cursor = clamp_to_char_boundary(text, ui.get_hidden_cursor().max(0) as usize);
        let hidden_anchor = clamp_to_char_boundary(text, ui.get_hidden_anchor().max(0) as usize);
        let cursor_after = line_start + markdown::escape_cell_text(&text[..hidden_cursor]).len();
        let anchor_after = line_start + markdown::escape_cell_text(&text[..hidden_anchor]).len();
        let Some((local_range, replacement)) = wysiwyg::line_diff(&line_text, &sanitized) else {
            sync_caret(ui, shared);
            return;
        };
        let range = line_start + local_range.start..line_start + local_range.end;
        apply_range(ui, shared, range, &replacement, cursor_after, anchor_after);
        return;
    }

    if !selection.is_empty() {
        // The restored hidden selection spans the part of the document
        // selection that falls on this visual line; the commit replaced it.
        let inserted = ime_selection_replacement(&line_text, text, line_start, &selection)
            .or_else(|| wysiwyg::line_diff(&line_text, text).map(|(_, inserted)| inserted));
        let Some(inserted) = inserted else {
            sync_caret(ui, shared);
            return;
        };
        let cursor_after = selection.start + inserted.len();
        apply_range(ui, shared, selection, &inserted, cursor_after, cursor_after);
        return;
    }

    let hidden_cursor = ui.get_hidden_cursor().max(0) as usize;
    let hidden_anchor = ui.get_hidden_anchor().max(0) as usize;
    let cursor_after = line_start + clamp_to_char_boundary(text, hidden_cursor);
    let anchor_after = line_start + clamp_to_char_boundary(text, hidden_anchor);
    let Some((local_range, replacement)) = wysiwyg::line_diff(&line_text, text) else {
        sync_caret(ui, shared);
        return;
    };
    let range = line_start + local_range.start..line_start + local_range.end;
    apply_range(ui, shared, range, &replacement, cursor_after, anchor_after);
}
/// Source-mode Backspace/Delete: plain grapheme or selection removal.
///
/// Wysiwyg additionally removes whole list prefixes and table cells; Source
/// must stay byte-literal like the native editor it replaces.
pub(crate) fn source_delete(ui: &AppWindow, shared: &Shared, forward: bool) {
    let (selection, cursor, source) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.document().text().to_owned(),
        )
    };
    let range = if !selection.is_empty() {
        selection
    } else {
        let motion = if forward {
            CaretMotion::Right
        } else {
            CaretMotion::Left
        };
        let next = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .map_or(cursor, |layout| layout.move_caret(&source, cursor, motion))
        };
        if next == cursor {
            return;
        }
        if forward { cursor..next } else { next..cursor }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}
pub(crate) fn delete_backward(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Source {
        source_delete(ui, shared, false);
        return;
    }
    let selection = shared.tabs.borrow().selection();
    if !selection.is_empty() && delete_table_cell_selection(ui, shared, &selection) {
        return;
    }
    let (in_table, table_range) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if !layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some())
        {
            (false, None)
        } else if table_cell_context(layout, cursor).is_some() {
            if !selection.is_empty() {
                (
                    true,
                    layout.is_editable_range(&selection).then_some(selection),
                )
            } else {
                (true, table_delete_range(layout, source, cursor, false))
            }
        } else {
            (true, None)
        }
    };
    if in_table {
        if let Some(range) = table_range {
            let after = range.start;
            apply_range(ui, shared, range, "", after, after);
        }
        return;
    }

    let range = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        if selection.is_empty()
            && !offset_is_code_block(shared, cursor)
            && let Some(range) = wysiwyg::list_prefix_removal(source, cursor)
        {
            range
        } else if selection.is_empty() {
            if cursor == 0 {
                return;
            }
            let boundary = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or(TableBoundaryBackspace::Normal, |layout| {
                        table_boundary_backspace(layout, source, cursor)
                    })
            };
            match boundary {
                TableBoundaryBackspace::Remove(range) => range,
                TableBoundaryBackspace::Ignore => return,
                TableBoundaryBackspace::Normal => {
                    let previous = {
                        let state = shared.wysiwyg.borrow();
                        state.layout.as_ref().map_or(cursor, |layout| {
                            layout.move_caret(source, cursor, CaretMotion::Left)
                        })
                    };
                    previous..cursor
                }
            }
        } else {
            selection
        }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}
pub(crate) fn delete_forward(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Source {
        source_delete(ui, shared, true);
        return;
    }
    let selection = shared.tabs.borrow().selection();
    if !selection.is_empty() && delete_table_cell_selection(ui, shared, &selection) {
        return;
    }
    let (in_table, table_range) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if !layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some())
        {
            (false, None)
        } else if table_cell_context(layout, cursor).is_some() {
            if !selection.is_empty() {
                (
                    true,
                    layout.is_editable_range(&selection).then_some(selection),
                )
            } else {
                (true, table_delete_range(layout, source, cursor, true))
            }
        } else {
            (true, None)
        }
    };
    if in_table {
        if let Some(range) = table_range {
            let after = range.start;
            apply_range(ui, shared, range, "", after, after);
        }
        return;
    }

    let range = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        if selection.is_empty() {
            if cursor >= source.len() {
                return;
            }
            let next = {
                let state = shared.wysiwyg.borrow();
                state.layout.as_ref().map_or(cursor, |layout| {
                    layout.move_caret(source, cursor, CaretMotion::Right)
                })
            };
            cursor..next
        } else {
            selection
        }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}
/// Normalize clipboard/IME text before computing insertion offsets.
///
/// The controller stores LF for every newline. Measuring the caret from the
/// raw clipboard bytes overshoots by one byte per CRLF/CR newline when the
/// paste lands before existing text, leaving the caret inside a following
/// line.
pub(crate) fn normalize_insert_text(text: &str) -> String {
    file_service::normalize_newlines(text).0
}
pub(crate) fn insert_text(ui: &AppWindow, shared: &Shared, text: &str) {
    let normalized = normalize_insert_text(text);
    let text = normalized.as_str();
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let (in_table_row, table_cell, selection_editable) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let in_table_row = layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some());
        (
            in_table_row,
            table_cell_context(layout, cursor),
            layout.is_editable_range(&selection),
        )
    };
    if let Some(cell_range) = table_cell {
        let sanitized = markdown::escape_cell_text(text);
        if sanitized.is_empty() {
            return;
        }
        let range = if selection.is_empty() {
            let at = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or(cursor, |layout| layout.table_snap_editable_offset(cursor))
            };
            let at = at.clamp(cell_range.start, cell_range.end);
            at..at
        } else if selection_editable {
            selection
        } else {
            return;
        };
        let cursor_after = range.start + sanitized.len();
        apply_range(ui, shared, range, &sanitized, cursor_after, cursor_after);
        return;
    }
    if in_table_row {
        return;
    }

    let range = if selection.is_empty() {
        cursor..cursor
    } else {
        selection
    };
    let cursor_after = range.start + text.len();
    apply_range(ui, shared, range, text, cursor_after, cursor_after);
}
pub(crate) fn insert_newline(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Source {
        let (selection, cursor) = {
            let controller = shared.tabs.borrow();
            (controller.selection(), controller.cursor())
        };
        let range = if selection.is_empty() {
            cursor..cursor
        } else {
            selection
        };
        let cursor_after = range.start + 1;
        apply_range(ui, shared, range, "\n", cursor_after, cursor_after);
        return;
    }
    if cursor_in_table_row(shared) {
        // Enter inside a table is owned by [`table_enter`]; keep the generic
        // paragraph split out of table chrome in case this helper is reused.
        return;
    }
    if let Some(edit) = enter_fence_edit(shared) {
        apply_range(
            ui,
            shared,
            edit.range,
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        );
        return;
    }
    let code_context = {
        let selection = shared.tabs.borrow().selection();
        if selection.is_empty() {
            offset_is_code_block(shared, selection.start)
        } else {
            selection_touches_code_block(shared)
        }
    };
    let (range, inserted, cursor_after, anchor_after) = {
        let controller = shared.tabs.borrow();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let source = controller.document().text();
        if code_context {
            if selection.is_empty() {
                let inserted = "
"
                .to_owned();
                let after = cursor + inserted.len();
                (cursor..cursor, inserted, after, after)
            } else {
                let inserted = "
"
                .to_owned();
                let after = selection.start + inserted.len();
                (selection, inserted, after, after)
            }
        } else if !selection.is_empty() {
            let inserted = wysiwyg::block_continuation(source, selection.start)
                .unwrap_or_else(|| "\n".to_owned());
            let after = selection.start + inserted.len();
            (selection, inserted, after, after)
        } else if let Some(edit) = wysiwyg::empty_list_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::empty_footnote_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::empty_quote_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::enter_edit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else {
            let inserted = "\n".to_owned();
            let after = cursor + inserted.len();
            (cursor..cursor, inserted, after, after)
        }
    };
    apply_range(ui, shared, range, &inserted, cursor_after, anchor_after);
}
/// Auto-close edit for Enter on an unclosed code fence opening line.
///
/// Only Wysiwyg with an empty selection outside an active IME composition
/// reaches the fence helper; Source, read-only preview and selections keep the
/// literal newline path.
pub(crate) fn enter_fence_edit(shared: &Shared) -> Option<wysiwyg::FormatEdit> {
    if shared.wysiwyg.borrow().preedit_active {
        return None;
    }
    let controller = shared.tabs.borrow();
    if controller.view_mode() != ViewMode::Wysiwyg || !controller.selection().is_empty() {
        return None;
    }
    wysiwyg::fence_enter(controller.document().text(), controller.cursor())
}
/// Visual rows covered by the current selection and the caret's visual row.
///
/// Local edits notify the old rows so a selection that moved after a row
/// insert/delete cannot keep a stale highlight. Command and history paths
/// share this snapshot instead of duplicating the mapping.
pub(crate) fn local_edit_visual_context(shared: &Shared) -> (Vec<usize>, Option<usize>) {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let caret = controller.cursor();
    let state = shared.wysiwyg.borrow();
    state.layout.as_ref().map_or((Vec::new(), None), |layout| {
        let selection_rows = layout
            .selection_visual_range(&selection)
            .map(|rows| (*rows.start()..=*rows.end()).collect::<Vec<_>>())
            .unwrap_or_default();
        let caret_row = layout
            .caret_position(caret)
            .map(|position| layout.row(position.row).visual_start() + position.line);
        (selection_rows, caret_row)
    })
}
/// Apply one edit without letting `ensure-caret-visible` move the viewport.
pub(crate) fn sync_caret_preserving_viewport(ui: &AppWindow, shared: &Shared) {
    let previous = ui.get_suppress_caret_scroll();
    ui.set_suppress_caret_scroll(true);
    sync_caret(ui, shared);
    ui.set_suppress_caret_scroll(previous);
}
pub(crate) fn apply_range(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
    cursor: usize,
    anchor: usize,
) {
    // Any real document change ends an inline composition first; otherwise
    // the preview bytes would be treated as document text by the range math.
    end_preedit_preview(ui, shared);
    if shared.tabs.borrow().is_read_only() {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
        return;
    }
    let editable = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .is_some_and(|layout| layout.is_editable_range(&range))
    };
    if !editable {
        shared.tabs.borrow_mut().set_error(readonly_block_error());
        super::super::refresh_ui_status(ui, shared);
        sync_caret(ui, shared);
        return;
    }

    // Capture the old selection/caret rows before the controller changes the
    // document. The local-edit notification path needs the pre-edit visual
    // indices to clear selection painting on rows that are about to shift.
    let (old_selection_rows, old_caret_row) = local_edit_visual_context(shared);

    let applied = shared.tabs.borrow_mut().replace_source_range_applied(
        range.clone(),
        replacement,
        cursor,
        anchor,
    );
    if let Some(applied) = applied {
        super::super::dismiss_all_errors(shared);
        // Ordered-list renumbering can expand the edit beyond this row; use
        // the controller's actual range/replacement so the local layout path
        // never misses a marker change. Multi-row edits fall back to rebuild.
        if !try_apply_local_edit(
            ui,
            shared,
            &applied.range,
            &applied.replacement,
            &old_selection_rows,
            old_caret_row,
            true,
        ) {
            super::super::after_edit_with_scroll_edit(
                ui,
                shared,
                applied.range,
                applied.replacement.len(),
            );
        }
    } else {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
    }
    refresh_inline_link_completion(ui, shared);
}
/// Apply a single-row edit without reparsing Markdown or resetting the
/// `ListView` model. Returns `false` when the layout says the edit is
/// structural and must take the full rebuild path.
pub(crate) fn try_apply_local_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: &Range<usize>,
    replacement: &str,
    old_selection_rows: &[usize],
    old_caret_row: Option<usize>,
    reveal_caret: bool,
) -> bool {
    let started = Instant::now();
    let (selection, caret, document_key) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            (
                controller.document_serial(),
                controller.document().revision(),
            ),
        )
    };
    let previous_key = (document_key.0, document_key.1.saturating_sub(1));
    // Auto-scrolling edits reveal the caret as usual. History operations pass
    // `false` so an undo never moves a reader who scrolled away from it; the
    // anchor also restores the top row if the active-row wrap resets the model.
    let preserve_anchor = if reveal_caret {
        None
    } else {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| capture_scroll_anchor(ui, layout))
    };
    let scroll_generation = if reveal_caret {
        None
    } else {
        Some(shared.begin_scroll_restore())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let previous_layout = state.layout.clone();
    let Some(mut layout) = state.layout.take() else {
        return false;
    };
    let analysis_window = layout.analysis_edit_window(range, replacement);
    state.rows_model.detach_layout();
    let Some(edit) = Rc::make_mut(&mut layout).apply_local_edit(range.clone(), replacement) else {
        state.rows_model.update_layout_keep_syntax(layout.clone());
        state.layout = Some(layout);
        return false;
    };

    let mut caret_position = layout
        .caret_position(caret)
        .map_or((0, 0), |position| (position.row, position.local));
    let affected = Rc::make_mut(&mut layout).set_marker_focus(
        Some((caret_position.0, caret_position.1)),
        selection.clone(),
    );
    let wrap_changed = !affected.is_empty();
    if wrap_changed {
        caret_position = layout
            .caret_position(caret)
            .map_or((0, 0), |position| (position.row, position.local));
    }
    let content_width = layout.ui_content_width();
    // Table cell edits can change column widths; clamp this table's preserved
    // horizontal offset to the new scroll limit and notify every physical row
    // so the scrollbar max/geometry is rebuilt.
    let table_scroll = edit.table_rows.as_ref().and_then(|rows| {
        let row = layout.rows.get(rows.start)?;
        let info = row.table.as_ref()?;
        Some((info.table_index, layout.table_scroll_limit(&row)))
    });
    let edit_row = edit.row;
    let old_visual_count = edit.old_visual_count;
    let new_visual_count = edit.new_visual_count;
    let byte_delta = edit.byte_delta;
    let tables_changed = edit.tables_changed;
    let table_state = tables_changed.then(|| {
        let readonly = layout.readonly_ranges();
        let offsets = table_scroll_offsets_for_layout(ui, previous_layout.as_deref(), &layout);
        (readonly, offsets)
    });
    state
        .rows_model
        .update_layout_after_edit(layout.clone(), edit_row);
    if wrap_changed {
        let tail_padding = tail_padding_for(ui, &layout);
        state.rows_model.set_tail_padding_silent(tail_padding);
        state
            .rows_model
            .reset(layout.clone(), selection, caret_position);
        reset_first_row_report(ui);
    } else {
        state.rows_model.notify_local_edit(
            edit,
            old_selection_rows,
            old_caret_row,
            selection,
            caret_position,
        );
    }
    state.layout = Some(layout);
    drop(state);

    shared.update_analysis_cache_after_edit(previous_key, document_key, analysis_window);
    if let Some((readonly, offsets)) = table_state {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_wysiwyg_readonly_ranges(readonly);
        ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(offsets)));
    } else {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .shift_wysiwyg_readonly_cache(range.start, byte_delta);
    }
    if let Some((table_index, limit)) = table_scroll {
        let offsets = ui.get_table_scroll_offsets();
        if let Some(current) = offsets.row_data(table_index)
            && current > limit
        {
            offsets.set_row_data(table_index, limit);
        }
    }
    publish_layout_geometry(ui, shared, content_width);
    if reveal_caret {
        sync_caret(ui, shared);
    } else {
        sync_caret_preserving_viewport(ui, shared);
    }
    if let (Some(anchor), Some(generation)) = (preserve_anchor, scroll_generation) {
        restore_scroll_anchor(ui, shared, anchor);
        schedule_scroll_restore(ui, shared, anchor, generation);
    }
    // A local edit can cross the viewport height threshold. Update the
    // scroll-past-end padding after the caret sync so the new row count cannot
    // change the average-height coordinate space under that scroll.
    update_tail_padding(ui, shared);
    super::super::refresh_ui_status(ui, shared);
    super::super::schedule_document_meta(ui, shared);
    super::super::schedule_recovery(ui, shared);
    if !ui.get_hidden_focused() {
        ui.invoke_focus_hidden();
    }
    if std::env::var_os("CHAINNOTE_WYSIWYG_TRACE").is_some() {
        use std::io::Write as _;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/wysiwyg-w1-perf.log")
        {
            let _ = writeln!(
                log,
                "local_edit_ms={:.3} row={} visual_delta={} old_lines={} new_lines={}",
                started.elapsed().as_secs_f64() * 1000.0,
                edit_row,
                new_visual_count as isize - old_visual_count as isize,
                old_visual_count,
                new_visual_count,
            );
        }
    }
    true
}
