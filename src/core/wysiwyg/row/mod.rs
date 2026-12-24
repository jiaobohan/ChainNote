//! Row model types and row geometry/display methods.

use super::*;

mod table;
/// Horizontal padding inside the editor content area.
pub const PADDING_X: f32 = 18.0;
/// Design fallback for the ASCII cell advance (fraction of the em).
///
/// The UI replaces this with the measured advance on the first layout pass;
/// headless callers keep it so layout stays deterministic. It was calibrated
/// against Cascadia Mono on Windows (the measured value is close to 0.586 em).
pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0;
/// High bit of [`Row::code_syntax`] marking the first content row of a block.
pub(crate) const CODE_SYNTAX_FIRST: u8 = 0x80;
/// [`Row::code_syntax`] sentinel for an opening/closing fence delimiter row.
pub(crate) const CODE_SYNTAX_FENCE: u8 = 0x40;
/// Encode a fenced code block's recognized language and block-start flag.
pub(crate) fn encode_code_syntax(language: Language, first: bool) -> u8 {
    let index = (language.index() + 1) as u8;
    debug_assert!(index <= !CODE_SYNTAX_FIRST);
    index | if first { CODE_SYNTAX_FIRST } else { 0 }
}
/// Extra left indent per block quote level.
///
/// The reference layout places the first quote bar on the writing column's
/// text edge and indents the quote text by one bar step.
pub const QUOTE_INDENT: f32 = 16.0;
/// Extra left indent per list level.
///
/// Matches the reference's list geometry: the bullet sits just right of the
/// text edge and the item text starts one full indent further right.
pub const LIST_INDENT: f32 = 30.0;
/// Extra left padding for the text inside a fenced/indented code block.
///
/// The code background stays on the writing column's text edge while the
/// source text is inset like the reference code card.
pub const CODE_INDENT: f32 = 16.0;
/// Width of the in-place footnote number badge box (design pixels).
pub const FOOTNOTE_BADGE_WIDTH: f32 = 16.0;
/// Horizontal offset for an in-place footnote definition block.
///
/// The badge keeps its original position hanging immediately left of the
/// card/body; shifting the whole definition right by the badge width keeps
/// that badge inside the writing column instead of the left margin.
pub const FOOTNOTE_INDENT: f32 = FOOTNOTE_BADGE_WIDTH;
/// Superscript citation size relative to the row's editor font.
///
/// The source `[^1]` is replaced by a smaller raised number on inactive rows;
/// the caret row reveals the source. Both the layout width and the painted
/// `Text` font size use this scale.
pub const FOOTNOTE_CHIP_SCALE: f32 = 0.7;
/// Distance between decorative quote bars (design pixels).
///
/// Matches [`QUOTE_INDENT`], so the last bar keeps a constant gap before the
/// content for every nesting depth.
pub(crate) const QUOTE_BAR_STEP: f32 = QUOTE_INDENT;
/// Horizontal padding inside one rendered table cell (design pixels).
pub const TABLE_CELL_PADDING_X: f32 = 8.0;
/// Minimum rendered table column width (design pixels).
pub(crate) const TABLE_MIN_COLUMN_WIDTH: f32 = 54.0;
/// Space reserved after a table for the right-edge add-column control.
pub(crate) const TABLE_ACTION_WIDTH: f32 = 32.0;
/// Height of the alignment/delimiter line between a table header and body.
pub(crate) const TABLE_DELIMITER_HEIGHT: f32 = 1.0;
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
    /// Leading YAML front matter shown as a literal metadata card.
    FrontMatter,
    RawHtml,
    /// Link reference definition (`[label]: destination`).
    ///
    /// Definitions produce no parser events, so the model records their source
    /// spans; the line collapses to its label and becomes editable while the
    /// caret is on it.
    ReferenceDefinition,
    /// First line of an in-place footnote definition.
    ///
    /// The `[^label]:` prefix is hidden while the row is inactive and editable
    /// on the caret row; the body and following lines are ordinary editable
    /// prose.
    FootnoteDefinition,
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
            Self::FrontMatter => "front-matter",
            Self::RawHtml => "raw-html",
            Self::ReferenceDefinition => "reference-definition",
            Self::FootnoteDefinition => "footnote-definition",
            Self::Rule => "rule",
            Self::Blank => "blank",
        }
    }

    /// Whether this block keeps Wysiwyg rendering but rejects source edits.
    ///
    /// Image rows are not read-only: their thumbnail is the inactive render,
    /// and the caret reveals an editable raw Markdown line.
    pub fn is_readonly(self) -> bool {
        matches!(self, Self::Table | Self::FrontMatter)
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
    /// Whether this span is rendered as a link. This includes rejected
    /// destinations (unsafe schemes) so link syntax stays visually distinct
    /// from plain text; local paths and heading anchors are openable.
    pub link: bool,
    /// Resolved footnote reference (`[^label]`).
    ///
    /// Kept separate from `link` so the UI can paint citations with their own
    /// color and superscript while link navigation stays unchanged.
    pub footnote: bool,
    /// Number rendered for a resolved footnote reference.
    pub footnote_number: Option<usize>,
    /// Classified destination of an openable link, if any. The app layer
    /// resolves local targets; rejected links keep `None`.
    pub url: Option<Arc<LinkTarget>>,
    /// Syntax marker (`#`, `**`, list prefix, quote prefix, ...).
    pub marker: bool,
    /// Inline local-image metadata (`![alt](destination)`).
    ///
    /// Image syntax is a hidden marker on inactive rows and becomes a bounded
    /// inline image box; the caret reveals the source for editing. The model
    /// never resolves or loads the destination.
    pub image: Option<Arc<ImageInfo>>,
}
impl StyleSpan {
    pub(crate) fn same_style(&self, other: &Self) -> bool {
        if self.image.is_some() || other.image.is_some() {
            // Adjacent image spans must stay separate so each keeps its own
            // source range and metadata.
            return false;
        }
        self.bold == other.bold
            && self.italic == other.italic
            && self.strikethrough == other.strikethrough
            && self.code == other.code
            && self.link == other.link
            && self.footnote == other.footnote
            && self.footnote_number == other.footnote_number
            && self.url == other.url
            && self.marker == other.marker
    }
}
/// One visual line produced by soft wrapping inside a source row.
///
/// `start`/`end` are row-local byte offsets on grapheme boundaries. A source
/// row always has at least one visual line (an empty row has `0..0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualLine {
    pub start: usize,
    pub end: usize,
}
/// Stored visual-line ranges for one row.
///
/// Most source rows have exactly one visual line. Keeping that line inline
/// avoids one heap allocation per row, which dominated the 10 MB footprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisualLines {
    One(VisualLine),
    Many(Box<[VisualLine]>),
}
impl VisualLines {
    pub(crate) fn from_vec(lines: Vec<VisualLine>) -> Self {
        if lines.len() == 1 {
            Self::One(lines[0])
        } else {
            Self::Many(lines.into_boxed_slice())
        }
    }
}
impl std::ops::Deref for VisualLines {
    type Target = [VisualLine];

    fn deref(&self) -> &Self::Target {
        match self {
            Self::One(line) => std::slice::from_ref(line),
            Self::Many(lines) => lines,
        }
    }
}
impl std::ops::Index<usize> for VisualLines {
    type Output = VisualLine;

    fn index(&self, index: usize) -> &Self::Output {
        &std::ops::Deref::deref(self)[index]
    }
}
/// Selection geometry on one visual line, relative to the row's content x.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionSegment {
    pub line: usize,
    pub x1: f32,
    pub x2: f32,
}
/// Caret position inside a source row after soft wrapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretPosition {
    pub row: usize,
    /// Visual line index inside the row.
    pub line: usize,
    /// Row-local byte offset.
    pub local: usize,
    /// Raw character-cell column inside the visual line (markers included).
    pub column: f32,
}
/// Render metadata for one physical row of a GFM table.
///
/// `grid` is shared by every row in the same table; `row` indexes the physical
/// header/delimiter/body line and `widths` holds the measured column widths.
#[derive(Debug, Clone)]
pub struct TableRowInfo {
    pub grid: Arc<TableGrid>,
    pub row: usize,
    pub widths: Arc<[f32]>,
    pub total_width: f32,
    /// Stable ordinal of the table inside this layout snapshot.
    ///
    /// Every physical row of one table shares the same index, so the UI can
    /// keep one horizontal scroll offset per table while the lazy row model
    /// instantiates rows independently.
    pub table_index: usize,
}
/// Geometry for the hover "add row" control on the blank line after a table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableAfterInfo {
    pub indent: f32,
    pub width: f32,
}
impl TableRowInfo {
    pub fn kind(&self) -> TableRowKind {
        self.grid
            .rows
            .get(self.row)
            .map_or(TableRowKind::Body, |row| row.kind)
    }

    pub fn cells(&self) -> &[crate::core::markdown::TableCellInfo] {
        self.grid
            .rows
            .get(self.row)
            .map_or(&[], |row| row.cells.as_slice())
    }

    /// Whether this row owns the table's horizontal scrollbar.
    ///
    /// The bar is painted at the bottom of the last non-delimiter row. A
    /// header-only table still needs one, so the 1 px delimiter row is never
    /// chosen.
    pub fn is_scrollbar_row(&self) -> bool {
        self.grid
            .rows
            .iter()
            .rposition(|row| row.kind != TableRowKind::Delimiter)
            == Some(self.row)
    }
}
/// Fixed visual height of a standalone local image row.
///
/// The image is drawn with `ImageFit.contain` inside this height so scrolling,
/// caret geometry and the lazy row model stay independent of the image's
/// natural size. The value is in logical pixels and is not scaled with the
/// editor font.
pub const IMAGE_ROW_HEIGHT: f32 = 180.0;
/// Width of one inline image box in em units.
///
/// Inline images share one bounded slot so layout never depends on the
/// intrinsic pixel size (and therefore never performs file I/O in `core`). The
/// Slint renderer keeps the aspect ratio inside the slot with `ImageFit.contain`.
pub const INLINE_IMAGE_WIDTH_EM: f32 = 1.5;
/// Height of one inline image box in em units.
pub const INLINE_IMAGE_HEIGHT_EM: f32 = 1.25;
/// Wrap ranges derived from one inline link source.
///
/// `atomic` covers `[label](` so the label moves as one unit; `url` is the
/// destination between `](` and `)`, which may break at any grapheme when the
/// link source is visible on the active row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkWrapRanges {
    pub(crate) atomic: Range<usize>,
    pub(crate) url: Range<usize>,
}
/// Per-row wrap measurement state for the current marker visibility.
#[derive(Debug, Default)]
pub(crate) struct WrapMask {
    /// Markdown markers that are currently hidden and therefore zero-width.
    pub(crate) hidden: Vec<Range<usize>>,
    /// Hidden footnote citations replaced by an atomic superscript chip:
    /// source range plus the chip's display width in columns.
    pub(crate) chips: Vec<(Range<usize>, f32)>,
    /// Link label prefixes that must not be split.
    pub(crate) atomic: Vec<Range<usize>>,
    /// Visible link destinations that may break at any grapheme boundary.
    pub(crate) break_anywhere: Vec<Range<usize>>,
}
/// Footnote metadata for the first line of an in-place definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteRowInfo {
    /// Definition label as written (no brackets or `^`).
    pub label: String,
    /// First-reference number; `None` when nothing references the definition.
    pub number: Option<usize>,
    /// `[^label]:` marker on the definition's first line.
    ///
    /// The range is relative to the row's `source_start`, so moving the row
    /// with an incremental edit cannot leave the marker behind. It drives the
    /// caret-row reveal, the inactive number badge and the jump target that
    /// skips the prefix when a citation opens its definition.
    pub prefix: Range<usize>,
}
/// A source line ready for rich rendering.
///
/// Rows do not store document-global coordinates. A [`RowStore`] keeps rows
/// in chunked blocks and exposes document offsets/tops/visual indices through
/// [`RowView`] and layout accessors, so inserting a row never walks or shifts
/// the remaining rows.
#[derive(Debug, Clone)]
pub struct Row {
    /// Visual height of the row (sum of its visual lines).
    pub height: f32,
    pub line_height: f32,
    /// Raw character-cell columns of `text` (Markdown markers included).
    pub raw_columns: f32,
    /// Left content offset (padding + quote/list indentation).
    pub content_x: f32,
    /// Advance width of one monospace cell at this row's font size.
    pub char_width: f32,
    pub kind: RowKind,
    pub level: u8,
    /// Compact syntax metadata for a fenced code block content row.
    ///
    /// Zero means no code highlighting; otherwise it encodes the recognized
    /// fence language and whether this is the block's first content row.
    pub(crate) code_syntax: u8,
    pub quote_depth: usize,
    pub list_depth: usize,
    pub readonly: bool,
    /// Hidden by a collapsed block (leading front matter today).
    ///
    /// Hidden rows keep their source range, text, spans and visual lines so
    /// caret/selection mapping stays byte-exact, but they contribute no visual
    /// height and are never hit-tested.
    pub hidden: bool,
    /// Footnote definition metadata for the first line of a definition.
    ///
    /// The marker (`[^label]:`) is hidden while the row is inactive; the
    /// bridge paints the number in the indent column so the body reads as
    /// content. The caret row reveals the prefix so it can be edited like
    /// ordinary source text.
    pub footnote: Option<Arc<FootnoteRowInfo>>,
    /// True for every non-blank source row inside an in-place footnote
    /// definition. The first line also carries `footnote`; this flag lets the
    /// bridge paint the whole definition as one card.
    pub footnote_body: bool,
    /// True for the plain Source-mode layout. Such rows are always editable
    /// prose; marker/blank-line heuristics from Markdown layout must not force
    /// a full-document rebuild after every keystroke.
    pub plain: bool,
    pub font_size: f32,
    /// Layout scale relative to the design baseline (for indent geometry).
    pub font_scale: f32,
    /// Font advances used for CJK/emoji/space geometry on this row.
    pub metrics: FontMetrics,
    /// Soft-wrapped visual lines. Always non-empty.
    pub visual_lines: VisualLines,
    /// Whether this row is the underline of a Setext heading.
    pub setext_underline: bool,
    /// Table renderer metadata; `None` for ordinary source lines.
    ///
    /// Boxed because only table physical rows need it; keeping the ~48-byte
    /// struct inline in every row dominated the 10 MB document footprint.
    pub table: Option<Box<TableRowInfo>>,
    /// Geometry for the "add row" control on the blank line after a table.
    pub table_after: Option<TableAfterInfo>,
    /// Fallback "add row" control on the last table row when no blank line
    /// follows the table (EOF or a directly adjacent block).
    pub table_add_row: bool,
    /// Local image metadata; `None` for ordinary rows and for inline images
    /// that share a line with text.
    pub image: Option<Arc<ImageInfo>>,
    pub spans: Box<[StyleSpan]>,
    /// Source line text (without the terminating newline).
    pub text: String,
}

impl Row {
    /// Monospace advance width used by this row.
    pub fn char_width(&self) -> f32 {
        self.char_width
    }

    /// Font advances used for this row's CJK/emoji/space geometry.
    pub fn metrics(&self) -> FontMetrics {
        self.metrics
    }

    /// Fence language and block-start flag for a highlighted fenced code row.
    ///
    /// Returns `None` for prose rows, fence delimiter rows, indented code
    /// blocks and fences with an unsupported or missing info string.
    pub fn code_highlight(&self) -> Option<(Language, bool)> {
        let raw = self.code_syntax;
        if raw == 0 || raw == CODE_SYNTAX_FENCE {
            return None;
        }
        let first = raw & CODE_SYNTAX_FIRST != 0;
        let index = (raw & !(CODE_SYNTAX_FIRST | CODE_SYNTAX_FENCE)).checked_sub(1)? as usize;
        Some((Language::from_index(index)?, first))
    }

    /// Whether this row is an opening or closing fence delimiter.
    pub(crate) fn is_code_fence(&self) -> bool {
        self.code_syntax == CODE_SYNTAX_FENCE
    }

    /// Row-local byte offset where fenced code content starts.
    ///
    /// Hides container prefixes (quote markers and list continuation indent)
    /// while keeping spaces that belong to the code content itself. Only used
    /// for rows carrying [`Self::code_highlight`] metadata.
    pub fn code_content_start(&self) -> usize {
        let len = self.text.len();
        let base = self
            .spans
            .iter()
            .find(|span| !span.marker)
            .map_or(0, |span| span.range.start)
            .min(len);
        let quote_prefix = if base == 0 && self.quote_depth > 0 {
            leading_quote_prefix_end(&self.text).unwrap_or(0)
        } else {
            0
        };
        let start = base.max(quote_prefix).min(len);
        if self.text.is_char_boundary(start) {
            start
        } else {
            0
        }
    }

    /// X positions of the decorative quote bars for this row.
    ///
    /// The bars start on the writing column's text edge (the body/heading
    /// left edge) and step inward with [`QUOTE_INDENT`], matching the reference
    /// layout where the first bar aligns with the body text and the quote text
    /// is indented by one step.
    ///
    /// The UI hides these bars on a row whose literal `>` prefix is currently
    /// revealed, so the source marker and the bar never duplicate each other.
    pub fn quote_bar_positions(&self) -> Vec<f32> {
        let block_left = (PADDING_X
            + if self.footnote_body {
                FOOTNOTE_INDENT
            } else {
                0.0
            })
            * self.font_scale;
        (0..self.quote_depth)
            .map(|level| block_left + level as f32 * QUOTE_BAR_STEP * self.font_scale)
            .collect()
    }

    /// Distance from the list text left edge to the list marker/bullet box,
    /// scaled with the editor font like [`LIST_INDENT`].
    pub fn list_indent(&self) -> f32 {
        LIST_INDENT * self.font_scale
    }

    /// Horizontal offset added to an in-place footnote definition block
    /// (badge, card and text), scaled with the editor font like
    /// [`FOOTNOTE_INDENT`].
    pub fn footnote_indent(&self) -> f32 {
        FOOTNOTE_INDENT * self.font_scale
    }

    /// Left edge of the text flow for one visual line.
    ///
    /// Inactive rows use the rich-text content indent. When an active
    /// heading/list/quote row reveals its block prefix, the prefix starts on
    /// the plain-text column ([`PADDING_X`]) on the first visual line and the
    /// following text advances by the source prefix cells. Wrapped
    /// continuation lines start after that revealed prefix, so they stay
    /// aligned with the first line's text instead of hanging under the marker.
    /// Code fences/rules keep their content edge, and task rows keep the rich
    /// indent while their checkbox is shown.
    pub fn visible_text_start(&self, visible_markers: &[Range<usize>], line: usize) -> f32 {
        let prefix_width = self.visible_block_prefix_width(visible_markers);
        if prefix_width <= 0.0 {
            return self.content_x;
        }
        // A normal revealed block prefix starts on the plain-text column.
        // When the first marker is only hidden container/heading indentation
        // (list continuation heading), even a revealed indent keeps the
        // prefix at the row's rich-text content column instead.
        let first_visible = self.spans.first().is_some_and(|span| {
            span.marker
                && span.image.is_none()
                && !self.span_text_is_whitespace(span)
                && visible_markers
                    .iter()
                    .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        });
        let prefix_start = if first_visible {
            PADDING_X * self.font_scale
        } else {
            self.content_x
        };
        if line == 0 {
            prefix_start
        } else {
            prefix_start + prefix_width
        }
    }

    /// Whether the row starts with an inline-renderable block prefix
    /// (`#…`, list marker, quote chain or footnote definition marker).
    pub fn has_inline_block_prefix(&self) -> bool {
        matches!(
            self.kind,
            RowKind::Heading(_)
                | RowKind::List
                | RowKind::ListItem
                | RowKind::BlockQuote
                | RowKind::FootnoteDefinition
        ) && self
            .spans
            .first()
            .is_some_and(|span| span.marker && span.image.is_none() && span.range.start == 0)
    }

    /// Whether the inline block prefix contains a GFM task marker.
    pub(crate) fn has_task_prefix(&self) -> bool {
        let Some(prefix) = self.spans.first() else {
            return false;
        };
        if !prefix.marker || prefix.image.is_some() || prefix.range.start != 0 {
            return false;
        }
        self.text.get(prefix.range.clone()).is_some_and(|text| {
            text.contains("[ ]") || text.contains("[x]") || text.contains("[X]")
        })
    }

    /// Width of the revealed heading/list/quote block prefix, or `0` when the
    /// row is inactive or has no inline block prefix.
    pub(crate) fn visible_block_prefix_width(&self, visible_markers: &[Range<usize>]) -> f32 {
        if !self.has_inline_block_prefix() {
            return 0.0;
        }
        let mut width = 0.0;
        for span in &self.spans {
            if !span.marker || span.image.is_some() {
                break;
            }
            let visible = visible_markers
                .iter()
                .any(|range| range.start <= span.range.start && range.end >= span.range.end);
            if visible {
                width += self.span_display_width(span);
            }
            // A leading whitespace-only marker is hidden container/heading
            // indentation; keep counting through it. The first structural
            // marker ends the block prefix so adjacent inline markers are not
            // absorbed.
            if !self.span_text_is_whitespace(span) {
                break;
            }
        }
        width
    }

    /// Whether a marker span contains only spaces/tabs.
    pub(crate) fn span_text_is_whitespace(&self, span: &StyleSpan) -> bool {
        self.text.get(span.range.clone()).is_some_and(|text| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|character| matches!(character, ' ' | '\t'))
        })
    }

    /// Width in pixels of a text slice at this row's font size.
    pub(crate) fn width_px_of(&self, text: &str) -> f32 {
        columns_of(text, &self.metrics) * self.char_width
    }

    /// Width in pixels between two row-local byte offsets.
    pub(crate) fn width_px_range(&self, start: usize, end: usize) -> f32 {
        let len = self.text.len();
        let start = clamp_to_char_boundary(&self.text, start.min(len));
        let end = clamp_to_char_boundary(&self.text, end.min(len)).max(start);
        let columns = columns_of(&self.text[start..end], &self.metrics);
        columns * self.char_width
    }

    /// Width in pixels before a row-local byte offset.
    pub(crate) fn width_px_up_to(&self, local: usize) -> f32 {
        columns_up_to(&self.text, local, &self.metrics) * self.char_width
    }

    /// Visual columns occupied by the row's source text.
    pub fn columns(&self) -> f32 {
        self.raw_columns
    }

    /// Visual width of the row's source text in pixels.
    pub fn text_width(&self) -> f32 {
        (self.raw_columns * self.char_width).ceil()
    }

    /// Width in pixels of one bounded inline image box on this row.
    pub fn inline_image_width(&self) -> f32 {
        (self.font_size * INLINE_IMAGE_WIDTH_EM).ceil().max(1.0)
    }

    /// Height in pixels of one bounded inline image box on this row.
    pub fn inline_image_height(&self) -> f32 {
        (self.font_size * INLINE_IMAGE_HEIGHT_EM)
            .min((self.line_height - 2.0).max(1.0))
            .max(1.0)
    }

    /// Width of one inline image box in layout character columns.
    pub(crate) fn inline_image_columns(&self) -> f32 {
        if self.char_width > f32::EPSILON {
            self.inline_image_width() / self.char_width
        } else {
            0.0
        }
    }

    /// Display width of a hidden inline image span, or `None` when the span is
    /// not a hidden image for this visibility state.
    pub(crate) fn hidden_inline_image_width(
        &self,
        span: &StyleSpan,
        visible_markers: &[Range<usize>],
    ) -> Option<f32> {
        span.image.as_ref()?;
        if !span.marker {
            return None;
        }
        let visible = visible_markers
            .iter()
            .any(|range| range.start <= span.range.start && range.end >= span.range.end);
        (!visible).then(|| self.inline_image_width())
    }

    /// Columns occupied by a hidden inline image span.
    pub(crate) fn hidden_inline_image_columns(
        &self,
        span: &StyleSpan,
        visible_markers: &[Range<usize>],
    ) -> Option<f32> {
        self.hidden_inline_image_width(span, visible_markers)
            .map(|_| self.inline_image_columns())
    }

    /// Byte ranges of complete inline link sources (`[text](url)`).
    ///
    /// The label prefix moves as one unit. A visible destination may break
    /// inside the URL at the viewport edge; a hidden destination is zero-width
    /// and therefore does not push the rendered label to the next line.
    pub(crate) fn link_wrap_ranges(&self) -> Vec<LinkWrapRanges> {
        if self.spans.len() < 2 {
            return Vec::new();
        }
        let block_prefix = block_prefix_span_index(self);
        let mut ranges = Vec::new();
        for index in 0..self.spans.len() {
            let span = &self.spans[index];
            if span.marker || !span.link {
                continue;
            }
            let Some(spans) = link_source_spans(self, index, block_prefix) else {
                continue;
            };
            // Multi-run links (for example `[**bold** text](url)`) produce
            // several link spans for one source; handle the source once.
            let first_link = (spans.start..spans.end)
                .find(|index| !self.spans[*index].marker && self.spans[*index].link);
            if first_link != Some(index) {
                continue;
            }
            let Some(last_link) = (spans.start..spans.end)
                .rev()
                .find(|index| !self.spans[*index].marker && self.spans[*index].link)
            else {
                continue;
            };
            let Some(first) = self.spans.get(spans.start) else {
                continue;
            };
            let Some(last) = self.spans.get(spans.end.saturating_sub(1)) else {
                continue;
            };
            let start = first.range.start.min(self.text.len());
            let label_end = self.spans[last_link].range.end.min(self.text.len());
            let full_end = last.range.end.min(self.text.len());
            let tail = self.text.get(label_end..full_end).unwrap_or_default();
            let (atomic_end, url) = if let Some(offset) = tail.find("](") {
                let url_start = label_end + offset + 2;
                let url_end = if tail.ends_with(')') {
                    full_end.saturating_sub(1)
                } else {
                    full_end
                };
                (url_start, url_start..url_end)
            } else {
                (full_end, 0..0)
            };
            let atomic = start..atomic_end.min(self.text.len());
            if atomic.start < atomic.end {
                ranges.push(LinkWrapRanges { atomic, url });
            }
        }
        ranges.sort_by_key(|range| (range.atomic.start, range.atomic.end));
        ranges.dedup();
        ranges
    }

    /// Build the hidden/atomic/break-anywhere ranges for one visibility state.
    pub(crate) fn wrap_mask(&self, visible_markers: &[Range<usize>]) -> WrapMask {
        let mut mask = WrapMask::default();
        if !self.readonly {
            for span in &self.spans {
                if !span.marker
                    || visible_markers.iter().any(|visible| {
                        visible.start <= span.range.start && visible.end >= span.range.end
                    })
                {
                    continue;
                }
                if let Some(columns) = self.hidden_inline_image_columns(span, visible_markers) {
                    mask.chips.push((span.range.clone(), columns));
                    mask.atomic.push(span.range.clone());
                } else if let Some(columns) = self.footnote_chip_columns(span) {
                    mask.chips.push((span.range.clone(), columns));
                    mask.atomic.push(span.range.clone());
                } else {
                    mask.hidden.push(span.range.clone());
                }
            }
        }
        for link in self.link_wrap_ranges() {
            mask.atomic.push(link.atomic);
            if link.url.start < link.url.end {
                mask.break_anywhere.push(link.url);
            }
        }
        merge_ranges(&mut mask.hidden);
        merge_ranges(&mut mask.atomic);
        merge_ranges(&mut mask.break_anywhere);
        mask
    }

    /// Recompute visual lines for a wrap width (`None` disables wrapping).
    pub(crate) fn apply_wrap(
        &mut self,
        wrap_width: Option<f32>,
        right_padding: f32,
        visible_markers: &[Range<usize>],
    ) {
        // Most rows are a single visual line. Build that slice directly
        // instead of allocating a temporary `Vec` for every row; a 1 MB
        // document has ~55k rows and this is on the full-rebuild path.
        let single_line = match wrap_width {
            None => true,
            Some(_) => {
                matches!(self.kind, RowKind::Table | RowKind::Image | RowKind::Rule)
                    || self.setext_underline
            }
        };
        if single_line {
            self.visual_lines = VisualLines::One(VisualLine {
                start: 0,
                end: self.text.len(),
            });
        } else if let Some(width) = wrap_width {
            let available = width - self.content_x - right_padding;
            let columns = (available / self.char_width()).max(1.0);
            // Hidden markers only remove width, so a row whose raw source
            // already fits cannot wrap. Skip mask construction and the wrap
            // scan for the majority of short rows.
            if self.raw_columns <= columns + 0.01 {
                self.visual_lines = VisualLines::One(VisualLine {
                    start: 0,
                    end: self.text.len(),
                });
            } else {
                let break_words = self.kind != RowKind::CodeBlock;
                let mask = self.wrap_mask(visible_markers);
                self.visual_lines = wrap_ranges(
                    &self.text,
                    self.raw_columns,
                    columns,
                    break_words,
                    &mask,
                    &self.metrics,
                );
            }
        }
        self.refresh_height();
    }

    /// Recompute the painted height from the current wrap and hidden state.
    pub(crate) fn refresh_height(&mut self) {
        self.height = if self.hidden {
            0.0
        } else {
            self.line_height * self.line_count() as f32
        };
    }

    /// Convert a row-local byte offset into a visual column.
    pub fn column_at_local(&self, local: usize) -> f32 {
        columns_up_to(&self.text, local, &self.metrics)
    }

    /// Convert a visual column to a row-local byte offset.
    pub fn local_at_column(&self, column: f32) -> usize {
        local_at_column(&self.text, column, &self.metrics)
    }

    /// Horizontal caret position for a row-local byte offset.
    pub fn x_at_local(&self, local: usize) -> f32 {
        self.content_x + self.width_px_up_to(local)
    }

    /// Append the non-marker text inside a row-local range.
    pub(crate) fn push_visible_text(&self, output: &mut String, range: Range<usize>) {
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        let mut cursor = range.start;
        for span in &self.spans {
            let start = span.range.start.max(range.start);
            let end = span.range.end.min(range.end);
            if start >= end {
                continue;
            }
            if span.marker {
                cursor = cursor.max(end);
                continue;
            }
            if start > cursor
                && let Some(text) = self.text.get(cursor..start)
            {
                output.push_str(text);
            }
            if let Some(text) = self.text.get(start..end) {
                output.push_str(text);
            }
            cursor = end;
        }
        if cursor < range.end
            && let Some(text) = self.text.get(cursor..range.end)
        {
            output.push_str(text);
        }
    }

    /// Append the visible text of selected cells from one rendered table row.
    ///
    /// A table row's source contains pipes, padding and inline Markdown. Plain
    /// text copy exposes the painted cell text instead: cells are separated by
    /// tabs, and the caller omits the delimiter row. Fully selected cells use
    /// the parser's visible text (so escaped pipes and inline placeholders
    /// match the renderer); partial selections use the row's marker spans.
    pub(crate) fn push_table_visible_text(&self, output: &mut String, range: Range<usize>) {
        let Some(info) = self.table.as_ref() else {
            return;
        };
        let Some(table_row) = info.grid.rows.get(info.row) else {
            return;
        };
        if table_row.kind == TableRowKind::Delimiter {
            return;
        }
        let row_start = table_row.range.start;
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        if range.start >= range.end {
            return;
        }
        let mut first = true;
        for cell in &table_row.cells {
            let content_start = cell.content.start.saturating_sub(row_start);
            let content_end = cell.content.end.saturating_sub(row_start);
            let selected = if content_start == content_end {
                range.start <= content_start && range.end > content_start
            } else {
                range.start < content_end && range.end > content_start
            };
            if !selected {
                continue;
            }
            if !first {
                output.push('\t');
            }
            first = false;
            if range.start <= content_start && range.end >= content_end {
                output.push_str(&cell.text);
            } else {
                let start = range.start.max(content_start);
                let end = range.end.min(content_end);
                if start < end {
                    self.push_visible_text(output, start..end);
                }
            }
        }
    }

    /// Number of visual lines after soft wrapping.
    pub fn line_count(&self) -> usize {
        self.visual_lines.len().max(1)
    }

    /// Visual line at `index` (clamped to the last line).
    pub fn visual_line(&self, index: usize) -> VisualLine {
        let index = index.min(self.line_count().saturating_sub(1));
        self.visual_lines.get(index).copied().unwrap_or(VisualLine {
            start: 0,
            end: self.text.len(),
        })
    }

    /// Visual line containing a row-local byte offset.
    pub fn line_for_local(&self, local: usize) -> usize {
        let local = local.min(self.text.len());
        self.visual_lines
            .partition_point(|line| line.start <= local)
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1))
    }

    /// Visual top of a line relative to the row top.
    pub fn line_top(&self, line: usize) -> f32 {
        line.min(self.line_count().saturating_sub(1)) as f32 * self.line_height
    }

    /// Raw character-cell column of a row-local offset inside its visual line.
    pub fn column_in_line(&self, local: usize) -> f32 {
        let local = local.min(self.text.len());
        let line = self.visual_line(self.line_for_local(local));
        columns_up_to(&self.text, local, &self.metrics)
            - columns_up_to(&self.text, line.start, &self.metrics)
    }

    /// Row-local byte offset for a raw column inside one visual line.
    pub fn local_at_column_in_line(&self, line: usize, column: f32) -> usize {
        let visual = self.visual_line(line);
        let text = self.text.get(visual.start..visual.end).unwrap_or_default();
        visual.start + local_at_column(text, column, &self.metrics)
    }

    /// Horizontal display position inside a visual line for a row-local offset.
    ///
    /// Mirrors the Slint span slicing used by the UI: only the spans that
    /// intersect the visual line are painted, and each painted span is rounded
    /// to a whole pixel. Hidden Markdown markers are skipped exactly like
    /// [`Self::x_at_local_visible`].
    pub fn x_at_local_in_line_visible(
        &self,
        local: usize,
        line: usize,
        visible_markers: &[Range<usize>],
    ) -> f32 {
        let visual = self.visual_line(line);
        let local = local.clamp(visual.start, visual.end);
        let mut x = self.visible_text_start(visible_markers, line);
        for span in &self.spans {
            if span.range.end <= visual.start {
                continue;
            }
            if span.range.start >= visual.end {
                break;
            }
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                continue;
            }
            if span.marker && self.is_hidden_marker_at(span.range.start, visible_markers) {
                // A citation is an atomic superscript: it occupies its chip
                // width, and offsets inside snap to its source start.
                if let Some(width) = self.hidden_inline_image_width(span, visible_markers) {
                    if start >= local {
                        break;
                    }
                    if local >= span.range.end {
                        x += width;
                    }
                    continue;
                }
                if let Some(chip) = self.footnote_chip_width(span) {
                    if start >= local {
                        break;
                    }
                    if local >= span.range.end {
                        x += chip;
                    }
                }
                continue;
            }
            if start >= local {
                break;
            }
            let upto = end.min(local);
            if upto == end {
                x += self.span_display_width_range(start, end);
            } else {
                x += self.width_px_range(start, upto);
            }
        }
        x
    }

    /// Horizontal display position inside a visual line using the painted
    /// syntax segments.
    ///
    /// Each synthesized `Text` span (Source syntax spans and Wysiwyg fenced
    /// code spans) is rounded up to a whole logical pixel by Slint, so geometry
    /// must iterate the same syntax segments and apply the same ceiling instead
    /// of measuring the whole source line as one span. An empty segment list
    /// falls back to [`Self::x_at_local_in_line_visible`].
    pub fn x_at_local_in_line_visible_with_syntax(
        &self,
        local: usize,
        line: usize,
        visible_markers: &[Range<usize>],
        syntax_segments: &[SyntaxSegment],
    ) -> f32 {
        if syntax_segments.is_empty() {
            return self.x_at_local_in_line_visible(local, line, visible_markers);
        }
        if self.plain {
            let visual = self.visual_line(line);
            let local = local.clamp(visual.start, visual.end);
            let mut x = self.visible_text_start(visible_markers, line);
            for segment in syntax_segments {
                let start = segment.range.start.max(visual.start);
                let end = segment.range.end.min(visual.end);
                if start >= end {
                    continue;
                }
                if start >= local {
                    break;
                }
                let upto = end.min(local);
                x += self.width_px_range(start, upto).ceil();
            }
            return x;
        }
        let visual = self.visual_line(line);
        let local = local.clamp(visual.start, visual.end);
        let mut x = self.visible_text_start(visible_markers, line);
        'spans: for span in &self.spans {
            if span.range.end <= visual.start {
                continue;
            }
            if span.range.start >= visual.end {
                break;
            }
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                continue;
            }
            if span.marker && self.is_hidden_marker_at(span.range.start, visible_markers) {
                if let Some(width) = self.hidden_inline_image_width(span, visible_markers) {
                    if start >= local {
                        break;
                    }
                    if local >= span.range.end {
                        x += width;
                    }
                    continue;
                }
                if let Some(chip) = self.footnote_chip_width(span) {
                    if start >= local {
                        break;
                    }
                    if local >= span.range.end {
                        x += chip;
                    }
                }
                continue;
            }
            if start >= local {
                break;
            }
            if span.marker {
                let upto = end.min(local);
                x += if upto == end {
                    self.span_display_width_range(start, end)
                } else {
                    self.width_px_range(start, upto)
                };
                continue;
            }
            let has_segment = syntax_segments
                .iter()
                .any(|segment| segment.range.start < end && segment.range.end > start);
            if !has_segment {
                let upto = end.min(local);
                x += if upto == end {
                    self.span_display_width_range(start, end)
                } else {
                    self.width_px_range(start, upto)
                };
                continue;
            }
            let mut cursor = start;
            for segment in syntax_segments {
                if segment.range.end <= cursor {
                    continue;
                }
                if segment.range.start >= end {
                    break;
                }
                let seg_start = segment.range.start.max(start);
                let seg_end = segment.range.end.min(end);
                if seg_start >= seg_end {
                    continue;
                }
                if seg_start > cursor {
                    if cursor >= local {
                        break 'spans;
                    }
                    let gap_end = seg_start.min(local);
                    if gap_end > cursor {
                        x += self.width_px_range(cursor, gap_end).ceil();
                    }
                    cursor = seg_start;
                    if cursor >= local {
                        break 'spans;
                    }
                }
                let piece_start = cursor.max(seg_start);
                let upto = seg_end.min(local);
                if upto > piece_start {
                    x += if upto == seg_end {
                        self.width_px_range(piece_start, seg_end).ceil()
                    } else {
                        self.width_px_range(piece_start, upto).ceil()
                    };
                }
                cursor = seg_end;
                if cursor >= local {
                    break 'spans;
                }
            }
            if cursor < end && cursor < local {
                let upto = end.min(local);
                x += if upto == end {
                    self.width_px_range(cursor, end).ceil()
                } else {
                    self.width_px_range(cursor, upto).ceil()
                };
            }
        }
        x
    }

    /// Row-local byte offset nearest an x position inside a visual line.
    pub fn local_at_x_in_line_visible(
        &self,
        target_x: f32,
        line: usize,
        visible_markers: &[Range<usize>],
    ) -> usize {
        let visual = self.visual_line(line);
        let mut x = self.visible_text_start(visible_markers, line);
        for span in &self.spans {
            if span.range.end <= visual.start {
                continue;
            }
            if span.range.start >= visual.end {
                break;
            }
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                continue;
            }
            if span.marker && self.is_hidden_marker_at(span.range.start, visible_markers) {
                if let Some(width) = self.hidden_inline_image_width(span, visible_markers) {
                    if target_x < x + width {
                        return span.range.start;
                    }
                    x += width;
                    continue;
                }
                if let Some(chip) = self.footnote_chip_width(span) {
                    if target_x < x + chip {
                        return span.range.start;
                    }
                    x += chip;
                }
                continue;
            }
            let width = self.span_display_width_range(start, end);
            if target_x < x + width {
                let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                let text = self.text.get(start..end).unwrap_or_default();
                return start + local_at_column(text, column, &self.metrics);
            }
            x += width;
        }
        visual.end
    }

    /// Row-local byte offset nearest to `target_x` using painted syntax spans.
    ///
    /// Mirrors [`Self::x_at_local_in_line_visible_with_syntax`] so click and
    /// drag hit-testing maps to the same glyph boundaries the UI paints.
    pub fn local_at_x_in_line_visible_with_syntax(
        &self,
        target_x: f32,
        line: usize,
        visible_markers: &[Range<usize>],
        syntax_segments: &[SyntaxSegment],
    ) -> usize {
        if syntax_segments.is_empty() {
            return self.local_at_x_in_line_visible(target_x, line, visible_markers);
        }
        if self.plain {
            let visual = self.visual_line(line);
            let mut x = self.visible_text_start(visible_markers, line);
            for segment in syntax_segments {
                let start = segment.range.start.max(visual.start);
                let end = segment.range.end.min(visual.end);
                if start >= end {
                    continue;
                }
                let width = self.width_px_range(start, end).ceil();
                if target_x < x + width {
                    let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                    let text = self.text.get(start..end).unwrap_or_default();
                    return start + local_at_column(text, column, &self.metrics);
                }
                x += width;
            }
            return visual.end;
        }
        let visual = self.visual_line(line);
        let mut x = self.visible_text_start(visible_markers, line);
        for span in &self.spans {
            if span.range.end <= visual.start {
                continue;
            }
            if span.range.start >= visual.end {
                break;
            }
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                continue;
            }
            if span.marker && self.is_hidden_marker_at(span.range.start, visible_markers) {
                if let Some(width) = self.hidden_inline_image_width(span, visible_markers) {
                    if target_x < x + width {
                        return span.range.start;
                    }
                    x += width;
                    continue;
                }
                if let Some(chip) = self.footnote_chip_width(span) {
                    if target_x < x + chip {
                        return span.range.start;
                    }
                    x += chip;
                }
                continue;
            }
            let has_segment = !span.marker
                && syntax_segments
                    .iter()
                    .any(|segment| segment.range.start < end && segment.range.end > start);
            if !has_segment {
                let width = self.span_display_width_range(start, end);
                if target_x < x + width {
                    let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                    let text = self.text.get(start..end).unwrap_or_default();
                    return start + local_at_column(text, column, &self.metrics);
                }
                x += width;
                continue;
            }
            let mut cursor = start;
            for segment in syntax_segments {
                if segment.range.end <= cursor {
                    continue;
                }
                if segment.range.start >= end {
                    break;
                }
                let seg_start = segment.range.start.max(start);
                let seg_end = segment.range.end.min(end);
                if seg_start >= seg_end {
                    continue;
                }
                if seg_start > cursor {
                    let width = self.width_px_range(cursor, seg_start).ceil();
                    if target_x < x + width {
                        let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                        let text = self.text.get(cursor..seg_start).unwrap_or_default();
                        return cursor + local_at_column(text, column, &self.metrics);
                    }
                    x += width;
                    cursor = seg_start;
                }
                let piece_start = cursor.max(seg_start);
                let width = self.width_px_range(piece_start, seg_end).ceil();
                if target_x < x + width {
                    let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                    let text = self.text.get(piece_start..seg_end).unwrap_or_default();
                    return piece_start + local_at_column(text, column, &self.metrics);
                }
                x += width;
                cursor = seg_end;
            }
            if cursor < end {
                let width = self.width_px_range(cursor, end).ceil();
                if target_x < x + width {
                    let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                    let text = self.text.get(cursor..end).unwrap_or_default();
                    return cursor + local_at_column(text, column, &self.metrics);
                }
                x += width;
            }
        }
        visual.end
    }

    /// Display position for a row-local offset, ignoring soft wrapping.
    ///
    /// Kept for the W1 unwrapped layout and its tests; wrapped callers must use
    /// [`Self::x_at_local_in_line_visible`].
    pub fn x_at_local_visible(&self, local: usize, visible_markers: &[Range<usize>]) -> f32 {
        let local = local.min(self.text.len());
        let mut x = self.visible_text_start(visible_markers, 0);
        for span in &self.spans {
            if span.marker && self.is_hidden_marker_at(span.range.start, visible_markers) {
                if let Some(width) = self.hidden_inline_image_width(span, visible_markers) {
                    if span.range.start >= local {
                        break;
                    }
                    if local >= span.range.end {
                        x += width;
                    }
                    continue;
                }
                if let Some(chip) = self.footnote_chip_width(span) {
                    if span.range.start >= local {
                        break;
                    }
                    if local >= span.range.end {
                        x += chip;
                    }
                }
                continue;
            }
            if span.range.start >= local {
                break;
            }
            let end = span.range.end.min(local);
            if end <= span.range.start {
                continue;
            }
            if end == span.range.end {
                x += self.span_display_width(span);
            } else {
                x += self.width_px_range(span.range.start, end);
            }
        }
        x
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
        if !hide_markers {
            return self.column_at_local(local);
        }
        let mut columns = 0.0;
        let mut skip_until = 0;
        for (offset, grapheme) in self.text.grapheme_indices(true) {
            if offset >= local {
                break;
            }
            if offset < skip_until {
                continue;
            }
            if let Some(span) = self
                .spans
                .iter()
                .find(|span| span.image.is_some() && span.marker && span.range.start == offset)
            {
                if local >= span.range.end {
                    columns += self.inline_image_columns();
                }
                skip_until = span.range.end;
                continue;
            }
            if let Some(span) = self
                .spans
                .iter()
                .find(|span| span.footnote && span.range.start <= offset && offset < span.range.end)
            {
                if offset == span.range.start {
                    if local >= span.range.end
                        && let Some(chip) = self.footnote_chip_columns(span)
                    {
                        columns += chip;
                    }
                    skip_until = span.range.end;
                }
                continue;
            }
            if self.is_marker_at(offset) {
                continue;
            }
            let end = offset + grapheme.len();
            if end <= local {
                columns += grapheme_columns(grapheme, &self.metrics);
            } else {
                columns += columns_of(&self.text[offset..local], &self.metrics);
                break;
            }
        }
        columns
    }

    /// Row-local byte offset for a display column, optionally skipping markers.
    pub fn local_at_display_column(&self, target: f32, hide_markers: bool) -> usize {
        if target <= 0.0 {
            return 0;
        }
        if !hide_markers {
            return self.local_at_column(target);
        }
        let target_px = target * self.char_width();
        let mut width = 0.0;
        let mut skip_until = 0;
        for (offset, grapheme) in self.text.grapheme_indices(true) {
            if offset < skip_until {
                continue;
            }
            if let Some(span) = self
                .spans
                .iter()
                .find(|span| span.image.is_some() && span.marker && span.range.start == offset)
            {
                let image_width = self.inline_image_width();
                if target_px < width + image_width {
                    return span.range.start;
                }
                width += image_width;
                skip_until = span.range.end;
                continue;
            }
            if let Some(span) = self
                .spans
                .iter()
                .find(|span| span.footnote && span.range.start <= offset && offset < span.range.end)
            {
                if offset == span.range.start {
                    let chip = self.footnote_chip_width(span).unwrap_or(0.0);
                    if target_px < width + chip {
                        return span.range.start;
                    }
                    width += chip;
                    skip_until = span.range.end;
                }
                continue;
            }
            if hide_markers && self.is_marker_at(offset) {
                continue;
            }
            let width_px = self.width_px_of(grapheme);
            if !is_right_half(target_px, width, width_px) {
                return self.advance_past_markers(offset, hide_markers);
            }
            width += width_px;
        }
        self.text.len()
    }

    pub(crate) fn advance_past_markers(&self, mut offset: usize, hide_markers: bool) -> usize {
        while hide_markers && offset < self.text.len() && self.is_marker_at(offset) {
            offset += self.text[offset..].chars().next().map_or(0, char::len_utf8);
        }
        offset
    }

    /// Row-local byte offset nearest a content-space x position.
    ///
    /// Uses the same per-span rounded widths as [`Self::x_at_local_visible`].
    pub fn local_at_visible_x(&self, target_x: f32, visible_markers: &[Range<usize>]) -> usize {
        let mut x = self.visible_text_start(visible_markers, 0);
        for span in &self.spans {
            if span.marker && self.is_hidden_marker_at(span.range.start, visible_markers) {
                if let Some(width) = self.hidden_inline_image_width(span, visible_markers) {
                    if target_x < x + width {
                        return span.range.start;
                    }
                    x += width;
                    continue;
                }
                if let Some(chip) = self.footnote_chip_width(span) {
                    if target_x < x + chip {
                        return span.range.start;
                    }
                    x += chip;
                }
                continue;
            }
            let width = self.span_display_width(span);
            if target_x < x + width {
                let column = ((target_x - x).max(0.0) / self.char_width()).max(0.0);
                let text = self.text.get(span.range.clone()).unwrap_or_default();
                return span.range.start + local_at_column(text, column, &self.metrics);
            }
            x += width;
        }
        self.text.len()
    }

    /// Width of one visible Slint `Text` span.
    ///
    /// Slint's `text_layout_info` rounds a span's preferred width up to whole
    /// logical pixels, so layout must use the same ceiling to keep the next
    /// span (and the caret at a span boundary) on the painted glyph edge.
    pub(crate) fn span_display_width(&self, span: &StyleSpan) -> f32 {
        self.span_display_width_range(span.range.start, span.range.end)
    }

    /// Width of one visible Slint `Text` span slice, rounded up to a whole
    /// pixel like `Text.preferred-width`.
    pub(crate) fn span_display_width_range(&self, start: usize, end: usize) -> f32 {
        self.width_px_range(start, end).ceil()
    }

    /// Pixel width reserved for a hidden footnote citation's superscript.
    ///
    /// The source `[^1]` is an atomic chip on inactive rows. The width uses
    /// the same scale as the painted smaller `Text`; `ceil` matches Slint's
    /// preferred-width rounding.
    pub fn footnote_chip_width(&self, span: &StyleSpan) -> Option<f32> {
        let digits = span.footnote_number?.to_string().len() as f32;
        Some((digits * self.char_width * FOOTNOTE_CHIP_SCALE).ceil())
    }

    pub(crate) fn footnote_chip_columns(&self, span: &StyleSpan) -> Option<f32> {
        self.footnote_chip_width(span)
            .map(|width| width / self.char_width())
    }

    pub(crate) fn is_hidden_marker_at(
        &self,
        local: usize,
        visible_markers: &[Range<usize>],
    ) -> bool {
        self.spans.iter().any(|span| {
            span.marker
                && span.range.contains(&local)
                && !visible_markers
                    .iter()
                    .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        })
    }

    /// Horizontal display position for a row-local byte offset.
    pub fn display_x_at_local(&self, local: usize, hide_markers: bool) -> f32 {
        self.content_x + self.display_columns_up_to(local, hide_markers) * self.char_width()
    }
}
