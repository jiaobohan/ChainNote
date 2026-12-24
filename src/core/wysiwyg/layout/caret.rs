//! Caret movement and table/boundary snapping.

use super::*;

impl WysiwygLayout {
    /// Column in an adjacent visual line that keeps the caret's horizontal
    /// position across a revealed block prefix.
    ///
    /// The revealed block prefix occupies source cells on visual line 0 and
    /// continuation lines start after it, so raw in-line columns differ by the
    /// line-start delta when vertical caret movement crosses line 0. Task rows
    /// are skipped because their checkbox/raw prefix swaps with the caret
    /// position and does not have one stable line start.
    pub(crate) fn column_in_adjacent_line(
        &self,
        row: usize,
        from_line: usize,
        to_line: usize,
        column: f32,
        local: usize,
    ) -> f32 {
        let Some(info) = self.rows.get(row) else {
            return column;
        };
        if from_line == to_line || info.has_task_prefix() {
            return column;
        }
        let char_width = info.char_width();
        if char_width <= f32::EPSILON {
            return column;
        }
        let from_start =
            info.visible_text_start(&visible_markers_for_caret(&info, local), from_line);
        let to_start = info.visible_text_start(
            &visible_markers_for_caret(&info, info.visual_line(to_line).start),
            to_line,
        );
        (column + (from_start - to_start) / char_width).max(0.0)
    }

    /// Offset at the same visual column on another row.
    ///
    /// Table rows map the column through their cell grid, so vertical motion
    /// from a paragraph (or another table row) lands inside a cell instead of
    /// on a pipe or padding byte, where the caret would not be painted and
    /// typing would be rejected.
    pub(crate) fn offset_in_row_at_column(&self, row: usize, line: usize, column: f32) -> usize {
        let Some(info) = self.rows.get(row) else {
            return 0;
        };
        if info.table.is_some()
            && let Some((cell, local)) =
                info.table_cell_at_x(info.content_x + column * info.char_width())
        {
            let local = info
                .table_cell_snap_editable_local(cell, local)
                .unwrap_or(local);
            if let Some(content) = info.table_cell_content_local(cell) {
                return info.source_start() + content.start + local.min(content.len());
            }
        }
        self.offset_for_line_col(row, line, column)
    }

    /// Move a caret by one logical operation.
    pub fn move_caret(&self, source: &str, offset: usize, motion: CaretMotion) -> usize {
        let offset = clamp_to_char_boundary(source, offset);
        let row = self.row_for_offset(offset);
        if let Some(next) = self
            .rows
            .get(row)
            .and_then(|row| row.table_move_caret(offset, motion))
        {
            return next;
        }
        let next = match motion {
            CaretMotion::Left => {
                self.keep_out_of_hidden_rows(offset, previous_grapheme(source, offset))
            }
            CaretMotion::Right => {
                self.keep_out_of_hidden_rows(offset, next_grapheme(source, offset))
            }
            CaretMotion::WordLeft => {
                let row = self.rows.view_at(row);
                let local = offset.saturating_sub(row.source_start());
                let target = visible_word_motion(&row, local, true).map_or_else(
                    || word_left(source, offset),
                    |local| row.source_start() + local,
                );
                self.keep_out_of_hidden_rows(offset, target)
            }
            CaretMotion::WordRight => {
                let row = self.rows.view_at(row);
                let local = offset.saturating_sub(row.source_start());
                let target = visible_word_motion(&row, local, false).map_or_else(
                    || word_right(source, offset),
                    |local| row.source_start() + local,
                );
                self.keep_out_of_hidden_rows(offset, target)
            }
            CaretMotion::Up => {
                let Some(position) = self.caret_position(offset) else {
                    return offset;
                };
                if position.line > 0 {
                    let column = self.column_in_adjacent_line(
                        position.row,
                        position.line,
                        position.line - 1,
                        position.column,
                        position.local,
                    );
                    self.offset_for_line_col(position.row, position.line - 1, column)
                } else if let Some(previous) = self.previous_non_delimiter_row(position.row) {
                    let line = self.rows.view_at(previous).line_count().saturating_sub(1);
                    self.offset_in_row_at_column(previous, line, position.column)
                } else {
                    offset
                }
            }
            CaretMotion::Down => {
                let Some(position) = self.caret_position(offset) else {
                    return offset;
                };
                if position.line + 1 < self.rows.view_at(position.row).line_count() {
                    let column = self.column_in_adjacent_line(
                        position.row,
                        position.line,
                        position.line + 1,
                        position.column,
                        position.local,
                    );
                    self.offset_for_line_col(position.row, position.line + 1, column)
                } else if let Some(next) = self.next_non_delimiter_row(position.row) {
                    self.offset_in_row_at_column(next, 0, position.column)
                } else {
                    offset
                }
            }
            CaretMotion::LineStart => {
                let (row, _) = self.row_col_for_offset(offset);
                self.rows.source_start_at(row)
            }
            CaretMotion::LineEnd => {
                let (row, _) = self.row_col_for_offset(offset);
                self.rows.source_end_at(row)
            }
            CaretMotion::DocStart => 0,
            CaretMotion::DocEnd => source.len(),
        };
        // Horizontal motion, document jumps and selection collapse can land
        // on a table's block prefix or line boundary; snap to the nearest
        // editable cell so the caret stays painted and typing works.
        self.snap_table_caret(next)
    }

    /// Nearest editable caret offset for an offset on table chrome.
    ///
    /// A table line's block prefix, leading/trailing pipe and (for a delimiter
    /// line) the whole physical row have no editable byte and no caret
    /// position. A caret left there is painted as hidden and typing is
    /// rejected, so every caret motion, pointer hit test and restored caret
    /// snaps to the nearest cell content boundary instead. Non-table offsets
    /// and offsets already inside a padded cell are returned unchanged.
    pub fn snap_table_caret(&self, offset: usize) -> usize {
        let offset = offset.min(self.source_len);
        if self.rows.is_empty() {
            return offset;
        }
        let index = self.row_for_offset(offset);
        let row = self.rows.view_at(index);
        let Some(info) = row.table.as_ref() else {
            return offset;
        };
        if info.kind() != TableRowKind::Delimiter
            && row.table_cell_at_offset_for_caret(offset).is_some()
        {
            return offset;
        }
        // A delimiter row has no editable cell geometry; its header is
        // directly above and provides the nearest editable boundary.
        let target_index = if info.kind() == TableRowKind::Delimiter {
            0
        } else {
            info.row
        };
        let Some(target_row) = info.grid.rows.get(target_index) else {
            return offset;
        };
        target_row
            .cells
            .iter()
            .map(|cell| {
                let target = offset.clamp(cell.content.start, cell.content.end);
                (target.abs_diff(offset), target)
            })
            .min_by_key(|(distance, _)| *distance)
            .map_or(offset, |(_, target)| target)
    }

    /// First editable raw offset of the table cell containing `offset`.
    pub fn table_editable_start_at(&self, offset: usize) -> usize {
        let row = self.rows.view_at(self.row_for_offset(offset));
        if let Some((cell, _)) = row.table_cell_at_offset(offset)
            && let Some(start) = row.table_cell_editable_start(cell)
        {
            return start;
        }
        offset
    }

    /// Snap an offset in a table cell out of marker runs for vertical navigation.
    pub fn table_snap_editable_offset(&self, offset: usize) -> usize {
        let row = self.rows.view_at(self.row_for_offset(offset));
        let Some(info) = row.table.as_ref() else {
            return offset;
        };
        let Some((cell, padded_local)) = row.table_cell_at_offset_for_caret(offset) else {
            return offset;
        };
        let Some(table_cell) = info
            .grid
            .rows
            .get(info.row)
            .and_then(|table_row| table_row.cells.get(cell))
        else {
            return offset;
        };
        let content_offset = table_cell
            .content
            .start
            .saturating_sub(table_cell.range.start);
        let content_len = table_cell
            .content
            .end
            .saturating_sub(table_cell.content.start);
        if padded_local > content_offset + content_len {
            // A paste after a typed trailing space belongs at the caret, not
            // back at the trimmed content end.
            return offset;
        }
        let local = padded_local.saturating_sub(content_offset).min(content_len);
        let Some(local) = row.table_cell_snap_editable_local(cell, local) else {
            return offset;
        };
        table_cell.content.start + local
    }

    /// Enter edit that leaves a table whose last row ends the document.
    ///
    /// Enter inside a table cell moves the caret down one row. When the final
    /// table row is the document's last line there is no row below, and the
    /// row's terminating newline is table chrome rather than an editable
    /// paragraph byte, so the move has no target and the key press would be
    /// swallowed. The edit appends the missing empty line after the table
    /// block and puts the caret at its start. The generated line keeps the
    /// table's quote prefix or list continuation indent (the same prefix used
    /// for generated table rows); a top-level table gets a bare newline.
    ///
    /// Returns `None` for a caret outside a table cell, on a table row that
    /// still has an editable row below, or when the table is already followed
    /// by a source line.
    pub fn table_exit_edit(&self, source: &str, cursor: usize) -> Option<FormatEdit> {
        let row = self.rows.get(self.row_for_offset(cursor))?;
        let info = row.table.as_ref()?;
        row.table_cell_at_offset_for_caret(cursor)?;
        let last_content_row = info
            .grid
            .rows
            .iter()
            .rposition(|row| row.kind != TableRowKind::Delimiter)?;
        if info.row != last_content_row {
            return None;
        }
        // A header-only table ends on its delimiter row; the newline belongs
        // after the table block, not after the caret's physical row.
        let last_row = info.grid.rows.last()?;
        let table_end = last_row.range.end;
        if table_end != source.len() {
            return None;
        }
        let line = source.get(last_row.range.clone()).unwrap_or_default();
        let inserted = format!("\n{}", table_continuation_prefix(line).unwrap_or_default());
        let cursor_after = table_end + inserted.len();
        Some(FormatEdit {
            range: table_end..table_end,
            replacement: inserted,
            cursor_after,
            anchor_after: cursor_after,
        })
    }

    /// Keep the caret out of rows hidden behind a collapsed card.
    ///
    /// Horizontal motion can reach the first hidden byte from the body side
    /// (or the last visible byte from the card), so a hidden target leaves the
    /// caret where it was instead of painting it inside a zero-height row.
    pub(crate) fn keep_out_of_hidden_rows(&self, current: usize, target: usize) -> usize {
        if self
            .rows
            .get(self.row_for_offset(target))
            .is_some_and(|row| row.hidden)
        {
            current
        } else {
            target
        }
    }

    /// Previous row that paints content (skips table delimiter and hidden rows).
    pub(crate) fn previous_non_delimiter_row(&self, row: usize) -> Option<usize> {
        let mut previous = row.checked_sub(1)?;
        while self.rows.get(previous).is_some_and(|row| {
            row.hidden
                || row
                    .table
                    .as_ref()
                    .is_some_and(|info| info.kind() == TableRowKind::Delimiter)
        }) {
            previous = previous.checked_sub(1)?;
        }
        Some(previous)
    }

    /// Next row that paints content (skips table delimiter and hidden rows).
    pub(crate) fn next_non_delimiter_row(&self, row: usize) -> Option<usize> {
        let mut next = row + 1;
        while next < self.rows.len() {
            let view = self.rows.view_at(next);
            if !(view.hidden
                || view
                    .table
                    .as_ref()
                    .is_some_and(|info| info.kind() == TableRowKind::Delimiter))
            {
                break;
            }
            next += 1;
        }
        (next < self.rows.len()).then_some(next)
    }
}
