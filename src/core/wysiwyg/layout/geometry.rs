//! Visual-line mapping, hit testing, offsets and selection geometry.

use super::*;

impl WysiwygLayout {
    /// Total number of visual lines (the flat `ListView` model length).
    pub fn visual_line_count(&self) -> usize {
        self.rows.total_visual()
    }

    /// First flat visual index for a source row.
    pub fn visual_for_row(&self, row: usize) -> usize {
        self.rows.get(row).map_or(0, |row| row.visual_start())
    }

    /// Source row and line index for a flat visual index.
    pub fn row_for_visual(&self, visual: usize) -> Option<(usize, usize)> {
        self.rows.row_for_visual(visual)
    }

    /// Borrow one row with document-global coordinates resolved.
    pub fn row(&self, index: usize) -> RowView<'_> {
        self.rows.view_at(index)
    }

    /// Flat visual index for a source byte offset.
    pub fn visual_for_offset(&self, offset: usize) -> usize {
        let row = self.row_for_offset(offset);
        let info = self.rows.view_at(row);
        let local = offset.clamp(info.source_start(), info.source_end()) - info.source_start();
        info.visual_start() + info.line_for_local(local)
    }

    /// Number of rendered source lines.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Index of the row containing a source byte offset.
    pub fn row_for_offset(&self, offset: usize) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let offset = offset.min(self.source_len);
        self.rows.row_for_offset(offset)
    }

    /// Row index and visual column for a source byte offset.
    pub fn row_col_for_offset(&self, offset: usize) -> (usize, f32) {
        let row = self.row_for_offset(offset);
        let info = self.rows.view_at(row);
        let local = offset.clamp(info.source_start(), info.source_end()) - info.source_start();
        (row, info.column_at_local(local))
    }

    /// Source byte offset for a row and raw column (first visual line).
    pub fn offset_for_row_col(&self, row: usize, column: f32) -> usize {
        let row = row.min(self.rows.len().saturating_sub(1));
        let info = self.rows.view_at(row);
        let local = info.local_at_column(column);
        info.source_offset(local)
    }

    /// Source byte offset for a column inside one visual line.
    pub fn offset_for_line_col(&self, row: usize, line: usize, column: f32) -> usize {
        let Some(info) = self.rows.get(row) else {
            return 0;
        };
        let local = info.local_at_column_in_line(line, column);
        info.source_offset(local)
    }

    /// Source byte offset for an x coordinate inside one visual line.
    pub fn offset_for_line_visible_x(
        &self,
        row: usize,
        line: usize,
        x: f32,
        visible_markers: &[Range<usize>],
    ) -> usize {
        let Some(info) = self.rows.get(row) else {
            return 0;
        };
        let local = info.local_at_x_in_line_visible(x, line, visible_markers);
        info.source_offset(local)
    }

    /// Source byte offset for an x coordinate inside one visual line using the
    /// painted syntax spans for a plain Source row.
    pub fn offset_for_line_visible_x_with_syntax(
        &self,
        row: usize,
        line: usize,
        x: f32,
        visible_markers: &[Range<usize>],
        syntax_segments: &[SyntaxSegment],
    ) -> usize {
        let Some(info) = self.rows.get(row) else {
            return 0;
        };
        let local =
            info.local_at_x_in_line_visible_with_syntax(x, line, visible_markers, syntax_segments);
        info.source_offset(local)
    }

    /// Source byte offset for a row-local x coordinate (first visual line).
    pub fn offset_for_row_x(&self, row: usize, x: f32) -> usize {
        let row = row.min(self.rows.len().saturating_sub(1));
        let info = self.rows.view_at(row);
        let column = if info.char_width() <= f32::EPSILON {
            0.0
        } else {
            ((x - info.content_x) / info.char_width()).max(0.0)
        };
        info.source_offset(info.local_at_column(column))
    }

    /// Caret row, visual line, local offset and in-line column for an offset.
    pub fn caret_position(&self, offset: usize) -> Option<CaretPosition> {
        if self.rows.is_empty() {
            return None;
        }
        let row = self.row_for_offset(offset);
        let info = self.rows.view_at(row);
        let local = offset.clamp(info.source_start(), info.source_end()) - info.source_start();
        let line = info.line_for_local(local);
        Some(CaretPosition {
            row,
            line,
            local,
            column: info.column_in_line(local),
        })
    }

    /// Caret geometry for a source byte offset.
    pub fn caret(&self, offset: usize) -> Caret {
        let position = self.caret_position(offset).unwrap_or(CaretPosition {
            row: 0,
            line: 0,
            local: 0,
            column: 0.0,
        });
        let info = self.rows.view_at(position.row);
        let caret_height = info.font_size * 1.2;
        Caret {
            row: position.row,
            line: position.line,
            visual: info.visual_start() + position.line,
            x: info.content_x + position.column * info.char_width(),
            y: info.top()
                + position.line as f32 * info.line_height
                + (info.line_height - caret_height) * 0.5,
            height: caret_height,
            column: position.column,
        }
    }

    /// Source offset nearest to a content-space point.
    pub fn hit_test(&self, x: f32, y: f32) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let row = self
            .rows
            .partition_point(|info| info.top() + info.height <= y)
            .min(self.rows.len() - 1);
        let info = self.rows.view_at(row);
        let line = if info.line_height <= f32::EPSILON {
            0
        } else {
            (((y - info.top()).max(0.0) / info.line_height).floor() as usize)
                .min(info.line_count().saturating_sub(1))
        };
        let local = info.local_at_column_in_line(line, (x - info.content_x) / info.char_width());
        info.source_offset(local)
    }

    /// Selection highlight geometry for one row, relative to the content area.
    ///
    /// Returns `None` when the selection does not cover any character in this
    /// row. A selection that covers the newline after the row highlights the
    /// row's full width.
    pub fn selection_for_row(&self, row: usize, selection: &Range<usize>) -> Option<(f32, f32)> {
        self.selection_for_row_with_markers(row, selection, true)
    }

    /// Selection geometry using the same marker visibility as the row.
    pub fn selection_for_row_with_markers(
        &self,
        row: usize,
        selection: &Range<usize>,
        hide_markers: bool,
    ) -> Option<(f32, f32)> {
        let info = self.rows.get(row)?;
        if selection.is_empty() {
            return None;
        }
        let start = selection.start.max(info.source_start());
        let end = selection.end.min(info.source_end());
        if start >= end {
            return None;
        }
        let x1 = info.display_x_at_source(start, hide_markers);
        let x2 = info.display_x_at_source(end, hide_markers);
        (x2 > x1).then_some((x1, x2))
    }

    /// Selection geometry with partial marker visibility.
    pub fn selection_for_row_visible(
        &self,
        row: usize,
        selection: &Range<usize>,
        visible_markers: &[Range<usize>],
    ) -> Option<(f32, f32)> {
        let info = self.rows.get(row)?;
        if selection.is_empty() {
            return None;
        }
        let start = selection.start.max(info.source_start());
        let end = selection.end.min(info.source_end());
        if start >= end {
            return None;
        }
        let x1 = info.x_at_source_visible(start, visible_markers);
        let x2 = info.x_at_source_visible(end, visible_markers);
        (x2 > x1).then_some((x1, x2))
    }

    /// Selection segment for one visual line of a source row.
    ///
    /// The UI requests one visual line at a time from the lazy row model, so
    /// wrapped rows with many thousands of visual lines must not recompute the
    /// whole row's segments for every visible line.
    pub fn selection_segment_for_line_visible_with_syntax(
        &self,
        row: usize,
        line: usize,
        selection: &Range<usize>,
        visible_markers: &[Range<usize>],
        syntax_segments: &[SyntaxSegment],
    ) -> Option<SelectionSegment> {
        let info = self.rows.get(row)?;
        if selection.is_empty() {
            return None;
        }
        let start = selection
            .start
            .clamp(info.source_start(), info.source_end())
            - info.source_start();
        let end = selection.end.clamp(info.source_start(), info.source_end()) - info.source_start();
        if start >= end {
            return None;
        }
        let visual = info.visual_line(line);
        let line_start = start.max(visual.start);
        let line_end = end.min(visual.end);
        if line_start >= line_end {
            return None;
        }
        let x1 = info.x_at_local_in_line_visible_with_syntax(
            line_start,
            line,
            visible_markers,
            syntax_segments,
        );
        let x2 = info.x_at_local_in_line_visible_with_syntax(
            line_end,
            line,
            visible_markers,
            syntax_segments,
        );
        (x2 > x1).then_some(SelectionSegment { line, x1, x2 })
    }

    /// Selection segments on each visual line of a source row.
    pub fn selection_segments_for_row_visible(
        &self,
        row: usize,
        selection: &Range<usize>,
        visible_markers: &[Range<usize>],
    ) -> Vec<SelectionSegment> {
        self.selection_segments_for_row_visible_with_syntax(row, selection, visible_markers, &[])
    }

    /// Selection segments on each visual line using the painted syntax spans
    /// for a plain Source row, so the highlight rectangle matches the rounded
    /// per-span text widths exactly.
    pub fn selection_segments_for_row_visible_with_syntax(
        &self,
        row: usize,
        selection: &Range<usize>,
        visible_markers: &[Range<usize>],
        syntax_segments: &[SyntaxSegment],
    ) -> Vec<SelectionSegment> {
        let Some(info) = self.rows.get(row) else {
            return Vec::new();
        };
        if selection.is_empty() {
            return Vec::new();
        }
        // The selection is global, while visual lines and the x helpers below
        // are row-local. Convert once; comparing global offsets with
        // row-local line bounds skipped every row after the first one.
        let start = selection
            .start
            .clamp(info.source_start(), info.source_end())
            - info.source_start();
        let end = selection.end.clamp(info.source_start(), info.source_end()) - info.source_start();
        if start >= end {
            return Vec::new();
        }
        let mut segments = Vec::new();
        for (line, visual) in info.visual_lines.iter().enumerate() {
            let line_start = start.max(visual.start);
            let line_end = end.min(visual.end);
            if line_start >= line_end {
                continue;
            }
            let x1 = info.x_at_local_in_line_visible_with_syntax(
                line_start,
                line,
                visible_markers,
                syntax_segments,
            );
            let x2 = info.x_at_local_in_line_visible_with_syntax(
                line_end,
                line,
                visible_markers,
                syntax_segments,
            );
            if x2 > x1 {
                segments.push(SelectionSegment { line, x1, x2 });
            }
        }
        segments
    }

    /// Inclusive visual-line range touched by a selection.
    pub fn selection_visual_range(
        &self,
        selection: &Range<usize>,
    ) -> Option<RangeInclusive<usize>> {
        if selection.is_empty() || self.rows.is_empty() {
            return None;
        }
        let first = self.visual_for_offset(selection.start);
        let last = self.visual_for_offset(selection.end.saturating_sub(1));
        Some(first..=last.max(first))
    }

    /// Inclusive row range touched by a selection (used to update only those
    /// Slint rows when the selection changes).
    pub fn selection_row_range(&self, selection: &Range<usize>) -> Option<RangeInclusive<usize>> {
        if selection.is_empty() || self.rows.is_empty() {
            return None;
        }
        let first = self.row_for_offset(selection.start);
        let last_offset = selection.end.saturating_sub(1);
        let last = self.row_for_offset(last_offset);
        Some(first..=last.max(first))
    }

    /// Rows intersecting a content-space viewport, used by performance tests
    /// and future custom scrolling.
    pub fn visible_rows(&self, scroll_y: f32, viewport_height: f32) -> Range<usize> {
        if self.rows.is_empty() {
            return 0..0;
        }
        let top = scroll_y.max(0.0);
        let bottom = top + viewport_height.max(1.0);
        let first = self
            .rows
            .partition_point(|row| row.top() + row.height <= top)
            .min(self.rows.len());
        let last = self
            .rows
            .partition_point(|row| row.top() < bottom)
            .min(self.rows.len());
        first..last.max(first)
    }

    /// First row that should sit at the viewport top when `row` is requested
    /// with at most `context` pixels of preceding rows.
    ///
    /// The Slint `ListView` anchors variable-height rows at an offset derived
    /// from the average visible row height. Choosing the anchor from the real
    /// row heights keeps the requested context stable instead of drifting by
    /// one or two rows when headings are mixed with body text.
    pub fn anchor_row_for_context(&self, row: usize, context: f32) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let row = row.min(self.rows.len() - 1);
        let mut anchor = row;
        let mut above = 0.0;
        while anchor > 0 {
            let height = self.rows[anchor - 1].height;
            if above + height > context {
                break;
            }
            above += height;
            anchor -= 1;
        }
        anchor
    }

    /// Visual line at a content-space y coordinate.
    ///
    /// `content-y` uses the real row heights (headings/code/wrapped lines), so
    /// scroll anchoring can map a viewport top to an exact source line without
    /// the `ListView` average-height approximation.
    pub fn visual_at_content_y(&self, y: f32) -> Option<(usize, usize)> {
        if self.rows.is_empty() {
            return None;
        }
        let y = if y.is_finite() { y.max(0.0) } else { 0.0 };
        let row = self
            .rows
            .partition_point(|row| row.top() + row.height <= y)
            .min(self.rows.len() - 1);
        let info = self.rows.view_at(row);
        let line = if info.line_height > f32::EPSILON {
            (((y - info.top()).max(0.0) / info.line_height).floor() as usize)
                .min(info.line_count().saturating_sub(1))
        } else {
            0
        };
        Some((row, line))
    }

    /// Content-space top of one visual line.
    pub fn visual_top(&self, row: usize, line: usize) -> f32 {
        self.rows.get(row).map_or(0.0, |info| {
            info.top() + info.line_height * line.min(info.line_count().saturating_sub(1)) as f32
        })
    }

    /// Visual line under a drag offset measured from `visual`'s top.
    ///
    /// Mouse drag events are delivered to the row where the press started, so
    /// the bridge reports a y offset relative to that visual line. The offset
    /// is added to the line's real layout top and resolved through
    /// [`Self::visual_at_content_y`]: relative offsets match the real row
    /// heights even though the `ListView` paints rows in its average-height
    /// virtual content space.
    pub fn visual_for_drag(&self, visual: usize, y: f32) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let visual = visual.min(self.visual_line_count().saturating_sub(1));
        let Some((row, line)) = self.row_for_visual(visual) else {
            return 0;
        };
        let Some((row, line)) = self.visual_at_content_y(self.visual_top(row, line) + y) else {
            return 0;
        };
        self.rows.visual_start_at(row) + line
    }

    /// Visual line at a y offset below the current viewport top.
    ///
    /// The UI reports the first laid-out visual line and how much of it is
    /// scrolled above the viewport. Mapping through those real coordinates
    /// keeps a drag correct after the pressed row was recycled and its
    /// row-relative mouse offset is no longer available. A viewport top or
    /// target in the UI-only scroll-past-end tail resolves to the document
    /// end (one past the last visual line), matching a direct click there.
    pub fn visual_at_viewport_y(
        &self,
        first_visual: usize,
        first_offset: f32,
        y: f32,
    ) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        let last = self.visual_line_count().checked_sub(1)?;
        if first_visual > last {
            return Some(last + 1);
        }
        let (row, line) = self.row_for_visual(first_visual)?;
        let offset = if first_offset.is_finite() {
            first_offset.max(0.0)
        } else {
            0.0
        };
        let viewport_y = if y.is_finite() { y.max(0.0) } else { 0.0 };
        let target = self.visual_top(row, line) + offset + viewport_y;
        if target >= self.total_height {
            return Some(last + 1);
        }
        let (row, line) = self.visual_at_content_y(target)?;
        Some(self.rows.visual_start_at(row) + line)
    }

    /// First flat visual line that should sit at the viewport top when
    /// `visual` is requested with at most `context` pixels of preceding lines.
    pub fn anchor_visual_for_context(&self, visual: usize, context: f32) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let visual = visual.min(self.visual_line_count().saturating_sub(1));
        let mut anchor = visual;
        let mut above = 0.0;
        while anchor > 0 {
            let height = self
                .row_for_visual(anchor - 1)
                .map_or(0.0, |(row, _)| self.rows.view_at(row).line_height);
            if above + height > context {
                break;
            }
            above += height;
            anchor -= 1;
        }
        anchor
    }
}
