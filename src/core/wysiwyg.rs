//! W1 rich-text layout model.
//!
//! Markdown source remains the single source of truth. The layout renders one
//! source line per row; W1 hides syntax markers on inactive rows and reveals
//! them on the caret row. Because every display position maps back to a source
//! byte (including hidden markers), editing ranges, selection and Markdown
//! round-tripping stay byte-exact.
//!
//! This module is intentionally UI- and Slint-independent. The UI bridge is
//! responsible for converting [`Row`] values into Slint DTOs and for choosing
//! the active/inactive marker visibility.

use std::ops::{Range, RangeInclusive};

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

use super::document::LineIndex;
use super::markdown::{Block, MarkdownDoc, StyledRun};

/// Horizontal padding inside the editor content area.
pub const PADDING_X: f32 = 18.0;
/// Cascadia Mono advance width as rendered by Slint (measured at 28 px).
///
/// The font's nominal 0.571 em advance is rounded by Slint's rasterizer to
/// about 7/12 em on Windows; using the rendered width keeps caret and selection
/// geometry on glyph boundaries.
pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0;
/// Extra left indent per block quote level.
pub const QUOTE_INDENT: f32 = 14.0;
/// Extra left indent per list level.
pub const LIST_INDENT: f32 = 18.0;

/// Visual block kind for a source line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Paragraph,
    Heading(u8),
    CodeBlock,
    List,
    ListItem,
    BlockQuote,
    Table,
    Image,
    RawHtml,
    Rule,
    Blank,
}

impl RowKind {
    /// Stable label consumed by the Slint row DTO.
    pub fn label(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Heading(_) => "heading",
            Self::CodeBlock => "code",
            Self::List | Self::ListItem => "list",
            Self::BlockQuote => "quote",
            Self::Table => "table",
            Self::Image => "image",
            Self::RawHtml => "raw-html",
            Self::Rule => "rule",
            Self::Blank => "blank",
        }
    }

    /// Whether W1 renders this block as a read-only placeholder.
    pub fn is_readonly(self) -> bool {
        matches!(self, Self::Table | Self::Image | Self::RawHtml)
    }
}

/// One styled run of source text inside a row.
///
/// `range` is relative to the row's source line (not the document). Byte ranges
/// let the UI slice the original source text without a second copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSpan {
    pub range: Range<usize>,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub link: bool,
    /// Destination of a link run, if any.
    pub url: Option<String>,
    /// Syntax marker (`#`, `**`, list prefix, quote prefix, ...).
    pub marker: bool,
}

impl StyleSpan {
    fn same_style(&self, other: &Self) -> bool {
        self.bold == other.bold
            && self.italic == other.italic
            && self.strikethrough == other.strikethrough
            && self.code == other.code
            && self.link == other.link
            && self.url == other.url
            && self.marker == other.marker
    }
}

/// A source line ready for rich rendering.
#[derive(Debug, Clone)]
pub struct Row {
    /// Byte range of the line in the full document, excluding `\n`.
    pub source_start: usize,
    pub source_end: usize,
    /// Source line text (without the terminating newline).
    pub text: String,
    pub kind: RowKind,
    pub level: u8,
    pub quote_depth: usize,
    pub list_depth: usize,
    pub readonly: bool,
    pub font_size: f32,
    pub line_height: f32,
    /// Visual top of the row in the full content coordinate space.
    pub top: f32,
    /// Visual height of the row.
    pub height: f32,
    /// Left content offset (padding + quote/list indentation).
    pub content_x: f32,
    pub spans: Vec<StyleSpan>,
}

impl Row {
    /// Monospace advance width used by this row.
    pub fn char_width(&self) -> f32 {
        self.font_size * CHAR_WIDTH_RATIO
    }

    /// Visual columns occupied by the row's source text.
    pub fn columns(&self) -> f32 {
        columns_of(&self.text)
    }

    /// Visual width of the row's source text in pixels.
    pub fn text_width(&self) -> f32 {
        self.columns() * self.char_width()
    }

    /// Byte offset in the full document for a row-local byte offset.
    pub fn source_offset(&self, local: usize) -> usize {
        self.source_start + local.min(self.text.len())
    }

    /// Convert a row-local byte offset into a visual column.
    pub fn column_at_local(&self, local: usize) -> f32 {
        columns_up_to(&self.text, local)
    }

    /// Convert a visual column to a row-local byte offset.
    pub fn local_at_column(&self, column: f32) -> usize {
        local_at_column(&self.text, column)
    }

    /// Horizontal caret position for a row-local byte offset.
    pub fn x_at_local(&self, local: usize) -> f32 {
        self.content_x + self.column_at_local(local) * self.char_width()
    }

    /// Horizontal caret position for a global source offset.
    pub fn x_at_source(&self, offset: usize) -> f32 {
        self.x_at_local(offset.saturating_sub(self.source_start))
    }

    /// Whether a row-local byte offset is inside a hidden syntax marker.
    pub fn is_marker_at(&self, local: usize) -> bool {
        self.spans
            .iter()
            .any(|span| span.marker && span.range.contains(&local))
    }

    /// Visual columns before `local`, optionally skipping Markdown markers.
    ///
    /// W1 hides markers on inactive rows and reveals them on the caret row;
    /// hit testing and selection geometry must use the same visibility rule.
    pub fn display_columns_up_to(&self, local: usize, hide_markers: bool) -> f32 {
        let local = local.min(self.text.len());
        let mut columns = 0.0;
        for (offset, character) in self.text.char_indices() {
            if offset >= local {
                break;
            }
            if hide_markers && self.is_marker_at(offset) {
                continue;
            }
            columns += character_cells(character);
        }
        columns
    }

    /// Row-local byte offset for a display column, optionally skipping markers.
    pub fn local_at_display_column(&self, target: f32, hide_markers: bool) -> usize {
        if target <= 0.0 {
            return 0;
        }
        let mut columns = 0.0;
        for (offset, character) in self.text.char_indices() {
            if hide_markers && self.is_marker_at(offset) {
                continue;
            }
            let width = character_cells(character);
            if columns + width > target + 0.01 {
                return self.advance_past_markers(offset, hide_markers);
            }
            columns += width;
            if columns >= target - 0.01 {
                return self.advance_past_markers(offset + character.len_utf8(), hide_markers);
            }
        }
        self.text.len()
    }

    fn advance_past_markers(&self, mut offset: usize, hide_markers: bool) -> usize {
        while hide_markers && offset < self.text.len() && self.is_marker_at(offset) {
            offset += self.text[offset..].chars().next().map_or(0, char::len_utf8);
        }
        offset
    }

    /// Visual columns before `local`, skipping markers not in `visible_markers`.
    ///
    /// W1 reveals only syntax markers adjacent to the caret. This mapping keeps
    /// caret/selection geometry aligned with the filtered display text.
    pub fn visible_columns_up_to(&self, local: usize, visible_markers: &[Range<usize>]) -> f32 {
        let local = local.min(self.text.len());
        let mut columns = 0.0;
        for (offset, character) in self.text.char_indices() {
            if offset >= local {
                break;
            }
            if self.is_hidden_marker_at(offset, visible_markers) {
                continue;
            }
            columns += character_cells(character);
        }
        columns
    }

    /// Row-local byte offset for a display column with partial marker visibility.
    pub fn local_at_visible_column(&self, target: f32, visible_markers: &[Range<usize>]) -> usize {
        if target <= 0.0 {
            return 0;
        }
        let mut columns = 0.0;
        for (offset, character) in self.text.char_indices() {
            if self.is_hidden_marker_at(offset, visible_markers) {
                continue;
            }
            let width = character_cells(character);
            if columns + width > target + 0.01 {
                return self.advance_past_hidden_markers(offset, visible_markers);
            }
            columns += width;
            if columns >= target - 0.01 {
                return self
                    .advance_past_hidden_markers(offset + character.len_utf8(), visible_markers);
            }
        }
        self.text.len()
    }

    /// Horizontal display position for a row-local byte offset.
    pub fn x_at_local_visible(&self, local: usize, visible_markers: &[Range<usize>]) -> f32 {
        self.content_x + self.visible_columns_up_to(local, visible_markers) * self.char_width()
    }

    /// Horizontal display position for a global source offset.
    pub fn x_at_source_visible(&self, offset: usize, visible_markers: &[Range<usize>]) -> f32 {
        self.x_at_local_visible(offset.saturating_sub(self.source_start), visible_markers)
    }

    fn is_hidden_marker_at(&self, local: usize, visible_markers: &[Range<usize>]) -> bool {
        self.spans.iter().any(|span| {
            span.marker
                && span.range.contains(&local)
                && !visible_markers
                    .iter()
                    .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        })
    }

    fn advance_past_hidden_markers(
        &self,
        mut offset: usize,
        visible_markers: &[Range<usize>],
    ) -> usize {
        while offset < self.text.len() && self.is_hidden_marker_at(offset, visible_markers) {
            offset += self.text[offset..].chars().next().map_or(0, char::len_utf8);
        }
        offset
    }

    /// Horizontal display position for a row-local byte offset.
    pub fn display_x_at_local(&self, local: usize, hide_markers: bool) -> f32 {
        self.content_x + self.display_columns_up_to(local, hide_markers) * self.char_width()
    }

    /// Horizontal display position for a global source offset.
    pub fn display_x_at_source(&self, offset: usize, hide_markers: bool) -> f32 {
        self.display_x_at_local(offset.saturating_sub(self.source_start), hide_markers)
    }
}

/// A parsed row/layout snapshot for one document revision.
#[derive(Debug, Clone)]
pub struct WysiwygLayout {
    pub rows: Vec<Row>,
    pub total_height: f32,
    pub content_width: f32,
    source_len: usize,
}

impl WysiwygLayout {
    /// Build the layout from the Markdown source and its parsed preview model.
    pub fn build(source: &str, doc: &MarkdownDoc) -> Self {
        let line_index = LineIndex::new(source);
        let line_starts = line_index.line_starts().to_vec();
        let mut block_spans = Vec::new();
        for block in &doc.blocks {
            collect_block_spans(block, 0, 0, &mut block_spans);
        }
        block_spans.sort_by_key(|span| (span.range.start, std::cmp::Reverse(span.range.end)));

        let mut inline_runs = Vec::new();
        for block in &doc.blocks {
            collect_inline_runs(block, &mut inline_runs);
        }
        inline_runs.sort_by_key(|run| run.range.start);

        let mut rows = Vec::with_capacity(line_starts.len());
        let mut active: Vec<usize> = Vec::new();
        let mut span_cursor = 0usize;
        let mut top = 0.0f32;
        let mut content_width = PADDING_X * 2.0;
        let mut previous: Option<BlockSpan> = None;

        for line in 1..=line_starts.len() {
            let start = line_starts[line - 1];
            let end = if line < line_starts.len() {
                line_starts[line] - 1
            } else {
                source.len()
            };

            while span_cursor < block_spans.len() && block_spans[span_cursor].range.start <= start {
                active.push(span_cursor);
                span_cursor += 1;
            }
            active.retain(|index| block_spans[*index].range.end > start);
            let context = active
                .iter()
                .map(|index| block_spans[*index].clone())
                .filter(|span| span.range.start <= start && span.range.end >= start)
                .min_by_key(|span| span.range.end.saturating_sub(span.range.start))
                .or(previous)
                .unwrap_or(BlockSpan {
                    range: start..end,
                    kind: RowKind::Paragraph,
                    quote: 0,
                    list: 0,
                    readonly: false,
                });
            previous = Some(context.clone());

            let text = source.get(start..end).unwrap_or_default().to_owned();
            let kind = if text.trim().is_empty()
                && !matches!(
                    context.kind,
                    RowKind::CodeBlock | RowKind::Table | RowKind::RawHtml | RowKind::Image
                ) {
                RowKind::Blank
            } else {
                context.kind
            };
            let (font_size, line_height) = row_metrics(kind);
            // A blank separator line is not rendered with list/quote
            // indentation. This lets Backspace remove an empty list marker and
            // leave a true left-margin blank line instead of an indented ghost.
            let (quote_depth, list_depth) = if kind == RowKind::Blank {
                (0, 0)
            } else {
                (context.quote, context.list)
            };
            let content_x =
                PADDING_X + quote_depth as f32 * QUOTE_INDENT + list_depth as f32 * LIST_INDENT;
            let spans = style_line(&text, kind, context.readonly, start, &inline_runs);
            let height = line_height;
            let row = Row {
                source_start: start,
                source_end: end,
                text,
                kind,
                level: match kind {
                    RowKind::Heading(level) => level,
                    _ => 0,
                },
                quote_depth,
                list_depth,
                readonly: context.readonly || kind.is_readonly(),
                font_size,
                line_height,
                top,
                height,
                content_x,
                spans,
            };
            content_width = content_width.max(row.content_x + row.text_width() + PADDING_X);
            top += height;
            rows.push(row);
        }

        Self {
            rows,
            total_height: top,
            content_width,
            source_len: source.len(),
        }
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
        self.rows
            .partition_point(|row| row.source_start <= offset)
            .saturating_sub(1)
            .min(self.rows.len() - 1)
    }

    /// Row index and visual column for a source byte offset.
    pub fn row_col_for_offset(&self, offset: usize) -> (usize, f32) {
        let row = self.row_for_offset(offset);
        let local = offset.clamp(self.rows[row].source_start, self.rows[row].source_end)
            - self.rows[row].source_start;
        (row, self.rows[row].column_at_local(local))
    }

    /// Source byte offset for a row and visual column.
    pub fn offset_for_row_col(&self, row: usize, column: f32) -> usize {
        let row = row.min(self.rows.len().saturating_sub(1));
        let local = self.rows[row].local_at_column(column);
        self.rows[row].source_offset(local)
    }

    /// Source byte offset for a row-local x coordinate.
    pub fn offset_for_row_x(&self, row: usize, x: f32) -> usize {
        let row = row.min(self.rows.len().saturating_sub(1));
        let info = &self.rows[row];
        let column = if info.char_width() <= f32::EPSILON {
            0.0
        } else {
            ((x - info.content_x) / info.char_width()).max(0.0)
        };
        info.source_offset(info.local_at_column(column))
    }

    /// Caret geometry for a source byte offset.
    pub fn caret(&self, offset: usize) -> Caret {
        let (row, column) = self.row_col_for_offset(offset);
        let info = &self.rows[row];
        let caret_height = info.font_size * 1.2;
        Caret {
            row,
            x: info.content_x + column * info.char_width(),
            y: info.top + (info.height - caret_height) * 0.5,
            height: caret_height,
            column,
        }
    }

    /// Source offset nearest to a content-space point.
    pub fn hit_test(&self, x: f32, y: f32) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let row = self
            .rows
            .partition_point(|info| info.top + info.height <= y)
            .min(self.rows.len() - 1);
        self.offset_for_row_x(row, x)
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
        let start = selection.start.max(info.source_start);
        let end = selection.end.min(info.source_end);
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
        let start = selection.start.max(info.source_start);
        let end = selection.end.min(info.source_end);
        if start >= end {
            return None;
        }
        let x1 = info.x_at_source_visible(start, visible_markers);
        let x2 = info.x_at_source_visible(end, visible_markers);
        (x2 > x1).then_some((x1, x2))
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

    /// Whether an edit range is allowed in WYSIWYG mode.
    pub fn is_editable_range(&self, range: &Range<usize>) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        if range.is_empty() {
            let row = self.row_for_offset(range.start);
            return !self.rows[row].readonly;
        }
        let first = self.row_for_offset(range.start);
        let last = self.row_for_offset(range.end.saturating_sub(1));
        !self.rows[first..=last].iter().any(|row| row.readonly)
    }

    /// Whether the row at a source offset is read-only.
    pub fn is_readonly_at(&self, offset: usize) -> bool {
        self.rows
            .get(self.row_for_offset(offset))
            .is_some_and(|row| row.readonly)
    }

    /// Link destination at a source offset, if that offset is inside a link run.
    pub fn link_at(&self, offset: usize) -> Option<&str> {
        let row = self.rows.get(self.row_for_offset(offset))?;
        let local = offset.clamp(row.source_start, row.source_end) - row.source_start;
        row.spans
            .iter()
            .find(|span| span.range.contains(&local))
            .and_then(|span| span.url.as_deref())
    }

    /// Move a caret by one logical operation.
    pub fn move_caret(&self, source: &str, offset: usize, motion: CaretMotion) -> usize {
        let offset = clamp_to_char_boundary(source, offset);
        match motion {
            CaretMotion::Left => previous_grapheme(source, offset),
            CaretMotion::Right => next_grapheme(source, offset),
            CaretMotion::WordLeft => word_left(source, offset),
            CaretMotion::WordRight => word_right(source, offset),
            CaretMotion::Up => {
                let (row, column) = self.row_col_for_offset(offset);
                self.offset_for_row_col(row.saturating_sub(1), column)
            }
            CaretMotion::Down => {
                let (row, column) = self.row_col_for_offset(offset);
                self.offset_for_row_col((row + 1).min(self.rows.len().saturating_sub(1)), column)
            }
            CaretMotion::LineStart => {
                let (row, _) = self.row_col_for_offset(offset);
                self.rows[row].source_start
            }
            CaretMotion::LineEnd => {
                let (row, _) = self.row_col_for_offset(offset);
                self.rows[row].source_end
            }
            CaretMotion::DocStart => 0,
            CaretMotion::DocEnd => source.len(),
        }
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
            .partition_point(|row| row.top + row.height <= top)
            .min(self.rows.len());
        let last = self
            .rows
            .partition_point(|row| row.top < bottom)
            .min(self.rows.len());
        first..last.max(first)
    }
}

/// Caret geometry in content coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caret {
    pub row: usize,
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub column: f32,
}

/// Caret movement commands shared by the W1 UI and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretMotion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
}

/// Marker ranges revealed on the caret row.
///
/// W1 reveals only syntax the caret is touching or immediately next to. This
/// keeps an active line mostly rich text instead of switching the whole line
/// back to source, while still making `#`, `**`, link brackets, list/quote
/// prefixes and code fences editable when the caret reaches them.
pub fn visible_markers_for_caret(row: &Row, caret_local: usize) -> Vec<Range<usize>> {
    let block_prefix = if matches!(
        row.kind,
        RowKind::Heading(_)
            | RowKind::List
            | RowKind::ListItem
            | RowKind::BlockQuote
            | RowKind::CodeBlock
            | RowKind::Rule
    ) {
        row.spans
            .iter()
            .position(|span| span.marker && span.range.start == 0)
    } else {
        None
    };
    let mut visible = Vec::new();

    if let Some(index) = block_prefix {
        let span = &row.spans[index];
        let always_visible = matches!(
            row.kind,
            RowKind::Heading(_) | RowKind::CodeBlock | RowKind::Rule
        );
        if always_visible || span.range.contains(&caret_local) || caret_local == span.range.start {
            visible.push(span.range.clone());
        }
    }

    if let Some(index) = row
        .spans
        .iter()
        .position(|span| span.range.start <= caret_local && caret_local <= span.range.end)
    {
        let span = &row.spans[index];
        if !span.marker {
            add_style_marker_pair(row, index, &mut visible);
        } else if Some(index) != block_prefix {
            if index + 1 < row.spans.len() && !row.spans[index + 1].marker {
                add_style_marker_pair(row, index + 1, &mut visible);
            }
            if index > 0 && !row.spans[index - 1].marker {
                add_style_marker_pair(row, index - 1, &mut visible);
            }
            if visible.is_empty() {
                visible.push(span.range.clone());
            }
        }
    }

    visible.sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
    visible.dedup();
    visible
}

/// Reveal the complete marker groups before/after a styled text run.
///
/// `~~删除线~~` therefore shows both `~~` whether the caret is on the opening
/// marker, inside the CJK text, or on the closing marker.
fn add_style_marker_pair(row: &Row, text_index: usize, visible: &mut Vec<Range<usize>>) {
    let Some(text) = row.spans.get(text_index) else {
        return;
    };
    if text.marker || !(text.bold || text.italic || text.strikethrough || text.code || text.link) {
        return;
    }

    let mut before = text_index;
    while before > 0 && row.spans[before - 1].marker {
        before -= 1;
        visible.push(row.spans[before].range.clone());
        if before > 0
            && row.spans[before - 1].marker
            && row.spans[before - 1].range.end == row.spans[before].range.start
        {
            continue;
        }
        break;
    }

    let mut after = text_index + 1;
    while after < row.spans.len() && row.spans[after].marker {
        visible.push(row.spans[after].range.clone());
        if after + 1 < row.spans.len()
            && row.spans[after + 1].marker
            && row.spans[after].range.end == row.spans[after + 1].range.start
        {
            after += 1;
            continue;
        }
        break;
    }
}

/// Inline styles that W1 can create/toggle with a toolbar button or shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineStyle {
    Bold,
    Italic,
    Strikethrough,
    Code,
}

impl InlineStyle {
    /// Markdown marker used when the style is not active yet.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "*",
            Self::Strikethrough => "~~",
            Self::Code => "`",
        }
    }

    fn matches(self, run: &StyledRun) -> bool {
        match self {
            Self::Bold => run.bold,
            Self::Italic => run.italic,
            Self::Strikethrough => run.strikethrough,
            Self::Code => run.code,
        }
    }

    fn marker_char(self) -> char {
        self.marker().chars().next().unwrap_or('*')
    }
}

/// One source edit produced by a formatting/link command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatEdit {
    pub range: Range<usize>,
    pub replacement: String,
    pub cursor_after: usize,
    pub anchor_after: usize,
}

/// Toggle one inline style around the selection (or the current word/run).
///
/// The returned edit is byte-exact: only Markdown markers are added/removed,
/// all other source text is kept unchanged. Formatting is intentionally
/// conservative for nested markers: removing bold from `***text***` leaves the
/// italic run as `*text*`, removing italic leaves `**text**`.
pub fn toggle_inline_style(
    source: &str,
    selection: Range<usize>,
    style: InlineStyle,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let doc = super::markdown::parse(source);
    let runs = styled_runs(&doc);

    let active = if start == end {
        runs.iter()
            .find(|run| run.range.start <= start && start <= run.range.end && style.matches(run))
            .map(|run| (run.range.start, run.range.end))
    } else {
        let overlapping: Vec<_> = runs
            .iter()
            .filter(|run| run.range.start < end && run.range.end > start)
            .collect();
        if overlapping.is_empty() {
            None
        } else if overlapping.iter().all(|run| style.matches(run)) {
            overlapping
                .first()
                .zip(overlapping.last())
                .map(|(first, last)| (first.range.start, last.range.end))
        } else {
            None
        }
    };

    if let Some((run_start, run_end)) = active {
        // Code spans keep their backticks inside the parser range, while
        // emphasis ranges cover the text only. Remove markers from whichever
        // representation this run uses.
        if style == InlineStyle::Code {
            let run_text = source.get(run_start..run_end)?;
            let leading = run_text.chars().take_while(|c| *c == '`').count();
            let trailing = run_text.chars().rev().take_while(|c| *c == '`').count();
            let remove = leading.min(trailing);
            if remove > 0 {
                let range = run_start..run_end;
                let replacement = source.get(run_start + remove..run_end - remove)?.to_owned();
                return Some(FormatEdit {
                    cursor_after: run_end - remove,
                    anchor_after: run_start + remove,
                    range,
                    replacement,
                });
            }
        }
        let before = marker_run_before(source, run_start, style.marker_char());
        let after = marker_run_after(source, run_end, style.marker_char());
        let remove = match style {
            InlineStyle::Code => before.min(after),
            _ => style.marker().len(),
        };
        if remove > 0 && before >= remove && after >= remove {
            let range = (run_start - remove)..(run_end + remove);
            let replacement = source.get(run_start..run_end)?.to_owned();
            return Some(FormatEdit {
                range,
                replacement,
                cursor_after: run_end - remove,
                anchor_after: run_start - remove,
            });
        }
        return None;
    }

    if start == end {
        let marker = style.marker();
        let replacement = format!("{marker}{marker}");
        return Some(FormatEdit {
            range: start..end,
            replacement,
            cursor_after: start + marker.len(),
            anchor_after: start + marker.len(),
        });
    }

    let selected = source.get(start..end)?;
    let leading = selected.len() - selected.trim_start().len();
    let trailing = selected.len() - selected.trim_end().len();
    let inner_start = start + leading;
    let inner_end = end.saturating_sub(trailing);
    if inner_start >= inner_end {
        return None;
    }
    let inner = source.get(inner_start..inner_end)?;
    let marker = if style == InlineStyle::Code && inner.contains('`') {
        "``"
    } else {
        style.marker()
    };
    let replacement = format!(
        "{}{marker}{inner}{marker}{}",
        &source[start..inner_start],
        &source[inner_end..end]
    );
    Some(FormatEdit {
        range: start..end,
        replacement,
        cursor_after: inner_start + marker.len() + inner.len(),
        anchor_after: inner_start + marker.len(),
    })
}

/// Edit the link at the selection/caret using `[text](url)`.
///
/// When the caret is already inside a link, the whole existing link source is
/// replaced. Otherwise the selection (or an empty `[]()`) is wrapped.
pub fn link_edit(
    source: &str,
    selection: Range<usize>,
    text: &str,
    url: &str,
) -> Option<FormatEdit> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let selected = source.get(start..end)?;
    let text = if text.trim().is_empty() {
        if selected.is_empty() {
            url.to_owned()
        } else {
            selected.to_owned()
        }
    } else {
        text.to_owned()
    };
    if text.is_empty() {
        return None;
    }

    if start == end {
        if let Some(range) = link_source_range(source, start) {
            let replacement = format!("[{text}]({url})");
            let after = range.start + replacement.len();
            return Some(FormatEdit {
                range,
                cursor_after: after,
                anchor_after: after,
                replacement,
            });
        }
        let replacement = format!("[{text}]({url})");
        return Some(FormatEdit {
            range: start..start,
            replacement,
            cursor_after: start + text.len() + 2,
            anchor_after: start + 1,
        });
    }

    let replacement = format!("[{text}]({url})");
    let cursor_after = start + replacement.len();
    Some(FormatEdit {
        range: start..end,
        replacement,
        cursor_after,
        anchor_after: start,
    })
}

/// Prefix inserted when Enter continues a list/task item.
///
/// Returns `None` for non-list lines, empty items, or a caret inside the list
/// marker. The result starts with a newline and keeps quote prefixes,
/// indentation, bullet character and ordered-list numbering; task items
/// continue unchecked.
pub fn list_continuation(source: &str, cursor: usize) -> Option<String> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let prefix = parse_list_prefix(line)?;
    if local < prefix.content_start {
        return None;
    }
    if line.get(prefix.content_start..)?.trim().is_empty() {
        return None;
    }
    Some(format!(
        "\u{a}{}{}{}",
        &line[..prefix.quote_end],
        &line[prefix.quote_end..prefix.marker_start],
        prefix.next_marker
    ))
}

/// Range to remove when Backspace is pressed at the start of list content.
///
/// The quote prefix is kept (`> - item` becomes `> `), while indentation and
/// the list/task marker are removed. This makes one Backspace exit an empty
/// new list item instead of deleting the hidden marker one byte at a time.
pub fn list_prefix_removal(source: &str, cursor: usize) -> Option<Range<usize>> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let prefix = parse_list_prefix(line)?;
    if local != prefix.content_start {
        return None;
    }
    Some(line_start + prefix.quote_end..line_start + prefix.content_start)
}

struct ListPrefix {
    quote_end: usize,
    marker_start: usize,
    content_start: usize,
    next_marker: String,
}

fn parse_list_prefix(line: &str) -> Option<ListPrefix> {
    let mut position = 0usize;
    while line
        .get(position..)
        .is_some_and(|rest| rest.starts_with('>'))
    {
        position += 1;
        if line
            .get(position..)
            .is_some_and(|rest| rest.starts_with(' '))
        {
            position += 1;
        }
    }
    let quote_end = position;
    let rest = line.get(position..)?;
    let indent_len = rest.len() - rest.trim_start_matches([' ', '\u{9}']).len();
    let marker_start = position + indent_len;
    let marker = parse_list_marker(line.get(marker_start..)?)?;
    let content_start = marker_start + marker.marker_len;
    Some(ListPrefix {
        quote_end,
        marker_start,
        content_start,
        next_marker: marker.next_marker,
    })
}

struct ListMarker {
    marker_len: usize,
    next_marker: String,
}

fn parse_list_marker(rest: &str) -> Option<ListMarker> {
    for bullet in ['-', '*', '+'] {
        if let Some(after) = rest.strip_prefix(bullet)
            && let Some(after_space) = after.strip_prefix(' ')
        {
            let task = if after_space.starts_with("[ ]") {
                true
            } else {
                after_space.starts_with("[x]") || after_space.starts_with("[X]")
            };
            if task {
                let mut marker_len = 5;
                if after_space
                    .get(3..)
                    .is_some_and(|rest| rest.starts_with(' '))
                {
                    marker_len += 1;
                }
                return Some(ListMarker {
                    marker_len,
                    next_marker: format!("{bullet} [ ] "),
                });
            }
            return Some(ListMarker {
                marker_len: 2,
                next_marker: format!("{bullet} "),
            });
        }
    }

    let digits_len = rest
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .count();
    if digits_len > 0 {
        let number = rest.get(..digits_len)?.parse::<u64>().ok()?;
        let after = rest.get(digits_len..)?;
        if after.starts_with(". ") || after.starts_with(") ") {
            let delimiter = after.chars().next()?;
            return Some(ListMarker {
                marker_len: digits_len + 2,
                next_marker: format!("{}{delimiter} ", number.saturating_add(1)),
            });
        }
    }
    None
}

/// Minimal changed range between two versions of one source line.
///
/// The W1 hidden input only owns the current line; this helper turns the
/// native `edited` callback into a minimal controller transaction so typing
/// still merges in history and undo restores exactly what the user typed.
pub fn line_diff(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    if old == new {
        return None;
    }
    let prefix = old
        .char_indices()
        .zip(new.char_indices())
        .take_while(|((_, left), (_, right))| left == right)
        .count();
    let prefix_bytes = old
        .char_indices()
        .nth(prefix)
        .map_or(old.len(), |(offset, _)| offset);
    let suffix_chars: Vec<char> = old[prefix_bytes..]
        .chars()
        .rev()
        .zip(new[prefix_bytes..].chars().rev())
        .take_while(|(left, right)| left == right)
        .map(|(left, _)| left)
        .collect();
    let suffix_bytes: usize = suffix_chars
        .iter()
        .map(|character| character.len_utf8())
        .sum();
    let local_end = old.len().saturating_sub(suffix_bytes);
    let new_end = new.len().saturating_sub(suffix_bytes);
    let replacement = new
        .get(prefix_bytes..new_end)
        .unwrap_or_default()
        .to_owned();
    Some((prefix_bytes..local_end, replacement))
}

/// Full source range of the whitelisted link containing `offset`.
pub fn link_source_range(source: &str, offset: usize) -> Option<Range<usize>> {
    let doc = super::markdown::parse(source);
    let runs = styled_runs(&doc);
    let run = runs
        .iter()
        .find(|run| run.link.is_some() && run.range.start <= offset && offset <= run.range.end)?;
    let open = source[..run.range.start].rfind('[')?;
    if source[open..run.range.start].contains('\n') {
        return None;
    }
    let close_bracket = source[run.range.end..].find("](")? + run.range.end;
    let close_paren = source[close_bracket + 2..].find(')')? + close_bracket + 2;
    Some(open..close_paren + 1)
}

fn styled_runs(doc: &MarkdownDoc) -> Vec<StyledRun> {
    let mut runs = Vec::new();
    for block in &doc.blocks {
        collect_inline_runs(block, &mut runs);
    }
    runs.sort_by_key(|run| run.range.start);
    runs
}

fn marker_run_before(source: &str, offset: usize, marker: char) -> usize {
    source[..offset]
        .chars()
        .rev()
        .take_while(|character| *character == marker)
        .count()
}

fn marker_run_after(source: &str, offset: usize, marker: char) -> usize {
    source[offset..]
        .chars()
        .take_while(|character| *character == marker)
        .count()
}

#[derive(Debug, Clone)]
struct BlockSpan {
    range: Range<usize>,
    kind: RowKind,
    quote: usize,
    list: usize,
    readonly: bool,
}

fn collect_block_spans(block: &Block, quote: usize, list: usize, out: &mut Vec<BlockSpan>) {
    match block {
        Block::Heading { level, range, .. } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Heading(*level),
            quote,
            list,
            readonly: false,
        }),
        Block::Paragraph { range, .. } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Paragraph,
            quote,
            list,
            readonly: false,
        }),
        Block::CodeBlock { range, .. } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::CodeBlock,
            quote,
            list,
            readonly: false,
        }),
        Block::BlockQuote { blocks, range } => {
            out.push(BlockSpan {
                range: range.clone(),
                kind: RowKind::BlockQuote,
                quote,
                list,
                readonly: false,
            });
            for child in blocks {
                collect_block_spans(child, quote + 1, list, out);
            }
        }
        Block::List { items, range, .. } => {
            out.push(BlockSpan {
                range: range.clone(),
                kind: RowKind::List,
                quote,
                list,
                readonly: false,
            });
            for item in items {
                out.push(BlockSpan {
                    range: item.range.clone(),
                    kind: RowKind::ListItem,
                    quote,
                    list: list + 1,
                    readonly: false,
                });
                for child in &item.blocks {
                    collect_block_spans(child, quote, list + 1, out);
                }
            }
        }
        Block::Table { range, .. } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Table,
            quote,
            list,
            readonly: true,
        }),
        Block::Rule { range } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Rule,
            quote,
            list,
            readonly: false,
        }),
        Block::RawHtml { range, .. } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::RawHtml,
            quote,
            list,
            readonly: true,
        }),
        Block::Image { range, .. } => out.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Image,
            quote,
            list,
            readonly: true,
        }),
    }
}

fn collect_inline_runs(block: &Block, out: &mut Vec<StyledRun>) {
    match block {
        Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
            out.extend(runs.iter().cloned());
        }
        Block::BlockQuote { blocks, .. } => {
            for child in blocks {
                collect_inline_runs(child, out);
            }
        }
        Block::List { items, .. } => {
            for item in items {
                for child in &item.blocks {
                    collect_inline_runs(child, out);
                }
            }
        }
        Block::CodeBlock { .. }
        | Block::Table { .. }
        | Block::Rule { .. }
        | Block::RawHtml { .. }
        | Block::Image { .. } => {}
    }
}

fn row_metrics(kind: RowKind) -> (f32, f32) {
    match kind {
        RowKind::Heading(1) => (28.0, 42.0),
        RowKind::Heading(2) => (24.0, 36.0),
        RowKind::Heading(3) => (20.0, 30.0),
        RowKind::Heading(4) => (17.0, 26.0),
        RowKind::Heading(5) => (15.0, 23.0),
        RowKind::Heading(_) => (14.0, 22.0),
        RowKind::CodeBlock => (13.0, 19.0),
        RowKind::Table | RowKind::Image | RowKind::RawHtml => (13.0, 20.0),
        RowKind::Rule => (12.0, 18.0),
        RowKind::Paragraph
        | RowKind::List
        | RowKind::ListItem
        | RowKind::BlockQuote
        | RowKind::Blank => (14.0, 21.0),
    }
}

fn style_line(
    text: &str,
    kind: RowKind,
    readonly: bool,
    line_start: usize,
    runs: &[StyledRun],
) -> Vec<StyleSpan> {
    if text.is_empty() {
        return Vec::new();
    }
    if readonly {
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            url: None,
            marker: false,
        }];
    }
    if kind == RowKind::CodeBlock {
        let marker = text.trim_start().starts_with("```") || text.trim_start().starts_with("~~~");
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: true,
            link: false,
            url: None,
            marker,
        }];
    }
    if kind == RowKind::Rule {
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            url: None,
            marker: true,
        }];
    }

    let mut run_index = runs.partition_point(|run| run.range.end <= line_start);
    let mut spans: Vec<StyleSpan> = Vec::new();
    for (local, character) in text.char_indices() {
        let offset = line_start + local;
        while run_index < runs.len() && runs[run_index].range.end <= offset {
            run_index += 1;
        }
        let run = runs
            .get(run_index)
            .filter(|run| run.range.start <= offset && offset < run.range.end);
        let mut style = run.map_or(
            StyleSpan {
                range: 0..0,
                bold: false,
                italic: false,
                strikethrough: false,
                code: false,
                link: false,
                url: None,
                marker: true,
            },
            |run| StyleSpan {
                range: 0..0,
                bold: run.bold,
                italic: run.italic,
                strikethrough: run.strikethrough,
                code: run.code,
                link: run.link.is_some(),
                url: run.link.clone(),
                marker: false,
            },
        );
        if style.marker {
            // Blank-looking lines inside a block still keep their context, but
            // leading whitespace should not be brighter than syntax markers.
            style.bold = false;
            style.italic = false;
            style.strikethrough = false;
            style.code = false;
            style.link = false;
            style.url = None;
        }
        let start = local;
        let end = local + character.len_utf8();
        style.range = start..end;
        if let Some(last) = spans.last_mut()
            && last.range.end == style.range.start
            && last.same_style(&style)
        {
            last.range.end = style.range.end;
        } else {
            spans.push(style);
        }
    }
    split_inline_code_markers(spans, text, kind)
}

/// Inline code spans keep their backticks in the parser range. Treat the
/// delimiter runs as markers so they hide on inactive rows and reveal only
/// when the caret reaches them, like `**`/`~~`/link brackets.
fn split_inline_code_markers(spans: Vec<StyleSpan>, text: &str, kind: RowKind) -> Vec<StyleSpan> {
    if kind == RowKind::CodeBlock {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len());
    for span in spans {
        if !span.code || span.marker {
            out.push(span);
            continue;
        }
        let Some(slice) = text.get(span.range.clone()) else {
            out.push(span);
            continue;
        };
        let leading = slice.len() - slice.trim_start_matches('`').len();
        let trailing = slice.len() - slice.trim_end_matches('`').len();
        if leading == 0 && trailing == 0 {
            out.push(span);
            continue;
        }
        let inner_start = span.range.start + leading;
        let inner_end = span.range.end.saturating_sub(trailing);
        if leading > 0 {
            out.push(marker_span(span.range.start..inner_start));
        }
        if inner_start < inner_end {
            out.push(StyleSpan {
                range: inner_start..inner_end,
                ..span.clone()
            });
        }
        if trailing > 0 {
            out.push(marker_span(inner_end..span.range.end));
        }
    }
    out
}

fn marker_span(range: Range<usize>) -> StyleSpan {
    StyleSpan {
        range,
        bold: false,
        italic: false,
        strikethrough: false,
        code: false,
        link: false,
        url: None,
        marker: true,
    }
}

fn columns_of(text: &str) -> f32 {
    text.chars().map(character_cells).sum()
}

fn columns_up_to(text: &str, local: usize) -> f32 {
    let local = local.min(text.len());
    let mut columns = 0.0;
    for (offset, character) in text.char_indices() {
        if offset >= local {
            break;
        }
        columns += character_cells(character);
    }
    columns
}

fn local_at_column(text: &str, target: f32) -> usize {
    if target <= 0.0 {
        return 0;
    }
    let mut columns = 0.0;
    for (offset, character) in text.char_indices() {
        let width = character_cells(character);
        if columns + width > target + 0.01 {
            return offset;
        }
        columns += width;
        if columns >= target - 0.01 {
            return offset + character.len_utf8();
        }
    }
    text.len()
}

fn character_cells(character: char) -> f32 {
    if character == '\t' {
        return 4.0;
    }
    if is_emoji(character) {
        return 12.0 / 7.0;
    }
    match character.width() {
        Some(2) => 12.0 / 7.0,
        Some(1) => 1.0,
        Some(0) => 0.0,
        _ => 1.0,
    }
}

fn is_emoji(character: char) -> bool {
    matches!(
        character as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF
    )
}

fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn previous_grapheme(text: &str, offset: usize) -> usize {
    text[..offset]
        .graphemes(true)
        .next_back()
        .map_or(0, |grapheme| offset - grapheme.len())
}

fn next_grapheme(text: &str, offset: usize) -> usize {
    text[offset..]
        .graphemes(true)
        .next()
        .map_or(text.len(), |grapheme| offset + grapheme.len())
}

fn word_left(text: &str, offset: usize) -> usize {
    let mut offset = offset;
    while offset > 0 {
        let previous = previous_grapheme(text, offset);
        if text[previous..offset].chars().all(char::is_whitespace) {
            offset = previous;
        } else {
            break;
        }
    }
    while offset > 0 {
        let previous = previous_grapheme(text, offset);
        if text[previous..offset]
            .chars()
            .all(|character| !character.is_whitespace())
        {
            offset = previous;
        } else {
            break;
        }
    }
    offset
}

fn word_right(text: &str, offset: usize) -> usize {
    let mut offset = offset;
    while offset < text.len() {
        let next = next_grapheme(text, offset);
        if text[offset..next].chars().all(char::is_whitespace) {
            offset = next;
        } else {
            break;
        }
    }
    while offset < text.len() {
        let next = next_grapheme(text, offset);
        if text[offset..next]
            .chars()
            .all(|character| !character.is_whitespace())
        {
            offset = next;
        } else {
            break;
        }
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::markdown;

    const SAMPLE: &str = "# 标题\n\n段落 **粗体** 与 `code`。\n\n- 项目\n  - 嵌套\n\n> 引用\n\n```rust\nfn main() {}\n```\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n![图](x.png)\n";

    fn layout(source: &str) -> WysiwygLayout {
        WysiwygLayout::build(source, &markdown::parse(source))
    }

    #[test]
    fn rows_cover_every_source_line_and_keep_markers() {
        let source = SAMPLE;
        let layout = layout(source);
        assert_eq!(layout.row_count(), source.lines().count() + 1);
        assert_eq!(layout.rows[0].text, "# 标题");
        assert_eq!(layout.rows[0].kind, RowKind::Heading(1));
        assert!(layout.rows[0].spans.iter().any(|span| span.marker));
        assert!(!layout.rows[0].spans.iter().any(|span| span.bold));
        assert!(
            layout
                .rows
                .iter()
                .any(|row| row.kind == RowKind::CodeBlock && row.spans[0].code)
        );
        let paragraph = layout
            .rows
            .iter()
            .find(|row| row.text.contains("行内代码") || row.text.contains("`code`"))
            .expect("inline code row");
        assert!(
            paragraph
                .spans
                .iter()
                .any(|span| span.marker && paragraph.text[span.range.clone()].contains('`'))
        );
        assert!(
            layout
                .rows
                .iter()
                .any(|row| row.kind == RowKind::Table && row.readonly)
        );
        assert!(layout.rows.last().unwrap().text.is_empty());
    }

    #[test]
    fn caret_and_hit_test_round_trip_for_ascii_and_cjk() {
        let source = "abc 中文😀 end\nsecond";
        let layout = layout(source);
        for (offset, _) in source
            .char_indices()
            .chain(std::iter::once((source.len(), ' ')))
        {
            let caret = layout.caret(offset);
            let result = layout.offset_for_row_col(caret.row, caret.column);
            assert_eq!(result, offset, "offset {offset} via {caret:?}");
        }
        let caret = layout.caret(source.find('中').unwrap());
        let hit = layout.hit_test(caret.x + 1.0, caret.y + 1.0);
        assert_eq!(hit, source.find('中').unwrap());
    }

    #[test]
    fn monospace_metrics_match_the_ui_font_assumptions() {
        let layout = layout("a中😀");
        let row = &layout.rows[0];
        let cell = row.char_width();
        assert!((row.x_at_source(1) - (row.content_x + cell)).abs() < 0.01);
        let cjk = 12.0 / 7.0;
        assert!((row.x_at_source(4) - (row.content_x + (1.0 + cjk) * cell)).abs() < 0.01);
        assert!((row.x_at_source(8) - (row.content_x + (1.0 + 2.0 * cjk) * cell)).abs() < 0.01);
    }

    #[test]
    fn selection_geometry_spans_lines_and_skips_empty_selection() {
        let layout = layout("one\ntwo\nthree");
        assert!(layout.selection_for_row(0, &(0..0)).is_none());
        let (x1, x2) = layout.selection_for_row(0, &(1..7)).unwrap();
        assert!(x2 > x1);
        let rows = layout.selection_row_range(&(1..7)).unwrap();
        assert_eq!(rows, 0..=1);
    }

    #[test]
    fn caret_movement_uses_graphemes_and_visual_columns() {
        let source = "a😀e\n第二行";
        let layout = layout(source);
        assert_eq!(layout.move_caret(source, 1, CaretMotion::Right), 5);
        assert_eq!(layout.move_caret(source, 5, CaretMotion::Left), 1);
        assert_eq!(layout.move_caret(source, 0, CaretMotion::Down), 7);
        assert_eq!(layout.move_caret(source, 7, CaretMotion::LineStart), 7);
        assert_eq!(
            layout.move_caret(source, 7, CaretMotion::LineEnd),
            source.len()
        );
    }

    #[test]
    fn link_offsets_expose_the_whitelisted_destination() {
        let source = "前 [示例](https://example.com/a) 后";
        let layout = layout(source);
        let link_start = source.find("示例").unwrap();
        assert_eq!(layout.link_at(link_start), Some("https://example.com/a"));
        assert_eq!(layout.link_at(0), None);
    }

    #[test]
    fn readonly_blocks_reject_edits() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\ntext";
        let layout = layout(source);
        let table_start = 0;
        let table_end = source.find("\n\ntext").unwrap();
        assert!(!layout.is_editable_range(&(table_start..table_start)));
        assert!(!layout.is_editable_range(&(table_start..table_end)));
        let text_start = source.find("text").unwrap();
        assert!(layout.is_editable_range(&(text_start..text_start)));
    }

    #[test]
    fn bold_toggle_wraps_selection_and_removes_existing_markers() {
        let source = "hello world";
        let edit = toggle_inline_style(source, 6..11, InlineStyle::Bold).unwrap();
        assert_eq!(edit.range, 6..11);
        assert_eq!(edit.replacement, "**world**");

        let formatted = "hello **world**";
        let edit = toggle_inline_style(formatted, 8..13, InlineStyle::Bold).unwrap();
        assert_eq!(edit.range, 6..15);
        assert_eq!(edit.replacement, "world");
        assert_eq!(&formatted[edit.range.clone()], "**world**");
    }

    #[test]
    fn italic_toggle_on_bold_text_keeps_bold_markers() {
        let source = "**bold**";
        let edit = toggle_inline_style(source, 2..6, InlineStyle::Italic).unwrap();
        assert_eq!(edit.replacement, "*bold*");
        assert_eq!(
            format!(
                "{}{}{}",
                &source[..edit.range.start],
                edit.replacement,
                &source[edit.range.end..]
            ),
            "***bold***"
        );

        let combined = "***text***";
        let edit = toggle_inline_style(combined, 3..7, InlineStyle::Italic).unwrap();
        assert_eq!(edit.range, 2..8);
        assert_eq!(edit.replacement, "text");
        assert_eq!(
            format!(
                "{}{}{}",
                &combined[..edit.range.start],
                edit.replacement,
                &combined[edit.range.end..]
            ),
            "**text**"
        );
    }

    #[test]
    fn inline_code_and_strike_toggle() {
        let edit = toggle_inline_style("a b c", 2..3, InlineStyle::Code).unwrap();
        assert_eq!(edit.replacement, "`b`");
        let edit = toggle_inline_style("a `b` c", 2..5, InlineStyle::Code).unwrap();
        assert_eq!(edit.range, 2..5);
        assert_eq!(edit.replacement, "b");
        let strike = toggle_inline_style("done", 0..4, InlineStyle::Strikethrough).unwrap();
        assert_eq!(strike.replacement, "~~done~~");
    }

    #[test]
    fn link_edit_wraps_selection_and_replaces_existing_link() {
        let source = "see text here";
        let edit = link_edit(source, 4..8, "text", "https://example.com").unwrap();
        assert_eq!(edit.replacement, "[text](https://example.com)");

        let linked = "see [text](https://old.example) here";
        let caret = linked.find("text").unwrap();
        let edit = link_edit(linked, caret..caret, "new", "https://new.example").unwrap();
        assert_eq!(&linked[edit.range.clone()], "[text](https://old.example)");
        assert_eq!(edit.replacement, "[new](https://new.example)");
    }

    #[test]
    fn visible_markers_follow_the_caret_not_the_whole_line() {
        let source = "# 标题 **粗体** 文本";
        let layout = layout(source);
        let row = &layout.rows[0];
        assert!(
            visible_markers_for_caret(row, 0)
                .iter()
                .any(|range| range.start == 0)
        );
        let middle = source.find('题').unwrap();
        let visible = visible_markers_for_caret(row, middle);
        assert!(visible.iter().any(|range| range.start == 0));
        assert_eq!(visible.len(), 1);

        let bold = source.find('粗').unwrap();
        let visible = visible_markers_for_caret(row, bold);
        assert!(visible.iter().any(|range| range.end == bold));
        assert!(
            visible
                .iter()
                .any(|range| range.start == bold + "粗体".len())
        );
        assert!(visible.iter().any(|range| range.start == 0));

        let task = "- [ ] todo";
        let task_layout = WysiwygLayout::build(task, &markdown::parse(task));
        let task_row = &task_layout.rows[0];
        assert!(
            visible_markers_for_caret(task_row, 0)
                .iter()
                .any(|range| range.start == 0)
        );
        let task_content = task.find("todo").unwrap();
        assert!(visible_markers_for_caret(task_row, task_content).is_empty());

        let strike = "~~删除线~~、后续";
        let strike_layout = WysiwygLayout::build(strike, &markdown::parse(strike));
        let strike_row = &strike_layout.rows[0];
        let strike_end = strike.find('、').unwrap();
        for caret in [0, 1, 2, 5, strike_end - 1, strike_end] {
            let visible = visible_markers_for_caret(strike_row, caret);
            assert!(
                visible.iter().any(|range| range.start == 0),
                "opening marker for caret {caret}: {visible:?}"
            );
            assert!(
                visible.iter().any(|range| range.end == strike_end),
                "closing marker for caret {caret}: {visible:?}"
            );
        }
    }

    #[test]
    fn hidden_markers_map_display_columns_back_to_source() {
        let source = "a **b** c";
        let layout = layout(source);
        let row = &layout.rows[0];
        let b = source.find('b').unwrap();
        assert!(row.is_marker_at(source.find('*').unwrap()));
        assert_eq!(row.display_columns_up_to(b, true), 2.0);
        assert_eq!(row.local_at_display_column(2.0, true), b);
        assert!(row.display_x_at_source(b, true) < row.x_at_source(b));
        let (x1, x2) = layout
            .selection_for_row_with_markers(0, &(b..b + 1), true)
            .unwrap();
        assert!((x2 - x1 - row.char_width()).abs() < 0.01);
    }

    #[test]
    fn list_continuation_preserves_marker_indent_and_numbering() {
        assert_eq!(
            list_continuation("- item", "- item".len()).as_deref(),
            Some("\u{a}- ")
        );
        assert_eq!(
            list_continuation("  * item", "  * item".len()).as_deref(),
            Some("\u{a}  * ")
        );
        assert_eq!(
            list_continuation("1. item", "1. item".len()).as_deref(),
            Some("\u{a}2. ")
        );
        assert_eq!(
            list_continuation("1) item", "1) item".len()).as_deref(),
            Some("\u{a}2) ")
        );
        assert_eq!(
            list_continuation("- [x] done", "- [x] done".len()).as_deref(),
            Some("\u{a}- [ ] ")
        );
        assert_eq!(
            list_continuation("> - item", "> - item".len()).as_deref(),
            Some("\u{a}> - ")
        );
        assert_eq!(list_continuation("- abc", 4).as_deref(), Some("\u{a}- "));
        assert!(list_continuation("plain", 5).is_none());
        assert!(list_continuation("- ", 2).is_none());

        assert_eq!(list_prefix_removal("- item", 2), Some(0..2));
        assert_eq!(list_prefix_removal("- [ ] ", 6), Some(0..6));
        assert_eq!(list_prefix_removal("> - item", 4), Some(2..4));
        assert!(list_prefix_removal("- item", 0).is_none());
        assert!(list_prefix_removal("plain", 1).is_none());
    }

    #[test]
    fn line_diff_is_minimal_and_grapheme_safe() {
        let (range, replacement) = line_diff("abc", "abXc").unwrap();
        assert_eq!(range, 2..2);
        assert_eq!(replacement, "X");

        let (range, replacement) = line_diff("abc", "ac").unwrap();
        assert_eq!(range, 1..2);
        assert_eq!(replacement, "");

        let (range, replacement) = line_diff("你好", "你😀好").unwrap();
        assert_eq!(range, 3..3);
        assert_eq!(replacement, "😀");
        assert!(line_diff("same", "same").is_none());
    }

    #[test]
    fn visible_rows_are_bounded() {
        let source = (0..200)
            .map(|index| format!("line {index}\n"))
            .collect::<String>();
        let layout = layout(&source);
        let visible = layout.visible_rows(100.0, 200.0);
        assert!(!visible.is_empty());
        assert!(visible.end - visible.start < 30);
    }
}
