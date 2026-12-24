//! Table cell geometry and caret movement methods for [`Row`].

use super::*;

impl Row {
    pub(crate) fn table_grid_row(&self) -> Option<&crate::core::markdown::TableRow> {
        let info = self.table.as_ref()?;
        info.grid.rows.get(info.row)
    }

    /// Document-global start of this table row derived from its shared grid.
    ///
    /// Rows in the store only carry block-relative coordinates; table cell
    /// ranges live in the absolute document coordinate space, so table
    /// helpers recover the row's global start from the grid row they own.
    pub(crate) fn table_row_start(&self) -> Option<usize> {
        self.table_grid_row().map(|row| row.range.start)
    }

    /// Row-local byte range of one table cell's trimmed content.
    pub fn table_cell_content_local(&self, index: usize) -> Option<Range<usize>> {
        let row_start = self.table_row_start()?;
        let cell = self.table_grid_row()?.cells.get(index)?;
        let start = cell
            .content
            .start
            .saturating_sub(row_start)
            .min(self.text.len());
        let end = cell
            .content
            .end
            .saturating_sub(row_start)
            .min(self.text.len())
            .max(start);
        Some(start..end)
    }

    /// Raw Markdown text of one table cell (padding and pipes excluded).
    pub fn table_cell_raw_text(&self, index: usize) -> Option<&str> {
        let range = self.table_cell_content_local(index)?;
        self.text.get(range)
    }

    /// Table cell and cell-local byte offset for a document offset.
    ///
    /// Offsets in padding or pipes snap to the nearest cell boundary so a
    /// pointer click never leaves the caret on table chrome. Trailing padding
    /// belongs to the cell it follows: a caret after a space typed at the end
    /// of a cell must stay in that cell instead of jumping to the next one.
    pub fn table_cell_at_offset(&self, offset: usize) -> Option<(usize, usize)> {
        let row = self.table_grid_row()?;
        if row.kind == TableRowKind::Delimiter {
            return None;
        }
        // Prefer the padded cell range so a caret between the trimmed content
        // and the closing pipe keeps the cell it visually follows.
        if let Some((index, cell)) = row
            .cells
            .iter()
            .enumerate()
            .find(|(_, cell)| cell.range.start <= offset && offset <= cell.range.end)
        {
            let len = cell.content.end.saturating_sub(cell.content.start);
            let local = offset.saturating_sub(cell.content.start).min(len);
            return Some((index, local));
        }
        let mut fallback = None;
        for (index, cell) in row.cells.iter().enumerate() {
            let start = cell.content.start;
            let end = cell.content.end;
            if offset <= start {
                return Some((index, 0));
            }
            if offset <= end {
                return Some((index, offset - start));
            }
            fallback = Some((index, end - start));
        }
        fallback
    }

    /// Table cell and padded cell-local byte offset for a caret position.
    ///
    /// Unlike [`Self::table_cell_at_offset`], the returned offset is relative
    /// to the padded cell range and is not clamped to the trimmed content, so
    /// callers can keep a caret that sits after a typed trailing space inside
    /// the cell's hidden input text.
    pub fn table_cell_at_offset_for_caret(&self, offset: usize) -> Option<(usize, usize)> {
        let row = self.table_grid_row()?;
        if row.kind == TableRowKind::Delimiter {
            return None;
        }
        row.cells
            .iter()
            .enumerate()
            .find(|(_, cell)| cell.range.start <= offset && offset <= cell.range.end)
            .map(|(index, cell)| (index, offset - cell.range.start))
    }

    /// Raw Markdown of one table cell including the padding the parser trims.
    pub fn table_cell_padded_text(&self, index: usize) -> Option<&str> {
        let row_start = self.table_row_start()?;
        let cell = self.table_grid_row()?.cells.get(index)?;
        let start = cell
            .range
            .start
            .saturating_sub(row_start)
            .min(self.text.len());
        let end = cell
            .range
            .end
            .saturating_sub(row_start)
            .min(self.text.len())
            .max(start);
        self.text.get(start..end)
    }

    /// Row-local range of the hidden input text for a caret in a table cell.
    ///
    /// The range starts at the trimmed content. A caret inside the trailing
    /// padding extends it up to the caret, so a space typed at the end of the
    /// cell is kept in the input while padding that existed before the edit
    /// stays out of it (otherwise the next character would turn the original
    /// padding into extra spaces).
    pub fn table_cell_input_local(&self, index: usize, offset: usize) -> Option<Range<usize>> {
        let row_start = self.table_row_start()?;
        let cell = self.table_grid_row()?.cells.get(index)?;
        let content = self.table_cell_content_local(index)?;
        let padded_end = cell
            .range
            .end
            .saturating_sub(row_start)
            .min(self.text.len());
        let end = offset
            .saturating_sub(row_start)
            .clamp(content.end, padded_end);
        Some(content.start..end)
    }

    /// Exact table-cell containment; padding/pipes return `None`.
    pub fn table_cell_at_offset_exact(&self, offset: usize) -> Option<(usize, usize)> {
        let row = self.table_grid_row()?;
        if row.kind == TableRowKind::Delimiter {
            return None;
        }
        row.cells
            .iter()
            .enumerate()
            .find(|(_, cell)| cell.content.start <= offset && offset <= cell.content.end)
            .map(|(index, cell)| (index, offset - cell.content.start))
    }

    /// Table cell and cell-local byte offset for a content-space x position.
    pub fn table_cell_at_x(&self, x: f32) -> Option<(usize, usize)> {
        let info = self.table.as_ref()?;
        let row = self.table_grid_row()?;
        if row.kind == TableRowKind::Delimiter {
            return None;
        }
        let mut cell_x = self.content_x;
        for (index, _) in row.cells.iter().enumerate() {
            let width = info.widths.get(index).copied().unwrap_or(0.0);
            if x < cell_x + width || index + 1 == row.cells.len() {
                let raw = self.table_cell_raw_text(index)?;
                let alignment = self.table_cell_alignment_offset(index)?;
                let inner = (x - cell_x - TABLE_CELL_PADDING_X - alignment).max(0.0);
                let local = local_at_column(raw, inner / self.char_width(), &self.metrics);
                return Some((index, local));
            }
            cell_x += width;
        }
        None
    }

    /// Table cell index containing a content-space x position.
    pub fn table_cell_index_at_x(&self, x: f32) -> Option<usize> {
        let info = self.table.as_ref()?;
        let mut cell_x = self.content_x;
        for index in 0..info.widths.len() {
            let width = info.widths.get(index).copied().unwrap_or(0.0);
            if x < cell_x + width || index + 1 == info.widths.len() {
                return Some(index);
            }
            cell_x += width;
        }
        None
    }

    pub(crate) fn table_cell_visible_text_width(&self, index: usize) -> Option<f32> {
        let info = self.table.as_ref()?;
        let cell = info.grid.rows.get(info.row)?.cells.get(index)?;
        Some(columns_of(&cell.text, &self.metrics) * self.char_width())
    }

    pub(crate) fn table_cell_visible_alignment_offset(&self, index: usize) -> Option<f32> {
        let info = self.table.as_ref()?;
        let row = self.table_grid_row()?;
        let cell = row.cells.get(index)?;
        let width = info.widths.get(index).copied().unwrap_or(0.0);
        let inner = (width - TABLE_CELL_PADDING_X * 2.0).max(0.0);
        let text_width = self.table_cell_visible_text_width(index)?;
        let offset = match cell.alignment {
            TableAlignment::Center => (inner - text_width) * 0.5,
            TableAlignment::Right => inner - text_width,
            TableAlignment::None | TableAlignment::Left => 0.0,
        };
        Some(offset.max(0.0))
    }

    /// Map a visible-text byte offset inside a cell to the raw source offset.
    ///
    /// Markers are skipped so clicking the painted `a` in `**a**` lands after
    /// the opening `**`, not between the two asterisks.
    pub fn table_cell_raw_offset_for_visible(
        &self,
        index: usize,
        visible_local: usize,
    ) -> Option<usize> {
        let row_start = self.table_row_start()?;
        let cell = self.table_grid_row()?.cells.get(index)?;
        let content = self.table_cell_content_local(index)?;
        let mut visible = 0usize;
        let mut last_end = cell.content.start;
        let mut has_non_marker = false;
        for span in &self.spans {
            if span.marker {
                continue;
            }
            let start = span.range.start.max(content.start);
            let end = span.range.end.min(content.end);
            if start >= end {
                continue;
            }
            has_non_marker = true;
            let len = end - start;
            if visible_local <= visible + len {
                let offset = (visible_local - visible).min(len);
                return Some(row_start + start + offset);
            }
            visible += len;
            last_end = row_start + end;
        }
        Some(if has_non_marker {
            last_end
        } else {
            cell.content.start
        })
    }

    /// Cell-local raw offset for a click using the inactive rich-text geometry.
    ///
    /// Clicks in the leading/trailing cell padding go to the content start/end
    /// (outside any leading/trailing markers), matching clicks in the empty
    /// margins of a normal paragraph line.
    pub fn table_cell_at_x_visible(&self, index: usize, x: f32) -> Option<(usize, usize)> {
        let info = self.table.as_ref()?;
        let cell = info.grid.rows.get(info.row)?.cells.get(index)?;
        let cell_x = self.table_cell_x(index)?;
        let alignment = self.table_cell_visible_alignment_offset(index)?;
        let text_start = cell_x + TABLE_CELL_PADDING_X + alignment;
        if x < text_start {
            return Some((index, 0));
        }
        let text_width = self.table_cell_visible_text_width(index)?;
        if x > text_start + text_width {
            return Some((index, cell.content.end.saturating_sub(cell.content.start)));
        }
        let inner_x = (x - text_start).max(0.0);
        let visible_local = local_at_column(&cell.text, inner_x / self.char_width(), &self.metrics);
        let raw = self.table_cell_raw_offset_for_visible(index, visible_local)?;
        Some((index, raw.saturating_sub(cell.content.start)))
    }

    /// First editable raw offset after any leading Markdown markers.
    pub fn table_cell_editable_start(&self, index: usize) -> Option<usize> {
        let row_start = self.table_row_start()?;
        let content = self.table_cell_content_local(index)?;
        for span in &self.spans {
            if !span.marker && span.range.start >= content.start && span.range.start < content.end {
                return Some(row_start + span.range.start);
            }
        }
        Some(row_start + content.start)
    }

    /// Last editable raw offset before any trailing Markdown markers.
    pub fn table_cell_editable_end(&self, index: usize) -> Option<usize> {
        let row_start = self.table_row_start()?;
        let content = self.table_cell_content_local(index)?;
        let mut end = None;
        for span in &self.spans {
            if !span.marker && span.range.start >= content.start && span.range.end <= content.end {
                end = Some(row_start + span.range.end);
            }
        }
        Some(end.unwrap_or(row_start + content.end))
    }

    /// Snap a cell-local offset out of hidden/revealed marker runs.
    ///
    /// Content boundaries are kept as-is: the caret may sit before a leading
    /// `**` or after a trailing one (arrow keys and clicks at the cell edges
    /// reach them), while only offsets strictly inside a marker run snap to
    /// the nearest marker edge.
    pub fn table_cell_snap_editable_local(&self, index: usize, local: usize) -> Option<usize> {
        let row_start = self.table_row_start()?;
        let content = self.table_cell_content_local(index)?;
        let raw_len = content.end.saturating_sub(content.start);
        let local = local.min(raw_len);
        let global = row_start + content.start + local;
        for span in &self.spans {
            if !span.marker {
                continue;
            }
            let start = span.range.start.max(content.start);
            let end = span.range.end.min(content.end);
            if start < global && global < end {
                let has_before = self.spans.iter().any(|other| {
                    !other.marker
                        && other.range.start >= content.start
                        && other.range.end <= content.end
                        && other.range.end <= start
                });
                let has_after = self.spans.iter().any(|other| {
                    !other.marker
                        && other.range.start >= content.start
                        && other.range.end <= content.end
                        && other.range.start >= end
                });
                let target = if has_after && !has_before {
                    end
                } else if (has_before && !has_after) || global - start <= end - global {
                    start
                } else {
                    end
                };
                return Some(target.saturating_sub(row_start + content.start));
            }
        }
        Some(local)
    }

    /// Move a cell-local caret target out of a marker run in the direction of
    /// travel.
    ///
    /// Horizontal motion steps over a whole marker run (the two `*` of `**`,
    /// a trailing `](url)`, ...) instead of stopping between its characters,
    /// so the caret only rests at positions where typing cannot split the
    /// Markdown. The cell content boundaries stay valid positions.
    pub(crate) fn table_cell_marker_jump(
        &self,
        index: usize,
        local: usize,
        forward: bool,
    ) -> Option<usize> {
        let row_start = self.table_row_start()?;
        let content = self.table_cell_content_local(index)?;
        let global = row_start + content.start + local;
        for span in &self.spans {
            if !span.marker {
                continue;
            }
            let start = span.range.start.max(content.start);
            let end = span.range.end.min(content.end);
            if start < global && global < end {
                let target = if forward { end } else { start };
                return Some(target.saturating_sub(row_start + content.start));
            }
        }
        Some(local)
    }

    /// Left edge of one table cell in content-space pixels.
    pub fn table_cell_x(&self, index: usize) -> Option<f32> {
        let info = self.table.as_ref()?;
        if index >= info.widths.len() {
            return None;
        }
        Some(self.content_x + info.widths.iter().take(index).sum::<f32>())
    }

    pub(crate) fn table_cell_text_width(&self, index: usize) -> Option<f32> {
        let raw = self.table_cell_raw_text(index)?;
        Some(columns_of(raw, &self.metrics) * self.char_width())
    }

    /// Horizontal offset of the cell's text group caused by column alignment.
    pub fn table_cell_alignment_offset(&self, index: usize) -> Option<f32> {
        let info = self.table.as_ref()?;
        let row = self.table_grid_row()?;
        let cell = row.cells.get(index)?;
        let width = info.widths.get(index).copied().unwrap_or(0.0);
        let inner = (width - TABLE_CELL_PADDING_X * 2.0).max(0.0);
        let text_width = self.table_cell_text_width(index)?;
        let offset = match cell.alignment {
            TableAlignment::Center => (inner - text_width) * 0.5,
            TableAlignment::Right => inner - text_width,
            TableAlignment::None | TableAlignment::Left => 0.0,
        };
        Some(offset.max(0.0))
    }

    /// X position of a cell-local byte offset relative to the cell rectangle.
    pub fn table_cell_relative_x(&self, index: usize, local: usize) -> Option<f32> {
        let raw = self.table_cell_raw_text(index)?;
        let local = clamp_to_char_boundary(raw, local.min(raw.len()));
        let prefix = raw.get(..local)?;
        Some(
            TABLE_CELL_PADDING_X
                + self.table_cell_alignment_offset(index)?
                + columns_of(prefix, &self.metrics) * self.char_width(),
        )
    }

    /// X position of a padded cell-local byte offset relative to the cell.
    ///
    /// `local` uses the same origin as [`Self::table_cell_relative_x`] (the
    /// trimmed content start) but may extend past the content into the
    /// trailing padding, so a space typed at the end of a cell moves the caret
    /// by its width instead of staying at the last content byte. Leading
    /// padding stays excluded so the caret matches the painted cell text.
    pub fn table_cell_relative_x_padded(&self, index: usize, local: usize) -> Option<f32> {
        let cell = self.table_grid_row()?.cells.get(index)?;
        let content = self.table_cell_content_local(index)?;
        let max_local = cell.range.end.saturating_sub(cell.content.start);
        let local = local.min(max_local);
        let end = clamp_to_char_boundary(
            &self.text,
            content.start.saturating_add(local).min(self.text.len()),
        );
        let prefix = self.text.get(content.start..end)?;
        Some(
            TABLE_CELL_PADDING_X
                + self.table_cell_alignment_offset(index)?
                + columns_of(prefix, &self.metrics) * self.char_width(),
        )
    }

    /// X position of a padded cell-local byte offset relative to the cell when
    /// the cell paints its rendered text (Markdown markers hidden).
    ///
    /// `local` uses the same origin as [`Self::table_cell_relative_x_padded`]
    /// (the trimmed content start). Hidden marker bytes before the offset are
    /// skipped and the visible prefix is measured with the same spans the
    /// inactive cell paints, so a selection highlight keeps covering the
    /// rendered text instead of the raw Markdown source.
    pub fn table_cell_relative_x_visible(&self, index: usize, local: usize) -> Option<f32> {
        let row_start = self.table_row_start()?;
        let cell = self.table_grid_row()?.cells.get(index)?;
        let content = self.table_cell_content_local(index)?;
        let content_len = content.end.saturating_sub(content.start);
        let local = local.min(content_len);
        let endpoint = content.start.saturating_add(local);
        let mut visible = String::new();
        for run in &cell.runs {
            if run.range.start >= row_start + endpoint {
                break;
            }
            let visible_len = if run.range.end <= row_start + endpoint {
                run.text.len()
            } else {
                // Count only the non-marker bytes before the endpoint so code
                // spans, escapes and links keep one raw byte per painted byte.
                // Runs whose painted text is a placeholder (inline images) or
                // decoded entity are clamped to the placeholder length.
                let bytes = self
                    .spans
                    .iter()
                    .filter(|span| !span.marker)
                    .map(|span| {
                        let start = (row_start + span.range.start)
                            .max(run.range.start)
                            .max(row_start + content.start);
                        let end = (row_start + span.range.end)
                            .min(run.range.end)
                            .min(row_start + endpoint);
                        end.saturating_sub(start)
                    })
                    .sum::<usize>();
                bytes.min(run.text.len())
            };
            let visible_len = clamp_to_char_boundary(&run.text, visible_len);
            visible.push_str(run.text.get(..visible_len)?);
        }
        Some(
            TABLE_CELL_PADDING_X
                + self.table_cell_visible_alignment_offset(index)?
                + columns_of(&visible, &self.metrics) * self.char_width(),
        )
    }

    /// Global x position of a cell-local byte offset.
    pub fn table_cell_caret_x(&self, index: usize, local: usize) -> Option<f32> {
        Some(self.table_cell_x(index)? + self.table_cell_relative_x(index, local)?)
    }

    /// Cell-aware caret motion inside a table row.
    pub fn table_move_caret(&self, offset: usize, motion: CaretMotion) -> Option<usize> {
        let row = self.table_grid_row()?;
        if row.kind == TableRowKind::Delimiter {
            return None;
        }
        let (cell_index, padded_local) = self.table_cell_at_offset_for_caret(offset)?;
        let cell = row.cells.get(cell_index)?;
        let raw = self.table_cell_raw_text(cell_index)?;
        let padded = self.table_cell_padded_text(cell_index)?;
        let start = cell.content.start;
        let content_offset = cell.content.start.saturating_sub(cell.range.start);
        let content_len = cell.content.end.saturating_sub(cell.content.start);
        let padded_local = clamp_to_char_boundary(padded, padded_local.min(padded.len()));
        if padded_local > content_offset + content_len {
            // The caret sits in spaces typed after the trimmed content. Keep
            // them editable: Backspace removes them and Left walks over them
            // instead of jumping into the next cell.
            return match motion {
                CaretMotion::Left => {
                    Some(cell.range.start + previous_grapheme(padded, padded_local))
                }
                CaretMotion::WordLeft => {
                    let target = word_left(padded, padded_local).max(content_offset);
                    let local = target.saturating_sub(content_offset).min(content_len);
                    let target = content_offset
                        + self
                            .table_cell_snap_editable_local(cell_index, local)
                            .unwrap_or(local);
                    Some(cell.range.start + target)
                }
                CaretMotion::Right => Some(
                    self.table_adjacent_cell(cell_index, true)
                        .map_or(offset, |cell| cell.content.start),
                ),
                CaretMotion::WordRight | CaretMotion::LineEnd => Some(offset),
                CaretMotion::LineStart => Some(cell.content.start),
                CaretMotion::Up | CaretMotion::Down => {
                    let local = self
                        .table_cell_snap_editable_local(cell_index, content_len)
                        .unwrap_or(content_len);
                    self.table_vertical_caret(cell_index, local, motion == CaretMotion::Up)
                }
                CaretMotion::DocStart | CaretMotion::DocEnd => None,
            };
        }
        let local = padded_local.saturating_sub(content_offset).min(content_len);
        let local = clamp_to_char_boundary(raw, local.min(raw.len()));
        let editable_start = self
            .table_cell_editable_start(cell_index)?
            .saturating_sub(start);
        let editable_end = self
            .table_cell_editable_end(cell_index)?
            .saturating_sub(start);
        // Plain arrows move over whole marker runs so the caret can reach the
        // cell content edges (before/after the `**` pair).
        let (target, snap) = match motion {
            CaretMotion::Left => {
                if local == 0 {
                    // Crossing the cell edge moves into the cell on the left;
                    // the first cell of the table keeps the caret in place.
                    return Some(
                        self.table_adjacent_cell(cell_index, false)
                            .map_or(start, |cell| cell.content.end),
                    );
                }
                let target = previous_grapheme(raw, local);
                (
                    self.table_cell_marker_jump(cell_index, target, false)
                        .unwrap_or(target),
                    false,
                )
            }
            CaretMotion::Right => {
                if padded_local < content_offset {
                    // The caret sits in the leading padding: first enter the
                    // content instead of skipping its first grapheme.
                    return Some(start);
                }
                if local >= raw.len() {
                    // Crossing the cell edge moves into the cell on the right;
                    // the last cell of the table keeps the caret in place.
                    return Some(
                        self.table_adjacent_cell(cell_index, true)
                            .map_or(start + raw.len(), |cell| cell.content.start),
                    );
                }
                let target = next_grapheme(raw, local).min(raw.len());
                (
                    self.table_cell_marker_jump(cell_index, target, true)
                        .unwrap_or(target),
                    false,
                )
            }
            CaretMotion::WordLeft => {
                let target = word_left(raw, local);
                let target = if local >= editable_start {
                    target.max(editable_start)
                } else {
                    target
                };
                (target, true)
            }
            CaretMotion::WordRight => {
                let target = word_right(raw, local);
                let target = if local <= editable_end {
                    target.min(editable_end)
                } else {
                    target
                };
                (target, true)
            }
            CaretMotion::LineStart => (0, false),
            CaretMotion::LineEnd => (raw.len(), false),
            CaretMotion::Up => return self.table_vertical_caret(cell_index, local, true),
            CaretMotion::Down => return self.table_vertical_caret(cell_index, local, false),
            CaretMotion::DocStart | CaretMotion::DocEnd => return None,
        };
        let target = if snap {
            self.table_cell_snap_editable_local(cell_index, target)
                .unwrap_or(target)
        } else {
            target
        };
        Some(start + target)
    }

    pub(crate) fn table_vertical_caret(
        &self,
        cell_index: usize,
        local: usize,
        up: bool,
    ) -> Option<usize> {
        let info = self.table.as_ref()?;
        let rows = &info.grid.rows;
        let mut target = info.row;
        loop {
            if up {
                if target == 0 {
                    return None;
                }
                target -= 1;
            } else {
                target += 1;
                if target >= rows.len() {
                    return None;
                }
            }
            if rows[target].kind != TableRowKind::Delimiter {
                break;
            }
        }
        let target_row = rows.get(target)?;
        let index = cell_index.min(target_row.cells.len().saturating_sub(1));
        let target_cell = target_row.cells.get(index)?;
        let current_raw = self.table_cell_raw_text(cell_index)?;
        let column = columns_of(&current_raw[..local], &self.metrics);
        let target_local = local_at_column(&target_cell.raw_text, column, &self.metrics);
        Some(target_cell.content.start + target_local)
    }

    /// Cell reached by moving one cell forward/backward, skipping the
    /// delimiter row.
    pub(crate) fn table_adjacent_cell(
        &self,
        cell_index: usize,
        forward: bool,
    ) -> Option<&TableCellInfo> {
        let info = self.table.as_ref()?;
        let rows = &info.grid.rows;
        let mut row = info.row;
        let mut cell = cell_index;
        if forward {
            if cell + 1 < rows.get(row)?.cells.len() {
                cell += 1;
            } else {
                loop {
                    row += 1;
                    if row >= rows.len() {
                        return None;
                    }
                    if rows[row].kind != TableRowKind::Delimiter {
                        break;
                    }
                }
                cell = 0;
            }
        } else if cell > 0 {
            cell -= 1;
        } else {
            loop {
                if row == 0 {
                    return None;
                }
                row -= 1;
                if rows[row].kind != TableRowKind::Delimiter {
                    break;
                }
            }
            cell = rows[row].cells.len().checked_sub(1)?;
        }
        rows.get(row)?.cells.get(cell)
    }

    /// Next/previous table cell content start, skipping the delimiter row.
    pub fn table_next_cell(&self, offset: usize, forward: bool) -> Option<usize> {
        let (cell_index, _) = self.table_cell_at_offset(offset)?;
        self.table_adjacent_cell(cell_index, forward)
            .map(|cell| cell.content.start)
    }
}
