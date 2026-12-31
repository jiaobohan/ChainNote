//! Local layout edits and analysis edit windows.

use super::*;
/// A source row's updated geometry after an in-place local edit.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutEdit {
    /// Index of the edited source row in [`WysiwygLayout::rows`].
    pub row: usize,
    /// First visual line index of the edited row.
    pub visual: usize,
    pub old_visual_count: usize,
    pub new_visual_count: usize,
    pub old_height: f32,
    pub new_height: f32,
    pub byte_delta: isize,
    /// Source-row range refreshed by a table cell edit: every physical row of
    /// the table plus the blank add-row line after it, when present.
    pub table_rows: Option<Range<usize>>,
    /// Visual line index/count inserted by a newline split. The inserted
    /// block starts after the first half's wrapped lines, which is not
    /// necessarily `visual + old_visual_count`.
    pub inserted_visual: Option<(usize, usize)>,
    /// Whether table metadata, table indices or table read-only ranges changed.
    ///
    /// The bridge refreshes its cached read-only ranges and per-table scroll
    /// offsets instead of only shifting offsets by `byte_delta`.
    pub tables_changed: bool,
}
impl LayoutEdit {
    /// Change in the edited row's visual-line count.
    pub fn visual_delta(self) -> isize {
        self.new_visual_count as isize - self.old_visual_count as isize
    }
}
/// Old source window and replacement source for an analysis cache update.
#[derive(Debug, Clone)]
pub struct AnalysisEditWindow {
    pub start: usize,
    pub old_len: usize,
    pub new_source: String,
}

impl WysiwygLayout {
    /// Apply one text edit in place.
    ///
    /// The per-keystroke fast path updates the edited row's text, spans,
    /// wrapping and the following rows' source offsets without re-parsing
    /// Markdown or rebuilding every row. Plain table cells, blank first
    /// characters, single-span replacements and one plain newline have
    /// dedicated branches. When those reject a structural edit, the
    /// block-level path re-parses only the touched top-level leaf block(s)
    /// (paragraph, heading, rule or image) and splices their rows into the
    /// layout. Anything that needs a full-document parse (containers, tables,
    /// front matter, reference/footnote definitions, cross-boundary edits)
    /// returns `None` so the caller can fall back to a full rebuild.
    pub fn apply_local_edit(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) -> Option<LayoutEdit> {
        self.apply_local_edit_inner(range, replacement, false)
    }

    /// Apply one temporary IME-preview edit in place.
    ///
    /// This is the same fast path as [`Self::apply_local_edit`] but also
    /// accepts the empty toolbar formatting placeholders (`****`, `~~~~`,
    /// `**`, `` `` ``). Their marker-only rows cannot be updated by the real
    /// edit path because the controller must reparse after commit; the preview
    /// only needs stable geometry, and keeping it inline lets the closing
    /// markers move with the composition instead of being covered by the
    /// overlay fallback.
    pub fn apply_local_preedit(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) -> Option<LayoutEdit> {
        self.apply_local_edit_inner(range, replacement, true)
    }

    /// Source window touched by an edit for the incremental analysis cache.
    ///
    /// The window is the same blank-line bounded block window used by the
    /// block-level layout path, extended with the trailing newline separator
    /// when one follows the window so its standalone parse yields the same
    /// block ranges as the full document. Oversized windows or edits that touch
    /// the window separator return `None` so the caller can drop the cache and
    /// fall back to a full analysis.
    pub fn analysis_edit_window(
        &self,
        range: &Range<usize>,
        replacement: &str,
    ) -> Option<AnalysisEditWindow> {
        const ANALYSIS_WINDOW_MAX_ROWS: usize = 2048;
        const ANALYSIS_WINDOW_MAX_BYTES: usize = 64 * 1024;
        if self.rows.is_empty() || range.start > range.end || range.end > self.source_len {
            return None;
        }
        let (first, mut last) = self.incremental_window_rows(range)?;
        let window_start = self.rows.source_start_at(first);
        let window_end = self.rows.source_end_at(last);
        if range.start < window_start || range.end > window_end {
            return None;
        }
        // Include the trailing blank separator rows so the standalone parse
        // yields the same block ranges as the full document (container ranges
        // can end at the following block start).
        while last + 1 < self.rows.len() && self.window_blank(last + 1) {
            last += 1;
        }
        if last - first + 1 > ANALYSIS_WINDOW_MAX_ROWS
            || self.rows.source_end_at(last).saturating_sub(window_start)
                > ANALYSIS_WINDOW_MAX_BYTES
        {
            return None;
        }
        let mut old_source = window_row_source(&self.rows, first..last + 1);
        if last + 1 < self.rows.len() {
            old_source.push('\n');
        }
        let local_start = range.start - window_start;
        let local_end = range.end - window_start;
        if !old_source.is_char_boundary(local_start) || !old_source.is_char_boundary(local_end) {
            return None;
        }
        let old_len = old_source.len();
        let mut new_source = old_source;
        new_source.replace_range(local_start..local_end, replacement);
        Some(AnalysisEditWindow {
            start: window_start,
            old_len,
            new_source,
        })
    }

    pub(crate) fn apply_local_edit_inner(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        preedit: bool,
    ) -> Option<LayoutEdit> {
        if self.rows.is_empty() || range.start > range.end || range.end > self.source_len {
            return None;
        }
        if range.is_empty() && replacement.is_empty() {
            return None;
        }
        // Real edits in a document with rendered diagrams always rebuild the
        // layout: the incremental paths do not maintain diagram block parsing
        // or card geometry. Temporary IME previews stay local on every row
        // outside the fences so pinyin keeps its inline body layout instead of
        // covering following text; they shift the diagram source ranges with
        // the preview bytes and are reversed before commit. Preview newlines
        // would change row indices, so those still fall back to the overlay.
        if !self.diagrams.is_empty() && (!preedit || replacement.contains('\n')) {
            return None;
        }
        if replacement.contains(['\r', '\u{2028}', '\u{2029}'])
            || replacement
                .chars()
                .any(|character| character.is_control() && character != '\t' && character != '\n')
        {
            return None;
        }
        // A fast edit can rebuild one row or a bounded block window. An
        // existing marker selection is only safe to drop here when every
        // selected byte stays in the edited row; otherwise fall back to the
        // full rebuild so other selected rows never keep stale marker wrap.
        let previous_selection = if self.marker_selection.start < self.marker_selection.end {
            if self.rows.is_empty() {
                0..0
            } else {
                let edit_row = self.rows.row_for_offset(range.start.min(self.source_len));
                let first = self
                    .rows
                    .row_for_offset(self.marker_selection.start.min(self.source_len));
                let last = self.rows.row_for_offset(
                    self.marker_selection
                        .end
                        .saturating_sub(1)
                        .min(self.source_len),
                );
                if first != edit_row || last != edit_row {
                    return None;
                }
                std::mem::replace(&mut self.marker_selection, 0..0)
            }
        } else {
            0..0
        };
        let edit =
            if let Some(edit) = self.apply_local_fast_edit(range.clone(), replacement, preedit) {
                Some(edit)
            } else if preedit {
                None
            } else {
                self.apply_block_reparse_edit(range, replacement)
            };
        if edit.is_none() {
            self.marker_selection = previous_selection;
        }
        edit
    }

    pub(crate) fn apply_local_fast_edit(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        preedit: bool,
    ) -> Option<LayoutEdit> {
        if self.rows.is_empty() || range.start > range.end || range.end > self.source_len {
            return None;
        }
        if range.is_empty() && replacement.is_empty() {
            return None;
        }
        if replacement.contains(['\r', '\u{2028}', '\u{2029}'])
            || replacement
                .chars()
                .any(|character| character.is_control() && character != '\t' && character != '\n')
        {
            return None;
        }
        if replacement.contains('\n') {
            return self.apply_local_newline(range, replacement);
        }

        let row_index = self.row_for_offset(range.start);
        let row = self.rows.get(row_index)?;
        if range.start < row.source_start() || range.end > row.source_end() {
            return None;
        }
        if row.kind == RowKind::Table {
            return self.apply_local_table_edit(row_index, range, replacement);
        }
        let marker_local = range.start.saturating_sub(row.source_start())
            ..range.end.saturating_sub(row.source_start());
        // Empty toolbar formatting placeholders (`****`, `~~~~`, `**`, `` `` ``)
        // are marker-only/plain rows. Previewing an IME composition inside them
        // must stay inline so the closing markers remain visible instead of
        // being covered by the fallback overlay.
        let empty_marker_insert = empty_marker_pair_insert(&row, &marker_local, replacement);
        if !preedit && empty_marker_insert.is_some() {
            // A real edit inside an empty toolbar placeholder must reparse so
            // e.g. `- ~~~~` becomes a list item with a strike run instead of
            // staying a code-block row.
            return None;
        }
        let empty_marker_spans = preedit
            .then(|| {
                empty_marker_insert.or_else(|| {
                    replacement
                        .is_empty()
                        .then(|| empty_marker_pair_removal(&row, &marker_local))
                        .flatten()
                })
            })
            .flatten();
        // `[label]: destination` hides the suffix as a marker while the row is
        // inactive. Editing the destination is still a plain text edit; keep it
        // off the full-rebuild path instead of letting the generic marker rules
        // reject it.
        let definition_marker_edit = (row.kind == RowKind::ReferenceDefinition)
            .then(|| {
                plan_definition_marker_edit(&row.spans, marker_local.clone(), replacement.len())
            })
            .flatten();
        // Fence delimiter edits can add, remove or change a block's info string;
        // let the block reparse path refresh content-row syntax metadata instead
        // of keeping stale language flags on a fast local edit. Temporary IME
        // placeholder previews (for example typing inside `~~~~`) stay inline.
        if row.is_code_fence() && empty_marker_spans.is_none() {
            return None;
        }
        // Rich rows treat Markdown markers as structural. Plain Source rows
        // accept every printable character so typing `#`, `*` or `|` stays on
        // the incremental path instead of rebuilding a large document.
        if !row.plain && !replacement.is_empty() && !replacement.chars().all(is_plain_insert_char) {
            return None;
        }
        if row.readonly
            || row.setext_underline
            || (empty_marker_spans.is_none()
                && matches!(
                    row.kind,
                    RowKind::Rule | RowKind::Image | RowKind::FrontMatter
                ))
        {
            return None;
        }
        // A blank row accepts its first plain character; the row then becomes
        // an ordinary paragraph. Later marker characters still take the full
        // path through `block_prefix_changed`.
        let blank_first = row.kind == RowKind::Blank
            && row.text.is_empty()
            && row.table_after.is_none()
            && (row_index == 0 || {
                let previous = self.rows.view_at(row_index - 1);
                previous.list_depth == 0
                    && previous.quote_depth == 0
                    && !matches!(
                        previous.kind,
                        RowKind::List | RowKind::ListItem | RowKind::BlockQuote
                    )
            })
            && range.is_empty()
            && range.start == row.source_start()
            && !replacement.is_empty();
        // A blank row otherwise accepts its first plain character locally, but
        // a pasted image block needs the parser's image metadata; let the full
        // rebuild decide instead of leaving a plain paragraph behind.
        if blank_first && replacement.contains("![") {
            return None;
        }
        if row.kind == RowKind::Blank && !blank_first {
            return None;
        }
        if !row.plain && !blank_first && (row.text.is_empty() || row.text.trim().is_empty()) {
            return None;
        }

        let local = range.start - row.source_start()..range.end - row.source_start();
        if local.start > row.text.len()
            || local.end > row.text.len()
            || !row.text.is_char_boundary(local.start)
            || !row.text.is_char_boundary(local.end)
        {
            return None;
        }
        // Editing indentation in a code line can turn indented code into a
        // paragraph. Edits at or after the leading whitespace stay local.
        if row.kind == RowKind::CodeBlock {
            let indent = row.text.len() - row.text.trim_start_matches([' ', '\t']).len();
            if local.start < indent || (replacement.is_empty() && local.end <= indent) {
                return None;
            }
        }

        let mut new_text = row.text.clone();
        new_text.replace_range(local.clone(), replacement);
        if !preedit
            && row.kind == RowKind::CodeBlock
            && (fence_opening_line(&row.text).is_some() || fence_opening_line(&new_text).is_some())
        {
            return None;
        }
        // An empty ATX heading reveals its `#` markers (see
        // `unmark_empty_heading_markers`). Adding or removing all visible
        // content flips that marker visibility, so let the full parser rebuild
        // the span classes instead of leaking a visible `#` into a rendered
        // heading (or hiding the only content when it becomes empty again).
        if !row.plain
            && is_empty_atx_heading(&row.text, row.kind)
                != is_empty_atx_heading(&new_text, row.kind)
        {
            return None;
        }
        let whole_plain = single_plain_span_covers(&row);
        let replaced = !local.is_empty() && !replacement.is_empty();
        let emptied = !row.plain && new_text.is_empty();
        if emptied {
            // Only a top-level plain paragraph may become a blank row. List,
            // quote and table context must go through the full parser.
            if row.kind != RowKind::Paragraph
                || row.quote_depth != 0
                || row.list_depth != 0
                || !whole_plain
                || (row_index > 0 && {
                    let previous = self.rows.view_at(row_index - 1);
                    previous.table.is_some()
                        || previous.list_depth > 0
                        || previous.quote_depth > 0
                        || matches!(
                            previous.kind,
                            RowKind::List | RowKind::ListItem | RowKind::BlockQuote
                        )
                })
            {
                return None;
            }
        } else if empty_marker_spans.is_none()
            && !row.plain
            && !blank_first
            && block_prefix_changed(&row.text, &new_text, row.kind)
        {
            return None;
        }
        if !preedit
            && empty_marker_spans.is_none()
            && !row.plain
            && !blank_first
            && inline_edit_needs_reparse(&row, &local, replacement, &new_text)
        {
            return None;
        }
        if blank_first
            && (new_text.trim().is_empty()
                || new_text.starts_with([' ', '\t'])
                || content_block_prefix(&new_text) != RowKind::Paragraph)
        {
            return None;
        }
        if !preedit && !row.plain && replaced && !whole_plain && definition_marker_edit.is_none() {
            // A replacement inside one styled run keeps that run's style;
            // replacing across runs or markers needs the full parser.
            let inside_one = row.spans.iter().any(|span| {
                !span.marker && span.range.start <= local.start && local.end <= span.range.end
            });
            if !inside_one {
                return None;
            }
        }

        let new_kind = if blank_first {
            RowKind::Paragraph
        } else if emptied {
            RowKind::Blank
        } else {
            row.kind
        };
        let new_spans = if let Some(spans) = definition_marker_edit {
            spans
        } else if let Some(spans) = empty_marker_spans {
            spans
        } else if row.plain
            || blank_first
            || emptied
            || (new_kind == RowKind::Paragraph && whole_plain)
        {
            plain_spans(&new_text)
        } else if replacement.is_empty() {
            if preedit {
                plan_preedit_delete_spans(&row.spans, local.clone())?
            } else {
                plan_delete_spans(&row.spans, local.clone())?
            }
        } else if replaced {
            if preedit {
                plan_preedit_replace_spans(&row.spans, local.clone(), replacement.len())?
            } else {
                plan_replace_spans(&row.spans, local.clone(), replacement.len())?
            }
        } else if preedit {
            plan_preedit_insert_spans(&row, local.start, replacement.len())?
        } else {
            plan_insert_spans(&row.spans, local.start, replacement.len())?
        };
        debug_assert!(spans_cover_text(&new_spans, new_text.len()));

        let old_visual_count = row.line_count();
        let old_height = row.height;
        let old_row_width = row_right_edge(&row, self.right_padding);
        let removed = local.end - local.start;
        let byte_delta = replacement.len() as isize - removed as isize;
        let active = self.active.filter(|active| active.row == row_index);

        let new_row_width;
        let new_visual_count;
        let new_height;
        {
            let row = self.rows.row_mut(row_index);
            row.text = new_text;
            row.spans = new_spans;
            row.raw_columns = columns_of(&row.text, &row.metrics);
            row.kind = new_kind;
            if matches!(new_kind, RowKind::Blank) {
                row.level = 0;
                row.readonly = false;
                row.footnote_body = false;
            }
            if blank_first || emptied {
                // Typing into the blank line after a table removes its "add row"
                // affordance; emptying a paragraph does not create one.
                row.table_after = None;
                row.table_add_row = false;
            }
            let next_active = active.map(|active| {
                let local = if local.end <= active.local {
                    (active.local as isize + byte_delta).max(0) as usize
                } else if local.start <= active.local {
                    local.start + replacement.len()
                } else {
                    active.local
                };
                local.min(row.text.len())
            });
            let visible = next_active
                .map(|local| visible_markers_for_caret(row, local))
                .unwrap_or_default();
            row.apply_wrap(self.wrap_width, self.right_padding, &visible);
            new_visual_count = row.line_count();
            new_height = row.height;
            new_row_width = row_right_edge(row, self.right_padding);
            if let Some(local) = next_active {
                self.active = Some(ActiveCaret {
                    row: row_index,
                    local,
                });
            }
        }
        let (block_index, local_row) = self.rows.locate_row(row_index);
        let old_totals = self.rows.blocks[block_index].totals();
        self.rows.blocks[block_index].widths[local_row] = new_row_width;
        self.rows.blocks[block_index].recompute_totals();
        self.rows.update_block_trees(block_index, old_totals);
        if byte_delta != 0 && self.table_count > 0 {
            self.shift_tables_from(row_index + 1, byte_delta);
        }
        if byte_delta != 0 {
            self.shift_diagrams_for_edit(&range, byte_delta);
            self.shift_fenced_code_blocks_for_edit(&range, byte_delta);
        }
        self.total_height = self.rows.total_height();
        self.source_len = (self.source_len as isize + byte_delta) as usize;

        if new_row_width > self.content_width + 0.01 {
            self.content_width = new_row_width;
        } else if old_row_width >= self.content_width - 0.01 {
            let previous = self.content_width;
            self.shrink_content_width(previous);
        }

        Some(LayoutEdit {
            row: row_index,
            visual: self.rows.visual_start_at(row_index),
            old_visual_count,
            new_visual_count,
            old_height,
            new_height,
            byte_delta,
            table_rows: None,
            inserted_visual: None,
            tables_changed: false,
        })
    }

    /// Apply a cell edit inside one GFM table row without reparsing the whole
    /// document. Only the table block is re-read, and every physical row of
    /// that table is re-published because column widths and scroll limits may
    /// change. Later tables shift their absolute ranges by the byte delta.
    pub(crate) fn apply_local_table_edit(
        &mut self,
        row_index: usize,
        range: Range<usize>,
        replacement: &str,
    ) -> Option<LayoutEdit> {
        if !replacement.is_empty() && !replacement.chars().all(is_plain_insert_char) {
            return None;
        }
        let (grid, table_ordinal, table_index, font_scale, metrics) = {
            let row = self.rows.get(row_index)?;
            let info = row.table.as_ref()?;
            if info.kind() == TableRowKind::Delimiter {
                return None;
            }
            (
                info.grid.clone(),
                info.row,
                info.table_index,
                row.font_scale,
                row.metrics,
            )
        };
        let grid_row = grid.rows.get(table_ordinal)?;
        // Reference-style links and images depend on definitions outside the
        // table, so reparsing only this row could produce different styling.
        // Inline emphasis/code/links are self-contained and stay local.
        if grid_row
            .cells
            .iter()
            .flat_map(|cell| cell.runs.iter())
            .any(|run| run.link_syntax || run.link.is_some() || run.image.is_some())
        {
            return None;
        }
        // Only the trimmed cell content is editable through this path. Padding,
        // pipes, delimiters and cross-cell ranges fall back to a full rebuild.
        grid_row
            .cells
            .iter()
            .find(|cell| cell.content.start <= range.start && range.end <= cell.content.end)?;
        let first = row_index.checked_sub(table_ordinal)?;
        let table_len = grid.rows.len();
        if first + table_len > self.rows.len() {
            return None;
        }
        let edited_source_start = self.rows.source_start_at(row_index);
        let old_line_len = self.rows.view_at(row_index).text.len();
        let old_total_width = self.rows.view_at(row_index).table.as_ref()?.total_width;
        let old_row_width = self.rows.view_at(row_index).content_x
            + old_total_width
            + TABLE_ACTION_WIDTH
            + self.right_padding;
        let old_height = self.rows.view_at(row_index).height;
        let old_visual_count = self.rows.view_at(row_index).line_count();
        let local_start = range.start - edited_source_start;
        let local_end = range.end - edited_source_start;
        let mut new_text = self.rows.view_at(row_index).text.clone();
        new_text.replace_range(local_start..local_end, replacement);

        let mut lines: Vec<String> = Vec::with_capacity(table_len);
        for offset in 0..table_len {
            let view = self.rows.view_at(first + offset);
            let same = view
                .table
                .as_ref()
                .is_some_and(|info| info.table_index == table_index && info.row == offset);
            if !same {
                return None;
            }
            lines.push(if offset == table_ordinal {
                new_text.clone()
            } else {
                view.text.clone()
            });
        }
        let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let new_grid =
            grid.with_replaced_row_line(table_ordinal, &new_text, &line_refs, edited_source_start)?;
        let byte_delta = new_text.len() as isize - old_line_len as isize;
        let (widths, total_width) = measure_table_widths(&new_grid, font_scale, metrics);
        let runs: Vec<LayoutInline> = new_grid.rows[table_ordinal]
            .cells
            .iter()
            .flat_map(|cell| cell.runs.iter().map(LayoutInline::from))
            .collect();
        let spans = style_line(
            &new_text,
            RowKind::Table,
            false,
            edited_source_start,
            &runs,
            0,
            false,
        );
        let grid = Arc::new(new_grid);
        let mut edited_spans = Some(spans);

        for offset in 0..table_len {
            let layout_row = self.rows.row_mut(first + offset);
            layout_row.table = Some(Box::new(TableRowInfo {
                grid: grid.clone(),
                row: offset,
                widths: widths.clone(),
                total_width,
                table_index,
            }));
            if offset == table_ordinal {
                layout_row.text = new_text.clone();
                layout_row.spans = edited_spans.take()?;
                layout_row.raw_columns = columns_of(&layout_row.text, &layout_row.metrics);
                layout_row.apply_wrap(self.wrap_width, self.right_padding, &[]);
            }
        }
        for offset in 0..table_len {
            let width = row_right_edge(&self.rows.view_at(first + offset), self.right_padding);
            let (block_index, local_row) = self.rows.locate_row(first + offset);
            self.rows.blocks[block_index].widths[local_row] = width;
        }
        self.rows.touch_rows(first..first + table_len);

        let table_end = first + table_len;
        if byte_delta != 0 {
            self.shift_tables_from(table_end, byte_delta);
            self.shift_diagrams_for_edit(&range, byte_delta);
            self.shift_fenced_code_blocks_for_edit(&range, byte_delta);
        }
        let mut notify_end = table_end;
        if let Some(after) = self.rows.get(table_end)
            && after.table_after.is_some()
        {
            if let Some(info) = self.rows.row_mut(table_end).table_after.as_mut() {
                info.width = total_width;
            }
            notify_end += 1;
        }

        if let Some(active) = self.active.filter(|active| active.row == row_index) {
            let local = if local_end <= active.local {
                (active.local as isize + byte_delta).max(0) as usize
            } else if local_start <= active.local {
                local_start + replacement.len()
            } else {
                active.local
            };
            self.active = Some(ActiveCaret {
                row: row_index,
                local: local.min(self.rows.view_at(row_index).text.len()),
            });
        }
        self.total_height = self.rows.total_height();
        self.source_len = (self.source_len as isize + byte_delta) as usize;

        let new_row_width = row_right_edge(&self.rows.view_at(row_index), self.right_padding);
        if new_row_width > self.content_width + 0.01 {
            self.content_width = new_row_width;
        } else if old_row_width >= self.content_width - 0.01 {
            let previous = self.content_width;
            self.shrink_content_width(previous);
        }

        Some(LayoutEdit {
            row: row_index,
            visual: self.rows.visual_start_at(row_index),
            old_visual_count,
            new_visual_count: old_visual_count,
            old_height,
            new_height: old_height,
            byte_delta,
            table_rows: Some(first..notify_end),
            inserted_visual: None,
            tables_changed: false,
        })
    }

    /// Split one plain paragraph (or Source line) at a single newline without
    /// reparsing the document. Rich rows are limited to unstyled prose so the
    /// split cannot change inline Markdown or block context.
    pub(crate) fn apply_local_newline(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) -> Option<LayoutEdit> {
        if replacement != "\n" || !range.is_empty() {
            return None;
        }
        let row_index = self.row_for_offset(range.start);
        let row = self.rows.get(row_index)?;
        let local = range.start.checked_sub(row.source_start())?;
        if local > row.text.len() || !row.text.is_char_boundary(local) || range.end != range.start {
            return None;
        }
        let rich_blank =
            row.kind == RowKind::Blank && row.text.is_empty() && row.table_after.is_none();
        let rich_plain = row.kind == RowKind::Paragraph
            && row.quote_depth == 0
            && row.list_depth == 0
            && !row.readonly
            && !row.setext_underline
            && row.table.is_none()
            && row.image.is_none()
            && single_plain_span_covers(&row)
            && content_block_prefix(&row.text) == RowKind::Paragraph;
        if !row.plain && !rich_blank && !rich_plain {
            return None;
        }
        let first_text = row.text[..local].to_owned();
        let second_text = row.text[local..].to_owned();
        if !row.plain && !rich_blank {
            if !first_text.is_empty() && first_text.trim().is_empty() {
                return None;
            }
            if !second_text.is_empty()
                && (second_text.trim().is_empty()
                    || content_block_prefix(&second_text) != RowKind::Paragraph
                    || line_layout(&second_text).content_start > 3
                    || second_text.trim_start_matches(' ').starts_with('\t')
                    || starts_reference_definition(&second_text))
            {
                return None;
            }
        }
        let first_kind = if row.plain {
            RowKind::Paragraph
        } else if first_text.is_empty() {
            RowKind::Blank
        } else {
            RowKind::Paragraph
        };
        let second_kind = if row.plain {
            RowKind::Paragraph
        } else if second_text.is_empty() {
            RowKind::Blank
        } else {
            RowKind::Paragraph
        };

        let template = (*row).clone();
        let old_visual_count = template.line_count();
        let old_height = template.height;
        let old_row_width = row_right_edge(&template, self.right_padding);
        let mut first = template.clone();
        first.text = first_text;
        first.kind = first_kind;
        first.level = 0;
        first.readonly = false;
        first.setext_underline = false;
        first.table = None;
        first.table_after = None;
        first.table_add_row = false;
        first.image = None;
        first.spans = plain_spans(&first.text);
        first.footnote_body = !first.text.is_empty() && first.footnote_body;
        first.raw_columns = columns_of(&first.text, &first.metrics);
        first.apply_wrap(self.wrap_width, self.right_padding, &[]);
        let mut second = template;
        second.text = second_text;
        second.kind = second_kind;
        second.level = 0;
        second.readonly = false;
        second.setext_underline = false;
        second.table = None;
        second.table_after = None;
        second.table_add_row = false;
        second.image = None;
        second.spans = plain_spans(&second.text);
        // The new line starts without the definition's indentation, so it is
        // outside the footnote body until a full rebuild proves otherwise.
        second.footnote_body = false;
        second.raw_columns = columns_of(&second.text, &second.metrics);
        second.apply_wrap(self.wrap_width, self.right_padding, &[]);

        let new_visual_count = first.line_count() + second.line_count();
        let new_height = first.height + second.height;
        let first_width = row_right_edge(&first, self.right_padding);
        let second_width = row_right_edge(&second, self.right_padding);
        let new_row_width = first_width.max(second_width);
        self.rows.set_row(row_index, first, first_width);
        self.rows
            .insert_rows_at(row_index + 1, vec![second], vec![second_width]);
        let second_visual_start = self.rows.visual_start_at(row_index + 1);
        let inserted_visual = Some((
            second_visual_start,
            self.rows.view_at(row_index + 1).line_count(),
        ));
        if self.table_count > 0 {
            self.shift_tables_from(row_index + 2, 1);
        }
        self.shift_fenced_code_blocks_for_edit(&range, 1);
        self.total_height = self.rows.total_height();
        self.source_len += 1;
        self.active = self.active.map(|active| {
            if active.row < row_index {
                active
            } else if active.row == row_index {
                if active.local < local {
                    ActiveCaret {
                        row: row_index,
                        local: active.local,
                    }
                } else {
                    ActiveCaret {
                        row: row_index + 1,
                        local: active.local.saturating_sub(local),
                    }
                }
            } else {
                ActiveCaret {
                    row: active.row + 1,
                    local: active.local,
                }
            }
        });

        if new_row_width > self.content_width + 0.01 {
            self.content_width = new_row_width;
        } else if old_row_width >= self.content_width - 0.01 {
            let previous = self.content_width;
            self.shrink_content_width(previous);
        }

        Some(LayoutEdit {
            row: row_index,
            visual: self.rows.visual_start_at(row_index),
            old_visual_count,
            new_visual_count,
            old_height,
            new_height,
            byte_delta: 1,
            table_rows: None,
            inserted_visual,
            tables_changed: false,
        })
    }

    /// Re-parse only the touched top-level block window and splice its rows.
    ///
    /// This is the block-level incremental path for structural edits inside
    /// paragraphs, headings, rules, standalone images, lists, block quotes,
    /// fenced code blocks and tables. The window is bounded by blank rows (or
    /// document edges) so it contains complete top-level blocks. It returns
    /// `None` whenever the edit touches or creates front matter, reference or
    /// footnote definitions, raw HTML blocks, an unclosed fenced code block or
    /// a list boundary that a standalone window parse cannot reproduce.
    pub(crate) fn apply_block_reparse_edit(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) -> Option<LayoutEdit> {
        if self.has_global_definitions || self.rows.is_empty() {
            return None;
        }
        let (first, last) = self.incremental_window_rows(&range)?;
        if first > 0 && self.rows.view_at(first - 1).kind != RowKind::Blank {
            return None;
        }
        if last + 1 < self.rows.len() && self.rows.view_at(last + 1).kind != RowKind::Blank {
            return None;
        }
        let window_start = self.rows.source_start_at(first);
        let window_end = self.rows.source_end_at(last);
        if range.start < window_start || range.end > window_end {
            return None;
        }
        if let Some(metadata) = self.metadata.as_ref()
            && window_start < metadata.range.end
        {
            return None;
        }
        if !self
            .rows
            .iter_range(first..last + 1)
            .all(|row| is_incremental_window_row(&row))
        {
            return None;
        }
        let old_window_source = window_row_source(&self.rows, first..last + 1);
        debug_assert_eq!(old_window_source.len(), window_end - window_start);
        let local_start = range.start - window_start;
        let local_end = range.end - window_start;
        if !old_window_source.is_char_boundary(local_start)
            || !old_window_source.is_char_boundary(local_end)
        {
            return None;
        }
        let mut new_window_source = old_window_source.clone();
        new_window_source.replace_range(local_start..local_end, replacement);
        let following_rows = last + 1 < self.rows.len();
        // A list can continue across a blank line with an indented line, so an
        // indented window that follows a list must be resolved by the full
        // parser instead of the standalone window parse.
        let preceding_list = (0..first)
            .rev()
            .find(|&index| self.rows.view_at(index).kind != RowKind::Blank)
            .is_some_and(|index| {
                let row = self.rows.view_at(index);
                row.list_depth > 0 || matches!(row.kind, RowKind::List | RowKind::ListItem)
            });
        if preceding_list && new_window_source.starts_with([' ', '\t']) {
            return None;
        }
        // `parse` detects front matter relative to the start of its input, so
        // a window that now starts with a YAML fence must be resolved by the
        // full document parse.
        if crate::core::markdown::front_matter_range(&new_window_source).is_some() {
            return None;
        }
        let doc = crate::core::markdown::parse(&new_window_source);
        if doc.front_matter().is_some() || !doc.reference_definitions().is_empty() {
            return None;
        }
        if !doc.blocks.iter().all(block_is_incremental) {
            return None;
        }
        if following_rows {
            // An unclosed fenced code block would swallow the following rows
            // in the full document; detect it by appending a sentinel block.
            if matches!(doc.blocks.last(), Some(Block::CodeBlock { .. })) {
                let probe =
                    crate::core::markdown::parse(&format!("{new_window_source}\n\nWysiwygProbe"));
                if matches!(probe.blocks.last(), Some(Block::CodeBlock { .. })) {
                    return None;
                }
            }
            // A list can absorb or release indented blocks across blank
            // lines; keep both old and new list windows away from an indented
            // following block that the standalone window parse cannot see.
            let window_has_list = self.rows.iter_range(first..last + 1).any(|row| {
                row.list_depth > 0 || matches!(row.kind, RowKind::List | RowKind::ListItem)
            }) || matches!(doc.blocks.last(), Some(Block::List { .. }));
            if window_has_list {
                let next_non_blank = self
                    .rows
                    .iter_range(last + 1..self.rows.len())
                    .find(|row| row.kind != RowKind::Blank);
                if next_non_blank.is_some_and(|row| row.text.starts_with([' ', '\t'])) {
                    return None;
                }
            }
        }
        let (font_scale, metrics) = {
            let row = self.rows.view_at(first);
            (row.font_scale, row.metrics())
        };
        let (old_table_count, old_first_table_index) = {
            let mut indices: Vec<usize> = Vec::new();
            for row in self.rows.iter_range(first..last + 1) {
                if let Some(info) = row.table.as_ref()
                    && !indices.contains(&info.table_index)
                {
                    indices.push(info.table_index);
                }
            }
            (indices.len(), indices.first().copied())
        };
        let mut sub = WysiwygLayout::build_owned_with_font_wrap(
            &new_window_source,
            doc,
            font_scale,
            metrics,
            self.wrap_width,
        );
        if sub.metadata.is_some()
            || sub.has_global_definitions
            || !sub.rows.iter().all(|row| is_incremental_window_row(&row))
        {
            return None;
        }
        let new_table_count = sub.table_count;
        let byte_delta = new_window_source.len() as isize - old_window_source.len() as isize;
        // Resolve the active caret into the re-parsed window so its revealed
        // markers wrap exactly like a full rebuild followed by
        // `set_active_caret`.
        let old_active = self.active;
        let mapped_in_window = match old_active {
            Some(active) if active.row >= first && active.row <= last => {
                let old_row = self.rows.view_at(active.row);
                let offset = old_row.source_start() + active.local.min(old_row.text.len());
                let mapped = map_offset_through_edit(offset, &range, replacement.len());
                let local = mapped.saturating_sub(window_start);
                Some(local.min(new_window_source.len()))
            }
            _ => None,
        };
        let active_in_window = mapped_in_window
            .filter(|local| new_window_source.is_char_boundary(*local))
            .and_then(|local| {
                let position = sub.caret_position(local)?;
                sub.set_active_caret(position.row, position.local);
                Some((position.row, position.local))
            });
        let mut sub_fenced_blocks = sub.fenced_code_blocks.clone();
        for block in &mut sub_fenced_blocks {
            block.source.start += window_start;
            block.source.end += window_start;
        }
        let new_visual_count = sub.rows.total_visual();
        let new_height = sub.rows.total_height();
        let (mut shifted, _) = sub.rows.into_rows_and_widths();
        let old_visual_count: usize = self
            .rows
            .iter_range(first..last + 1)
            .map(|row| row.line_count())
            .sum();
        let old_height: f32 = self
            .rows
            .iter_range(first..last + 1)
            .map(|row| row.height)
            .sum();
        let base_visual = self.rows.visual_start_at(first);
        let old_width = self
            .rows
            .iter_range(first..last + 1)
            .map(|row| row_right_edge(&row, self.right_padding))
            .fold(0.0f32, f32::max);
        let old_row_count = last - first + 1;
        let new_row_count = shifted.len();
        let row_delta = new_row_count as isize - old_row_count as isize;
        let base_table_index = match old_first_table_index {
            Some(index) => index,
            None if new_table_count > 0 => {
                let mut found = 0;
                for index in (0..first).rev() {
                    if let Some(info) = self.rows.view_at(index).table.as_ref() {
                        found = info.table_index + 1;
                        break;
                    }
                }
                found
            }
            None => 0,
        };
        // Rebase table grids into document coordinates and continue the
        // parent's sequential table indices. A table ending at the window's
        // last line includes its trailing newline in the full document, while
        // the standalone window source has no terminator after that line.
        let window_ends_with_newline = new_window_source.ends_with('\n');
        let window_source_len = new_window_source.len();
        #[derive(Clone)]
        struct ShiftedTable {
            grid: Arc<TableGrid>,
            widths: Arc<[f32]>,
            total_width: f32,
        }
        let mut shifted_tables: HashMap<usize, ShiftedTable> = HashMap::new();
        for row in &mut shifted {
            if let Some(info) = row.table.as_mut() {
                let original = info.table_index;
                let grid = info.grid.clone();
                let widths = info.widths.clone();
                let total_width = info.total_width;
                let entry = shifted_tables
                    .entry(original)
                    .or_insert_with(|| {
                        let mut shifted_grid = grid.shifted(window_start as isize);
                        if following_rows
                            && !window_ends_with_newline
                            && grid.range.end == window_source_len
                        {
                            shifted_grid.range.end += 1;
                        }
                        ShiftedTable {
                            grid: Arc::new(shifted_grid),
                            widths,
                            total_width,
                        }
                    })
                    .clone();
                info.grid = entry.grid;
                info.widths = entry.widths;
                info.total_width = entry.total_width;
                info.table_index = base_table_index + original;
            }
        }
        let new_widths: Vec<f32> = shifted
            .iter()
            .map(|row| row_right_edge(row, self.right_padding))
            .collect();
        let new_width = new_widths.iter().copied().fold(0.0f32, f32::max);
        self.rows
            .replace_range(first..last + 1, shifted, new_widths);
        let after = first + new_row_count;
        let table_delta = new_table_count as isize - old_table_count as isize;
        if table_delta != 0 {
            self.rows.for_each_row_mut_from(after, |row| {
                if let Some(info) = row.table.as_mut() {
                    info.table_index = (info.table_index as isize + table_delta) as usize;
                }
            });
        }
        if byte_delta != 0 && self.table_count > 0 {
            self.shift_tables_from(after, byte_delta);
        }
        if !self.fenced_code_blocks.is_empty() || !sub_fenced_blocks.is_empty() {
            let mut retained =
                Vec::with_capacity(self.fenced_code_blocks.len() + sub_fenced_blocks.len());
            for mut block in self.fenced_code_blocks.drain(..) {
                if block.source.end <= window_start {
                    retained.push(block);
                } else if block.source.start >= window_end {
                    block.source.start = block.source.start.saturating_add_signed(byte_delta);
                    block.source.end = block.source.end.saturating_add_signed(byte_delta);
                    retained.push(block);
                }
            }
            retained.extend(sub_fenced_blocks);
            retained.sort_by_key(|block| block.source.start);
            self.fenced_code_blocks = retained;
        }
        self.table_count = (self.table_count as isize + table_delta) as usize;
        // Keep the row after the window aligned with the new table tail:
        // standalone window parses always treat the window end as EOF.
        let table_after_info = {
            let last_row = self.rows.view_at(after - 1);
            last_row.table.as_ref().and_then(|info| {
                (info.row + 1 == info.grid.rows.len()).then_some(TableAfterInfo {
                    indent: last_row.content_x,
                    width: info.total_width,
                })
            })
        };
        if after < self.rows.len() {
            if table_after_info.is_some() {
                let last_index = after - 1;
                let clear_target = if self
                    .rows
                    .view_at(last_index)
                    .table
                    .as_ref()
                    .is_some_and(|info| info.kind() == TableRowKind::Delimiter)
                {
                    last_index.saturating_sub(1)
                } else {
                    last_index
                };
                self.rows.row_mut(clear_target).table_add_row = false;
                self.rows.row_mut(last_index).table_add_row = false;
            }
            if self.rows.view_at(after).kind == RowKind::Blank {
                self.rows.row_mut(after).table_after = table_after_info;
            }
        }
        self.total_height = self.rows.total_height();
        self.source_len = (self.source_len as isize + byte_delta) as usize;
        if new_width > self.content_width + 0.01 {
            self.content_width = new_width;
        } else if old_width >= self.content_width - 0.01 {
            let previous = self.content_width;
            self.shrink_content_width(previous);
        }
        self.active = match (old_active, active_in_window) {
            (Some(active), _) if active.row < first => Some(active),
            (Some(_), Some((row, local))) => Some(ActiveCaret {
                row: first + row,
                local,
            }),
            (Some(active), None) if active.row > last => Some(ActiveCaret {
                row: (active.row as isize + row_delta) as usize,
                local: active.local,
            }),
            // The active row was inside the replaced window and could not be
            // mapped back into the new window rows.
            (Some(_), None) => None,
            (None, _) => None,
        };
        Some(LayoutEdit {
            row: first,
            visual: base_visual,
            old_visual_count,
            new_visual_count,
            old_height,
            new_height,
            byte_delta,
            table_rows: None,
            inserted_visual: None,
            tables_changed: old_table_count > 0 || new_table_count > 0 || table_delta != 0,
        })
    }

    /// Whether a row acts as a blank boundary for window selection.
    ///
    /// Rich layouts mark blank rows with `RowKind::Blank`; Source layouts use
    /// plain rows for every line and detect empty lines by their text.
    pub(crate) fn window_blank(&self, index: usize) -> bool {
        let row = self.rows.view_at(index);
        row.kind == RowKind::Blank || (row.plain && row.text.trim().is_empty())
    }

    /// Row window of the contiguous non-blank run around the edited rows.
    ///
    /// The window is bounded by blank rows (or document edges), so it always
    /// covers complete top-level blocks. Edits inside blank rows also absorb
    /// the adjacent non-blank runs on both sides, because deleting or filling
    /// a blank line can merge neighbouring blocks. Callers validate leaf kinds,
    /// container context and byte containment afterwards.
    pub(crate) fn incremental_window_rows(&self, range: &Range<usize>) -> Option<(usize, usize)> {
        if self.rows.is_empty() {
            return None;
        }
        let last_byte = self.source_len.saturating_sub(1);
        let edit_first = self.row_for_offset(range.start.min(self.source_len));
        let mut edit_last = if range.is_empty() {
            edit_first
        } else {
            self.row_for_offset(range.end.saturating_sub(1).min(last_byte))
        };
        // An edit that reaches past the last row's text touches its trailing
        // newline; include the following row so the window covers every byte.
        if range.end > self.rows.source_end_at(edit_last) && edit_last + 1 < self.rows.len() {
            edit_last += 1;
        }
        let mut first = edit_first;
        let mut last = edit_last;
        if !self.window_blank(first) {
            while first > 0 && !self.window_blank(first - 1) {
                first -= 1;
            }
        } else {
            let mut probe = first;
            while probe > 0 && self.window_blank(probe - 1) {
                probe -= 1;
            }
            if probe > 0 {
                first = probe - 1;
                while first > 0 && !self.window_blank(first - 1) {
                    first -= 1;
                }
            }
        }
        if !self.window_blank(last) {
            while last + 1 < self.rows.len() && !self.window_blank(last + 1) {
                last += 1;
            }
        } else {
            let mut probe = last;
            while probe + 1 < self.rows.len() && self.window_blank(probe + 1) {
                probe += 1;
            }
            if probe + 1 < self.rows.len() {
                last = probe + 1;
                while last + 1 < self.rows.len() && !self.window_blank(last + 1) {
                    last += 1;
                }
            }
        }
        Some((first, last))
    }

    /// Shift rendered diagram source ranges for a temporary local edit.
    ///
    /// Preview edits never add rows, so only absolute byte ranges move: an
    /// edit before the block shifts both ends and an edit inside an expanded
    /// block extends or shrinks its end. The reverse preview edit applies the
    /// opposite delta and restores the original ranges.
    fn shift_diagrams_for_edit(&mut self, range: &Range<usize>, delta: isize) {
        if delta == 0 || self.diagrams.is_empty() {
            return;
        }
        for diagram in &mut self.diagrams {
            if range.end <= diagram.source.start {
                diagram.source.start = diagram.source.start.saturating_add_signed(delta);
                diagram.source.end = diagram.source.end.saturating_add_signed(delta);
            } else if range.start < diagram.source.end {
                diagram.source.end = diagram.source.end.saturating_add_signed(delta);
            }
        }
    }

    /// Shift fenced code block source ranges for a local edit or preview.
    ///
    /// Row indices are resolved from the ranges on demand, so only absolute
    /// offsets need to follow the inserted/removed bytes.
    fn shift_fenced_code_blocks_for_edit(&mut self, range: &Range<usize>, delta: isize) {
        if delta == 0 || self.fenced_code_blocks.is_empty() {
            return;
        }
        for block in &mut self.fenced_code_blocks {
            if range.end <= block.source.start {
                block.source.start = block.source.start.saturating_add_signed(delta);
                block.source.end = block.source.end.saturating_add_signed(delta);
            } else if range.start < block.source.end {
                block.source.end = block.source.end.saturating_add_signed(delta);
            }
        }
    }

    /// Shift every table grid after `from` by `delta` bytes.
    ///
    /// A local edit changes the document length, so absolute cell ranges of
    /// later tables must follow even though their text did not change. Each
    /// table grid is cloned once and shared by its physical rows.
    pub(crate) fn shift_tables_from(&mut self, from: usize, delta: isize) {
        if delta == 0 || from >= self.rows.len() {
            return;
        }
        let mut shifted: HashMap<usize, Arc<TableGrid>> = HashMap::new();
        self.rows.for_each_row_mut_from(from, |row| {
            let Some(info) = row.table.as_mut() else {
                return;
            };
            let grid = if let Some(grid) = shifted.get(&info.table_index) {
                grid.clone()
            } else {
                let grid = Arc::new(info.grid.shifted(delta));
                shifted.insert(info.table_index, grid.clone());
                grid
            };
            info.grid = grid;
        });
    }
}
