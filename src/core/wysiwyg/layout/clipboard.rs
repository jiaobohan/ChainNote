//! Readonly ranges and visible/Markdown text extraction.

use super::*;

impl WysiwygLayout {
    /// Read-only source ranges, merged across adjacent rows.
    ///
    /// The controller caches this per revision so formatting/link commands do
    /// not need to rebuild the whole layout just to reject table/front matter
    /// placeholder rows.
    pub fn readonly_ranges(&self) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for row in self.rows.iter() {
            let row_start = row.source_start();
            let row_end = row.source_end();
            if row.table.is_some() {
                let Some(info) = row.table.as_ref() else {
                    continue;
                };
                let Some(table_row) = info.grid.rows.get(info.row) else {
                    push_readonly_range(&mut ranges, row_start..row_end.saturating_add(1));
                    continue;
                };
                if table_row.kind == TableRowKind::Delimiter {
                    push_readonly_range(&mut ranges, row_start..row_end.saturating_add(1));
                    continue;
                }
                let mut cursor = row_start;
                for cell in &table_row.cells {
                    // Padding stays editable so a caret after a typed trailing
                    // space can delete/format that space; pipes and prefixes
                    // remain read-only table chrome.
                    let start = cell.range.start.clamp(row_start, row_end);
                    let end = cell.range.end.clamp(row_start, row_end);
                    if cursor < start {
                        push_readonly_range(&mut ranges, cursor..start);
                    }
                    cursor = cursor.max(end);
                }
                if cursor <= row_end {
                    push_readonly_range(&mut ranges, cursor..row_end.saturating_add(1));
                }
                continue;
            }
            if row.readonly {
                push_readonly_range(&mut ranges, row_start..row_end.saturating_add(1));
            }
        }
        // Prefix ranges were prepended out of row order; merge them with the
        // row ranges so controllers see one sorted list.
        ranges.sort_by_key(|range| (range.start, range.end));
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
        for range in ranges {
            push_readonly_range(&mut merged, range);
        }
        merged
    }

    /// Plain text that is actually painted for a source selection.
    ///
    /// Markdown syntax spans are omitted regardless of whether the caret is
    /// currently revealing them on the active row. Table rows contribute the
    /// painted cell text, tab-separated with the delimiter row omitted, so
    /// “copy as plain text” matches what the grid shows. Read-only placeholder
    /// rows have one non-marker span, so their raw source text is preserved.
    /// Source mode keeps its own exact-source clipboard path.
    pub fn visible_text_for_range(&self, source: &str, selection: &Range<usize>) -> String {
        let start = selection.start.min(selection.end).min(self.source_len);
        let end = selection.end.max(selection.start).min(self.source_len);
        if start >= end || self.rows.is_empty() {
            return String::new();
        }
        let first = self.row_for_offset(start);
        let last = self.row_for_offset(end.saturating_sub(1));
        let mut output = String::new();
        for index in first..=last {
            let row = self.rows.view_at(index);
            let row_start = row.source_start();
            let row_end = row.source_end();
            // The delimiter row has no painted cell content, so plain text
            // skips it instead of emitting a row of `---` or a blank line.
            if row
                .table
                .as_ref()
                .is_some_and(|info| info.kind() == TableRowKind::Delimiter)
            {
                continue;
            }
            let local_start = start.saturating_sub(row_start).min(row.text.len());
            let local_end = end
                .min(row_end)
                .saturating_sub(row_start)
                .min(row.text.len());
            if local_start < local_end {
                if row.table.is_some() {
                    row.push_table_visible_text(&mut output, local_start..local_end);
                } else {
                    row.push_visible_text(&mut output, local_start..local_end);
                }
            }
            // Preserve selected newlines between source rows. A selection that
            // ends exactly at the row end does not include its newline.
            if end > row_end && source.as_bytes().get(row_end) == Some(&b'\n') {
                output.push('\n');
            }
        }
        output
    }

    /// Markdown source for a clipboard selection.
    ///
    /// Unlike [`Self::visible_text_for_range`], this keeps the source bytes and
    /// every syntax marker. Inline constructs whose visible content is fully
    /// selected are completed to their full source range, so copying rendered
    /// `**bold**`, `` `code` `` or `[link](url)` produces balanced Markdown
    /// without pulling in the delimiters of an adjacent run. Block prefixes
    /// (heading/list/quote/task) are never added: copying `title` from
    /// `# title` yields `title`, not a second heading. Partial selections keep
    /// their exact source substring, and table rows keep the existing
    /// raw-source copy path. A hidden `\` before the first selected ASCII
    /// punctuation is included so escaped literals stay literal when pasted.
    pub fn markdown_text_for_range(&self, source: &str, selection: &Range<usize>) -> String {
        let start = selection.start.min(selection.end).min(self.source_len);
        let end = selection.end.max(selection.start).min(self.source_len);
        if start >= end || self.rows.is_empty() {
            return String::new();
        }
        let (start, end) = self.clipboard_bounds(source, start, end);
        source.get(start..end).unwrap_or_default().to_owned()
    }

    /// Complete selected inline constructs without swallowing neighbour markers.
    ///
    /// A construct may only grow the selection when all of its painted content
    /// is already selected; otherwise a partial selection would gain the
    /// opener/closer of a run the user did not copy. Selections without a
    /// styled boundary and whole-row/full-document selections skip the extra
    /// parse; a hidden escape before the first selected punctuation is still
    /// added by [`clipboard_escape_start`].
    pub(crate) fn clipboard_bounds(
        &self,
        source: &str,
        start: usize,
        end: usize,
    ) -> (usize, usize) {
        let first = self.row_for_offset(start);
        let last = self.row_for_offset(end.saturating_sub(1));
        let start_row = self.rows.view_at(first);
        let end_row = self.rows.view_at(last);
        if start_row.table.is_some() || end_row.table.is_some() {
            return (start, end);
        }
        let mut bounds = (
            clipboard_escape_start(&start_row, start_row.source_start(), start),
            clipboard_escape_end(&end_row, end_row.source_start(), end),
        );
        let start_local = start.saturating_sub(start_row.source_start());
        let end_local = end.saturating_sub(end_row.source_start());
        // A partial boundary keeps the exact selected bytes instead of adding
        // one side of a marker pair.
        if !clipboard_boundary_is_span_boundary(&start_row, start_local)
            || !clipboard_boundary_is_span_boundary(&end_row, end_local)
        {
            return bounds;
        }
        // Whole rows already include every marker in the raw source range.
        if start <= start_row.source_start() && end >= end_row.source_end() {
            return (start, end);
        }
        let start_styled = clipboard_span_at_or_after(&start_row, start_local)
            .is_some_and(style_span_has_inline_style);
        let end_styled = clipboard_span_at_or_before(&end_row, end_local)
            .is_some_and(style_span_has_inline_style);
        if !start_styled && !end_styled {
            return bounds;
        }
        let constructs =
            crate::core::markdown::inline_construct_ranges(source, &(bounds.0..bounds.1));
        loop {
            let (current_start, current_end) = bounds;
            let mut expanded = false;
            for construct in &constructs {
                if construct.end <= current_start || construct.start >= current_end {
                    continue;
                }
                if construct.start >= current_start && construct.end <= current_end {
                    continue;
                }
                if !self.construct_content_selected(construct, current_start, current_end) {
                    continue;
                }
                bounds = (
                    current_start.min(construct.start),
                    current_end.max(construct.end),
                );
                expanded = true;
            }
            if !expanded {
                break;
            }
        }
        bounds
    }

    /// Source range to remove for a cut of the current selection.
    ///
    /// Copying includes the hidden backslash that escapes the first selected
    /// character, so cut must remove it too; otherwise the document keeps a
    /// stray backslash that changes the following punctuation.
    pub fn cut_range(&self, selection: &Range<usize>) -> Range<usize> {
        let start = selection.start.min(selection.end).min(self.source_len);
        let end = selection.end.max(selection.start).min(self.source_len);
        if start >= end || self.rows.is_empty() {
            return start..end;
        }
        let row = self.rows.view_at(self.row_for_offset(start));
        let end_row = self
            .rows
            .view_at(self.row_for_offset(end.saturating_sub(1)));
        if row.table.is_some() || end_row.table.is_some() {
            return start..end;
        }
        clipboard_escape_start(&row, row.source_start(), start)
            ..clipboard_escape_end(&end_row, end_row.source_start(), end)
    }

    /// Whether every painted span inside an inline construct is selected.
    ///
    /// Empty constructs and constructs in table rows are never completed: the
    /// former have no user-selected content, the latter keep the table's raw
    /// source copy path.
    pub(crate) fn construct_content_selected(
        &self,
        construct: &Range<usize>,
        start: usize,
        end: usize,
    ) -> bool {
        let first = self.row_for_offset(construct.start);
        let last = self.row_for_offset(construct.end.saturating_sub(1));
        let mut has_content = false;
        for row in self.rows.iter_range(first..last + 1) {
            if row.table.is_some() {
                return false;
            }
            for span in row.spans.iter().filter(|span| !span.marker) {
                let span_start = row.source_start() + span.range.start;
                let span_end = row.source_start() + span.range.end;
                if span_end <= construct.start || span_start >= construct.end {
                    continue;
                }
                has_content = true;
                if span_start < start || span_end > end {
                    return false;
                }
            }
        }
        has_content
    }
}
