//! Table editing commands, cell geometry and table selection.

use super::*;
pub(crate) fn refresh_table_delete_actions(ui: &AppWindow, shared: &Shared) {
    let (row_enabled, column_enabled) = {
        let controller = shared.tabs.borrow();
        if controller.view_mode() != ViewMode::Wysiwyg || controller.is_read_only() {
            (false, false)
        } else {
            let cursor = controller.cursor();
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().map_or((false, false), |layout| {
                table_delete_actions_at(layout, cursor)
            })
        }
    };
    ui.set_table_delete_row_enabled(row_enabled);
    ui.set_table_delete_column_enabled(column_enabled);
}
/// Whether the caret row/column offers the table delete menu commands.
pub(crate) fn table_delete_actions_at(layout: &WysiwygLayout, cursor: usize) -> (bool, bool) {
    if layout.rows.is_empty() {
        return (false, false);
    }
    let row = layout.row(layout.row_for_offset(cursor));
    let Some(info) = row.table.as_ref() else {
        return (false, false);
    };
    let in_cell = row.table_cell_at_offset(cursor).is_some();
    (
        in_cell && info.kind() == markdown::TableRowKind::Body,
        in_cell && info.kind() != markdown::TableRowKind::Delimiter && info.grid.column_count > 1,
    )
}
pub(crate) fn table_line_start_at_visual(shared: &Shared, visual: usize) -> Option<usize> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    let (row, _) = layout.row_for_visual(visual)?;
    let row = layout.rows.get(row)?;
    row.table.as_ref()?;
    Some(row.source_start())
}
/// Quick "add row" from a rendered table row.
pub(crate) fn add_table_row(ui: &AppWindow, shared: &Shared, visual: i32) {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return;
    }
    let Some(line_start) = table_line_start_at_visual(shared, visual.max(0) as usize) else {
        return;
    };
    let source = shared.tabs.borrow().document().text().to_owned();
    let edit = table_grid_for_line(&source, line_start).and_then(|grid| {
        let row = grid.row_for_line_start(line_start)?;
        markdown::insert_row(&source, &grid, row)
    });
    if let Some(edit) = edit {
        apply_table_edit(ui, shared, edit);
    }
}
/// Quick "add column" from a rendered table header. The column is appended at
/// the right edge of the table.
pub(crate) fn add_table_column(ui: &AppWindow, shared: &Shared, visual: i32) {
    add_table_column_at(ui, shared, visual, usize::MAX);
}
/// Insert an empty column after `column` from a rendered table row.
pub(crate) fn add_table_column_at(ui: &AppWindow, shared: &Shared, visual: i32, column: usize) {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return;
    }
    let Some(line_start) = table_line_start_at_visual(shared, visual.max(0) as usize) else {
        return;
    };
    let source = shared.tabs.borrow().document().text().to_owned();
    let edit = table_grid_for_line(&source, line_start)
        .and_then(|grid| markdown::insert_column(&source, &grid, column));
    if let Some(edit) = edit {
        apply_table_edit(ui, shared, edit);
    }
}
/// Delete the table row containing the caret (`Ctrl+Shift+Backspace`).
pub(crate) fn delete_table_row_at_cursor(ui: &AppWindow, shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    delete_table_row_at_offset(ui, shared, cursor)
}
pub(crate) fn delete_table_row_at_offset(ui: &AppWindow, shared: &Shared, offset: usize) -> bool {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return false;
    }
    let line_start = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if layout.rows.is_empty() {
            return false;
        }
        let row = layout.row(layout.row_for_offset(offset));
        if row.table.is_none() {
            return false;
        }
        row.source_start()
    };
    delete_table_row_at_line(ui, shared, line_start)
}
pub(crate) fn delete_table_row_at_line(ui: &AppWindow, shared: &Shared, line_start: usize) -> bool {
    let source = shared.tabs.borrow().document().text().to_owned();
    let Some(grid) = table_grid_for_line(&source, line_start) else {
        return false;
    };
    let Some(row) = grid.row_for_line_start(line_start) else {
        return false;
    };
    match markdown::remove_row(&source, &grid, row) {
        Some(edit) => {
            apply_table_edit(ui, shared, edit);
            true
        }
        None => {
            table_error(
                ui,
                shared,
                i18n::tr(
                    "Table header/separator rows cannot be deleted; delete body rows or switch to Source.",
                ),
            );
            true
        }
    }
}
/// Delete the table column containing the caret (`Ctrl+Shift+Delete`).
pub(crate) fn delete_table_column_at_cursor(ui: &AppWindow, shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    delete_table_column_at_offset(ui, shared, cursor)
}
pub(crate) fn delete_table_column_at_offset(
    ui: &AppWindow,
    shared: &Shared,
    offset: usize,
) -> bool {
    if shared.tabs.borrow().is_closing() || shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
        return false;
    }
    let (line_start, column) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if layout.rows.is_empty() {
            return false;
        }
        let row = layout.row(layout.row_for_offset(offset));
        let Some(info) = row.table.as_ref() else {
            return false;
        };
        if info.kind() == markdown::TableRowKind::Delimiter {
            return false;
        }
        let Some((column, _)) = row.table_cell_at_offset(offset) else {
            return false;
        };
        (row.source_start(), column)
    };
    delete_table_column_at_line(ui, shared, line_start, column)
}
pub(crate) fn insert_table_row_from_menu(ui: &AppWindow, shared: &Shared) {
    let visual = current_context_target(shared).map(|target| target.visual);
    close_context_menu(ui);
    if let Some(visual) = visual {
        add_table_row(ui, shared, visual.min(i32::MAX as usize) as i32);
    }
}
pub(crate) fn insert_table_column_from_menu(ui: &AppWindow, shared: &Shared) {
    let target = current_context_target(shared)
        .and_then(|target| target.table.map(|table| (target.visual, table.column)));
    close_context_menu(ui);
    if let Some((visual, column)) = target {
        add_table_column_at(ui, shared, visual.min(i32::MAX as usize) as i32, column);
    }
}
pub(crate) fn delete_table_row_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    if let Some(offset) = offset {
        delete_table_row_at_offset(ui, shared, offset);
    }
}
pub(crate) fn insert_table_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared)
        .map(|target| target.offset)
        .unwrap_or_else(|| shared.tabs.borrow().cursor());
    close_context_menu(ui);
    let source = shared.tabs.borrow().document().text().to_owned();
    let Some(edit) = markdown::insert_table(&source, offset, 2, 1) else {
        return;
    };
    apply_table_edit(ui, shared, edit);
    ui.invoke_focus_hidden();
}
pub(crate) fn delete_table_column_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    if let Some(offset) = offset {
        delete_table_column_at_offset(ui, shared, offset);
    }
}
pub(crate) fn delete_table_column_at_line(
    ui: &AppWindow,
    shared: &Shared,
    line_start: usize,
    column: usize,
) -> bool {
    let source = shared.tabs.borrow().document().text().to_owned();
    let Some(grid) = table_grid_for_line(&source, line_start) else {
        return false;
    };
    if column >= grid.column_count {
        return false;
    }
    match markdown::remove_column(&source, &grid, column) {
        Some(edit) => {
            apply_table_edit(ui, shared, edit);
            true
        }
        None => {
            table_error(
                ui,
                shared,
                i18n::tr(
                    "A table must keep at least one column; switch to Source to delete the whole table.",
                ),
            );
            true
        }
    }
}
pub(crate) fn table_error(ui: &AppWindow, shared: &Shared, message: &str) {
    shared.tabs.borrow_mut().set_error(message.to_owned());
    super::super::refresh_ui_status(ui, shared);
    ui.invoke_focus_editor();
}
/// How Delete should interpret a rectangular table-cell selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TableSelectionDelete {
    /// Partial rectangle: clear the selected cell contents.
    Clear,
    /// Full-width row selection: remove those rows structurally. A selected
    /// header row promotes the next body row; all rows remove the table.
    Rows(Range<usize>),
    /// Full-column selection: remove those columns structurally.
    Columns(Range<usize>),
    /// The whole table is selected: remove the table block.
    Table,
}
pub(crate) fn table_selection_delete_mode(
    grid: &markdown::TableGrid,
    selection: &markdown::TableCellSelection,
) -> TableSelectionDelete {
    let all_columns = selection.columns.start == 0 && selection.columns.end == grid.column_count;
    let all_rows = selection.rows.start == 0 && selection.rows.end == grid.rows.len();
    if all_columns && all_rows {
        return TableSelectionDelete::Table;
    }
    if all_columns {
        return TableSelectionDelete::Rows(selection.rows.clone());
    }
    if all_rows && selection.columns.len() < grid.column_count {
        return TableSelectionDelete::Columns(selection.columns.clone());
    }
    TableSelectionDelete::Clear
}
/// Delete a rectangular table-cell selection.
///
/// Full body rows or full columns remove the corresponding table structure;
/// every other rectangle only clears the selected cell contents. Returns true
/// when the selection was recognized as a table rectangle (even if every
/// selected cell was empty).
pub(crate) fn delete_table_cell_selection(
    ui: &AppWindow,
    shared: &Shared,
    selection: &Range<usize>,
) -> bool {
    if selection.is_empty() {
        return false;
    }
    let (source, line_start) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text().to_owned();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if layout.rows.is_empty() {
            return false;
        }
        let row = layout.row(layout.row_for_offset(selection.start));
        if row.table.is_none() {
            return false;
        }
        (source, row.source_start())
    };
    let Some(grid) = table_grid_for_line(&source, line_start) else {
        return false;
    };
    let Some(cell_selection) = grid.cell_selection(selection) else {
        return false;
    };
    let edit = match table_selection_delete_mode(&grid, &cell_selection) {
        TableSelectionDelete::Rows(rows) => markdown::remove_full_rows(&source, &grid, rows)
            .or_else(|| markdown::clear_cells(&source, &grid, &cell_selection)),
        TableSelectionDelete::Columns(columns) => markdown::remove_columns(&source, &grid, columns)
            .or_else(|| markdown::clear_cells(&source, &grid, &cell_selection)),
        TableSelectionDelete::Table => markdown::remove_table(&source, &grid)
            .or_else(|| markdown::clear_cells(&source, &grid, &cell_selection)),
        TableSelectionDelete::Clear => markdown::clear_cells(&source, &grid, &cell_selection),
    };
    if let Some(edit) = edit {
        apply_table_edit(ui, shared, edit);
    } else {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
    }
    true
}
/// Source range of the table cell content at `offset`, excluding pipes and
/// padding. Delimiter rows and non-table offsets return `None`.
pub(crate) fn table_cell_range_at(layout: &WysiwygLayout, offset: usize) -> Option<Range<usize>> {
    let position = layout.caret_position(offset)?;
    let row = layout.rows.get(position.row)?;
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let (cell_index, _) = row.table_cell_at_offset(offset)?;
    let content = row.table_cell_content_local(cell_index)?;
    Some(row.source_start() + content.start..row.source_start() + content.end)
}
/// Source range covering every non-delimiter cell of the table at `offset`.
pub(crate) fn table_range_at(layout: &WysiwygLayout, offset: usize) -> Option<Range<usize>> {
    let position = layout.caret_position(offset)?;
    let row = layout.rows.get(position.row)?;
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    row.table_cell_at_offset(offset)?;
    let first = info
        .grid
        .rows
        .iter()
        .find(|row| row.kind != markdown::TableRowKind::Delimiter)
        .and_then(|row| row.cells.first())?;
    let last = info
        .grid
        .rows
        .iter()
        .rev()
        .find(|row| row.kind != markdown::TableRowKind::Delimiter)
        .and_then(|row| row.cells.last())?;
    (first.content.start < last.content.end).then_some(first.content.start..last.content.end)
}
/// Next range for select-all in WYSIWYG.
///
/// Inside a table the ladder is the current cell content, then the whole
/// table, then the whole document. Candidates already covered by the current
/// selection are skipped so repeated presses keep growing the selection.
pub(crate) fn select_all_range_at(
    layout: &WysiwygLayout,
    offset: usize,
    selection: &Range<usize>,
    document_len: usize,
) -> Range<usize> {
    for candidate in [
        table_cell_range_at(layout, offset),
        table_range_at(layout, offset),
    ]
    .into_iter()
    .flatten()
    {
        if candidate.is_empty() {
            continue;
        }
        let selected = selection.start <= candidate.start && selection.end >= candidate.end;
        if !selected {
            return candidate;
        }
    }
    0..document_len
}
/// Apply the select-all ladder from `offset`, or select the whole document
/// when there is no WYSIWYG layout or context target.
pub(crate) fn apply_select_all(ui: &AppWindow, shared: &Shared, offset: Option<usize>) {
    let (selection, document_len) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.document().text().len())
    };
    let range = {
        let state = shared.wysiwyg.borrow();
        offset
            .and_then(|offset| {
                state
                    .layout
                    .as_ref()
                    .map(|layout| select_all_range_at(layout, offset, &selection, document_len))
            })
            .unwrap_or(0..document_len)
    };
    if selection != range {
        shared
            .tabs
            .borrow_mut()
            .update_cursor(range.end, range.start);
        finish_selection(ui, shared);
    }
}
/// Apply the Ctrl+A ladder: current cell, whole table, whole document.
pub(crate) fn select_all_at_cursor(ui: &AppWindow, shared: &Shared) {
    let cursor = shared.tabs.borrow().cursor();
    apply_select_all(ui, shared, Some(cursor));
}
/// Context-menu "select all" follows the same cell -> table -> document ladder,
/// starting from the clicked cell when the menu was opened on a table.
pub(crate) fn select_all_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    apply_select_all(ui, shared, offset);
    ui.invoke_focus_hidden();
}
/// Context-menu "select table" never falls back to the whole document.
pub(crate) fn select_table_from_menu(ui: &AppWindow, shared: &Shared) {
    let offset = current_context_target(shared).map(|target| target.offset);
    close_context_menu(ui);
    let range = offset.and_then(|offset| {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| table_range_at(layout, offset))
    });
    if let Some(range) = range
        && shared.tabs.borrow().selection() != range
    {
        shared
            .tabs
            .borrow_mut()
            .update_cursor(range.end, range.start);
        finish_selection(ui, shared);
    }
    ui.invoke_focus_hidden();
}
/// Rebuild the current table grid from the live source before a quick edit.
///
/// The incremental typing fast path shifts row offsets without rewriting the
/// table grid's absolute cell ranges. Re-parsing on the (rare) table button
/// click keeps row/column insertion byte-exact after edits elsewhere.
pub(crate) fn table_grid_for_line(source: &str, line_start: usize) -> Option<markdown::TableGrid> {
    fn walk(
        blocks: &[markdown::Block],
        source: &str,
        line_start: usize,
    ) -> Option<markdown::TableGrid> {
        for block in blocks {
            match block {
                markdown::Block::Table { .. } => {
                    if let Some(grid) = markdown::TableGrid::from_block(source, block)
                        && grid.row_for_line_start(line_start).is_some()
                    {
                        return Some(grid);
                    }
                }
                markdown::Block::BlockQuote { blocks, .. } => {
                    if let Some(grid) = walk(blocks, source, line_start) {
                        return Some(grid);
                    }
                }
                markdown::Block::List { items, .. } => {
                    for item in items {
                        if let Some(grid) = walk(&item.blocks, source, line_start) {
                            return Some(grid);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    let doc = markdown::parse(source);
    walk(&doc.blocks, source, line_start)
}
pub(crate) fn apply_table_edit(ui: &AppWindow, shared: &Shared, edit: markdown::TableEdit) {
    apply_structural_edit(
        ui,
        shared,
        edit.range,
        &edit.replacement,
        edit.cursor,
        edit.anchor,
    );
}
/// Apply a structural edit that may rewrite read-only table chrome.
///
/// The editable-range guard used by typing only accepts bytes inside a cell
/// or an ordinary row. Table structure commands (row/column insertion, entire
/// table rewrites) and the newline that exits a table ending the document
/// deliberately touch table bytes, so they bypass that guard.
pub(crate) fn apply_structural_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
    cursor: usize,
    anchor: usize,
) {
    end_preedit_preview(ui, shared);
    if shared.tabs.borrow().is_read_only() {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
        return;
    }
    let (old_selection_rows, old_caret_row) = local_edit_visual_context(shared);
    let applied =
        shared
            .tabs
            .borrow_mut()
            .replace_source_range_applied(range, replacement, cursor, anchor);
    if let Some(applied) = applied {
        super::super::dismiss_all_errors(shared);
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
        refresh_inline_link_completion(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
    }
}
/// Inputs for measuring the caret against the painted table-cell text.
///
/// The bridge normally measures the caret prefix with Slint's hidden text
/// layout. Table cells need the same treatment because their painted spans add
/// per-run advances, marker shifts and bold glyphs that the character grid
/// cannot reproduce. The full-cell spans additionally let Slint derive the
/// center/right alignment offset from the same layout the cell paints.
pub(crate) struct TableCellCaretMeasure {
    /// Raw active-cell spans before the caret (Markdown markers visible).
    pub(crate) prefix_spans: Vec<RichSpan>,
    /// Raw spans of the whole cell, used to measure its alignment offset.
    pub(crate) cell_spans: Vec<RichSpan>,
    /// Row-local x of the cell text start (cell padding included; Slint adds
    /// the measured alignment offset).
    pub(crate) prefix_start: f32,
    pub(crate) cell_width: f32,
    /// 0 = left, 1 = center, 2 = right.
    pub(crate) alignment: i32,
}
/// Hidden-input text and cell geometry for a caret in a table cell.
pub(crate) struct TableCellInput {
    pub(crate) cell: usize,
    /// Document offset where the hidden text starts (trimmed content start).
    pub(crate) start: usize,
    /// Row-local byte range of the hidden text.
    pub(crate) range: Range<usize>,
    /// Caret offset relative to `range.start`.
    pub(crate) cursor: usize,
}
/// Hidden input line for the table cell at a document caret offset.
///
/// The hidden text is the trimmed cell content plus any spaces the user just
/// typed at the end of the cell. Existing padding stays out of it, so typing
/// after a trailing space turns that space into normal content instead of
/// adding the table's original padding spaces to the cell text.
pub(crate) fn table_cell_input(row: wysiwyg::RowView<'_>, cursor: usize) -> Option<TableCellInput> {
    let (cell, _) = row.table_cell_at_offset_for_caret(cursor)?;
    let range = row.table_cell_input_local(cell, cursor)?;
    let start = row.source_start() + range.start;
    let cursor = cursor.saturating_sub(start).min(range.len());
    Some(TableCellInput {
        cell,
        start,
        range,
        cursor,
    })
}
/// Build the measured caret prefix for one active table cell.
///
/// Mirrors the paint path in [`table_cells_for_row`]: the caret row reveals
/// every raw marker, and a caret in the trailing padding keeps the spaces just
/// typed instead of snapping back to the trimmed content. The returned spans
/// and start use the same font, weight and padding as the cell's `Text`
/// elements, so Slint measures the same glyph run the row paints.
pub(crate) fn table_cell_caret_measure(
    row: wysiwyg::RowView<'_>,
    cursor: usize,
) -> Option<TableCellCaretMeasure> {
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let input = table_cell_input(row, cursor)?;
    let cell = info.grid.rows.get(info.row)?.cells.get(input.cell)?;
    let content = row.table_cell_content_local(input.cell)?;
    let content_len = content.end.saturating_sub(content.start);
    if content_len > MEASURE_PREFIX_MAX_BYTES {
        // Measuring a full cell that large on every key would re-lay out a
        // whole long table line; keep the row geometry fallback.
        return None;
    }
    let raw_cursor = cursor.saturating_sub(cell.content.start).min(content_len);
    let snapped_cursor = row
        .table_cell_snap_editable_local(input.cell, raw_cursor)
        .unwrap_or(raw_cursor);
    let caret_local = if cursor > cell.content.end {
        input.cursor
    } else {
        snapped_cursor
    };
    let marker_ranges = all_marker_ranges(&row);
    let prefix_end = content
        .start
        .saturating_add(caret_local)
        .min(row.text.len());
    Some(TableCellCaretMeasure {
        prefix_spans: ui_spans_for_range(&row, content.start..prefix_end, &marker_ranges),
        cell_spans: ui_spans_for_range(&row, content, &marker_ranges),
        prefix_start: row.table_cell_x(input.cell)? + wysiwyg::TABLE_CELL_PADDING_X,
        cell_width: info.widths.get(input.cell).copied().unwrap_or(0.0),
        alignment: table_alignment_index(cell.alignment),
    })
}
/// Padded editable range of the table cell at a source offset.
pub(crate) fn table_cell_context(layout: &WysiwygLayout, offset: usize) -> Option<Range<usize>> {
    let row = layout.rows.get(layout.row_for_offset(offset))?;
    let info = row.table.as_ref()?;
    if info.kind() == markdown::TableRowKind::Delimiter {
        return None;
    }
    let (cell_index, _) = row.table_cell_at_offset_for_caret(offset)?;
    let cell = info.grid.rows.get(info.row)?.cells.get(cell_index)?;
    Some(cell.range.clone())
}
/// Grapheme removed by Backspace/Delete with a collapsed caret in a table.
///
/// The range must stay inside the caret's padded cell. At a cell edge the
/// cell-aware motion jumps to the adjacent cell, so deleting that range would
/// include the pipe and padding between cells: table chrome that the read-only
/// guard rejects. A blank cell (or the start/end of a non-empty cell) instead
/// has nothing to delete; the key press becomes a no-op rather than opening
/// the "read-only placeholder" error. Structural edits stay on the menu,
/// shortcuts and rectangular selections.
pub(crate) fn table_delete_range(
    layout: &WysiwygLayout,
    source: &str,
    cursor: usize,
    forward: bool,
) -> Option<Range<usize>> {
    let cell = table_cell_context(layout, cursor)?;
    let motion = if forward {
        CaretMotion::Right
    } else {
        CaretMotion::Left
    };
    let target = layout.move_caret(source, cursor, motion);
    if forward {
        (cursor < target && target <= cell.end).then_some(cursor..target)
    } else {
        (cell.start <= target && target < cursor).then_some(target..cursor)
    }
}
/// How Backspace at the start of the line directly below a table behaves.
///
/// The default previous-line join would delete the newline that terminates the
/// table's last row, which is read-only table chrome. Backspace on an ordinary
/// line that merely sits below a table must not raise the read-only placeholder
/// error.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TableBoundaryBackspace {
    /// The caret is not at the lower boundary of a table.
    Normal,
    /// Remove the empty separator line's own newline instead of joining into
    /// the table. Forward Delete on the same line removes the same byte.
    Remove(Range<usize>),
    /// Joining would rewrite table chrome; stay a silent no-op like Backspace
    /// at a cell edge.
    Ignore,
}
pub(crate) fn table_boundary_backspace(
    layout: &WysiwygLayout,
    source: &str,
    cursor: usize,
) -> TableBoundaryBackspace {
    let index = layout.row_for_offset(cursor);
    let row = layout.row(index);
    if row.table.is_some() || cursor != row.source_start() {
        return TableBoundaryBackspace::Normal;
    }
    let Some(previous) = index
        .checked_sub(1)
        .and_then(|index| layout.rows.get(index))
    else {
        return TableBoundaryBackspace::Normal;
    };
    let Some(info) = previous.table.as_ref() else {
        return TableBoundaryBackspace::Normal;
    };
    if info.row + 1 != info.grid.rows.len() {
        return TableBoundaryBackspace::Normal;
    }
    // A truly empty separator row owns the newline at its start, so deleting
    // that byte removes the blank line without touching the table. A virtual
    // empty line after the table's final newline has no newline of its own.
    if row.text.is_empty() && source.as_bytes().get(cursor) == Some(&b'\n') {
        TableBoundaryBackspace::Remove(cursor..cursor + 1)
    } else {
        TableBoundaryBackspace::Ignore
    }
}
/// Whether the caret is on any physical table row (including the delimiter).
pub(crate) fn cursor_in_table_row(shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    let state = shared.wysiwyg.borrow();
    state.layout.as_ref().is_some_and(|layout| {
        layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some())
    })
}
/// Whether the caret is inside an editable table cell.
pub(crate) fn cursor_in_table_cell(shared: &Shared) -> bool {
    let cursor = shared.tabs.borrow().cursor();
    let state = shared.wysiwyg.borrow();
    state
        .layout
        .as_ref()
        .is_some_and(|layout| table_cell_context(layout, cursor).is_some())
}
/// Whether the current selection/caret touches a table row.
pub(crate) fn selection_in_table(shared: &Shared) -> bool {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    if selection.is_empty() {
        return layout
            .rows
            .get(layout.row_for_offset(cursor))
            .is_some_and(|row| row.table.is_some());
    }
    let first = layout.row_for_offset(selection.start);
    let last = layout.row_for_offset(selection.end.saturating_sub(1));
    layout
        .rows
        .iter_range(first..last + 1)
        .any(|row| row.table.is_some())
}
pub(crate) fn move_table_cell(ui: &AppWindow, shared: &Shared, forward: bool) -> bool {
    if !cursor_in_table_row(shared) {
        return false;
    }
    let cursor = shared.tabs.borrow().cursor();
    let next = {
        let state = shared.wysiwyg.borrow();
        state.layout.as_ref().and_then(|layout| {
            layout
                .row(layout.row_for_offset(cursor))
                .table_next_cell(cursor, forward)
        })
    };
    if let Some(next) = next {
        shared.tabs.borrow_mut().update_cursor(next, next);
        finish_selection(ui, shared);
    } else {
        super::super::set_status_hint(
            ui,
            shared,
            if forward {
                i18n::tr("Already at the last table cell")
            } else {
                i18n::tr("Already at the first table cell")
            },
        );
    }
    true
}
pub(crate) fn table_enter(ui: &AppWindow, shared: &Shared) -> bool {
    if !cursor_in_table_row(shared) {
        return false;
    }
    if cursor_in_table_cell(shared) {
        let exit = {
            let controller = shared.tabs.borrow();
            let cursor = controller.cursor();
            let source = controller.document().text();
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.table_exit_edit(source, cursor))
        };
        if let Some(edit) = exit {
            // The insertion point sits on the table block's read-only
            // boundary, so apply the newline through the structural table
            // path instead of the editable-range guard used by ordinary
            // Enter.
            apply_structural_edit(
                ui,
                shared,
                edit.range,
                &edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            );
        } else {
            move_or_select(ui, shared, CaretMotion::Down, false);
        }
    }
    true
}
