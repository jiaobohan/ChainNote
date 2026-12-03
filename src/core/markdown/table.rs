//! Source-aware GFM table geometry and quick row/column edits.
//!
//! The Markdown model stores each cell's padded source range. This module turns
//! one table block into physical source lines (header, delimiter, body) so the
//! WYSIWYG renderer can draw a grid without re-parsing cell boundaries, and so
//! "add row"/"add column" can rewrite the table as one undoable edit.
//!
//! Table cells remain read-only in Wysiwyg for now; the generated Markdown is
//! valid and can be edited in Source mode.

use std::ops::Range;

use super::model::{Block, TableAlignment, TableCell};

/// Physical row kind inside a GFM table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableRowKind {
    Header,
    /// The `| --- | :---: |` alignment line.
    Delimiter,
    Body,
}

/// One physical table line and its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// Full source line, including a block-quote/list prefix, excluding `\n`.
    pub range: Range<usize>,
    pub kind: TableRowKind,
    /// One entry per table column. Ragged source rows are padded with empty
    /// cells at the line end.
    pub cells: Vec<TableCellInfo>,
}

/// Display/edit geometry for one table cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCellInfo {
    /// Padded source range between the surrounding pipes.
    pub range: Range<usize>,
    /// Padded range with leading/trailing spaces and tabs trimmed.
    pub content: Range<usize>,
    pub alignment: TableAlignment,
    /// Visible plain text (Markdown markers excluded).
    pub text: String,
    /// Raw Markdown text inside the trimmed content range. Used for cell
    /// editing and for measuring a column wide enough to show markers while
    /// the cell is active.
    pub raw_text: String,
    /// Inline runs used by the rich renderer.
    pub runs: Vec<super::model::StyledRun>,
}

impl TableCellInfo {
    fn from_cell(source: &str, cell: &TableCell, alignment: TableAlignment) -> Self {
        let content = trimmed_range(source, &cell.range);
        Self {
            range: cell.range.clone(),
            content: content.clone(),
            alignment,
            text: cell.runs.iter().map(|run| run.text.as_str()).collect(),
            raw_text: source.get(content).unwrap_or_default().to_owned(),
            runs: cell.runs.clone(),
        }
    }

    fn empty(offset: usize, alignment: TableAlignment) -> Self {
        Self {
            range: offset..offset,
            content: offset..offset,
            alignment,
            text: String::new(),
            raw_text: String::new(),
            runs: Vec::new(),
        }
    }
}

/// Source-aware table layout for one `Block::Table`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableGrid {
    pub range: Range<usize>,
    pub alignments: Vec<TableAlignment>,
    pub rows: Vec<TableRow>,
    pub column_count: usize,
}

/// Rectangular cell selection inside one table.
///
/// `rows` are physical row indices. A header-to-body selection includes the
/// delimiter row in the range; rendering and clearing skip it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCellSelection {
    pub rows: Range<usize>,
    pub columns: Range<usize>,
}

impl TableGrid {
    /// Build the physical-line grid for a parsed table block.
    ///
    /// `source` is the whole document; `block` must be a `Block::Table`.
    pub fn from_block(source: &str, block: &Block) -> Option<Self> {
        let Block::Table {
            alignments,
            header,
            rows,
            range,
        } = block
        else {
            return None;
        };
        let line_ranges = table_line_ranges(source, range);
        if line_ranges.is_empty() {
            return None;
        }
        let column_count = alignments
            .len()
            .max(header.len())
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        if column_count == 0 {
            return None;
        }

        let mut table_rows = Vec::with_capacity(line_ranges.len());
        for (index, line) in line_ranges.into_iter().enumerate() {
            let kind = match index {
                0 => TableRowKind::Header,
                1 => TableRowKind::Delimiter,
                _ => TableRowKind::Body,
            };
            let source_cells: Option<&[TableCell]> = match kind {
                TableRowKind::Header => Some(header.as_slice()),
                TableRowKind::Delimiter => None,
                TableRowKind::Body => rows.get(index - 2).map(Vec::as_slice),
            };
            let cells = (0..column_count)
                .map(|column| {
                    let alignment = alignments
                        .get(column)
                        .copied()
                        .unwrap_or(TableAlignment::None);
                    source_cells
                        .and_then(|cells| cells.get(column))
                        .map_or_else(
                            || TableCellInfo::empty(line.end, alignment),
                            |cell| TableCellInfo::from_cell(source, cell, alignment),
                        )
                })
                .collect();
            table_rows.push(TableRow {
                range: line,
                kind,
                cells,
            });
        }

        Some(Self {
            range: range.clone(),
            alignments: alignments.clone(),
            rows: table_rows,
            column_count,
        })
    }

    /// Rebuild this grid after one editable physical row's text changed.
    ///
    /// `lines` holds the current full text of every physical row in this table
    /// (including quote/list prefixes). `new_line` replaces `lines[row_index]`;
    /// `line_start` is the edited line's absolute document offset. The edited
    /// row is re-parsed as a one-row table (header or body) so inline styling,
    /// escaped pipes and padding follow the normal Markdown parser instead of a
    /// second implementation. Rows after the edit and the grid range shift by
    /// the byte delta. Returns `None` when the edit would change the table's
    /// column count or cannot be parsed as the same row kind.
    pub(crate) fn with_replaced_row_line(
        &self,
        row_index: usize,
        new_line: &str,
        lines: &[&str],
        line_start: usize,
    ) -> Option<Self> {
        if row_index >= self.rows.len() || lines.len() != self.rows.len() {
            return None;
        }
        let kind = self.rows[row_index].kind;
        if kind == TableRowKind::Delimiter {
            return None;
        }
        let header_line = if row_index == 0 {
            new_line
        } else {
            lines.first().copied()?
        };
        let delimiter_line = lines.get(1).copied()?;
        let mut synthetic = String::new();
        synthetic.push_str(header_line);
        synthetic.push('\n');
        synthetic.push_str(delimiter_line);
        synthetic.push('\n');
        let synthetic_row_offset = if row_index == 0 { 0 } else { synthetic.len() };
        if row_index >= 2 {
            synthetic.push_str(new_line);
            synthetic.push('\n');
        }
        let document = super::parse(&synthetic);
        let block = first_table_block(&document.blocks)?;
        let Block::Table { header, rows, .. } = block else {
            return None;
        };
        let source_cells = if row_index == 0 {
            header.as_slice()
        } else {
            rows.first()?.as_slice()
        };
        if source_cells.len() > self.column_count {
            return None;
        }
        let absolute_base = line_start.checked_sub(synthetic_row_offset)?;
        let new_line_end = line_start + new_line.len();
        let mut cells = Vec::with_capacity(self.column_count);
        for column in 0..self.column_count {
            let alignment = self
                .alignments
                .get(column)
                .copied()
                .unwrap_or(TableAlignment::None);
            let cell = source_cells.get(column).map_or_else(
                || TableCellInfo::empty(new_line_end, alignment),
                |cell| {
                    let mut info = TableCellInfo::from_cell(&synthetic, cell, alignment);
                    shift_cell_ranges(&mut info, absolute_base as isize);
                    info
                },
            );
            cells.push(cell);
        }
        let old_line_len = self.rows[row_index]
            .range
            .end
            .saturating_sub(self.rows[row_index].range.start);
        let delta = new_line.len() as isize - old_line_len as isize;
        let mut next = self.clone();
        next.rows[row_index] = TableRow {
            range: line_start..new_line_end,
            kind,
            cells,
        };
        for row in &mut next.rows[row_index + 1..] {
            shift_row_ranges(row, delta);
        }
        next.range.end = (next.range.end as isize + delta).max(0) as usize;
        Some(next)
    }

    /// Shift every absolute source range in this grid by `delta` bytes.
    pub(crate) fn shifted(&self, delta: isize) -> Self {
        if delta == 0 {
            return self.clone();
        }
        let mut next = self.clone();
        shift_range(&mut next.range, delta);
        for row in &mut next.rows {
            shift_row_ranges(row, delta);
        }
        next
    }

    /// Index of the physical row whose source line contains `line_start`.
    pub fn row_for_line_start(&self, line_start: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.range.start <= line_start && line_start <= row.range.end)
    }

    /// Rectangular cell range covered by a source selection.
    ///
    /// Returns `None` for a caret, a selection that stays inside one cell
    /// (ordinary text selection), or a selection whose endpoints are not both
    /// inside this table.
    pub fn cell_selection(&self, selection: &Range<usize>) -> Option<TableCellSelection> {
        if selection.is_empty() {
            return None;
        }
        let (first_row, first_column) = self.cell_at_offset(selection.start)?;
        let (last_row, last_column) = self.cell_at_offset(selection.end.saturating_sub(1))?;
        if first_row == last_row && first_column == last_column {
            return None;
        }
        let rows = first_row.min(last_row)..first_row.max(last_row) + 1;
        let columns = first_column.min(last_column)..first_column.max(last_column) + 1;
        Some(TableCellSelection { rows, columns })
    }

    fn cell_at_offset(&self, offset: usize) -> Option<(usize, usize)> {
        for (row_index, row) in self.rows.iter().enumerate() {
            if row.kind == TableRowKind::Delimiter {
                continue;
            }
            if offset < row.range.start || offset > row.range.end {
                continue;
            }
            let column = row
                .cells
                .iter()
                .position(|cell| cell.range.start <= offset && offset <= cell.range.end)
                .or_else(|| {
                    row.cells
                        .first()
                        .is_some_and(|cell| offset <= cell.range.start)
                        .then_some(0)
                })
                .or_else(|| row.cells.len().checked_sub(1))?;
            return Some((row_index, column));
        }
        None
    }
}

fn shift_range(range: &mut Range<usize>, delta: isize) {
    range.start = (range.start as isize + delta).max(0) as usize;
    range.end = (range.end as isize + delta).max(0) as usize;
}

fn shift_cell_ranges(cell: &mut TableCellInfo, delta: isize) {
    shift_range(&mut cell.range, delta);
    shift_range(&mut cell.content, delta);
    for run in &mut cell.runs {
        shift_range(&mut run.range, delta);
    }
}

fn shift_row_ranges(row: &mut TableRow, delta: isize) {
    shift_range(&mut row.range, delta);
    for cell in &mut row.cells {
        shift_cell_ranges(cell, delta);
    }
}

fn first_table_block(blocks: &[Block]) -> Option<&Block> {
    for block in blocks {
        match block {
            Block::Table { .. } => return Some(block),
            Block::BlockQuote { blocks, .. } => {
                if let Some(table) = first_table_block(blocks) {
                    return Some(table);
                }
            }
            Block::List { items, .. } => {
                for item in items {
                    if let Some(table) = first_table_block(&item.blocks) {
                        return Some(table);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// One source edit that inserts a table row or column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEdit {
    pub range: Range<usize>,
    pub replacement: String,
    pub cursor: usize,
    pub anchor: usize,
}

fn containing_table_end(blocks: &[Block], at: usize) -> Option<usize> {
    for block in blocks {
        match block {
            Block::Table { range, .. } if range.contains(&at) => return Some(range.end),
            Block::BlockQuote { blocks, .. } => {
                if let Some(end) = containing_table_end(blocks, at) {
                    return Some(end);
                }
            }
            Block::List { items, .. } => {
                for item in items {
                    if let Some(end) = containing_table_end(&item.blocks, at) {
                        return Some(end);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Insert a new empty GFM table at the caret's line.
///
/// The table has a header, delimiter and `body_rows` empty body rows. On an
/// empty line the line is replaced; on a non-empty line the table is inserted
/// after it with blank lines on both sides. The cursor lands at the start of
/// the first header cell.
pub fn insert_table(
    source: &str,
    at: usize,
    columns: usize,
    body_rows: usize,
) -> Option<TableEdit> {
    if columns == 0 || body_rows == 0 {
        return None;
    }
    let mut at = at.min(source.len());
    while at > 0 && !source.is_char_boundary(at) {
        at -= 1;
    }
    // Inserting inside an existing table must not split its physical rows.
    // Move to the end of the containing table block first.
    if let Some(end) = containing_table_end(&super::parse(source).blocks, at) {
        at = end;
    }
    let line_start = source[..at].rfind('\n').map_or(0, |index| index + 1);
    let line_end = source[at..]
        .find('\n')
        .map_or(source.len(), |index| at + index);
    let line = source.get(line_start..line_end)?;
    let header = format!("|{}", "  |".repeat(columns));
    let delimiter = format!("|{}", " --- |".repeat(columns));
    let body = format!("|{}", "  |".repeat(columns));
    let mut table =
        String::with_capacity((header.len() + delimiter.len() + body.len()) * (body_rows + 2));
    table.push_str(&header);
    table.push('\n');
    table.push_str(&delimiter);
    for _ in 0..body_rows {
        table.push('\n');
        table.push_str(&body);
    }

    let (range, replacement, table_start) = if line.trim().is_empty() {
        let prefix = if line_start == 0 { "" } else { "\n" };
        (
            line_start..line_end,
            format!("{prefix}{table}\n"),
            line_start + prefix.len(),
        )
    } else {
        (line_end..line_end, format!("\n\n{table}\n"), line_end + 2)
    };
    // Empty cells contain two padding spaces; the trimmed content starts
    // after them, before the closing pipe.
    let cursor = table_start + 3;
    Some(TableEdit {
        range,
        replacement,
        cursor,
        anchor: cursor,
    })
}

/// Insert an empty row after `after_row`.
///
/// `after_row` is a physical row index (0 = header, 1 = delimiter). Inserting
/// after the header or delimiter puts the new row before the first body row,
/// which is the only valid place for a new body row in GFM. The row inherits
/// the continuation line's quote/list indentation.
pub fn insert_row(source: &str, grid: &TableGrid, after_row: usize) -> Option<TableEdit> {
    if grid.column_count == 0 || grid.rows.is_empty() {
        return None;
    }
    let target = if after_row < 2 {
        grid.rows.get(1).or_else(|| grid.rows.first())?
    } else {
        grid.rows.get(after_row).or_else(|| grid.rows.last())?
    };
    let line = source.get(target.range.clone())?;
    let prefix = line_prefix(line);
    let new_line = format!("{prefix}|{}", "  |".repeat(grid.column_count));
    let insert_at = target.range.end;
    let cursor = insert_at + 1 + prefix.len() + 2;
    Some(TableEdit {
        range: insert_at..insert_at,
        replacement: format!("\n{new_line}"),
        cursor,
        anchor: cursor,
    })
}

/// Insert an empty column after `after_column` in every physical row.
///
/// The edit replaces the complete table block so header, delimiter and body
/// rows change as one controller transaction (one undo step).
pub fn insert_column(source: &str, grid: &TableGrid, after_column: usize) -> Option<TableEdit> {
    if grid.column_count == 0 || grid.rows.is_empty() {
        return None;
    }
    let after = after_column.min(grid.column_count - 1);
    let first_start = grid.rows.first()?.range.start;
    let last_end = grid.rows.last()?.range.end;
    let mut lines = Vec::with_capacity(grid.rows.len());
    let mut header_cursor = 0usize;
    for row in &grid.rows {
        let line = source.get(row.range.clone())?;
        let (new_line, insert_at) = match row.kind {
            TableRowKind::Delimiter => (delimiter_line_with_column(line, grid, after), 0),
            TableRowKind::Header | TableRowKind::Body => insert_cell_into_line(line, row, after),
        };
        if row.kind == TableRowKind::Header {
            header_cursor = insert_at + 2;
        }
        lines.push(new_line);
    }
    let replacement = lines.join("\n");
    let original = source.get(first_start..last_end)?;
    if original == replacement {
        return None;
    }
    let cursor = first_start + header_cursor.min(replacement.len());
    Some(TableEdit {
        range: first_start..last_end,
        replacement,
        cursor,
        anchor: cursor,
    })
}

/// Remove one physical table row.
///
/// Only body rows are removable. The header and delimiter rows define the GFM
/// table structure; callers should delete the table or switch to Source mode
/// instead of leaving an invalid table behind.
pub fn remove_row(source: &str, grid: &TableGrid, row: usize) -> Option<TableEdit> {
    let target = grid.rows.get(row)?;
    if target.kind != TableRowKind::Body {
        return None;
    }
    remove_rows(source, grid, row..row + 1)
}

/// Remove a contiguous run of body rows.
///
/// The edit removes the row lines and exactly one adjacent newline, so the
/// remaining table stays contiguous and every byte outside the rows is
/// preserved. It is one controller transaction and therefore one undo step.
pub fn remove_rows(source: &str, grid: &TableGrid, rows: Range<usize>) -> Option<TableEdit> {
    if grid.column_count == 0 || grid.rows.is_empty() || rows.is_empty() {
        return None;
    }
    if rows.end > grid.rows.len() {
        return None;
    }
    if grid.rows[rows.clone()]
        .iter()
        .any(|row| row.kind != TableRowKind::Body)
    {
        return None;
    }
    let first = grid.rows.get(rows.start)?;
    let last = grid.rows.get(rows.end - 1)?;
    let (range, cursor) = if source.as_bytes().get(last.range.end) == Some(&b'\n') {
        (first.range.start..last.range.end + 1, first.range.start)
    } else if first.range.start > 0 && source.as_bytes().get(first.range.start - 1) == Some(&b'\n')
    {
        (first.range.start - 1..last.range.end, first.range.start - 1)
    } else {
        (first.range.start..last.range.end, first.range.start)
    };
    if range.is_empty() {
        return None;
    }
    Some(TableEdit {
        range,
        replacement: String::new(),
        cursor,
        anchor: cursor,
    })
}

/// Remove a full-width row selection, including the header row.
///
/// Body-only ranges remove the rows directly. When the header is selected, the
/// first remaining body row is promoted to header; if no body row remains, the
/// whole table is removed.
pub fn remove_full_rows(source: &str, grid: &TableGrid, rows: Range<usize>) -> Option<TableEdit> {
    if rows.is_empty() || rows.end > grid.rows.len() {
        return None;
    }
    if !rows.contains(&0) {
        return remove_rows(source, grid, rows);
    }
    remove_header_rows(source, grid, rows)
}

fn remove_header_rows(source: &str, grid: &TableGrid, rows: Range<usize>) -> Option<TableEdit> {
    let header = grid.rows.first()?;
    if header.kind != TableRowKind::Header {
        return None;
    }
    let delimiter = grid.rows.get(1)?;
    if delimiter.kind != TableRowKind::Delimiter {
        return None;
    }
    // rows 0..1 selects only the header; rows 0..k also selects body rows
    // 2..k. The promoted row is the first body row left after the selection.
    let selected_body_end = rows.end.min(grid.rows.len());
    let promoted_index = selected_body_end.max(2);
    if promoted_index >= grid.rows.len() {
        return remove_table(source, grid);
    }
    let promoted = grid.rows.get(promoted_index)?;
    if promoted.kind != TableRowKind::Body {
        return remove_table(source, grid);
    }
    let header_line = source.get(header.range.clone())?;
    let delimiter_line = source.get(delimiter.range.clone())?;
    let promoted_line = source.get(promoted.range.clone())?;
    let header_prefix = table_header_prefix(header_line, header);
    let body_prefix = line_prefix(promoted_line);
    let body_content = promoted_line
        .strip_prefix(body_prefix)
        .unwrap_or(promoted_line);
    let new_header = format!("{header_prefix}{body_content}");
    let replacement = format!("{new_header}\n{delimiter_line}");
    let range = header.range.start..promoted.range.end;
    let original = source.get(range.clone())?;
    if original == replacement {
        return None;
    }
    let cursor = table_grid_for_source(&replacement)
        .and_then(|new_grid| {
            let new_header = new_grid
                .rows
                .iter()
                .find(|row| row.kind == TableRowKind::Header)?;
            new_header.cells.first().map(|cell| cell.content.start)
        })
        .map_or(header.range.start, |local| header.range.start + local);
    Some(TableEdit {
        range,
        replacement,
        cursor,
        anchor: cursor,
    })
}

/// Remove the complete table block, including one adjacent newline.
pub fn remove_table(source: &str, grid: &TableGrid) -> Option<TableEdit> {
    let first = grid.rows.first()?;
    let last = grid.rows.last()?;
    let (range, cursor) = if source.as_bytes().get(last.range.end) == Some(&b'\n') {
        (first.range.start..last.range.end + 1, first.range.start)
    } else if first.range.start > 0 && source.as_bytes().get(first.range.start - 1) == Some(&b'\n')
    {
        (first.range.start - 1..last.range.end, first.range.start - 1)
    } else {
        (first.range.start..last.range.end, first.range.start)
    };
    if range.is_empty() {
        return None;
    }
    Some(TableEdit {
        range,
        replacement: String::new(),
        cursor,
        anchor: cursor,
    })
}

/// Remove one table column from the header, delimiter and every body row.
pub fn remove_column(source: &str, grid: &TableGrid, column: usize) -> Option<TableEdit> {
    remove_columns(source, grid, column..column + 1)
}

/// Remove a contiguous run of table columns.
///
/// The edit replaces the complete table block so all physical rows change as
/// one controller transaction. The last remaining column cannot be removed;
/// callers should delete the table or switch to Source mode instead.
pub fn remove_columns(source: &str, grid: &TableGrid, columns: Range<usize>) -> Option<TableEdit> {
    if grid.rows.is_empty() || columns.is_empty() || columns.end > grid.column_count {
        return None;
    }
    if columns.len() >= grid.column_count {
        return None;
    }
    let first_start = grid.rows.first()?.range.start;
    let last_end = grid.rows.last()?.range.end;
    let mut lines = Vec::with_capacity(grid.rows.len());
    for row in &grid.rows {
        let line = source.get(row.range.clone())?;
        let new_line = match row.kind {
            TableRowKind::Delimiter => delimiter_line_without_columns(line, grid, columns.clone()),
            TableRowKind::Header | TableRowKind::Body => {
                remove_cells_from_line(line, row, columns.clone())
            }
        };
        lines.push(new_line);
    }
    let replacement = lines.join("\n");
    let original = source.get(first_start..last_end)?;
    if original == replacement {
        return None;
    }
    // Place the caret on the cell that took the first removed column's place.
    // The replacement is parsed as a small standalone document, so quote/list
    // prefixes and ragged rows keep their exact geometry.
    let cursor = table_grid_for_source(&replacement)
        .and_then(|new_grid| {
            let header = new_grid
                .rows
                .iter()
                .find(|row| row.kind == TableRowKind::Header)?;
            let target = columns.start.min(new_grid.column_count.saturating_sub(1));
            header
                .cells
                .get(target)
                .map(|cell| first_start + cell.content.start)
        })
        .unwrap_or(first_start);
    Some(TableEdit {
        range: first_start..last_end,
        replacement,
        cursor,
        anchor: cursor,
    })
}

fn table_header_prefix<'a>(line: &'a str, row: &TableRow) -> &'a str {
    let Some(first) = row.cells.first() else {
        return line_prefix(line);
    };
    let cell_start = first
        .range
        .start
        .saturating_sub(row.range.start)
        .min(line.len());
    let prefix_end = if cell_start > 0 && line.as_bytes().get(cell_start - 1) == Some(&b'|') {
        cell_start - 1
    } else {
        cell_start
    };
    &line[..prefix_end]
}

/// Clear the trimmed contents of a rectangular cell selection.
///
/// Pipes, padding, alignment markers, quote/list prefixes and unselected cells
/// keep their exact bytes. The whole table block is replaced so the edit is one
/// controller transaction; the delimiter row is never modified.
pub fn clear_cells(
    source: &str,
    grid: &TableGrid,
    selection: &TableCellSelection,
) -> Option<TableEdit> {
    if grid.rows.is_empty()
        || selection.rows.is_empty()
        || selection.columns.is_empty()
        || selection.rows.end > grid.rows.len()
        || selection.columns.end > grid.column_count
    {
        return None;
    }
    let first_start = grid.rows.first()?.range.start;
    let last_end = grid.rows.last()?.range.end;
    let mut lines = Vec::with_capacity(grid.rows.len());
    let mut cursor = None;
    for (row_index, row) in grid.rows.iter().enumerate() {
        let line = source.get(row.range.clone())?;
        if !selection.rows.contains(&row_index) || row.kind == TableRowKind::Delimiter {
            lines.push(line.to_owned());
            continue;
        }
        let mut new_line = line.to_owned();
        let mut ranges: Vec<Range<usize>> = selection
            .columns
            .clone()
            .filter_map(|column| {
                let cell = row.cells.get(column)?;
                (cell.content.start < cell.content.end).then(|| {
                    (cell.content.start - row.range.start)..(cell.content.end - row.range.start)
                })
            })
            .collect();
        ranges.sort_by_key(|range| std::cmp::Reverse(range.start));
        for range in ranges {
            let start = range.start.min(new_line.len());
            let end = range.end.min(new_line.len()).max(start);
            if start < end {
                new_line.replace_range(start..end, "");
            }
        }
        if cursor.is_none()
            && let Some(cell) = row.cells.get(selection.columns.start)
        {
            cursor = Some(cell.content.start);
        }
        lines.push(new_line);
    }
    let replacement = lines.join("\n");
    let original = source.get(first_start..last_end)?;
    if original == replacement {
        return None;
    }
    let cursor = cursor.unwrap_or(first_start);
    Some(TableEdit {
        range: first_start..last_end,
        replacement,
        cursor,
        anchor: cursor,
    })
}

fn table_grid_for_source(source: &str) -> Option<TableGrid> {
    fn walk(source: &str, blocks: &[Block]) -> Option<TableGrid> {
        for block in blocks {
            match block {
                Block::Table { .. } => {
                    if let Some(grid) = TableGrid::from_block(source, block) {
                        return Some(grid);
                    }
                }
                Block::BlockQuote { blocks, .. } => {
                    if let Some(grid) = walk(source, blocks) {
                        return Some(grid);
                    }
                }
                Block::List { items, .. } => {
                    for item in items {
                        if let Some(grid) = walk(source, &item.blocks) {
                            return Some(grid);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    let doc = super::parse(source);
    walk(source, &doc.blocks)
}

fn remove_cells_from_line(line: &str, row: &TableRow, columns: Range<usize>) -> String {
    let Some(first) = row.cells.get(columns.start) else {
        return line.to_owned();
    };
    let trim_end = line.trim_end_matches([' ', '\t']).len();
    let start = first
        .range
        .start
        .saturating_sub(row.range.start)
        .min(line.len());
    let end = row
        .cells
        .get(columns.end)
        .map_or(trim_end, |next| {
            next.range.start.saturating_sub(row.range.start)
        })
        .min(line.len())
        .max(start);
    if start >= end {
        return line.to_owned();
    }
    let mut new_line = line.to_owned();
    new_line.replace_range(start..end, "");
    // A row only stays inside the table while its source line still contains
    // `|` (see `parse`). Removing the last separator of a ragged row written
    // without outer pipes would otherwise turn that row into prose, so keep an
    // empty trailing cell instead.
    if !new_line.contains('|') {
        new_line.truncate(new_line.trim_end_matches([' ', '\t']).len());
        new_line.push_str(" |");
    }
    new_line
}

fn delimiter_line_without_columns(line: &str, grid: &TableGrid, columns: Range<usize>) -> String {
    let prefix = line_prefix(line);
    let mut markers = Vec::with_capacity(grid.column_count.saturating_sub(columns.len()));
    for index in 0..grid.column_count {
        if columns.contains(&index) {
            continue;
        }
        let alignment = grid
            .alignments
            .get(index)
            .copied()
            .unwrap_or(TableAlignment::None);
        markers.push(alignment_marker(alignment));
    }
    format!("{prefix}|{}|", markers.join("|"))
}

fn table_line_ranges(source: &str, range: &Range<usize>) -> Vec<Range<usize>> {
    if source.is_empty() || range.start > source.len() || range.end > source.len() {
        return Vec::new();
    }
    let first_start = source[..range.start]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let mut lines = Vec::new();
    let mut start = first_start;
    loop {
        let end = source[start..]
            .find('\n')
            .map_or(source.len(), |index| start + index);
        lines.push(start..end);
        if end >= source.len() {
            break;
        }
        start = end + 1;
        if start >= range.end {
            break;
        }
    }
    lines
}

fn trimmed_range(source: &str, range: &Range<usize>) -> Range<usize> {
    let Some(slice) = source.get(range.clone()) else {
        return range.start..range.start;
    };
    let start = slice.len() - slice.trim_start_matches([' ', '\t']).len();
    let end = slice.trim_end_matches([' ', '\t']).len().max(start);
    range.start + start..range.start + end
}

/// Leading indentation/quote markers of a table continuation line.
///
/// A list item's first table line starts with `- `; later lines use spaces.
/// Taking the delimiter/body prefix therefore keeps a generated row inside the
/// same list item instead of starting a new list item.
fn line_prefix(line: &str) -> &str {
    let mut end = 0usize;
    for (index, character) in line.char_indices() {
        if matches!(character, ' ' | '\t' | '>') {
            end = index + character.len_utf8();
        } else {
            break;
        }
    }
    &line[..end]
}

fn insert_cell_into_line(line: &str, row: &TableRow, after: usize) -> (String, usize) {
    let trim_end = line.trim_end_matches([' ', '\t']).len();
    let (local, inserted) = if after + 1 < row.cells.len() {
        let next = row.cells[after + 1]
            .range
            .start
            .saturating_sub(row.range.start);
        if next < trim_end {
            (next, "  |")
        } else {
            (trim_end, last_column_insert(line, trim_end))
        }
    } else {
        (trim_end, last_column_insert(line, trim_end))
    };
    let mut new_line = line.to_owned();
    let local = local.min(line.len());
    new_line.insert_str(local, inserted);
    (new_line, local)
}

fn last_column_insert(line: &str, trim_end: usize) -> &'static str {
    if line
        .get(..trim_end)
        .is_some_and(|trimmed| trimmed.ends_with('|'))
    {
        "  |"
    } else {
        " |  |"
    }
}

fn delimiter_line_with_column(line: &str, grid: &TableGrid, after: usize) -> String {
    let prefix = line_prefix(line);
    let mut markers = Vec::with_capacity(grid.column_count + 1);
    for column in 0..=grid.column_count {
        let alignment = if column <= after {
            grid.alignments
                .get(column)
                .copied()
                .unwrap_or(TableAlignment::None)
        } else if column == after + 1 {
            TableAlignment::None
        } else {
            grid.alignments
                .get(column - 1)
                .copied()
                .unwrap_or(TableAlignment::None)
        };
        markers.push(alignment_marker(alignment));
    }
    format!("{prefix}|{}|", markers.join("|"))
}

/// Escape text typed or pasted into one GFM table cell.
///
/// Newlines cannot exist inside a table row, and an unescaped `|` would split
/// the cell. Existing escaped pipes (`\|`) stay single-escaped; an even number
/// of preceding backslashes gets one more so the pipe remains literal.
pub fn escape_cell_text(text: &str) -> String {
    let normalized = text.replace("\r\n", " ");
    let mut out = String::with_capacity(normalized.len() + 8);
    for character in normalized.chars() {
        match character {
            '\r' | '\n' => out.push(' '),
            '|' => {
                let backslashes = out
                    .chars()
                    .rev()
                    .take_while(|previous| *previous == '\\')
                    .count();
                if backslashes % 2 == 0 {
                    out.push('\\');
                }
                out.push('|');
            }
            _ => out.push(character),
        }
    }
    out
}

fn alignment_marker(alignment: TableAlignment) -> &'static str {
    match alignment {
        TableAlignment::None => " --- ",
        TableAlignment::Left => " :--- ",
        TableAlignment::Center => " :---: ",
        TableAlignment::Right => " ---: ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::markdown::parse;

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
        let doc = parse(source);
        let table = find_table(&doc.blocks).expect("table block");
        TableGrid::from_block(source, table).expect("table grid")
    }

    fn apply(source: &str, edit: &TableEdit) -> String {
        let mut text = source.to_owned();
        text.replace_range(edit.range.clone(), &edit.replacement);
        text
    }

    #[test]
    fn grid_keeps_physical_rows_cell_ranges_and_alignments() {
        let source =
            "| Left | Center | Right |\n| :--- | :---: | ---: |\n| a | **b** | `c\\|d` |\n";
        let grid = parse_grid(source);
        assert_eq!(grid.column_count, 3);
        assert_eq!(grid.rows.len(), 3);
        assert_eq!(grid.rows[0].kind, TableRowKind::Header);
        assert_eq!(grid.rows[1].kind, TableRowKind::Delimiter);
        assert_eq!(grid.rows[2].kind, TableRowKind::Body);
        assert_eq!(grid.rows[0].cells[0].text, "Left");
        assert_eq!(grid.rows[0].cells[0].alignment, TableAlignment::Left);
        assert_eq!(grid.rows[0].cells[1].alignment, TableAlignment::Center);
        assert_eq!(grid.rows[0].cells[2].alignment, TableAlignment::Right);
        assert_eq!(grid.rows[2].cells[1].text, "b");
        assert!(grid.rows[2].cells[1].runs[0].bold);
        assert_eq!(grid.rows[2].cells[2].text, "c|d");
        assert_eq!(&source[grid.rows[2].cells[2].content.clone()], r"`c\|d`");
        assert_eq!(grid.rows[1].cells[0].text, "");
    }

    #[test]
    fn insert_empty_table_at_blank_and_nonempty_lines() {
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
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "before

|  |  |
| --- | --- |
|  |  |

after
"
        );
        let grid = parse_grid(&edited);
        assert_eq!(grid.rows.len(), 3);
        assert_eq!(grid.column_count, 2);
        assert_eq!(grid.rows[0].kind, TableRowKind::Header);
        assert_eq!(edit.cursor, grid.rows[0].cells[0].content.start);
        assert_eq!(edit.anchor, edit.cursor);

        let source = "before
after
";
        let edit = insert_table(source, 2, 3, 2).expect("insert table after line");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "before

|  |  |  |
| --- | --- | --- |
|  |  |  |
|  |  |  |

after
"
        );
        let grid = parse_grid(&edited);
        assert_eq!(grid.rows.len(), 4);
        assert_eq!(grid.column_count, 3);
        assert_eq!(edit.cursor, grid.rows[0].cells[0].content.start);

        let source = "| a |
| - |
| 1 |

after
";
        let inside = source.find('1').unwrap();
        let edit = insert_table(source, inside, 2, 1).expect("insert after table");
        let edited = apply(source, &edit);
        assert!(edited.starts_with(
            "| a |
| - |
| 1 |

|  |  |
| --- | --- |"
        ));
        assert!(edited.ends_with(
            "|  |  |

after
"
        ));
        let first = parse_grid(&edited);
        assert_eq!(first.rows.len(), 3);
        assert_eq!(first.column_count, 1);
        let second = parse_grid(&edited[edited.find("|  |  |").unwrap()..]);
        assert_eq!(second.rows.len(), 3);
        assert_eq!(second.column_count, 2);

        assert!(insert_table(source, 0, 0, 1).is_none());
        assert!(insert_table(source, 0, 2, 0).is_none());
    }

    #[test]
    fn add_row_after_body_preserves_quote_prefix_and_column_count() {
        let source = "> | a | b |\n> | - | - |\n> | 1 | 2 |\n";
        let grid = parse_grid(source);
        let edit = insert_row(source, &grid, 2).expect("row edit");
        assert_eq!(edit.replacement, "\n> |  |  |");
        let edited = apply(source, &edit);
        assert_eq!(edited, "> | a | b |\n> | - | - |\n> | 1 | 2 |\n> |  |  |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows.len(), 4);
        assert_eq!(reparsed.rows[3].kind, TableRowKind::Body);
        assert_eq!(reparsed.rows[3].cells.len(), 2);
    }

    #[test]
    fn add_row_after_header_inserts_before_first_body_row() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let grid = parse_grid(source);
        let edit = insert_row(source, &grid, 0).expect("row edit");
        let edited = apply(source, &edit);
        assert_eq!(edited, "| a | b |\n| - | - |\n|  |  |\n| 1 | 2 |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows.len(), 4);
        assert_eq!(reparsed.rows[2].kind, TableRowKind::Body);
        assert_eq!(reparsed.rows[2].cells[0].text, "");
        assert_eq!(reparsed.rows[3].cells[0].text, "1");
    }

    #[test]
    fn add_column_updates_header_delimiter_and_body() {
        let source = "| Left | Center |\n| :--- | :---: |\n| a | b |\n";
        let grid = parse_grid(source);
        let edit = insert_column(source, &grid, 0).expect("column edit");
        assert_eq!(
            edit.replacement,
            "| Left |  | Center |\n| :--- | --- | :---: |\n| a |  | b |"
        );
        let edited = apply(source, &edit);
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 3);
        assert_eq!(reparsed.rows[0].cells[0].text, "Left");
        assert_eq!(reparsed.rows[0].cells[1].text, "");
        assert_eq!(reparsed.rows[0].cells[2].text, "Center");
        assert_eq!(reparsed.rows[0].cells[2].alignment, TableAlignment::Center);
        assert_eq!(reparsed.rows[2].cells[1].text, "");
        assert_eq!(reparsed.rows[2].cells[2].text, "b");
    }

    #[test]
    fn add_column_handles_rows_without_leading_or_trailing_pipes() {
        let source = "a | b\n--- | ---\n1 | 2\n";
        let grid = parse_grid(source);
        let edit = insert_column(source, &grid, 0).expect("column edit");
        assert_eq!(edit.replacement, "a |  | b\n| --- | --- | --- |\n1 |  | 2");
        let edited = apply(source, &edit);
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 3);
        assert_eq!(reparsed.rows[0].cells[1].text, "");
        assert_eq!(reparsed.rows[2].cells[2].text, "2");
    }

    #[test]
    fn remove_row_deletes_only_a_body_line() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n";
        let grid = parse_grid(source);
        let edit = remove_row(source, &grid, 2).expect("row removal");
        assert_eq!(edit.replacement, "");
        let edited = apply(source, &edit);
        assert_eq!(edited, "| a | b |\n| - | - |\n| 3 | 4 |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows.len(), 3);
        assert_eq!(reparsed.rows[2].cells[0].text, "3");
        assert_eq!(edit.cursor, source.find("| 1").unwrap());
        assert!(
            remove_row(source, &grid, 0).is_none(),
            "header is structural"
        );
        assert!(
            remove_row(source, &grid, 1).is_none(),
            "delimiter is structural"
        );
    }

    #[test]
    fn remove_row_preserves_quote_and_list_prefixes() {
        let source = "> | a | b |
> | - | - |
> | 1 | 2 |
> | 3 | 4 |
";
        let grid = parse_grid(source);
        let edit = remove_row(source, &grid, 2).expect("row removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "> | a | b |
> | - | - |
> | 3 | 4 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows.len(), 3);
        assert_eq!(reparsed.rows[2].cells[0].text, "3");

        let source = "- | a | b |
  | - | - |
  | 1 | 2 |
  | 3 | 4 |
";
        let grid = parse_grid(source);
        let edit = remove_row(source, &grid, 2).expect("list row removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "- | a | b |
  | - | - |
  | 3 | 4 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows.len(), 3);
        assert_eq!(reparsed.rows[2].cells[0].text, "3");
    }

    #[test]
    fn remove_rows_deletes_a_contiguous_body_block() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
| 5 | 6 |
";
        let grid = parse_grid(source);
        let edit = remove_rows(source, &grid, 2..4).expect("rows removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "| a | b |
| - | - |
| 5 | 6 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows.len(), 3);
        assert_eq!(reparsed.rows[2].cells[0].text, "5");
        assert!(
            remove_rows(source, &grid, 0..3).is_none(),
            "header/delimiter are structural"
        );
    }

    #[test]
    fn remove_columns_removes_a_contiguous_column_block() {
        let source = "| a | b | c | d |
| :--- | :---: | ---: | --- |
| 1 | 2 | 3 | 4 |
";
        let grid = parse_grid(source);
        let edit = remove_columns(source, &grid, 1..3).expect("columns removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "| a | d |
| :--- | --- |
| 1 | 4 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 2);
        assert_eq!(reparsed.rows[0].cells[0].text, "a");
        assert_eq!(reparsed.rows[0].cells[1].text, "d");
        assert_eq!(reparsed.rows[1].cells[0].alignment, TableAlignment::Left);
        assert_eq!(reparsed.rows[1].cells[1].alignment, TableAlignment::None);
        assert!(
            remove_columns(source, &grid, 0..4).is_none(),
            "cannot remove every column"
        );
    }

    #[test]
    fn remove_full_rows_promotes_the_next_body_row_for_header_selection() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
";
        let grid = parse_grid(source);
        let edit = remove_full_rows(source, &grid, 0..1).expect("header removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "| 1 | 2 |
| - | - |
| 3 | 4 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows[0].kind, TableRowKind::Header);
        assert_eq!(reparsed.rows[0].cells[0].text, "1");
        assert_eq!(reparsed.rows[2].cells[0].text, "3");
    }

    #[test]
    fn remove_full_rows_header_plus_body_promotes_the_next_remaining_row() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
| 5 | 6 |
";
        let grid = parse_grid(source);
        let edit = remove_full_rows(source, &grid, 0..3).expect("header + first body");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "| 3 | 4 |
| - | - |
| 5 | 6 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows[0].cells[0].text, "3");
        assert_eq!(reparsed.rows[2].cells[0].text, "5");
    }

    #[test]
    fn remove_full_rows_all_rows_removes_the_table() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
";
        let grid = parse_grid(source);
        let edit = remove_full_rows(source, &grid, 0..grid.rows.len()).expect("table removal");
        let edited = apply(source, &edit);
        assert_eq!(edited, "");
    }

    #[test]
    fn remove_full_rows_preserves_quote_and_list_prefix_when_promoting() {
        let source = "> | a | b |
> | - | - |
> | 1 | 2 |
> | 3 | 4 |
";
        let grid = parse_grid(source);
        let edit = remove_full_rows(source, &grid, 0..1).expect("quote header removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "> | 1 | 2 |
> | - | - |
> | 3 | 4 |
"
        );

        let source = "- | a | b |
  | - | - |
  | 1 | 2 |
  | 3 | 4 |
";
        let grid = parse_grid(source);
        let edit = remove_full_rows(source, &grid, 0..1).expect("list header removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "- | 1 | 2 |
  | - | - |
  | 3 | 4 |
"
        );
    }

    #[test]
    fn remove_table_removes_the_block_and_keeps_surrounding_text() {
        let source = "before

| a | b |
| - | - |
| 1 | 2 |

after
";
        let grid = parse_grid(source);
        let edit = remove_table(source, &grid).expect("table removal");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "before


after
"
        );
    }

    #[test]
    fn remove_row_at_eof_removes_the_preceding_newline() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |";
        let grid = parse_grid(source);
        let edit = remove_row(source, &grid, 2).expect("row removal");
        assert_eq!(edit.range, source.rfind('\n').unwrap()..source.len());
        let edited = apply(source, &edit);
        assert_eq!(edited, "| a | b |\n| - | - |");
        assert_eq!(edit.cursor, edited.len());
    }

    #[test]
    fn remove_column_updates_header_delimiter_and_body() {
        let source = "| Left | Center | Right |\n| :--- | :---: | ---: |\n| a | b | c |\n";
        let grid = parse_grid(source);
        let edit = remove_column(source, &grid, 1).expect("column removal");
        let edited = apply(source, &edit);
        assert_eq!(edited, "| Left | Right |\n| :--- | ---: |\n| a | c |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 2);
        assert_eq!(reparsed.rows[0].cells[1].text, "Right");
        assert_eq!(reparsed.rows[1].cells[1].alignment, TableAlignment::Right);
        assert_eq!(reparsed.rows[2].cells[1].text, "c");
        assert_eq!(reparsed.rows[0].cells[1].content.start, edit.cursor);
        assert!(remove_column(source, &grid, 3).is_none());
    }

    #[test]
    fn remove_column_handles_first_last_and_ragged_rows() {
        let source = "a | b | c\n--- | --- | ---\n1 | 2\n";
        let grid = parse_grid(source);
        let edit = remove_column(source, &grid, 0).expect("first column");
        let edited = apply(source, &edit);
        assert_eq!(edited, " b | c\n| --- | --- |\n 2 |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 2);
        assert_eq!(reparsed.rows[0].cells[0].text, "b");
        assert_eq!(reparsed.rows[0].cells[1].text, "c");
        assert_eq!(reparsed.rows[2].cells[0].text, "2");

        let source = "| a | b | c |\n| - | - | - |\n| 1 | 2 | 3 |\n";
        let grid = parse_grid(source);
        let edit = remove_column(source, &grid, 2).expect("last column");
        let edited = apply(source, &edit);
        assert_eq!(edited, "| a | b |\n| --- | --- |\n| 1 | 2 |\n");

        let single = "| a |\n| - |\n| 1 |\n";
        let single_grid = parse_grid(single);
        assert!(remove_column(single, &single_grid, 0).is_none());
    }

    #[test]
    fn remove_column_preserves_quote_list_prefix_and_escaped_pipes() {
        let source = "> | a\\|b | c |\n> | - | - |\n> | 1 | 2 |\n";
        let grid = parse_grid(source);
        let edit = remove_column(source, &grid, 1).expect("column removal");
        let edited = apply(source, &edit);
        assert_eq!(edited, "> | a\\|b |\n> | --- |\n> | 1 |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 1);
        assert_eq!(reparsed.rows[0].cells[0].text, "a|b");

        let source = "- | a | b |\n  | - | - |\n  | 1 | 2 |\n";
        let grid = parse_grid(source);
        let edit = remove_column(source, &grid, 0).expect("list column removal");
        let edited = apply(source, &edit);
        assert_eq!(edited, "- | b |\n  | --- |\n  | 2 |\n");
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 1);
        assert_eq!(reparsed.rows[0].cells[0].text, "b");
    }

    #[test]
    fn cell_selection_maps_a_rectangular_drag() {
        let source = "| a | b | c |
| - | - | - |
| 1 | 2 | 3 |
| 4 | 5 | 6 |
";
        let grid = parse_grid(source);
        let one = source.find('1').unwrap();
        let five = source.find('5').unwrap();
        let selection = grid
            .cell_selection(&(one..five + 1))
            .expect("cell selection");
        assert_eq!(selection.rows, 2..4);
        assert_eq!(selection.columns, 0..2);

        // A normal text selection inside one cell is not a table rectangle.
        assert!(grid.cell_selection(&(one..one + 1)).is_none());
        // A selection that leaves the table is not a rectangle either.
        let outside = "| a | b |
| - | - |
| 1 | 2 |

after
";
        let outside_grid = parse_grid(outside);
        let outside_one = outside.find('1').unwrap();
        let after = outside.find("after").unwrap();
        assert!(outside_grid.cell_selection(&(outside_one..after)).is_none());
    }

    #[test]
    fn clear_cells_empties_only_the_selected_rectangle() {
        let source = "| a | b | c |
| :--- | :---: | ---: |
| 1 | 2 | 3 |
| 4 | 5 | 6 |
";
        let grid = parse_grid(source);
        let one = source.find('1').unwrap();
        let five = source.find('5').unwrap();
        let selection = grid
            .cell_selection(&(one..five + 1))
            .expect("cell selection");
        let edit = clear_cells(source, &grid, &selection).expect("clear");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "| a | b | c |
| :--- | :---: | ---: |
|  |  | 3 |
|  |  | 6 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 3);
        assert_eq!(reparsed.rows[0].cells[0].text, "a");
        assert_eq!(reparsed.rows[2].cells[0].text, "");
        assert_eq!(reparsed.rows[2].cells[2].text, "3");
        assert_eq!(reparsed.rows[3].cells[1].text, "");
        assert_eq!(edit.cursor, one);
    }

    #[test]
    fn clear_cells_spans_header_body_and_keeps_the_delimiter() {
        let source = "| a | b | c |
| :--- | :---: | ---: |
| 1 | 2 | 3 |
| 4 | 5 | 6 |
";
        let grid = parse_grid(source);
        let a = source.find('a').unwrap();
        let five = source.find('5').unwrap();
        let selection = grid.cell_selection(&(a..five + 1)).expect("cell selection");
        let edit = clear_cells(source, &grid, &selection).expect("clear");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "|  |  | c |
| :--- | :---: | ---: |
|  |  | 3 |
|  |  | 6 |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.rows[0].cells[2].text, "c");
        assert_eq!(reparsed.rows[1].cells[0].alignment, TableAlignment::Left);
        assert_eq!(reparsed.rows[1].cells[1].alignment, TableAlignment::Center);
        assert_eq!(reparsed.rows[1].cells[2].alignment, TableAlignment::Right);
    }

    #[test]
    fn clear_cells_preserves_quote_prefix_and_markdown_markers() {
        let source = "> | **a** | b |
> | - | - |
> | `c\\|d` | e |
";
        let grid = parse_grid(source);
        let a = source.find("**a**").unwrap();
        let d = source.find("c\\|d").unwrap();
        let selection = grid.cell_selection(&(a..d + 1)).expect("cell selection");
        let edit = clear_cells(source, &grid, &selection).expect("clear");
        let edited = apply(source, &edit);
        assert_eq!(
            edited,
            "> |  | b |
> | - | - |
> |  | e |
"
        );
        let reparsed = parse_grid(&edited);
        assert_eq!(reparsed.column_count, 2);
        assert_eq!(reparsed.rows[2].cells[1].text, "e");
    }

    #[test]
    fn clear_cells_on_empty_cells_is_a_noop() {
        let source = "|  | b |
| - | - |
|  | 2 |
";
        let grid = parse_grid(source);
        let header = grid.rows[0].cells[0].content.clone();
        let body = grid.rows[2].cells[0].content.clone();
        let selection = grid
            .cell_selection(&(header.start..body.end))
            .expect("selection");
        assert!(clear_cells(source, &grid, &selection).is_none());
    }

    #[test]
    fn invalid_or_empty_tables_are_noops() {
        let source = "not a table\n";
        assert!(
            insert_row(
                source,
                &TableGrid {
                    range: 0..0,
                    alignments: Vec::new(),
                    rows: Vec::new(),
                    column_count: 0,
                },
                0
            )
            .is_none()
        );
        assert!(
            insert_column(
                source,
                &TableGrid {
                    range: 0..0,
                    alignments: Vec::new(),
                    rows: Vec::new(),
                    column_count: 0,
                },
                0
            )
            .is_none()
        );
        let empty = TableGrid {
            range: 0..0,
            alignments: Vec::new(),
            rows: Vec::new(),
            column_count: 0,
        };
        assert!(remove_row(source, &empty, 0).is_none());
        assert!(remove_column(source, &empty, 0).is_none());
    }

    #[test]
    fn cell_text_escapes_pipes_and_flattens_newlines() {
        assert_eq!(escape_cell_text("plain"), "plain");
        assert_eq!(escape_cell_text("a|b"), r"a\|b");
        assert_eq!(escape_cell_text(r"a\|b"), r"a\|b");
        assert_eq!(escape_cell_text(r"a\\|b"), r"a\\\|b");
        assert_eq!(escape_cell_text("a\r\nb\nc"), "a b c");
    }
}
