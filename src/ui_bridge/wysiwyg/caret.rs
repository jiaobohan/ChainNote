//! Caret synchronization and pointer/selection completion.

use super::*;
/// Update the visible caret and the hidden IME input for the current line.
pub(crate) fn sync_caret(ui: &AppWindow, shared: &Shared) {
    sync_caret_inner(ui, shared, CaretSyncMode::Full);
}
/// How a caret sync treats marker rewrap and automatic scrolling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaretSyncMode {
    /// Normal sync: rewrap the active-row markers and scroll the caret into
    /// view.
    Full,
    /// During a pressed pointer gesture: do neither until the button is up,
    /// because a row-model reset or scroll recycles the pressed row and drops
    /// its mouse grab.
    Pointer,
    /// Pointer release without a selection drag: apply the deferred marker
    /// wrap but keep the viewport exactly where the click landed.
    PointerClick,
}
impl CaretSyncMode {
    pub(crate) fn for_pointer_release(dragged: bool) -> Self {
        if dragged {
            Self::Full
        } else {
            Self::PointerClick
        }
    }
}
/// Sync the caret during a mouse gesture that owns the row `TouchArea`.
///
/// `ListView` destroys and recreates row items when the active-row marker
/// wrap resets the model or when auto-scroll moves the pressed row out of the
/// viewport. Either one drops the mouse grab held by the row's `TouchArea`, so
/// the rest of the drag would never be delivered. The UI keeps a window-level
/// drag overlay alive for the whole gesture and the release handler defers
/// the active-row wrap and the final caret scroll until the button is up.
pub(crate) fn sync_caret_for_pointer(ui: &AppWindow, shared: &Shared) {
    sync_caret_inner(ui, shared, CaretSyncMode::Pointer);
}
/// Sync the caret after a plain click without dragging.
///
/// The clicked row is already visible; scrolling the caret again would jump
/// the viewport when average-height caret coordinates disagree with a tall
/// row such as a 180 px image row.
pub(crate) fn sync_caret_after_pointer_click(ui: &AppWindow, shared: &Shared) {
    sync_caret_inner(ui, shared, CaretSyncMode::PointerClick);
}
pub(crate) fn sync_caret_inner(ui: &AppWindow, shared: &Shared, mode: CaretSyncMode) {
    snap_collapsed_table_caret(shared);
    let pointer_state = if mode == CaretSyncMode::PointerClick {
        let scroll_before = ui.get_wysiwyg_scroll_y();
        let state = shared.wysiwyg.borrow();
        state.layout.as_ref().and_then(|layout| {
            let anchor = capture_scroll_anchor(ui, layout)?;
            let visual_before = layout.visual_for_offset(anchor.source);
            Some((anchor, visual_before, scroll_before, layout.total_height))
        })
    } else {
        None
    };
    if matches!(mode, CaretSyncMode::Full | CaretSyncMode::PointerClick) {
        if mode == CaretSyncMode::PointerClick {
            shared.wysiwyg.borrow_mut().pending_click_scroll = None;
        }
        let wrap_changed = refresh_active_wrap(ui, shared);
        if wrap_changed
            && let Some((anchor, visual_before, scroll_before, total_before)) = pointer_state
        {
            // A click can collapse a selection that was holding a code block
            // prefix or diagram card open. When that wrap change lies below
            // the viewport top, ListView's average-height estimate would drift
            // content-y and the scrollbar; pin the pixel scroll offset until
            // the new content height has settled. If a multi-line reflow
            // changed the viewport's local average, ListView already preserves
            // the top source position, and pinning the old numeric offset would
            // shift the page a frame later; only pin single-line collapses.
            let (visual_after, total_after, line_height) = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or((None, total_before, 1.0), |layout| {
                        let source_row = layout.row_for_offset(anchor.source);
                        let line_height = layout.row(source_row).line_height;
                        (
                            Some(layout.visual_for_offset(anchor.source)),
                            layout.total_height,
                            line_height,
                        )
                    })
            };
            let small_change = (total_after - total_before).abs() <= line_height * 1.5;
            if visual_after == Some(visual_before) && small_change {
                let generation = shared.begin_scroll_restore();
                shared.wysiwyg.borrow_mut().pending_click_scroll =
                    Some((scroll_before, generation));
                ui.set_wysiwyg_scroll_y(scroll_before);
                let weak = ui.as_weak();
                let shared_for_timer = shared.clone();
                Timer::single_shot(Duration::from_millis(0), move || {
                    if !shared_for_timer.scroll_restore_is_current(generation) {
                        return;
                    }
                    if let Some(ui) = weak.upgrade() {
                        ui.set_wysiwyg_scroll_y(scroll_before);
                    }
                });
                let shared_for_cleanup = shared.clone();
                Timer::single_shot(Duration::from_millis(100), move || {
                    let mut state = shared_for_cleanup.wysiwyg.borrow_mut();
                    if state
                        .pending_click_scroll
                        .is_some_and(|(_, pending)| pending == generation)
                    {
                        state.pending_click_scroll = None;
                    }
                });
            }
        }
    }
    let (cursor, anchor, selection, document_read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.cursor(),
            controller.anchor(),
            controller.selection(),
            controller.is_read_only(),
        )
    };
    // Table delete menu items are only meaningful for a caret inside a table.
    // Clear them before the early returns; the Wysiwyg path sets the real
    // state after the layout lookup below.
    ui.set_table_delete_row_enabled(false);
    ui.set_table_delete_column_enabled(false);

    let (
        visual,
        caret_x,
        caret_y,
        caret_row_top,
        caret_height,
        line_text,
        line_cursor,
        line_anchor,
        local_cursor,
        readonly,
        offset,
        width,
        height,
        font_size,
        caret_row,
        caret_visible,
        table_reveal,
        caret_table_index,
    ) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if layout.rows.is_empty() {
            return;
        }
        let Some(position) = layout.caret_position(cursor) else {
            return;
        };
        let caret_row = position.row;
        let row = layout.row(caret_row);
        let read_only = layout.is_read_only() || document_read_only;
        let line = position.line;
        let visual_line = row.visual_line(line);
        let local_cursor = position.local;
        let local_anchor = anchor.clamp(row.source_start(), row.source_end()) - row.source_start();
        let caret_height = caret_height_for_row(&row);
        let visual = row.visual_start() + line;
        let caret_row_top = listview_row_height(ui, layout) * visual as f32;

        let table_cell = row
            .table
            .as_ref()
            .filter(|info| info.kind() != markdown::TableRowKind::Delimiter)
            .and_then(|info| {
                let input = table_cell_input(row, cursor)?;
                let cell = info.grid.rows.get(info.row)?.cells.get(input.cell)?;
                Some((input, cell))
            });
        if let Some((input, cell)) = table_cell {
            let cell_index = input.cell;
            let line_text = row
                .text
                .get(input.range.clone())
                .unwrap_or_default()
                .to_owned();
            let content_len = cell.content.end.saturating_sub(cell.content.start);
            let raw_cursor = cursor.saturating_sub(cell.content.start).min(content_len);
            let raw_anchor = anchor.saturating_sub(cell.content.start).min(content_len);
            // Content boundaries (before a leading `**`, after a trailing one)
            // stay where they are; only positions strictly inside a marker run
            // snap to the nearest edge, matching where typing actually lands.
            let snapped_cursor = row
                .table_cell_snap_editable_local(cell_index, raw_cursor)
                .unwrap_or(raw_cursor);
            let snapped_anchor = row
                .table_cell_snap_editable_local(cell_index, raw_anchor)
                .unwrap_or(raw_anchor);
            // The hidden input keeps a trailing space typed at the end of the
            // cell, so the next character lands after it instead of being
            // swallowed by the parser's padding trim.
            let line_cursor = if cursor > cell.content.end {
                input.cursor
            } else {
                snapped_cursor
            };
            let line_anchor = if anchor > cell.content.end {
                anchor.saturating_sub(input.start).min(line_text.len())
            } else {
                snapped_anchor
            };
            let display_local =
                cell.content.start.saturating_sub(row.source_start()) + snapped_cursor;
            // The row model needs the raw caret inside trailing padding so the
            // IME preedit is anchored after the spaces the user just typed.
            let row_caret_local = if cursor > cell.content.end {
                local_cursor
            } else {
                display_local
            };
            let start_x = row.table_cell_relative_x(cell_index, 0).unwrap_or(0.0);
            // Measure the caret against the padded text so a space typed at
            // the end of the cell visibly advances the caret.
            let caret_relative = row
                .table_cell_relative_x_padded(cell_index, line_cursor)
                .unwrap_or(start_x);
            let end_relative = row
                .table_cell_relative_x_padded(cell_index, line_text.len())
                .unwrap_or(start_x);
            let caret_x = row.table_cell_x(cell_index).unwrap_or(row.content_x) + caret_relative;
            let caret_y = caret_row_top + (row.line_height - caret_height) * 0.5;
            let table_reveal = row.table.as_ref().map(|info| {
                (
                    info.table_index,
                    caret_x - row.content_x,
                    layout.table_visible_width(&row),
                    info.total_width,
                )
            });
            let caret_table_index = row
                .table
                .as_ref()
                .map_or(-1, |info| info.table_index as i32);
            (
                visual,
                caret_x,
                caret_y,
                caret_row_top,
                caret_height,
                line_text,
                line_cursor,
                line_anchor,
                row_caret_local,
                read_only,
                caret_relative - start_x,
                end_relative - start_x + 240.0,
                row.line_height,
                row.font_size,
                caret_row,
                true,
                table_reveal,
                caret_table_index,
            )
        } else {
            let line_text = row
                .text
                .get(visual_line.start..visual_line.end)
                .unwrap_or_default()
                .to_owned();
            let line_cursor = local_cursor.saturating_sub(visual_line.start);
            let line_anchor = local_anchor
                .clamp(visual_line.start, visual_line.end)
                .saturating_sub(visual_line.start);
            // The preview insertion moves the layout's active caret to the
            // end of the composition. Marker reveal must match that caret so
            // the measured prefix and the rendered spans use the same wrap.
            let marker_local = local_cursor
                .saturating_add(
                    state
                        .preedit_preview
                        .as_ref()
                        .map_or(0, |preview| preview.text.len()),
                )
                .min(row.text.len());
            let visible = visible_markers_for_row(
                layout,
                row,
                caret_row,
                caret_row,
                marker_local,
                &selection,
            );
            let syntax_segments = state.rows_model.syntax_segments_for_row(layout, caret_row);
            let caret_x = row.x_at_local_in_line_visible_with_syntax(
                local_cursor,
                line,
                &visible,
                &syntax_segments,
            );
            let caret_y = caret_row_top + (row.line_height - caret_height) * 0.5;
            (
                visual,
                caret_x,
                caret_y,
                caret_row_top,
                caret_height,
                line_text,
                line_cursor,
                line_anchor,
                local_cursor,
                row.readonly || read_only,
                row.column_in_line(local_cursor) * row.char_width(),
                row.column_in_line(visual_line.end) * row.char_width() + 240.0,
                row.line_height,
                row.font_size,
                caret_row,
                row.table.is_none(),
                None,
                -1,
            )
        }
    };

    // While an inline composition is inserted into the layout, the hidden
    // input must keep the original visual line and caret. Its text is what the
    // platform commits later; feeding it the preview text would make Slint
    // treat the composition as a document edit.
    let (line_text, line_cursor, line_anchor, offset, width, height, font_size) = {
        let state = shared.wysiwyg.borrow();
        if let Some(preview) = state.preedit_preview.as_ref() {
            (
                preview.hidden_line_text.clone(),
                preview.hidden_line_cursor,
                preview.hidden_line_anchor,
                preview.hidden_offset,
                preview.hidden_width,
                preview.hidden_height,
                preview.hidden_font_size,
            )
        } else {
            (
                line_text,
                line_cursor,
                line_anchor,
                offset,
                width,
                height,
                font_size,
            )
        }
    };

    if let Some((table_index, caret_relative, visible_width, total_width)) = table_reveal {
        reveal_table_caret(ui, table_index, caret_relative, visible_width, total_width);
    }

    let model_caret = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        state
            .preedit_preview
            .as_ref()
            .map_or((caret_row, local_cursor), |preview| {
                layout
                    .caret_position(preview.start + preview.text.len())
                    .map_or((caret_row, local_cursor), |position| {
                        (position.row, position.local)
                    })
            })
    };
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .update(selection.clone(), model_caret, &[]);

    let measure = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let row = layout.row(caret_row);
        if row.table.is_some() {
            table_cell_caret_measure(row, cursor).map_or_else(
                || CaretMeasure::disabled(row.font_size),
                |measure| CaretMeasure {
                    spans: measure.prefix_spans,
                    start: measure.prefix_start,
                    font_size: row.font_size,
                    heading: false,
                    enabled: true,
                    table_cell: true,
                    cell_spans: measure.cell_spans,
                    cell_width: measure.cell_width,
                    cell_alignment: measure.alignment,
                },
            )
        } else if local_cursor > MEASURE_PREFIX_MAX_BYTES {
            // Very long prefixes use the row geometry to avoid re-laying out
            // the whole line per key.
            CaretMeasure::disabled(row.font_size)
        } else {
            let line = row.line_for_local(local_cursor);
            let marker_local = local_cursor
                .saturating_add(
                    state
                        .preedit_preview
                        .as_ref()
                        .map_or(0, |preview| preview.text.len()),
                )
                .min(row.text.len());
            let visible = visible_markers_for_row(
                layout,
                row,
                caret_row,
                caret_row,
                marker_local,
                &selection,
            );
            let visual = row.visual_line(line);
            let syntax_segments = state.rows_model.syntax_segments_for_row(layout, caret_row);
            CaretMeasure {
                spans: ui_spans_for_range_with_syntax(
                    &row,
                    visual.start..local_cursor,
                    &visible,
                    &syntax_segments,
                ),
                start: row.visible_text_start(&visible, line),
                font_size: row.font_size,
                heading: matches!(row.kind, RowKind::Heading(_)),
                enabled: true,
                table_cell: false,
                cell_spans: Vec::new(),
                cell_width: 0.0,
                cell_alignment: 0,
            }
        }
    };

    ui.set_caret_row(visual as i32);
    ui.set_caret_table_index(caret_table_index);
    ui.set_caret_x(caret_x);
    ui.set_measure_prefix_spans(ModelRc::new(VecModel::from(measure.spans)));
    ui.set_measure_prefix_start(measure.start);
    ui.set_measure_prefix_font_size(measure.font_size);
    ui.set_measure_prefix_heading(measure.heading);
    ui.set_measure_prefix_table_cell(measure.table_cell);
    ui.set_measure_cell_spans(ModelRc::new(VecModel::from(measure.cell_spans)));
    ui.set_measure_cell_width(measure.cell_width);
    ui.set_measure_cell_alignment(measure.cell_alignment);
    ui.set_measure_prefix_enabled(measure.enabled);
    ui.set_caret_y(caret_y);
    ui.set_caret_row_top(caret_row_top);
    ui.set_caret_height(caret_height);
    ui.set_caret_visible(caret_visible);
    if matches!(mode, CaretSyncMode::Full) {
        // Keep the pressed row in the instantiated viewport for the whole
        // gesture; only a released drag reveals the final caret. A plain
        // click leaves the viewport under the pointer.
        ui.invoke_ensure_caret_visible(caret_y, caret_height);
    }
    ui.invoke_sync_hidden(
        line_text.as_str().into(),
        line_cursor as i32,
        line_anchor as i32,
        readonly,
        offset,
        width,
        height,
        font_size,
    );
    trace_ime_anchor(ui, shared, caret_y);
    super::super::refresh_outline_active(ui, shared);
    refresh_table_delete_actions(ui, shared);
}
/// Diagnostic for the native IME anchor: compare the average-height caret y
/// (`caret-y + content-y`, the pre-fix hidden-input position) with the row's
/// painted caret y reported by Slint (`caret-viewport-y`, the new position).
/// `delta` is the correction applied to the old formula. Enable with
/// `CHAINNOTE_IME_ANCHOR_TRACE=1`; appended to `target/ime-anchor.log`.
pub(crate) fn trace_ime_anchor(ui: &AppWindow, shared: &Shared, caret_y: f32) {
    if std::env::var_os("CHAINNOTE_IME_ANCHOR_TRACE").is_none() {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(32), move || {
        use std::io::Write as _;
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
            return;
        }
        let virtual_viewport_y = caret_y + ui.get_editor_scroll_y();
        let actual_viewport_y = ui.get_caret_viewport_y();
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/ime-anchor.log")
        {
            let _ = writeln!(
                log,
                "row={} virtual={:.2} actual={:.2} delta={:.2}",
                ui.get_caret_row(),
                virtual_viewport_y,
                actual_viewport_y,
                actual_viewport_y - virtual_viewport_y
            );
        }
    });
}
/// Update only the rows whose selection geometry changed.
pub(crate) fn update_selection(shared: &Shared) {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    state
        .rows_model
        .update(selection, (caret_row, caret_local), &[]);
}
pub(crate) fn finish_selection(ui: &AppWindow, shared: &Shared) {
    finish_selection_inner(ui, shared, false);
}
/// Apply a click-driven caret/selection change while keeping the viewport
/// under the clicked row. Right-click retargeting and menu actions operate on
/// a visible row, so revealing an average-space caret would scroll away from
/// the menu anchor on tall rows or near the viewport edge.
pub(crate) fn finish_pointer_click(ui: &AppWindow, shared: &Shared) {
    hide_inline_link_completion(ui, shared);
    update_selection(shared);
    sync_caret_after_pointer_click(ui, shared);
    super::super::refresh_ui_status(ui, shared);
}
/// Selection update for a pointer press/move. The active-row wrap and the
/// caret auto-scroll are deferred so the pressed `TouchArea` is not recycled
/// mid-drag; see [`sync_caret_for_pointer`].
pub(crate) fn finish_pointer_selection(ui: &AppWindow, shared: &Shared) {
    shared.wysiwyg.borrow_mut().pointer_selection_active = true;
    finish_selection_inner(ui, shared, true);
}
pub(crate) fn finish_selection_inner(ui: &AppWindow, shared: &Shared, pointer_gesture: bool) {
    hide_inline_link_completion(ui, shared);
    update_selection(shared);
    if pointer_gesture {
        sync_caret_for_pointer(ui, shared);
    } else {
        sync_caret(ui, shared);
    }
    super::super::refresh_ui_status(ui, shared);
}
