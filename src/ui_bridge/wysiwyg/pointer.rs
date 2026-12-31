//! Pointer gestures, hit testing, hover, drag and row context menus.

use super::*;
/// Whether this visual row is the clickable header of the front-matter panel.
///
/// The whole header row toggles the panel, like the reference disclosure row;
/// the chevron is only its visual affordance.
pub(crate) fn metadata_toggle_at(shared: &Shared, visual: usize) -> bool {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    // Blank scroll-past-end rows are not part of the document; a click there
    // must not toggle the leading front-matter card through row 0.
    if visual >= layout.visual_line_count() {
        return false;
    }
    let Some((index, line)) = layout.row_for_visual(visual) else {
        return false;
    };
    if line != 0 || index != 0 {
        return false;
    }
    let Some(row) = layout.rows.get(index) else {
        return false;
    };
    row.kind == RowKind::FrontMatter
        && layout
            .metadata()
            .is_some_and(|metadata| metadata.collapsible())
}
/// Pointer down/click on a row.
pub(crate) fn handle_row_pointer(
    ui: &AppWindow,
    shared: &Shared,
    row: i32,
    x: f32,
    _y: f32,
    shift: bool,
    control: bool,
) {
    hide_inline_link_completion(ui, shared);
    let row = row.max(0) as usize;
    // A press that only opens a link or starts a context gesture must not make
    // the release apply a stale selection scroll.
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
    }
    // The UI arms its window-level drag overlay only for presses that really
    // start a text gesture. Opening a link can replace the tab (and the
    // pressed row) before the button is released.
    ui.set_pointer_press_selects(false);
    if metadata_toggle_at(shared, row) {
        toggle_metadata_card(ui, shared);
        return;
    }
    let Some((offset, readonly)) = row_offset_at(shared, row, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);

    if control
        && let Some(target) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.link_at(offset))
                .cloned()
        }
    {
        open_link(ui, shared, &target);
        return;
    }

    // Primary+Click on `[^label]` jumps to its in-place definition.
    if control
        && let Some(target) = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().and_then(|layout| {
                let label = layout.footnote_reference_label_at(offset)?;
                layout.footnote_definition_offset(label)
            })
        }
    {
        super::super::jump_to_source_offset(ui, shared, target);
        return;
    }

    // Primary+Click on footnote definition content jumps back to its first
    // citation, matching the badge click and middle-click navigation.
    if control
        && let Some(target) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| footnote_definition_target_at(layout, offset))
        }
    {
        super::super::jump_to_source_offset(ui, shared, target);
        return;
    }

    // A pointer gesture moves the caret/selection away from the composition
    // anchor; drop the hidden replacement instead of restoring the old
    // selection later.
    cancel_ime_replacement(shared);
    let anchor = if shift {
        shared.tabs.borrow().anchor()
    } else {
        offset
    };
    shared.tabs.borrow_mut().update_cursor(offset, anchor);
    if !readonly {
        super::super::dismiss_all_errors(shared);
    }
    // Read-only rows already show a persistent "只读占位" badge. Do not open
    // the error strip on click: its layout height would shift the whole
    // document while the user is inspecting a table/front-matter placeholder.
    finish_pointer_selection(ui, shared);
    ui.set_pointer_press_selects(true);
    ui.invoke_focus_hidden();
}
/// Jump from an in-place footnote definition back to its first citation.
///
/// Only the number badge on the definition's first line is clickable without
/// a modifier; a plain click on the `[^label]:` text itself places a caret so
/// the prefix can be edited, while Primary+Click and middle-click on the
/// definition content also jump back. Definitions without a citation keep the
/// plain text cursor and ignore the click.
pub(crate) fn footnote_definition_clicked(ui: &AppWindow, shared: &Shared, visual: i32) {
    let target = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((row, line)) = layout.row_for_visual(visual.max(0) as usize) else {
            return;
        };
        if line != 0 {
            return;
        }
        if row >= layout.rows.len() {
            return;
        }
        let Some(info) = layout.rows[row].footnote.as_ref() else {
            return;
        };
        layout.footnote_reference_offset(&info.label)
    };
    if let Some(target) = target {
        super::super::jump_to_source_offset(ui, shared, target);
    }
    ui.invoke_focus_hidden();
}
/// Toggle the task checkbox of the visual row clicked in the UI.
///
/// Only the first visual line of a task row owns the checkbox. The handler
/// preserves the document caret and viewport, then funnels the marker edit
/// through the controller so it shares history and the Wysiwyg readonly guard.
/// Keeping the viewport is important when the old caret is off-screen: a
/// deferred caret-visibility pass would jump away from the clicked task.
pub(crate) fn toggle_task_at_visual(ui: &AppWindow, shared: &Shared, visual: i32) {
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
    }
    if shared.tabs.borrow().is_read_only() {
        ui.invoke_focus_hidden();
        return;
    }
    let visual = visual.max(0) as usize;
    let offset = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((row, line)) = layout.row_for_visual(visual) else {
            return;
        };
        if line != 0 {
            return;
        }
        layout.row(row).source_start()
    };
    let changed = shared.tabs.borrow_mut().toggle_task_at(offset);
    if changed {
        after_task_toggle(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_hidden();
}
/// Toggle the task row captured by the context menu.
pub(crate) fn toggle_context_task(ui: &AppWindow, shared: &Shared) {
    let visual =
        current_context_target(shared).and_then(|target| target.task.map(|_| target.visual));
    close_context_menu(ui);
    if let Some(visual) = visual {
        toggle_task_at_visual(ui, shared, visual.min(i32::MAX as usize) as i32);
    }
}
/// Dragging extends the selection from the existing anchor.
///
/// `y` is the pointer's offset from the pressed row's top. The pressed row
/// keeps receiving the gesture even when the pointer has moved over other
/// visual lines; resolving the offset against the layout's real row heights
/// stays correct even though the `ListView` scrolls and anchors rows in its
/// average-height virtual space.
pub(crate) fn handle_row_drag(ui: &AppWindow, shared: &Shared, row: i32, x: f32, y: f32) {
    let row = row.max(0) as usize;
    let (target, pointer_y) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let pressed_y = layout.row_for_visual(row).map_or(y, |(pressed_row, line)| {
            layout.visual_top(pressed_row, line) + y
        });
        (layout.visual_for_drag(row, y), pressed_y)
    };
    let Some(offset) = drag_offset_at(ui, shared, target, x) else {
        return;
    };
    update_drag_cursor(shared, offset);
    if refresh_pointer_diagram_focus(ui, shared) {
        let target = {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return;
            };
            layout
                .visual_at_content_y(pointer_y)
                .map_or(target, |(row, line)| layout.visual_for_row(row) + line)
        };
        if let Some(offset) = drag_offset_at(ui, shared, target, x) {
            update_drag_cursor(shared, offset);
            refresh_pointer_diagram_focus(ui, shared);
        }
    }
    finish_pointer_selection(ui, shared);
}
/// Extend the pointer selection from a viewport-space drag position.
///
/// The pressed row owns the gesture until `ListView` recycling removes it
/// from the instantiated range. After that its row-relative mouse offset is
/// gone, so later moves, wheel scrolls and auto-scroll ticks report the
/// pointer in editor-viewport coordinates. Resolve the visual line through
/// the first laid-out row (see [`viewport_top`]) instead of the real
/// cumulative heights of `content-y`.
pub(crate) fn handle_selection_drag_viewport(ui: &AppWindow, shared: &Shared, x: f32, y: f32) {
    let (target, pointer_y) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((first_visual, first_offset)) = viewport_top(ui, layout) else {
            return;
        };
        let Some(target) = layout.visual_at_viewport_y(first_visual, first_offset, y) else {
            return;
        };
        let pointer_y = if first_visual >= layout.visual_line_count() {
            layout.total_height + first_offset + y
        } else {
            layout
                .row_for_visual(first_visual)
                .map_or(layout.total_height, |(row, line)| {
                    layout.visual_top(row, line) + first_offset + y
                })
        };
        (target, pointer_y)
    };
    let Some(offset) = drag_offset_at(ui, shared, target, x) else {
        return;
    };
    update_drag_cursor(shared, offset);
    if refresh_pointer_diagram_focus(ui, shared) {
        let target = {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return;
            };
            if pointer_y >= layout.total_height {
                layout.visual_line_count()
            } else {
                layout
                    .visual_at_content_y(pointer_y)
                    .map_or(layout.visual_line_count(), |(row, line)| {
                        layout.visual_for_row(row) + line
                    })
            }
        };
        if let Some(offset) = drag_offset_at(ui, shared, target, x) {
            update_drag_cursor(shared, offset);
            refresh_pointer_diagram_focus(ui, shared);
        }
    }
    finish_pointer_selection(ui, shared);
}
/// Resolve the source offset under a drag target visual line.
fn drag_offset_at(ui: &AppWindow, shared: &Shared, target: usize, x: f32) -> Option<usize> {
    let x = drag_content_x(ui, shared, target, x);
    let (offset, _) = row_offset_at(shared, target, x)?;
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    cancel_ime_replacement(shared);
    Some(offset)
}
/// Unpanned content x for a drag target.
///
/// Drag events report the raw row-local x because the pressed row may differ
/// from the row under the pointer. A table pans its cells inside the row, so
/// add the target table's current horizontal offset before hit-testing.
pub(crate) fn drag_content_x(ui: &AppWindow, shared: &Shared, visual: usize, x: f32) -> f32 {
    let table_index = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return x;
        };
        let Some((row, _)) = layout.row_for_visual(visual) else {
            return x;
        };
        layout
            .row(row)
            .table
            .as_ref()
            .map(|table| table.table_index)
    };
    let Some(table_index) = table_index else {
        return x;
    };
    ui.get_table_scroll_offsets()
        .row_data(table_index)
        .map_or(x, |offset| x + offset)
}
/// Hovering a link switches the row cursor to a pointer without changing text
/// selection. The hit test uses the same visible-marker geometry as clicking.
pub(crate) fn handle_row_hover(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    let row = row.max(0) as usize;
    if metadata_toggle_at(shared, row) {
        ui.set_link_hover_row(row as i32);
        return;
    }
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        ui.set_link_hover_row(-1);
        return;
    };
    let is_link = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .is_some_and(|layout| {
            layout.link_at(offset).is_some() || layout.footnote_reference_label_at(offset).is_some()
        });
    ui.set_link_hover_row(if is_link { row as i32 } else { -1 });
}
pub(crate) fn handle_row_hover_exit(ui: &AppWindow, row: i32) {
    if ui.get_link_hover_row() == row {
        ui.set_link_hover_row(-1);
    }
}
/// Extend the selection to `offset` and remember whether the pointer actually
/// dragged to a new position.
pub(crate) fn update_drag_cursor(shared: &Shared, offset: usize) {
    let (anchor, current) = {
        let controller = shared.tabs.borrow();
        (
            controller.anchor(),
            (controller.cursor(), controller.anchor()),
        )
    };
    if current != (offset, anchor) {
        shared.wysiwyg.borrow_mut().pointer_selection_moved = true;
    }
    shared.tabs.borrow_mut().update_cursor(offset, anchor);
}
/// Finish a pointer gesture. Only a gesture that actually moved the selection
/// owes the deferred marker wrap and the final caret scroll; a task checkbox
/// or link press must leave the viewport alone. A plain click also keeps the
/// viewport under the pointer and only applies the deferred marker wrap, so
/// tall image rows cannot trigger an average-height scroll jump.
pub(crate) fn handle_row_release(ui: &AppWindow, shared: &Shared) {
    let (selection_active, moved) = {
        let mut state = shared.wysiwyg.borrow_mut();
        (
            std::mem::take(&mut state.pointer_selection_active),
            std::mem::take(&mut state.pointer_selection_moved),
        )
    };
    if selection_active {
        match CaretSyncMode::for_pointer_release(moved) {
            CaretSyncMode::Full => sync_caret(ui, shared),
            CaretSyncMode::PointerClick => sync_caret_after_pointer_click(ui, shared),
            CaretSyncMode::Pointer => {}
        }
    }
}
/// Middle-click opens the link under the pointer.
///
/// A middle click on ordinary text is intentionally ignored: this gesture only
/// adds link navigation, not middle-click paste, and it must not move the
/// caret or selection.
pub(crate) fn handle_row_middle_click(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    hide_inline_link_completion(ui, shared);
    let row = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        return;
    };
    let link_at = |offset: usize| {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| layout.link_at(offset))
            .cloned()
    };
    // A citation uses the same middle-click affordance as a link: follow it
    // without disturbing the caret or the inline source reveal.
    let footnote_at = |offset: usize| {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref()?;
        let label = layout.footnote_reference_label_at(offset)?;
        layout.footnote_definition_offset(label)
    };
    // Middle-click on a definition's content jumps back to its first citation,
    // matching the badge's left-click navigation.
    let definition_at = |offset: usize| {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref()?;
        footnote_definition_target_at(layout, offset)
    };
    // Do not commit an IME preview when the middle click misses every target.
    if link_at(offset).is_none() && footnote_at(offset).is_none() && definition_at(offset).is_none()
    {
        return;
    }
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    if let Some(target) = link_at(offset) {
        open_link(ui, shared, &target);
    } else if let Some(target) = footnote_at(offset) {
        super::super::jump_to_source_offset(ui, shared, target);
    } else if let Some(target) = definition_at(offset) {
        super::super::jump_to_source_offset(ui, shared, target);
    }
}
/// First-citation jump target for the footnote definition that owns `offset`.
pub(crate) fn footnote_definition_target_at(
    layout: &WysiwygLayout,
    offset: usize,
) -> Option<usize> {
    let row = layout.row_for_offset(offset);
    let label = footnote_definition_label(layout, row)?;
    layout.footnote_reference_offset(label)
}
/// Label of the in-place definition that owns `row`.
///
/// The first line carries the label; continuation rows carry
/// `footnote_body`. Blank separators are skipped while scanning up so a
/// multi-paragraph definition still resolves.
pub(crate) fn footnote_definition_label(layout: &WysiwygLayout, row: usize) -> Option<&str> {
    if row >= layout.rows.len() {
        return None;
    }
    let info = &layout.row(row);
    if info.footnote.is_none() && (info.text.trim().is_empty() || !info.footnote_body) {
        return None;
    }
    let mut index = row;
    loop {
        if index >= layout.rows.len() {
            return None;
        }
        let info = &layout.rows[index];
        if let Some(footnote) = info.footnote.as_ref() {
            return Some(&footnote.label);
        }
        if !info.footnote_body && !info.text.trim().is_empty() {
            return None;
        }
        index = index.checked_sub(1)?;
    }
}
/// Double-click selects one word (grapheme-safe, whitespace-delimited).
pub(crate) fn handle_row_double_click(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    let row = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    let (start, end) =
        table_word_range(shared, offset).unwrap_or_else(|| word_range_at(shared, offset));
    cancel_ime_replacement(shared);
    shared.tabs.borrow_mut().update_cursor(end, start);
    finish_pointer_selection(ui, shared);
    ui.invoke_focus_hidden();
}
/// Left press in the pane margin outside the `ListView` (side padding and a
/// centered writing column's outer gutters).
///
/// Only a press below the last visual line is a text gesture: it reuses the
/// same end-of-document path as a click in the UI-only tail rows. Pressing the
/// margin beside the text keeps its previous no-op behavior.
pub(crate) fn handle_pane_pointer(
    ui: &AppWindow,
    shared: &Shared,
    y: f32,
    shift: bool,
    control: bool,
) {
    let tail = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((first_visual, first_offset)) = viewport_top(ui, layout) else {
            return;
        };
        tail_row_for_viewport_y(layout, first_visual, first_offset, y)
    };
    let Some(tail) = tail else {
        return;
    };
    handle_row_pointer(
        ui,
        shared,
        tail.min(i32::MAX as usize) as i32,
        0.0,
        0.0,
        shift,
        control,
    );
}
/// Hit-test the editable/link/table/task affordances for a right-click.
///
/// The visual index determines whether a task toggle is valid (only the first
/// visual line owns the checkbox), while the source offset determines the
/// link and table cell.
pub(crate) fn context_target_for_layout(
    layout: &WysiwygLayout,
    offset: usize,
    visual: usize,
) -> Option<ContextMenuTarget> {
    let row_index = layout.row_for_offset(offset);
    let row = layout.rows.get(row_index)?;
    let link = layout.link_at(offset).cloned();
    let local = offset
        .saturating_sub(row.source_start())
        .min(row.text.len());
    let inline_image = row.spans.iter().find_map(|span| {
        let image = span.image.as_ref()?;
        (span.range.start <= local && local < span.range.end).then(|| image.as_ref().clone())
    });
    let (visual_row, line) = layout.row_for_visual(visual).unwrap_or((row_index, 0));
    let task = (visual_row == row_index && line == 0)
        .then(|| task_state_for_row(&row))
        .flatten();
    let table = row.table.as_ref().and_then(|info| {
        if info.kind() == markdown::TableRowKind::Delimiter {
            return None;
        }
        let (column, _) = row.table_cell_at_offset(offset)?;
        Some(TableMenuTarget {
            column,
            row_deletable: info.kind() == markdown::TableRowKind::Body,
            column_deletable: info.grid.column_count > 1,
        })
    });
    Some(ContextMenuTarget {
        offset,
        visual,
        link,
        image: row.image.as_deref().cloned().or(inline_image),
        task,
        table,
    })
}
/// Open the row context menu at a hit-tested source offset.
///
/// Right-clicking inside the current selection preserves it; right-clicking
/// elsewhere collapses the selection at the click point before the menu is
/// shown. The menu's target is captured separately from the caret so commands
/// can still act on the clicked link/table cell while a selection exists.
pub(crate) fn handle_row_context_menu(
    ui: &AppWindow,
    shared: &Shared,
    row: i32,
    x: f32,
    window_x: f32,
    window_y: f32,
) {
    if shared.tabs.borrow().is_closing() || ui.get_unsaved_visible() {
        return;
    }
    hide_inline_link_completion(ui, shared);
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
    }
    super::super::dismiss_folder_menu(ui, shared);
    let visual = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, visual, x) else {
        return;
    };
    let offset = end_preedit_preview_for_offset(ui, shared, offset);
    // A context-menu click ends any composition, matching the old copy menu.
    // Recompute the selection afterwards because cancelling a pending IME
    // replacement can restore the previous selection.
    cancel_ime_replacement(shared);
    let inside_selection = {
        let selection = shared.tabs.borrow().selection();
        !selection.is_empty() && offset >= selection.start && offset <= selection.end
    };
    if !inside_selection {
        shared.tabs.borrow_mut().update_cursor(offset, offset);
        finish_pointer_click(ui, shared);
    }
    // The right-click can move the active caret row and rewrap it. Resolve the
    // visual row after that update so the menu target keeps the clicked line.
    let visual = visual_for_source_offset(shared, offset).unwrap_or(visual);

    let context = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| context_target_for_layout(layout, offset, visual))
    };
    let Some(context) = context else {
        return;
    };
    let (has_selection, editable, read_only) = {
        let controller = shared.tabs.borrow();
        let selection = controller.selection();
        let read_only = controller.is_read_only();
        let state = shared.wysiwyg.borrow();
        let editable = !read_only
            && state
                .layout
                .as_ref()
                .is_some_and(|layout| layout.is_editable_range(&selection));
        (!selection.is_empty(), editable, read_only)
    };
    let table = context.table;
    ui.set_context_menu_has_selection(has_selection);
    ui.set_context_menu_editable(editable);
    ui.set_context_menu_on_link(context.link.is_some());
    ui.set_context_menu_on_image(context.image.is_some());
    ui.set_context_menu_in_table(table.is_some());
    ui.set_context_menu_table_delete_row(
        !read_only && table.is_some_and(|table| table.row_deletable),
    );
    ui.set_context_menu_table_delete_column(
        !read_only && table.is_some_and(|table| table.column_deletable),
    );
    ui.set_context_menu_on_task(context.task.is_some());
    ui.set_context_menu_task_checked(context.task == Some(true));
    shared.wysiwyg.borrow_mut().context = Some(context);
    ui.set_context_format_menu_visible(false);
    ui.set_context_insert_menu_visible(false);
    ui.set_context_menu_x(window_x.max(0.0));
    ui.set_context_menu_y(window_y.max(0.0));
    ui.set_context_menu_visible(true);
    ui.invoke_focus_hidden();
}
/// Map a pointer x position on a visual row to a source offset and read-only
/// flag. Clicking, dragging, double-clicking and link hover all share this
/// geometry.
pub(crate) fn row_offset_at(shared: &Shared, visual: usize, x: f32) -> Option<(usize, bool)> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    // A press in the UI-only tail below the last line means the end of the
    // document, not a hit on the last wrapped line. A document ending with a
    // table has its end byte on table chrome, so snap it into the last cell.
    if visual >= layout.visual_line_count() {
        let end = shared.tabs.borrow().document().text().len();
        return Some((layout.snap_table_caret(end), layout.is_read_only()));
    }
    let (row, line) = layout.row_for_visual(visual)?;
    let info = layout.row(row);
    if let Some(table) = info.table.as_ref() {
        if table.kind() == markdown::TableRowKind::Delimiter {
            return None;
        }
        let clicked_index = info.table_cell_index_at_x(x)?;
        let active_index = {
            let tabs = shared.tabs.borrow();
            layout.caret_position(tabs.cursor()).and_then(|position| {
                (position.row == row)
                    .then(|| {
                        info.table_cell_at_offset(info.source_start() + position.local)
                            .map(|(cell, _)| cell)
                    })
                    .flatten()
            })
        };
        let (cell_index, local) = if active_index == Some(clicked_index) {
            let (cell_index, local) = info.table_cell_at_x(x)?;
            let local = info
                .table_cell_snap_editable_local(cell_index, local)
                .unwrap_or(local);
            (cell_index, local)
        } else {
            info.table_cell_at_x_visible(clicked_index, x)?
        };
        let cell = table.grid.rows.get(table.row)?.cells.get(cell_index)?;
        return Some((cell.content.start + local, false));
    }
    let tabs = shared.tabs.borrow();
    let cursor = tabs.cursor();
    let position = layout.caret_position(cursor)?;
    let selection = tabs.selection();
    let visible =
        visible_markers_for_row(layout, info, row, position.row, position.local, &selection);
    let syntax_segments = state.rows_model.syntax_segments_for_row(layout, row);
    Some((
        layout.offset_for_line_visible_x_with_syntax(row, line, x, &visible, &syntax_segments),
        info.readonly,
    ))
}
/// Word range for a double-click in WYSIWYG mode, relative to the document.
///
/// Markdown markers are skipped so replacing a selected word cannot delete the
/// surrounding `**`, backticks, link syntax or block prefix. Source rows keep
/// the plain whitespace-delimited range through the shared core helper.
pub(crate) fn word_range_at(shared: &Shared, offset: usize) -> (usize, usize) {
    let state = shared.wysiwyg.borrow();
    state.layout.as_ref().map_or((offset, offset), |layout| {
        word_range_for_layout(layout, offset)
    })
}
pub(crate) fn word_range_for_layout(layout: &WysiwygLayout, offset: usize) -> (usize, usize) {
    let row = layout.row(layout.row_for_offset(offset));
    let local = offset
        .saturating_sub(row.source_start())
        .min(row.text.len());
    let range = wysiwyg::word_range_excluding_markers(&row, local);
    (
        row.source_start() + range.start,
        row.source_start() + range.end,
    )
}
/// Word range inside a table cell, relative to the document.
///
/// Marker spans delimit the visible runs, so a double-click inside a bold or
/// linked cell selects only that run and never the table chrome or syntax.
pub(crate) fn table_word_range(shared: &Shared, offset: usize) -> Option<(usize, usize)> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    table_word_range_for_layout(layout, offset)
}
pub(crate) fn table_word_range_for_layout(
    layout: &WysiwygLayout,
    offset: usize,
) -> Option<(usize, usize)> {
    let row = layout.row(layout.row_for_offset(offset));
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let (cell_index, _) = row.table_cell_at_offset(offset)?;
    let content = row.table_cell_content_local(cell_index)?;
    let local = offset
        .saturating_sub(row.source_start())
        .min(row.text.len());
    let range = wysiwyg::word_range_excluding_markers(&row, local);
    let start = range.start.clamp(content.start, content.end);
    let end = range.end.clamp(content.start, content.end);
    Some((row.source_start() + start, row.source_start() + end))
}
pub(crate) fn close_context_menu(ui: &AppWindow) {
    ui.set_context_menu_visible(false);
    ui.set_context_menu_on_image(false);
    ui.set_context_format_menu_visible(false);
    ui.set_context_insert_menu_visible(false);
}
pub(crate) fn current_context_target(shared: &Shared) -> Option<ContextMenuTarget> {
    shared.wysiwyg.borrow().context.clone()
}
