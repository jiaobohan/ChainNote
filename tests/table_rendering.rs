//! Table rendering and quick row/column insertion tests.

mod ui_source;

use chainnote::app::editor_controller::EditorController;
use chainnote::core::markdown::{
    self, Block, TableGrid, TableRowKind, insert_column, insert_row, insert_table,
};
use chainnote::core::wysiwyg::{FontMetrics, InlineStyle, RowKind, WysiwygLayout, enter_edit};

fn find_table(blocks: &[Block]) -> Option<&Block> {
    for block in blocks {
        match block {
            Block::Table { .. } => return Some(block),
            Block::BlockQuote { blocks, .. } => {
                if let Some(table) = find_table(blocks) {
                    return Some(table);
                }
            }
            Block::List { items, .. } => {
                for item in items {
                    if let Some(table) = find_table(&item.blocks) {
                        return Some(table);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_grid(source: &str) -> TableGrid {
    let doc = markdown::parse(source);
    let table = find_table(&doc.blocks).expect("table block");
    TableGrid::from_block(source, table).expect("table grid")
}

fn apply_edit(source: &str, edit: &chainnote::core::markdown::TableEdit) -> String {
    let mut text = source.to_owned();
    text.replace_range(edit.range.clone(), &edit.replacement);
    text
}

fn controller_with(text: &str) -> EditorController {
    let mut controller = EditorController::new();
    let end = text.len();
    assert!(controller.on_full_text_edited_with_cursor(text.to_owned(), end, end));
    controller
}

#[test]
fn inserting_a_table_from_the_menu_is_one_undoable_edit() {
    let source = "before

after
";
    let at = source
        .find(
            "

",
        )
        .unwrap()
        + 1;
    let edit = insert_table(source, at, 2, 1).expect("insert table");
    let mut controller = controller_with(source);
    controller.update_cursor(at, at);
    assert!(controller.replace_source_range(
        edit.range,
        &edit.replacement,
        edit.cursor,
        edit.anchor,
    ));
    let edited = "before

|  |  |
| --- | --- |
|  |  |

after
";
    assert_eq!(controller.document().text(), edited);
    let grid = parse_grid(edited);
    assert_eq!(grid.rows.len(), 3);
    assert_eq!(controller.cursor(), grid.rows[0].cells[0].content.start);
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn enter_on_the_last_table_row_adds_one_undoable_line_below_the_table() {
    // A table that ends the document without a trailing newline has no row
    // below its last body row, so Enter used to be swallowed. The last row's
    // newline is table chrome: the editable-range guard rejects it, and the
    // bridge applies the edit through the structural table path instead.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |";
    let mut controller = controller_with(source);
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    let two = source.rfind('2').unwrap();
    controller.update_cursor(two, two);

    assert!(!layout.is_editable_range(&(source.len()..source.len())));
    let edit = layout
        .table_exit_edit(source, two)
        .expect("table exit edit");
    let applied = controller.replace_source_range_applied(
        edit.range,
        &edit.replacement,
        edit.cursor_after,
        edit.anchor_after,
    );
    assert!(applied.is_some());
    assert_eq!(
        controller.document().text(),
        "| a | b |\n| - | - |\n| 1 | 2 |\n"
    );
    assert_eq!(controller.cursor(), source.len() + 1);

    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    // The bridge routes Enter in a table cell through the shared helper and
    // the structural edit path.
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    assert!(bridge.contains("layout.table_exit_edit(source, cursor)"));
    assert!(bridge.contains("fn apply_structural_edit("));
}

#[test]
fn enter_after_a_header_creates_a_table_as_one_undoable_edit() {
    let source = "| a | b |";
    let mut controller = controller_with(source);
    let edit = enter_edit(source, source.len()).expect("table header edit");
    controller.update_cursor(edit.range.start, edit.range.start);
    assert!(controller.replace_source_range(
        edit.range,
        &edit.replacement,
        edit.cursor_after,
        edit.anchor_after,
    ));

    let edited = "| a | b |\n| --- | --- |\n|  |  |";
    assert_eq!(controller.document().text(), edited);
    let layout = WysiwygLayout::build(edited, &markdown::parse(edited));
    assert_eq!(layout.rows[0].table.as_ref().unwrap().cells().len(), 2);
    assert!(layout.rows[2].table.is_some());
    assert_eq!(controller.cursor(), edit.cursor_after);

    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn layout_attaches_grid_geometry_to_table_rows() {
    let source = "| Left | Center | Right |\n| :--- | :---: | ---: |\n| a | **b** | `c\\|d` |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let table_rows: Vec<_> = layout
        .rows
        .iter()
        .filter(|row| row.table.is_some())
        .collect();
    assert_eq!(table_rows.len(), 3);
    assert!(table_rows.iter().all(|row| row.readonly));
    assert_eq!(layout.rows[3].kind, RowKind::Blank);

    let header = layout.rows[0].table.as_ref().expect("header grid");
    assert_eq!(header.kind(), TableRowKind::Header);
    assert_eq!(header.cells().len(), 3);
    assert_eq!(header.cells()[0].text, "Left");
    assert_eq!(header.widths.len(), 3);
    assert!(header.total_width > 0.0);
    assert_eq!(header.table_index, 0);
    assert!(!header.is_scrollbar_row());
    assert_eq!(layout.table_count(), 1);

    let delimiter = layout.rows[1].table.as_ref().expect("delimiter grid");
    assert_eq!(delimiter.kind(), TableRowKind::Delimiter);
    assert_eq!(layout.rows[1].line_height, 1.0);
    assert_eq!(delimiter.table_index, 0);
    assert!(!delimiter.is_scrollbar_row());

    let body = layout.rows[2].table.as_ref().expect("body grid");
    assert_eq!(body.kind(), TableRowKind::Body);
    assert_eq!(body.cells()[1].text, "b");
    assert!(body.cells()[1].runs[0].bold);
    assert_eq!(body.cells()[2].text, "c|d");
    assert_eq!(body.table_index, 0);
    assert!(body.is_scrollbar_row());

    assert!(!layout.is_editable_range(&(0..1)));
    let cell = source.find("Left").unwrap();
    assert!(layout.is_editable_range(&(cell..cell + "Left".len())));
    assert_eq!(layout.table_scroll_limit(&layout.rows[0]), 0.0);
}

#[test]
fn each_table_gets_its_own_index_and_scrollbar_row() {
    let source =
        "| a | b |\n| --- | --- |\n| c | d |\n\ntext\n\n| e | f |\n| --- | --- |\n| g | h |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.table_count(), 2);
    let tables: Vec<_> = layout
        .rows
        .iter()
        .filter_map(|row| row.table.clone())
        .map(|info| (info.table_index, info.is_scrollbar_row()))
        .collect();
    assert_eq!(
        tables,
        vec![
            (0, false),
            (0, false),
            (0, true),
            (1, false),
            (1, false),
            (1, true),
        ]
    );
}

#[test]
fn header_only_table_puts_the_scrollbar_on_its_header_row() {
    let source = "| a | b |\n| --- | --- |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let header = layout.rows[0].table.as_ref().expect("header grid");
    let delimiter = layout.rows[1].table.as_ref().expect("delimiter grid");
    assert_eq!(header.kind(), TableRowKind::Header);
    assert!(header.is_scrollbar_row());
    assert!(!delimiter.is_scrollbar_row());
}

#[test]
fn prose_directly_under_a_table_renders_as_a_paragraph() {
    let source = "| a | b |\n|---|---|\n| A | B |\n**test**：内容。\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let table_rows = layout.rows.iter().filter(|row| row.table.is_some()).count();
    assert_eq!(table_rows, 3, "only the header, delimiter and body rows");
    let prose = &layout.rows[3];
    assert_eq!(prose.kind, RowKind::Paragraph);
    assert!(prose.table.is_none());
    assert_eq!(prose.text, "**test**：内容。");
    assert!(
        prose.spans.iter().any(|span| span.bold),
        "the paragraph keeps its inline styling: {:?}",
        prose.spans
    );
}

#[test]
fn prose_under_a_nested_table_stays_in_its_quote_or_list() {
    let source = "> | a | b |\n> |---|---|\n> | A | B |\n> **test** 内容。\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let prose = &layout.rows[3];
    assert_eq!(prose.kind, RowKind::BlockQuote);
    assert!(prose.table.is_none());
    assert_eq!(prose.quote_depth, 1);

    let source = "- | a | b |\n  |---|---|\n  | A | B |\n  **test** 内容。\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let prose = &layout.rows[3];
    assert_eq!(prose.kind, RowKind::Paragraph);
    assert!(prose.table.is_none());
    assert_eq!(prose.list_depth, 1);
}

#[test]
fn wide_table_uses_a_per_table_scroll_slice_when_word_wrap_is_on() {
    let source =
        "| first column | second column | third column |\n| --- | --- | --- |\n| a | b | c |\n";
    let layout = WysiwygLayout::build_with_font_wrap(
        source,
        &markdown::parse(source),
        1.0,
        FontMetrics::default(),
        Some(120.0),
    );
    let header = layout.rows[0].table.as_ref().expect("table grid");
    assert!(header.total_width > layout.table_visible_width(&layout.rows[0]));
    assert!(layout.table_scroll_limit(&layout.rows[0]) > 0.0);
    assert!(
        (layout.ui_content_width() - 120.0).abs() < 0.01,
        "wrapped tables must not expand the document-wide content width"
    );
    assert_eq!(
        layout.rows[0].line_count(),
        1,
        "table cells do not soft-wrap"
    );
}

#[test]
fn fitting_table_has_no_per_table_scroll_when_word_wrap_is_on() {
    let source = "| a | b |\n| --- | --- |\n| c | d |\n";
    let layout = WysiwygLayout::build_with_font_wrap(
        source,
        &markdown::parse(source),
        1.0,
        FontMetrics::default(),
        Some(2000.0),
    );
    assert_eq!(layout.table_scroll_limit(&layout.rows[0]), 0.0);
}

#[test]
fn quick_add_row_and_column_are_single_undoable_controller_edits() {
    let source = "| Left | Center |\n| :--- | :---: |\n| a | b |\n";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);

    let row_edit = insert_row(source, &grid, 2).expect("row edit");
    assert!(controller.replace_source_range(
        row_edit.range,
        &row_edit.replacement,
        row_edit.cursor,
        row_edit.anchor
    ));
    let after_row = controller.document().text().to_owned();
    assert_eq!(
        after_row,
        "| Left | Center |\n| :--- | :---: |\n| a | b |\n|  |  |\n"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    let grid = parse_grid(source);
    let column_edit = insert_column(source, &grid, 1).expect("column edit");
    assert!(controller.replace_source_range(
        column_edit.range,
        &column_edit.replacement,
        column_edit.cursor,
        column_edit.anchor
    ));
    let after_column = controller.document().text().to_owned();
    assert_eq!(
        after_column,
        "| Left | Center |  |\n| :--- | :---: | --- |\n| a | b |  |\n"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn add_column_preserves_quote_prefix_and_alignment() {
    let source = "> | Left | Center |\n> | :--- | :---: |\n> | a | b |\n";
    let grid = parse_grid(source);
    let edit = insert_column(source, &grid, 0).expect("column edit");
    let edited = apply_edit(source, &edit);
    assert_eq!(
        edited,
        "> | Left |  | Center |\n> | :--- | --- | :---: |\n> | a |  | b |\n"
    );
    let reparsed = parse_grid(&edited);
    assert_eq!(reparsed.column_count, 3);
    assert_eq!(reparsed.rows[0].cells[1].text, "");
    assert_eq!(
        reparsed.rows[0].cells[2].alignment,
        markdown::TableAlignment::Center
    );
}

#[test]
fn adding_a_row_rebuilds_the_table_with_the_new_physical_line() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);
    let edit = insert_row(source, &grid, 0).expect("row edit");
    assert!(controller.replace_source_range(
        edit.range,
        &edit.replacement,
        edit.cursor,
        edit.anchor
    ));
    let edited = controller.document().text().to_owned();
    let layout = WysiwygLayout::build(&edited, &markdown::parse(&edited));
    let table_rows: Vec<_> = layout
        .rows
        .iter()
        .filter(|row| row.table.is_some())
        .collect();
    assert_eq!(table_rows.len(), 4);
    assert_eq!(
        table_rows[2].table.as_ref().expect("new body row").kind(),
        TableRowKind::Body
    );
    assert_eq!(
        table_rows[2].table.as_ref().expect("new body row").cells()[0].text,
        ""
    );
    assert_eq!(
        table_rows[3]
            .table
            .as_ref()
            .expect("original body row")
            .cells()[0]
            .text,
        "1"
    );
}

#[test]
fn table_actions_are_wired_in_the_ui() {
    let ui = crate::ui_source::window();
    assert!(ui.contains("callback table-add-row-requested(int);"));
    assert!(ui.contains("callback table-add-column-requested(int);"));
    assert!(ui.contains("callback table-delete-row-at-cursor-requested();"));
    assert!(ui.contains("callback table-delete-column-at-cursor-requested();"));
    assert!(ui.contains("root.table-add-row-requested(index);"));
    assert!(ui.contains("root.table-add-column-requested(index);"));
    assert!(ui.contains("for cell[index] in row.table-cells"));
    assert!(ui.contains("table-action-center"));
    assert!(ui.contains("table-action-table"));
    assert!(ui.contains("table-action-y"));
    assert!(ui.contains("table-action-height"));
    assert!(ui.contains("table-column-hover"));
    // One hovered add-row strip must not light up the strips of every other
    // table in the document, so the hover target is a single row index.
    assert!(ui.contains("private property <int> table-row-hover: -1;"));
    assert!(!ui.contains("<bool> table-row-hover"));
    assert!(ui.contains("root.table-row-hover == index"));
    assert_eq!(
        ui.matches("root.table-row-hover = index;").count(),
        2,
        "both add-row strips (blank line and last-row fallback) scope hover to their row"
    );
    assert!(ui.contains("show-icon: false"));
    assert!(ui.contains("function reset-table-add-hover()"));
    assert_eq!(
        ui.matches("root.reset-table-add-hover();").count(),
        3,
        "all table add controls clear stale hover state before the rebuild"
    );
    assert!(ui.contains("HoverAction"));
    assert!(ui.contains("@tr(\"Add column to the right\")"));
    assert!(ui.contains("@tr(\"Add row below\")"));
    assert!(!ui.contains("删除此行"), "edge row delete button removed");
    assert!(
        !ui.contains("删除此列"),
        "edge column delete button removed"
    );
    assert!(ui.contains("@tr(\"Delete current row\")"));
    assert!(ui.contains("@tr(\"Delete current column\")"));
    assert!(ui.contains("table-delete-row-enabled"));
    assert!(ui.contains("table-delete-column-enabled"));
    assert!(ui.contains("Ctrl+Shift+Backspace"));
    assert!(ui.contains("Ctrl+Shift+Delete"));
    assert!(ui.contains("cell.active"));
    assert!(ui.contains("cell.prefix-spans"));
    assert!(ui.contains("cell.sel-visible"));
    assert!(ui.contains("cell-preedit-text"));
    assert!(
        ui.contains("font-weight: span.bold ? 600 : 400;"),
        "table headers use the body font weight unless the Markdown span is bold"
    );
}

#[test]
fn remove_row_and_column_are_single_undoable_controller_edits() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);

    let row_edit = markdown::remove_row(source, &grid, 2).expect("row edit");
    assert!(controller.replace_source_range(
        row_edit.range,
        &row_edit.replacement,
        row_edit.cursor,
        row_edit.anchor
    ));
    assert_eq!(
        controller.document().text(),
        "| a | b |\n| - | - |\n| 3 | 4 |\n"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    let column_edit = markdown::remove_column(source, &grid, 1).expect("column edit");
    assert!(controller.replace_source_range(
        column_edit.range,
        &column_edit.replacement,
        column_edit.cursor,
        column_edit.anchor
    ));
    assert_eq!(
        controller.document().text(),
        "| a |\n| --- |\n| 1 |\n| 3 |\n"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn structural_row_removal_leaves_a_visible_cell_caret() {
    // Removing a body row places the caret on the removed row's line start,
    // which after the edit is the leading pipe of the row that moves up:
    // table chrome with no painted caret and no editable byte. The caret sync
    // snaps such a caret into the nearest cell.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);
    let edit = markdown::remove_row(source, &grid, 2).expect("remove row");
    assert_eq!(edit.cursor, source.find("| 1 | 2 |").unwrap());
    assert!(
        controller
            .replace_source_range_applied(edit.range, &edit.replacement, edit.cursor, edit.anchor)
            .is_some()
    );
    let text = controller.document().text().to_owned();
    let layout = WysiwygLayout::build(&text, &markdown::parse(&text));
    let cursor = controller.cursor();
    assert!(!layout.is_editable_range(&(cursor..cursor)));
    let snapped = layout.snap_table_caret(cursor);
    assert_eq!(snapped, text.find('3').unwrap());
    assert!(layout.is_editable_range(&(snapped..snapped)));

    // Removing the last body row of a table that ends the document lands on
    // the delimiter line's trailing edge after the edit; snapping moves the
    // caret to the header's last cell instead of hiding it.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);
    let edit = markdown::remove_row(source, &grid, 2).expect("remove last row");
    assert!(
        controller
            .replace_source_range_applied(edit.range, &edit.replacement, edit.cursor, edit.anchor)
            .is_some()
    );
    let text = controller.document().text().to_owned();
    let layout = WysiwygLayout::build(&text, &markdown::parse(&text));
    let cursor = controller.cursor();
    assert!(!layout.is_editable_range(&(cursor..cursor)));
    let snapped = layout.snap_table_caret(cursor);
    assert_eq!(snapped, text.find('b').unwrap() + 1);
    assert!(layout.is_editable_range(&(snapped..snapped)));

    // The bridge snaps a collapsed caret before painting and snaps pointer
    // tail clicks, so these core rules reach the real cursor.
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    assert!(bridge.contains("fn snap_collapsed_table_caret("));
    assert!(bridge.contains("layout.snap_table_caret(cursor)"));
    assert!(bridge.contains("return Some((layout.snap_table_caret(end), layout.is_read_only()));"));
}

#[test]
fn clear_cell_rectangle_is_one_undoable_controller_edit() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);
    let one = source.find('1').unwrap();
    let four = source.find('4').unwrap();
    let selection = grid
        .cell_selection(&(one..four + 1))
        .expect("cell selection");
    let edit = markdown::clear_cells(source, &grid, &selection).expect("clear");

    assert!(controller.replace_source_range(
        edit.range,
        &edit.replacement,
        edit.cursor,
        edit.anchor
    ));
    assert_eq!(
        controller.document().text(),
        "| a | b |
| - | - |
|  |  |
|  |  |
"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn full_row_and_column_selection_edits_are_single_undoable_transactions() {
    let source = "| a | b | c |
| - | - | - |
| 1 | 2 | 3 |
| 4 | 5 | 6 |
";
    let mut controller = controller_with(source);
    let grid = parse_grid(source);

    let rows = markdown::remove_rows(source, &grid, 2..4).expect("row block");
    assert!(controller.replace_source_range(
        rows.range,
        &rows.replacement,
        rows.cursor,
        rows.anchor
    ));
    assert_eq!(
        controller.document().text(),
        "| a | b | c |
| - | - | - |
"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    let columns = markdown::remove_columns(source, &grid, 1..3).expect("column block");
    assert!(controller.replace_source_range(
        columns.range,
        &columns.replacement,
        columns.cursor,
        columns.anchor
    ));
    assert_eq!(
        controller.document().text(),
        "| a |
| --- |
| 1 |
| 4 |
"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    let header = markdown::remove_full_rows(source, &grid, 0..1).expect("header removal");
    assert!(controller.replace_source_range(
        header.range,
        &header.replacement,
        header.cursor,
        header.anchor
    ));
    assert_eq!(
        controller.document().text(),
        "| 1 | 2 | 3 |
| - | - | - |
| 4 | 5 | 6 |
"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    let table = markdown::remove_table(source, &grid).expect("table removal");
    assert!(controller.replace_source_range(
        table.range,
        &table.replacement,
        table.cursor,
        table.anchor
    ));
    assert_eq!(controller.document().text(), "");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn list_table_header_and_body_share_the_same_indent() {
    let source = "- | a | b |
  | --- | --- |
  | 1 | 2 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let table_rows: Vec<_> = layout
        .rows
        .iter()
        .filter(|row| row.table.is_some())
        .collect();
    assert_eq!(table_rows.len(), 3);
    assert!(table_rows[0].list_depth > 0);
    assert!(
        table_rows
            .iter()
            .all(|row| row.content_x == table_rows[0].content_x)
    );
}

#[test]
fn nested_table_fixture_renders_quote_and_list_tables() {
    let source = include_str!("../fixtures/markdown/table-nested.md");
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let table_rows: Vec<_> = layout
        .rows
        .iter()
        .filter(|row| row.table.is_some())
        .collect();
    assert_eq!(table_rows.len(), 6);
    assert!(table_rows.iter().any(|row| row.quote_depth > 0));
    assert!(table_rows.iter().any(|row| row.list_depth > 0));
    let quote_rows: Vec<_> = table_rows
        .iter()
        .filter(|row| row.quote_depth > 0)
        .collect();
    assert!(
        quote_rows
            .iter()
            .all(|row| row.content_x == quote_rows[0].content_x)
    );
    let list_rows: Vec<_> = table_rows.iter().filter(|row| row.list_depth > 0).collect();
    assert!(
        list_rows
            .iter()
            .all(|row| row.content_x == list_rows[0].content_x)
    );
}

#[test]
fn table_add_row_control_uses_the_blank_line_or_last_row_fallback() {
    let source = "| a | b |
| - | - |
| 1 | 2 |

next
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let table_rows: Vec<_> = layout
        .rows
        .iter()
        .filter(|row| row.table.is_some())
        .collect();
    assert_eq!(table_rows.len(), 3);
    assert!(!table_rows[2].table_add_row);
    assert!(layout.rows[3].table_after.is_some());

    // A paragraph directly under the table (no blank line) keeps the add-row
    // control on the real last table row instead of the paragraph.
    let prose = "| a | b |
| - | - |
| 1 | 2 |
prose
";
    let layout = WysiwygLayout::build(prose, &markdown::parse(prose));
    let table_rows: Vec<_> = layout
        .rows
        .iter()
        .filter(|row| row.table.is_some())
        .collect();
    assert_eq!(table_rows.len(), 3);
    assert!(table_rows[2].table_add_row);
    assert!(layout.rows[3].table.is_none());
    assert!(layout.rows[3].table_after.is_none());

    let eof = "| a | b |
| - | - |
| 1 | 2 |";
    let layout = WysiwygLayout::build(eof, &markdown::parse(eof));
    let last = layout
        .rows
        .iter()
        .rev()
        .find(|row| row.table.is_some())
        .expect("last table row");
    assert!(last.table_add_row);

    let header_only = "| a | b |
| - | - |";
    let layout = WysiwygLayout::build(header_only, &markdown::parse(header_only));
    let header = layout
        .rows
        .iter()
        .find(|row| row.table.is_some())
        .expect("header row");
    assert!(header.table_add_row);
}

#[test]
fn table_cell_edits_and_formatting_share_controller_history() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
";
    let mut controller = controller_with(source);
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    let a = source.find('a').unwrap();
    controller.update_cursor(a + 1, a);
    assert!(controller.toggle_inline_style(InlineStyle::Bold));
    assert_eq!(
        controller.document().text(),
        "| **a** | b |
| - | - |
| 1 | 2 |
"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    controller.update_cursor(a + 1, a + 1);
    assert!(controller.replace_source_range(a..a + 1, "X", a + 1, a + 1));
    assert_eq!(
        controller.document().text(),
        "| X | b |
| - | - |
| 1 | 2 |
"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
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
