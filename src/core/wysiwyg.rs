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

use std::collections::{BTreeMap, HashMap};
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

use super::diagram::{self, DiagramScene};
use super::document::LineIndex;
pub use super::markdown::ImageInfo;
use super::markdown::{
    Block, FootnoteRef, LinkTarget, MarkdownDoc, ReferenceDefinition, StyledRun, TableAlignment,
    TableCellInfo, TableGrid, TableRowKind,
};
use super::syntax::{Language, SyntaxSegment};

/// Horizontal padding inside the editor content area.
pub const PADDING_X: f32 = 18.0;
/// Design fallback for the ASCII cell advance (fraction of the em).
///
/// The UI replaces this with the measured advance on the first layout pass;
/// headless callers keep it so layout stays deterministic. It was calibrated
/// against Cascadia Mono on Windows (the measured value is close to 0.586 em).
pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0;

/// High bit of [`Row::code_syntax`] marking the first content row of a block.
const CODE_SYNTAX_FIRST: u8 = 0x80;

/// [`Row::code_syntax`] sentinel for an opening/closing fence delimiter row.
const CODE_SYNTAX_FENCE: u8 = 0x40;

/// Encode a fenced code block's recognized language and block-start flag.
fn encode_code_syntax(language: Language, first: bool) -> u8 {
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
const QUOTE_BAR_STEP: f32 = QUOTE_INDENT;
/// Horizontal padding inside one rendered table cell (design pixels).
pub const TABLE_CELL_PADDING_X: f32 = 8.0;
/// Minimum rendered table column width (design pixels).
const TABLE_MIN_COLUMN_WIDTH: f32 = 54.0;
/// Space reserved after a table for the right-edge add-column control.
const TABLE_ACTION_WIDTH: f32 = 32.0;
/// Height of the alignment/delimiter line between a table header and body.
const TABLE_DELIMITER_HEIGHT: f32 = 1.0;

/// Font-derived metrics for the editor font, in em units.
///
/// The UI measures representative runs with hidden Slint `Text` elements and
/// converts them through [`FontMetrics::from_advances`]. Layout therefore uses
/// the configured font's real CJK/emoji fallback advances instead of a
/// hard-coded character-class table. Headless callers use
/// [`FontMetrics::default`] (the historical monospace design values).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    /// Advance of one ASCII cell (the monospace grid).
    pub cell: f32,
    /// Advance of a space; falls back to [`Self::cell`] when a non-monospace
    /// font reports a narrower space.
    pub space: f32,
    /// Advance of a narrow Latin glyph (for example `i`). Used together with
    /// [`Self::space`] to detect a non-monospace font.
    pub narrow: f32,
    /// Advance of a wide (CJK) glyph.
    pub wide: f32,
    /// Advance of an enclosed alphanumeric (①, ⑴, ㈠, ...). These are East
    /// Asian Ambiguous characters that programming fonts often lack, so the
    /// CJK fallback renders them full-width even though `unicode-width`
    /// reports one cell.
    pub enclosed: f32,
    /// Advance of a single emoji code point.
    pub emoji: f32,
    /// Advance of a complete ZWJ emoji sequence (one grapheme cluster).
    pub zwj: f32,
    /// Advance of a regional-indicator flag pair.
    pub flag: f32,
    /// Advance of a variation-selector-16 emoji sequence.
    pub vs16: f32,
    /// Font ascent (baseline to the top of the tallest glyph), in em units.
    ///
    /// Slint top-aligns rich-text line boxes, so this locates the baseline
    /// that the hand-painted strikethrough line is measured from. Measuring the
    /// real face keeps the line through lowercase glyphs when the configured
    /// family falls back to another font with taller metrics.
    pub ascent: f32,
    /// Font descent (baseline to the bottom of the descender), in em units,
    /// stored as a positive magnitude.
    ///
    /// Together with [`Self::ascent`] this is the vertical box the painted
    /// caret covers. It must be measured with the real face for the same
    /// reason as the ascent: a fallback font can be much taller than the
    /// design baseline, and a font-independent caret then looks short and
    /// shifted.
    pub descent: f32,
    /// Measured natural line height of the editor text line, in em units, or
    /// zero while the probe has not settled.
    ///
    /// Slint 1.18 forces the requested family's line-height ratio on fallback
    /// runs, so this is the line box the editor actually paints, including any
    /// line gap the face reports. On a renderer that uses per-run metrics the
    /// probe measures the CJK fallback line instead, which is the taller and
    /// therefore safe value.
    pub line_box: f32,
    /// Font x-height in em units, or the design fallback when the face does
    /// not report one. Used as a strike fallback when the cap height is absent.
    pub x_height: f32,
    /// Font cap height in em units, or the design fallback. The strike line is
    /// centered on the cap body so mixed Latin/CJK runs line up.
    pub cap_height: f32,
}

impl Default for FontMetrics {
    fn default() -> Self {
        Self {
            cell: CHAR_WIDTH_RATIO,
            space: CHAR_WIDTH_RATIO,
            narrow: CHAR_WIDTH_RATIO,
            wide: 1.0,
            enclosed: 1.0,
            emoji: 1.0,
            zwj: 1.0,
            flag: 1.0,
            vs16: 1.0,
            // Design fallbacks roughly matching Cascadia Mono at 14 px.
            ascent: 0.93,
            descent: 0.24,
            line_box: 0.0,
            x_height: 0.55,
            cap_height: 0.70,
        }
    }
}

impl FontMetrics {
    /// Build em ratios from advances measured at `size` (all values in logical
    /// pixels). `advances` order: cell, space, narrow, wide, enclosed, emoji,
    /// zwj, flag, vs16.
    pub fn from_advances(size: f32, advances: [f32; 9]) -> Self {
        if !size.is_finite() || size <= 0.0 {
            return Self::default();
        }
        let [cell, space, narrow, wide, enclosed, emoji, zwj, flag, vs16] = advances;
        Self {
            cell: cell / size,
            space: space / size,
            narrow: narrow / size,
            wide: wide / size,
            enclosed: enclosed / size,
            emoji: emoji / size,
            zwj: zwj / size,
            flag: flag / size,
            vs16: vs16 / size,
            ..Self::default()
        }
        .sanitized()
    }

    /// Replace non-finite or implausible ratios with the design fallbacks.
    ///
    /// A failed space measurement falls back to the measured cell advance so a
    /// monospace font never ends up with a space narrower than one cell.
    pub fn sanitized(self) -> Self {
        let default = Self::default();
        let cell = sanitized_ratio(self.cell, default.cell);
        Self {
            cell,
            space: sanitized_ratio(self.space, cell),
            narrow: sanitized_ratio(self.narrow, cell),
            wide: sanitized_ratio(self.wide, default.wide),
            enclosed: sanitized_ratio(self.enclosed, default.enclosed),
            emoji: sanitized_ratio(self.emoji, default.emoji),
            zwj: sanitized_ratio(self.zwj, default.zwj),
            flag: sanitized_ratio(self.flag, default.flag),
            vs16: sanitized_ratio(self.vs16, default.vs16),
            ascent: sanitized_ratio(self.ascent, default.ascent),
            // A face without a reported descent keeps the design value; zero
            // stays valid so a compact face can still be measured faithfully.
            descent: sanitized_optional_ratio(self.descent, default.descent),
            // Zero means the probe has not settled; NaN and negative probe
            // results fall back to zero rather than inventing a box.
            line_box: sanitized_optional_ratio(self.line_box, 0.0),
            // Zero keeps its meaning ("face did not report this metric") so the
            // strike line can fall back to the cap height.
            x_height: sanitized_optional_ratio(self.x_height, default.x_height),
            cap_height: sanitized_optional_ratio(self.cap_height, default.cap_height),
        }
    }

    /// Height of the font's vertical box in em units, used for the painted
    /// caret, the text top offset and the minimum row height.
    ///
    /// The box is the larger of the primary face's `ascent + descent` and the
    /// measured natural line height (the latter includes the face's line gap).
    /// The 1.2 em floor keeps the historical Cascadia/Maple-like look when a
    /// compact face reports a shorter box; the 2 em ceiling stops a symbol or
    /// emoji fallback with extreme metrics from inflating every row. Both the
    /// core layout (row heights) and the UI bridge (caret and text top) call
    /// this one function so the three values can never drift apart.
    pub fn caret_box(&self) -> f32 {
        /// Design caret height; also the minimum box for compact faces.
        const MIN_CARET_BOX_EM: f32 = 1.2;
        /// Upper bound for pathological fallback metrics.
        const MAX_CARET_BOX_EM: f32 = 2.0;
        (self.ascent + self.descent)
            .max(self.line_box)
            .clamp(MIN_CARET_BOX_EM, MAX_CARET_BOX_EM)
    }

    /// Whether the measured space/narrow advances match the ASCII cell.
    ///
    /// WYSIWYG geometry assumes a monospace grid; a proportional font would
    /// place the caret and selection on the wrong glyphs. This is a heuristic
    /// used for a user warning, not a rendering fallback.
    pub fn looks_monospace(&self) -> bool {
        let close = |value: f32| (value - self.cell).abs() <= self.cell * 0.1;
        close(self.space) && close(self.narrow)
    }

    /// Whether any measured ratio moved enough to justify a layout rebuild.
    pub fn differs(&self, other: &Self) -> bool {
        const EPSILON: f32 = 0.001;
        [
            (self.cell, other.cell),
            (self.space, other.space),
            (self.narrow, other.narrow),
            (self.wide, other.wide),
            (self.enclosed, other.enclosed),
            (self.emoji, other.emoji),
            (self.zwj, other.zwj),
            (self.flag, other.flag),
            (self.vs16, other.vs16),
            (self.ascent, other.ascent),
            (self.descent, other.descent),
            (self.line_box, other.line_box),
            (self.x_height, other.x_height),
            (self.cap_height, other.cap_height),
        ]
        .into_iter()
        .any(|(left, right)| (left - right).abs() > EPSILON)
    }
}

fn sanitized_ratio(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && (0.05..=4.0).contains(&value) {
        value
    } else {
        fallback
    }
}

/// Like [`sanitized_ratio`], but preserves zero as "metric not reported".
fn sanitized_optional_ratio(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && (0.0..=4.0).contains(&value) {
        value
    } else {
        fallback
    }
}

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
    fn same_style(&self, other: &Self) -> bool {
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
    fn from_vec(lines: Vec<VisualLine>) -> Self {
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

    pub fn cells(&self) -> &[super::markdown::TableCellInfo] {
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
struct LinkWrapRanges {
    atomic: Range<usize>,
    url: Range<usize>,
}

/// Per-row wrap measurement state for the current marker visibility.
#[derive(Debug, Default)]
struct WrapMask {
    /// Markdown markers that are currently hidden and therefore zero-width.
    hidden: Vec<Range<usize>>,
    /// Hidden footnote citations replaced by an atomic superscript chip:
    /// source range plus the chip's display width in columns.
    chips: Vec<(Range<usize>, f32)>,
    /// Link label prefixes that must not be split.
    atomic: Vec<Range<usize>>,
    /// Visible link destinations that may break at any grapheme boundary.
    break_anywhere: Vec<Range<usize>>,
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
    code_syntax: u8,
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
    fn is_code_fence(&self) -> bool {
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

    fn table_grid_row(&self) -> Option<&super::markdown::TableRow> {
        let info = self.table.as_ref()?;
        info.grid.rows.get(info.row)
    }

    /// Document-global start of this table row derived from its shared grid.
    ///
    /// Rows in the store only carry block-relative coordinates; table cell
    /// ranges live in the absolute document coordinate space, so table
    /// helpers recover the row's global start from the grid row they own.
    fn table_row_start(&self) -> Option<usize> {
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

    fn table_cell_visible_text_width(&self, index: usize) -> Option<f32> {
        let info = self.table.as_ref()?;
        let cell = info.grid.rows.get(info.row)?.cells.get(index)?;
        Some(columns_of(&cell.text, &self.metrics) * self.char_width())
    }

    fn table_cell_visible_alignment_offset(&self, index: usize) -> Option<f32> {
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
    fn table_cell_marker_jump(&self, index: usize, local: usize, forward: bool) -> Option<usize> {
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

    fn table_cell_text_width(&self, index: usize) -> Option<f32> {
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

    fn table_vertical_caret(&self, cell_index: usize, local: usize, up: bool) -> Option<usize> {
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
    fn table_adjacent_cell(&self, cell_index: usize, forward: bool) -> Option<&TableCellInfo> {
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
    fn has_task_prefix(&self) -> bool {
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
    fn visible_block_prefix_width(&self, visible_markers: &[Range<usize>]) -> f32 {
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
    fn span_text_is_whitespace(&self, span: &StyleSpan) -> bool {
        self.text.get(span.range.clone()).is_some_and(|text| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|character| matches!(character, ' ' | '\t'))
        })
    }

    /// Width in pixels of a text slice at this row's font size.
    fn width_px_of(&self, text: &str) -> f32 {
        columns_of(text, &self.metrics) * self.char_width
    }

    /// Width in pixels between two row-local byte offsets.
    fn width_px_range(&self, start: usize, end: usize) -> f32 {
        let len = self.text.len();
        let start = clamp_to_char_boundary(&self.text, start.min(len));
        let end = clamp_to_char_boundary(&self.text, end.min(len)).max(start);
        let columns = columns_of(&self.text[start..end], &self.metrics);
        columns * self.char_width
    }

    /// Width in pixels before a row-local byte offset.
    fn width_px_up_to(&self, local: usize) -> f32 {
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
    fn inline_image_columns(&self) -> f32 {
        if self.char_width > f32::EPSILON {
            self.inline_image_width() / self.char_width
        } else {
            0.0
        }
    }

    /// Display width of a hidden inline image span, or `None` when the span is
    /// not a hidden image for this visibility state.
    fn hidden_inline_image_width(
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
    fn hidden_inline_image_columns(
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
    fn link_wrap_ranges(&self) -> Vec<LinkWrapRanges> {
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
    fn wrap_mask(&self, visible_markers: &[Range<usize>]) -> WrapMask {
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
    fn apply_wrap(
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
    fn refresh_height(&mut self) {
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
    fn push_visible_text(&self, output: &mut String, range: Range<usize>) {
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
    fn push_table_visible_text(&self, output: &mut String, range: Range<usize>) {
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

    fn advance_past_markers(&self, mut offset: usize, hide_markers: bool) -> usize {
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
    fn span_display_width(&self, span: &StyleSpan) -> f32 {
        self.span_display_width_range(span.range.start, span.range.end)
    }

    /// Width of one visible Slint `Text` span slice, rounded up to a whole
    /// pixel like `Text.preferred-width`.
    fn span_display_width_range(&self, start: usize, end: usize) -> f32 {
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

    fn footnote_chip_columns(&self, span: &StyleSpan) -> Option<f32> {
        self.footnote_chip_width(span)
            .map(|width| width / self.char_width())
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

    /// Horizontal display position for a row-local byte offset.
    pub fn display_x_at_local(&self, local: usize, hide_markers: bool) -> f32 {
        self.content_x + self.display_columns_up_to(local, hide_markers) * self.char_width()
    }
}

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

/// Source caret that owns the currently revealed markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActiveCaret {
    row: usize,
    local: usize,
}

/// Add the rows in `left` that are not covered by `right` to `candidates`.
fn add_selection_row_difference(
    candidates: &mut Vec<usize>,
    left: Option<(usize, usize)>,
    right: Option<(usize, usize)>,
) {
    let Some((left_start, left_end)) = left else {
        return;
    };
    let push_range = |candidates: &mut Vec<usize>, range: RangeInclusive<usize>| {
        candidates.extend(*range.start()..=*range.end());
    };
    let Some((right_start, right_end)) = right else {
        push_range(candidates, left_start..=left_end);
        return;
    };
    if left_end < right_start || left_start > right_end {
        push_range(candidates, left_start..=left_end);
        return;
    }
    if left_start < right_start {
        push_range(candidates, left_start..=right_start - 1);
    }
    if left_end > right_end {
        push_range(candidates, right_end + 1..=left_end);
    }
}

/// Marker ranges revealed for one row by the layout's caret/selection state.
///
/// Used for wrapping and width geometry; rendering uses the same rule through
/// [`visible_markers_for_caret`] and [`visible_markers_for_selection`]. A row
/// with no revealed marker keeps hidden markers zero-width.
fn marker_ranges_for_row_state(
    row: &Row,
    source_start: usize,
    row_index: usize,
    active: Option<ActiveCaret>,
    selection: &Range<usize>,
    read_only: bool,
) -> Vec<Range<usize>> {
    if read_only || row.readonly || (active.is_none() && selection.start >= selection.end) {
        return Vec::new();
    }
    if !row.spans.iter().any(|span| span.marker) {
        return Vec::new();
    }
    let mut visible = Vec::new();
    if let Some(active) = active
        && active.row == row_index
    {
        visible.extend(visible_markers_for_caret(
            row,
            active.local.min(row.text.len()),
        ));
    }
    if selection.start < selection.end {
        let row_end = source_start.saturating_add(row.text.len());
        if selection.start < row_end && selection.end > source_start {
            let start = selection
                .start
                .saturating_sub(source_start)
                .min(row.text.len());
            let end = selection
                .end
                .saturating_sub(source_start)
                .min(row.text.len());
            if start < end {
                visible.extend(visible_markers_for_selection(row, start..end));
            }
        }
    }
    visible.sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
    visible.dedup();
    visible
}

/// Height of the front-matter card header row in design pixels.
///
/// The header is the panel title row; metadata body lines keep the compact
/// 20 px literal line height.
const METADATA_HEADER_HEIGHT: f32 = 30.0;

/// Number of source lines the front-matter card keeps visible when collapsed.
///
/// Only the opening fence row stays visible: it carries the card label and the
/// expand control, while every other YAML line keeps its height at zero.
pub const METADATA_COLLAPSED_LINES: usize = 1;

/// Display state of the leading YAML front-matter card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataInfo {
    /// Whole block range: byte 0 through the closing fence.
    pub range: Range<usize>,
    /// Number of source lines inside the block.
    pub lines: usize,
    /// Whether trailing lines are hidden behind the card's "展开" action.
    pub collapsed: bool,
}

impl MetadataInfo {
    /// Whether the block is long enough to collapse.
    pub fn collapsible(&self) -> bool {
        self.lines > METADATA_COLLAPSED_LINES
    }

    /// Number of visible source lines for the current state.
    pub fn visible_lines(&self) -> usize {
        if self.collapsed {
            METADATA_COLLAPSED_LINES.min(self.lines)
        } else {
            self.lines
        }
    }
}

/// Padding inside a rendered Mermaid diagram card, in design pixels.
pub const DIAGRAM_CARD_PADDING: f32 = 12.0;
/// Natural width cap of a diagram card when the viewport is wider.
pub const DIAGRAM_MAX_WIDTH: f32 = 720.0;
/// Natural height cap of a diagram card; taller scenes are scaled down.
pub const DIAGRAM_MAX_HEIGHT: f32 = 1200.0;

/// One rendered Mermaid diagram block inside the row store.
///
/// The block keeps every source row (byte-exact mapping stays intact). While
/// displayed, the opening fence row carries the diagram card height and the
/// remaining rows are zero-height hidden rows; entering the block or selecting
/// it reveals the ordinary fenced code rows.
#[derive(Debug, Clone)]
struct DiagramPlacement {
    /// Row indices owned by the fenced block (opening through closing fence).
    rows: Range<usize>,
    /// Source byte range of the whole block, inclusive of closing fence text.
    source: Range<usize>,
    scene: Arc<DiagramScene>,
    displayed: bool,
    opening_row: usize,
}

/// Display geometry of one diagram card, relative to its row origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiagramGeometry {
    pub card_x: f32,
    pub card_y: f32,
    pub card_width: f32,
    pub card_height: f32,
    pub diagram_x: f32,
    pub diagram_y: f32,
    pub diagram_width: f32,
    pub diagram_height: f32,
    pub scale: f32,
}

/// Borrowed diagram scene plus its display geometry for the UI bridge.
pub struct DiagramDisplay<'a> {
    pub scene: &'a DiagramScene,
    pub geometry: DiagramGeometry,
}

/// Source range and scene gathered before rows exist.
struct DiagramSpec {
    source: Range<usize>,
    scene: Arc<DiagramScene>,
}

/// Target row count per chunked row block.
///
/// Small enough that inserting into or rebuilding one block touches only a
/// bounded slice of rows, large enough to keep the block count (and the
/// Fenwick prefix index) tiny for 10 MB documents.
const ROW_BLOCK_TARGET: usize = 128;
/// Split a row block once it grows beyond this many rows.
const ROW_BLOCK_MAX: usize = 256;
/// Merge a small block into its neighbour when the combined size fits.
const ROW_BLOCK_MIN: usize = ROW_BLOCK_TARGET / 2;

/// Fenwick prefix-sum tree over unsigned block totals.
#[derive(Debug, Clone, Default)]
struct FenwickU64 {
    tree: Vec<u64>,
}

impl FenwickU64 {
    fn rebuild(&mut self, values: &[u64]) {
        let n = values.len();
        self.tree.clear();
        self.tree.resize(n + 1, 0);
        for (index, value) in values.iter().enumerate() {
            self.tree[index + 1] = *value;
        }
        for index in 1..=n {
            let parent = index + (index & index.wrapping_neg());
            if parent <= n {
                self.tree[parent] = self.tree[parent].wrapping_add(self.tree[index]);
            }
        }
    }

    fn prefix(&self, count: usize) -> u64 {
        let mut index = count.min(self.tree.len().saturating_sub(1));
        let mut sum = 0u64;
        while index > 0 {
            sum = sum.wrapping_add(self.tree[index]);
            index &= index - 1;
        }
        sum
    }

    fn total(&self) -> u64 {
        self.prefix(self.tree.len().saturating_sub(1))
    }

    fn add(&mut self, index: usize, delta: u64) {
        if delta == 0 {
            return;
        }
        let mut cursor = index + 1;
        while cursor < self.tree.len() {
            self.tree[cursor] = self.tree[cursor].wrapping_add(delta);
            cursor += cursor & cursor.wrapping_neg();
        }
    }

    fn sub(&mut self, index: usize, delta: u64) {
        if delta == 0 {
            return;
        }
        let mut cursor = index + 1;
        while cursor < self.tree.len() {
            self.tree[cursor] = self.tree[cursor].wrapping_sub(delta);
            cursor += cursor & cursor.wrapping_neg();
        }
    }

    fn update(&mut self, index: usize, old: u64, new: u64) {
        if new > old {
            self.add(index, new - old);
        } else if old > new {
            self.sub(index, old - new);
        }
    }

    /// Largest block prefix `k` whose cumulative sum is `<= target`.
    ///
    /// Returns `(k, prefix(k))`; callers guarantee `target` is inside the
    /// total sum so a block remains at index `k`.
    fn locate_prefix(&self, block_count: usize, target: u64) -> (usize, u64) {
        let mut index = 0usize;
        let mut accumulated = 0u64;
        if block_count == 0 {
            return (0, 0);
        }
        let mut step = 1usize << (usize::BITS - 1 - block_count.leading_zeros());
        while step > 0 {
            let next = index + step;
            if next <= block_count {
                let candidate = accumulated.wrapping_add(self.tree.get(next).copied().unwrap_or(0));
                if candidate <= target {
                    index = next;
                    accumulated = candidate;
                }
            }
            step >>= 1;
        }
        (index, accumulated)
    }
}

/// Fenwick prefix-sum tree over floating-point block heights.
#[derive(Debug, Clone, Default)]
struct FenwickF64 {
    tree: Vec<f64>,
}

impl FenwickF64 {
    fn rebuild(&mut self, values: &[f64]) {
        let n = values.len();
        self.tree.clear();
        self.tree.resize(n + 1, 0.0);
        for (index, value) in values.iter().enumerate() {
            self.tree[index + 1] = *value;
        }
        for index in 1..=n {
            let parent = index + (index & index.wrapping_neg());
            if parent <= n {
                self.tree[parent] += self.tree[index];
            }
        }
    }

    fn prefix(&self, count: usize) -> f64 {
        let mut index = count.min(self.tree.len().saturating_sub(1));
        let mut sum = 0.0f64;
        while index > 0 {
            sum += self.tree[index];
            index &= index - 1;
        }
        sum
    }

    fn total(&self) -> f64 {
        self.prefix(self.tree.len().saturating_sub(1))
    }

    fn add_delta(&mut self, index: usize, delta: f64) {
        if delta == 0.0 {
            return;
        }
        let mut cursor = index + 1;
        while cursor < self.tree.len() {
            self.tree[cursor] += delta;
            cursor += cursor & cursor.wrapping_neg();
        }
    }

    fn update(&mut self, index: usize, old: f64, new: f64) {
        self.add_delta(index, new - old);
    }
}

/// One chunk of rows, widths and their chunk-local totals.
#[derive(Debug, Clone, Default)]
struct RowBlock {
    rows: Vec<Row>,
    widths: Vec<f32>,
    /// Sum of `text.len() + 1` for every row in this block (source bytes plus
    /// the separator newline that precedes the next row).
    source_span: u64,
    height: f64,
    visual_count: u64,
}

impl RowBlock {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            rows: Vec::with_capacity(capacity),
            widths: Vec::with_capacity(capacity),
            source_span: 0,
            height: 0.0,
            visual_count: 0,
        }
    }

    fn from_parts(rows: Vec<Row>, widths: Vec<f32>) -> Self {
        debug_assert_eq!(rows.len(), widths.len());
        let mut block = Self {
            rows,
            widths,
            source_span: 0,
            height: 0.0,
            visual_count: 0,
        };
        block.recompute_totals();
        block
    }

    fn recompute_totals(&mut self) {
        let mut source_span = 0u64;
        let mut height = 0.0f64;
        let mut visual_count = 0u64;
        for row in &self.rows {
            source_span += row.text.len() as u64 + 1;
            height += row.height as f64;
            visual_count += row.line_count() as u64;
        }
        self.source_span = source_span;
        self.height = height;
        self.visual_count = visual_count;
    }

    /// Chunk-local source offset, top and visual start of a row.
    fn offsets_before(&self, local: usize) -> (usize, f32, usize) {
        let mut source = 0usize;
        let mut top = 0.0f64;
        let mut visual = 0usize;
        let end = local.min(self.rows.len());
        for row in &self.rows[..end] {
            source += row.text.len() + 1;
            top += row.height as f64;
            visual += row.line_count();
        }
        (source, top as f32, visual)
    }

    fn totals(&self) -> (u64, f64, u64, usize) {
        (
            self.source_span,
            self.height,
            self.visual_count,
            self.rows.len(),
        )
    }
}

/// Chunked row storage with block-relative coordinates and a Fenwick index.
///
/// Rows no longer carry document-global `source_start`/`top`/`visual_start`
/// fields. Each block stores only its own rows and totals; global coordinates
/// are recovered from the block prefix index, so inserting a row or changing
/// one row's height only touches the bounded block that owns it plus `O(log
/// blocks)` prefix updates.
#[derive(Debug, Clone)]
pub struct RowStore {
    blocks: Vec<RowBlock>,
    source_tree: FenwickU64,
    height_tree: FenwickF64,
    visual_tree: FenwickU64,
    row_tree: FenwickU64,
    len: usize,
}

impl RowStore {
    fn with_capacity(row_capacity: usize) -> Self {
        Self {
            blocks: Vec::with_capacity(row_capacity / ROW_BLOCK_TARGET + 1),
            source_tree: FenwickU64::default(),
            height_tree: FenwickF64::default(),
            visual_tree: FenwickU64::default(),
            row_tree: FenwickU64::default(),
            len: 0,
        }
    }

    /// Append one row while building a layout; call [`Self::finish_build`]
    /// once all rows are pushed.
    fn push_row(&mut self, row: Row, width: f32) {
        let needs_block = self
            .blocks
            .last()
            .is_none_or(|block| block.rows.len() >= ROW_BLOCK_TARGET);
        if needs_block {
            self.blocks.push(RowBlock::with_capacity(ROW_BLOCK_TARGET));
        }
        if let Some(block) = self.blocks.last_mut() {
            block.source_span += row.text.len() as u64 + 1;
            block.height += row.height as f64;
            block.visual_count += row.line_count() as u64;
            block.rows.push(row);
            block.widths.push(width);
        }
        self.len += 1;
    }

    fn finish_build(&mut self) {
        self.rebuild_trees();
    }

    fn rebuild_trees(&mut self) {
        let source: Vec<u64> = self.blocks.iter().map(|block| block.source_span).collect();
        let height: Vec<f64> = self.blocks.iter().map(|block| block.height).collect();
        let visual: Vec<u64> = self.blocks.iter().map(|block| block.visual_count).collect();
        let rows: Vec<u64> = self
            .blocks
            .iter()
            .map(|block| block.rows.len() as u64)
            .collect();
        self.source_tree.rebuild(&source);
        self.height_tree.rebuild(&height);
        self.visual_tree.rebuild(&visual);
        self.row_tree.rebuild(&rows);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn total_height(&self) -> f32 {
        self.height_tree.total() as f32
    }

    fn total_visual(&self) -> usize {
        self.visual_tree.total() as usize
    }

    fn locate_row(&self, index: usize) -> (usize, usize) {
        debug_assert!(index < self.len);
        let (block, base) = self.row_tree.locate_prefix(self.blocks.len(), index as u64);
        let block = block.min(self.blocks.len().saturating_sub(1));
        (block, index - base as usize)
    }

    fn view_at(&self, index: usize) -> RowView<'_> {
        let (block_index, local) = self.locate_row(index);
        let block = &self.blocks[block_index];
        let (local_source, local_top, local_visual) = block.offsets_before(local);
        let source_start = self.source_tree.prefix(block_index) as usize + local_source;
        let top = (self.height_tree.prefix(block_index) + local_top as f64) as f32;
        let visual_start = self.visual_tree.prefix(block_index) as usize + local_visual;
        RowView {
            row: &block.rows[local],
            source_start,
            top,
            visual_start,
        }
    }

    pub fn get(&self, index: usize) -> Option<RowView<'_>> {
        (index < self.len).then(|| self.view_at(index))
    }

    fn raw_row(&self, index: usize) -> &Row {
        let (block_index, local) = self.locate_row(index);
        &self.blocks[block_index].rows[local]
    }

    fn row_mut(&mut self, index: usize) -> &mut Row {
        let (block_index, local) = self.locate_row(index);
        &mut self.blocks[block_index].rows[local]
    }

    #[cfg(test)]
    fn width_at(&self, index: usize) -> f32 {
        let (block_index, local) = self.locate_row(index);
        self.blocks[block_index]
            .widths
            .get(local)
            .copied()
            .unwrap_or(0.0)
    }

    fn source_start_at(&self, index: usize) -> usize {
        let (block_index, local) = self.locate_row(index);
        let (local_source, _, _) = self.blocks[block_index].offsets_before(local);
        self.source_tree.prefix(block_index) as usize + local_source
    }

    fn source_end_at(&self, index: usize) -> usize {
        let (block_index, local) = self.locate_row(index);
        let row = &self.blocks[block_index].rows[local];
        self.source_start_at(index) + row.text.len()
    }

    fn visual_start_at(&self, index: usize) -> usize {
        let (block_index, local) = self.locate_row(index);
        let (_, _, local_visual) = self.blocks[block_index].offsets_before(local);
        self.visual_tree.prefix(block_index) as usize + local_visual
    }

    fn update_block_trees(&mut self, block_index: usize, old: (u64, f64, u64, usize)) {
        let new = self.blocks[block_index].totals();
        self.source_tree.update(block_index, old.0, new.0);
        self.height_tree.update(block_index, old.1, new.1);
        self.visual_tree.update(block_index, old.2, new.2);
        self.row_tree
            .update(block_index, old.3 as u64, new.3 as u64);
    }

    /// Recompute block totals and prefix index after mutating `row_mut` rows.
    fn touch_rows(&mut self, range: Range<usize>) {
        if self.len == 0 || range.start >= range.end {
            return;
        }
        let start = range.start.min(self.len - 1);
        let end = range.end.min(self.len);
        let mut cursor = start;
        while cursor < end {
            let (block_index, local) = self.locate_row(cursor);
            let old = self.blocks[block_index].totals();
            self.blocks[block_index].recompute_totals();
            self.update_block_trees(block_index, old);
            let block_len = self.blocks[block_index].rows.len();
            let next = cursor - local + block_len;
            if next <= cursor {
                break;
            }
            cursor = next;
        }
    }

    /// Recompute block totals and prefix indexes for the blocks owning sorted
    /// row indices.
    fn touch_row_indices(&mut self, rows: &[usize]) {
        if self.len == 0 || rows.is_empty() {
            return;
        }
        let mut previous_block = None;
        for &index in rows {
            if index >= self.len {
                continue;
            }
            let (block_index, _) = self.locate_row(index);
            if previous_block == Some(block_index) {
                continue;
            }
            previous_block = Some(block_index);
            let old = self.blocks[block_index].totals();
            self.blocks[block_index].recompute_totals();
            self.update_block_trees(block_index, old);
        }
    }

    /// Replace one row in place and refresh its block totals/index.
    fn set_row(&mut self, index: usize, row: Row, width: f32) {
        let (block_index, local) = self.locate_row(index);
        let old = self.blocks[block_index].totals();
        self.blocks[block_index].rows[local] = row;
        self.blocks[block_index].widths[local] = width;
        self.blocks[block_index].recompute_totals();
        self.update_block_trees(block_index, old);
    }

    /// Insert rows at `index`, splitting oversized blocks.
    fn insert_rows_at(&mut self, index: usize, rows: Vec<Row>, widths: Vec<f32>) {
        debug_assert_eq!(rows.len(), widths.len());
        if rows.is_empty() {
            return;
        }
        let old_len = self.len;
        let index = index.min(old_len);
        if self.blocks.is_empty() {
            let total = rows.len();
            let mut rows = rows.into_iter().zip(widths);
            let mut remaining = total;
            while remaining > 0 {
                let take = remaining.min(ROW_BLOCK_TARGET);
                let mut block_rows = Vec::with_capacity(take);
                let mut block_widths = Vec::with_capacity(take);
                for _ in 0..take {
                    if let Some((row, width)) = rows.next() {
                        block_rows.push(row);
                        block_widths.push(width);
                    }
                }
                self.blocks
                    .push(RowBlock::from_parts(block_rows, block_widths));
                remaining -= take;
            }
            self.len = total;
            self.rebuild_trees();
            return;
        }
        let (block_index, local) = if index == old_len {
            let last = self.blocks.len() - 1;
            (last, self.blocks[last].rows.len())
        } else {
            self.locate_row(index)
        };
        let old = self.blocks[block_index].totals();
        let added = rows.len();
        self.blocks[block_index].rows.splice(local..local, rows);
        self.blocks[block_index].widths.splice(local..local, widths);
        self.blocks[block_index].recompute_totals();
        self.len += added;

        let mut structure_changed = false;
        let mut affected_end = block_index;
        let mut scan = block_index;
        while scan <= affected_end {
            if self.blocks[scan].rows.len() > ROW_BLOCK_MAX {
                let split_at = self.blocks[scan].rows.len() / 2;
                let rows_tail = self.blocks[scan].rows.split_off(split_at);
                let widths_tail = self.blocks[scan].widths.split_off(split_at);
                self.blocks[scan].recompute_totals();
                let tail = RowBlock::from_parts(rows_tail, widths_tail);
                self.blocks.insert(scan + 1, tail);
                structure_changed = true;
                affected_end += 1;
                // Recheck the left half before moving on.
                continue;
            }
            scan += 1;
        }
        if structure_changed {
            self.rebuild_trees();
        } else {
            self.update_block_trees(block_index, old);
        }
    }

    /// Remove rows in `[range.start, range.end)`.
    fn remove_range(&mut self, range: Range<usize>) {
        let start = range.start.min(self.len);
        let end = range.end.min(self.len);
        if start >= end {
            return;
        }
        let removed = end - start;
        if start == 0 && end == self.len {
            self.blocks.clear();
            self.len = 0;
            self.rebuild_trees();
            return;
        }
        let (start_block, start_local) = self.locate_row(start);
        if end == self.len {
            let block = &mut self.blocks[start_block];
            block.rows.drain(start_local..);
            block.widths.drain(start_local..);
            block.recompute_totals();
            self.blocks.truncate(start_block + 1);
            if self.blocks[start_block].rows.is_empty() && start_block > 0 {
                self.blocks.remove(start_block);
            }
        } else {
            let (end_block, end_local) = self.locate_row(end);
            if start_block == end_block {
                let block = &mut self.blocks[start_block];
                block.rows.drain(start_local..end_local);
                block.widths.drain(start_local..end_local);
                if block.rows.is_empty() {
                    self.blocks.remove(start_block);
                } else {
                    block.recompute_totals();
                }
            } else {
                {
                    let start = &mut self.blocks[start_block];
                    start.rows.drain(start_local..);
                    start.widths.drain(start_local..);
                    if !start.rows.is_empty() {
                        start.recompute_totals();
                    }
                }
                {
                    let finish = &mut self.blocks[end_block];
                    finish.rows.drain(..end_local);
                    finish.widths.drain(..end_local);
                    finish.recompute_totals();
                }
                if self.blocks[start_block].rows.is_empty() {
                    // Remove the empty start block and the fully removed middle
                    // blocks, leaving the drained end block at `start_block`.
                    self.blocks.drain(start_block..end_block);
                } else {
                    self.blocks.drain(start_block + 1..end_block);
                }
            }
        }
        self.len -= removed;
        if self.blocks.is_empty() {
            self.len = 0;
            self.rebuild_trees();
            return;
        }
        // Merge small neighbours so repeated edits cannot leave many tiny
        // blocks; full-size neighbours stay split to avoid insert/delete
        // thrash around the split threshold.
        let mut cursor = 0usize;
        while cursor + 1 < self.blocks.len() {
            let left = self.blocks[cursor].rows.len();
            let right = self.blocks[cursor + 1].rows.len();
            if (left < ROW_BLOCK_MIN || right < ROW_BLOCK_MIN) && left + right <= ROW_BLOCK_MAX {
                let mut tail = self.blocks.remove(cursor + 1);
                let block = &mut self.blocks[cursor];
                block.rows.append(&mut tail.rows);
                block.widths.append(&mut tail.widths);
                block.recompute_totals();
                cursor = cursor.saturating_sub(1);
            } else {
                cursor += 1;
            }
        }
        self.rebuild_trees();
    }

    /// Replace `range` with `rows`, reusing blocks for equal-length rewrites.
    fn replace_range(&mut self, range: Range<usize>, rows: Vec<Row>, widths: Vec<f32>) {
        debug_assert_eq!(rows.len(), widths.len());
        let start = range.start.min(self.len);
        let end = range.end.min(self.len);
        let replaced = end.saturating_sub(start);
        if replaced == rows.len() && replaced > 0 {
            let mut rows = rows.into_iter();
            let mut widths = widths.into_iter();
            let mut cursor = start;
            while cursor < end {
                let (block_index, local) = self.locate_row(cursor);
                let available = self.blocks[block_index].rows.len() - local;
                let take = available.min(end - cursor);
                let old = self.blocks[block_index].totals();
                for offset in 0..take {
                    if let (Some(row), Some(width)) = (rows.next(), widths.next()) {
                        self.blocks[block_index].rows[local + offset] = row;
                        self.blocks[block_index].widths[local + offset] = width;
                    }
                }
                self.blocks[block_index].recompute_totals();
                self.update_block_trees(block_index, old);
                cursor += take;
            }
            return;
        }
        self.remove_range(start..end);
        self.insert_rows_at(start, rows, widths);
    }

    /// Move all rows and widths out of the store (used for small windows).
    fn into_rows_and_widths(self) -> (Vec<Row>, Vec<f32>) {
        let capacity = self.len;
        let mut rows = Vec::with_capacity(capacity);
        let mut widths = Vec::with_capacity(capacity);
        for block in self.blocks {
            rows.extend(block.rows);
            widths.extend(block.widths);
        }
        (rows, widths)
    }

    pub fn iter(&self) -> RowsIter<'_> {
        self.iter_range(0..self.len)
    }

    pub fn iter_range(&self, range: Range<usize>) -> RowsIter<'_> {
        let start = range.start.min(self.len);
        let end = range.end.min(self.len).max(start);
        if start >= end {
            return RowsIter {
                store: self,
                front: start,
                back: start,
                block: self.blocks.len(),
                local: 0,
                source_start: 0,
                top: 0.0,
                visual_start: 0,
            };
        }
        let (block, local) = self.locate_row(start);
        let (local_source, local_top, local_visual) = self.blocks[block].offsets_before(local);
        RowsIter {
            store: self,
            front: start,
            back: end,
            block,
            local,
            source_start: self.source_tree.prefix(block) as usize + local_source,
            top: self.height_tree.prefix(block) + local_top as f64,
            visual_start: self.visual_tree.prefix(block) as usize + local_visual,
        }
    }

    pub fn first(&self) -> Option<RowView<'_>> {
        self.get(0)
    }

    pub fn last(&self) -> Option<RowView<'_>> {
        self.len.checked_sub(1).and_then(|index| self.get(index))
    }

    fn partition_point<F>(&self, mut predicate: F) -> usize
    where
        F: FnMut(RowView<'_>) -> bool,
    {
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if predicate(self.view_at(mid)) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn row_for_offset(&self, offset: usize) -> usize {
        if self.len == 0 {
            return 0;
        }
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.source_start_at(mid) <= offset {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.saturating_sub(1).min(self.len - 1)
    }

    fn row_for_visual(&self, visual: usize) -> Option<(usize, usize)> {
        if self.len == 0 {
            return None;
        }
        let visual = visual.min(self.total_visual().saturating_sub(1));
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.visual_start_at(mid) <= visual {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let row = lo.saturating_sub(1).min(self.len - 1);
        Some((row, visual - self.visual_start_at(row)))
    }

    fn max_width(&self, minimum: f32) -> f32 {
        let mut width = minimum;
        for block in &self.blocks {
            for value in &block.widths {
                width = width.max(*value);
            }
        }
        width
    }

    fn for_each_row_mut_from<F>(&mut self, from: usize, mut apply: F)
    where
        F: FnMut(&mut Row),
    {
        if self.len == 0 || from >= self.len {
            return;
        }
        let (block_index, local) = self.locate_row(from);
        for (index, block) in self.blocks.iter_mut().enumerate().skip(block_index) {
            let start = if index == block_index { local } else { 0 };
            for row in &mut block.rows[start..] {
                apply(row);
            }
        }
    }
}

impl<'a> IntoIterator for &'a RowStore {
    type Item = RowView<'a>;
    type IntoIter = RowsIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl std::ops::Index<usize> for RowStore {
    type Output = Row;

    fn index(&self, index: usize) -> &Row {
        self.raw_row(index)
    }
}

/// Borrowed view of one row with its document-global coordinates resolved
/// from the owning [`RowStore`].
#[derive(Debug, Clone, Copy)]
pub struct RowView<'a> {
    row: &'a Row,
    source_start: usize,
    top: f32,
    visual_start: usize,
}

impl RowView<'_> {
    pub fn row(&self) -> &Row {
        self.row
    }

    /// Byte offset of the row start in the full document.
    pub fn source_start(&self) -> usize {
        self.source_start
    }

    /// Byte offset just past the row text (excluding the newline).
    pub fn source_end(&self) -> usize {
        self.source_start + self.row.text.len()
    }

    /// Visual top of the row in the full content coordinate space.
    pub fn top(&self) -> f32 {
        self.top
    }

    /// Index of the first visual line in the flat `ListView` model.
    pub fn visual_start(&self) -> usize {
        self.visual_start
    }

    /// Byte offset in the full document for a row-local byte offset.
    pub fn source_offset(&self, local: usize) -> usize {
        self.source_start + local.min(self.row.text.len())
    }

    /// Horizontal caret position for a global source offset.
    pub fn x_at_source(&self, offset: usize) -> f32 {
        self.row
            .x_at_local(offset.saturating_sub(self.source_start))
    }

    /// Horizontal display position for a global source offset.
    pub fn x_at_source_visible(&self, offset: usize, visible_markers: &[Range<usize>]) -> f32 {
        self.row
            .x_at_local_visible(offset.saturating_sub(self.source_start), visible_markers)
    }

    /// Horizontal display position for a global source offset.
    pub fn display_x_at_source(&self, offset: usize, hide_markers: bool) -> f32 {
        self.row
            .display_x_at_local(offset.saturating_sub(self.source_start), hide_markers)
    }
}

impl std::ops::Deref for RowView<'_> {
    type Target = Row;

    fn deref(&self) -> &Row {
        self.row
    }
}

pub struct RowsIter<'a> {
    store: &'a RowStore,
    front: usize,
    back: usize,
    block: usize,
    local: usize,
    source_start: usize,
    top: f64,
    visual_start: usize,
}

impl<'a> Iterator for RowsIter<'a> {
    type Item = RowView<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        while self.block < self.store.blocks.len()
            && self.local >= self.store.blocks[self.block].rows.len()
        {
            self.block += 1;
            self.local = 0;
        }
        let block = self.store.blocks.get(self.block)?;
        let row = block.rows.get(self.local)?;
        let view = RowView {
            row,
            source_start: self.source_start,
            top: self.top as f32,
            visual_start: self.visual_start,
        };
        self.local += 1;
        self.front += 1;
        self.source_start += row.text.len() + 1;
        self.top += row.height as f64;
        self.visual_start += row.line_count();
        Some(view)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.back.saturating_sub(self.front);
        (remaining, Some(remaining))
    }
}

impl DoubleEndedIterator for RowsIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        self.back -= 1;
        Some(self.store.view_at(self.back))
    }
}

impl ExactSizeIterator for RowsIter<'_> {}

/// A parsed row/layout snapshot for one document revision.
#[derive(Debug, Clone)]
pub struct WysiwygLayout {
    pub rows: RowStore,
    pub total_height: f32,
    /// Natural content width when wrapping is disabled (W1 behaviour).
    pub content_width: f32,
    /// Active wrap width; `None` means one visual line per source row.
    wrap_width: Option<f32>,
    /// Right padding in pixels (scaled from `PADDING_X`).
    right_padding: f32,
    /// Left edge of the visual writing column (body/heading text edge).
    ///
    /// Block backgrounds (code cards, quote tint, read-only placeholder and
    /// table header lines) start here, so they share the body/heading left
    /// edge exactly like the reference layout.
    block_left: f32,
    /// Number of rendered GFM tables in this snapshot.
    table_count: usize,
    source_len: usize,
    /// Caret row/local whose markers are currently revealed to the layout.
    ///
    /// Inactive rows treat hidden markers as zero-width; the active row counts
    /// the markers it paints, so clicking a link can reflow that row.
    active: Option<ActiveCaret>,
    /// Non-empty selection whose touched elements reveal their Markdown
    /// markers. Stored in document offsets and mapped to row-local ranges so
    /// selected rows wrap with the same source text the renderer paints.
    marker_selection: Range<usize>,
    /// Read-only snapshots suppress every active-row marker reveal so clicking
    /// Markdown syntax never switches the rendered text back to source.
    read_only: bool,
    /// Leading YAML front-matter card state, when the document has one.
    metadata: Option<MetadataInfo>,
    /// Rendered Mermaid diagram blocks, sorted by row order.
    diagrams: Vec<DiagramPlacement>,
    /// Whether the document defines link references or footnotes anywhere.
    ///
    /// Reference definitions resolve inline spans across block boundaries and
    /// footnote numbers depend on first-reference order, so documents that
    /// contain them keep taking the full rebuild path for structural edits.
    has_global_definitions: bool,
}

impl WysiwygLayout {
    /// Build the layout from the Markdown source and its parsed Markdown model.
    pub fn build(source: &str, doc: &MarkdownDoc) -> Self {
        Self::build_with_font_wrap(source, doc, 1.0, FontMetrics::default(), None)
    }

    /// Owned-document variant of [`Self::build`] that releases the parsed
    /// document before materializing rows.
    pub fn build_owned(source: &str, doc: MarkdownDoc) -> Self {
        Self::build_owned_with_font_wrap(source, doc, 1.0, FontMetrics::default(), None)
    }

    /// Build with a font scale and measured font metrics.
    ///
    /// `font_scale` is relative to the 14 px design baseline; `metrics` holds
    /// the editor font's per-class advances in em units. Invalid values fall
    /// back to the design defaults so layout can never produce NaN geometry.
    pub fn build_with_font(
        source: &str,
        doc: &MarkdownDoc,
        font_scale: f32,
        metrics: FontMetrics,
    ) -> Self {
        Self::build_with_font_wrap(source, doc, font_scale, metrics, None)
    }

    /// Build with soft wrapping at `wrap_width` (editor viewport width).
    ///
    /// `None` preserves the W1 single-line layout. The initial layout treats
    /// every source row as inactive (hidden markers are zero-width); callers
    /// apply the caret row with [`WysiwygLayout::set_active_caret`] so it counts
    /// the markers it reveals.
    pub fn build_with_font_wrap(
        source: &str,
        doc: &MarkdownDoc,
        font_scale: f32,
        metrics: FontMetrics,
        wrap_width: Option<f32>,
    ) -> Self {
        let parts = layout_parts(source, doc);
        Self::from_parts(
            source,
            doc.front_matter(),
            parts,
            font_scale,
            metrics,
            wrap_width,
        )
    }

    /// Build from an owned Markdown document, consuming it one top-level block
    /// at a time.
    ///
    /// A 10 MB document's parsed `MarkdownDoc` can take ~220 MB. The Wysiwyg
    /// layout only needs the block spans and inline styles; `layout_parts_owned`
    /// drops each block's strings/children as soon as its spans are collected,
    /// so the document and all block/run spans are never fully resident
    /// together. This keeps the peak below the M9 300 MB budget.
    pub fn build_owned_with_font(
        source: &str,
        doc: MarkdownDoc,
        font_scale: f32,
        metrics: FontMetrics,
    ) -> Self {
        Self::build_owned_with_font_wrap(source, doc, font_scale, metrics, None)
    }

    /// Owned-document variant of [`Self::build_with_font_wrap`].
    pub fn build_owned_with_font_wrap(
        source: &str,
        doc: MarkdownDoc,
        font_scale: f32,
        metrics: FontMetrics,
        wrap_width: Option<f32>,
    ) -> Self {
        let front_matter = doc.front_matter();
        let parts = layout_parts_owned(source, doc);
        Self::from_parts(source, front_matter, parts, font_scale, metrics, wrap_width)
    }

    /// Build a plain source layout without parsing Markdown.
    ///
    /// Source mode uses the same lazy `ListView`/row geometry as Wysiwyg, but
    /// every source line is one unstyled row: all Markdown markers stay
    /// visible, no block is read-only, and there are no tables or images.
    /// Reusing [`Row`] keeps caret, selection, soft-wrap and hit-testing code
    /// shared with the rich layout while the controller remains the only
    /// owner of the full document.
    pub fn build_source(
        source: &str,
        font_scale: f32,
        metrics: FontMetrics,
        wrap_width: Option<f32>,
    ) -> Self {
        let font_scale = if font_scale.is_finite() && font_scale > 0.0 {
            font_scale
        } else {
            1.0
        };
        let metrics = metrics.sanitized();
        let line_index = LineIndex::new(source);
        let line_starts = line_index.line_starts().to_vec();
        let wrap_width = wrap_width.filter(|width| width.is_finite() && *width > 1.0);
        let right_padding = PADDING_X * font_scale;
        let content_x = PADDING_X * font_scale;
        let (design_font_size, _) = row_metrics(RowKind::Paragraph);
        let font_size = design_font_size * font_scale;
        // The native source editor uses `line-height-factor: 1.25`; keep the
        // virtual row grid on that factor as the design pitch, but never let
        // the row be shorter than the measured font box or the painted caret
        // and the glyphs would overflow into the next line.
        let line_height = (font_size * 1.25).max(metrics.caret_box() * font_size);
        let char_width = font_size * metrics.cell;
        let mut rows = RowStore::with_capacity(line_starts.len());
        let mut content_width = PADDING_X * 2.0 * font_scale;

        for line in 1..=line_starts.len() {
            let start = line_starts[line - 1];
            let end = if line < line_starts.len() {
                line_starts[line].saturating_sub(1)
            } else {
                source.len()
            };
            let text = source.get(start..end).unwrap_or_default().to_owned();
            let spans = if text.is_empty() {
                Box::new([])
            } else {
                vec![StyleSpan {
                    range: 0..text.len(),
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    code: false,
                    link: false,
                    footnote: false,
                    footnote_number: None,
                    url: None,
                    marker: false,

                    image: None,
                }]
                .into_boxed_slice()
            };
            let raw_columns = columns_of(&text, &metrics);
            let mut row = Row {
                text,
                kind: RowKind::Paragraph,
                level: 0,
                quote_depth: 0,
                list_depth: 0,
                readonly: false,
                hidden: false,
                footnote: None,
                footnote_body: false,
                plain: true,
                code_syntax: 0,
                font_size,
                font_scale,
                char_width,
                metrics,
                line_height,
                height: line_height,
                raw_columns,
                visual_lines: VisualLines::One(VisualLine { start: 0, end: 0 }),
                content_x,
                setext_underline: false,
                table: None,
                table_after: None,
                table_add_row: false,
                image: None,
                spans,
            };
            row.apply_wrap(wrap_width, right_padding, &[]);
            let row_width = row_right_edge(&row, right_padding);
            content_width = content_width.max(row_width);
            rows.push_row(row, row_width);
        }
        rows.finish_build();
        let total_height = rows.total_height();

        Self {
            rows,
            total_height,
            content_width,
            wrap_width,
            right_padding,
            block_left: PADDING_X * font_scale,
            table_count: 0,
            source_len: source.len(),
            active: None,
            marker_selection: 0..0,
            read_only: false,
            metadata: None,
            diagrams: Vec::new(),
            has_global_definitions: false,
        }
    }

    fn from_parts(
        source: &str,
        front_matter: Option<Range<usize>>,
        parts: LayoutParts,
        font_scale: f32,
        metrics: FontMetrics,
        wrap_width: Option<f32>,
    ) -> Self {
        let LayoutParts {
            mut block_spans,
            continuation_prefixes,
            footnotes,
            reference_definitions,
        } = parts;
        let has_global_definitions = !footnotes.is_empty() || !reference_definitions.is_empty();
        let font_scale = if font_scale.is_finite() && font_scale > 0.0 {
            font_scale
        } else {
            1.0
        };
        let metrics = metrics.sanitized();
        let diagram_specs = collect_diagram_specs(source, &block_spans, font_scale, metrics);
        let line_index = LineIndex::new(source);
        let line_starts = line_index.line_starts().to_vec();

        let mut rows = RowStore::with_capacity(line_starts.len());
        let mut previous_table: Option<(usize, usize, f32, f32)> = None;
        let mut active: Vec<usize> = Vec::new();
        let mut ended_spans: Vec<usize> = Vec::new();
        let mut span_cursor = 0usize;
        let mut content_width = PADDING_X * 2.0 * font_scale;
        let mut table_widths: HashMap<usize, (Arc<[f32]>, f32)> = HashMap::new();
        let mut table_indices: HashMap<usize, usize> = HashMap::new();
        let tables: Vec<(Range<usize>, Arc<TableGrid>)> = block_spans
            .iter()
            .filter_map(|span| span.table.clone().map(|grid| (span.range.clone(), grid)))
            .collect();
        let mut table_cursor = 0usize;
        // Image blocks are read from a separate cursor because a list/quote
        // marker can put the block's start after the line's probe offset.
        let images: Vec<usize> = block_spans
            .iter()
            .enumerate()
            .filter_map(|(index, span)| span.image.is_some().then_some(index))
            .collect();
        let mut image_cursor = 0usize;
        // Link reference definitions are not blocks; their spans are matched
        // against each source line in source order.
        let mut definition_cursor = 0usize;
        // Footnote definitions are matched the same way; only their first line
        // carries the marker, while the body rows stay ordinary editable prose.
        let mut footnote_cursor = 0usize;
        // A lazy continuation without the required indentation is ordinary
        // prose, and later indented lines in the same paragraph stay outside
        // the footnote card. Blank separators keep the card only when they
        // carry the expected continuation indentation themselves.
        let mut footnote_lazy_continuation = false;
        let mut footnote_continuation_closed = false;
        let mut footnote_expected_prefix: Option<String> = None;
        let mut previous: Option<BlockSpan> = None;
        let wrap_width = wrap_width.filter(|width| width.is_finite() && *width > 1.0);
        let right_padding = PADDING_X * font_scale;
        let metadata = front_matter.as_ref().map(|range| MetadataInfo {
            range: range.clone(),
            lines: source[..range.end].matches('\n').count() + 1,
            collapsed: false,
        });

        for line in 1..=line_starts.len() {
            let start = line_starts[line - 1];
            let end = if line < line_starts.len() {
                line_starts[line] - 1
            } else {
                source.len()
            };

            let text = source.get(start..end).unwrap_or_default().to_owned();
            // Lines inside the leading YAML block are literal metadata. They
            // keep their raw text but must not inherit list/quote indentation,
            // table grids or image rows from the Markdown parser's reading of
            // the block.
            let in_front_matter = front_matter.as_ref().is_some_and(|range| start < range.end);
            // Child blocks inside a list item (nested lists, quotes, code) and
            // loose-list continuation paragraphs start after the line's quote/
            // indentation prefix, so their parser range begins after the line
            // start. Probe with the first content byte to keep their quote/list
            // depth.
            let line_parts = line_layout(&text);
            let probe = if text.trim().is_empty() {
                start
            } else {
                start + line_parts.content_start
            };
            // Push spans that start anywhere on this source line. A list item
            // marker or quote prefix can put a child paragraph's range start
            // after `probe`; it still owns the line's inline runs.
            while span_cursor < block_spans.len() && block_spans[span_cursor].range.start <= end {
                active.push(span_cursor);
                span_cursor += 1;
            }
            ended_spans.clear();
            active.retain(|index| {
                let keep = block_spans[*index].range.end > probe;
                if !keep {
                    ended_spans.push(*index);
                }
                keep
            });
            for index in ended_spans.drain(..) {
                block_spans[index].runs = None;
            }
            let line_runs = active
                .iter()
                .filter_map(|&index| {
                    let span = &block_spans[index];
                    span.runs
                        .as_ref()
                        .filter(|_| span.range.start <= end && span.range.end > start)
                        .map(|runs| {
                            (
                                span.range.end.saturating_sub(span.range.start),
                                runs.clone(),
                            )
                        })
                })
                .min_by_key(|(len, _)| *len)
                .map(|(_, runs)| runs);
            let context = active
                .iter()
                .map(|index| block_spans[*index].clone())
                .filter(|span| span.range.start <= probe && span.range.end >= probe)
                .min_by_key(|span| span.range.end.saturating_sub(span.range.start))
                .or(previous)
                .unwrap_or(BlockSpan {
                    range: start..end,
                    kind: RowKind::Paragraph,
                    quote: 0,
                    list: 0,
                    readonly: false,
                    indented_code: false,
                    code: None,
                    table: None,
                    image: None,
                    runs: None,
                });
            previous = Some(context.clone());
            // A list and its item can share one parser range, and nested list
            // spans are only active once the probe reaches their marker. Use
            // the deepest enclosing list level for the rendered indent.
            let context_list = active
                .iter()
                .map(|index| &block_spans[*index])
                .filter(|span| span.range.start <= probe)
                .map(|span| span.list)
                .max()
                .unwrap_or(context.list);

            let literal_placeholder = in_front_matter;
            while reference_definitions
                .get(definition_cursor)
                .is_some_and(|definition| definition.range.end <= start)
            {
                definition_cursor += 1;
            }
            // A title on the following line extends the span, so both lines
            // stay metadata. Blank lines never match (`end == start`).
            let reference_definition = reference_definitions
                .get(definition_cursor)
                .filter(|definition| definition.range.start < end && definition.range.end > start);
            // `pulldown-cmark` requires a non-empty footnote label, so an
            // empty `[^]:` is reported as a link reference definition named
            // `^` while the user is deleting/typing a label. Keep that line in
            // the footnote card instead of flipping it into a link.
            let empty_footnote = reference_definition
                .and_then(|definition| empty_footnote_prefix(&text, start, definition));
            let reference_definition_line =
                reference_definition.is_some() && empty_footnote.is_none();
            let line_prefix = content_block_prefix(&text);
            while footnotes
                .get(footnote_cursor)
                .is_some_and(|(range, _)| range.end <= start)
            {
                footnote_cursor += 1;
            }
            let footnote_range = footnotes.get(footnote_cursor).map(|(range, _)| range);
            let footnote_line = footnotes
                .get(footnote_cursor)
                .filter(|(_, info)| info.prefix.start >= start && info.prefix.start < end)
                .map(|(_, info)| info.clone());
            if let Some(info) = footnote_line.as_ref() {
                let marker_start = info.prefix.start.saturating_sub(start).min(text.len());
                footnote_expected_prefix =
                    footnote_first_line_continuation_prefix(&text, marker_start);
            } else if let Some(prefix) = empty_footnote.as_ref() {
                footnote_expected_prefix =
                    footnote_first_line_continuation_prefix(&text, prefix.start);
            }
            // The parser's definition range covers the body rows, including
            // same-paragraph lazy continuations. Only the first line, the
            // synthetic empty-label card, matching continuation prefixes, and
            // blank separators that themselves carry the expected indentation
            // stay in the footnote card; an unindented line or an empty
            // separator closes the card until the next definition starts.
            let inside_footnote_range = footnote_range.is_some_and(|range| range.contains(&start));
            let footnote_blank = text.trim().is_empty();
            let footnote_continuation = footnote_expected_prefix
                .as_deref()
                .is_some_and(|prefix| !prefix.is_empty() && text.starts_with(prefix));
            let footnote_body = if empty_footnote.is_some() || footnote_line.is_some() {
                footnote_lazy_continuation = false;
                footnote_continuation_closed = false;
                true
            } else if inside_footnote_range && footnote_blank {
                let prefix_only = footnote_expected_prefix
                    .as_deref()
                    .is_some_and(|prefix| !prefix.is_empty() && text.starts_with(prefix));
                if prefix_only && !footnote_continuation_closed && !footnote_lazy_continuation {
                    true
                } else {
                    if !prefix_only {
                        footnote_continuation_closed = true;
                    }
                    false
                }
            } else if inside_footnote_range && !footnote_blank {
                if footnote_continuation_closed || footnote_lazy_continuation {
                    false
                } else if footnote_continuation {
                    true
                } else {
                    footnote_lazy_continuation = true;
                    false
                }
            } else {
                false
            };
            let mut row_footnote = None;
            let mut kind = if in_front_matter {
                // Front matter is metadata, not the paragraph/heading the
                // Markdown parser may see. Keep it visible and read-only
                // instead of hiding unmatched marker characters or rewriting
                // the block; the bridge paints it as a metadata card.
                RowKind::FrontMatter
            } else if let Some(prefix) = empty_footnote.clone() {
                // The label is temporarily empty but the line is being edited
                // as a footnote; keep the card and number placeholder until a
                // non-empty label reparses as a real GFM footnote.
                row_footnote = Some(Arc::new(FootnoteRowInfo {
                    label: String::new(),
                    number: None,
                    prefix,
                }));
                RowKind::FootnoteDefinition
            } else if reference_definition_line {
                // Link reference definitions are metadata. They have no text
                // runs, so rendering them as prose would hide the brackets as
                // unmatched markers; keep the source line visible instead.
                RowKind::ReferenceDefinition
            } else if let Some(info) = footnote_line.as_ref() {
                // The definition marker is a hidden, protected prefix; the
                // body (child blocks) stays editable. The kind lets the bridge
                // paint the footnote number in the indent column. Store the
                // prefix relative to this row: incremental edits move
                // `source_start`, and the marker must follow it without
                // rewriting shared footnote metadata.
                row_footnote = Some(Arc::new(FootnoteRowInfo {
                    label: info.label.clone(),
                    number: info.number,
                    prefix: (info.prefix.start - start)..(info.prefix.end - start),
                }));
                RowKind::FootnoteDefinition
            } else if text.trim().is_empty()
                && !(matches!(
                    context.kind,
                    RowKind::CodeBlock | RowKind::Table | RowKind::RawHtml | RowKind::Image
                ) && context.range.contains(&start))
            {
                // A literal block's parser range stops before the newline that
                // ends it, so the first blank line after the block falls back
                // to `previous`. Only blank lines actually inside the literal
                // range keep that kind; otherwise they are ordinary blanks.
                RowKind::Blank
            } else if matches!(context.kind, RowKind::BlockQuote | RowKind::List) {
                // A quote/list child block starts after the prefix, so it may
                // not be active yet at the source line's first byte. Use the
                // line prefix to recover the nested visual kind (quote heading,
                // quote list, fenced code inside a quote, ...).
                match line_prefix {
                    RowKind::Heading(_)
                    | RowKind::CodeBlock
                    | RowKind::Rule
                    | RowKind::Table
                    | RowKind::FrontMatter
                    | RowKind::RawHtml
                    | RowKind::List => line_prefix,
                    RowKind::BlockQuote if context.kind == RowKind::BlockQuote => line_prefix,
                    _ => context.kind,
                }
            } else if context.kind == RowKind::Paragraph
                && line_prefix != RowKind::Paragraph
                && indentation_columns(&text) <= 3
            {
                // Valid block quotes/headings may be preceded by up to three
                // spaces. The parser's span then starts after the line start,
                // so recover the visual kind from the source prefix. Four or
                // more spaces stay a paragraph continuation (for example a
                // `    # 1` line after its list item marker is removed).
                match line_prefix {
                    RowKind::Heading(_)
                    | RowKind::BlockQuote
                    | RowKind::CodeBlock
                    | RowKind::Rule
                    | RowKind::Table
                    | RowKind::FrontMatter
                    | RowKind::RawHtml
                    | RowKind::Image
                    | RowKind::List => line_prefix,
                    RowKind::Paragraph
                    | RowKind::ListItem
                    | RowKind::Blank
                    | RowKind::ReferenceDefinition
                    | RowKind::FootnoteDefinition => context.kind,
                }
            } else {
                context.kind
            };
            while table_cursor < tables.len() && tables[table_cursor].0.end <= start {
                table_cursor += 1;
            }
            let table = if in_front_matter {
                None
            } else {
                tables
                    .get(table_cursor)
                    .filter(|(range, _)| range.start <= end && range.end > start)
                    .map(|(_, grid)| grid.clone())
            };
            let table_info = table.as_ref().and_then(|grid| {
                let row = grid.row_for_line_start(start)?;
                let (widths, total_width) = table_widths
                    .entry(grid.range.start)
                    .or_insert_with(|| measure_table_widths(grid, font_scale, metrics))
                    .clone();
                let table_index = match table_indices.get(&grid.range.start) {
                    Some(index) => *index,
                    None => {
                        let index = table_indices.len();
                        table_indices.insert(grid.range.start, index);
                        index
                    }
                };
                Some(TableRowInfo {
                    grid: grid.clone(),
                    row,
                    widths,
                    total_width,
                    table_index,
                })
            });
            let table_after = previous_table.and_then(|(table_row, grid_rows, indent, width)| {
                if table_row + 1 < grid_rows {
                    return None;
                }
                if !(text.trim().is_empty() || empty_quote_content(&text)) {
                    return None;
                }
                Some(TableAfterInfo { indent, width })
            });
            // The parser only produces table syntax once it has a complete
            // header + delimiter pair. A line that merely starts with `|`
            // (for example the first pipe typed into a blank line) must stay
            // ordinary editable prose instead of becoming a read-only table
            // placeholder. The parsed table range also includes its final
            // newline, so the empty line after it remains prose.
            if table_info.is_none() && kind == RowKind::Table {
                kind = if text.trim().is_empty() {
                    RowKind::Blank
                } else {
                    match context.kind {
                        RowKind::BlockQuote | RowKind::List | RowKind::ListItem => context.kind,
                        _ => RowKind::Paragraph,
                    }
                };
            }
            // A line whose whole content is one image still renders as a
            // local image row when CommonMark folds it into a multi-line
            // paragraph (for example a link line directly followed by
            // `![alt](url)` without a blank line). Standalone image paragraphs
            // already parse as `Block::Image`; the recovered line keeps the
            // same image metadata, fixed row height and editable source line.
            let mut inline_image = None;
            if matches!(
                kind,
                RowKind::Paragraph | RowKind::List | RowKind::ListItem | RowKind::BlockQuote
            ) && text.contains("![")
            {
                inline_image =
                    is_single_image_line(&text, start, line_runs.as_deref().unwrap_or(&[]));
                if inline_image.is_some() {
                    kind = RowKind::Image;
                }
            }
            // Attach local-image metadata only to the line that starts the
            // image. A multi-line alt text or a stale `previous` span must not
            // paint the same image on every line.
            while let Some(index) = images.get(image_cursor)
                && block_spans[*index].range.end <= start
            {
                image_cursor += 1;
            }
            let image = if kind == RowKind::Image {
                images
                    .get(image_cursor)
                    .map(|index| &block_spans[*index])
                    .filter(|span| span.range.start >= start && span.range.start <= end)
                    .and_then(|span| span.image.clone())
                    .or(inline_image)
            } else {
                None
            };
            let line_quote = if matches!(
                context.kind,
                RowKind::CodeBlock | RowKind::Table | RowKind::RawHtml | RowKind::Image
            ) && context.quote == 0
            {
                0
            } else {
                quote_depth_of_line(&text)
            };
            let (font_size, mut line_height) = row_metrics(kind);
            let font_size = font_size * font_scale;
            if image.is_some() {
                // The image keeps a fixed visual height independent of the
                // Markdown source line and of the editor font size.
                line_height = IMAGE_ROW_HEIGHT;
            } else {
                line_height *= font_scale;
                // Keep the design pitch as the minimum, but grow the row when
                // the measured face needs a taller box (for example a CJK
                // fallback whose ascent and descent exceed the 1.5 em pitch).
                line_height = line_height.max(metrics.caret_box() * font_size);
            }
            if table_info
                .as_ref()
                .is_some_and(|info| info.kind() == TableRowKind::Delimiter)
            {
                line_height = TABLE_DELIMITER_HEIGHT * font_scale;
            }
            if in_front_matter && start == 0 {
                // The opening fence row is the collapsible panel header: a
                // taller title row above the compact YAML body.
                line_height = METADATA_HEADER_HEIGHT * font_scale;
            }
            // A blank separator line is not rendered with list/quote
            // indentation. This lets Backspace remove an empty list marker and
            // leave a true left-margin blank line instead of an indented ghost.
            let (quote_depth, list_depth) = if kind == RowKind::Blank {
                (0, 0)
            } else if in_front_matter {
                // YAML is shown verbatim: markers such as `- item` or `> x`
                // inside the metadata are ordinary text, so they add neither
                // visual indent nor quote bars.
                (0, 0)
            } else {
                // Only source lines that carry a list marker or that are
                // indented under the item render at a list indent. CommonMark
                // folds a column-zero line after an item into that item as a
                // lazy continuation, but indenting text with neither a marker
                // nor source indentation makes it look like a list item the
                // user never wrote (for example after exiting a list or
                // deleting a `- ` prefix).
                let list_marker = parse_list_prefix(&text).is_some();
                let indented = text.starts_with([' ', '\t'])
                    || line_parts.content_start > line_parts.quote_len;
                let list_continuation = list_marker || indented;
                let list_depth = if !list_continuation {
                    0
                } else if context_list == 0
                    && matches!(
                        kind,
                        RowKind::List | RowKind::ListItem | RowKind::BlockQuote | RowKind::Table
                    )
                    && list_marker
                {
                    1
                } else {
                    context_list
                };
                // CommonMark folds a column-zero line after a quote into the
                // quote as a lazy continuation, but the user never wrote a `>`
                // there. Painting quote bars/tint would make ordinary text look
                // quoted, so the visual depth follows the markers actually
                // present on the source line. This also drops a nested quote to
                // the one depth the line explicitly repeats.
                (line_quote, list_depth)
            };
            let code_indent = if kind == RowKind::CodeBlock {
                CODE_INDENT
            } else {
                0.0
            };
            let footnote_indent = if footnote_body { FOOTNOTE_INDENT } else { 0.0 };
            let content_x = (PADDING_X
                + quote_depth as f32 * QUOTE_INDENT
                + list_depth as f32 * LIST_INDENT
                + code_indent
                + footnote_indent)
                * font_scale;
            let setext_underline =
                matches!(kind, RowKind::Heading(_)) && is_setext_underline(&text);
            // `previous` can still point at a closed table/image/HTML span
            // for the line after it. Only inherit read-only when this line is
            // actually inside that span.
            let readonly = if kind == RowKind::Blank && table_info.is_none() {
                false
            } else {
                (context.readonly && context.range.contains(&start))
                    || kind.is_readonly()
                    || literal_placeholder
            };
            // List/quote container indentation on a continuation line is
            // structural, not paragraph content. The longest matching prefix
            // belongs to the innermost enclosing list item; extra indentation
            // beyond it stays visible as ordinary text.
            let container_prefix_len = if footnote_body
                || context_list == 0
                || matches!(
                    kind,
                    RowKind::Blank
                        | RowKind::Table
                        | RowKind::FrontMatter
                        | RowKind::ReferenceDefinition
                        | RowKind::FootnoteDefinition
                ) {
                0
            } else {
                active
                    .iter()
                    .filter_map(|&index| continuation_prefixes[index].as_ref())
                    .filter_map(|range| {
                        let len = range.end.saturating_sub(range.start);
                        if len == 0 || text.len() < len {
                            return None;
                        }
                        let source_prefix = source.get(range.clone())?;
                        source_prefix
                            .bytes()
                            .zip(text.bytes())
                            .all(|(source_byte, text_byte)| {
                                let expected = if matches!(source_byte, b'>' | b' ' | b'\t') {
                                    source_byte
                                } else {
                                    b' '
                                };
                                text_byte == expected
                            })
                            .then_some(len)
                    })
                    .max()
                    .unwrap_or(0)
            };
            let indented_code = context.indented_code;
            let mut spans = if let Some(prefix) = empty_footnote.as_ref() {
                empty_footnote_spans(&text, prefix)
            } else if let Some(definition) = reference_definition {
                reference_definition_spans(&text, start, definition)
            } else {
                style_line(
                    &text,
                    kind,
                    readonly && kind != RowKind::Table,
                    start,
                    line_runs.as_deref().unwrap_or(&[]),
                    container_prefix_len,
                    indented_code,
                )
            };
            if footnote_body
                && footnote_line.is_none()
                && empty_footnote.is_none()
                && kind == RowKind::Paragraph
                && let Some(prefix) = footnote_expected_prefix.as_deref()
                && !prefix.is_empty()
                && text.starts_with(prefix)
            {
                spans = mark_footnote_continuation_prefix(spans, prefix.len());
            }
            let code_syntax = context
                .code
                .as_ref()
                .filter(|_| kind == RowKind::CodeBlock)
                .map_or(0, |info| {
                    if info.content.start <= start && start < info.content.end {
                        info.language.map_or(0, |language| {
                            encode_code_syntax(language, start == info.content.start)
                        })
                    } else {
                        CODE_SYNTAX_FENCE
                    }
                });
            let raw_columns = columns_of(&text, &metrics);
            let mut row = Row {
                text,
                kind,
                level: match kind {
                    RowKind::Heading(level) => level,
                    _ => 0,
                },
                code_syntax,
                quote_depth,
                list_depth,
                readonly,
                hidden: false,
                footnote: row_footnote.take(),
                footnote_body,
                plain: false,
                font_size,
                font_scale,
                char_width: font_size * metrics.cell,
                metrics,
                line_height,
                height: line_height,
                raw_columns,
                visual_lines: VisualLines::One(VisualLine { start: 0, end: 0 }),
                content_x,
                setext_underline,
                table: table_info.map(Box::new),
                table_after,
                table_add_row: false,
                image,
                spans,
            };
            row.apply_wrap(wrap_width, right_padding, &[]);
            let right = row_right_edge(&row, right_padding);
            content_width = content_width.max(right);
            previous_table = row.table.as_ref().map(|info| {
                (
                    info.row,
                    info.grid.rows.len(),
                    row.content_x,
                    info.total_width,
                )
            });
            rows.push_row(row, right);
        }
        rows.finish_build();

        let mut base = 0usize;
        let mut add_row_targets: Vec<usize> = Vec::new();
        for block in &rows.blocks {
            for (local, row) in block.rows.iter().enumerate() {
                let index = base + local;
                let Some(info) = row.table.as_ref() else {
                    continue;
                };
                if info.row + 1 < info.grid.rows.len() {
                    continue;
                }
                let has_blank_after = rows
                    .get(index + 1)
                    .is_some_and(|next| next.table_after.is_some());
                if has_blank_after {
                    continue;
                }
                // A header-only table's delimiter row is only 1 px tall; put the
                // fallback control on the header row instead.
                let target = if info.kind() == TableRowKind::Delimiter {
                    index.saturating_sub(1)
                } else {
                    index
                };
                if rows.get(target).is_some_and(|row| row.table.is_some()) {
                    add_row_targets.push(target);
                }
            }
            base += block.rows.len();
        }
        for target in add_row_targets {
            rows.row_mut(target).table_add_row = true;
        }
        let mut diagrams = Vec::new();
        for spec in diagram_specs {
            if spec.source.start >= spec.source.end {
                continue;
            }
            let opening_row = rows.row_for_offset(spec.source.start);
            let closing_row = rows.row_for_offset(spec.source.end.saturating_sub(1));
            if rows.view_at(opening_row).source_start() != spec.source.start {
                continue;
            }
            if rows.view_at(closing_row).source_end() != spec.source.end {
                continue;
            }
            diagrams.push(DiagramPlacement {
                rows: opening_row..closing_row.max(opening_row) + 1,
                source: spec.source,
                scene: spec.scene,
                displayed: true,
                opening_row,
            });
        }
        if !diagrams.is_empty() {
            for placement in &mut diagrams {
                apply_diagram_state(&mut rows, placement, true, wrap_width, right_padding);
            }
            for placement in &diagrams {
                rows.touch_rows(placement.rows.clone());
            }
            content_width = content_width_with_diagrams(
                &rows,
                &diagrams,
                font_scale,
                wrap_width,
                right_padding,
            );
        }
        let total_height = rows.total_height();
        Self {
            rows,
            total_height,
            content_width,
            wrap_width,
            right_padding,
            block_left: PADDING_X * font_scale,
            table_count: table_indices.len(),
            source_len: source.len(),
            active: None,
            marker_selection: 0..0,
            read_only: false,
            metadata,
            diagrams,
            has_global_definitions,
        }
    }

    /// Leading front-matter card state, if the document starts with one.
    pub fn metadata(&self) -> Option<MetadataInfo> {
        self.metadata.clone()
    }

    /// Source end of the last front-matter line that stays visible when the
    /// card is collapsed, independent of the current state.
    ///
    /// Callers use this to decide whether a restored caret or selection would
    /// land behind the card, so a long metadata block does not open with an
    /// invisible caret.
    pub fn metadata_collapse_end(&self) -> Option<usize> {
        let metadata = self.metadata.as_ref()?;
        let visible = METADATA_COLLAPSED_LINES.min(metadata.lines);
        self.rows
            .get(visible.saturating_sub(1))
            .map(|row| row.source_end())
    }

    /// Source end of the last currently visible front-matter line.
    ///
    /// Search and toggle code use this to keep new selections out of the rows
    /// that are hidden right now.
    pub fn metadata_visible_end(&self) -> Option<usize> {
        let metadata = self.metadata.as_ref()?;
        let visible = metadata.visible_lines();
        self.rows
            .get(visible.saturating_sub(1))
            .map(|row| row.source_end())
    }

    /// Whether this layout contains any rendered Mermaid blocks.
    pub fn has_diagrams(&self) -> bool {
        !self.diagrams.is_empty()
    }

    /// Diagram scene and card geometry for a displayed diagram row.
    ///
    /// Returns `None` for body rows, for expanded blocks and for documents
    /// without a rendered diagram at `row_index`.
    pub fn diagram_display(&self, row_index: usize) -> Option<DiagramDisplay<'_>> {
        let placement = self
            .diagrams
            .iter()
            .find(|diagram| diagram.opening_row == row_index && diagram.displayed)?;
        let row = self.rows.get(row_index)?;
        let geometry =
            diagram_geometry(&row, &placement.scene, self.wrap_width, self.right_padding);
        Some(DiagramDisplay {
            scene: placement.scene.as_ref(),
            geometry,
        })
    }

    /// Whether `row_index` is a zero-height body row hidden by a displayed
    /// diagram card.
    pub fn diagram_hidden_member(&self, row_index: usize) -> bool {
        self.diagrams.iter().any(|diagram| {
            diagram.displayed && diagram.rows.start < row_index && diagram.rows.end > row_index
        })
    }

    /// Whether applying `caret`/`selection` would expand or collapse a diagram.
    ///
    /// The UI bridge uses this to perform a full row-model reset when the
    /// diagram card height changes instead of an incremental row update.
    pub fn diagram_focus_would_change(
        &self,
        caret: Option<(usize, usize)>,
        selection: &Range<usize>,
    ) -> bool {
        if self.diagrams.is_empty() {
            return false;
        }
        let active = self.active_caret_for(caret);
        let normalized = self.normalized_selection(selection.clone());
        self.desired_diagram_states(active, &normalized)
            .into_iter()
            .zip(&self.diagrams)
            .any(|(want, diagram)| want != diagram.displayed)
    }

    fn active_caret_for(&self, caret: Option<(usize, usize)>) -> Option<ActiveCaret> {
        if self.read_only || self.rows.is_empty() {
            return None;
        }
        caret.map(|(row, local)| {
            let row = row.min(self.rows.len() - 1);
            let local = local.min(self.rows.view_at(row).text.len());
            ActiveCaret { row, local }
        })
    }

    fn normalized_selection(&self, selection: Range<usize>) -> Range<usize> {
        if self.read_only || self.rows.is_empty() {
            return 0..0;
        }
        let first = selection.start.min(self.source_len);
        let last = selection.end.min(self.source_len);
        if first <= last {
            first..last
        } else {
            last..first
        }
    }

    /// Desired `displayed` flag for every diagram under the given focus.
    fn desired_diagram_states(
        &self,
        active: Option<ActiveCaret>,
        selection: &Range<usize>,
    ) -> Vec<bool> {
        let caret_offset = active.and_then(|active| {
            self.rows
                .get(active.row)
                .map(|view| view.source_start() + active.local.min(view.text.len()))
        });
        self.diagrams
            .iter()
            .map(|diagram| {
                let caret_inside = caret_offset.is_some_and(|offset| {
                    offset >= diagram.source.start && offset <= diagram.source.end
                });
                let selection_inside = selection.start < selection.end
                    && selection.start < diagram.source.end
                    && selection.end > diagram.source.start;
                !(caret_inside || selection_inside)
            })
            .collect()
    }

    /// Collapse or expand the leading front-matter card.
    ///
    /// Collapsed trailing rows keep their text, spans, source ranges and
    /// visual lines, so mapping and clipboard stays byte-exact, but their
    /// painted height becomes zero. Returns `false` when the document has no
    /// (or no collapsible) front matter, or the state did not change.
    pub fn set_metadata_collapsed(&mut self, collapsed: bool) -> bool {
        let Some(lines) = self.metadata.as_ref().map(|metadata| metadata.lines) else {
            return false;
        };
        let collapsed = collapsed && lines > METADATA_COLLAPSED_LINES;
        let Some(metadata) = self.metadata.as_mut() else {
            return false;
        };
        if metadata.collapsed == collapsed {
            return false;
        }
        metadata.collapsed = collapsed;
        let visible = metadata.visible_lines();
        let touched = lines.min(self.rows.len());
        for index in 0..touched {
            let row = self.rows.row_mut(index);
            row.hidden = index >= visible;
            row.refresh_height();
        }
        self.rows.touch_rows(0..touched);
        self.total_height = self.rows.total_height();
        // Hidden lines must not widen the horizontal scroll range.
        let mut width = self.block_left * 2.0;
        for row in self.rows.iter() {
            if !row.hidden {
                width = width.max(row_right_edge(&row, self.right_padding));
            }
        }
        self.content_width = width;
        true
    }

    /// Active wrap width, if soft wrapping is enabled.
    pub fn wrap_width(&self) -> Option<f32> {
        self.wrap_width
    }

    /// Source caret currently used for marker-visibility wrapping.
    pub fn active_caret(&self) -> Option<(usize, usize)> {
        self.active.map(|active| (active.row, active.local))
    }

    /// Selection currently revealing Markdown markers in this layout.
    pub fn marker_selection(&self) -> Range<usize> {
        self.marker_selection.clone()
    }

    /// Whether this snapshot suppresses active-row marker reveal.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Mark the snapshot read-only (or restore editable marker reveal).
    ///
    /// Entering read-only mode always clears the active caret and selection
    /// and re-wraps the rows whose markers had been revealed. Callers that
    /// rebuild a layout can set this before installing the row model; callers
    /// that only move the caret apply [`Self::set_read_only`] directly.
    pub fn set_read_only(&mut self, read_only: bool) -> bool {
        if self.read_only == read_only {
            return false;
        }
        if read_only {
            let changed = !self.set_marker_focus(None, 0..0).is_empty();
            self.read_only = true;
            changed
        } else {
            self.read_only = false;
            false
        }
    }

    /// Apply the active caret (or its read-only absence) to marker wrapping.
    ///
    /// Only rows whose revealed marker set changed are re-wrapped. Returns
    /// `true` when any row's marker visibility or geometry changed and the row
    /// model must be refreshed.
    pub fn set_active_caret(&mut self, row: usize, local: usize) -> bool {
        if self.read_only {
            return false;
        }
        let selection = self.marker_selection.clone();
        !self
            .set_marker_focus(Some((row, local)), selection)
            .is_empty()
    }

    /// Apply the selection whose touched elements reveal Markdown markers.
    ///
    /// Only rows whose revealed marker set changed are re-wrapped. Returns
    /// `true` when any row's marker visibility or geometry changed.
    pub fn set_marker_selection(&mut self, selection: Range<usize>) -> bool {
        if self.read_only {
            return false;
        }
        let active = self.active.map(|active| (active.row, active.local));
        !self.set_marker_focus(active, selection).is_empty()
    }

    /// Apply both the active caret and selection marker reveal.
    ///
    /// Returns `(source_row, old_visual_line_count)` for every row whose
    /// revealed marker set changed, sorted by row. Even when the visual line
    /// count stays the same the caller must repaint the returned rows; Slint
    /// uses the same list to emit incremental row insert/remove notifications
    /// without resetting the whole model.
    pub fn set_marker_focus(
        &mut self,
        caret: Option<(usize, usize)>,
        selection: Range<usize>,
    ) -> Vec<(usize, usize)> {
        let new_active = self.active_caret_for(caret);
        let new_selection = self.normalized_selection(selection);
        if self.active == new_active && self.marker_selection == new_selection {
            return Vec::new();
        }
        let old_active = self.active;
        let old_selection = std::mem::replace(&mut self.marker_selection, new_selection.clone());
        self.active = new_active;

        let mut changed: Vec<(usize, usize)> = Vec::new();
        let mut diagram_toggled = false;
        if !self.diagrams.is_empty() {
            let desired = self.desired_diagram_states(new_active, &new_selection);
            for (index, want) in desired.into_iter().enumerate() {
                if self.diagrams[index].displayed == want {
                    continue;
                }
                diagram_toggled = true;
                let placement = self.diagrams[index].clone();
                for row_index in placement.rows.clone() {
                    let old_count = self.rows.view_at(row_index).line_count();
                    changed.push((row_index, old_count));
                }
                apply_diagram_state(
                    &mut self.rows,
                    &placement,
                    want,
                    self.wrap_width,
                    self.right_padding,
                );
                self.diagrams[index].displayed = want;
            }
        }

        if self.wrap_width.is_some() {
            let old_bounds = self.selection_row_bounds(&old_selection);
            let new_bounds = self.selection_row_bounds(&new_selection);
            let mut candidates = Vec::new();
            if let Some(active) = old_active {
                candidates.push(active.row);
            }
            if let Some(active) = new_active {
                candidates.push(active.row);
            }
            if old_selection != new_selection {
                for bounds in [old_bounds, new_bounds].into_iter().flatten() {
                    candidates.push(bounds.0);
                    candidates.push(bounds.1);
                }
                add_selection_row_difference(&mut candidates, old_bounds, new_bounds);
                add_selection_row_difference(&mut candidates, new_bounds, old_bounds);
            }
            candidates.retain(|&row| row < self.rows.len());
            candidates.sort_unstable();
            candidates.dedup();

            for row_index in candidates {
                if self
                    .diagrams
                    .iter()
                    .any(|diagram| diagram.displayed && diagram.rows.contains(&row_index))
                {
                    continue;
                }
                let (old_visible, new_visible, old_line_count) = {
                    let row = self.rows.view_at(row_index);
                    let source_start = row.source_start();
                    let old_visible = marker_ranges_for_row_state(
                        &row,
                        source_start,
                        row_index,
                        old_active,
                        &old_selection,
                        self.read_only,
                    );
                    let new_visible = marker_ranges_for_row_state(
                        &row,
                        source_start,
                        row_index,
                        new_active,
                        &new_selection,
                        self.read_only,
                    );
                    (old_visible, new_visible, row.line_count())
                };
                if old_visible == new_visible {
                    continue;
                }
                self.rows.row_mut(row_index).apply_wrap(
                    self.wrap_width,
                    self.right_padding,
                    &new_visible,
                );
                changed.push((row_index, old_line_count));
            }
        }
        if !changed.is_empty() {
            changed.sort_unstable_by_key(|(row, _)| *row);
            changed.dedup_by_key(|(row, _)| *row);
            let rows: Vec<usize> = changed.iter().map(|(row, _)| *row).collect();
            self.rows.touch_row_indices(&rows);
            self.total_height = self.rows.total_height();
            if diagram_toggled {
                self.content_width = content_width_with_diagrams(
                    &self.rows,
                    &self.diagrams,
                    self.block_left / PADDING_X,
                    self.wrap_width,
                    self.right_padding,
                );
            }
        }
        changed
    }

    fn selection_row_bounds(&self, selection: &Range<usize>) -> Option<(usize, usize)> {
        if self.rows.is_empty() || selection.start >= selection.end {
            return None;
        }
        let start = selection.start.min(self.source_len);
        let end = selection.end.min(self.source_len);
        if start >= end {
            return None;
        }
        let first = self.rows.row_for_offset(start);
        let last = self.rows.row_for_offset(end - 1);
        Some((first, last.max(first)))
    }

    /// Shrink `content_width` after the edited row stopped being a maximum.
    ///
    /// Scans from the end first: documents with many equal-width rows (the
    /// common large-file case) find another row at the old maximum immediately
    /// instead of measuring every row on each shrinking edit.
    fn shrink_content_width(&mut self, _previous_width: f32) {
        self.content_width = self.rows.max_width(self.right_padding * 2.0);
    }

    /// Left edge of the visual writing column (body/heading text edge).
    ///
    /// The UI starts code/quote/read-only block backgrounds here so block left
    /// edges line up with body and heading text.
    pub fn block_left(&self) -> f32 {
        self.block_left
    }

    /// Content width the Slint viewport should expose.
    ///
    /// With word wrap enabled the editor never scrolls horizontally as a whole;
    /// each table keeps its own horizontal offset and scrollbar instead. When
    /// wrap is off the natural content width (including wide tables) is still
    /// exposed so the W1 single-line horizontal scroll works.
    pub fn ui_content_width(&self) -> f32 {
        self.wrap_width.unwrap_or(self.content_width)
    }

    /// Number of GFM tables in this snapshot.
    pub fn table_count(&self) -> usize {
        self.table_count
    }

    /// Visible slice width of one table row when word wrap is enabled.
    ///
    /// The writing column ends at the wrap width; a table wider than the
    /// remaining space is clipped there and scrolled by its own bar. Without
    /// wrapping the full table is exposed to the W1 horizontal scroll, so the
    /// visible width equals the table width.
    pub fn table_visible_width(&self, row: &Row) -> f32 {
        let Some(info) = row.table.as_ref() else {
            return 0.0;
        };
        match self.wrap_width {
            Some(width) => (width - row.content_x)
                .max(1.0)
                .min(info.total_width.max(1.0)),
            None => info.total_width,
        }
    }

    /// Maximum horizontal offset for one table row.
    ///
    /// Zero when wrapping is off (the document scroll owns the axis) or when
    /// the table already fits inside the writing column.
    pub fn table_scroll_limit(&self, row: &Row) -> f32 {
        let Some(info) = row.table.as_ref() else {
            return 0.0;
        };
        (info.total_width - self.table_visible_width(row)).max(0.0)
    }

    /// Recompute soft wrapping for a new viewport width without re-parsing the
    /// Markdown document. Returns `true` when geometry changed.
    pub fn rewrap(&mut self, wrap_width: Option<f32>) -> bool {
        let wrap_width = wrap_width.filter(|width| width.is_finite() && *width > 1.0);
        let changed = match (self.wrap_width, wrap_width) {
            (None, None) => false,
            (Some(a), Some(b)) => (a - b).abs() > 0.5,
            _ => true,
        };
        if !changed {
            return false;
        }
        self.wrap_width = wrap_width;
        let active = self.active;
        let selection = self.marker_selection.clone();
        let read_only = self.read_only;
        let right_padding = self.right_padding;
        let diagrams = &self.diagrams;
        let mut diagram_index = 0usize;
        let mut index = 0usize;
        let mut source_start = 0usize;
        for block in &mut self.rows.blocks {
            for row in &mut block.rows {
                let visible = marker_ranges_for_row_state(
                    row,
                    source_start,
                    index,
                    active,
                    &selection,
                    read_only,
                );
                row.apply_wrap(wrap_width, right_padding, &visible);
                while diagram_index < diagrams.len() && diagrams[diagram_index].rows.end <= index {
                    diagram_index += 1;
                }
                if let Some(diagram) = diagrams.get(diagram_index)
                    && diagram.displayed
                    && diagram.rows.contains(&index)
                {
                    row.visual_lines = VisualLines::One(VisualLine {
                        start: 0,
                        end: row.text.len(),
                    });
                    if index == diagram.opening_row {
                        let geometry =
                            diagram_geometry(row, &diagram.scene, wrap_width, right_padding);
                        row.line_height = geometry.card_height;
                        row.height = geometry.card_height;
                    } else {
                        row.hidden = true;
                        row.height = 0.0;
                    }
                }
                source_start += row.text.len() + 1;
                index += 1;
            }
            block.recompute_totals();
        }
        self.rows.rebuild_trees();
        if !self.diagrams.is_empty() {
            self.content_width = content_width_with_diagrams(
                &self.rows,
                &self.diagrams,
                self.block_left / PADDING_X,
                wrap_width,
                right_padding,
            );
        }
        self.total_height = self.rows.total_height();
        true
    }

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

    fn apply_local_edit_inner(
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
        // Documents with rendered diagrams always rebuild their layout after
        // an edit: the incremental fast paths do not maintain diagram row
        // ranges or card geometry. Documents without diagrams keep them.
        if !self.diagrams.is_empty() {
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

    fn apply_local_fast_edit(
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
    fn apply_local_table_edit(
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
    fn apply_local_newline(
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
    fn apply_block_reparse_edit(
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
        if super::markdown::front_matter_range(&new_window_source).is_some() {
            return None;
        }
        let doc = super::markdown::parse(&new_window_source);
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
                let probe = super::markdown::parse(&format!("{new_window_source}\n\nWysiwygProbe"));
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
    fn window_blank(&self, index: usize) -> bool {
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
    fn incremental_window_rows(&self, range: &Range<usize>) -> Option<(usize, usize)> {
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

    /// Shift every table grid after `from` by `delta` bytes.
    ///
    /// A local edit changes the document length, so absolute cell ranges of
    /// later tables must follow even though their text did not change. Each
    /// table grid is cloned once and shared by its physical rows.
    fn shift_tables_from(&mut self, from: usize, delta: isize) {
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
    fn clipboard_bounds(&self, source: &str, start: usize, end: usize) -> (usize, usize) {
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
        let constructs = super::markdown::inline_construct_ranges(source, &(bounds.0..bounds.1));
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
    fn construct_content_selected(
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

    /// Whether a temporary IME preview may replace `range` in place.
    ///
    /// The preview edit is reversed before the composition commits, so the
    /// selected text must stay inside one visual line. Rich rows additionally
    /// require only plain insert characters; Source rows accept any source
    /// text on that line because their local edit path is already unparsed.
    /// Markers or multi-line selections need a full rebuild when they end;
    /// both keep the overlay fallback instead.
    pub fn supports_preview_replacement(&self, range: &Range<usize>) -> bool {
        if range.is_empty() {
            return true;
        }
        if range.start > range.end || range.end > self.source_len || self.rows.is_empty() {
            return false;
        }
        let row = self.rows.view_at(self.row_for_offset(range.start));
        if range.start < row.source_start() || range.end > row.source_end() || row.table.is_some() {
            return false;
        }
        let local = range.start - row.source_start()..range.end - row.source_start();
        if row.line_for_local(local.start) != row.line_for_local(local.end.saturating_sub(1)) {
            return false;
        }
        row.text
            .get(local)
            .is_some_and(|text| row.plain || text.chars().all(is_plain_insert_char))
    }

    /// Whether an edit range is allowed in WYSIWYG mode.
    pub fn is_editable_range(&self, range: &Range<usize>) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        if range.is_empty() {
            let row = self.rows.view_at(self.row_for_offset(range.start));
            if let Some(info) = row.table.as_ref() {
                let Some(table_row) = info.grid.rows.get(info.row) else {
                    return false;
                };
                if table_row.kind == TableRowKind::Delimiter {
                    return false;
                }
                // The padded range keeps a caret that follows a typed
                // trailing space editable.
                return table_row
                    .cells
                    .iter()
                    .any(|cell| cell.range.start <= range.start && range.start <= cell.range.end);
            }
            return !row.readonly;
        }
        let first = self.row_for_offset(range.start);
        let last = self.row_for_offset(range.end.saturating_sub(1));
        if first == last
            && let Some(info) = self.rows.view_at(first).table.as_ref()
        {
            let Some(table_row) = info.grid.rows.get(info.row) else {
                return false;
            };
            if table_row.kind == TableRowKind::Delimiter {
                return false;
            }
            return table_row
                .cells
                .iter()
                .any(|cell| cell.range.start <= range.start && range.end <= cell.range.end);
        }
        !self
            .rows
            .iter_range(first..last + 1)
            .any(|row| row.readonly)
    }

    /// Whether the row at a source offset is read-only.
    pub fn is_readonly_at(&self, offset: usize) -> bool {
        let Some(row) = self.rows.get(self.row_for_offset(offset)) else {
            return false;
        };
        if let Some(info) = row.table.as_ref() {
            let Some(table_row) = info.grid.rows.get(info.row) else {
                return true;
            };
            if table_row.kind == TableRowKind::Delimiter {
                return true;
            }
            return !table_row
                .cells
                .iter()
                .any(|cell| cell.range.start <= offset && offset <= cell.range.end);
        }
        row.readonly
    }

    /// Classified link target at a source offset, if that offset is inside a
    /// link run. Local targets are resolved by the app layer.
    pub fn link_at(&self, offset: usize) -> Option<&LinkTarget> {
        let row = self.rows.get(self.row_for_offset(offset))?;
        let local = offset.clamp(row.source_start(), row.source_end()) - row.source_start();
        let row = self.rows.raw_row(self.row_for_offset(offset));
        row.spans
            .iter()
            .find(|span| span.range.contains(&local))
            .and_then(|span| span.url.as_deref())
    }

    /// Footnote label when `offset` is inside a `[^label]` reference.
    ///
    /// Footnote references are ordinary runs whose marker bytes stay in the
    /// row text, so pointer navigation can recover the label from the source
    /// without storing it per span. An escaped `\[^label]` is not a reference.
    pub fn footnote_label_at(&self, offset: usize) -> Option<&str> {
        let index = self.row_for_offset(offset);
        let view = self.rows.get(index)?;
        let local = offset
            .saturating_sub(view.source_start())
            .min(view.text.len());
        // Include the caret byte and the next one so a reference starting at
        // the click offset (`[^a]`, caret on `[` or `^`) still resolves.
        let probe_end = (local + 2).min(view.text.len());
        let row = self.rows.raw_row(index);
        let before = row.text.get(..probe_end)?;
        let open = before.rfind("[^")?;
        if open > local || before.get(..open).is_some_and(|text| text.ends_with('\\')) {
            return None;
        }
        let close = open + 2 + row.text.get(open + 2..)?.find(']')?;
        (local <= close)
            .then(|| row.text.get(open + 2..close))
            .flatten()
            .filter(|label| !label.is_empty())
    }

    /// Footnote label when `offset` is inside a rendered `[^label]` citation.
    ///
    /// Unlike [`Self::footnote_label_at`], the definition prefix `[^label]:`
    /// is not a citation. Pointer navigation uses this so clicking the
    /// definition marker cannot be mistaken for a forward reference.
    pub fn footnote_reference_label_at(&self, offset: usize) -> Option<&str> {
        let row = self.rows.get(self.row_for_offset(offset))?;
        let local = offset
            .saturating_sub(row.source_start())
            .min(row.text.len());
        if !row
            .spans
            .iter()
            .any(|span| span.footnote && span.range.contains(&local))
        {
            return None;
        }
        self.footnote_label_at(offset)
    }

    /// Source offset of the first line of `label`'s in-place definition.
    pub fn footnote_definition_offset(&self, label: &str) -> Option<usize> {
        self.rows.iter().find_map(|row| {
            let info = row.footnote.as_ref()?;
            (info.label == label || info.label.eq_ignore_ascii_case(label))
                .then_some(row.source_start() + info.prefix.end)
        })
    }

    /// Source offset of the first `[^label]` citation, if any.
    ///
    /// The definition's own `[^label]:` marker is not a citation. A reference
    /// inside another definition's body is, so scanning resumes after the
    /// protected prefix on definition rows.
    pub fn footnote_reference_offset(&self, label: &str) -> Option<usize> {
        self.rows.iter().find_map(|row| {
            let mut from = row.footnote.as_ref().map_or(0, |info| info.prefix.end);
            while let Some(relative) = row.text.get(from..)?.find("[^") {
                let at = from + relative;
                if let Some(found) = self.footnote_label_at(row.source_start() + at)
                    && found.eq_ignore_ascii_case(label)
                {
                    return Some(row.source_start() + at);
                }
                from = at + 2;
            }
            None
        })
    }

    /// Column in an adjacent visual line that keeps the caret's horizontal
    /// position across a revealed block prefix.
    ///
    /// The revealed block prefix occupies source cells on visual line 0 and
    /// continuation lines start after it, so raw in-line columns differ by the
    /// line-start delta when vertical caret movement crosses line 0. Task rows
    /// are skipped because their checkbox/raw prefix swaps with the caret
    /// position and does not have one stable line start.
    fn column_in_adjacent_line(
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
    fn offset_in_row_at_column(&self, row: usize, line: usize, column: f32) -> usize {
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
    fn keep_out_of_hidden_rows(&self, current: usize, target: usize) -> usize {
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
    fn previous_non_delimiter_row(&self, row: usize) -> Option<usize> {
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
    fn next_non_delimiter_row(&self, row: usize) -> Option<usize> {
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

/// Caret geometry in content coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caret {
    pub row: usize,
    /// Visual line index inside the source row.
    pub line: usize,
    /// Flat visual line index (the Slint `ListView` row).
    pub visual: usize,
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
/// Block prefixes (heading/list/quote/code-fence/rule) are revealed for the
/// whole caret source row: clicking any wrapped line activates the same prefix
/// layout for the entire item, so the item indents as one block. Task-list rows
/// are the exception: their checkbox stays visible and the raw `- [ ] ` is
/// revealed only when the caret reaches the marker. Inline style markers
/// (`**`, inline code, strikethrough) stay local to the caret, so an active
/// paragraph is not switched back to source wholesale. Links are revealed as
/// one unit: the caret anywhere in the link text shows the complete
/// `[text](url)` source (see [`add_link_source_markers`]).
pub fn visible_markers_for_caret(row: &Row, caret_local: usize) -> Vec<Range<usize>> {
    let block_prefix = block_prefix_span_index(row);
    let mut visible = Vec::new();

    // A reference definition collapses to `[label]` while inactive. Once the
    // caret is on the row, show the complete `[label]: destination` source so
    // the hidden part is editable like any other revealed marker.
    if row.kind == RowKind::ReferenceDefinition {
        visible.extend(
            row.spans
                .iter()
                .filter(|span| span.marker)
                .map(|span| span.range.clone()),
        );
    }

    if let Some(index) = block_prefix {
        // The caret row shows its real block prefix. Quote bars and list
        // bullets are hidden by the UI while the literal marker is visible,
        // so the active row reads as source and the other rows keep the
        // decorative rich-text representation.
        //
        // Task-list rows are the exception: the checkbox is the interactive
        // rendering of `- [ ] `, so it stays visible while the caret is in the
        // task text and the raw prefix follows the old near-the-marker rule.
        let span = &row.spans[index];
        let prefix_text = row.text.get(span.range.clone()).unwrap_or_default();
        let task_prefix = prefix_text.contains("[ ]")
            || prefix_text.contains("[x]")
            || prefix_text.contains("[X]");
        if row.kind == RowKind::FootnoteDefinition {
            // The caret row shows the `[^label]:` source so the definition
            // reads as Markdown while it is being edited. Like a heading or
            // list prefix, only the caret row reveals it.
            visible.push(span.range.clone());
        } else if !task_prefix
            || span.range.contains(&caret_local)
            || caret_local == span.range.start
        {
            visible.push(span.range.clone());
        }
    }

    // Container continuation indentation belongs to the active row's source
    // prefix: reveal it whenever the caret is anywhere on the row, like other
    // block prefixes. Inline markers remain caret-local.
    if !matches!(
        row.kind,
        RowKind::Blank | RowKind::FrontMatter | RowKind::Table
    ) {
        for span in &row.spans {
            if !span.marker || span.image.is_some() {
                break;
            }
            let whitespace = row.text.get(span.range.clone()).is_some_and(|text| {
                !text.is_empty()
                    && text
                        .chars()
                        .all(|character| matches!(character, ' ' | '\t'))
            });
            if whitespace {
                visible.push(span.range.clone());
            } else {
                break;
            }
        }
    }

    // Reveal every construct the caret touches. Boundaries are inclusive: at
    // an offset between a marker group and the styled run it belongs to, both
    // spans match. Looking only at the first match made `# *text*`, indented
    // emphasis and task-item content hide the inline markers when the caret
    // sat on the marker boundary (the block prefix won because it comes
    // first). Scanning across a contiguous marker group also keeps consecutive
    // groups (leading indentation plus `*`/`**`) in sync.
    for (index, span) in row.spans.iter().enumerate() {
        if span.image.is_some() {
            if span.range.start <= caret_local && caret_local < span.range.end {
                visible.push(span.range.clone());
            }
            continue;
        }
        if span.range.start > caret_local || caret_local > span.range.end {
            continue;
        }
        if !span.marker {
            // Code-block content is literal: its `code` style is a card, not
            // inline code with surrounding backtick markers.
            if row.kind != RowKind::CodeBlock {
                add_style_marker_pair(row, index, block_prefix, &mut visible);
            }
        } else if Some(index) == block_prefix {
            // The section above already painted the block prefix itself. At
            // its right edge the caret also touches the first inline marker,
            // so reveal the adjacent styled run through that marker group.
            if caret_local == span.range.end
                && let Some(text) = next_non_marker_span(row, index, block_prefix)
            {
                add_style_marker_pair(row, text, block_prefix, &mut visible);
            }
        } else {
            if let Some(text) = next_non_marker_span(row, index, block_prefix) {
                add_style_marker_pair(row, text, block_prefix, &mut visible);
            }
            if let Some(text) = previous_non_marker_span(row, index, block_prefix) {
                add_style_marker_pair(row, text, block_prefix, &mut visible);
            }
            visible.push(span.range.clone());
        }
        add_link_source_markers(row, index, block_prefix, &mut visible);
    }

    visible.sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
    visible.dedup();
    visible
}

/// Marker ranges revealed because a non-empty selection covers part of this
/// row.
///
/// `selection` is a row-local byte range. Like [`visible_markers_for_caret`],
/// the selection reveals complete constructs: selecting styled text shows its
/// surrounding `**`/`~~`/link markers, selecting a link or footnote shows its
/// source, and a selected block row shows its structural prefix. Constructs
/// the selection does not touch stay hidden.
pub fn visible_markers_for_selection(row: &Row, selection: Range<usize>) -> Vec<Range<usize>> {
    let len = row.text.len();
    let start = selection.start.min(len);
    let end = selection.end.min(len);
    if start >= end || !row.spans.iter().any(|span| span.marker) {
        return Vec::new();
    }
    let intersects = |range: &Range<usize>| range.start < end && range.end > start;
    let block_prefix = block_prefix_span_index(row);
    let mut visible = Vec::new();

    if row.kind == RowKind::ReferenceDefinition {
        visible.extend(
            row.spans
                .iter()
                .filter(|span| span.marker)
                .map(|span| span.range.clone()),
        );
    }

    if let Some(index) = block_prefix {
        let span = &row.spans[index];
        let prefix_text = row.text.get(span.range.clone()).unwrap_or_default();
        let task_prefix = prefix_text.contains("[ ]")
            || prefix_text.contains("[x]")
            || prefix_text.contains("[X]");
        if row.kind == RowKind::FootnoteDefinition || !task_prefix || intersects(&span.range) {
            visible.push(span.range.clone());
        }
    }

    if !matches!(
        row.kind,
        RowKind::Blank | RowKind::FrontMatter | RowKind::Table
    ) {
        for span in &row.spans {
            if !span.marker || span.image.is_some() {
                break;
            }
            let whitespace = row.text.get(span.range.clone()).is_some_and(|text| {
                !text.is_empty()
                    && text
                        .chars()
                        .all(|character| matches!(character, ' ' | '\t'))
            });
            if whitespace {
                visible.push(span.range.clone());
            } else {
                break;
            }
        }
    }

    for (index, span) in row.spans.iter().enumerate() {
        if !intersects(&span.range) {
            continue;
        }
        if span.image.is_some() {
            visible.push(span.range.clone());
            continue;
        }
        if !span.marker {
            if row.kind != RowKind::CodeBlock {
                add_style_marker_pair(row, index, block_prefix, &mut visible);
            }
            add_link_source_markers(row, index, block_prefix, &mut visible);
        } else if Some(index) == block_prefix {
            // The structural prefix is handled above; adjacent inline markers
            // belong to their own touched runs.
        } else {
            if let Some(text) = next_non_marker_span(row, index, block_prefix) {
                add_style_marker_pair(row, text, block_prefix, &mut visible);
            }
            if let Some(text) = previous_non_marker_span(row, index, block_prefix) {
                add_style_marker_pair(row, text, block_prefix, &mut visible);
            }
            visible.push(span.range.clone());
            add_link_source_markers(row, index, block_prefix, &mut visible);
        }
    }

    visible.sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
    visible.dedup();
    visible
}

/// First non-marker span after a contiguous marker group.
///
/// Searching only the immediate neighbour missed inline styles separated from
/// the caret by leading indentation or a nested marker group. The structural
/// block prefix is a hard stop: its following marker run belongs to the block
/// layout, not to the borrowed prefix.
fn next_non_marker_span(row: &Row, index: usize, block_prefix: Option<usize>) -> Option<usize> {
    let mut next = index + 1;
    while next < row.spans.len() && row.spans[next].marker {
        if Some(next) == block_prefix {
            return None;
        }
        next += 1;
    }
    (next < row.spans.len() && !row.spans[next].marker).then_some(next)
}

/// Last non-marker span before a contiguous marker group.
fn previous_non_marker_span(row: &Row, index: usize, block_prefix: Option<usize>) -> Option<usize> {
    let mut previous = index;
    while previous > 0 && row.spans[previous - 1].marker {
        if Some(previous - 1) == block_prefix {
            return None;
        }
        previous -= 1;
    }
    (previous > 0 && !row.spans[previous - 1].marker).then(|| previous - 1)
}

/// Span index of the structural block prefix (`# `, `- `, `> `), if any.
///
/// Shared by caret marker reveal and wrapping: neither may pull the prefix
/// into a link source range.
fn block_prefix_span_index(row: &Row) -> Option<usize> {
    if row.kind == RowKind::Paragraph && row.footnote_body {
        return row
            .spans
            .iter()
            .position(|span| span.marker && span.range.start == 0);
    }
    if row.kind == RowKind::FootnoteDefinition {
        // The footnote marker can sit after a quote/list prefix, so it is not
        // always the leading marker span. Return the marker that covers the
        // definition prefix: reveal helpers treat it as a barrier so inline
        // source ranges cannot borrow it.
        let prefix = &row.footnote.as_ref()?.prefix;
        return row.spans.iter().position(|span| {
            span.marker && span.range.start <= prefix.start && span.range.end >= prefix.end
        });
    }
    if matches!(row.kind, RowKind::Heading(_))
        && let Some(index) = row.spans.iter().position(|span| {
            span.marker
                && span.image.is_none()
                && row
                    .text
                    .get(span.range.clone())
                    .is_some_and(|text| text.contains('#'))
        })
    {
        return Some(index);
    }
    if row.kind == RowKind::CodeBlock {
        // Reveal any leading code-block marker for the whole caret row:
        // fence delimiters, container indentation and the four-space syntax
        // indent of an indented code block. The active code line therefore
        // reads as source and shifts right as one block while other code rows
        // stay aligned.
        return row
            .spans
            .iter()
            .position(|span| span.marker && span.image.is_none() && span.range.start == 0);
    }
    if matches!(
        row.kind,
        RowKind::Heading(_)
            | RowKind::List
            | RowKind::ListItem
            | RowKind::BlockQuote
            | RowKind::Rule
    ) {
        return row.spans.iter().position(|span| {
            span.marker
                && span.image.is_none()
                && span.range.start == 0
                && row
                    .text
                    .get(span.range.clone())
                    .is_some_and(|text| !text.trim().is_empty())
        });
    }
    None
}

/// Whether the literal `>` prefix of a quote row is currently painted.
///
/// The UI uses this to hide the decorative quote bars on that row, so one
/// quote level never shows both a bar and its source marker.
pub fn quote_prefix_visible(row: &Row, visible_markers: &[Range<usize>]) -> bool {
    if row.quote_depth == 0 {
        return false;
    }
    row.spans.iter().any(|span| {
        span.marker
            && row
                .text
                .get(span.range.clone())
                .is_some_and(|text| text.contains('>'))
            && visible_markers
                .iter()
                .any(|range| range.start <= span.range.start && range.end >= span.range.end)
    })
}

/// Reveal the complete `[text](url)` source when the caret touches a link.
///
/// [`add_style_marker_pair`] only reveals the marker groups adjacent to one
/// styled run. A link can contain several runs (for example
/// `[**bold** text](url)`), so clicking the bold part used to reveal
/// `[**bold**` while ` text](url)` stayed hidden. A link edits as one unit, so
/// the caret anywhere inside it (its text, interior style markers, or the
/// `](url)` tail) reveals every marker span of the whole link source.
///
/// The structural block prefix is never pulled in: `- [link](url)` still keeps
/// its list marker/bullet handling.
fn add_link_source_markers(
    row: &Row,
    caret_index: usize,
    block_prefix: Option<usize>,
    visible: &mut Vec<Range<usize>>,
) {
    let Some(span) = row.spans.get(caret_index) else {
        return;
    };
    let link_index = if !span.marker {
        if span.link {
            caret_index
        } else {
            return;
        }
    } else {
        // A marker group belongs to a link when it sits directly before or
        // after link text. The block prefix itself never does.
        if Some(caret_index) == block_prefix {
            return;
        }
        let mut group_start = caret_index;
        while group_start > 0 && row.spans[group_start - 1].marker {
            if Some(group_start - 1) == block_prefix {
                break;
            }
            group_start -= 1;
        }
        let mut group_end = caret_index;
        while group_end + 1 < row.spans.len() && row.spans[group_end + 1].marker {
            group_end += 1;
        }
        if group_end + 1 < row.spans.len()
            && !row.spans[group_end + 1].marker
            && row.spans[group_end + 1].link
        {
            group_end + 1
        } else if group_start > 0
            && !row.spans[group_start - 1].marker
            && row.spans[group_start - 1].link
        {
            group_start - 1
        } else {
            return;
        }
    };
    let Some(range) = link_source_spans(row, link_index, block_prefix) else {
        return;
    };
    for index in range {
        if row.spans[index].marker {
            visible.push(row.spans[index].range.clone());
        }
    }
}

/// Span index range covering the full link source around one link run.
///
/// `index` must point at a non-marker link run. The range starts at the
/// contiguous marker group before the first run of the link (the opening `[`,
/// possibly merged with an outer emphasis marker) and ends after the
/// contiguous marker group following the last run (the closing `](url)`,
/// possibly merged with a trailing emphasis marker). Interior marker groups
/// stay inside the range, so revealing every marker span in it shows the
/// complete Markdown link.
fn link_source_spans(row: &Row, index: usize, block_prefix: Option<usize>) -> Option<Range<usize>> {
    let span = row.spans.get(index)?;
    if span.marker || !span.link {
        return None;
    }
    // Only extend across runs that belong to the same destination; two adjacent
    // links can share a merged `](x)[` marker span, but their sources stay
    // independent.
    let url = span.url.clone();

    let mut first = index;
    loop {
        if first == 0 || Some(first - 1) == block_prefix {
            break;
        }
        let previous = &row.spans[first - 1];
        if !previous.marker && previous.link && previous.url == url {
            first -= 1;
            continue;
        }
        if !previous.marker {
            break;
        }
        let mut group_start = first - 1;
        while group_start > 0 && row.spans[group_start - 1].marker {
            if Some(group_start - 1) == block_prefix {
                break;
            }
            group_start -= 1;
        }
        if group_start > 0
            && Some(group_start - 1) != block_prefix
            && !row.spans[group_start - 1].marker
            && row.spans[group_start - 1].link
            && row.spans[group_start - 1].url == url
        {
            first = group_start;
            continue;
        }
        break;
    }

    let mut last = index;
    loop {
        if last + 1 >= row.spans.len() {
            break;
        }
        let next = &row.spans[last + 1];
        if !next.marker && next.link && next.url == url {
            last += 1;
            continue;
        }
        if !next.marker {
            break;
        }
        let mut group_end = last + 1;
        while group_end + 1 < row.spans.len() && row.spans[group_end + 1].marker {
            group_end += 1;
        }
        if group_end + 1 < row.spans.len()
            && !row.spans[group_end + 1].marker
            && row.spans[group_end + 1].link
            && row.spans[group_end + 1].url == url
        {
            last = group_end;
            continue;
        }
        break;
    }

    // Include the opening/closing marker groups so the whole `[]()` source is
    // revealed; stop at the structural block prefix (`- `, `> `, `# `).
    let mut start = first;
    while start > 0 && row.spans[start - 1].marker {
        if Some(start - 1) == block_prefix {
            break;
        }
        start -= 1;
    }
    let mut end = last;
    while end + 1 < row.spans.len() && row.spans[end + 1].marker {
        end += 1;
    }
    Some(start..end + 1)
}

/// Reveal the complete marker groups before/after a styled text run.
///
/// `~~删除线~~` therefore shows both `~~` whether the caret is on the opening
/// marker, inside the CJK text, or on the closing marker. The block prefix is
/// never pulled in: `- [ ] *text*` keeps its checkbox instead of exposing the
/// raw task prefix when the caret enters the italic run.
fn add_style_marker_pair(
    row: &Row,
    text_index: usize,
    block_prefix: Option<usize>,
    visible: &mut Vec<Range<usize>>,
) {
    let Some(text) = row.spans.get(text_index) else {
        return;
    };
    if text.marker || !(text.bold || text.italic || text.strikethrough || text.code || text.link) {
        return;
    }

    let mut before = text_index;
    while before > 0 && row.spans[before - 1].marker {
        if Some(before - 1) == block_prefix || row.spans[before - 1].image.is_some() {
            break;
        }
        before -= 1;
        visible.push(row.spans[before].range.clone());
        if before > 0
            && row.spans[before - 1].marker
            && row.spans[before - 1].image.is_none()
            && row.spans[before - 1].range.end == row.spans[before].range.start
        {
            continue;
        }
        break;
    }

    let mut after = text_index + 1;
    while after < row.spans.len() && row.spans[after].marker {
        if row.spans[after].image.is_some() {
            break;
        }
        visible.push(row.spans[after].range.clone());
        if after + 1 < row.spans.len()
            && row.spans[after + 1].marker
            && row.spans[after + 1].image.is_none()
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

/// One ordered-list number replacement produced after a structural edit.
///
/// The range covers only the digits of the marker; the delimiter, indentation,
/// quote prefix and item content stay untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListNumberEdit {
    pub range: Range<usize>,
    pub replacement: String,
}

/// Toggle one inline style around the selection (or the current word/run).
///
/// The returned edit is byte-exact: only Markdown markers are added/removed,
/// all other source text is kept unchanged. Formatting is intentionally
/// conservative for nested markers: removing bold from `***text***` leaves the
/// italic run as `*text*`, removing italic leaves `**text**`.
///
/// A selection spanning multiple lines is formatted per non-empty line while
/// preserving the newlines and each line's leading/trailing whitespace. The
/// whole operation remains one edit, so the controller records one undo step.
pub fn toggle_inline_style(
    source: &str,
    selection: Range<usize>,
    style: InlineStyle,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let doc = super::markdown::parse(source);
    let runs = styled_runs(&doc);
    if source.get(start..end)?.contains('\n') {
        toggle_inline_multiline(source, start, end, &runs, style)
    } else {
        let line_start = line_start(source, start);
        let line_end = line_end(source, start);
        let prefix_end = line_start + block_prefix_end(&source[line_start..line_end]);
        if start == end {
            if start < prefix_end {
                return None;
            }
        } else {
            // A non-empty selection is formatted exactly where it starts. A
            // selection that begins at/inside `# `, `- `, `> ` or a task
            // prefix therefore includes that marker; content-only selections
            // keep the structural prefix outside the inline markers.
            return toggle_inline_range(source, start, end, &runs, style);
        }
        toggle_inline_range(source, start, end, &runs, style)
    }
}

fn toggle_inline_multiline(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
    style: InlineStyle,
) -> Option<FormatEdit> {
    let mut edits = Vec::new();
    let mut line_start = start;
    while line_start < end {
        let line_end = source[line_start..end]
            .find('\n')
            .map_or(end, |index| line_start + index);
        let content_start = line_start + block_prefix_end(&source[line_start..line_end]);
        let selected_start = start.max(line_start);
        let edit_start = if selected_start < content_start {
            selected_start
        } else {
            content_start
        };
        if edit_start < line_end
            && let Some(edit) = toggle_inline_range(source, edit_start, line_end, runs, style)
        {
            edits.push(edit);
        }
        line_start = line_end.saturating_add(1);
    }
    edits.sort_by_key(|edit| edit.range.start);

    // An already-styled run can span lines; keep the first edit for that run
    // and skip the overlapping per-line fragment.
    let mut merged: Vec<FormatEdit> = Vec::new();
    for edit in edits {
        if merged
            .last()
            .is_some_and(|last| edit.range.start < last.range.end)
        {
            continue;
        }
        merged.push(edit);
    }
    if merged.is_empty() {
        return None;
    }

    let range_start = merged
        .first()
        .map_or(start, |edit| edit.range.start.min(start));
    let range_end = merged.last().map_or(end, |edit| edit.range.end.max(end));
    let mut replacement = String::new();
    let mut cursor = range_start;
    for edit in &merged {
        if edit.range.start < cursor || edit.range.end > range_end {
            continue;
        }
        replacement.push_str(source.get(cursor..edit.range.start)?);
        replacement.push_str(&edit.replacement);
        cursor = edit.range.end;
    }
    replacement.push_str(source.get(cursor..range_end)?);
    if replacement == source.get(range_start..range_end)? {
        return None;
    }
    Some(FormatEdit {
        range: range_start..range_end,
        cursor_after: range_start + replacement.len(),
        anchor_after: range_start,
        replacement,
    })
}

fn emphasis_marker_bytes_before(source: &str, offset: usize) -> usize {
    let bytes = source.as_bytes();
    let mut start = offset.min(bytes.len());
    while start > 0 && matches!(bytes[start - 1], b'*' | b'_' | b'~') {
        start -= 1;
    }
    offset - start
}

fn emphasis_marker_bytes_after(source: &str, offset: usize) -> usize {
    let bytes = source.as_bytes();
    let mut end = offset.min(bytes.len());
    while end < bytes.len() && matches!(bytes[end], b'*' | b'_' | b'~') {
        end += 1;
    }
    end - offset
}

/// Source range of one emphasis run including its marker groups, or `None`
/// when the run is not emphasis-bearing.
fn emphasis_full_range(source: &str, run: &StyledRun) -> Option<(usize, usize)> {
    if run.code || !(run.bold || run.italic || run.strikethrough) {
        return None;
    }
    let before = emphasis_marker_bytes_before(source, run.range.start);
    let after = emphasis_marker_bytes_after(source, run.range.end);
    Some((run.range.start - before, run.range.end + after))
}

/// Expand a selection boundary that cuts an emphasis marker group, or that
/// keeps only one side of an existing marker pair inside the selection.
///
/// A selection strictly inside a styled run keeps its exact range so nested
/// formatting still works (for example striking only one word of a bold
/// sentence). Selecting text plus a closing `**` but not its opener expands to
/// the complete run so the new marker pair cannot split the existing one.
fn expand_emphasis_selection(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
) -> (usize, usize) {
    let mut start = start;
    let mut end = end;
    let mut changed = true;
    while changed {
        changed = false;
        for run in runs {
            let Some((full_start, full_end)) = emphasis_full_range(source, run) else {
                continue;
            };
            if full_start >= end || full_end <= start {
                continue;
            }
            let start_in_marker = start > full_start && start < run.range.start;
            let end_in_marker = end > run.range.end && end < full_end;
            let before_selected = start <= full_start && end >= run.range.start;
            let after_selected = start <= run.range.end && end >= full_end;
            if !start_in_marker && !end_in_marker && before_selected == after_selected {
                continue;
            }
            if full_start < start {
                start = full_start;
                changed = true;
            }
            if full_end > end {
                end = full_end;
                changed = true;
            }
        }
    }
    (start, end)
}

/// Remove existing markers of `style` from a range before wrapping it again.
///
/// `~~a~~ ~~b~~` formatted with strikethrough becomes `~~a b~~` instead of
/// `~~~~a~~ ~~b~~~~`; formatting a mixed selection similarly keeps one outer
/// marker pair while preserving other inline styles.
fn strip_style_markers(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
    style: InlineStyle,
) -> String {
    if style == InlineStyle::Code {
        return source.get(start..end).unwrap_or_default().to_owned();
    }
    let remove = style.marker().len();
    let marker = style.marker_char();
    let mut ranges = Vec::new();
    for run in runs {
        if run.code || !style.matches(run) || run.range.end <= start || run.range.start >= end {
            continue;
        }
        let before = run.range.start.saturating_sub(remove);
        if before >= start
            && source
                .get(before..run.range.start)
                .is_some_and(|text| text.chars().all(|character| character == marker))
        {
            ranges.push(before..run.range.start);
        }
        let after = (run.range.end + remove).min(end);
        if after <= end
            && source
                .get(run.range.end..after)
                .is_some_and(|text| text.chars().all(|character| character == marker))
        {
            ranges.push(run.range.end..after);
        }
    }
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
            continue;
        }
        merged.push(range);
    }
    let mut output = String::new();
    let mut cursor = start;
    for range in merged {
        if range.start < cursor || range.end > end {
            continue;
        }
        output.push_str(source.get(cursor..range.start).unwrap_or_default());
        cursor = range.end;
    }
    output.push_str(source.get(cursor..end).unwrap_or_default());
    output
}

fn toggle_inline_range(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
    style: InlineStyle,
) -> Option<FormatEdit> {
    let (start, end) = if start != end && style != InlineStyle::Code {
        expand_emphasis_selection(source, start, end, runs)
    } else {
        (start, end)
    };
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
                let mut inner = source.get(run_start + remove..run_end - remove)?;
                if inner.len() >= 2 && inner.starts_with(' ') && inner.ends_with(' ') {
                    inner = &inner[1..inner.len() - 1];
                }
                return Some(FormatEdit {
                    range: run_start..run_end,
                    replacement: inner.to_owned(),
                    cursor_after: run_start + inner.len(),
                    anchor_after: run_start,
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

    let selected = strip_style_markers(source, start, end, runs, style);
    let leading = selected.len() - selected.trim_start().len();
    let trailing = selected.len() - selected.trim_end().len();
    let inner_start = leading;
    let inner_end = selected.len().saturating_sub(trailing);
    if inner_start >= inner_end {
        return None;
    }
    let inner = selected.get(inner_start..inner_end)?;
    let (wrapped, content_offset) = if style == InlineStyle::Code {
        wrap_code_span(inner)
    } else {
        let marker = style.marker();
        (format!("{marker}{inner}{marker}"), marker.len())
    };
    let replacement = format!(
        "{}{wrapped}{}",
        selected.get(..inner_start)?,
        selected.get(inner_end..)?
    );
    Some(FormatEdit {
        range: start..end,
        replacement,
        cursor_after: start + inner_start + content_offset + inner.len(),
        anchor_after: start + inner_start + content_offset,
    })
}

/// Wrap inline code with enough backticks to survive the content.
///
/// Returns the wrapped text and the byte offset from the wrapper start to the
/// first content byte (used for the post-command selection).
fn wrap_code_span(inner: &str) -> (String, usize) {
    let longest_run = inner
        .chars()
        .fold((0usize, 0usize), |(longest, current), character| {
            if character == '`' {
                let current = current + 1;
                (longest.max(current), current)
            } else {
                (longest, 0)
            }
        })
        .0;
    let marker = "`".repeat((longest_run + 1).max(1));
    let pad = inner.starts_with('`') || inner.ends_with('`');
    if pad {
        (
            format!("{marker} {inner} {marker}"),
            marker.len().saturating_add(1),
        )
    } else {
        (format!("{marker}{inner}{marker}"), marker.len())
    }
}

/// Block-level Markdown formatting commands (M7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockStyle {
    UnorderedList,
    OrderedList,
    TaskList,
    Quote,
    CodeFence,
    Heading(u8),
}

/// Toggle one block style over the complete lines covered by the selection.
///
/// An empty selection applies to the caret's line. The returned edit replaces
/// the complete affected lines and selects them after the command, so the same
/// command can be applied again to toggle it back.
pub fn toggle_block_style(
    source: &str,
    selection: Range<usize>,
    style: BlockStyle,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let (first, last) = selected_line_range(source, start, end);
    if style == BlockStyle::CodeFence {
        return toggle_code_fence(source, first, last);
    }

    let range = first..last;
    let text = source.get(range.clone())?;
    let lines: Vec<&str> = text.split('\n').collect();
    let non_empty = lines
        .iter()
        .filter(|line| !line_layout(line).content.trim().is_empty())
        .count();
    if non_empty == 0 {
        if lines.len() != 1 {
            return None;
        }
        let marker = match style {
            BlockStyle::Quote => "> ".to_owned(),
            BlockStyle::Heading(level) => {
                format!("{} ", "#".repeat(level.clamp(1, 6) as usize))
            }
            BlockStyle::UnorderedList => "- ".to_owned(),
            BlockStyle::OrderedList => "1. ".to_owned(),
            BlockStyle::TaskList => "- [ ] ".to_owned(),
            BlockStyle::CodeFence => unreachable!("handled above"),
        };
        return finish_line_edit(source, range, &lines, vec![marker]);
    }

    let replacement = match style {
        BlockStyle::Quote => toggle_quote_lines(&lines),
        BlockStyle::Heading(level) => toggle_heading_lines(&lines, level),
        BlockStyle::UnorderedList | BlockStyle::OrderedList | BlockStyle::TaskList => {
            toggle_list_lines(&lines, style)
        }
        BlockStyle::CodeFence => unreachable!("handled above"),
    };
    finish_line_edit(source, range, &lines, replacement)
}

/// Indent or outdent the complete lines covered by the selection.
///
/// With no selection, Tab inserts one indent unit (`indent_width` spaces) at
/// the caret and Shift+Tab removes the current line's indentation. Selection
/// edits remain one controller transaction. `indent_width` is the configured
/// 2- or 4-space unit; structural Markdown prefixes keep their own syntax
/// width and are not rewritten here.
pub fn indent_selection(
    source: &str,
    selection: Range<usize>,
    outdent: bool,
    indent_width: u8,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let indent_width = usize::from(indent_width.clamp(2, 4));
    let unit = " ".repeat(indent_width);
    if selection.is_empty() && !outdent {
        return Some(FormatEdit {
            range: start..start,
            replacement: unit,
            cursor_after: start + indent_width,
            anchor_after: start + indent_width,
        });
    }

    let (first, last) = selected_line_range(source, start, end);
    let range = first..last;
    let text = source.get(range.clone())?;
    let lines: Vec<&str> = text.split('\n').collect();
    let replacement = lines
        .iter()
        .map(|line| {
            let layout = line_layout(line);
            if outdent {
                let indent = &line[layout.quote_len..layout.content_start];
                let remove = if indent.starts_with('\t') {
                    1
                } else {
                    indent
                        .chars()
                        .take_while(|character| *character == ' ')
                        .count()
                        .min(indent_width)
                };
                if remove == 0 {
                    (*line).to_owned()
                } else {
                    format!(
                        "{}{}",
                        &line[..layout.quote_len],
                        &line[layout.quote_len + remove..]
                    )
                }
            } else if layout.content.is_empty() {
                (*line).to_owned()
            } else {
                format!(
                    "{}{}{}",
                    &line[..layout.content_start],
                    unit,
                    layout.content
                )
            }
        })
        .collect::<Vec<_>>();
    finish_line_edit(source, range, &lines, replacement)
}

/// End offset of a line's structural prefix (quote, indent, list/task, heading).
///
/// Inline formatting starts after this prefix so selecting a whole visible
/// heading/line cannot turn `## title` into `**## title**`. `style_line` also
/// splits its marker spans here, so an opening emphasis marker that directly
/// follows `- ` stays an inline marker instead of being revealed together with
/// the always-visible list prefix.
fn block_prefix_end(line: &str) -> usize {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut position = indent;
    let mut first_prefix = true;
    loop {
        let rest = line.get(position..).unwrap_or_default();
        if rest.starts_with('>') {
            // CommonMark allows up to three leading spaces before a quote.
            if first_prefix && indent > 3 {
                break;
            }
            first_prefix = false;
            position += 1;
            if line
                .get(position..)
                .is_some_and(|after| after.starts_with(' '))
            {
                position += 1;
            }
            position += leading_whitespace_len(line.get(position..).unwrap_or_default());
            continue;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            first_prefix = false;
            position += rest.len() - after.len();
            position += leading_whitespace_len(line.get(position..).unwrap_or_default());
            // A task marker completes the structural prefix; later list-like
            // text on the same line is paragraph content.
            if let Some(task_len) = task_prefix_len(line.get(position..).unwrap_or_default()) {
                position += task_len;
                break;
            }
            continue;
        }
        break;
    }
    if let Some((_, prefix_len)) = parse_heading_prefix(line.get(position..).unwrap_or_default()) {
        position += prefix_len;
    }
    position
}

/// End offset of the structural block prefix without content indentation.
///
/// Unlike [`block_prefix_end`], whitespace after the last quote/list/task/
/// heading marker is left out so leading indentation can stay visible as
/// ordinary content in Wysiwyg. Leading indentation before a real marker stays
/// part of the prefix (CommonMark allows up to three spaces before `>`, `-`/
/// `1.` and `#`), and whitespace between nested prefixes stays structural.
fn structural_prefix_end(line: &str, kind: RowKind, container_prefix_len: usize) -> usize {
    let container = container_prefix_len.min(line.len());
    let Some(line) = line.get(container..) else {
        return container;
    };
    if kind == RowKind::Paragraph {
        if container == 0 {
            // Top-level paragraph rows carry no block marker; leading spaces
            // stay visible as ordinary indentation content.
            return 0;
        }
        // A paragraph continuation inside a list ignores its leading
        // whitespace in CommonMark. Keep that whitespace with the hidden
        // container prefix so the text aligns with the item; the caret row
        // still reveals the full source indentation.
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        return container + indent;
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    if indent > 3 {
        return container;
    }
    let mut position = indent;
    let mut prefix_end = 0usize;
    loop {
        let rest = line.get(position..).unwrap_or_default();
        if rest.starts_with('>') {
            let mut token_end = position + 1;
            if line
                .get(token_end..)
                .is_some_and(|after| after.starts_with(' '))
            {
                token_end += 1;
            }
            let whitespace = line.get(token_end..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            let next = token_end + whitespace;
            if starts_block_prefix_at(line, next) {
                position = next;
                prefix_end = token_end;
                continue;
            }
            prefix_end = token_end;
            position = next;
            break;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            let marker_end = position + rest.len() - after.len();
            let whitespace = line.get(marker_end..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            let next = marker_end + whitespace;
            if let Some(task_len) = task_prefix_len(line.get(next..).unwrap_or_default()) {
                prefix_end = next + task_len;
                position = prefix_end;
                break;
            }
            if starts_block_prefix_at(line, next) {
                position = next;
                prefix_end = marker_end;
                continue;
            }
            prefix_end = marker_end;
            position = next;
            break;
        }
        break;
    }
    if let Some((_, heading_len)) = parse_heading_prefix(line.get(position..).unwrap_or_default()) {
        prefix_end = position + heading_len;
    }
    container + prefix_end
}

/// Whether another structural block prefix starts at `position`.
fn starts_block_prefix_at(line: &str, position: usize) -> bool {
    let Some(rest) = line.get(position..) else {
        return false;
    };
    rest.starts_with('>')
        || strip_list_prefix(rest).is_some()
        || parse_heading_prefix(rest).is_some()
}

/// Whether an inline image run sits inside a link label in the source.
///
/// `pulldown-cmark` folds a link that contains only an image into an image
/// block and loses the surrounding link text, so the parser metadata alone
/// cannot tell `[![alt](img)](url)` from a plain image. Keep nested images as
/// ordinary source text in this stage instead of rendering a clickable badge.
fn image_nested_in_link(text: &str, line_start: usize, run: &LayoutInline) -> bool {
    let Some(start) = run.range.start.checked_sub(line_start) else {
        return true;
    };
    let Some(end) = run.range.end.checked_sub(line_start) else {
        return true;
    };
    let Some(before) = text
        .get(..start)
        .and_then(|prefix| prefix.chars().next_back())
    else {
        return false;
    };
    if before == '[' {
        return true;
    }
    let after = text.get(end..).unwrap_or_default();
    after.starts_with("](")
}

/// Whether one source line contains only one image run and whitespace.
///
/// CommonMark keeps adjacent lines in one paragraph, so a link line followed
/// directly by `![alt](url)` produces an inline image run instead of a
/// `Block::Image`. The Wysiwyg renderer still shows such a line as the same
/// local image row as a standalone image paragraph; this check keeps that
/// recovery limited to lines whose complete content is the image (a line like
/// `see ![alt](url)` keeps its inline raw-Markdown rendering).
fn is_single_image_line(text: &str, start: usize, runs: &[LayoutInline]) -> Option<Arc<ImageInfo>> {
    let content_start = start + block_prefix_end(text);
    let content_end = start + text.trim_end().len();
    if content_start >= content_end {
        return None;
    }
    // Fast reject for ordinary prose: `runs` is sorted by source start, so a
    // line whose content does not begin with an image run cannot qualify.
    // Scanning every run here made layout quadratic in document size; only a
    // line that starts with a full-line image run needs the overlap check
    // below.
    let first = runs.partition_point(|run| run.range.start < content_start);
    let candidate = runs.get(first)?;
    if candidate.image.is_none()
        || candidate.range.start != content_start
        || candidate.range.end != content_end
    {
        return None;
    }
    // Rare path: a line that is exactly one image. Keep the original
    // single-overlap requirement so nested runs (for example a link-wrapped
    // image) stay ordinary inline prose.
    let mut overlapping = runs
        .iter()
        .filter(|run| run.range.start < content_end && run.range.end > content_start);
    let image = overlapping.next()?;
    if image.image.is_some()
        && image.range.start == content_start
        && image.range.end == content_end
        && overlapping.next().is_none()
    {
        image.image.clone()
    } else {
        None
    }
}

fn leading_whitespace_len(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

/// Length of a GFM task marker (`[ ]`, `[x]`, `[X]`) plus one trailing space.
fn task_prefix_len(rest: &str) -> Option<usize> {
    let mut chars = rest.chars();
    if chars.next()? != '[' || !matches!(chars.next()?, ' ' | 'x' | 'X') || chars.next()? != ']' {
        return None;
    }
    let mut len = 3;
    if rest
        .get(len..)
        .is_some_and(|after| after.starts_with([' ', '\t']))
    {
        len += 1;
    }
    Some(len)
}

fn finish_line_edit(
    source: &str,
    range: Range<usize>,
    original_lines: &[&str],
    replacement_lines: Vec<String>,
) -> Option<FormatEdit> {
    let replacement = replacement_lines.join("\n");
    let original = original_lines.join("\n");
    if replacement == original || replacement == source.get(range.clone())? {
        return None;
    }
    Some(FormatEdit {
        cursor_after: range.start + replacement.len(),
        anchor_after: range.start,
        range,
        replacement,
    })
}

/// Complete lines touched by a selection. An end offset at a line start does
/// not include the following line.
fn selected_line_range(source: &str, start: usize, end: usize) -> (usize, usize) {
    let first = line_start(source, start);
    let last_offset = if end > start {
        previous_char_boundary(source, end)
    } else {
        start
    };
    (first, line_end(source, last_offset))
}

/// Start offset of the character immediately before `offset`.
///
/// Block commands use this instead of `end - 1`; the latter can split a
/// multi-byte CJK character and panic in a UTF-8 slice.
fn previous_char_boundary(source: &str, offset: usize) -> usize {
    let offset = clamp_to_char_boundary(source, offset);
    source
        .get(..offset)
        .and_then(|prefix| prefix.char_indices().next_back())
        .map_or(0, |(index, _)| index)
}

fn line_start(source: &str, offset: usize) -> usize {
    let offset = clamp_to_char_boundary(source, offset);
    source[..offset].rfind('\n').map_or(0, |index| index + 1)
}

fn line_end(source: &str, offset: usize) -> usize {
    let offset = clamp_to_char_boundary(source, offset);
    source[offset..]
        .find('\n')
        .map_or(source.len(), |index| offset + index)
}

/// Indentation columns of leading spaces/tabs (tabs advance to the next
/// four-column stop), used by Markdown container rules.
fn indentation_columns(text: &str) -> usize {
    let mut columns = 0usize;
    for character in text.chars() {
        match character {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => break,
        }
    }
    columns
}

struct LineLayout<'a> {
    quote_len: usize,
    content_start: usize,
    content: &'a str,
}

/// Split one source line into the leading quote prefix, indentation and block
/// content.
///
/// CommonMark allows up to three leading spaces before a block quote marker;
/// those spaces are part of `quote_len`, so continuation and toggle commands
/// keep the same indentation.
fn line_layout(line: &str) -> LineLayout<'_> {
    let quote_len = leading_quote_prefix_end(line).unwrap_or(0);
    let rest = line.get(quote_len..).unwrap_or_default();
    let indent_len = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let content_start = quote_len + indent_len;
    LineLayout {
        quote_len,
        content_start,
        content: line.get(content_start..).unwrap_or_default(),
    }
}

/// End offset of a leading quote chain after up to three indentation bytes.
fn leading_quote_prefix_end(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    if indent > 3 {
        return None;
    }
    let mut position = indent;
    let mut saw_quote = false;
    while line
        .get(position..)
        .is_some_and(|rest| rest.starts_with('>'))
    {
        saw_quote = true;
        position += 1;
        if line
            .get(position..)
            .is_some_and(|rest| rest.starts_with(' '))
        {
            position += 1;
        }
    }
    saw_quote.then_some(position)
}

/// Block prefixes at the start of one line, including quotes nested in lists.
#[derive(Debug, Clone, Copy, Default)]
struct BlockPrefixScan {
    quote_depth: usize,
    last_quote_end: usize,
    /// First quote marker after the most recent list marker, if any.
    first_quote_after_list: Option<usize>,
    /// End of the last container marker and its mandatory separator.
    prefix_end: usize,
    /// First content byte after container markers and whitespace.
    content_start: usize,
}

/// Scan quote/list prefixes in source order without allocating.
///
/// This mirrors `content_block_prefix` but keeps offsets/depth so quote
/// continuation, empty-quote exit and quote-in-list rendering agree with the
/// parser's nesting.
fn scan_block_prefix(line: &str) -> BlockPrefixScan {
    let mut scan = BlockPrefixScan::default();
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut position = indent;
    let mut first_prefix = true;
    let mut after_list = false;
    loop {
        let rest = line.get(position..).unwrap_or_default();
        if rest.starts_with('>') {
            if first_prefix && indent > 3 {
                break;
            }
            first_prefix = false;
            let start = position;
            position += 1;
            if line
                .get(position..)
                .is_some_and(|after| after.starts_with(' '))
            {
                position += 1;
            }
            scan.prefix_end = position;
            scan.quote_depth += 1;
            scan.last_quote_end = position;
            if after_list && scan.first_quote_after_list.is_none() {
                scan.first_quote_after_list = Some(start);
            }
            let whitespace = line.get(position..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            position += whitespace;
            continue;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            first_prefix = false;
            position += rest.len() - after.len();
            scan.prefix_end = position;
            let whitespace = line.get(position..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            position += whitespace;
            after_list = true;
            scan.first_quote_after_list = None;
            continue;
        }
        break;
    }
    scan.content_start = position;
    scan
}

/// Whether a line contains only block quote/list prefixes and whitespace.
fn empty_quote_content(line: &str) -> bool {
    let scan = scan_block_prefix(line);
    scan.quote_depth > 0
        && line
            .get(scan.last_quote_end..)
            .is_some_and(|rest| rest.trim().is_empty())
}

/// Count Markdown blockquote markers in the block prefix of one source line.
/// This includes quotes nested inside list items.
fn quote_depth_of_line(text: &str) -> usize {
    scan_block_prefix(text).quote_depth
}

fn strip_quote_prefix(line: &str) -> String {
    let layout = line_layout(line);
    if layout.quote_len == 0 {
        return line.to_owned();
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    format!(
        "{}{}",
        line.get(..indent).unwrap_or_default(),
        line.get(layout.quote_len..).unwrap_or_default()
    )
}

fn toggle_quote_lines(lines: &[&str]) -> Vec<String> {
    let quoted = |line: &str| line_layout(line).quote_len > 0;
    let all_quoted = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .all(|line| quoted(line));
    lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                return (*line).to_owned();
            }
            if all_quoted {
                strip_quote_prefix(line)
            } else if quoted(line) {
                (*line).to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect()
}

fn parse_heading_prefix(content: &str) -> Option<(u8, usize)> {
    let hashes = content
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = content.get(hashes..)?;
    if rest.is_empty() {
        Some((hashes as u8, hashes))
    } else if rest.starts_with(' ') {
        Some((hashes as u8, hashes + 1))
    } else {
        None
    }
}

fn toggle_heading_lines(lines: &[&str], level: u8) -> Vec<String> {
    let level = level.clamp(1, 6);
    let all_target = lines
        .iter()
        .filter(|line| !line_layout(line).content.trim().is_empty())
        .all(|line| {
            parse_heading_prefix(line_layout(line).content)
                .is_some_and(|(current, _)| current == level)
        });
    lines
        .iter()
        .map(|line| {
            let layout = line_layout(line);
            if layout.content.trim().is_empty() {
                return (*line).to_owned();
            }
            let (_, prefix_len) = parse_heading_prefix(layout.content).unwrap_or((0, 0));
            let content = &layout.content[prefix_len..];
            let prefix = &line[..layout.content_start];
            if all_target {
                format!("{prefix}{content}")
            } else {
                format!("{prefix}{} {content}", "#".repeat(level as usize))
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListMarkerKind {
    Unordered,
    Ordered,
    Task,
}

fn toggle_list_lines(lines: &[&str], style: BlockStyle) -> Vec<String> {
    let markers: Vec<Option<ListMarker>> = lines
        .iter()
        .map(|line| parse_list_marker(line_layout(line).content))
        .collect();
    let all_target = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line_layout(line).content.trim().is_empty())
        .all(|(index, _)| {
            markers[index]
                .as_ref()
                .is_some_and(|marker| list_marker_matches(style, marker))
        });

    let all_checked = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line_layout(line).content.trim().is_empty())
        .all(|(index, _)| markers[index].as_ref().and_then(|marker| marker.checked) == Some(true));

    let mut number = 1usize;
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let layout = line_layout(line);
            if layout.content.trim().is_empty() {
                return (*line).to_owned();
            }
            let prefix = &line[..layout.content_start];
            let marker = markers[index].as_ref();
            if style == BlockStyle::TaskList && all_target {
                let Some(marker) = marker else {
                    return (*line).to_owned();
                };
                let checked = !all_checked;
                let rest = &layout.content[marker.marker_len..];
                return format!("{prefix}- [{}] {rest}", if checked { "x" } else { " " });
            }
            if all_target {
                let Some(marker) = marker else {
                    return (*line).to_owned();
                };
                return format!("{prefix}{}", &layout.content[marker.marker_len..]);
            }
            let rest = marker.map_or(layout.content, |marker| {
                &layout.content[marker.marker_len..]
            });
            let marker = match style {
                BlockStyle::UnorderedList => "- ".to_owned(),
                BlockStyle::OrderedList => {
                    let marker = format!("{number}. ");
                    number += 1;
                    marker
                }
                BlockStyle::TaskList => "- [ ] ".to_owned(),
                BlockStyle::Quote | BlockStyle::CodeFence | BlockStyle::Heading(_) => {
                    unreachable!("not a list style")
                }
            };
            format!("{prefix}{marker}{rest}")
        })
        .collect()
}

fn list_marker_matches(style: BlockStyle, marker: &ListMarker) -> bool {
    match style {
        BlockStyle::UnorderedList => {
            matches!(
                marker.kind,
                ListMarkerKind::Unordered | ListMarkerKind::Task
            )
        }
        BlockStyle::OrderedList => marker.kind == ListMarkerKind::Ordered,
        BlockStyle::TaskList => marker.kind == ListMarkerKind::Task,
        _ => false,
    }
}

fn fence_len(line: &str) -> Option<usize> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let count = trimmed
        .chars()
        .take_while(|character| *character == '`')
        .count();
    (count >= 3).then_some(count)
}

fn toggle_code_fence(source: &str, first: usize, last: usize) -> Option<FormatEdit> {
    let range = first..last;
    let text = source.get(range.clone())?;
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() >= 2
        && lines.first().is_some_and(|line| fence_len(line).is_some())
        && lines.last().is_some_and(|line| fence_len(line).is_some())
    {
        let remove_end = if source.as_bytes().get(last) == Some(&b'\n') {
            last + 1
        } else {
            last
        };
        let content_start = first + lines[0].len() + 1;
        let content_end = last - lines.last()?.len();
        let mut replacement = source.get(content_start..content_end)?.to_owned();
        if remove_end == last && replacement.ends_with('\n') {
            replacement.pop();
        }
        let edit_range = first..remove_end;
        if replacement == source.get(edit_range.clone())? {
            return None;
        }
        return Some(FormatEdit {
            cursor_after: edit_range.start + replacement.len(),
            anchor_after: edit_range.start,
            range: edit_range,
            replacement,
        });
    }

    let longest_run = text
        .chars()
        .fold((0usize, 0usize), |(longest, current), character| {
            if character == '`' {
                let current = current + 1;
                (longest.max(current), current)
            } else {
                (longest, 0)
            }
        })
        .0;
    let fence = "`".repeat((longest_run + 1).max(3));
    let indent = lines.first().map_or("", |line| {
        &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
    });
    let replacement = format!("{indent}{fence}\n{text}\n{indent}{fence}");
    Some(FormatEdit {
        cursor_after: range.start + replacement.len(),
        anchor_after: range.start,
        range,
        replacement,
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
    let mut start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let mut end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let line_start = line_start(source, start);
    let line_end = line_end(source, start);
    let prefix_end = line_start + block_prefix_end(&source[line_start..line_end]);
    if start < prefix_end {
        if start == end {
            start = prefix_end;
            end = prefix_end;
        } else if end < prefix_end {
            return None;
        } else {
            start = prefix_end;
        }
    }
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
    let escaped_text = escape_link_text(&text);
    let escaped_url = escape_link_url(url);

    if start == end {
        if let Some(range) = link_source_range(source, start) {
            let replacement = format!("[{escaped_text}]({escaped_url})");
            let after = range.start + replacement.len();
            return Some(FormatEdit {
                range,
                cursor_after: after,
                anchor_after: after,
                replacement,
            });
        }
        let replacement = format!("[{escaped_text}]({escaped_url})");
        return Some(FormatEdit {
            range: start..start,
            replacement,
            cursor_after: start + 1 + escaped_text.len(),
            anchor_after: start + 1,
        });
    }

    let replacement = format!("[{escaped_text}]({escaped_url})");
    let cursor_after = start + replacement.len();
    Some(FormatEdit {
        range: start..end,
        replacement,
        cursor_after,
        anchor_after: start,
    })
}

/// Minimal Markdown escaping for link text (`[`, `]`, `\`).
fn escape_link_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' | '[' | ']' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Minimal Markdown escaping for link destinations (`)`, `\`).
fn escape_link_url(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len());
    for character in url.chars() {
        match character {
            '\\' | ')' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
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

/// Remove an empty list item marker when Enter is pressed.
///
/// The quote prefix is kept, so `> - ` becomes `> ` and a plain `- ` becomes
/// an empty line. Non-empty items return `None` and continue through the
/// normal list/ordered-list enter path.
pub fn empty_list_exit(source: &str, cursor: usize) -> Option<FormatEdit> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let prefix = parse_list_prefix(line)?;
    if local < prefix.content_start || !line.get(prefix.content_start..)?.trim().is_empty() {
        return None;
    }
    let start = line_start + prefix.quote_end;
    let range = start..line_end;
    if range.is_empty() {
        return None;
    }
    Some(FormatEdit {
        range,
        replacement: String::new(),
        cursor_after: start,
        anchor_after: start,
    })
}

/// Insert a new ordered-list item and renumber following sibling items.
///
/// The edit replaces the current line through the last contiguous sibling
/// (including nested child lines between siblings) as one undoable
/// transaction. Nested lists keep their own numbering. Unordered/task items
/// and empty items return `None` so callers can use `list_continuation` or
/// `empty_list_exit` instead.
pub fn ordered_list_enter(source: &str, cursor: usize) -> Option<FormatEdit> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let prefix = parse_list_prefix(line)?;
    if prefix.kind != ListMarkerKind::Ordered
        || local < prefix.content_start
        || line.get(prefix.content_start..)?.trim().is_empty()
    {
        return None;
    }
    let number = prefix.number?;
    let delimiter = prefix.delimiter?;
    let next_number = number.saturating_add(1);
    let new_marker = format!("{next_number}{delimiter} ");
    let prefix_text = &line[..prefix.marker_start];

    let before = line.get(..local)?;
    let after = line.get(local..)?;
    let mut replacement = String::with_capacity(line.len() + new_marker.len() + 1);
    replacement.push_str(before);
    replacement.push('\n');
    replacement.push_str(prefix_text);
    replacement.push_str(&new_marker);
    replacement.push_str(after);

    let cursor_after = line_start + local + 1 + prefix.marker_start + new_marker.len();
    let mut range_end = line_end;
    let mut next_sibling = next_number.saturating_add(1);
    let mut scan = line_end + 1;
    while scan <= source.len() {
        let end = source[scan..]
            .find('\u{a}')
            .map_or(source.len(), |index| scan + index);
        let text = source.get(scan..end)?;
        if text.trim().is_empty() {
            // Loose lists keep the same sibling sequence across blank lines.
            // Include a blank line only when the next non-blank line is a
            // same-level ordered item; otherwise this is the end of the list.
            let mut look = end + 1;
            let mut follows_sibling = false;
            while look <= source.len() {
                let look_end = source[look..]
                    .find('\u{a}')
                    .map_or(source.len(), |index| look + index);
                let look_text = source.get(look..look_end)?;
                if look_text.trim().is_empty() {
                    if look_end == source.len() {
                        break;
                    }
                    look = look_end + 1;
                    continue;
                }
                follows_sibling = parse_list_prefix(look_text).is_some_and(|sibling| {
                    sibling.quote_end == prefix.quote_end
                        && sibling.marker_start == prefix.marker_start
                        && sibling.kind == ListMarkerKind::Ordered
                });
                break;
            }
            if !follows_sibling {
                break;
            }
            replacement.push('\n');
            replacement.push_str(text);
            range_end = end;
            scan = end + 1;
            continue;
        }
        match parse_list_prefix(text) {
            Some(sibling)
                if sibling.quote_end == prefix.quote_end
                    && sibling.marker_start == prefix.marker_start =>
            {
                if sibling.kind != ListMarkerKind::Ordered {
                    break;
                }
                let sibling_delimiter = sibling.delimiter?;
                replacement.push('\n');
                replacement.push_str(text.get(..sibling.marker_start)?);
                replacement.push_str(&format!("{next_sibling}{sibling_delimiter} "));
                replacement.push_str(text.get(sibling.content_start..)?);
                next_sibling = next_sibling.saturating_add(1);
                range_end = end;
            }
            Some(nested)
                if nested.quote_end == prefix.quote_end
                    && nested.marker_start > prefix.marker_start =>
            {
                replacement.push('\n');
                replacement.push_str(text);
                range_end = end;
            }
            Some(_) => break,
            None => {
                let indent = text.len() - text.trim_start_matches([' ', '\t']).len();
                if indent <= prefix.marker_start {
                    break;
                }
                replacement.push('\n');
                replacement.push_str(text);
                range_end = end;
            }
        }
        scan = end + 1;
    }

    Some(FormatEdit {
        range: line_start..range_end,
        replacement,
        cursor_after,
        anchor_after: cursor_after,
    })
}

/// Renumber ordered-list siblings after an edit.
///
/// `source` is the document before the edit and `inserted` is the normalized
/// replacement text. The returned edits use offsets in the **post-edit**
/// document and replace only the marker digits. Content-only typing returns an
/// empty list, so normal incremental editing stays untouched.
///
/// The first item of each contiguous same-level run defines the starting
/// number; delimiters (`.` / `)`), indentation, quote prefixes and nested list
/// numbering stay independent.
pub fn renumber_ordered_lists_after_edit(
    source: &str,
    edit: Range<usize>,
    inserted: &str,
) -> Vec<ListNumberEdit> {
    let start = edit.start.min(edit.end);
    let end = edit.end.max(edit.start);
    if end > source.len() || !source.is_char_boundary(start) || !source.is_char_boundary(end) {
        return Vec::new();
    }
    let removed = source.get(start..end).unwrap_or_default();
    if removed == inserted || !edit_may_change_list(source, start, end, inserted) {
        return Vec::new();
    }
    // Deleting the first item resets the remaining sibling sequence to 1.
    let removed_first_item = inserted.is_empty() && {
        let edit_line_start = line_start(source, start);
        ordered_list_run(source, edit_line_start)
            .first()
            .is_some_and(|(first_start, _)| start <= *first_start && *first_start < end)
    };

    let mut updated = String::with_capacity(source.len() + inserted.len() - removed.len());
    updated.push_str(&source[..start]);
    updated.push_str(inserted);
    updated.push_str(&source[end..]);

    let reset_after: Vec<usize> = if removed_first_item {
        vec![start]
    } else {
        Vec::new()
    };
    let changed = start..start + inserted.len();
    renumber_ordered_lists_in_ranges(&updated, std::slice::from_ref(&changed), &reset_after)
}

/// Renumber ordered lists touched by several non-overlapping post-edit ranges.
///
/// Used by Wysiwyg replace-all, where a single handler can change many list
/// markers. Ranges refer to the **already edited** source; no first-item reset
/// is inferred for this multi-range path.
pub(crate) fn renumber_ordered_lists_after_ranges(
    source: &str,
    changed_ranges: &[Range<usize>],
) -> Vec<ListNumberEdit> {
    renumber_ordered_lists_in_ranges(source, changed_ranges, &[])
}

fn renumber_ordered_lists_in_ranges(
    updated: &str,
    changed_ranges: &[Range<usize>],
    reset_after: &[usize],
) -> Vec<ListNumberEdit> {
    if changed_ranges.is_empty() {
        return Vec::new();
    }
    let mut seeds = Vec::new();
    for changed in changed_ranges {
        let changed_start = changed.start.min(updated.len());
        let changed_end = changed.end.min(updated.len());
        let first = line_start(updated, changed_start);
        let last = line_start(updated, changed_end);
        let mut cursor = first;
        loop {
            seeds.push(cursor);
            if cursor >= last {
                break;
            }
            let end = line_end(updated, cursor);
            if end >= updated.len() {
                break;
            }
            cursor = end + 1;
        }
        if first > 0 {
            seeds.push(line_start(updated, first - 1));
        }
        let last_end = line_end(updated, last);
        if last_end < updated.len() {
            seeds.push(line_start(updated, last_end + 1));
        }
    }
    seeds.sort_unstable();
    seeds.dedup();

    let mut edits = BTreeMap::new();
    for seed in seeds {
        let items = ordered_list_run(updated, seed);
        let Some((first_start, first_prefix)) = items.first() else {
            continue;
        };
        let mut number = if reset_after.iter().any(|anchor| *first_start >= *anchor) {
            1
        } else {
            first_prefix.number.unwrap_or(1)
        };
        for (line_start, prefix) in items {
            let digits_start = line_start + prefix.marker_start;
            let digits_len = prefix
                .content_start
                .saturating_sub(prefix.marker_start)
                .saturating_sub(2);
            let existing = updated
                .get(digits_start..digits_start.saturating_add(digits_len))
                .unwrap_or_default();
            let replacement = number.to_string();
            if existing != replacement {
                edits.entry(digits_start).or_insert(ListNumberEdit {
                    range: digits_start..digits_start.saturating_add(digits_len),
                    replacement,
                });
            }
            number = number.saturating_add(1);
        }
    }
    let edits: Vec<ListNumberEdit> = edits.into_values().collect();
    if edits.is_empty() {
        return edits;
    }
    // List-like lines inside code blocks or read-only placeholders are literal
    // content, not editable list items. Reuse the Markdown parser only when an
    // actual number change was found, so normal list editing adds no parse.
    let literal_ranges = literal_block_ranges(updated);
    if literal_ranges.is_empty() {
        return edits;
    }
    edits
        .into_iter()
        .filter(|edit| {
            !literal_ranges
                .iter()
                .any(|range| range.start <= edit.range.start && edit.range.end <= range.end)
        })
        .collect()
}

fn literal_block_ranges(source: &str) -> Vec<Range<usize>> {
    fn collect(blocks: &[Block], out: &mut Vec<Range<usize>>) {
        for block in blocks {
            match block {
                Block::CodeBlock { range, .. }
                | Block::Table { range, .. }
                | Block::RawHtml { range, .. }
                | Block::Image { range, .. } => out.push(range.clone()),
                Block::BlockQuote { blocks, .. } => collect(blocks, out),
                Block::FootnoteDefinition { blocks, .. } => collect(blocks, out),
                Block::List { items, .. } => {
                    for item in items {
                        collect(&item.blocks, out);
                    }
                }
                _ => {}
            }
        }
    }
    let doc = super::markdown::parse(source);
    let mut ranges = Vec::new();
    collect(&doc.blocks, &mut ranges);
    ranges
}

/// A structural edit can add/remove list items or change marker digits.
///
/// Newlines always qualify. Otherwise only edits inside the line's block
/// prefix (leading whitespace, quote markers, list marker) can change list
/// numbering; typing in the item content must not trigger a list scan.
fn edit_may_change_list(source: &str, start: usize, end: usize, inserted: &str) -> bool {
    let removed = source.get(start..end).unwrap_or_default();
    if removed.contains('\n') || inserted.contains('\n') {
        return true;
    }
    let before_start = line_start(source, start);
    let before_end = line_end(source, start);
    let before = source.get(before_start..before_end).unwrap_or_default();
    let before_local = start.saturating_sub(before_start);
    let post_line = format!(
        "{}{}{}",
        before.get(..before_local).unwrap_or_default(),
        inserted,
        before
            .get(end.saturating_sub(before_start)..)
            .unwrap_or_default()
    );
    before_local <= line_layout(before).content_start
        || before_local <= line_layout(&post_line).content_start
}

/// Same-level ordered siblings around a seed line, including nested children
/// between siblings. Blank separator lines keep a loose list together.
fn ordered_list_run(source: &str, seed_start: usize) -> Vec<(usize, ListPrefix)> {
    let seed_end = line_end(source, seed_start);
    let Some(base) = source
        .get(seed_start..seed_end)
        .and_then(innermost_list_prefix)
        .map(|(prefix, _)| prefix)
        .filter(|prefix| prefix.kind == ListMarkerKind::Ordered)
    else {
        return Vec::new();
    };
    let mut items = vec![(seed_start, base.clone())];

    let mut crossed_blank = false;
    let mut cursor = seed_start;
    while cursor > 0 {
        let previous_end = cursor - 1;
        let previous_start = line_start(source, previous_end);
        let line = source.get(previous_start..previous_end).unwrap_or_default();
        if line.trim().is_empty() {
            crossed_blank = true;
            cursor = previous_start;
            continue;
        }
        match innermost_list_prefix(line).map(|(prefix, _)| prefix) {
            Some(prefix)
                if prefix.kind == ListMarkerKind::Ordered && same_list_level(&prefix, &base) =>
            {
                crossed_blank = false;
                items.push((previous_start, prefix));
                cursor = previous_start;
            }
            Some(prefix)
                if prefix.quote_end == base.quote_end
                    && prefix.marker_start > base.marker_start =>
            {
                crossed_blank = false;
                cursor = previous_start;
            }
            Some(_) => break,
            None => {
                let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
                if indent <= base.marker_start
                    && (crossed_blank || content_block_prefix(line) != RowKind::Paragraph)
                {
                    break;
                }
                crossed_blank = false;
                cursor = previous_start;
            }
        }
    }

    crossed_blank = false;
    let mut cursor_end = seed_end;
    while cursor_end < source.len() {
        let next_start = cursor_end + 1;
        let next_end = line_end(source, next_start);
        let line = source.get(next_start..next_end).unwrap_or_default();
        if line.trim().is_empty() {
            crossed_blank = true;
            cursor_end = next_end;
            continue;
        }
        match innermost_list_prefix(line).map(|(prefix, _)| prefix) {
            Some(prefix)
                if prefix.kind == ListMarkerKind::Ordered && same_list_level(&prefix, &base) =>
            {
                crossed_blank = false;
                items.push((next_start, prefix));
                cursor_end = next_end;
            }
            Some(prefix)
                if prefix.quote_end == base.quote_end
                    && prefix.marker_start > base.marker_start =>
            {
                crossed_blank = false;
                cursor_end = next_end;
            }
            Some(_) => break,
            None => {
                let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
                if indent <= base.marker_start
                    && (crossed_blank || content_block_prefix(line) != RowKind::Paragraph)
                {
                    break;
                }
                crossed_blank = false;
                cursor_end = next_end;
            }
        }
    }

    items.sort_by_key(|(start, _)| *start);
    items
}

fn same_list_level(left: &ListPrefix, right: &ListPrefix) -> bool {
    left.quote_end == right.quote_end && left.marker_start == right.marker_start
}

/// Prefix inserted when Enter continues the innermost block quote.
///
/// The complete quote prefix chain, including leading indentation and a quote
/// nested inside a list, is preserved. Returns `None` for non-quote lines,
/// empty quote lines, and a caret inside the quote marker itself.
pub fn quote_continuation(source: &str, cursor: usize) -> Option<String> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let scan = scan_block_prefix(line);
    if scan.quote_depth == 0 || local < scan.last_quote_end {
        return None;
    }
    let content = line.get(scan.last_quote_end..)?;
    if content.trim().is_empty() || parse_list_prefix(content).is_some() {
        // Empty quotes exit via `empty_quote_exit`; list items (including a
        // quote nested in a list) follow the innermost block prefix.
        return None;
    }
    Some(format!("\u{a}{}", &line[..scan.last_quote_end]))
}

/// Remove an empty block quote prefix when Enter is pressed.
///
/// A leading quote line is cleared completely (`> > ` becomes an empty line).
/// When the quote is nested inside a list, only the quote portion is removed:
/// `- > ` becomes `- ` so one more Enter can exit the list. Non-empty quote
/// lines return `None` and continue through [`quote_continuation`].
pub fn empty_quote_exit(source: &str, cursor: usize) -> Option<FormatEdit> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let scan = scan_block_prefix(line);
    if scan.quote_depth == 0
        || local < scan.last_quote_end
        || !line.get(scan.last_quote_end..)?.trim().is_empty()
    {
        return None;
    }
    let (range, cursor_after) = if let Some(start) = scan.first_quote_after_list {
        let start = line_start + start;
        (start..line_end, start)
    } else {
        (line_start..line_end, line_start)
    };
    Some(FormatEdit {
        range,
        replacement: String::new(),
        cursor_after,
        anchor_after: cursor_after,
    })
}

/// Innermost list marker in a block-prefix chain and the marker depth.
fn innermost_list_prefix(line: &str) -> Option<(ListPrefix, usize)> {
    let mut offset = 0usize;
    let mut current = parse_list_prefix(line.get(offset..)?)?;
    let mut absolute = current.clone();
    let mut depth = 1usize;
    loop {
        let content_start = offset + current.content_start;
        let Some(next) = line.get(content_start..).and_then(parse_list_prefix) else {
            break;
        };
        offset = content_start;
        current = next;
        depth += 1;
        absolute = ListPrefix {
            quote_end: offset + current.quote_end,
            marker_start: offset + current.marker_start,
            content_start: offset + current.content_start,
            next_marker: current.next_marker.clone(),
            kind: current.kind,
            number: current.number,
            delimiter: current.delimiter,
        };
    }
    Some((absolute, depth))
}

/// Start a GFM table when Enter is pressed at the end of a completed header
/// row that the parser has not turned into a table yet.
///
/// The edit inserts the missing delimiter row and one empty body row in a
/// single transaction, then places the caret in the first body cell. The
/// generated table is parsed before it is returned so an invalid or
/// code-block-like header falls back to a normal newline.
fn table_header_enter(source: &str, cursor: usize) -> Option<FormatEdit> {
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    if cursor != line_end || content_block_prefix(line) != RowKind::Table {
        return None;
    }

    let pipe_start = line.find('|')?;
    let continuation = table_continuation_prefix(line)?;
    let columns = table_header_column_count(line.get(pipe_start..)?)?;
    let delimiter = format!("{continuation}| {} |", vec!["---"; columns].join(" | "));
    let body = format!("{continuation}|{}", "  |".repeat(columns));
    let inserted = format!("\n{delimiter}\n{body}");

    // Preserve the parser as the single source of truth for table syntax.
    // If the generated rows do not form a table (for example a four-space
    // indented code line), Enter keeps its normal newline behaviour.
    let candidate = format!("{line}{inserted}");
    let parsed = super::markdown::parse(&candidate);
    if !contains_table_with_columns(&parsed.blocks, columns) {
        return None;
    }

    let body_line_start = 2 + delimiter.len();
    let cursor_after = cursor + body_line_start + continuation.len() + 2;
    Some(FormatEdit {
        range: cursor..cursor,
        replacement: inserted,
        cursor_after,
        anchor_after: cursor_after,
    })
}

/// Indentation/quote prefix for a line generated below an existing table row.
///
/// Quote markers are kept so the generated line stays inside the quote. A
/// list marker is blanked to spaces because only the first line of an item
/// carries it; continuation lines keep the same width so they stay inside the
/// same item. Returns `None` for a line without the table's `|`.
fn table_continuation_prefix(line: &str) -> Option<String> {
    let pipe_start = line.find('|')?;
    Some(continuation_prefix(line.get(..pipe_start)?))
}

/// Number of GFM columns in an unparsed header row.
///
/// Pipes inside inline code still separate GFM cells, while `\|` stays literal.
/// A row with no actual cell text does not become a table.
fn table_header_column_count(header: &str) -> Option<usize> {
    let trimmed = header.trim_end_matches([' ', '\t']);
    if !trimmed.starts_with('|') {
        return None;
    }
    let mut pipes = Vec::new();
    let mut backslashes = 0usize;
    for (index, character) in trimmed.char_indices() {
        match character {
            '\\' => backslashes += 1,
            '|' => {
                if backslashes.is_multiple_of(2) {
                    pipes.push(index);
                }
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
    }
    let leading = pipes.first() == Some(&0);
    let trailing = pipes
        .last()
        .is_some_and(|position| *position + 1 == trimmed.len());
    let columns = pipes.len() + 1 - leading as usize - trailing as usize;
    if columns == 0 {
        return None;
    }
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    if inner.trim_matches([' ', '\t', '|']).is_empty() {
        return None;
    }
    Some(columns)
}

fn contains_table_with_columns(blocks: &[Block], columns: usize) -> bool {
    blocks.iter().any(|block| match block {
        Block::Table { header, rows, .. } => {
            header.len() == columns && rows.len() == 1 && rows[0].len() == columns
        }
        Block::BlockQuote { blocks, .. } => contains_table_with_columns(blocks, columns),
        Block::List { items, .. } => items
            .iter()
            .any(|item| contains_table_with_columns(&item.blocks, columns)),
        _ => false,
    })
}

/// Continue the innermost list marker while preserving outer list/quote
/// prefixes. Returns the inserted text plus the list depth.
fn innermost_list_continuation(source: &str, cursor: usize) -> Option<(String, usize)> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    let local = cursor - line_start;
    let (prefix, depth) = innermost_list_prefix(line)?;
    if local < prefix.content_start || line.get(prefix.content_start..)?.trim().is_empty() {
        return None;
    }
    let inserted = format!(
        "\u{a}{}{}",
        line.get(..prefix.marker_start)?,
        prefix.next_marker
    );
    Some((inserted, depth))
}

/// Prefix inserted when a line inside an in-place footnote definition
/// continues under Enter.
///
/// GFM footnote definitions treat indented continuation lines (four spaces
/// after any quote/list container prefix) as body content. A line without
/// that indentation is ordinary prose, so only the first definition line and
/// genuinely indented body lines return a prefix here.
fn footnote_continuation(source: &str, cursor: usize) -> Option<String> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let start = line_start(source, cursor);
    let end = line_end(source, cursor);
    let line = source.get(start..end)?;
    let local = cursor - start;
    let layout = line_layout(line);
    let indented = line
        .get(layout.quote_len..layout.content_start)
        .is_some_and(|indent| indentation_columns(indent) >= 4);
    let starts_footnote = line
        .get(block_prefix_end(line)..)
        .is_some_and(|rest| rest.starts_with("[^") && rest.contains("]:"));
    // Avoid parsing on ordinary paragraph Enter; parsing only runs when the
    // current line could be a footnote definition or an indented continuation
    // in a document that contains footnote syntax at all.
    if !starts_footnote && !(indented && source.contains("[^")) {
        return None;
    }
    let doc = super::markdown::parse(source);
    let kind = footnote_enter_context(&doc.blocks, source, cursor)?;
    match kind {
        FootnoteEnterKind::FirstLine {
            prefix_start,
            prefix_end,
        } => {
            let marker_start = prefix_start.checked_sub(start)?;
            let body = source.get(prefix_end..end)?;
            if cursor < prefix_end || body.trim().is_empty() {
                return None;
            }
            let prefix = footnote_first_line_continuation_prefix(line, marker_start)?;
            Some(format!("\n{prefix}"))
        }
        FootnoteEnterKind::Continuation => {
            let content_start = layout.content_start;
            if local < content_start || layout.content.trim().is_empty() || !indented {
                return None;
            }
            Some(format!("\n{}", line.get(..content_start)?))
        }
        FootnoteEnterKind::EmptyContinuation { .. } => None,
    }
}

/// Remove the current whitespace-only continuation line when Enter is pressed
/// a second time after the automatic four-space continuation.
pub fn empty_footnote_exit(source: &str, cursor: usize) -> Option<FormatEdit> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let start = line_start(source, cursor);
    let end = line_end(source, cursor);
    let line = source.get(start..end)?;
    if line.is_empty()
        || !line
            .chars()
            .all(|character| matches!(character, ' ' | '\t'))
    {
        return None;
    }
    if !source.contains("[^") {
        return None;
    }
    if start == 0 {
        return None;
    }
    let previous_end = start - 1;
    let previous_start = source[..previous_end]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let previous_line = source.get(previous_start..previous_end);
    let doc = super::markdown::parse(source);
    let FootnoteEnterKind::EmptyContinuation { prefix_start } =
        footnote_enter_context(&doc.blocks, source, cursor)?
    else {
        return None;
    };
    let definition_start = line_start(source, prefix_start);
    let definition_end = line_end(source, prefix_start);
    let definition_line = source.get(definition_start..definition_end)?;
    let marker_start = prefix_start.checked_sub(definition_start)?;
    let expected = footnote_first_line_continuation_prefix(definition_line, marker_start)?;
    if !line.starts_with(&expected) {
        return None;
    }
    if previous_line.is_some_and(|line| line.trim().is_empty() && !line.starts_with(&expected)) {
        return None;
    }
    Some(FormatEdit {
        range: start..end,
        replacement: String::new(),
        cursor_after: start,
        anchor_after: start,
    })
}

#[derive(Debug, Clone, Copy)]
enum FootnoteEnterKind {
    FirstLine {
        prefix_start: usize,
        prefix_end: usize,
    },
    Continuation,
    EmptyContinuation {
        prefix_start: usize,
    },
}

fn range_contains_cursor(range: &Range<usize>, cursor: usize, source_len: usize) -> bool {
    range.start <= cursor
        && (cursor < range.end || (cursor == range.end && range.end == source_len))
}

/// Find whether `cursor` is on a footnote definition's first line or in a
/// plain continuation paragraph directly owned by that definition.
///
/// Nested lists/quotes/tables/code inside the definition keep their own Enter
/// rules, so only direct paragraph children return `Continuation`.
fn footnote_enter_context(
    blocks: &[Block],
    source: &str,
    cursor: usize,
) -> Option<FootnoteEnterKind> {
    let source_len = source.len();
    for block in blocks {
        match block {
            Block::FootnoteDefinition {
                prefix,
                blocks,
                range,
                ..
            } => {
                if !range_contains_cursor(range, cursor, source_len) {
                    continue;
                }
                if line_start(source, cursor) == line_start(source, prefix.start) {
                    return (cursor >= prefix.end).then_some(FootnoteEnterKind::FirstLine {
                        prefix_start: prefix.start,
                        prefix_end: prefix.end,
                    });
                }
                for child in blocks {
                    if matches!(child, Block::Paragraph { .. })
                        && range_contains_cursor(&child.range(), cursor, source_len)
                    {
                        return Some(FootnoteEnterKind::Continuation);
                    }
                }
                let line_start = line_start(source, cursor);
                let line_end = line_end(source, cursor);
                if source.get(line_start..line_end).is_some_and(|line| {
                    !line.is_empty()
                        && line
                            .chars()
                            .all(|character| matches!(character, ' ' | '\t'))
                }) {
                    return Some(FootnoteEnterKind::EmptyContinuation {
                        prefix_start: prefix.start,
                    });
                }
                return None;
            }
            Block::BlockQuote { blocks, range }
                if range_contains_cursor(range, cursor, source_len) =>
            {
                if let Some(kind) = footnote_enter_context(blocks, source, cursor) {
                    return Some(kind);
                }
            }
            Block::List { items, range, .. }
                if range_contains_cursor(range, cursor, source_len) =>
            {
                for item in items {
                    if range_contains_cursor(&item.range, cursor, source_len)
                        && let Some(kind) = footnote_enter_context(&item.blocks, source, cursor)
                    {
                        return Some(kind);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Blank list markers while keeping quote markers and indentation columns.
fn continuation_prefix(prefix: &str) -> String {
    prefix
        .chars()
        .map(|character| match character {
            '>' | ' ' | '\t' => character,
            _ => ' ',
        })
        .collect()
}

/// Continuation prefix below a footnote definition's first line.
///
/// Container prefixes (quotes/lists) keep their indentation shape while list
/// markers become spaces; top-level leading whitespace before the definition
/// marker is not a container and does not carry into continuation lines.
fn footnote_first_line_continuation_prefix(line: &str, marker_start: usize) -> Option<String> {
    let before = line.get(..marker_start)?;
    let mut prefix = if before.trim().is_empty() {
        String::new()
    } else {
        continuation_prefix(before)
    };
    prefix.push_str("    ");
    Some(prefix)
}

/// Replace the structural continuation indentation of a footnote paragraph
/// with a hidden marker span so inactive rows align with the definition body.
fn mark_footnote_continuation_prefix(
    spans: Box<[StyleSpan]>,
    prefix_end: usize,
) -> Box<[StyleSpan]> {
    if prefix_end == 0
        || spans.first().is_some_and(|span| {
            span.marker && span.range.start == 0 && span.range.end >= prefix_end
        })
    {
        return spans;
    }
    let mut next = Vec::with_capacity(spans.len() + 2);
    for span in spans.iter().cloned() {
        if span.range.start >= prefix_end {
            next.push(span);
            continue;
        }
        if span.range.start < prefix_end {
            let mut marker = span.clone();
            marker.range = span.range.start..span.range.end.min(prefix_end);
            marker.bold = false;
            marker.italic = false;
            marker.strikethrough = false;
            marker.code = false;
            marker.link = false;
            marker.footnote = false;
            marker.footnote_number = None;
            marker.url = None;
            marker.marker = true;
            marker.image = None;
            next.push(marker);
        }
        if span.range.end > prefix_end {
            let mut after = span;
            after.range.start = prefix_end;
            next.push(after);
        }
    }
    merge_spans(&mut next);
    next.into_boxed_slice()
}

/// Continue the structural list/quote prefix without handling footnotes.
fn structural_block_continuation(source: &str, cursor: usize) -> Option<String> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    match content_block_prefix(line) {
        RowKind::List | RowKind::ListItem => {
            if let Some((inserted, depth)) = innermost_list_continuation(source, cursor)
                && depth > 1
            {
                return Some(inserted);
            }
            list_continuation(source, cursor)
        }
        RowKind::BlockQuote => quote_continuation(source, cursor),
        _ => None,
    }
}

/// Opening fence marker on one line, after its container prefixes.
///
/// The returned offset is the fence's first byte in `line`; the marker is the
/// fence character and its run length. Indentation after the container must
/// be at most three spaces (CommonMark indented code has no opening fence).
fn fence_opening_line(line: &str) -> Option<(usize, char, usize)> {
    let scan = scan_block_prefix(line);
    let indent = line.get(scan.prefix_end..scan.content_start)?;
    if indent.len() > 3 || !indent.bytes().all(|byte| byte == b' ') {
        return None;
    }
    if line.get(..scan.content_start)?.contains('\t') {
        return None;
    }
    let rest = line.get(scan.content_start..)?;
    let marker = rest.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let marker_len = rest
        .chars()
        .take_while(|character| *character == marker)
        .count();
    (marker_len >= 3).then_some((scan.content_start, marker, marker_len))
}

/// Whether one line closes a fence opened with `marker`/`min_len` inside
/// `quote_depth` quote containers.
fn closing_fence_line(line: &str, quote_depth: usize, marker: char, min_len: usize) -> bool {
    let mut rest = line.trim_start_matches([' ', '\t']);
    for _ in 0..quote_depth {
        let Some(after) = rest.strip_prefix('>') else {
            return false;
        };
        rest = after.trim_start_matches([' ', '\t']);
    }
    rest = rest.trim_start_matches([' ', '\t']);
    let marker_len = rest
        .chars()
        .take_while(|character| *character == marker)
        .count();
    if marker_len < min_len {
        return false;
    }
    rest.get(marker_len..)
        .is_some_and(|after| after.trim_end_matches([' ', '\t']).is_empty())
}

/// First fenced code block starting at `start`, including nested containers.
fn code_block_range_starting_at(blocks: &[Block], start: usize) -> Option<Range<usize>> {
    for block in blocks {
        match block {
            Block::CodeBlock { range, .. } if range.start == start => {
                return Some(range.clone());
            }
            Block::BlockQuote { blocks, .. } | Block::FootnoteDefinition { blocks, .. } => {
                if let Some(range) = code_block_range_starting_at(blocks, start) {
                    return Some(range);
                }
            }
            Block::List { items, .. } => {
                for item in items {
                    if let Some(range) = code_block_range_starting_at(&item.blocks, start) {
                        return Some(range);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether a parsed code block starting at `cursor_line` already has a closing
/// fence line. The final line inside the parsed block range is the only line
/// that can close it; the parser already decided which lines belong to it.
fn fenced_block_is_closed(
    source: &str,
    range: &Range<usize>,
    opener_line_end: usize,
    quote_depth: usize,
    marker: char,
    marker_len: usize,
) -> bool {
    let block_end = range.end.min(source.len());
    if opener_line_end >= block_end || opener_line_end >= source.len() {
        return false;
    }
    let rest_start = opener_line_end + 1;
    if rest_start >= block_end {
        return false;
    }
    let Some(rest) = source.get(rest_start..block_end) else {
        return false;
    };
    let trimmed = rest.trim_end_matches('\n');
    let last_line = trimmed.rsplit('\n').next().unwrap_or_default();
    !last_line.is_empty() && closing_fence_line(last_line, quote_depth, marker, marker_len)
}

/// Enter on the opening line of an unclosed code fence in Wysiwyg.
///
/// The edit inserts the new empty code line and a matching closing fence as
/// one transaction, keeping quote/list continuation prefixes. It returns
/// `None` for every other line, closed blocks, and non-fence syntax so callers
/// keep their normal newline behavior. Source mode stays literal and does not
/// call this helper.
pub fn fence_enter(source: &str, cursor: usize) -> Option<FormatEdit> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = line_start(source, cursor);
    let line_end = line_end(source, cursor);
    if cursor != line_end {
        return None;
    }
    let line = source.get(line_start..line_end)?;
    let (marker_start, marker, marker_len) = fence_opening_line(line)?;
    let marker_at = line_start + marker_start;
    let parsed = super::markdown::parse(source);
    let range = code_block_range_starting_at(&parsed.blocks, marker_at)?;
    let quote_depth = scan_block_prefix(line).quote_depth;
    if fenced_block_is_closed(source, &range, line_end, quote_depth, marker, marker_len) {
        return None;
    }
    let prefix = continuation_prefix(line.get(..marker_start)?);
    let fence = marker.to_string().repeat(marker_len);
    let inserted = format!("\n{prefix}\n{prefix}{fence}");
    let cursor_after = cursor + 1 + prefix.len();
    Some(FormatEdit {
        range: cursor..cursor,
        replacement: inserted,
        cursor_after,
        anchor_after: cursor_after,
    })
}

/// Inserted prefix when Enter continues the innermost list/quote block.
///
/// This picks the innermost prefix (for example a quote inside a list) without
/// changing ordered-list numbering; callers that need renumbering use
/// [`enter_edit`].
pub fn block_continuation(source: &str, cursor: usize) -> Option<String> {
    let cursor = clamp_to_char_boundary(source, cursor);
    footnote_continuation(source, cursor).or_else(|| structural_block_continuation(source, cursor))
}

/// Full Enter edit for the current line, including ordered-list renumbering.
///
/// Empty list/quote exits are handled by [`empty_list_exit`] and
/// [`empty_quote_exit`] before this function.
pub fn enter_edit(source: &str, cursor: usize) -> Option<FormatEdit> {
    let cursor = clamp_to_char_boundary(source, cursor);
    let line_start = source[..cursor].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[cursor..]
        .find('\u{a}')
        .map_or(source.len(), |index| cursor + index);
    let line = source.get(line_start..line_end)?;
    if let Some(edit) = table_header_enter(source, cursor) {
        return Some(edit);
    }
    if let Some(inserted) = footnote_continuation(source, cursor) {
        let after = cursor + inserted.len();
        return Some(FormatEdit {
            range: cursor..cursor,
            replacement: inserted,
            cursor_after: after,
            anchor_after: after,
        });
    }
    if content_block_prefix(line) == RowKind::BlockQuote {
        let inserted = quote_continuation(source, cursor)?;
        let after = cursor + inserted.len();
        return Some(FormatEdit {
            range: cursor..cursor,
            replacement: inserted,
            cursor_after: after,
            anchor_after: after,
        });
    }
    let nested_list =
        innermost_list_continuation(source, cursor).is_some_and(|(_, depth)| depth > 1);
    if nested_list {
        let inserted = structural_block_continuation(source, cursor)?;
        let after = cursor + inserted.len();
        return Some(FormatEdit {
            range: cursor..cursor,
            replacement: inserted,
            cursor_after: after,
            anchor_after: after,
        });
    }
    ordered_list_enter(source, cursor).or_else(|| {
        let inserted = structural_block_continuation(source, cursor)?;
        let after = cursor + inserted.len();
        Some(FormatEdit {
            range: cursor..cursor,
            replacement: inserted,
            cursor_after: after,
            anchor_after: after,
        })
    })
}

/// Toggle a GFM task-list checkbox at the line containing `offset`.
///
/// The returned edit changes only the three-byte `[ ]` / `[x]` marker; the
/// list prefix and content stay untouched so one undo restores the original
/// state. Callers that need to preserve the caret should ignore the edit's
/// cursor fields and map their own selection through the controller.
pub fn task_toggle(source: &str, offset: usize) -> Option<FormatEdit> {
    let offset = clamp_to_char_boundary(source, offset);
    let line_start = source[..offset].rfind('\u{a}').map_or(0, |index| index + 1);
    let line_end = source[offset..]
        .find('\u{a}')
        .map_or(source.len(), |index| offset + index);
    let line = source.get(line_start..line_end)?;
    let prefix = parse_list_prefix(line)?;
    let mut checkbox = prefix.content_start;
    if let Some(slice) = line.get(prefix.marker_start..prefix.content_start)
        && let Some(position) = slice.find('[')
    {
        checkbox = prefix.marker_start + position;
    }
    let marker = line.get(checkbox..checkbox + 3)?;
    let replacement = match marker {
        "[ ]" => "[x]",
        "[x]" | "[X]" => "[ ]",
        _ => return None,
    };
    let range = line_start + checkbox..line_start + checkbox + 3;
    Some(FormatEdit {
        range,
        replacement: replacement.to_owned(),
        cursor_after: offset,
        anchor_after: offset,
    })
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

#[derive(Debug, Clone)]
struct ListPrefix {
    quote_end: usize,
    marker_start: usize,
    content_start: usize,
    next_marker: String,
    kind: ListMarkerKind,
    number: Option<u64>,
    delimiter: Option<char>,
}

fn parse_list_prefix(line: &str) -> Option<ListPrefix> {
    let quote_end = leading_quote_prefix_end(line).unwrap_or(0);
    let rest = line.get(quote_end..)?;
    let indent_len = rest.len() - rest.trim_start_matches([' ', '\u{9}']).len();
    let marker_start = quote_end + indent_len;
    let marker = parse_list_marker(line.get(marker_start..)?)?;
    let content_start = marker_start + marker.marker_len;
    Some(ListPrefix {
        quote_end,
        marker_start,
        content_start,
        next_marker: marker.next_marker,
        kind: marker.kind,
        number: marker.number,
        delimiter: marker.delimiter,
    })
}

struct ListMarker {
    marker_len: usize,
    next_marker: String,
    kind: ListMarkerKind,
    checked: Option<bool>,
    number: Option<u64>,
    delimiter: Option<char>,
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
                    kind: ListMarkerKind::Task,
                    checked: Some(after_space.starts_with("[x]") || after_space.starts_with("[X]")),
                    number: None,
                    delimiter: None,
                });
            }
            return Some(ListMarker {
                marker_len: 2,
                next_marker: format!("{bullet} "),
                kind: ListMarkerKind::Unordered,
                checked: None,
                number: None,
                delimiter: None,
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
                kind: ListMarkerKind::Ordered,
                checked: None,
                number: Some(number),
                delimiter: Some(delimiter),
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

/// Remove the Markdown link syntax around the openable link at `offset`,
/// keeping its text as ordinary Markdown.
///
/// The returned edit is one undoable source-range replacement. It returns
/// `None` when `offset` is not inside a classified link, so callers cannot
/// accidentally turn an invalid/rejected destination into an edit.
pub fn remove_link(source: &str, offset: usize) -> Option<FormatEdit> {
    let range = link_source_range(source, offset)?;
    let link = source.get(range.clone())?;
    let close = link.find("](")?;
    let text = link.get(1..close)?;
    let replacement = text.to_owned();
    let cursor_after = range.start + replacement.len();
    Some(FormatEdit {
        range,
        replacement,
        cursor_after,
        anchor_after: cursor_after,
    })
}

/// Full source range of the openable link containing `offset`.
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
        collect_styled_runs(block, &mut runs);
    }
    runs.sort_by_key(|run| run.range.start);
    runs
}

fn collect_styled_runs(block: &Block, out: &mut Vec<StyledRun>) {
    match block {
        Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
            out.extend(runs.iter().cloned());
        }
        Block::BlockQuote { blocks, .. } => {
            for child in blocks {
                collect_styled_runs(child, out);
            }
        }
        Block::List { items, .. } => {
            for item in items {
                for child in &item.blocks {
                    collect_styled_runs(child, out);
                }
            }
        }
        Block::Table { header, rows, .. } => {
            out.extend(header.iter().flat_map(|cell| cell.runs.iter().cloned()));
            for row in rows {
                for cell in row {
                    out.extend(cell.runs.iter().cloned());
                }
            }
        }
        Block::FootnoteDefinition { blocks, .. } => {
            for child in blocks {
                collect_styled_runs(child, out);
            }
        }
        Block::CodeBlock { .. }
        | Block::Rule { .. }
        | Block::RawHtml { .. }
        | Block::Image { .. } => {}
    }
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
/// Lightweight inline style retained for layout construction. Unlike
/// `StyledRun`, it does not copy the run text; URLs are shared.
struct LayoutInline {
    range: Range<usize>,
    bold: bool,
    italic: bool,
    strikethrough: bool,
    code: bool,
    /// Destination of an openable link.
    link: Option<Arc<LinkTarget>>,
    /// Whether the run is inside link syntax (also for rejected destinations).
    link_syntax: bool,
    /// Inline image metadata (`![alt](url)`); `None` for ordinary runs.
    image: Option<Arc<ImageInfo>>,
    /// Resolved footnote reference (`[^label]`), if this run is one.
    footnote: Option<Arc<FootnoteRef>>,
}

impl From<&StyledRun> for LayoutInline {
    fn from(run: &StyledRun) -> Self {
        Self {
            range: run.range.clone(),
            bold: run.bold,
            italic: run.italic,
            strikethrough: run.strikethrough,
            code: run.code,
            link: run.link.clone(),
            link_syntax: run.link_syntax,
            image: run.image.clone(),
            footnote: run.footnote.clone(),
        }
    }
}

/// Blocks and footnote metadata extracted from one parsed document.
struct LayoutParts {
    block_spans: Vec<BlockSpan>,
    /// Required continuation prefix source range for each block span, aligned
    /// with `block_spans`. Only list-item spans carry a range; child rows use
    /// the longest matching prefix from their active ancestors.
    continuation_prefixes: Vec<Option<Range<usize>>>,
    /// Definition range and first-line metadata, sorted by definition start.
    footnotes: Vec<(Range<usize>, Arc<FootnoteRowInfo>)>,
    /// Link reference definitions in source order.
    reference_definitions: Vec<ReferenceDefinition>,
}

fn layout_parts(source: &str, doc: &MarkdownDoc) -> LayoutParts {
    let mut parts = LayoutParts {
        block_spans: Vec::new(),
        continuation_prefixes: Vec::new(),
        footnotes: Vec::new(),
        reference_definitions: doc.reference_definitions().to_vec(),
    };
    for block in &doc.blocks {
        collect_block_spans(source, block, 0, 0, &mut parts);
    }
    parts
        .block_spans
        .sort_by_key(|span| (span.range.start, std::cmp::Reverse(span.range.end)));
    parts.continuation_prefixes = parts
        .block_spans
        .iter()
        .map(|span| {
            (span.kind == RowKind::ListItem)
                .then(|| list_item_continuation_prefix(source, span.range.start))
                .flatten()
        })
        .collect();
    parts
}

/// Consume the parsed document one top-level block at a time.
///
/// The UI's owned path must not hold the complete `MarkdownDoc` while the
/// layout input grows: for 10 MB that is ~220 MB of parsed blocks plus the
/// block/run spans. Moving each block out of the document lets its strings and
/// child vectors drop as soon as its spans are collected.
fn layout_parts_owned(source: &str, doc: MarkdownDoc) -> LayoutParts {
    let mut parts = LayoutParts {
        block_spans: Vec::new(),
        continuation_prefixes: Vec::new(),
        footnotes: Vec::new(),
        reference_definitions: doc.reference_definitions().to_vec(),
    };
    for block in doc.blocks {
        collect_block_spans(source, &block, 0, 0, &mut parts);
    }
    parts
        .block_spans
        .sort_by_key(|span| (span.range.start, std::cmp::Reverse(span.range.end)));
    parts.continuation_prefixes = parts
        .block_spans
        .iter()
        .map(|span| {
            (span.kind == RowKind::ListItem)
                .then(|| list_item_continuation_prefix(source, span.range.start))
                .flatten()
        })
        .collect();
    parts
}

#[derive(Debug, Clone)]
struct BlockSpan {
    range: Range<usize>,
    kind: RowKind,
    quote: usize,
    list: usize,
    readonly: bool,
    /// Top-level non-fenced indented code block whose four-space syntax
    /// indentation is hidden on inactive rows.
    indented_code: bool,
    /// Recognized fenced code block language and highlightable content range.
    code: Option<CodeBlockSyntax>,
    table: Option<Arc<TableGrid>>,
    image: Option<Arc<ImageInfo>>,
    /// Inline runs owned by this leaf block. Container spans keep `None`;
    /// `from_parts` takes the innermost covering leaf and drops its runs as
    /// soon as the block ends, instead of holding every run in one global Vec.
    runs: Option<Arc<[LayoutInline]>>,
}

/// Fenced code block syntax metadata used while building rows.
#[derive(Debug, Clone)]
struct CodeBlockSyntax {
    language: Option<Language>,
    /// Source byte range covering only the content lines (fences excluded).
    content: Range<usize>,
    /// Whether the fence info string names the Mermaid diagram renderer.
    mermaid: bool,
}

/// Derive fence/content rows for a fenced code block.
///
/// The opening fence line may carry quote/list prefixes; the closing fence is
/// recognized only on the final line the parser assigned to the block, and an
/// unclosed block keeps every following line as content. The language is
/// `None` for missing or unsupported info strings, but the fence/content
/// split is still kept so delimiter rows stay distinguishable from content.
fn fenced_code_syntax(
    source: &str,
    language: Option<&str>,
    range: &Range<usize>,
) -> Option<CodeBlockSyntax> {
    let block_start = range.start.min(source.len());
    let block_end = range.end.min(source.len());
    if block_start >= block_end {
        return None;
    }
    let opening_line_start = source[..block_start]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let opening_line_end = source[opening_line_start..]
        .find('\n')
        .map_or(source.len(), |index| opening_line_start + index);
    let opening_line = source.get(opening_line_start..opening_line_end)?;
    let (_, marker, marker_len) = fence_opening_line(opening_line)?;
    let mermaid = language.is_some_and(|info| info.eq_ignore_ascii_case("mermaid"));
    let language = language.and_then(Language::from_fence_info);
    let quote_depth = scan_block_prefix(opening_line).quote_depth;
    let content_start = opening_line_end.saturating_add(1).min(block_end);
    let mut content_end = block_end;
    if content_start < block_end {
        let rest = source.get(content_start..block_end)?;
        let trimmed = rest.trim_end_matches('\n');
        if !trimmed.is_empty() {
            let last_line = trimmed.rsplit('\n').next().unwrap_or_default();
            if !last_line.is_empty()
                && closing_fence_line(last_line, quote_depth, marker, marker_len)
            {
                content_end = content_start + trimmed.len() - last_line.len();
            }
        }
    } else {
        content_end = content_start;
    }
    let content_start = content_start.min(content_end);
    (content_start < content_end).then_some(CodeBlockSyntax {
        language,
        content: content_start..content_end,
        mermaid,
    })
}

/// Gather every top-level Mermaid fenced block that parses and lays out.
///
/// Only closed fences outside quote/list containers qualify. Parse failures
/// are intentionally silent: the rows stay ordinary code block rows.
fn collect_diagram_specs(
    source: &str,
    block_spans: &[BlockSpan],
    font_scale: f32,
    metrics: FontMetrics,
) -> Vec<DiagramSpec> {
    let mut specs = Vec::new();
    for span in block_spans {
        if span.kind != RowKind::CodeBlock
            || span.quote != 0
            || span.list != 0
            || span.indented_code
        {
            continue;
        }
        let Some(code) = span.code.as_ref() else {
            continue;
        };
        if !code.mermaid {
            continue;
        }
        let block_start = span.range.start.min(source.len());
        let block_end = span.range.end.min(source.len());
        if block_start >= block_end {
            continue;
        }
        let opening_line_start = source[..block_start]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let mut trimmed_end = block_end;
        while trimmed_end > opening_line_start
            && source.as_bytes().get(trimmed_end - 1) == Some(&b'\n')
        {
            trimmed_end -= 1;
        }
        let closing_line_start = source[..trimmed_end]
            .rfind('\n')
            .map_or(opening_line_start, |index| index + 1);
        if code.content.end > closing_line_start || closing_line_start >= trimmed_end {
            continue;
        }
        let content_text = source
            .get(code.content.clone())
            .unwrap_or_default()
            .trim_end_matches('\n');
        let Ok(scene) = diagram::parse_and_layout(content_text, font_scale, metrics) else {
            continue;
        };
        specs.push(DiagramSpec {
            source: opening_line_start..trimmed_end,
            scene: Arc::new(scene),
        });
    }
    specs
}

/// Ordinary line height of a code block row at its current scale.
fn base_code_line_height(row: &Row) -> f32 {
    let (design_font_size, design_line_height) = row_metrics(RowKind::CodeBlock);
    let font_size = design_font_size * row.font_scale;
    (design_line_height * row.font_scale).max(row.metrics.caret_box() * font_size)
}

/// Fit a diagram scene into the writing column card for one row.
fn diagram_geometry(
    row: &Row,
    scene: &DiagramScene,
    wrap_width: Option<f32>,
    right_padding: f32,
) -> DiagramGeometry {
    let font_scale = row.font_scale.max(0.01);
    let padding = DIAGRAM_CARD_PADDING * font_scale;
    let block_left = PADDING_X * font_scale;
    let max_width = DIAGRAM_MAX_WIDTH * font_scale;
    let max_height = DIAGRAM_MAX_HEIGHT * font_scale;
    let min_width = 80.0 * font_scale;
    let card_width = match wrap_width {
        Some(width) => (width - block_left - right_padding)
            .max(min_width)
            .min(max_width),
        None => (scene.width + 2.0 * padding).clamp(min_width, max_width),
    };
    let inner_width = (card_width - 2.0 * padding).max(1.0);
    let inner_max_height = (max_height - 2.0 * padding).max(1.0);
    let scene_width = scene.width.max(1.0);
    let scene_height = scene.height.max(1.0);
    let scale = (inner_width / scene_width)
        .min(inner_max_height / scene_height)
        .min(1.0);
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let diagram_width = scene_width * scale;
    let diagram_height = scene_height * scale;
    let card_height = (diagram_height + 2.0 * padding).max(row.font_size * 2.0);
    let diagram_x = padding + (inner_width - diagram_width) * 0.5;
    let diagram_y = (card_height - diagram_height) * 0.5;
    DiagramGeometry {
        card_x: block_left,
        card_y: 0.0,
        card_width,
        card_height,
        diagram_x,
        diagram_y,
        diagram_width,
        diagram_height,
        scale,
    }
}

/// Show or hide one Mermaid block without changing tuple source mapping.
fn apply_diagram_state(
    rows: &mut RowStore,
    placement: &DiagramPlacement,
    displayed: bool,
    wrap_width: Option<f32>,
    right_padding: f32,
) {
    for index in placement.rows.clone() {
        let scene = if displayed && index == placement.opening_row {
            Some(placement.scene.as_ref())
        } else {
            None
        };
        let row = rows.row_mut(index);
        row.hidden = false;
        row.line_height = base_code_line_height(row);
        row.visual_lines = VisualLines::One(VisualLine {
            start: 0,
            end: row.text.len(),
        });
        row.height = row.line_height;
        row.apply_wrap(wrap_width, right_padding, &[]);
        if let Some(scene) = scene {
            let geometry = diagram_geometry(row, scene, wrap_width, right_padding);
            row.visual_lines = VisualLines::One(VisualLine {
                start: 0,
                end: row.text.len(),
            });
            row.line_height = geometry.card_height;
            row.height = geometry.card_height;
        } else if displayed {
            row.hidden = true;
            row.visual_lines = VisualLines::One(VisualLine {
                start: 0,
                end: row.text.len(),
            });
            row.height = 0.0;
        }
    }
}

/// Widest visible row, using the diagram card width for displayed blocks.
fn content_width_with_diagrams(
    rows: &RowStore,
    diagrams: &[DiagramPlacement],
    font_scale: f32,
    wrap_width: Option<f32>,
    right_padding: f32,
) -> f32 {
    let mut width = PADDING_X * 2.0 * font_scale;
    let mut next_diagram = diagrams.iter().peekable();
    for (index, row) in rows.iter().enumerate() {
        while next_diagram
            .peek()
            .is_some_and(|diagram| diagram.rows.end <= index)
        {
            next_diagram.next();
        }
        if row.hidden {
            continue;
        }
        let opening = next_diagram
            .peek()
            .filter(|diagram| diagram.displayed && diagram.opening_row == index);
        if let Some(diagram) = opening {
            let geometry = diagram_geometry(&row, &diagram.scene, wrap_width, right_padding);
            width = width.max(geometry.card_x + geometry.card_width + right_padding);
        } else {
            width = width.max(row_right_edge(&row, right_padding));
        }
    }
    width
}

fn collect_block_spans(
    source: &str,
    block: &Block,
    quote: usize,
    list: usize,
    parts: &mut LayoutParts,
) {
    match block {
        Block::Heading { level, range, .. } => parts.block_spans.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Heading(*level),
            quote,
            list,
            readonly: false,
            indented_code: false,
            code: None,
            table: None,
            image: None,
            runs: block_inline_runs(block),
        }),
        Block::Paragraph { range, .. } => parts.block_spans.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Paragraph,
            quote,
            list,
            readonly: false,
            indented_code: false,
            code: None,
            table: None,
            image: None,
            runs: block_inline_runs(block),
        }),
        Block::CodeBlock {
            language, range, ..
        } => {
            // CommonMark keeps top-level 4+ space indentation as an indented
            // code block. Its four-space syntax indentation is hidden in the
            // code card while any extra content indentation stays visible.
            let indented_code =
                quote == 0 && list == 0 && !is_fenced_code_block_source(source, range);
            let code = fenced_code_syntax(source, language.as_deref(), range);
            parts.block_spans.push(BlockSpan {
                range: range.clone(),
                kind: RowKind::CodeBlock,
                quote,
                list,
                readonly: false,
                indented_code,
                code,
                table: None,
                image: None,
                runs: None,
            });
        }
        Block::BlockQuote { blocks, range } => {
            parts.block_spans.push(BlockSpan {
                range: range.clone(),
                kind: RowKind::BlockQuote,
                quote,
                list,
                readonly: false,
                indented_code: false,
                code: None,
                table: None,
                image: None,
                runs: None,
            });
            for child in blocks {
                collect_block_spans(source, child, quote + 1, list, parts);
            }
        }
        Block::List { items, range, .. } => {
            parts.block_spans.push(BlockSpan {
                range: range.clone(),
                kind: RowKind::List,
                quote,
                list,
                readonly: false,
                indented_code: false,
                code: None,
                table: None,
                image: None,
                runs: None,
            });
            for item in items {
                parts.block_spans.push(BlockSpan {
                    range: item.range.clone(),
                    kind: RowKind::ListItem,
                    quote,
                    list: list + 1,
                    readonly: false,
                    indented_code: false,
                    code: None,
                    table: None,
                    image: None,
                    runs: None,
                });
                for child in &item.blocks {
                    collect_block_spans(source, child, quote, list + 1, parts);
                }
            }
        }
        Block::Table { range, .. } => parts.block_spans.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Table,
            quote,
            list,
            readonly: true,
            indented_code: false,
            code: None,
            table: TableGrid::from_block(source, block).map(Arc::new),
            image: None,
            runs: block_inline_runs(block),
        }),
        Block::Rule { range } => parts.block_spans.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Rule,
            quote,
            list,
            readonly: false,
            indented_code: false,
            code: None,
            table: None,
            image: None,
            runs: None,
        }),
        Block::RawHtml { range, .. } => parts.block_spans.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::RawHtml,
            quote,
            list,
            // HTML is literal text: visible and editable, never executed.
            readonly: false,
            indented_code: false,
            code: None,
            table: None,
            image: None,
            runs: None,
        }),
        Block::Image {
            alt,
            destination,
            title,
            raw_destination,
            range,
        } => parts.block_spans.push(BlockSpan {
            range: range.clone(),
            kind: RowKind::Image,
            quote,
            list,
            // The thumbnail is the inactive render; entering the row reveals
            // the source as an ordinary editable line.
            readonly: false,
            indented_code: false,
            code: None,
            table: None,
            image: Some(Arc::new(ImageInfo {
                alt: alt.clone(),
                destination: destination.clone(),
                title: title.clone(),
                raw_destination: raw_destination.clone(),
            })),
            runs: block_inline_runs(block),
        }),
        Block::FootnoteDefinition {
            label,
            number,
            prefix,
            blocks,
            range,
        } => {
            parts.footnotes.push((
                range.clone(),
                Arc::new(FootnoteRowInfo {
                    label: label.clone(),
                    number: *number,
                    prefix: prefix.clone(),
                }),
            ));
            for child in blocks {
                collect_block_spans(source, child, quote, list, parts);
            }
        }
    }
}

/// Whether a top-level code block starts with a fenced delimiter.
///
/// CommonMark allows up to three spaces before a fence; four spaces (or a
/// tab) is an indented code block whose literal content may happen to start
/// with backticks or tildes.
fn is_fenced_code_block_source(source: &str, range: &Range<usize>) -> bool {
    let start = range.start.min(source.len());
    let line_start = source[..start].rfind('\n').map_or(0, |index| index + 1);
    let line_end = source[line_start..]
        .find('\n')
        .map_or(source.len(), |index| line_start + index);
    let first_line = source.get(line_start..line_end).unwrap_or_default();
    let indent = first_line.bytes().take_while(|byte| *byte == b' ').count();
    indent <= 3
        && first_line
            .get(indent..)
            .is_some_and(|rest| rest.starts_with("```") || rest.starts_with("~~~"))
}

/// Required continuation prefix for a list item's child lines.
///
/// The marker line is parsed from the item's own source position so nested
/// items on the same line get their own prefix while an indented nested item
/// also sees its parent's shorter prefix. Quote markers stay literal; list
/// markers and task boxes become spaces, matching what a continuation line
/// must repeat to remain inside the item.
fn list_item_continuation_prefix(source: &str, offset: usize) -> Option<Range<usize>> {
    let offset = offset.min(source.len());
    let line_start = source[..offset].rfind('\n').map_or(0, |index| index + 1);
    let line_end = source[offset..]
        .find('\n')
        .map_or(source.len(), |index| offset + index);
    let line = source.get(line_start..line_end)?;
    let local = offset.checked_sub(line_start)?;
    let prefix = parse_list_prefix(line.get(local..)?)?;
    let content_start = local.checked_add(prefix.content_start)?;
    line.get(..content_start)?;
    Some(line_start..line_start + content_start)
}

/// Byte length of an indented code block's four-column syntax indentation
/// after any already-hidden container prefix.
fn indented_code_prefix_len(text: &str, container_prefix_len: usize) -> usize {
    let start = container_prefix_len.min(text.len());
    let mut columns = 0usize;
    let mut end = start;
    for character in text.get(start..).unwrap_or_default().chars() {
        if columns >= 4 {
            break;
        }
        match character {
            ' ' => {
                columns += 1;
                end += 1;
            }
            '\t' => {
                columns += 4 - columns % 4;
                end += 1;
            }
            _ => break,
        }
    }
    end
}

/// Whether a source line begins a structural Markdown block marker (after
/// optional leading whitespace). Used only to warn when indenting before the
/// marker may change the parsed block type.
pub fn line_starts_structural_marker(text: &str) -> bool {
    let trimmed = text.trim_start_matches([' ', '\t']);
    if trimmed.starts_with("[^") {
        return true;
    }
    matches!(
        content_block_prefix(text),
        RowKind::Heading(_)
            | RowKind::BlockQuote
            | RowKind::List
            | RowKind::ListItem
            | RowKind::CodeBlock
            | RowKind::Table
            | RowKind::Rule
            | RowKind::RawHtml
    )
}

fn block_inline_runs(block: &Block) -> Option<Arc<[LayoutInline]>> {
    let runs: Vec<LayoutInline> = match block {
        Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
            runs.iter().map(LayoutInline::from).collect()
        }
        Block::Table { header, rows, .. } => {
            let mut runs = Vec::new();
            runs.extend(
                header
                    .iter()
                    .flat_map(|cell| cell.runs.iter().map(LayoutInline::from)),
            );
            for row in rows {
                for cell in row {
                    runs.extend(cell.runs.iter().map(LayoutInline::from));
                }
            }
            runs
        }
        Block::Image {
            alt,
            destination,
            title,
            raw_destination,
            range,
        } => vec![LayoutInline {
            range: range.clone(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: None,
            link_syntax: false,
            footnote: None,
            image: Some(Arc::new(ImageInfo {
                alt: alt.clone(),
                destination: destination.clone(),
                title: title.clone(),
                raw_destination: raw_destination.clone(),
            })),
        }],
        _ => return None,
    };
    (!runs.is_empty()).then(|| Arc::from(runs))
}

/// Rebuild the exact source slice covered by one contiguous row window.
///
/// Rows exclude their terminating newline, so joining them with `\n` restores
/// the original bytes from the first row's start through the last row's end.
fn window_row_source(rows: &RowStore, range: Range<usize>) -> String {
    let count = range.end.saturating_sub(range.start);
    let len = rows
        .iter_range(range.clone())
        .map(|row| row.text.len())
        .sum::<usize>()
        + count.saturating_sub(1);
    let mut source = String::with_capacity(len);
    for (index, row) in rows.iter_range(range).enumerate() {
        if index > 0 {
            source.push('\n');
        }
        source.push_str(&row.text);
    }
    source
}

/// Whether one layout row can be rebuilt from a standalone window parse.
///
/// Leaf blocks, lists, block quotes, fenced code and tables are all allowed;
/// front matter, raw HTML, reference definitions, footnote definitions and
/// plain Source rows stay on the full-rebuild path.
fn is_incremental_window_row(row: &Row) -> bool {
    matches!(
        row.kind,
        RowKind::Paragraph
            | RowKind::Heading(_)
            | RowKind::Rule
            | RowKind::Image
            | RowKind::Blank
            | RowKind::List
            | RowKind::ListItem
            | RowKind::BlockQuote
            | RowKind::CodeBlock
            | RowKind::Table
    ) && !row.plain
        && !row.hidden
        && row.footnote.is_none()
        && !row.footnote_body
        && (!row.readonly || row.kind == RowKind::Table)
}

/// Top-level parsed block variants that the incremental window can rebuild
/// independently of the rest of the document.
fn block_is_incremental(block: &Block) -> bool {
    match block {
        Block::Paragraph { .. }
        | Block::Heading { .. }
        | Block::Rule { .. }
        | Block::Image { .. }
        | Block::CodeBlock { .. }
        | Block::Table { .. } => true,
        Block::BlockQuote { blocks, .. } => blocks.iter().all(block_is_incremental),
        Block::List { items, .. } => items
            .iter()
            .all(|item| item.blocks.iter().all(block_is_incremental)),
        Block::RawHtml { .. } | Block::FootnoteDefinition { .. } => false,
    }
}

/// Map a source offset through one applied edit.
fn map_offset_through_edit(offset: usize, range: &Range<usize>, replacement_len: usize) -> usize {
    if offset < range.start {
        offset
    } else if offset >= range.end {
        let delta = replacement_len as isize - (range.end - range.start) as isize;
        (offset as isize + delta).max(0) as usize
    } else {
        range.start + replacement_len
    }
}

/// Whether `text` could start a link reference definition.
///
/// This is a conservative text guard for the incremental newline path: a
/// split whose second half would start a definition must take the full parse
/// path because the row kind changes. It is deliberately **not** used to
/// classify layout rows; those use [`MarkdownDoc::reference_definitions`],
/// which excludes definitions inside paragraph continuations.
fn starts_reference_definition(text: &str) -> bool {
    let trimmed = text.trim_start_matches([' ', '\t']);
    let Some(rest) = trimmed.strip_prefix('[') else {
        return false;
    };
    let Some(close) = rest.find("]:") else {
        return false;
    };
    close > 0 && !rest[..close].trim().is_empty()
}

/// Setext underline rows contain only one repeated `=` or `-` run.
fn is_setext_underline(text: &str) -> bool {
    let trimmed = text.trim();
    let mut characters = trimmed.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if first != '=' && first != '-' {
        return false;
    }
    characters.all(|character| character == first)
}

/// Characters that can be inserted into a styled run without changing
/// Markdown inline syntax by themselves.
///
/// Inline markers (`*`, `_`, `~`, backtick, brackets, backslash, `|`, `<`,
/// `&`, `=`, `!`) always fall back to a full parse so spans stay
/// parser-accurate. Block-prefix-safe characters (`-`, `+`, `>`, `.`,
/// whitespace) are checked separately after the line has been edited.
fn is_plain_insert_char(character: char) -> bool {
    if character == '\t' {
        return true;
    }
    if character.is_control() || matches!(character, '\r' | '\n' | '\u{2028}' | '\u{2029}') {
        return false;
    }
    !matches!(
        character,
        '*' | '_' | '~' | '`' | '[' | ']' | '<' | '&' | '\\' | '|' | '=' | '!' | '#'
    )
}

/// Innermost block construct visible at the start of a row.
fn content_block_prefix(text: &str) -> RowKind {
    let mut rest = text.trim_start_matches([' ', '\t']);
    let mut innermost = RowKind::Paragraph;
    loop {
        if let Some(after) = rest.strip_prefix('>') {
            innermost = RowKind::BlockQuote;
            rest = after.trim_start_matches([' ', '\t']);
            continue;
        }
        if let Some((kind, after)) = strip_list_prefix(rest) {
            innermost = kind;
            rest = after.trim_start_matches([' ', '\t']);
            continue;
        }
        break;
    }
    if let Some(level) = atx_heading_level(rest) {
        return RowKind::Heading(level);
    }
    if rest.starts_with("```") || rest.starts_with("~~~") {
        return RowKind::CodeBlock;
    }
    if is_thematic_break(rest) {
        return RowKind::Rule;
    }
    if rest.starts_with('|') {
        return RowKind::Table;
    }
    if rest.starts_with('<') && starts_html_block(rest) {
        return RowKind::RawHtml;
    }
    innermost
}

/// Whether a line beginning with `<` starts an HTML *block*.
///
/// This is only a layout recovery hint: the Markdown model already owns the
/// real block ranges. Using it keeps inline HTML at the start of a paragraph
/// (`<span>x</span>`) from turning the whole line into a literal HTML row.
/// The tag list mirrors CommonMark HTML block types 1 and 6.
fn starts_html_block(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('<') else {
        return false;
    };
    if rest.starts_with('!') || rest.starts_with('?') {
        return true;
    }
    let name: String = rest
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    matches!(
        name.as_str(),
        "address"
            | "article"
            | "aside"
            | "base"
            | "basefont"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "col"
            | "colgroup"
            | "dd"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "frame"
            | "frameset"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "header"
            | "hr"
            | "html"
            | "iframe"
            | "legend"
            | "li"
            | "link"
            | "main"
            | "menu"
            | "menuitem"
            | "nav"
            | "noframes"
            | "ol"
            | "optgroup"
            | "option"
            | "p"
            | "param"
            | "pre"
            | "script"
            | "search"
            | "section"
            | "style"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "textarea"
            | "tfoot"
            | "th"
            | "thead"
            | "title"
            | "tr"
            | "track"
            | "ul"
    )
}

fn strip_list_prefix(text: &str) -> Option<(RowKind, &str)> {
    let bytes = text.as_bytes();
    match bytes.first().copied()? {
        b'-' | b'+' | b'*' => {
            let after = text.get(1..)?;
            if after.is_empty() {
                return Some((RowKind::List, after));
            }
            let rest = after.strip_prefix([' ', '\t'])?;
            Some((RowKind::List, rest))
        }
        byte if byte.is_ascii_digit() => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if !(1..=9).contains(&digits) {
                return None;
            }
            let marker = bytes.get(digits).copied()?;
            if marker != b'.' && marker != b')' {
                return None;
            }
            let after = text.get(digits + 1..)?;
            if after.is_empty() {
                return Some((RowKind::List, after));
            }
            let rest = after.strip_prefix([' ', '\t'])?;
            Some((RowKind::List, rest))
        }
        _ => None,
    }
}

fn atx_heading_level(text: &str) -> Option<u8> {
    let hashes = text.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = text.get(hashes..)?;
    if rest.is_empty() || rest.starts_with([' ', '\t']) {
        Some(hashes as u8)
    } else {
        None
    }
}

fn is_thematic_break(text: &str) -> bool {
    let trimmed = text.trim_end_matches([' ', '\t']);
    let mut characters = trimmed.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut count = 1usize;
    for character in characters {
        if character == first {
            count += 1;
        } else if !matches!(character, ' ' | '\t') {
            return false;
        }
    }
    count >= 3
}

/// Characters that can participate in inline Markdown syntax.
///
/// A local edit only keeps the old span styles when it cannot change how these
/// delimiters pair. This covers emphasis, strikethrough, inline code, links,
/// images, escapes and raw inline HTML; block prefixes (including table pipes)
/// are checked separately by [`block_prefix_changed`].
fn is_inline_syntax_char(character: char) -> bool {
    matches!(
        character,
        '*' | '_' | '~' | '`' | '[' | ']' | '(' | ')' | '<' | '>' | '&' | '\\' | '!'
    )
}

/// Whether an in-place edit can change inline Markdown parsing.
///
/// Deleting or inserting an ordinary word inside a paragraph keeps every
/// delimiter pair unchanged, so the local layout path stays valid. Editing a
/// character adjacent to a delimiter, deleting a delimiter (for example the
/// space that made `*foo *` literal), or changing the inner edge of an
/// emphasis run can turn emphasis on or off. Those edits must return `None` so
/// the caller re-parses the document; otherwise a deleted space can leave the
/// old plain spans painted and italic never appears.
fn inline_edit_needs_reparse(
    row: &Row,
    local: &Range<usize>,
    replacement: &str,
    new_text: &str,
) -> bool {
    // Code-block and raw-HTML content is literal; fenced markers are already
    // protected by the marker-span checks in `plan_*_spans`, and HTML tag
    // characters must not force a full parse on every keystroke.
    if matches!(row.kind, RowKind::CodeBlock | RowKind::RawHtml) {
        return false;
    }
    let syntax = |text: &str| text.chars().any(is_inline_syntax_char);
    let old_text = row.text.as_str();
    if !syntax(old_text) && !syntax(new_text) {
        return false;
    }
    let Some(removed) = old_text.get(local.clone()) else {
        return true;
    };
    if syntax(removed) || syntax(replacement) {
        return true;
    }

    let before = old_text
        .get(..local.start)
        .and_then(|text| text.chars().next_back());
    let after = old_text
        .get(local.end..)
        .and_then(|text| text.chars().next());
    let inserted_end = local.start + replacement.len();
    let new_before = new_text
        .get(..local.start)
        .and_then(|text| text.chars().next_back());
    let new_after = new_text
        .get(inserted_end..)
        .and_then(|text| text.chars().next());
    let adjacent_syntax = [before, after, new_before, new_after]
        .into_iter()
        .flatten()
        .any(is_inline_syntax_char);

    // A run boundary adjacent to its own marker is safe when the run keeps a
    // non-whitespace inner edge. Adjacency to a literal delimiter inside the
    // run still needs the parser.
    if let Some(index) = row.spans.iter().position(|span| {
        !span.marker && span.range.start <= local.start && local.end <= span.range.end
    }) {
        let span = &row.spans[index];
        let styled = span.bold || span.italic || span.strikethrough || span.code || span.link;
        let touches_start = local.start == span.range.start;
        let touches_end = local.end == span.range.end;
        // Delimiters on the touched run boundary are the markers of this very
        // span; they stay paired as long as the inner edge remains valid.
        // A delimiter adjacent to an edit inside the span is a literal piece
        // of text and still needs the parser.
        let internal_adjacency = ((before.is_some_and(is_inline_syntax_char)
            || new_before.is_some_and(is_inline_syntax_char))
            && !touches_start)
            || ((after.is_some_and(is_inline_syntax_char)
                || new_after.is_some_and(is_inline_syntax_char))
                && !touches_end);
        if styled && !internal_adjacency {
            if !touches_start && !touches_end {
                return false;
            }
            let new_end = span
                .range
                .end
                .saturating_add(replacement.len())
                .saturating_sub(removed.len());
            let Some(new_span) = new_text.get(span.range.start..new_end) else {
                return true;
            };
            if new_span.is_empty() {
                return true;
            }
            // `*`, `_`, `~` cannot keep emphasis when their inner edge becomes
            // whitespace. Code spans and link labels allow edge spaces.
            if span.bold || span.italic || span.strikethrough {
                if touches_start && new_span.chars().next().is_some_and(char::is_whitespace) {
                    return true;
                }
                if touches_end
                    && new_span
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace)
                {
                    return true;
                }
            }
            return false;
        }
    }

    adjacent_syntax
}

/// Reject edits that would change the row's Markdown block prefix.
fn block_prefix_changed(old_text: &str, new_text: &str, old_kind: RowKind) -> bool {
    // Code-block content is literal; only fenced markers matter, and those are
    // protected by the marker-span checks in `plan_*_spans`.
    if old_kind == RowKind::CodeBlock {
        return false;
    }

    let old_prefix = content_block_prefix(old_text);
    let new_prefix = content_block_prefix(new_text);
    if old_prefix != new_prefix {
        return true;
    }
    if !prefix_matches_row(old_kind, new_prefix) {
        return true;
    }
    // A line that becomes only '-'/'=' can retitle the previous paragraph as
    // a Setext heading even though this row's prefix still looks like text.
    if is_setext_underline(new_text) && !is_setext_underline(old_text) {
        return true;
    }
    let old_indent = old_text.len() - old_text.trim_start_matches([' ', '\t']).len();
    let new_indent = new_text.len() - new_text.trim_start_matches([' ', '\t']).len();
    if old_indent != new_indent {
        return true;
    }
    // An ordered list marker can interrupt a paragraph only while its item is
    // non-blank; emptying or filling the item can merge/split blocks even
    // though the line prefix still looks like the same list marker.
    if matches!(old_prefix, RowKind::List)
        && list_item_content_blank(old_text) != list_item_content_blank(new_text)
    {
        return true;
    }
    false
}

/// Whether the innermost list item body of a line is blank.
fn list_item_content_blank(text: &str) -> Option<bool> {
    let mut rest = text.trim_start_matches([' ', '\t']);
    let mut innermost = None;
    loop {
        if let Some(after) = rest.strip_prefix('>') {
            rest = after.trim_start_matches([' ', '\t']);
            continue;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            innermost = Some(after);
            rest = after.trim_start_matches([' ', '\t']);
            continue;
        }
        break;
    }
    innermost.map(|after| after.trim().is_empty())
}

fn prefix_matches_row(old_kind: RowKind, prefix: RowKind) -> bool {
    match (old_kind, prefix) {
        (RowKind::Paragraph, RowKind::Paragraph) => true,
        // A paragraph that starts with an incomplete table pipe keeps the
        // same prefix while ordinary text is appended. There is no grid yet,
        // so editing it cannot change table structure.
        (RowKind::Paragraph, RowKind::Table) => true,
        // Setext heading content and heading text after quote/list prefixes do
        // not start with `#`, but they are still Heading rows.
        (RowKind::Heading(_), RowKind::Paragraph) => true,
        (RowKind::Heading(a), RowKind::Heading(b)) => a == b,
        (RowKind::List | RowKind::ListItem, RowKind::List) => true,
        (RowKind::BlockQuote, RowKind::BlockQuote) => true,
        (RowKind::Rule, RowKind::Rule) => true,
        (RowKind::Table, RowKind::Table) => true,
        (RowKind::Image, RowKind::Image) => true,
        (RowKind::RawHtml, RowKind::RawHtml) => true,
        // A definition's source prefix is ordinary text (`[label]: url`), so
        // typing in it keeps the row kind until the next full rebuild.
        (RowKind::ReferenceDefinition, RowKind::ReferenceDefinition | RowKind::Paragraph) => true,
        // A footnote definition body starts with plain prose after the hidden
        // marker, so the line's textual prefix stays Paragraph.
        (RowKind::FootnoteDefinition, RowKind::Paragraph | RowKind::FootnoteDefinition) => true,
        _ => false,
    }
}

/// Spans for inserting into an empty inline style placeholder.
///
/// An empty toolbar toggle inserts `****`, `~~~~`, `**` or `` `` `` and leaves
/// the caret between the two marker groups. The generic local-edit path treats
/// the marker-only row as structural, so IME preedit would fall back to the
/// overlay and cover the closing markers. Splitting the marker run around the
/// inserted text keeps the preview inline; the controller document still only
/// changes on commit.
fn empty_marker_pair_insert(
    row: &Row,
    range: &Range<usize>,
    replacement: &str,
) -> Option<Box<[StyleSpan]>> {
    if !range.is_empty() || replacement.is_empty() {
        return None;
    }
    let at = range.start;
    if at == 0 || at >= row.text.len() {
        return None;
    }

    // General case: the toggle inserted an inline marker run at the caret in
    // the middle of a line, after a heading prefix, or inside a list/quote
    // row. Split the enclosing run around the composition text without
    // requiring the placeholder to be the whole line.
    let previous = row.text[..at].chars().next_back()?;
    let next = row.text[at..].chars().next()?;
    if previous == next && matches!(previous, '*' | '_' | '~' | '`') {
        let left_len: usize = row.text[..at]
            .chars()
            .rev()
            .take_while(|character| *character == previous)
            .map(char::len_utf8)
            .sum();
        let right_len: usize = row.text[at..]
            .chars()
            .take_while(|character| *character == previous)
            .map(char::len_utf8)
            .sum();
        if left_len > 0 && left_len == right_len {
            let run_start = at - left_len;
            let run_end = at + right_len;
            if let Some(index) = row
                .spans
                .iter()
                .position(|span| span.range.start <= run_start && run_end <= span.range.end)
            {
                let span = &row.spans[index];
                let whole_marker_row = row.spans.len() == 1
                    && span.marker
                    && span.range.start == 0
                    && span.range.end == row.text.len();
                let allowed = if span.marker {
                    // A marker-only row may be a fence/rule placeholder, but a
                    // marker span with trailing non-marker content is a real
                    // closing run and must not be split.
                    whole_marker_row && run_end == span.range.end
                } else {
                    true
                };
                if allowed {
                    let mut inserted = StyleSpan {
                        range: at..at + replacement.len(),
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        code: false,
                        link: false,
                        footnote: false,
                        footnote_number: None,
                        url: None,
                        marker: false,

                        image: None,
                    };
                    match previous {
                        '*' | '_' => {
                            if left_len >= 2 {
                                inserted.bold = true;
                            } else {
                                inserted.italic = true;
                            }
                        }
                        '~' => {
                            if left_len >= 2 {
                                inserted.strikethrough = true;
                            }
                        }
                        '`' => inserted.code = true,
                        _ => {}
                    }
                    if inserted.bold || inserted.italic || inserted.strikethrough || inserted.code {
                        let mut spans: Vec<StyleSpan> = Vec::with_capacity(row.spans.len() + 2);
                        for (span_index, span) in row.spans.iter().enumerate() {
                            if span_index != index {
                                if span.range.start >= run_end {
                                    let mut shifted = span.clone();
                                    shifted.range.start += replacement.len();
                                    shifted.range.end += replacement.len();
                                    spans.push(shifted);
                                } else {
                                    spans.push(span.clone());
                                }
                                continue;
                            }
                            if span.range.start < run_start {
                                let mut prefix = span.clone();
                                prefix.range.end = run_start;
                                spans.push(prefix);
                            }
                            spans.push(marker_span(run_start..at));
                            spans.push(inserted.clone());
                            let closing_start = at + replacement.len();
                            let closing_end = run_end + replacement.len();
                            spans.push(marker_span(closing_start..closing_end));
                            if run_end < span.range.end {
                                let mut suffix = span.clone();
                                suffix.range.start = closing_end;
                                suffix.range.end = span.range.end + replacement.len();
                                spans.push(suffix);
                            }
                        }
                        merge_spans(&mut spans);
                        return Some(spans.into_boxed_slice());
                    }
                }
            }
        }
    }

    // Whole-line empty marker pairs such as `~~~~`, `****`, `**`, `` `` `` or
    // a manually spaced `~~ ~~`.
    if row.spans.len() != 1 {
        return None;
    }
    let span = &row.spans[0];
    if span.range.start != 0 || span.range.end != row.text.len() {
        return None;
    }
    if at >= span.range.end {
        return None;
    }
    let marker_text = row.text.get(span.range.clone())?;
    let first = marker_text.chars().next()?;
    if !matches!(first, '*' | '_' | '~' | '`') {
        return None;
    }
    let open_len = marker_text
        .char_indices()
        .take_while(|(_, character)| *character == first)
        .last()
        .map_or(0, |(index, character)| index + character.len_utf8());
    let close_len = marker_text
        .char_indices()
        .rev()
        .take_while(|(_, character)| *character == first)
        .last()
        .map_or(0, |(index, _)| marker_text.len() - index);
    if open_len == 0 || close_len == 0 {
        return None;
    }
    let style_len = if open_len == marker_text.len() {
        // A bare placeholder such as `****` or `~~~~`: both runs cover the
        // whole text, so split it into equal halves around the caret.
        let before = at - span.range.start;
        if before == 0 || before != span.range.end - at {
            return None;
        }
        before
    } else {
        // A manually spaced empty pair such as `~~ ~~`: only the middle
        // whitespace may receive the composition.
        let middle_start = span.range.start + open_len;
        let middle_end = span.range.end.saturating_sub(close_len);
        if middle_start > middle_end
            || at < middle_start
            || at > middle_end
            || row
                .text
                .get(middle_start..middle_end)
                .is_none_or(|middle| !middle.chars().all(char::is_whitespace))
        {
            return None;
        }
        open_len
    };
    let mut inserted = StyleSpan {
        range: at..at + replacement.len(),
        bold: false,
        italic: false,
        strikethrough: false,
        code: false,
        link: false,
        footnote: false,
        footnote_number: None,
        url: None,
        marker: false,

        image: None,
    };
    match first {
        '*' | '_' => {
            if style_len >= 2 {
                inserted.bold = true;
            } else {
                inserted.italic = true;
            }
        }
        '~' => {
            if style_len < 2 {
                return None;
            }
            inserted.strikethrough = true;
        }
        '`' => inserted.code = true,
        _ => return None,
    }
    Some(
        vec![
            marker_span(span.range.start..at),
            inserted,
            marker_span(at + replacement.len()..span.range.end + replacement.len()),
        ]
        .into_boxed_slice(),
    )
}

/// Reverse of [`empty_marker_pair_insert`]: removing the only text run from a
/// three-span marker/text/marker row collapses it back to one marker run.
fn empty_marker_pair_removal(row: &Row, range: &Range<usize>) -> Option<Box<[StyleSpan]>> {
    if range.is_empty() || row.spans.len() != 3 {
        return None;
    }
    let [open, text, close] = row.spans.as_ref() else {
        return None;
    };
    if !open.marker || text.marker || !close.marker {
        return None;
    }
    if open.range.start != 0 || close.range.end != row.text.len() {
        return None;
    }
    if range.start != text.range.start || range.end != text.range.end {
        return None;
    }
    let open_text = row.text.get(open.range.clone())?;
    let close_text = row.text.get(close.range.clone())?;
    let first = open_text.chars().next()?;
    if !matches!(first, '*' | '_' | '~' | '`')
        || !open_text.chars().all(|character| character == first)
        || !close_text.chars().all(|character| character == first)
    {
        return None;
    }
    let len = open.range.len() + close.range.len();
    Some(vec![marker_span(0..len)].into_boxed_slice())
}

/// One unstyled span covering `text`, or an empty slice.
fn plain_spans(text: &str) -> Box<[StyleSpan]> {
    if text.is_empty() {
        return Box::new([]);
    }
    vec![StyleSpan {
        range: 0..text.len(),
        bold: false,
        italic: false,
        strikethrough: false,
        code: false,
        link: false,
        footnote: false,
        footnote_number: None,
        url: None,
        marker: false,

        image: None,
    }]
    .into_boxed_slice()
}

/// Whether the row is one plain paragraph span covering its complete text.
fn single_plain_span_covers(row: &Row) -> bool {
    row.kind == RowKind::Paragraph
        && row.spans.len() == 1
        && row.spans[0].range == (0..row.text.len())
        && !row.spans[0].marker
        && !row.spans[0].bold
        && !row.spans[0].italic
        && !row.spans[0].strikethrough
        && !row.spans[0].code
        && !row.spans[0].link
        && row.spans[0].url.is_none()
}

/// Update spans for a replacement fully contained in one non-marker run.
///
/// The inserted text inherits that run's style, matching a full rebuild for
/// selections that stay inside emphasis, code or link text.
fn plan_replace_spans(
    spans: &[StyleSpan],
    range: Range<usize>,
    len: usize,
) -> Option<Box<[StyleSpan]>> {
    if range.is_empty() || len == 0 {
        return None;
    }
    let index = spans.iter().position(|span| {
        !span.marker && span.range.start <= range.start && range.end <= span.range.end
    })?;
    let span = spans[index].clone();
    let removed = range.end - range.start;
    let delta = len as isize - removed as isize;
    let mut next = spans[..index].to_vec();
    if span.range.start < range.start {
        let mut before = span.clone();
        before.range.end = range.start;
        next.push(before);
    }
    let mut inserted = span.clone();
    inserted.range = range.start..range.start + len;
    next.push(inserted);
    if range.end < span.range.end {
        let mut after = span;
        after.range = range.start + len..(after.range.end as isize + delta) as usize;
        next.push(after);
    }
    for later in &spans[index + 1..] {
        let mut later = later.clone();
        later.range.start = (later.range.start as isize + delta).max(0) as usize;
        later.range.end = (later.range.end as isize + delta).max(0) as usize;
        next.push(later);
    }
    merge_spans(&mut next);
    Some(next.into_boxed_slice())
}

/// Update spans for a plain-text insertion at a row-local byte offset.
/// Keep a plain insert/delete inside a hidden reference-definition suffix on
/// the incremental edit path.
///
/// The suffix (`]: destination "title"`) is a marker span so the inactive row
/// collapses to `[label]`. [`plan_insert_spans`] and [`plan_delete_spans`]
/// reject marker interiors because normal markers are structural syntax; this
/// branch treats the suffix as editable prose. Edits that would touch the
/// leading `]:` or the whole suffix still fall back to a full parse.
fn plan_definition_marker_edit(
    spans: &[StyleSpan],
    local: Range<usize>,
    replacement_len: usize,
) -> Option<Box<[StyleSpan]>> {
    // Only the trailing `]: destination` marker is editable prose. The leading
    // marker (container prefix + `[`) must keep its structural rules.
    let index = spans.len().checked_sub(1)?;
    let span = &spans[index];
    if !span.marker || span.range.start >= local.start || local.end > span.range.end {
        return None;
    }
    if index > 0 && spans[index - 1].marker {
        return None;
    }
    let removed = local.end.saturating_sub(local.start);
    let delta = replacement_len as isize - removed as isize;
    let new_end = (span.range.end as isize + delta).max(span.range.start as isize) as usize;
    let mut out = spans.to_vec();
    out[index].range.end = new_end;
    for later in &mut out[index + 1..] {
        later.range.start = later.range.start.saturating_add_signed(delta);
        later.range.end = later.range.end.saturating_add_signed(delta);
    }
    Some(out.into_boxed_slice())
}

fn plan_insert_spans(spans: &[StyleSpan], at: usize, len: usize) -> Option<Box<[StyleSpan]>> {
    if len == 0 {
        return None;
    }
    let mut spans = spans.to_vec();

    if let Some(index) = spans
        .iter()
        .position(|span| span.range.start < at && at < span.range.end)
    {
        if spans[index].marker {
            return None;
        }
        spans[index].range.end += len;
        for span in &mut spans[index + 1..] {
            span.range.start += len;
            span.range.end += len;
        }
        merge_spans(&mut spans);
        return Some(spans.into_boxed_slice());
    }

    // Inserting at the end of a styled run, directly before its closing
    // marker, extends that run. This is the common IME position just before
    // `~~`, `**`, a closing backtick or `](...)`; rejecting it would fall back
    // to the overlay and cover the marker. The closing marker only moves
    // right, so pairing is unchanged.
    let run_end = spans.iter().enumerate().position(|(index, span)| {
        !span.marker
            && span.range.end == at
            && spans
                .get(index + 1)
                .is_none_or(|next| next.marker && next.range.start == at)
    });
    if let Some(index) = run_end {
        spans[index].range.end += len;
        for later in &mut spans[index + 1..] {
            later.range.start += len;
            later.range.end += len;
        }
        merge_spans(&mut spans);
        return Some(spans.into_boxed_slice());
    }

    // Inserting before a marker would move that marker away from the line
    // prefix it belongs to. Inserting after a marker (for example after `# `
    // or `- `) inherits the following text span instead.
    if spans
        .iter()
        .any(|span| span.marker && span.range.start == at)
    {
        return None;
    }
    let style = spans
        .iter()
        .find(|span| span.range.start >= at && !span.marker)
        .or_else(|| spans.last().filter(|span| !span.marker))
        .cloned()
        .or_else(|| {
            // Typing at the end of a marker-only line starts a new plain run:
            // an empty footnote definition (`[^a]:`) must accept its first
            // body character without a full-document rebuild. Empty headings
            // and other structural markers are rejected before this point.
            spans
                .last()
                .filter(|span| span.marker && span.range.end == at)
                .map(|_| StyleSpan {
                    range: at..at,
                    bold: false,
                    italic: false,
                    strikethrough: false,
                    code: false,
                    link: false,
                    footnote: false,
                    footnote_number: None,
                    url: None,
                    marker: false,

                    image: None,
                })
        })?;

    for span in &mut spans {
        if span.range.start >= at {
            span.range.start += len;
            span.range.end += len;
        }
    }
    let mut inserted = style;
    inserted.range = at..at + len;
    inserted.marker = false;
    spans.push(inserted);
    spans.sort_by_key(|span| span.range.start);
    merge_spans(&mut spans);
    Some(spans.into_boxed_slice())
}

/// Temporary preview insertion next to inline Markdown markers.
///
/// Real edits adjacent to or inside syntax markers must return `None` so the
/// parser can re-pair delimiters. An IME composition is temporary and is
/// reversed before commit, so it only needs a valid, reversible span layout:
/// inserting a plain run directly before a marker or extending the marker
/// over the composition keeps the following text shifted instead of falling
/// back to the overlay that covers it. A parsed block-prefix change still
/// falls back, and inserting before a block-prefix marker is rejected so the
/// active row's prefix layout stays intact.
fn plan_preedit_insert_spans(row: &Row, at: usize, len: usize) -> Option<Box<[StyleSpan]>> {
    if len == 0 {
        return None;
    }
    if let Some(spans) = plan_insert_spans(&row.spans, at, len) {
        return Some(spans);
    }
    let block_prefix = block_prefix_span_index(row);
    let mut next: Vec<StyleSpan> = Vec::with_capacity(row.spans.len() + 1);
    let mut inserted = false;
    for (index, span) in row.spans.iter().enumerate() {
        if !inserted && span.marker && span.range.start < at && at < span.range.end {
            let mut extended = span.clone();
            extended.range.end += len;
            next.push(extended);
            inserted = true;
            continue;
        }
        if !inserted && span.marker && span.range.start == at {
            if Some(index) == block_prefix {
                return None;
            }
            next.push(preedit_plain_span(at..at + len));
            let mut shifted = span.clone();
            shifted.range.start += len;
            shifted.range.end += len;
            next.push(shifted);
            inserted = true;
            continue;
        }
        if inserted {
            let mut shifted = span.clone();
            shifted.range.start += len;
            shifted.range.end += len;
            next.push(shifted);
        } else {
            next.push(span.clone());
        }
    }
    if !inserted {
        return None;
    }
    Some(next.into_boxed_slice())
}

/// Temporary preview replacement inside one Markdown marker.
///
/// Candidate changes replace the composition text in place; when that text was
/// folded into an adjacent marker span, keeping it there avoids dropping the
/// inline preview mid-composition.
fn plan_preedit_replace_spans(
    spans: &[StyleSpan],
    range: Range<usize>,
    len: usize,
) -> Option<Box<[StyleSpan]>> {
    if let Some(spans) = plan_replace_spans(spans, range.clone(), len) {
        return Some(spans);
    }
    if range.is_empty() || len == 0 {
        return None;
    }
    let index = spans.iter().position(|span| {
        span.marker && span.range.start < range.start && range.end < span.range.end
    })?;
    let removed = range.end - range.start;
    let delta = len as isize - removed as isize;
    let mut next = spans.to_vec();
    next[index].range.end = (next[index].range.end as isize + delta) as usize;
    for span in &mut next[index + 1..] {
        span.range.start = span.range.start.saturating_add_signed(delta);
        span.range.end = span.range.end.saturating_add_signed(delta);
    }
    Some(next.into_boxed_slice())
}

fn preedit_plain_span(range: Range<usize>) -> StyleSpan {
    StyleSpan {
        range,
        bold: false,
        italic: false,
        strikethrough: false,
        code: false,
        link: false,
        footnote: false,
        footnote_number: None,
        url: None,
        marker: false,
        image: None,
    }
}

/// Reverse a temporary preview insertion, including a standalone run before a
/// marker or composition text folded into a marker span.
fn plan_preedit_delete_spans(spans: &[StyleSpan], range: Range<usize>) -> Option<Box<[StyleSpan]>> {
    if let Some(spans) = plan_delete_spans(spans, range.clone()) {
        return Some(spans);
    }
    if range.is_empty() {
        return None;
    }
    let removed = range.end - range.start;
    if let Some(index) = spans.iter().position(|span| {
        span.marker && span.range.start < range.start && range.end < span.range.end
    }) {
        let mut next = spans.to_vec();
        next[index].range.end -= removed;
        for span in &mut next[index + 1..] {
            span.range.start -= removed;
            span.range.end -= removed;
        }
        return Some(next.into_boxed_slice());
    }
    if spans
        .iter()
        .any(|span| span.marker && span.range.start < range.end && range.start < span.range.end)
    {
        return None;
    }
    let index = spans
        .iter()
        .position(|span| !span.marker && span.range == range)?;
    let mut next = spans.to_vec();
    next.remove(index);
    for span in &mut next[index..] {
        span.range.start -= removed;
        span.range.end -= removed;
    }
    Some(next.into_boxed_slice())
}

/// Update spans for a plain-text deletion inside one non-marker span.
fn plan_delete_spans(spans: &[StyleSpan], range: Range<usize>) -> Option<Box<[StyleSpan]>> {
    if range.is_empty() {
        return None;
    }
    if spans
        .iter()
        .any(|span| span.marker && span.range.start < range.end && range.start < span.range.end)
    {
        return None;
    }
    let index = spans.iter().position(|span| {
        !span.marker && span.range.start <= range.start && range.end <= span.range.end
    })?;
    if range.start == spans[index].range.start && range.end == spans[index].range.end {
        return None;
    }
    let removed = range.end - range.start;
    let mut spans = spans.to_vec();
    spans[index].range.end -= removed;
    for span in &mut spans[index + 1..] {
        span.range.start -= removed;
        span.range.end -= removed;
    }
    merge_spans(&mut spans);
    Some(spans.into_boxed_slice())
}

fn merge_spans(spans: &mut Vec<StyleSpan>) {
    let mut merged: Vec<StyleSpan> = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        if span.range.start >= span.range.end {
            continue;
        }
        if let Some(last) = merged.last_mut()
            && last.range.end == span.range.start
            && last.same_style(&span)
        {
            last.range.end = span.range.end;
        } else {
            merged.push(span);
        }
    }
    *spans = merged;
}

fn spans_cover_text(spans: &[StyleSpan], text_len: usize) -> bool {
    let mut cursor = 0usize;
    for span in spans {
        if span.range.start != cursor || span.range.end < span.range.start {
            return false;
        }
        cursor = span.range.end;
    }
    cursor == text_len
}

fn push_readonly_range(ranges: &mut Vec<Range<usize>>, range: Range<usize>) {
    if range.start >= range.end {
        return;
    }
    if let Some(last) = ranges.last_mut()
        && last.end >= range.start
    {
        last.end = last.end.max(range.end);
    } else {
        ranges.push(range);
    }
}

/// Right edge of a row's rendered content, including table action controls.
fn row_right_edge(row: &Row, right_padding: f32) -> f32 {
    if let Some(info) = row.table.as_ref() {
        row.content_x + info.total_width + TABLE_ACTION_WIDTH + right_padding
    } else if row.image.is_some() {
        // The image is fitted to the viewport width, so the hidden Markdown
        // destination must not create a horizontal scrollbar or huge content
        // width in no-wrap mode.
        row.content_x + right_padding
    } else {
        row.content_x + row.text_width() + right_padding
    }
}

/// Measure natural column widths for one table.
///
/// Each cell contributes its raw Markdown advance plus symmetric padding; the
/// column takes the widest cell. Measuring raw text keeps the active cell's
/// revealed markers from clipping, and rendered cell text is never wrapped, so
/// the table can exceed the writing column and use horizontal scrolling.
fn measure_table_widths(
    grid: &TableGrid,
    font_scale: f32,
    metrics: FontMetrics,
) -> (Arc<[f32]>, f32) {
    let (font_size, _) = row_metrics(RowKind::Table);
    let char_width = font_size * font_scale * metrics.cell;
    let padding = TABLE_CELL_PADDING_X * 2.0;
    let mut widths = vec![TABLE_MIN_COLUMN_WIDTH * font_scale; grid.column_count];
    for row in &grid.rows {
        for (column, cell) in row.cells.iter().enumerate() {
            if column >= widths.len() {
                continue;
            }
            let width = columns_of(&cell.raw_text, &metrics) * char_width + padding;
            widths[column] = widths[column].max(width);
        }
    }
    let total = widths.iter().sum();
    (Arc::from(widths), total)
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
        RowKind::Table => (14.0, 30.0),
        RowKind::Image | RowKind::FrontMatter | RowKind::ReferenceDefinition => (13.0, 20.0),
        RowKind::Rule => (12.0, 18.0),
        // Raw HTML is literal prose: same metrics as a paragraph so it does
        // not read as a code card.
        RowKind::Paragraph
        | RowKind::List
        | RowKind::ListItem
        | RowKind::BlockQuote
        | RowKind::RawHtml
        | RowKind::FootnoteDefinition
        | RowKind::Blank => (14.0, 21.0),
    }
}

fn style_line(
    text: &str,
    kind: RowKind,
    readonly: bool,
    line_start: usize,
    runs: &[LayoutInline],
    container_prefix_len: usize,
    indented_code: bool,
) -> Box<[StyleSpan]> {
    if text.is_empty() {
        return Box::new([]);
    }
    let container_prefix_len = container_prefix_len.min(text.len());
    let container_prefix_len = if text.is_char_boundary(container_prefix_len) {
        container_prefix_len
    } else {
        0
    };
    if readonly {
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: false,

            image: None,
        }]
        .into_boxed_slice();
    }
    if kind == RowKind::RawHtml {
        // Raw HTML is plain editable text: no tag parsing, no hidden marker
        // bytes. It has no inline runs, so leaving it to the generic path
        // would hide every byte as an unmatched Markdown marker.
        let plain = |range: Range<usize>| StyleSpan {
            range,
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: false,

            image: None,
        };
        if container_prefix_len > 0 && container_prefix_len < text.len() {
            return vec![
                marker_span(0..container_prefix_len),
                plain(container_prefix_len..text.len()),
            ]
            .into_boxed_slice();
        }
        if container_prefix_len == text.len() && container_prefix_len > 0 {
            return vec![marker_span(0..container_prefix_len)].into_boxed_slice();
        }
        return vec![plain(0..text.len())].into_boxed_slice();
    }
    if kind == RowKind::CodeBlock {
        let marker = !indented_code
            && (text.trim_start().starts_with("```") || text.trim_start().starts_with("~~~"));
        let code = |range: Range<usize>| StyleSpan {
            range,
            bold: false,
            italic: false,
            strikethrough: false,
            code: true,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: false,

            image: None,
        };
        if marker {
            // Fence rows stay one hidden marker span; the caret row reveals
            // the complete source fence.
            return vec![StyleSpan {
                range: 0..text.len(),
                bold: false,
                italic: false,
                strikethrough: false,
                code: true,
                link: false,
                footnote: false,
                footnote_number: None,
                url: None,
                marker: true,

                image: None,
            }]
            .into_boxed_slice();
        }
        let prefix_len = if indented_code {
            indented_code_prefix_len(text, container_prefix_len)
        } else {
            container_prefix_len
        };
        if prefix_len > 0 {
            if prefix_len >= text.len() {
                return vec![marker_span(0..text.len())].into_boxed_slice();
            }
            return vec![marker_span(0..prefix_len), code(prefix_len..text.len())]
                .into_boxed_slice();
        }
        return vec![code(0..text.len())].into_boxed_slice();
    }
    if kind == RowKind::Rule {
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: true,

            image: None,
        }]
        .into_boxed_slice();
    }

    let prefix_end = container_prefix_len
        + block_prefix_end(text.get(container_prefix_len..).unwrap_or_default());
    // The common inactive-line case is one parser run covering the whole
    // source line (plain prose, headings, list items). Building that span
    // directly avoids a per-character loop and a growing Vec for every line
    // in a large document.
    let line_end = line_start + text.len();
    if let [run] = runs
        && container_prefix_len == 0
        && run.range.start <= line_start
        && run.range.end >= line_end
        && !run.code
        && (run.image.is_none() || kind == RowKind::Image)
    {
        let spans = vec![StyleSpan {
            range: 0..text.len(),
            bold: run.bold,
            italic: run.italic,
            strikethrough: run.strikethrough,
            code: false,
            link: run.link_syntax || run.footnote.is_some(),
            footnote: run.footnote.is_some(),
            footnote_number: run.footnote.as_ref().map(|footnote| footnote.number),
            url: run.link.clone(),
            marker: run.footnote.is_some() && kind != RowKind::Table,

            image: None,
        }];
        return spans.into_boxed_slice();
    }
    let mut run_index = runs.partition_point(|run| run.range.end <= line_start);
    let mut spans: Vec<StyleSpan> = Vec::new();
    let mut cursor = 0usize;
    // Walk by parser run and marker gaps instead of by character. A 1 MB
    // document has ~55k rows; the per-character loop was the dominant cost
    // of row construction even though most rows have only a few runs.
    while cursor < text.len() {
        let offset = line_start + cursor;
        while run_index < runs.len() && runs[run_index].range.end <= offset {
            run_index += 1;
        }
        let (next, mut style) = match runs.get(run_index).filter(|run| run.range.start <= offset) {
            Some(run) => {
                let inline_image = run.image.clone().filter(|_| {
                    kind != RowKind::Table
                        && kind != RowKind::Image
                        && run.range.start >= line_start
                        && run.range.end <= line_end
                        && !run.link_syntax
                        && run.link.is_none()
                        && !image_nested_in_link(text, line_start, run)
                });
                if let Some(image) = inline_image {
                    (
                        run.range.end.min(line_end),
                        StyleSpan {
                            range: 0..0,
                            bold: run.bold,
                            italic: run.italic,
                            strikethrough: run.strikethrough,
                            code: false,
                            link: false,
                            footnote: false,
                            footnote_number: None,
                            url: None,
                            marker: true,
                            image: Some(image),
                        },
                    )
                } else {
                    (
                        run.range.end.min(line_end),
                        StyleSpan {
                            range: 0..0,
                            bold: run.bold,
                            italic: run.italic,
                            strikethrough: run.strikethrough,
                            code: run.code,
                            link: run.link_syntax || run.footnote.is_some(),
                            footnote: run.footnote.is_some(),
                            footnote_number: run.footnote.as_ref().map(|footnote| footnote.number),
                            url: run.link.clone(),
                            marker: run.footnote.is_some() && kind != RowKind::Table,
                            image: None,
                        },
                    )
                }
            }
            None => {
                let mut next = runs
                    .get(run_index)
                    .map_or(line_end, |run| run.range.start.max(offset).min(line_end));
                // A marker gap that crosses the block-prefix boundary stays
                // split: the first inline marker after `- `, `# `, etc. must
                // remain its own reveal group.
                if cursor < prefix_end && next > line_start + prefix_end {
                    next = line_start + prefix_end;
                }
                (
                    next,
                    StyleSpan {
                        range: 0..0,
                        bold: false,
                        italic: false,
                        strikethrough: false,
                        code: false,
                        link: false,
                        footnote: false,
                        footnote_number: None,
                        url: None,
                        marker: true,
                        image: None,
                    },
                )
            }
        };
        let end = next.max(
            offset
                + text[offset - line_start..]
                    .chars()
                    .next()
                    .map_or(1, char::len_utf8),
        );
        style.range = cursor..end - line_start;
        if let Some(last) = spans.last_mut()
            && last.range.end == style.range.start
            && !(style.marker && style.range.start == prefix_end)
            && last.same_style(&style)
        {
            last.range.end = style.range.end;
        } else {
            spans.push(style);
        }
        cursor = end - line_start;
    }
    let mut spans = split_inline_code_markers(spans, text, kind);
    unmark_trailing_whitespace_markers(&mut spans, text);
    unmark_empty_heading_markers(&mut spans, text, kind);
    unmark_leading_indentation_markers(&mut spans, text, kind, container_prefix_len);
    if matches!(kind, RowKind::Heading(_))
        && container_prefix_len > 0
        && let Some(heading) = continuation_heading_prefix(text, container_prefix_len)
    {
        split_marker_range(&mut spans, heading);
    }
    spans.into_boxed_slice()
}

/// Opening ATX heading marker range after hidden list continuation indent.
fn continuation_heading_prefix(text: &str, container_prefix_len: usize) -> Option<Range<usize>> {
    let rest = text.get(container_prefix_len..)?;
    let indent = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if indent > 3 {
        return None;
    }
    let content = rest.get(indent..)?;
    let (_, len) = parse_heading_prefix(content)?;
    let start = container_prefix_len + indent;
    (len > 0 && start > 0).then_some(start..start + len)
}

/// Split one marker span around the revealable heading marker so leading
/// container/heading indentation stays hidden while `# ` can be shown alone.
fn split_marker_range(spans: &mut Vec<StyleSpan>, marker: Range<usize>) {
    if marker.start == 0 {
        return;
    }
    let Some(index) = spans.iter().position(|span| {
        span.marker && span.range.start <= marker.start && span.range.end >= marker.end
    }) else {
        return;
    };
    let span = spans[index].clone();
    let mut replacement = Vec::with_capacity(3);
    if span.range.start < marker.start {
        let mut indent = span.clone();
        indent.range.end = marker.start;
        replacement.push(indent);
    }
    let mut heading = span.clone();
    heading.range = marker.start..marker.end;
    replacement.push(heading);
    if span.range.end > marker.end {
        let mut after = span;
        after.range.start = marker.end;
        replacement.push(after);
    }
    spans.splice(index..=index, replacement);
}

/// Spans for one link reference definition line.
///
/// Only the label text stays visible (link colour plus the bridge underline
/// when the destination is openable); brackets, colon, destination and title
/// become hidden markers, so the row reads exactly like a link label. Moving
/// the caret onto the row reveals the full source for editing (see
/// [`visible_markers_for_caret`]). A container prefix (`> `, `- `) is part of
/// the leading marker so a definition inside a quote/list matches its
/// surroundings.
fn reference_definition_spans(
    text: &str,
    line_start: usize,
    definition: &ReferenceDefinition,
) -> Box<[StyleSpan]> {
    if text.is_empty() {
        return Box::new([]);
    }
    let target = super::markdown::classify_link(&definition.destination).map(Arc::new);
    let span = |range: Range<usize>, marker: bool| StyleSpan {
        range,
        bold: false,
        italic: false,
        strikethrough: false,
        code: false,
        link: !marker,
        footnote: false,
        footnote_number: None,
        url: if marker { None } else { target.clone() },
        marker,
        image: None,
    };
    let open = definition
        .range
        .start
        .saturating_sub(line_start)
        .min(text.len());
    // A title continued on the next line has no `]:` on this line; keep the
    // whole line visible so the title is not silently hidden.
    let Some(separator) = text
        .get(open..)
        .and_then(|rest| rest.find("]:"))
        .map(|index| open + index)
    else {
        return if open < text.len() {
            vec![span(open..text.len(), false)].into_boxed_slice()
        } else {
            Box::new([])
        };
    };
    let mut spans = Vec::with_capacity(3);
    // Container prefix and the opening `[` hide together.
    if separator > 0 {
        spans.push(span(0..open + 1, true));
    }
    if separator > open + 1 {
        spans.push(span(open + 1..separator, false));
    }
    if separator < text.len() {
        spans.push(span(separator..text.len(), true));
    }
    spans.into_boxed_slice()
}

/// Source range of an empty-label footnote definition.
///
/// `pulldown-cmark` requires a non-empty label, so `[^]: body` (and
/// `[^  ]: body`) parses as a link reference definition named `^`. While the
/// user edits a label this state is transient; the Wysiwyg keeps the line in
/// the footnote card so clearing a label does not turn it into a link.
///
/// The returned range covers the container prefix and `[^]:`, relative to the
/// row. Only definitions whose raw label is `^` plus whitespace qualify; a
/// normal link definition such as `[^a]: url` is always parsed as a GFM
/// footnote and never reaches this fallback.
fn empty_footnote_prefix(
    text: &str,
    line_start: usize,
    definition: &ReferenceDefinition,
) -> Option<Range<usize>> {
    let open = definition.range.start.checked_sub(line_start)?;
    let line = text.get(open..)?;
    let close = line.find("]:")?;
    let raw_label = line.get(1..close)?;
    let rest = raw_label.strip_prefix('^')?;
    if !rest.trim().is_empty() {
        return None;
    }
    let end = open.checked_add(close)?.checked_add(2)?;
    (end <= text.len()).then_some(0..end)
}

/// Spans for an empty-label footnote definition line.
///
/// The prefix (including any container prefix) hides as one marker; the text
/// after `]:` is shown as plain inline content because the parser produced no
/// runs while the label is empty.
fn empty_footnote_spans(text: &str, prefix: &Range<usize>) -> Box<[StyleSpan]> {
    let mut marker_end = prefix.end.min(text.len());
    if let Some(rest) = text.get(marker_end..) {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        marker_end += rest.len() - trimmed.len();
    }
    let mut spans = Vec::with_capacity(2);
    if marker_end > 0 {
        spans.push(marker_span(0..marker_end));
    }
    if marker_end < text.len() {
        spans.push(StyleSpan {
            range: marker_end..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: false,

            image: None,
        });
    }
    spans.into_boxed_slice()
}

/// Whether a row is an empty top-level ATX heading.
///
/// A line that contains only `#` (or an empty closing sequence such as
/// `## ##`) has no non-marker content. Quote/list prefixes are excluded: their
/// decorative bar/bullet would otherwise be painted together with the revealed
/// source prefix.
fn is_empty_atx_heading(text: &str, kind: RowKind) -> bool {
    if !matches!(kind, RowKind::Heading(_)) {
        return false;
    }
    if !text.trim_start_matches([' ', '\t']).starts_with('#') {
        return false;
    }
    let Some(rest) = text.get(block_prefix_end(text)..) else {
        return false;
    };
    rest.chars()
        .all(|character| matches!(character, '#' | ' ' | '\t'))
}

/// Keep an empty ATX heading's `#` markers visible on inactive rows.
///
/// Inactive Wysiwyg rows hide Markdown markers, so a line that contains only
/// `#` (or an empty closing sequence such as `## ##`) would paint nothing at
/// all. The source is the only content on that line, so reveal it just like an
/// unmatched footnote reference.
fn unmark_empty_heading_markers(spans: &mut [StyleSpan], text: &str, kind: RowKind) {
    if !is_empty_atx_heading(text, kind) {
        return;
    }
    for span in spans.iter_mut().filter(|span| span.marker) {
        span.marker = false;
    }
}

/// Leading indentation is content, not hidden syntax.
///
/// The Markdown parser starts a paragraph-like line's inline run after leading
/// whitespace, so `style_line` used to mark that whitespace as a syntax gap.
/// Hiding it made indentation typed or loaded at the start of a line invisible
/// in Wysiwyg while Source still laid out the spaces. Reveal the whitespace
/// after the structural block prefix as an ordinary unstyled run so it occupies
/// its source cells on inactive, active and read-only rows; the block prefix
/// markers keep their normal hide/reveal behavior.
fn unmark_leading_indentation_markers(
    spans: &mut Vec<StyleSpan>,
    text: &str,
    kind: RowKind,
    container_prefix_len: usize,
) {
    if !matches!(
        kind,
        RowKind::Paragraph
            | RowKind::Heading(_)
            | RowKind::List
            | RowKind::ListItem
            | RowKind::BlockQuote
    ) {
        return;
    }
    // Common case for styled prose: content starts at byte 0, so there is no
    // leading indentation gap to split.
    if spans
        .first()
        .is_some_and(|span| span.range.start == 0 && !span.marker)
    {
        return;
    }
    let prefix_end = structural_prefix_end(text, kind, container_prefix_len);
    let Some(rest) = text.get(prefix_end..) else {
        return;
    };
    let whitespace = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if whitespace == 0 {
        return;
    }
    let indent_end = prefix_end + whitespace;
    // Only reveal indentation that belongs to visible content. A line whose
    // text is all markers (for example an unfinished inline placeholder) keeps
    // its existing hidden state.
    let Some(content_start) = spans
        .iter()
        .find(|span| !span.marker || span.image.is_some() || span.footnote)
        .map(|span| span.range.start)
    else {
        return;
    };
    if content_start < prefix_end {
        return;
    }
    let end = indent_end.min(content_start);
    if end <= prefix_end {
        return;
    }
    let mut next = Vec::with_capacity(spans.len() + 2);
    for span in spans.drain(..) {
        if span.range.end <= prefix_end || span.range.start >= end {
            next.push(span);
            continue;
        }
        if span.range.start < prefix_end {
            let mut before = span.clone();
            before.range.end = prefix_end;
            next.push(before);
        }
        let mid_start = span.range.start.max(prefix_end);
        let mid_end = span.range.end.min(end);
        if mid_start < mid_end {
            let mut indentation = span.clone();
            indentation.range = mid_start..mid_end;
            indentation.bold = false;
            indentation.italic = false;
            indentation.strikethrough = false;
            indentation.code = false;
            indentation.link = false;
            indentation.footnote = false;
            indentation.footnote_number = None;
            indentation.url = None;
            indentation.marker = false;
            indentation.image = None;
            next.push(indentation);
        }
        if span.range.end > end {
            let mut after = span;
            after.range.start = end;
            next.push(after);
        }
    }
    merge_spans(&mut next);
    *spans = next;
}

/// Trailing spaces are content, not hidden syntax.
///
/// The Markdown parser's heading/list runs end before trailing whitespace, so
/// `style_line` used to mark it as syntax. Hiding it makes the caret sit
/// before a space that was just typed; reveal the whitespace so its cell is
/// part of the caret and selection geometry.
fn unmark_trailing_whitespace_markers(spans: &mut Vec<StyleSpan>, text: &str) {
    let Some(last) = spans.last() else {
        return;
    };
    if !last.marker || last.range.end != text.len() {
        return;
    }
    let Some(slice) = text.get(last.range.clone()) else {
        return;
    };
    let trimmed = slice.trim_end_matches([' ', '\t']);
    if trimmed.len() == slice.len() {
        return;
    }
    let split = last.range.start + trimmed.len();
    if split == last.range.start {
        if let Some(last) = spans.last_mut() {
            last.marker = false;
        }
        return;
    }
    let mut tail = last.clone();
    tail.range = split..last.range.end;
    tail.marker = false;
    if let Some(last) = spans.last_mut() {
        last.range.end = split;
    }
    spans.push(tail);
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
        footnote: false,
        footnote_number: None,
        url: None,
        marker: true,

        image: None,
    }
}

/// Merge overlapping byte ranges in place.
fn merge_ranges(ranges: &mut Vec<Range<usize>>) {
    if ranges.len() < 2 {
        return;
    }
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in std::mem::take(ranges) {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    *ranges = merged;
}

fn advance_range_index(ranges: &[Range<usize>], mut index: usize, start: usize) -> usize {
    while ranges.get(index).is_some_and(|range| range.end <= start) {
        index += 1;
    }
    index
}

/// Split a source line into visual line byte ranges.
///
/// Markers in [`WrapMask::hidden`] are zero-width and do not create break
/// opportunities. This lets the inactive rich view wrap by rendered text,
/// while the active row counts the markers it reveals.
///
/// Word wrapping is intentionally a small, local rule set rather than the full
/// UAX #14 algorithm: keeping ASCII punctuation on the existing word
/// boundaries avoids changing URL and identifier wrapping. CJK closing
/// punctuation is still forbidden at the start of a visual line (行首禁则),
/// and CJK opening punctuation at the end (行尾禁则). A visible link label is
/// atomic, while a visible destination may break at any grapheme so a long URL
/// fills the row instead of moving the whole link.
fn wrap_ranges(
    text: &str,
    columns: f32,
    max_columns: f32,
    break_words: bool,
    mask: &WrapMask,
    metrics: &FontMetrics,
) -> VisualLines {
    let max_columns = max_columns.max(1.0);
    if text.is_empty() {
        return VisualLines::One(VisualLine { start: 0, end: 0 });
    }
    let hidden_columns: f32 = mask
        .hidden
        .iter()
        .map(|range| {
            let start = range.start.min(text.len());
            let end = range.end.min(text.len()).max(start);
            columns_of(&text[start..end], metrics)
        })
        .sum::<f32>()
        + mask
            .chips
            .iter()
            .map(|(range, chip)| {
                let start = range.start.min(text.len());
                let end = range.end.min(text.len()).max(start);
                columns_of(&text[start..end], metrics) - chip
            })
            .sum::<f32>();
    if (columns - hidden_columns).max(0.0) <= max_columns + 0.01 {
        return VisualLines::One(VisualLine {
            start: 0,
            end: text.len(),
        });
    }

    // ASCII graphemes are exactly one byte, so wrapping can skip Unicode
    // segmentation. Both token sources feed the same break loop, which keeps
    // the break rules single-sourced.
    if text.is_ascii() {
        wrap_tokens(
            text.len(),
            max_columns,
            break_words,
            mask,
            text.bytes()
                .enumerate()
                .map(|(start, byte)| ascii_wrap_token(start, byte, metrics)),
        )
    } else if text.chars().all(is_simple_wrap_char) {
        // CJK, kana and precomposed Hangul syllables are one code point per
        // grapheme; skip Unicode segmentation for the common CJK paragraph.
        wrap_tokens(
            text.len(),
            max_columns,
            break_words,
            mask,
            text.char_indices()
                .map(|(start, character)| char_wrap_token(start, character, metrics)),
        )
    } else {
        wrap_tokens(
            text.len(),
            max_columns,
            break_words,
            mask,
            text.grapheme_indices(true)
                .map(|(start, grapheme)| grapheme_wrap_token(start, grapheme, metrics)),
        )
    }
}

/// Whether a non-ASCII code point is guaranteed to form a single grapheme.
///
/// Restricted to CJK/kana/precomposed Hangul/fullwidth ranges; combining
/// marks, variation selectors, emoji, ZWJ sequences and Hangul jamo fall back
/// to the grapheme path so cluster boundaries never change.
fn is_simple_wrap_char(character: char) -> bool {
    if character.is_ascii() {
        return true;
    }
    if character.width() == Some(0) {
        return false;
    }
    matches!(
        character as u32,
        0x3000..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
            | 0xAC00..=0xD7A3
            | 0x20000..=0x3FFFF
    )
}

fn char_wrap_token(start: usize, character: char, metrics: &FontMetrics) -> WrapToken {
    let columns = if character.is_ascii() {
        match character {
            '\t' => 4.0,
            ' ' => metrics.space / metrics.cell,
            _ => 1.0,
        }
    } else {
        character_em(character, metrics) / metrics.cell
    };
    WrapToken {
        start,
        end: start + character.len_utf8(),
        columns,
        is_space: character.is_whitespace(),
        is_closing: is_cjk_line_start_forbidden(character),
        is_opening: is_cjk_line_end_forbidden(character),
    }
}

/// One indivisible wrap unit: one ASCII byte or one grapheme cluster.
#[derive(Clone, Copy)]
struct WrapToken {
    start: usize,
    end: usize,
    columns: f32,
    is_space: bool,
    is_closing: bool,
    is_opening: bool,
}

fn ascii_wrap_token(start: usize, byte: u8, metrics: &FontMetrics) -> WrapToken {
    WrapToken {
        start,
        end: start + 1,
        columns: match byte {
            b'\t' => 4.0,
            b' ' => metrics.space / metrics.cell,
            _ => 1.0,
        },
        // `char::is_whitespace` includes vertical tab, which
        // `u8::is_ascii_whitespace` omits.
        is_space: matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C),
        is_closing: false,
        is_opening: false,
    }
}

fn grapheme_wrap_token(start: usize, grapheme: &str, metrics: &FontMetrics) -> WrapToken {
    let first = grapheme.chars().next();
    WrapToken {
        start,
        end: start + grapheme.len(),
        columns: grapheme_columns(grapheme, metrics),
        is_space: grapheme.chars().all(char::is_whitespace),
        is_closing: first.is_some_and(is_cjk_line_start_forbidden),
        is_opening: first.is_some_and(is_cjk_line_end_forbidden),
    }
}

/// Split tokens into visual lines using one break algorithm.
fn wrap_tokens<I>(
    text_len: usize,
    max_columns: f32,
    break_words: bool,
    mask: &WrapMask,
    tokens: I,
) -> VisualLines
where
    I: Iterator<Item = WrapToken>,
{
    let mut lines = Vec::new();
    let mut line_start = 0usize;
    let mut line_columns = 0.0f32;
    // (byte position, columns from line start to that position)
    let mut last_break: Option<(usize, f32)> = None;
    let mut previous: Option<WrapToken> = None;
    let mut hidden_index = 0usize;
    let mut chips_index = 0usize;
    let mut atomic_index = 0usize;
    let mut anywhere_index = 0usize;

    for token in tokens {
        while mask
            .chips
            .get(chips_index)
            .is_some_and(|(range, _)| range.end <= token.start)
        {
            chips_index += 1;
        }
        let chip = mask
            .chips
            .get(chips_index)
            .filter(|(range, _)| range.start <= token.start && token.start < range.end);
        let mut width = token.columns;
        if let Some((range, columns)) = chip {
            // Only the first source token of a citation emits the chip; the
            // remaining source bytes are hidden inside the chip's width.
            if token.start > range.start {
                continue;
            }
            width = *columns;
        } else {
            hidden_index = advance_range_index(&mask.hidden, hidden_index, token.start);
            let hidden_here = mask
                .hidden
                .get(hidden_index)
                .is_some_and(|range| range.start <= token.start && token.end <= range.end);
            if hidden_here {
                continue;
            }
        }
        atomic_index = advance_range_index(&mask.atomic, atomic_index, token.start);
        let inside_atomic = mask
            .atomic
            .get(atomic_index)
            .is_some_and(|range| range.start < token.start && token.start < range.end);
        anywhere_index = advance_range_index(&mask.break_anywhere, anywhere_index, token.start);
        let inside_anywhere = mask
            .break_anywhere
            .get(anywhere_index)
            .is_some_and(|range| range.start < token.start && token.start < range.end);

        // Record the boundary before this token before the overflow check.
        // A candidate exactly at `start` would otherwise be one token late
        // and the line would fall back to an earlier break.
        let boundary_here = (break_words && token.start > line_start && !inside_atomic)
            .then(|| {
                if inside_anywhere {
                    Some((token.start, line_columns))
                } else {
                    previous
                        .filter(|previous| can_break_between(*previous, token))
                        .map(|_| (token.start, line_columns))
                }
            })
            .flatten();
        if boundary_here.is_some() {
            last_break = boundary_here;
        }

        if token.start > line_start && line_columns + width > max_columns + 0.01 {
            let candidate = last_break.filter(|(position, _)| *position > line_start);
            if let Some((break_at, break_columns)) = candidate {
                lines.push(VisualLine {
                    start: line_start,
                    end: break_at,
                });
                line_start = break_at;
                line_columns = (line_columns - break_columns).max(0.0);
                last_break = boundary_here
                    .filter(|(position, _)| *position > line_start)
                    .map(|(position, _)| (position, line_columns));
            } else if token.is_closing || (token.is_space && line_columns > max_columns + 0.01) {
                // Hanging punctuation: when a closing mark itself does not
                // fit and there is no earlier break, keep it on the overfull
                // line instead of starting the next line with it. Whitespace
                // after a hanging mark stays as trailing space so the next
                // line still starts with real text.
                last_break = None;
            } else {
                lines.push(VisualLine {
                    start: line_start,
                    end: token.start,
                });
                line_start = token.start;
                line_columns = 0.0;
                last_break = None;
            }
        }

        line_columns += width;
        previous = Some(token);
    }

    lines.push(VisualLine {
        start: line_start,
        end: text_len,
    });
    VisualLines::from_vec(lines)
}
/// CJK punctuation that must not start a visual line (行首禁则).
///
/// ASCII punctuation is deliberately absent: English wrapping already keeps it
/// attached to the preceding word through the whitespace break rule, and a
/// generic ASCII rule would change URL and identifier wrapping.
const CJK_LINE_START_FORBIDDEN: &str = "。，、；：？！．）〕］｝〉》」』】”’…—";

/// CJK punctuation that must not end a visual line (行尾禁则).
const CJK_LINE_END_FORBIDDEN: &str = "（〔［｛〈《「『【“‘";

fn is_cjk_line_start_forbidden(character: char) -> bool {
    CJK_LINE_START_FORBIDDEN.contains(character)
}

fn is_cjk_line_end_forbidden(character: char) -> bool {
    CJK_LINE_END_FORBIDDEN.contains(character)
}

/// Whether a visual line may break between two grapheme clusters.
///
/// This keeps the pre-existing word-boundary rules and adds CJK 避头尾:
/// - break after whitespace or before a wide glyph;
/// - break after a closing mark, but never before one;
/// - never break after an opening mark.
///
/// Whitespace is never offered as a break candidate, so a candidate cannot
/// start the next line with whitespace; the no-candidate fallback can still
/// split before whitespace at extreme widths. `wrap_ranges` may append
/// trailing whitespace after a hanging closing mark so the following line
/// starts with real text.
fn can_break_between(previous: WrapToken, current: WrapToken) -> bool {
    let current_is_wide = current.columns > 1.0 + 0.001;

    !current.is_space
        && !current.is_closing
        && !previous.is_opening
        && (previous.is_space || current_is_wide || previous.is_closing)
}

/// Columns occupied by one grapheme cluster.
///
/// Emoji clusters are classified before falling back to per-code-point
/// widths: ZWJ sequences, regional-indicator pairs and VS16 sequences are
/// shaped into a single glyph by the fallback emoji font, so summing their
/// code points would over-count the advance several times.
fn grapheme_columns(grapheme: &str, metrics: &FontMetrics) -> f32 {
    grapheme_em(grapheme, metrics) / metrics.cell
}

/// Display columns for `text` under `metrics`.
///
/// Shared by layout and UI decoration DTOs so link underlines and table-cell
/// alignment use the same advance model as caret/selection geometry.
pub fn columns_of(text: &str, metrics: &FontMetrics) -> f32 {
    if text.is_ascii() {
        return ascii_columns(text, metrics);
    }
    // CJK and combining marks have the same per-code-point width as their
    // grapheme clusters. Only emoji clusters need segmentation, so scan once
    // and fall back to graphemes when such a code point appears.
    let mut columns = 0.0;
    for character in text.chars() {
        if is_cluster_special(character) {
            return text
                .graphemes(true)
                .map(|grapheme| grapheme_columns(grapheme, metrics))
                .sum();
        }
        columns += character_em(character, metrics) / metrics.cell;
    }
    columns
}

/// Code points that can change a grapheme cluster's advance relative to the
/// sum of its code-point widths.
fn is_cluster_special(character: char) -> bool {
    matches!(character, '\u{200D}' | '\u{FE0F}')
        || is_regional_indicator(character)
        || is_emoji_presentation(character)
}

/// Columns of ASCII text, honoring a measured space advance that differs from
/// the cell advance (non-monospace fonts).
fn ascii_columns(text: &str, metrics: &FontMetrics) -> f32 {
    let spaces = text.bytes().filter(|byte| *byte == b' ').count() as f32;
    let tabs = text.bytes().filter(|byte| *byte == b'\t').count() as f32;
    let other = text.len() as f32 - spaces - tabs;
    other + spaces * (metrics.space / metrics.cell) + tabs * 4.0
}

fn columns_up_to(text: &str, local: usize, metrics: &FontMetrics) -> f32 {
    let local = clamp_to_char_boundary(text, local);
    if text.is_ascii() {
        return ascii_columns(&text[..local], metrics);
    }
    let mut columns = 0.0;
    for (offset, character) in text.char_indices() {
        if offset >= local {
            break;
        }
        if is_cluster_special(character) {
            return columns_up_to_graphemes(text, local, metrics);
        }
        columns += character_em(character, metrics) / metrics.cell;
    }
    columns
}

fn columns_up_to_graphemes(text: &str, local: usize, metrics: &FontMetrics) -> f32 {
    let mut columns = 0.0;
    for (offset, grapheme) in text.grapheme_indices(true) {
        if offset >= local {
            break;
        }
        let end = offset + grapheme.len();
        if end <= local {
            columns += grapheme_columns(grapheme, metrics);
        } else {
            columns += columns_of(&text[offset..local], metrics);
            break;
        }
    }
    columns
}

/// Whether a column target falls in the right half of a glyph.
///
/// A left-half click stays before the glyph; a right-half click advances past
/// it. Comparing against the midpoint instead of the glyph edge keeps clicks
/// on either side of a character predictable.
fn is_right_half(target: f32, start: f32, width: f32) -> bool {
    target >= start + width * 0.5
}

/// Map a column to the nearest grapheme boundary.
///
/// A target in the left half of a glyph stays before that glyph; a target in
/// the right half advances after it. Iterating grapheme clusters prevents a
/// click from splitting combining marks or emoji sequences.
fn local_at_column(text: &str, target: f32, metrics: &FontMetrics) -> usize {
    if target <= 0.0 {
        return 0;
    }
    if text.is_ascii() {
        let mut columns = 0.0;
        for (offset, byte) in text.bytes().enumerate() {
            let width = match byte {
                b'\t' => 4.0,
                b' ' => metrics.space / metrics.cell,
                _ => 1.0,
            };
            if !is_right_half(target, columns, width) {
                return offset;
            }
            columns += width;
        }
        return text.len();
    }
    local_at_grapheme_column(text, target, metrics)
}

fn local_at_grapheme_column(text: &str, target: f32, metrics: &FontMetrics) -> usize {
    let mut columns = 0.0;
    for (offset, grapheme) in text.grapheme_indices(true) {
        let width = grapheme_columns(grapheme, metrics);
        if !is_right_half(target, columns, width) {
            return offset;
        }
        columns += width;
    }
    text.len()
}

fn grapheme_em(grapheme: &str, metrics: &FontMetrics) -> f32 {
    if grapheme.is_ascii() {
        return grapheme
            .bytes()
            .map(|byte| match byte {
                b'\t' => metrics.cell * 4.0,
                b' ' => metrics.space,
                _ => metrics.cell,
            })
            .sum();
    }
    let mut has_emoji = false;
    let mut has_zwj = false;
    let mut has_vs16 = false;
    let mut regional_indicators = 0usize;
    for character in grapheme.chars() {
        match character {
            '\u{200D}' => has_zwj = true,
            '\u{FE0F}' => has_vs16 = true,
            _ if is_regional_indicator(character) => {
                regional_indicators += 1;
                has_emoji = true;
            }
            _ if is_emoji_presentation(character) => has_emoji = true,
            _ => {}
        }
    }
    if has_zwj && has_emoji {
        return metrics.zwj;
    }
    if regional_indicators >= 2 {
        return metrics.flag;
    }
    if has_vs16 {
        return metrics.vs16;
    }
    if has_emoji {
        return metrics.emoji;
    }
    grapheme
        .chars()
        .map(|character| character_em(character, metrics))
        .sum()
}

/// Advance of one code point, used for graphemes that are not emoji clusters.
fn character_em(character: char, metrics: &FontMetrics) -> f32 {
    match character {
        '\t' => metrics.cell * 4.0,
        ' ' => metrics.space,
        '\u{200D}' | '\u{FE0E}' | '\u{FE0F}' => 0.0,
        _ if is_emoji_presentation(character) => metrics.emoji,
        _ if is_enclosed_alphanumeric(character) => metrics.enclosed,
        _ => match character.width() {
            Some(2) => metrics.wide,
            Some(1) => metrics.cell,
            Some(0) => 0.0,
            _ => metrics.cell,
        },
    }
}

fn is_regional_indicator(character: char) -> bool {
    matches!(character as u32, 0x1F1E6..=0x1F1FF)
}

/// East Asian Ambiguous enclosed alphanumerics that fall back to a CJK face.
///
/// The configured programming font usually has no glyph for ①/⑴/㈠, so Slint
/// renders them with the CJK fallback at full width. `unicode-width` reports
/// one cell for these; using its narrow width makes every following caret
/// drift left by one half-cell.
fn is_enclosed_alphanumeric(character: char) -> bool {
    matches!(
        character as u32,
        0x2460..=0x24FF | 0x3200..=0x32FF | 0x1F100..=0x1F1FF
    )
}

/// Unicode `Emoji_Presentation=Yes` code points (plus regional indicators).
///
/// Text-presentation symbols such as `✓` or `☀` are not included; when the
/// source adds VS16 they are classified as an emoji cluster by
/// [`grapheme_em`] instead.
fn is_emoji_presentation(character: char) -> bool {
    let codepoint = character as u32;
    // CJK, kana, Hangul and most other non-emoji scripts fall in the gap
    // between the two emoji ranges; skip the long match for them.
    if !(0x231A..=0x2B55).contains(&codepoint) && !(0x1F004..=0x1FAFF).contains(&codepoint) {
        return false;
    }
    matches!(
        codepoint,
        0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x1F004
            | 0x1F0CF
            | 0x1F18E
            | 0x1F191..=0x1F19A
            | 0x1F1E6..=0x1F1FF
            | 0x1F201
            | 0x1F21A
            | 0x1F22F
            | 0x1F232..=0x1F23A
            | 0x1F250..=0x1F251
            | 0x1F300..=0x1F5FF
            | 0x1F600..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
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

/// Word range around a row-local offset for double-click selection.
///
/// Markdown syntax is never part of the word: double-clicking `**bold**`
/// selects `bold` only, so typing or an IME composition over the selection
/// cannot delete the surrounding markers. Plain rows (Source mode) keep the
/// whole whitespace-delimited range.
pub fn word_range_excluding_markers(row: &Row, local: usize) -> Range<usize> {
    let local = clamp_to_char_boundary(&row.text, local);
    if row.plain || row.spans.iter().all(|span| !span.marker) {
        let (start, end) = word_range(&row.text, local);
        return start..end;
    }
    // Visible text is the complement of the syntax marker spans. Markers act
    // as word boundaries, so a range can never swallow one, even when the
    // caret row currently reveals them.
    let segments = visible_segments(row);
    if segments.is_empty() {
        let (start, end) = word_range(&row.text, local);
        return start..end;
    }
    // Use the segment containing the offset. In syntax the nearest segment on
    // the right wins; at the row end the last visible segment does.
    let index = segments
        .iter()
        .position(|segment| segment.start <= local && local <= segment.end)
        .or_else(|| segments.iter().position(|segment| segment.start > local))
        .unwrap_or(segments.len() - 1);
    let segment = &segments[index];
    let local_in_segment = local.clamp(segment.start, segment.end) - segment.start;
    let (start, end) = word_range(
        row.text.get(segment.clone()).unwrap_or_default(),
        local_in_segment,
    );
    segment.start + start..segment.start + end
}

/// Grapheme-safe whitespace-delimited word range around `offset`.
fn word_range(text: &str, offset: usize) -> (usize, usize) {
    let offset = clamp_to_char_boundary(text, offset);
    let mut start = offset;
    while start > 0 {
        let previous = previous_grapheme(text, start);
        if text[previous..start].chars().all(char::is_whitespace) {
            break;
        }
        start = previous;
    }
    let mut end = offset;
    while end < text.len() {
        let next = next_grapheme(text, end);
        if text[end..next].chars().all(char::is_whitespace) {
            break;
        }
        end = next;
    }
    (start, end)
}

/// Non-marker byte ranges of a row, in source order.
fn visible_segments(row: &Row) -> Vec<Range<usize>> {
    let mut segments: Vec<Range<usize>> = Vec::new();
    let mut cursor = 0usize;
    for span in row.spans.iter().filter(|span| span.marker) {
        let start = span.range.start.min(row.text.len());
        let end = span.range.end.min(row.text.len()).max(start);
        if cursor < start {
            segments.push(cursor..start);
        }
        cursor = cursor.max(end);
    }
    if cursor < row.text.len() {
        segments.push(cursor..row.text.len());
    }
    segments
}

/// One word-motion step that stays inside the row's visible text.
///
/// Returns `None` for plain rows or rows without syntax markers so callers
/// keep the raw source word motion (including movement across line breaks).
/// Within a rich row, a marker boundary is treated as a word boundary, so
/// Ctrl/Word selection never includes hidden `**`, backticks or link syntax.
fn visible_word_motion(row: &Row, local: usize, left: bool) -> Option<usize> {
    if row.plain || row.spans.iter().all(|span| !span.marker) {
        return None;
    }
    let local = clamp_to_char_boundary(&row.text, local);
    let segments = visible_segments(row);
    if segments.is_empty() {
        return None;
    }
    if left {
        let index = segments
            .iter()
            .position(|segment| segment.start <= local && local <= segment.end)
            .or_else(|| segments.iter().rposition(|segment| segment.end <= local))?;
        let segment = &segments[index];
        let text = row.text.get(segment.clone())?;
        let local_in_segment = local.clamp(segment.start, segment.end) - segment.start;
        let target = word_left(text, local_in_segment);
        if target > 0 {
            return Some(segment.start + target);
        }
        let at_word_start = text
            .get(..local_in_segment)
            .is_some_and(|prefix| prefix.chars().all(char::is_whitespace));
        if at_word_start {
            for previous in segments[..index].iter().rev() {
                let previous_text = row.text.get(previous.clone())?;
                if previous_text.chars().all(char::is_whitespace) {
                    continue;
                }
                return Some(previous.start + word_left(previous_text, previous_text.len()));
            }
        }
        Some(segment.start)
    } else {
        let index = segments
            .iter()
            .position(|segment| segment.start <= local && local <= segment.end)
            .or_else(|| segments.iter().position(|segment| segment.start >= local))
            .unwrap_or(segments.len() - 1);
        let segment = &segments[index];
        let text = row.text.get(segment.clone())?;
        let local_in_segment = local.clamp(segment.start, segment.end) - segment.start;
        let target = word_right(text, local_in_segment);
        if target < text.len() {
            return Some(segment.start + target);
        }
        let at_word_end = text
            .get(local_in_segment..)
            .is_some_and(|rest| rest.chars().all(char::is_whitespace));
        if at_word_end {
            for next in &segments[index + 1..] {
                let next_text = row.text.get(next.clone())?;
                if next_text.chars().all(char::is_whitespace) {
                    continue;
                }
                return Some(next.start + word_right(next_text, 0));
            }
        }
        Some(segment.end)
    }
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

/// Whether a row-local offset sits on any span boundary (including row ends).
fn clipboard_boundary_is_span_boundary(row: &Row, local: usize) -> bool {
    let local = local.min(row.text.len());
    local == 0
        || local == row.text.len()
        || row
            .spans
            .iter()
            .any(|span| span.range.start == local || span.range.end == local)
}

fn style_span_has_inline_style(span: &StyleSpan) -> bool {
    span.bold || span.italic || span.strikethrough || span.code || span.link
}

/// Non-marker span that starts exactly at a row-local clipboard boundary.
fn clipboard_span_at_or_after(row: &Row, local: usize) -> Option<&StyleSpan> {
    row.spans
        .iter()
        .find(|span| !span.marker && span.range.start == local)
}

/// Non-marker span that ends exactly at a row-local clipboard boundary.
fn clipboard_span_at_or_before(row: &Row, local: usize) -> Option<&StyleSpan> {
    row.spans
        .iter()
        .find(|span| !span.marker && span.range.end == local)
}

/// Include the hidden backslash that escapes the first selected character.
///
/// Wysiwyg hides `\` before ASCII punctuation. Copying a range that starts at
/// the escaped character must keep the backslash, otherwise pasting changes
/// literal punctuation back into Markdown syntax (`\*text` vs `*text`).
fn clipboard_escape_start(row: &Row, row_start: usize, start: usize) -> usize {
    let local = start.saturating_sub(row_start);
    if local == 0 || local >= row.text.len() {
        return start;
    }
    if !row.text[local..]
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_punctuation())
    {
        return start;
    }
    let bytes = row.text.as_bytes();
    let mut slash = local;
    while slash > 0 && bytes[slash - 1] == b'\\' {
        slash -= 1;
    }
    // An even run means the punctuation is not escaped.
    if (local - slash).is_multiple_of(2) {
        return start;
    }
    let hidden = row
        .spans
        .iter()
        .any(|span| span.marker && span.range.end == local && span.range.start < local);
    if !hidden {
        return start;
    }
    start - 1
}

/// Exclude a hidden backslash when the selection ends before the punctuation
/// it escapes.
///
/// Hit testing can put a selection end just after the hidden `\` but before
/// the escaped character. Keeping that lone backslash would paste an escape
/// with nothing to escape, so the selection ends before it instead.
fn clipboard_escape_end(row: &Row, row_start: usize, end: usize) -> usize {
    let local = end.saturating_sub(row_start);
    if local == 0 || local >= row.text.len() {
        return end;
    }
    if !row.text[local..]
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_punctuation())
    {
        return end;
    }
    let bytes = row.text.as_bytes();
    let mut slash = local;
    while slash > 0 && bytes[slash - 1] == b'\\' {
        slash -= 1;
    }
    if (local - slash).is_multiple_of(2) {
        return end;
    }
    let hidden = row
        .spans
        .iter()
        .any(|span| span.marker && span.range.end == local && span.range.start < local);
    if !hidden {
        return end;
    }
    end - 1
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
        assert_eq!(layout.row(0).text, "# 标题");
        assert_eq!(layout.row(0).kind, RowKind::Heading(1));
        assert!(layout.row(0).spans.iter().any(|span| span.marker));
        assert!(!layout.row(0).spans.iter().any(|span| span.bold));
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
    fn fenced_code_rows_carry_language_and_content_start() {
        let top = layout("```rust\nfn main() {}\n```\n");
        assert_eq!(top.row(0).code_highlight(), None);
        assert!(top.row(0).is_code_fence());
        assert_eq!(top.row(1).code_highlight(), Some((Language::Rust, true)));
        assert_eq!(top.row(1).code_content_start(), 0);
        assert_eq!(top.row(2).code_highlight(), None);
        assert!(top.row(2).is_code_fence());
        assert_eq!(top.row(3).code_highlight(), None);

        let multiline = layout("```py\nx = 1\ny = 2\n```\n");
        assert_eq!(
            multiline.row(1).code_highlight(),
            Some((Language::Python, true))
        );
        assert_eq!(
            multiline.row(2).code_highlight(),
            Some((Language::Python, false))
        );

        let quoted = layout("> ```rust\n> fn main() {}\n> ```\n");
        assert_eq!(quoted.row(1).code_highlight(), Some((Language::Rust, true)));
        assert_eq!(quoted.row(1).code_content_start(), 2);
        assert_eq!(&quoted.row(1).text[2..], "fn main() {}");

        let listed = layout("-   ```rust\n    fn main() {}\n    ```\n");
        assert_eq!(listed.row(1).code_highlight(), Some((Language::Rust, true)));
        let start = listed.row(1).code_content_start();
        assert_eq!(start, 2);
        assert_eq!(&listed.row(1).text[start..], "  fn main() {}");

        // Unknown/missing info strings still mark fence rows but never content.
        for source in ["```\nx\n```\n", "```unknown\nx\n```\n"] {
            let layout = layout(source);
            assert!(layout.row(0).is_code_fence());
            assert_eq!(layout.row(1).code_highlight(), None);
            assert!(layout.row(2).is_code_fence());
        }
        // Indented code blocks have no fenced language or fence sentinel.
        let indented = layout("    code\n");
        assert_eq!(indented.row(0).code_highlight(), None);
        assert!(!indented.row(0).is_code_fence());
        // Blank content lines still carry the language and block-start flag.
        let blank = layout("```rust\n\nlet x = 1;\n```\n");
        assert_eq!(blank.row(1).code_highlight(), Some((Language::Rust, true)));
        assert_eq!(blank.row(2).code_highlight(), Some((Language::Rust, false)));

        // Editing the opening fence info string reparses the block and updates
        // the content-row language instead of leaving stale metadata.
        let edited_source = "```py\nfn main() {}\n```\n";
        let mut editing = layout("```rust\nfn main() {}\n```\n");
        assert!(editing.apply_local_edit(3..7, "py").is_some());
        assert_eq!(
            editing.row(1).code_highlight(),
            Some((Language::Python, true))
        );
        assert_layout_matches(&editing, &layout(edited_source));

        // Adding an info string to a bare opening fence follows the same path.
        let inserted_source = "```rust\nfn main() {}\n```\n";
        let mut inserted = layout("```\nfn main() {}\n```\n");
        assert!(inserted.apply_local_edit(3..3, "rust").is_some());
        assert_eq!(
            inserted.row(1).code_highlight(),
            Some((Language::Rust, true))
        );
        assert_layout_matches(&inserted, &layout(inserted_source));
    }

    #[test]
    fn trailing_space_at_heading_end_moves_the_caret() {
        let plain = layout("# 标题\n");
        let spaced = layout("# 标题 \n");
        let plain_row = plain.row(0);
        let spaced_row = spaced.row(0);
        assert_eq!(spaced_row.text, "# 标题 ");
        assert!(
            spaced_row.spans.last().is_some_and(|span| !span.marker),
            "trailing space must not be a hidden marker: {:?}",
            spaced_row.spans
        );

        let plain_visible = visible_markers_for_caret(&plain_row, plain_row.text.len());
        let spaced_visible = visible_markers_for_caret(&spaced_row, spaced_row.text.len());
        let plain_x = plain_row.x_at_local_visible(plain_row.text.len(), &plain_visible);
        let spaced_x = spaced_row.x_at_local_visible(spaced_row.text.len(), &spaced_visible);
        assert!(
            spaced_x > plain_x,
            "caret after a trailing space must advance: plain={plain_x} spaced={spaced_x}"
        );
    }

    #[test]
    fn closing_heading_markers_stay_hidden_when_trailing_space_follows() {
        let layout = layout("## 标题 ## \n");
        let row = layout.row(0);
        let last = row.spans.last().expect("trailing space span");
        assert!(!last.marker);
        assert_eq!(&row.text[last.range.clone()], " ");
        assert!(
            row.spans
                .iter()
                .any(|span| span.marker && row.text[span.range.clone()].contains("##")),
            "closing ## must remain a hidden marker: {:?}",
            row.spans
        );
    }

    #[test]
    fn empty_atx_heading_keeps_its_marker_visible() {
        for source in ["#\n", "# \n", "  ##\n", "# #\n", "# ###\t\n"] {
            let layout = layout(source);
            let row = layout.row(0);
            assert!(matches!(row.kind, RowKind::Heading(_)), "source {source:?}");
            assert!(
                !row.spans.iter().any(|span| span.marker),
                "an empty heading must not hide its only content: {:?} from {source:?}",
                row.spans
            );
            let visible: String = row
                .spans
                .iter()
                .map(|span| &row.text[span.range.clone()])
                .collect();
            assert_eq!(visible, row.text, "source {source:?}");
        }
    }

    #[test]
    fn empty_heading_content_transitions_match_full_rebuild() {
        let mut empty = layout("#");
        assert!(
            empty.apply_local_edit(1..1, " ").is_some(),
            "adding the separating space keeps the heading empty"
        );
        assert_layout_matches(&empty, &layout("# "));
        let mut filled_empty = layout("# ");
        assert!(
            filled_empty.apply_local_edit(2..2, "标题").is_some(),
            "block reparse must hide the source marker again"
        );
        assert_layout_matches(&filled_empty, &layout("# 标题"));
        let mut spaced = layout("# ");
        assert!(
            spaced.apply_local_edit(2..2, "\t").is_some(),
            "whitespace keeps the heading empty"
        );
        assert_layout_matches(&spaced, &layout("# \t"));

        let mut filled = layout("# title");
        assert!(
            filled.apply_local_edit(3..3, "x").is_some(),
            "edits inside existing heading text stay local"
        );
        assert_layout_matches(&filled, &layout("# txitle"));

        let mut deleted = layout("# title");
        assert!(
            deleted.apply_local_edit(2..7, "").is_some(),
            "deleting all heading text reveals the marker again"
        );
        assert_layout_matches(&deleted, &layout("# "));
    }

    #[test]
    fn setext_underline_markers_stay_hidden() {
        let layout = layout("Title\n===\n");
        let underline = layout.row(1);
        assert!(underline.setext_underline);
        assert!(
            underline.spans.iter().all(|span| span.marker),
            "setext underline markers must not be revealed: {:?}",
            underline.spans
        );
    }

    #[test]
    fn anchor_row_keeps_requested_context_from_real_heights() {
        let layout = layout(SAMPLE);
        assert_eq!(layout.anchor_row_for_context(0, 120.0), 0);
        assert_eq!(layout.anchor_row_for_context(5, 0.0), 5);

        let target = layout.rows.len() - 1;
        let context = 48.0;
        let anchor = layout.anchor_row_for_context(target, context);
        let above: f32 = layout
            .rows
            .iter_range(anchor..target)
            .map(|row| row.height)
            .sum();
        assert!(above <= context, "context {above} exceeds {context}");
        if anchor > 0 {
            assert!(
                above + layout.row(anchor - 1).height > context,
                "anchor could have included one more row"
            );
        }
    }

    #[test]
    fn anchor_row_uses_all_available_rows_when_context_is_large() {
        let layout = layout(SAMPLE);
        assert_eq!(layout.anchor_row_for_context(4, 10_000.0), 0);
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
    fn click_rounds_to_the_nearest_grapheme_boundary() {
        let source = "a b 中😀👨‍👩‍👧‍👦e\u{0301}x";
        let layout = layout(source);
        let row = layout.row(0);
        let cell = row.char_width();
        let click = |offset: usize, fraction: f32| {
            let grapheme_len = source[offset..].graphemes(true).next().map_or(0, str::len);
            let start = row.column_at_local(offset);
            let end = row.column_at_local(offset + grapheme_len);
            assert!(end > start, "grapheme at {offset} has no width");
            let column = start + (end - start) * fraction;
            layout.offset_for_row_x(0, row.content_x + column * cell)
        };
        for (offset, grapheme) in source.grapheme_indices(true) {
            assert_eq!(click(offset, 0.25), offset, "left half of {grapheme:?}");
            assert_eq!(
                click(offset, 0.75),
                offset + grapheme.len(),
                "right half of {grapheme:?}"
            );
        }
    }

    #[test]
    fn table_cell_click_rounds_to_the_nearest_character_boundary() {
        let source = "| ab | c |\n| - | - |\n| 1 | 2 |\n";
        let layout = layout(source);
        let row = layout.row(0);
        let text_x = row.table_cell_x(0).unwrap() + TABLE_CELL_PADDING_X;
        let cell = row.char_width();
        assert_eq!(row.table_cell_at_x(text_x + cell * 0.25), Some((0, 0)));
        assert_eq!(row.table_cell_at_x(text_x + cell * 0.75), Some((0, 1)));
        assert_eq!(row.table_cell_at_x(text_x + cell * 1.25), Some((0, 1)));
        assert_eq!(row.table_cell_at_x(text_x + cell * 1.75), Some((0, 2)));
    }

    #[test]
    fn hidden_marker_click_rounds_to_the_nearest_visible_boundary() {
        let source = "a **b** c";
        let layout = layout(source);
        let row = layout.row(0);
        let b = source.find('b').unwrap();
        assert_eq!(row.local_at_display_column(2.25, true), b);
        assert_eq!(
            row.local_at_display_column(2.75, true),
            source.find(" c").unwrap()
        );
    }

    #[test]
    fn monospace_metrics_match_the_ui_font_assumptions() {
        let layout = layout("a中😀");
        let row = layout.row(0);
        let cell = row.char_width();
        assert!((row.x_at_source(1) - (row.content_x + cell)).abs() < 0.01);
        let cjk = 12.0 / 7.0;
        assert!((row.x_at_source(4) - (row.content_x + (1.0 + cjk) * cell)).abs() < 0.01);
        assert!((row.x_at_source(8) - (row.content_x + (1.0 + 2.0 * cjk) * cell)).abs() < 0.01);
    }

    #[test]
    fn measured_emoji_cluster_advances_drive_columns() {
        let metrics = FontMetrics {
            cell: 0.5,
            wide: 1.0,
            emoji: 1.4,
            zwj: 1.5,
            flag: 0.9,
            vs16: 1.4,
            ..FontMetrics::default()
        };
        let source = "a😀👨‍👩‍👧‍👦🇨🇳❤️b";
        let doc = markdown::parse(source);
        let layout = WysiwygLayout::build_with_font(source, &doc, 1.0, metrics);
        let row = layout.row(0);
        let cell = 14.0 * metrics.cell;
        // a + emoji + ZWJ family + flag pair + VS16 heart + b.
        assert!((row.columns() - 12.4).abs() < 0.01);
        let x = |offset: usize| row.x_at_source(offset) - row.content_x;
        assert!((x(1) - cell).abs() < 0.01);
        assert!((x(5) - (1.0 + 1.4 / 0.5) * cell).abs() < 0.01);
        assert!((x(30) - (1.0 + 1.4 / 0.5 + 1.5 / 0.5) * cell).abs() < 0.01);
        assert!((x(38) - (1.0 + 2.8 + 3.0 + 0.9 / 0.5) * cell).abs() < 0.01);
        assert!((x(44) - (1.0 + 2.8 + 3.0 + 1.8 + 1.4 / 0.5) * cell).abs() < 0.01);
        assert!((x(45) - 12.4 * cell).abs() < 0.01);
    }

    #[test]
    fn text_presentation_symbols_keep_one_cell() {
        let metrics = FontMetrics {
            cell: 0.5,
            emoji: 1.4,
            ..FontMetrics::default()
        };
        let doc = markdown::parse("✓☀");
        let layout = WysiwygLayout::build_with_font("✓☀", &doc, 1.0, metrics);
        assert!((layout.row(0).columns() - 2.0).abs() < 0.01);
    }

    #[test]
    fn measured_space_advance_is_used_in_partial_and_whole_spans() {
        let metrics = FontMetrics {
            cell: 0.5,
            space: 0.75,
            ..FontMetrics::default()
        };
        let source = "a b";
        let doc = markdown::parse(source);
        let layout = WysiwygLayout::build_with_font(source, &doc, 1.0, metrics);
        let row = layout.row(0);
        let cell = 14.0 * metrics.cell;
        assert!((row.x_at_source(1) - row.content_x - cell).abs() < 0.01);
        assert!((row.x_at_source(2) - row.content_x - (0.5 + 0.75) * 14.0).abs() < 0.01);
        assert!((row.x_at_source(3) - row.content_x - (0.5 + 0.75 + 0.5) * 14.0).abs() < 0.01);

        // A whole span is ceiled like Slint's `preferred-width`; the prefix
        // inside it stays continuous, so only the sub-pixel remainder jumps.
        let end = row.x_at_local_in_line_visible(3, 0, &[]);
        assert!((end - row.content_x - 25.0).abs() < 0.01);
    }

    #[test]
    fn span_width_uses_slint_ceiling_instead_of_rounding() {
        let metrics = FontMetrics {
            cell: 0.501,
            ..FontMetrics::default()
        };
        let source = "ab";
        let doc = markdown::parse(source);
        let layout = WysiwygLayout::build_with_font(source, &doc, 1.0, metrics);
        let row = layout.row(0);
        // 2 * 14 * 0.501 = 14.028: ceil is 15, round would be 14.
        let end = row.x_at_local_in_line_visible(2, 0, &[]);
        assert!((end - row.content_x - 15.0).abs() < 0.01);
        let prefix = row.x_at_local_in_line_visible(1, 0, &[]);
        assert!((prefix - row.content_x - 7.014).abs() < 0.01);
    }

    #[test]
    fn font_metrics_sanitize_invalid_advances() {
        let defaults = FontMetrics::default();
        let invalid = FontMetrics {
            cell: f32::NAN,
            space: -1.0,
            wide: f32::INFINITY,
            ascent: f32::NAN,
            descent: f32::NAN,
            line_box: f32::NAN,
            x_height: f32::NAN,
            cap_height: -1.0,
            ..FontMetrics::default()
        };
        assert_eq!(invalid.sanitized(), defaults);

        let measured = FontMetrics::from_advances(
            14.0,
            [f32::NAN, -1.0, -1.0, 14.0, 14.0, 19.2, 19.2, 12.9, 19.2],
        );
        assert!((measured.cell - defaults.cell).abs() < 0.001);
        assert!((measured.space - defaults.cell).abs() < 0.001);
        assert!((measured.narrow - defaults.cell).abs() < 0.001);
        assert!((measured.wide - 1.0).abs() < 0.001);
        assert!((measured.enclosed - 1.0).abs() < 0.001);
        assert!((measured.emoji - 19.2 / 14.0).abs() < 0.001);
        assert!((measured.ascent - defaults.ascent).abs() < 0.001);
        assert!((measured.descent - defaults.descent).abs() < 0.001);
        assert!((measured.line_box - defaults.line_box).abs() < 0.001);
        assert!((measured.x_height - defaults.x_height).abs() < 0.001);
        assert!(!measured.differs(&measured));
        assert!(measured.differs(&defaults));

        let taller = FontMetrics {
            ascent: 1.0,
            ..defaults
        };
        assert!(taller.differs(&defaults));
        let deeper = FontMetrics {
            descent: 0.32,
            ..defaults
        };
        assert!(deeper.differs(&defaults));
        let taller_line = FontMetrics {
            line_box: 1.448,
            ..defaults
        };
        assert!(taller_line.differs(&defaults));
    }

    #[test]
    fn caret_box_tracks_the_measured_vertical_metrics() {
        // Cascadia/Maple-like design defaults keep the historical 1.2 em caret.
        assert!((FontMetrics::default().caret_box() - 1.2).abs() < 1e-4);

        // Noto Sans CJK SC (ascent 1.16, descent 0.288) must grow the caret to
        // the real font box instead of staying at the design fraction.
        let noto = FontMetrics {
            ascent: 1.16,
            descent: 0.288,
            ..FontMetrics::default()
        };
        assert!((noto.caret_box() - 1.448).abs() < 1e-4);

        // A taller measured line box (a renderer that keeps the CJK fallback's
        // metrics) must win over a Latin-only primary face (DejaVu, 1.164 em).
        let taller_line = FontMetrics {
            ascent: 0.928,
            descent: 0.236,
            line_box: 1.448,
            ..FontMetrics::default()
        };
        assert!((taller_line.caret_box() - 1.448).abs() < 1e-4);

        // A smaller measured line box must not shrink the primary face box.
        let smaller_line = FontMetrics {
            ascent: 1.16,
            descent: 0.288,
            line_box: 1.1,
            ..FontMetrics::default()
        };
        assert!((smaller_line.caret_box() - 1.448).abs() < 1e-4);

        // Compact faces keep the design floor; pathological metrics are capped.
        let compact = FontMetrics {
            ascent: 0.80,
            descent: 0.20,
            ..FontMetrics::default()
        };
        assert!((compact.caret_box() - 1.2).abs() < 1e-4);
        let huge = FontMetrics {
            ascent: 1.80,
            descent: 0.60,
            ..FontMetrics::default()
        };
        assert!((huge.caret_box() - 2.0).abs() < 1e-4);
        let huge_line = FontMetrics {
            line_box: 2.6,
            ..FontMetrics::default()
        };
        assert!((huge_line.caret_box() - 2.0).abs() < 1e-4);
    }

    #[test]
    fn rows_grow_to_the_measured_font_box() {
        let noto = FontMetrics {
            ascent: 1.16,
            descent: 0.288,
            ..FontMetrics::default()
        };
        let font_box = noto.caret_box();
        let font_size = 14.0;

        // Source rows keep the 1.25 em design pitch only while it fits; Noto's
        // 1.448 em box must raise the row so the caret and descenders do not
        // overflow into the next line.
        let source = WysiwygLayout::build_source("text", 1.0, noto, None);
        let source_row = source.row(0);
        assert!((source_row.font_size - font_size).abs() < 1e-4);
        assert!((source_row.line_height - font_box * font_size).abs() < 1e-4);

        // Rich text keeps its 1.5 em pitch because that already fits the box.
        let doc = markdown::parse("text");
        let rich = WysiwygLayout::build_with_font("text", &doc, 1.0, noto);
        let rich_row = rich.row(0);
        assert!((rich_row.line_height - rich_row.font_size * 1.5).abs() < 1e-4);

        // Fixed-height chrome rows are not forced to the font box.
        let doc = markdown::parse("---\ntitle: x\n---\n");
        let metadata = WysiwygLayout::build_with_font("---\ntitle: x\n---\n", &doc, 1.0, noto);
        let header = metadata
            .rows
            .iter()
            .find(|row| row.kind == RowKind::FrontMatter && row.source_start() == 0)
            .expect("front matter header row");
        assert!((header.line_height - 30.0).abs() < 1e-4);

        // A taller measured line box must also grow Source rows.
        let latin = FontMetrics {
            ascent: 0.928,
            descent: 0.236,
            line_box: 1.448,
            ..FontMetrics::default()
        };
        let tall_source = WysiwygLayout::build_source("text", 1.0, latin, None);
        let tall_row = tall_source.row(0);
        assert!((tall_row.line_height - 1.448 * tall_row.font_size).abs() < 1e-4);
    }

    #[test]
    fn non_monospace_metrics_are_flagged() {
        let mono = FontMetrics::default();
        assert!(mono.looks_monospace());
        assert!(
            !FontMetrics {
                cell: 0.9,
                space: 0.27,
                narrow: 0.3,
                ..mono
            }
            .looks_monospace()
        );
        // A wide space alone is enough to flag a proportional font.
        assert!(
            !FontMetrics {
                cell: 0.9,
                space: 0.9,
                narrow: 0.3,
                ..mono
            }
            .looks_monospace()
        );
    }

    #[test]
    fn columns_agree_between_full_and_prefix_scans() {
        let metrics = FontMetrics {
            cell: 0.5,
            space: 0.6,
            narrow: 0.5,
            wide: 1.0,
            emoji: 1.4,
            zwj: 1.6,
            flag: 0.9,
            vs16: 1.4,
            ..FontMetrics::default()
        };
        let text = "a😀中 b👨‍👩‍👧‍👦\t🇨🇳❤️z";
        let total = columns_of(text, &metrics);
        assert!((columns_up_to(text, text.len(), &metrics) - total).abs() < 0.01);
        let mut previous = 0.0;
        for (offset, _) in text.grapheme_indices(true) {
            let value = columns_up_to(text, offset, &metrics);
            assert!(value >= previous - 0.01);
            assert!(value <= total + 0.01);
            previous = value;
        }
        assert!((columns_up_to(text, text.len(), &metrics) - total).abs() < 0.01);
    }

    #[test]
    fn font_scale_and_measured_advance_drive_geometry() {
        let source = "# 标题\n\n段落\n";
        let doc = markdown::parse(source);
        let baseline = WysiwygLayout::build(source, &doc);
        let scaled = WysiwygLayout::build_with_font(
            source,
            &doc,
            2.0,
            FontMetrics {
                cell: 0.5,
                space: 0.5,
                ..FontMetrics::default()
            },
        );

        assert!((scaled.row(0).font_size - baseline.row(0).font_size * 2.0).abs() < 0.01);
        assert!((scaled.row(0).height - baseline.row(0).height * 2.0).abs() < 0.01);
        assert!((scaled.row(2).char_width() - scaled.row(2).font_size * 0.5).abs() < 0.01);
        assert!((scaled.total_height - baseline.total_height * 2.0).abs() < 0.01);
        assert!(scaled.content_width > baseline.content_width);

        // Invalid metrics fall back to the calibrated design values.
        let fallback = WysiwygLayout::build_with_font(
            source,
            &doc,
            f32::NAN,
            FontMetrics {
                cell: f32::NAN,
                ..FontMetrics::default()
            },
        );
        assert_eq!(fallback.row(0).font_size, baseline.row(0).font_size);
        assert_eq!(fallback.row(0).char_width(), baseline.row(0).char_width());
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
    fn selection_segments_cover_every_source_row() {
        let source = "alpha beta\nsecond line here\nthird line";
        let layout = layout(source);
        let start = 2;
        let end = source.find("third").unwrap() + 5;
        for row in 0..3 {
            let segments = layout.selection_segments_for_row_visible(row, &(start..end), &[]);
            assert_eq!(segments.len(), 1, "row {row} has no selection segment");
            assert!(segments[0].x2 > segments[0].x1, "row {row}");
        }
    }

    #[test]
    fn single_line_selection_segment_matches_full_row_segments() {
        let source =
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() > 3);
        let start = source.find("three").unwrap() + 1;
        let end = source.find("twelve").unwrap() + 2;
        let selection = start..end;
        let segments =
            layout.selection_segments_for_row_visible_with_syntax(0, &selection, &[], &[]);
        for line in 0..row.line_count() {
            let expected = segments
                .iter()
                .find(|segment| segment.line == line)
                .copied();
            assert_eq!(
                layout.selection_segment_for_line_visible_with_syntax(
                    0,
                    line,
                    &selection,
                    &[],
                    &[],
                ),
                expected,
                "line {line}"
            );
        }
    }

    #[test]
    fn selection_segments_are_row_local_for_later_rows_and_wrapped_lines() {
        let source = "first\none two three four five six seven eight\nlast";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(1);
        assert!(row.line_count() > 1);
        let selection = row.source_start()..row.source_end();
        let segments = layout.selection_segments_for_row_visible(1, &selection, &[]);
        assert_eq!(segments.len(), row.line_count());
        let local_start = 2;
        let local_end = row.text.len() - 1;
        let partial = layout.selection_segments_for_row_visible(
            1,
            &(row.source_start() + local_start..row.source_start() + local_end),
            &[],
        );
        assert!(!partial.is_empty());
        let expected_start = row.x_at_local_in_line_visible(local_start, 0, &[]);
        assert!((partial[0].x1 - expected_start).abs() < 0.01);
        let last = partial.last().unwrap();
        let expected_end = row.x_at_local_in_line_visible(local_end, last.line, &[]);
        assert!((last.x2 - expected_end).abs() < 0.01);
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
    fn link_offsets_expose_the_classified_destination() {
        let source = "前 [示例](https://example.com/a) 后";
        let layout = layout(source);
        let link_start = source.find("示例").unwrap();
        assert_eq!(
            layout
                .link_at(link_start)
                .map(|link| link.destination.as_ref()),
            Some("https://example.com/a")
        );
        assert_eq!(layout.link_at(0), None);
    }

    #[test]
    fn link_offsets_expose_local_targets_too() {
        let source = "前 [本地](notes/a.md) 后";
        let layout = layout(source);
        let link_start = source.find("本地").unwrap();
        let target = layout.link_at(link_start).expect("local target");
        assert_eq!(target.destination.as_ref(), "notes/a.md");
        assert_eq!(target.kind, crate::core::markdown::LinkKind::Local);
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
    fn reference_definition_lines_render_like_links_and_stay_editable() {
        let source = "[ref]: https://example.com/ref \"标题\"\n\nbody\n";
        let layout = layout(source);
        let row = layout.row(0);
        assert_eq!(row.kind, RowKind::ReferenceDefinition);
        assert!(!row.readonly);
        let label = row
            .spans
            .iter()
            .find(|span| !span.marker)
            .expect("label span");
        assert!(label.link);
        assert_eq!(row.text.get(label.range.clone()), Some("ref"));
        let target = label.url.as_ref().expect("classified target");
        assert_eq!(target.destination.as_ref(), "https://example.com/ref");
        let hidden: String = row
            .spans
            .iter()
            .filter(|span| span.marker)
            .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
            .collect();
        assert_eq!(hidden, "[]: https://example.com/ref \"标题\"");
        assert!(layout.is_editable_range(&(0..1)));
    }

    #[test]
    fn reference_definition_collapses_to_its_label() {
        let source = "[青子链接]: ./picture.jpg\n\nbody\n";
        let layout = layout(source);
        let row = layout.row(0);
        assert!(!row.readonly);
        let visible: String = row
            .spans
            .iter()
            .filter(|span| !span.marker)
            .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
            .collect();
        assert_eq!(visible, "青子链接");
        let hidden: String = row
            .spans
            .iter()
            .filter(|span| span.marker)
            .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
            .collect();
        assert_eq!(hidden, "[]: ./picture.jpg");
        let label = row.spans.iter().find(|span| !span.marker).unwrap();
        assert!(label.link);
        let target = label.url.as_ref().expect("local target");
        assert_eq!(target.kind, markdown::LinkKind::Local);
        assert_eq!(target.destination.as_ref(), "./picture.jpg");
    }

    #[test]
    fn reference_definition_reveals_its_target_on_the_caret_row() {
        let source = "[ref]: ./a.md\n\nbody\n";
        let layout = layout(source);
        let row = layout.row(0);
        let suffix = row.spans.last().expect("suffix marker");
        assert!(suffix.marker);
        assert!(
            visible_markers_for_caret(&row, 1).contains(&suffix.range),
            "the hidden destination must reveal while the caret edits the row"
        );
    }

    #[test]
    fn reference_definition_takes_the_incremental_edit_path() {
        let source = "[ref]: https://example.com\n\nbody\n";
        let mut layout = layout(source);
        let at = source.find("example").unwrap();
        let edit = layout
            .apply_local_edit(at..at, "www.")
            .expect("the definition must stay on the incremental path");
        assert_eq!(edit.byte_delta, 4);
        assert_eq!(layout.row(0).kind, RowKind::ReferenceDefinition);
        assert_eq!(layout.row(0).text, "[ref]: https://www.example.com");
        assert!(
            layout
                .row(0)
                .spans
                .iter()
                .any(|span| span.link && !span.marker)
        );
        assert!(layout.is_editable_range(&(0..1)));
    }

    #[test]
    fn reference_definition_suffix_edits_stay_incremental() {
        let source = "[ref]: https://example.com/a\n\nbody\n";
        let mut layout = layout(source);
        let at = source.find("example").unwrap();
        let edit = layout
            .apply_local_edit(at..at + 7, "")
            .expect("delete inside the destination");
        assert_eq!(edit.byte_delta, -7);
        assert_eq!(layout.row(0).text, "[ref]: https://.com/a");

        let end = layout.row(0).source_end();
        let edit = layout
            .apply_local_edit(end..end, "b")
            .expect("append to the destination");
        assert_eq!(edit.byte_delta, 1);
        assert_eq!(layout.row(0).text, "[ref]: https://.com/ab");

        // Inserting at the closing bracket extends the visible label.
        let label_end =
            layout.row(0).source_start() + layout.row(0).spans.last().unwrap().range.start;
        let edit = layout
            .apply_local_edit(label_end..label_end, "x")
            .expect("insert before the closing bracket");
        assert_eq!(edit.byte_delta, 1);
        assert_eq!(layout.row(0).text, "[refx]: https://.com/ab");
    }

    #[test]
    fn quoted_reference_definition_hides_its_container_prefix() {
        let source = "> [ref]: ./a.md\n\nbody\n";
        let layout = layout(source);
        let row = layout.row(0);
        assert!(!row.readonly);
        assert_eq!(row.quote_depth, 1);
        assert!(
            row.spans.iter().any(|span| {
                span.marker
                    && row
                        .text
                        .get(span.range.clone())
                        .is_some_and(|text| text.starts_with("> "))
            }),
            "the quote marker must stay a hidden marker: {:?}",
            row.spans
        );
    }

    #[test]
    fn definition_like_paragraph_continuation_stays_editable() {
        // A link reference definition cannot interrupt a paragraph, so this
        // second line is prose. The old line-based heuristic made it a
        // read-only placeholder.
        let source = "foo\n[bar]: baz\n";
        let layout = layout(source);
        assert_eq!(layout.row(0).kind, RowKind::Paragraph);
        assert_eq!(layout.row(1).kind, RowKind::Paragraph);
        assert!(!layout.row(1).readonly);
        assert!(layout.is_editable_range(&(4..5)));
    }

    #[test]
    fn reference_definition_title_on_the_next_line_renders_as_a_link() {
        let source = "[ref]: https://example.com\n  \"标题\"\n\nbody\n";
        let doc = markdown::parse(source);
        assert_eq!(doc.reference_definitions().len(), 1);
        assert_eq!(
            doc.reference_definitions()[0].title.as_deref(),
            Some("标题")
        );
        let layout = WysiwygLayout::build(source, &doc);
        assert_eq!(layout.row(0).kind, RowKind::ReferenceDefinition);
        assert_eq!(layout.row(1).kind, RowKind::ReferenceDefinition);
        assert!(!layout.row(1).readonly);
        assert!(layout.row(1).spans.iter().all(|span| span.link));
    }

    #[test]
    fn reference_definition_inside_quote_keeps_the_quote_depth() {
        let source = "> [ref]: https://example.com\n\nbody\n";
        let layout = layout(source);
        assert_eq!(layout.row(0).kind, RowKind::ReferenceDefinition);
        assert!(!layout.row(0).readonly);
        assert_eq!(layout.row(0).quote_depth, 1);
    }

    #[test]
    fn definition_syntax_inside_a_code_fence_is_not_metadata() {
        let source = "```\n[ref]: https://example.com\n```\n";
        let layout = layout(source);
        assert_eq!(layout.row(1).kind, RowKind::CodeBlock);
        assert!(!layout.row(1).readonly);
    }

    #[test]
    fn footnote_definition_renders_in_place_with_an_editable_body() {
        let source = "[^a]: note body\n\nref[^a]\n";
        let layout = layout(source);
        let row = layout.row(0);
        assert_eq!(row.kind, RowKind::FootnoteDefinition);
        assert!(!row.readonly);
        let info = row.footnote.as_ref().expect("footnote info");
        assert_eq!(info.number, Some(1));
        assert_eq!(
            source
                .get(row.source_start() + info.prefix.start..row.source_start() + info.prefix.end),
            Some("[^a]:")
        );

        // The whole definition line is ordinary editable source now, including
        // the `[^label]:` prefix. The prefix only hides on inactive rows.
        assert!(layout.is_editable_range(&(0..1)));
        assert!(!layout.is_readonly_at(2));
        assert!(!layout.is_readonly_at(source.find("note").unwrap()));
        let body = source.find("note").unwrap();
        assert!(layout.is_editable_range(&(body..body)));
        assert!(layout.is_editable_range(&(body..body + 1)));

        // The prefix is source on the caret row. The reveal covers the whole
        // row, not just the prefix bytes under the caret.
        for caret in [body, info.prefix.end] {
            let markers = visible_markers_for_caret(&row, caret);
            assert!(
                markers
                    .iter()
                    .any(|range| range.start <= info.prefix.start && range.end >= info.prefix.end),
                "the caret row must reveal the definition source: {markers:?}"
            );
        }
        assert!(layout.is_editable_range(
            &(row.source_start() + info.prefix.start..row.source_start() + info.prefix.end)
        ));
    }

    #[test]
    fn empty_footnote_label_stays_in_the_footnote_card() {
        // pulldown-cmark parses an empty footnote label as a link reference
        // definition named `^`. While the user clears/types a label the row
        // must keep its footnote identity instead of flipping to a link.
        for (source, expected_prefix) in [("[^]: note\n", "[^]:"), ("[^  ]: note\n", "[^  ]:")] {
            let built = layout(source);
            let row = built.row(0);
            assert_eq!(row.kind, RowKind::FootnoteDefinition);
            assert!(row.footnote_body);
            assert!(!row.readonly);
            let info = row.footnote.as_ref().expect("synthetic footnote info");
            assert_eq!(info.label, "");
            assert_eq!(info.number, None);
            assert_eq!(source.get(info.prefix.clone()), Some(expected_prefix));
            assert!(built.is_editable_range(&(0..info.prefix.end)));
            assert!(!built.is_readonly_at(info.prefix.start));
            assert!(
                visible_markers_for_caret(&row, info.prefix.start + 1)
                    .iter()
                    .any(|range| range.start <= info.prefix.start && range.end >= info.prefix.end)
            );
            // Editing the label must reparse: only a full parse can turn the
            // temporary link-definition shape back into a GFM footnote.
            assert!(built.clone().apply_local_edit(2..2, "b").is_none());
        }

        let quoted = "> [^]: note\n";
        let quoted_layout = layout(quoted);
        let row = quoted_layout.row(0);
        assert_eq!(row.kind, RowKind::FootnoteDefinition);
        assert_eq!(
            quoted.get(row.footnote.as_ref().unwrap().prefix.clone()),
            Some("> [^]:")
        );

        // A normal link definition keeps its link row.
        let normal = layout("[ref]: note\n");
        assert_eq!(normal.row(0).kind, RowKind::ReferenceDefinition);
        // Filling the label reparses as a real footnote.
        let filled = layout("[^b]: note\n");
        assert_eq!(filled.row(0).kind, RowKind::FootnoteDefinition);
        assert_eq!(filled.row(0).footnote.as_ref().unwrap().label, "b");
    }

    #[test]
    fn footnote_definition_continuation_lines_stay_editable_prose() {
        let source = "[^a]: first\n  second\n\nref[^a]\n";
        let layout = layout(source);
        assert_eq!(layout.row(0).kind, RowKind::FootnoteDefinition);
        assert_eq!(layout.row(1).kind, RowKind::Paragraph);
        assert!(
            !layout.row(1).footnote_body,
            "two spaces are not a footnote continuation"
        );
        let second = source.find("second").unwrap();
        assert!(layout.is_editable_range(&(second..second + 1)));
    }

    #[test]
    fn enter_in_footnote_body_inserts_four_space_continuation() {
        let source = "[^a]: first\n\nref[^a]\n";
        let caret = "[^a]: first".len();
        for document in ["[^a]: note\n", "[^a]: note"] {
            let line_end = document.find('\n').unwrap_or(document.len());
            assert_eq!(
                enter_edit(document, line_end)
                    .expect("single-line footnote edit")
                    .replacement,
                "\n    "
            );
        }
        let edit = enter_edit(source, caret).expect("footnote continuation edit");
        assert_eq!(edit.range, caret..caret);
        assert_eq!(edit.replacement, "\n    ");
        assert_eq!(edit.cursor_after, caret + 5);
        assert_eq!(edit.anchor_after, caret + 5);
        assert_eq!(block_continuation(source, caret).as_deref(), Some("\n    "));

        let mut edited = source.to_owned();
        edited.replace_range(edit.range, &edit.replacement);
        edited.insert_str(edit.cursor_after, "second");
        assert_eq!(edited, "[^a]: first\n    second\n\nref[^a]\n");
        let built = layout(&edited);
        assert_eq!(built.row(0).kind, RowKind::FootnoteDefinition);
        assert!(built.row(0).footnote_body);
        assert_eq!(built.row(1).kind, RowKind::Paragraph);
        assert!(built.row(1).footnote_body);
        assert_eq!(built.row(1).text, "    second");
    }

    #[test]
    fn enter_in_footnote_continuation_and_containers_keeps_the_prefix() {
        let continued = "[^a]: first\n    second\n\nref[^a]\n";
        let caret = continued.find("second").unwrap() + "second".len();
        assert_eq!(
            enter_edit(continued, caret)
                .expect("continuation edit")
                .replacement,
            "\n    "
        );

        for (source, expected) in [
            ("> [^a]: first\n\nref[^a]\n", "\n>     "),
            ("- [^a]: first\n\nref[^a]\n", "\n      "),
            ("  > [^a]: first\n\nref[^a]\n", "\n  >     "),
        ] {
            let caret = source.find("first").unwrap() + "first".len();
            let edit = enter_edit(source, caret).expect("container footnote edit");
            assert_eq!(edit.replacement, expected);
            let mut edited = source.to_owned();
            edited.replace_range(edit.range, &edit.replacement);
            edited.insert_str(edit.cursor_after, "second");
            let built = layout(&edited);
            let body = built
                .rows
                .iter()
                .find(|row| row.text.ends_with("second"))
                .expect("indented footnote continuation row");
            assert!(body.footnote_body, "{source:?} -> {edited:?}");
        }

        let quoted = "> [^a]: first\n>     second\n\nref[^a]\n";
        let caret = quoted.find("second").unwrap() + "second".len();
        assert_eq!(
            enter_edit(quoted, caret)
                .expect("quoted continuation edit")
                .replacement,
            "\n>     "
        );
    }

    #[test]
    fn enter_on_unclosed_fence_opening_line_inserts_matching_closing_fence() {
        for (source, expected, cursor_after) in [
            ("```rust", "```rust\n\n```", 8),
            ("```", "```\n\n```", 4),
            ("~~~py", "~~~py\n\n~~~", 6),
            ("  ```rust", "  ```rust\n  \n  ```", 12),
            ("> ```rust", "> ```rust\n> \n> ```", 12),
            ("- ```rust", "- ```rust\n  \n  ```", 12),
            ("> - ```rust", "> - ```rust\n>   \n>   ```", 16),
        ] {
            let caret = source.len();
            let edit = fence_enter(source, caret).unwrap_or_else(|| panic!("{source:?}"));
            assert_eq!(edit.range, caret..caret);
            assert_eq!(edit.cursor_after, cursor_after, "{source:?}");
            assert_eq!(edit.anchor_after, cursor_after, "{source:?}");
            let mut edited = source.to_owned();
            edited.replace_range(edit.range, &edit.replacement);
            assert_eq!(edited, expected, "{source:?}");
            assert_eq!(
                edited
                    .get(cursor_after..)
                    .and_then(|rest| rest.chars().next()),
                Some('\n'),
                "the caret sits at the end of the inserted body line"
            );
        }

        let longer = "````rust";
        assert_eq!(
            fence_enter(longer, longer.len())
                .expect("four-backtick fence")
                .replacement,
            "\n\n````"
        );

        // An unclosed block with existing following lines closes at the caret;
        // the display text below the caret returns outside the code block.
        let unclosed = "> ```rust\n> code\n";
        let caret = "> ```rust".len();
        let edit = fence_enter(unclosed, caret).expect("unclosed quoted fence");
        assert_eq!(edit.replacement, "\n> \n> ```");
        let mut edited = unclosed.to_owned();
        edited.replace_range(edit.range, &edit.replacement);
        assert_eq!(edited, "> ```rust\n> \n> ```\n> code\n");
    }

    #[test]
    fn fence_enter_skips_closed_blocks_non_opening_lines_and_invalid_fences() {
        for source in [
            "```rust\ncode\n```\n",
            "> ```rust\n> code\n> ```\n",
            "-   ```rust\n    code\n    ```\n",
            "~~~\ncode\n~~~\n",
        ] {
            let caret = source.find('\n').expect("opening line");
            assert!(fence_enter(source, caret).is_none(), "{source:?}");
        }

        let closed = "```\ncode\n```";
        let code_end = closed.find("code").unwrap() + "code".len();
        assert!(fence_enter(closed, code_end).is_none());
        let closing_end = closed.rfind("```").unwrap() + 3;
        assert!(fence_enter(closed, closing_end).is_none());

        assert!(fence_enter("```rust", 3).is_none(), "caret is mid-line");
        assert!(
            fence_enter("``` a ` b", "``` a ` b".len()).is_none(),
            "a backtick in the info string is not an opening fence"
        );
        assert!(
            fence_enter("    ```", 7).is_none(),
            "four-space indentation is indented code, not a fence"
        );
        assert!(fence_enter("a ```", 5).is_none());
        assert!(fence_enter("plain", 5).is_none());
    }

    #[test]
    fn footnote_enter_keeps_empty_continuation_in_card_until_next_enter() {
        let source = "[^a]: 第一段";
        let first = enter_edit(source, source.len()).expect("first footnote Enter");
        assert_eq!(first.replacement, "\n    ");
        let continued = format!("{source}{}", first.replacement);
        let built = layout(&continued);
        let empty_line = built.row(1);
        assert_eq!(empty_line.text, "    ");
        assert_eq!(empty_line.kind, RowKind::Blank);
        assert!(
            empty_line.footnote_body,
            "the automatic continuation line keeps the footnote background"
        );

        let exit = empty_footnote_exit(&continued, continued.len())
            .expect("second Enter removes the continuation spaces");
        assert_eq!(exit.range, source.len() + 1..continued.len());
        assert_eq!(exit.replacement, "");
        assert_eq!(exit.cursor_after, source.len() + 1);
        let mut after = continued;
        after.replace_range(exit.range, &exit.replacement);
        assert_eq!(after, "[^a]: 第一段\n");
        let built = layout(&after);
        assert!(!built.row(1).footnote_body);
        assert!(!built.row(1).is_marker_at(0));
    }

    #[test]
    fn footnote_enter_keeps_nested_blocks_and_exits_without_body() {
        let nested_list = "[^a]: first\n    - item\n\nref[^a]\n";
        let caret = nested_list.find("item").unwrap() + "item".len();
        let edit = enter_edit(nested_list, caret).expect("nested list continuation");
        assert_eq!(edit.replacement, "\n    - ");

        assert!(enter_edit("[^a]:", "[^a]:".len()).is_none());
        assert!(
            enter_edit("[^a]: first\n    ", "[^a]: first\n    ".len()).is_none(),
            "an empty continuation line exits the footnote without adding spaces"
        );
        assert!(
            enter_edit("[^a]: first", 2).is_none(),
            "Enter inside the definition prefix stays a plain newline"
        );

        let fenced = "```\n[^a]: first\n```\n";
        let caret = fenced.find("first").unwrap() + "first".len();
        assert!(enter_edit(fenced, caret).is_none());
    }

    #[test]
    fn footnote_card_uses_prefixed_blank_separators() {
        // A blank separator keeps the card only when every intermediate blank
        // line carries the expected continuation indentation.
        let prefixed = "[^a]: first\n    \n    second\n";
        let built = layout(prefixed);
        assert!(built.row(1).footnote_body);
        assert!(built.row(2).footnote_body);

        let prefixed_multi = "[^a]: first\n    \n    \n    second\n";
        let built = layout(prefixed_multi);
        assert!(built.row(1).footnote_body);
        assert!(built.row(2).footnote_body);
        assert!(built.row(3).footnote_body);

        let empty = "[^a]: first\n\n    second\n";
        let built = layout(empty);
        assert!(!built.row(1).footnote_body);
        assert!(!built.row(2).footnote_body);

        let mixed = "[^a]: first\n    \n\n    second\n";
        let built = layout(mixed);
        assert!(built.row(1).footnote_body);
        assert!(!built.row(2).footnote_body);
        assert!(!built.row(3).footnote_body);

        let multiple = "[^a]: first\n\n\n    new\n    next\n\n[^b]: other\n";
        let built = layout(multiple);
        assert!(built.row(0).footnote_body);
        assert!(!built.row(1).footnote_body);
        assert!(!built.row(2).footnote_body);
        assert!(!built.row(3).footnote_body);
        assert!(!built.row(4).footnote_body);
        assert!(built.row(6).footnote_body);

        let spaces = "[^a]: first\n\n\n    ";
        let built = layout(spaces);
        assert!(!built.row(2).footnote_body);
        assert!(!built.row(3).footnote_body);
        assert!(empty_footnote_exit(spaces, spaces.len()).is_none());
    }

    #[test]
    fn unindented_footnote_lazy_line_is_an_ordinary_paragraph() {
        let source = "[^a]: first\nsecond\n\nref[^a]\n";
        let built = layout(source);
        assert_eq!(built.row(0).kind, RowKind::FootnoteDefinition);
        assert!(built.row(0).footnote_body);
        assert_eq!(built.row(1).kind, RowKind::Paragraph);
        assert!(!built.row(1).footnote_body);

        // An indented line in the same lazy paragraph stays outside the card
        // too, and an unprefixed blank separator closes the card.
        let mixed = "[^a]: first\nsecond\n    third\n\n    fourth\n\nref[^a]\n";
        let built = layout(mixed);
        assert!(!built.row(1).footnote_body);
        assert!(!built.row(2).footnote_body);
        assert!(!built.row(4).footnote_body);

        let caret = source.find("second").unwrap() + "second".len();
        assert!(
            enter_edit(source, caret).is_none(),
            "an unindented continuation is ordinary prose on Enter"
        );
    }

    #[test]
    fn footnote_definition_in_a_quote_reveals_the_source_on_the_caret_row() {
        let source = "> [^a]: note\n\nref[^a]\n";
        let layout = layout(source);
        let row = layout.row(0);
        assert_eq!(row.kind, RowKind::FootnoteDefinition);
        assert_eq!(row.quote_depth, 1);
        let info = row.footnote.as_ref().expect("footnote info");
        let markers = visible_markers_for_caret(&row, info.prefix.end);
        assert!(
            markers
                .iter()
                .any(|range| { range.start <= info.prefix.start && range.end >= info.prefix.end }),
            "the caret row must reveal the definition source: {markers:?}"
        );
    }

    #[test]
    fn raw_html_rows_use_the_normal_text_metrics() {
        assert_eq!(
            row_metrics(RowKind::RawHtml),
            row_metrics(RowKind::Paragraph),
            "literal HTML must not read as a code card"
        );
    }

    #[test]
    fn footnote_body_takes_the_incremental_edit_path() {
        let source = "[^a]: note\n\nref[^a]\n";
        let mut layout = layout(source);
        let body = source.find("note").unwrap();
        let edit = layout
            .apply_local_edit(body..body, "x")
            .expect("the body must stay on the incremental path");
        assert_eq!(edit.byte_delta, 1);
        assert_eq!(layout.row(0).text, "[^a]: xnote");
        assert_eq!(layout.row(0).kind, RowKind::FootnoteDefinition);
        assert!(layout.is_editable_range(&(0..1)));
    }

    #[test]
    fn footnote_prefix_offsets_follow_incremental_edits() {
        let source = "ref[^a]\n\n[^a]: note body\n";
        let mut layout = layout(source);
        let prefix = source.find("[^a]:").unwrap();
        let body = source.find("note").unwrap();

        // Inserting above the definition must move the prefix and the jump
        // target with the row; the row-local relative prefix carries the
        // reveal and badge geometry.
        layout
            .apply_local_edit(0..0, "X")
            .expect("incremental insert");
        let shifted_prefix = prefix + 1;
        assert!(layout.readonly_ranges().is_empty());
        assert!(!layout.is_readonly_at(shifted_prefix));
        assert!(layout.is_editable_range(&(shifted_prefix..shifted_prefix + 5)));
        assert!(layout.is_editable_range(&(body + 1..body + 2)));
        assert_eq!(
            layout.footnote_definition_offset("a"),
            Some(shifted_prefix + 5)
        );
        assert_eq!(
            layout.footnote_reference_offset("a"),
            Some(source.find("[^a]").unwrap() + 1)
        );

        // Deleting above the definition shrinks the offsets again.
        layout
            .apply_local_edit(0..1, "")
            .expect("incremental delete");
        assert!(layout.readonly_ranges().is_empty());
        assert!(!layout.is_readonly_at(prefix + 4));
        assert!(layout.is_editable_range(&(prefix..prefix + 5)));
        assert!(layout.is_editable_range(&(body - 1..body)));
        assert!(layout.is_editable_range(&(body..body + 1)));
        assert_eq!(layout.footnote_definition_offset("a"), Some(prefix + 5));
        assert_eq!(
            layout.footnote_reference_offset("a"),
            Some(source.find("[^a]").unwrap())
        );
    }

    #[test]
    fn footnote_empty_body_stays_editable_after_an_edit_above() {
        let source = "ref[^a]\n\n[^a]:\n";
        let mut layout = layout(source);
        let prefix = source.find("[^a]:").unwrap();
        layout
            .apply_local_edit(0..1, "")
            .expect("incremental delete");
        let body = prefix + 5 - 1;
        assert!(layout.is_editable_range(&(body..body)));
        layout
            .apply_local_edit(body..body, "x")
            .expect("the empty body must accept its first character");
        let row = layout
            .rows
            .iter()
            .find(|row| row.footnote.is_some())
            .expect("definition row");
        assert_eq!(row.kind, RowKind::FootnoteDefinition);
        assert_eq!(row.text, "[^a]:x");
        assert!(!layout.is_readonly_at(prefix - 1));
        assert_eq!(layout.footnote_definition_offset("a"), Some(body));
    }

    #[test]
    fn footnote_prefix_shifts_after_a_table_cell_edit_above() {
        let source = "| A | B |\n| - | - |\n| a | b |\n\n[^a]: note\n\nref[^a]\n";
        let mut layout = layout(source);
        let prefix = source.find("[^a]:").unwrap();
        let cell = source.find("| a |").unwrap() + 2;
        layout
            .apply_local_edit(cell..cell, "X")
            .expect("table cell edit");
        assert!(
            layout
                .readonly_ranges()
                .iter()
                .all(|range| !range.contains(&(prefix + 1)))
        );
        assert!(!layout.is_readonly_at(prefix + 1));
        assert!(layout.is_editable_range(&(prefix + 1..prefix + 6)));
        assert!(layout.is_editable_range(&(prefix + 6..prefix + 7)));
        assert_eq!(layout.footnote_definition_offset("a"), Some(prefix + 6));
    }

    #[test]
    fn footnote_prefix_shifts_when_a_newline_is_inserted_above() {
        let source = "intro\n\n[^a]: note\n";
        let mut layout = layout(source);
        let prefix = source.find("[^a]:").unwrap();
        layout
            .apply_local_edit(5..5, "\n")
            .expect("incremental newline");
        assert!(layout.readonly_ranges().is_empty());
        assert!(!layout.is_readonly_at(prefix + 1));
        assert!(layout.is_editable_range(&(prefix + 1..prefix + 6)));
        assert!(layout.is_editable_range(&(prefix + 6..prefix + 7)));
        assert_eq!(layout.footnote_definition_offset("a"), Some(prefix + 6));
    }

    #[test]
    fn footnote_definition_label_edit_keeps_citations_literal() {
        // Renaming a definition label does not rewrite citations in this
        // phase; references to the old label fall back to plain text after the
        // full reparse, while the renamed definition keeps parsing as a card.
        let source = "ref[^a]\n\n[^b]: note\n";
        let layout = layout(source);
        let row = layout
            .rows
            .iter()
            .find(|row| row.text == "[^b]: note")
            .expect("definition row");
        let info = row.footnote.as_ref().expect("footnote info");
        assert_eq!(info.label, "b");
        assert_eq!(layout.footnote_reference_offset("a"), Some(3));
        assert_eq!(layout.footnote_reference_offset("b"), None);
        let body = source.find("note").unwrap();
        assert_eq!(
            layout.footnote_definition_offset("b"),
            Some(source.find("[^b]:").unwrap() + 5)
        );
        assert!(layout.is_editable_range(&(body..body + 4)));
        assert!(
            layout.row(0).spans.iter().all(|span| !span.footnote),
            "an undefined citation stays literal text"
        );
    }

    #[test]
    fn footnote_body_rows_share_the_definition_card() {
        let source = "[^a]: first\n    second\n    \n    third\n\n[^b]: other\n";
        let layout = layout(source);
        let flags: Vec<(&str, bool)> = (0..layout.rows.len())
            .map(|index| {
                let row = layout.rows.raw_row(index);
                (row.text.as_str(), row.footnote_body)
            })
            .collect();
        assert_eq!(
            flags,
            vec![
                ("[^a]: first", true),
                ("    second", true),
                // Blank separators prefixed with the continuation indent stay
                // in the same card; unprefixed trailing separators do not.
                ("    ", true),
                ("    third", true),
                ("", false),
                ("[^b]: other", true),
                ("", false),
            ]
        );
        assert!(layout.row(0).footnote.is_some());
        assert!(layout.row(5).footnote.is_some());
    }

    #[test]
    fn footnote_multiline_body_keeps_one_card_and_hides_continuation_indent() {
        let source = "   [^a]: 第一段\n    \n       第二段\n";
        let built = layout(source);
        assert!(built.row(0).footnote_body);
        assert!(
            built.row(1).footnote_body,
            "a prefixed blank separator stays inside the footnote card"
        );
        let second = built.row(2);
        assert!(second.footnote_body);
        assert!(
            second.is_marker_at(0),
            "the four-space container indent is hidden"
        );
        assert!(
            !second.is_marker_at(4),
            "extra paragraph indentation stays visible"
        );
        assert!(
            visible_markers_for_caret(&second, 8)
                .iter()
                .any(|range| range == &(0..4)),
            "the caret row reveals the hidden continuation indent"
        );

        // Top-level leading spaces before the definition marker are not a
        // container, so Enter still adds only the four-space continuation.
        assert_eq!(
            enter_edit("   [^a]: first", "   [^a]: first".len())
                .expect("indented definition enter")
                .replacement,
            "\n    "
        );
    }

    #[test]
    fn footnote_definition_rows_shift_right_by_the_badge_width() {
        let source = "[^a]: first line\n    second line\n\nref[^a]\n";
        let layout = layout(source);
        let block_left = layout.block_left();
        let first = layout.row(0);
        let second = layout.row(1);
        assert_eq!(first.kind, RowKind::FootnoteDefinition);
        assert!(first.footnote_body);
        assert!(second.footnote_body);
        assert!(
            (first.content_x - (block_left + FOOTNOTE_BADGE_WIDTH)).abs() < 0.01,
            "the whole definition shifts right by the hanging badge width"
        );
        assert!(
            (second.content_x - first.content_x).abs() < 0.01,
            "continuation rows share the definition text column"
        );
        let visible = visible_markers_for_caret(&first, 0);
        assert!(
            (first.visible_text_start(&visible, 0) - block_left).abs() < 0.01,
            "the revealed definition prefix starts on the plain-text column"
        );
        let paragraph = layout
            .rows
            .iter()
            .find(|row| row.text == "ref[^a]")
            .expect("ordinary paragraph");
        assert!((paragraph.content_x - block_left).abs() < 0.01);
    }

    #[test]
    fn footnote_reference_offset_points_at_the_first_citation() {
        let source = "intro\n\n[^a]: note\n\ntext[^a] and [^a] again\n";
        let first_layout = layout(source);
        let first = source.find("text[^a]").unwrap() + "text".len();
        assert_eq!(first_layout.footnote_reference_offset("a"), Some(first));
        assert_eq!(first_layout.footnote_reference_offset("missing"), None);

        // A reference in another definition's body is a real citation; the
        // definition marker itself is not.
        let nested_source = "[^a]: see [^b]\n\nref[^a]\n\n[^b]: b\n";
        let nested_layout = layout(nested_source);
        assert_eq!(
            nested_layout.footnote_reference_offset("b"),
            Some(nested_source.find("see [^b]").unwrap() + "see ".len())
        );

        // Escaped syntax stays literal text.
        let escaped_source = "literal \\[^a] text\n\n[^a]: note\n";
        let escaped_layout = layout(escaped_source);
        assert_eq!(escaped_layout.footnote_reference_offset("a"), None);
    }

    #[test]
    fn footnote_citations_use_an_atomic_superscript_chip() {
        let source = "text[^1] after\n\n[^1]: note\n";
        let layout = layout(source);
        let row = layout.row(0);
        let span = row
            .spans
            .iter()
            .find(|span| span.footnote)
            .expect("footnote span");
        assert!(span.marker);
        assert_eq!(span.footnote_number, Some(1));
        let chip = row
            .footnote_chip_width(span)
            .expect("resolved citations reserve a chip");
        assert!(chip > 0.0 && chip < row.char_width * 4.0);

        // Inactive rows reserve only the superscript width; offsets inside
        // the citation snap to its source start.
        let start = row.x_at_local_in_line_visible(span.range.start, 0, &[]);
        let end = row.x_at_local_in_line_visible(span.range.end, 0, &[]);
        assert!((end - start - chip).abs() < 0.01);
        assert_eq!(
            row.local_at_x_in_line_visible(start + chip / 2.0, 0, &[]),
            span.range.start
        );

        // A caret elsewhere on the line keeps the superscript chip; moving
        // onto the citation reveals the full source width.
        let far = visible_markers_for_caret(&row, 0);
        assert!(
            !far.iter()
                .any(|range| { range.start <= span.range.start && range.end >= span.range.end })
        );
        let visible = visible_markers_for_caret(&row, span.range.start);
        let source_end = row.x_at_local_in_line_visible(span.range.end, 0, &visible);
        assert!(source_end > end + chip);

        // Wrapping treats the citation as one atomic chip: no visual line
        // boundary falls inside its source range.
        let wrapped = "aaaaaaaaaa[^1]bbbbbbbbbb\n\n[^1]: note\n";
        let wrapped = WysiwygLayout::build_with_font_wrap(
            wrapped,
            &markdown::parse(wrapped),
            1.0,
            FontMetrics::default(),
            Some(80.0),
        );
        let row = wrapped.row(0);
        let span = row
            .spans
            .iter()
            .find(|span| span.footnote)
            .expect("footnote span");
        for line in 0..row.line_count() {
            let visual = row.visual_line(line);
            assert!(
                !(span.range.start < visual.start && visual.start < span.range.end)
                    && !(span.range.start < visual.end && visual.end < span.range.end),
                "citation split across visual lines: {visual:?}"
            );
        }
    }

    #[test]
    fn footnote_references_in_table_cells_stay_source_text() {
        let source = "| a |\n| - |\n| x[^1] |\n\n[^1]: note\n";
        let layout = layout(source);
        let span = (0..layout.rows.len())
            .flat_map(|index| layout.rows[index].spans.iter())
            .find(|span| span.footnote)
            .expect("footnote span");
        // Table cells are painted from parser runs, so the source stays
        // visible there; only body rows become superscript chips.
        assert!(!span.marker);
        assert_eq!(span.footnote_number, Some(1));
    }

    #[test]
    fn footnote_label_and_definition_offsets_resolve() {
        let source = "ref[^a]\n\n[^a]: note\n";
        let first = layout(source);
        let at = source.find("[^a]").unwrap() + 2;
        assert_eq!(first.footnote_label_at(at), Some("a"));
        assert_eq!(first.footnote_label_at(at + 1), Some("a"));
        assert_eq!(first.footnote_label_at(at - 1), Some("a"));
        assert_eq!(first.footnote_label_at(0), None);
        assert_eq!(
            first.footnote_definition_offset("a"),
            Some(source.rfind("[^a]").unwrap() + "[^a]:".len())
        );
        assert_eq!(first.footnote_definition_offset("missing"), None);

        // A reference at the very start of the line still resolves.
        let leading = "[^a] start\n\n[^a]: note\n";
        let leading = layout(leading);
        assert_eq!(leading.footnote_label_at(0), Some("a"));
        assert_eq!(leading.footnote_label_at(1), Some("a"));
    }

    #[test]
    fn footnote_reference_lookup_skips_the_definition_prefix() {
        let source = "ref[^a]\n\n[^a]: see [^b]\n\n[^b]: note\n";
        let layout = layout(source);
        let reference = source.find("ref[^a]").unwrap() + 3;
        let prefix = source.find("[^a]:").unwrap();
        let nested = source.find("see [^b]").unwrap() + "see ".len();
        let plain = source.find("ref").unwrap();

        assert_eq!(layout.footnote_reference_label_at(reference), Some("a"));
        assert_eq!(layout.footnote_reference_label_at(nested), Some("b"));
        assert_eq!(layout.footnote_reference_label_at(prefix), None);
        assert_eq!(layout.footnote_reference_label_at(plain), None);
    }

    #[test]
    fn escaped_footnote_syntax_is_not_a_reference() {
        let source = "literal \\[^a] text\n";
        let layout = layout(source);
        let at = source.find("[^a]").unwrap() + 2;
        assert_eq!(layout.footnote_label_at(at), None);
    }

    #[test]
    fn unreferenced_footnote_definition_keeps_no_number() {
        let source = "[^a]: orphan note\n";
        let layout = layout(source);
        let info = layout.rows[0].footnote.as_ref().expect("footnote info");
        assert_eq!(info.number, None);
    }

    #[test]
    fn footnote_definition_inside_a_code_fence_is_not_metadata() {
        let source = "```\n[^a]: note\n```\n";
        let layout = layout(source);
        assert_eq!(layout.row(1).kind, RowKind::CodeBlock);
        assert!(layout.row(1).footnote.is_none());
    }

    #[test]
    fn raw_html_rows_are_visible_editable_text() {
        let source = "<div>raw</div>\n\n<span>inline</span>\n\n<script>alert(1)</script>\n";
        let layout = layout(source);
        let html = layout
            .rows
            .iter()
            .find(|row| row.text == "<div>raw</div>")
            .unwrap();
        assert_eq!(html.kind, RowKind::RawHtml);
        assert!(!html.readonly);
        assert!(html.spans.iter().all(|span| !span.marker));
        assert!(layout.is_editable_range(&(html.source_start()..html.source_start() + 1)));

        // Inline HTML at the start of a paragraph must not turn the line into
        // a literal HTML row.
        let inline = layout
            .rows
            .iter()
            .find(|row| row.text == "<span>inline</span>")
            .unwrap();
        assert_eq!(inline.kind, RowKind::Paragraph);
        assert!(layout.is_editable_range(&(inline.source_start()..inline.source_start() + 1)));

        // Script content stays visible source text and is never executed.
        assert!(
            layout
                .rows
                .iter()
                .any(|row| row.text == "<script>alert(1)</script>" && !row.readonly)
        );
    }

    #[test]
    fn raw_html_inside_a_quote_keeps_the_quote_depth() {
        let source = "> <div>x</div>\n\nafter\n";
        let layout = layout(source);
        let row = layout
            .rows
            .iter()
            .find(|row| row.text == "> <div>x</div>")
            .unwrap();
        assert_eq!(row.kind, RowKind::RawHtml);
        assert_eq!(row.quote_depth, 1);
        assert!(!row.readonly);
    }

    #[test]
    fn front_matter_rows_stay_literal_without_indent_or_tables() {
        let source =
            "---\ntags:\n  - a\n  > quoted\nnote: |\n  | x | y |\n  | - | - |\n---\n\nbody\n";
        let layout = layout(source);
        let front: Vec<RowView<'_>> = layout.rows.iter().take_while(|row| row.readonly).collect();
        assert_eq!(
            front.len(),
            8,
            "every line up to the closing fence is literal"
        );
        let base_x = front[0].content_x;
        for row in front {
            assert_eq!(row.kind, RowKind::FrontMatter, "{:?}", row.text);
            assert_eq!(
                row.content_x, base_x,
                "{:?} must stay in column 0",
                row.text
            );
            assert_eq!(row.quote_depth, 0, "{:?}", row.text);
            assert_eq!(row.list_depth, 0, "{:?}", row.text);
            assert!(
                row.table.is_none(),
                "{:?} must not become a table",
                row.text
            );
            assert!(
                row.spans.iter().all(|span| !span.marker),
                "{:?} must keep its raw text",
                row.text
            );
        }
        let body = layout
            .rows
            .iter()
            .find(|row| row.text == "body")
            .expect("body row");
        assert_eq!(body.kind, RowKind::Paragraph);
        assert!(!body.readonly);
        assert!(layout.is_editable_range(&(body.source_start()..body.source_end())));
    }

    #[test]
    fn block_scalar_dashes_keep_the_whole_front_matter_readonly() {
        let source = "---\ndesc: |\n  line1\n  ---\n  line2\n---\n\nbody\n";
        let layout = layout(source);
        let front: Vec<RowView<'_>> = layout.rows.iter().take_while(|row| row.readonly).collect();
        assert_eq!(front.len(), 6);
        assert!(
            front.iter().all(|row| row.kind == RowKind::FrontMatter),
            "an indented block-scalar fence must not create headings"
        );
        assert!(
            !layout
                .rows
                .iter()
                .any(|row| matches!(row.kind, RowKind::Heading(_)))
        );
        let body = layout
            .rows
            .iter()
            .find(|row| row.text == "body")
            .expect("body row");
        assert!(!body.readonly);
        assert!(layout.is_editable_range(&(body.source_start()..body.source_end())));
    }

    #[test]
    fn unterminated_or_indented_fences_are_not_front_matter() {
        for source in [
            "---\ntitle: Demo\n\nbody\n",
            "  ---\ntitle: Demo\n---\nbody\n",
        ] {
            let layout = layout(source);
            assert!(
                layout.rows.iter().all(|row| !row.readonly),
                "{source:?} must stay normal Markdown"
            );
            assert!(layout.readonly_ranges().is_empty());
        }
        let unterminated = layout("---\ntitle: Demo\n\nbody\n");
        assert_eq!(unterminated.row(0).kind, RowKind::Rule);
    }

    #[test]
    fn metadata_card_collapse_hides_only_painted_height() {
        let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---
body
";
        let mut layout = layout(source);
        let metadata = layout.metadata().expect("front matter");
        assert_eq!(metadata.lines, 9);
        assert!(metadata.collapsible());
        assert!(!metadata.collapsed);
        assert_eq!(metadata.visible_lines(), 9);
        assert_eq!(layout.rows.len(), 11, "trailing blank line row");
        assert_eq!(layout.row(9).text, "body");
        let expanded_body_top = layout.row(9).top();
        assert_eq!(
            layout.metadata_visible_end(),
            Some(layout.row(8).source_end()),
            "expanded metadata shows the closing fence"
        );
        assert_eq!(
            layout.metadata_collapse_end(),
            Some(layout.row(0).source_end()),
            "collapsing keeps only the opening fence row"
        );

        assert!(layout.set_metadata_collapsed(true));
        let metadata = layout.metadata().expect("front matter");
        assert!(metadata.collapsed);
        assert_eq!(metadata.visible_lines(), 1);
        assert!(!layout.row(0).hidden);
        assert!(layout.row(0).height > 0.0);
        for row in layout.rows.iter_range(1..9) {
            assert!(row.hidden, "{:?}", row.text);
            assert_eq!(row.height, 0.0, "{:?}", row.text);
        }
        assert_eq!(
            layout.metadata_visible_end(),
            Some(layout.row(0).source_end()),
            "the collapsed card is one header row"
        );
        // Hidden rows keep their source range and text so mapping/copy stays
        // byte-exact; only the painted height disappears.
        assert_eq!(layout.row(8).text, "---");
        assert_eq!(
            layout.row(9).top(),
            layout.row(0).top() + layout.row(0).height
        );
        assert!(layout.row(9).top() < expanded_body_top);
        assert!(
            layout
                .readonly_ranges()
                .iter()
                .any(|range| range.contains(&source.find("g: 7").unwrap())),
            "hidden metadata stays read-only"
        );

        // Width changes re-wrap every row; hidden rows must stay hidden.
        layout.rewrap(Some(240.0));
        assert!(layout.rows.iter_range(1..9).all(|row| row.hidden));
        assert_eq!(
            layout.row(9).top(),
            layout.row(0).top() + layout.row(0).height
        );

        assert!(layout.set_metadata_collapsed(false));
        assert!(
            layout
                .rows
                .iter()
                .all(|row| !row.hidden && row.height > 0.0)
        );
        assert_eq!(layout.row(9).top(), expanded_body_top);
    }

    #[test]
    fn collapsing_metadata_drops_hidden_lines_from_the_content_width() {
        let long = "x".repeat(200);
        let source = format!(
            "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: {long}
---
body
"
        );
        let mut layout = layout(&source);
        let expanded_width = layout.content_width;
        assert!(!layout.row(7).hidden);
        assert!(layout.set_metadata_collapsed(true));
        assert!(layout.row(7).hidden, "the long YAML line is hidden");
        assert!(
            layout.content_width < expanded_width,
            "hidden lines must not create horizontal scroll"
        );
    }

    #[test]
    fn metadata_cards_collapse_by_default_even_when_short() {
        let source = "---
a: 1
---
body
";
        let mut layout = layout(source);
        let metadata = layout.metadata().expect("front matter");
        assert_eq!(metadata.lines, 3);
        assert!(metadata.collapsible());
        assert!(!metadata.collapsed);
        assert!(layout.set_metadata_collapsed(true));
        assert_eq!(layout.metadata().expect("front matter").visible_lines(), 1);
        assert!(!layout.row(0).hidden);
        assert!(layout.row(1).hidden && layout.row(2).hidden);
        assert_eq!(
            layout.metadata_visible_end(),
            Some(layout.row(0).source_end())
        );
        assert!(layout.set_metadata_collapsed(false));
        assert!(layout.rows.iter().all(|row| !row.hidden));
    }

    #[test]
    fn caret_motion_skips_collapsed_metadata_rows() {
        let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---
body
";
        let mut layout = layout(source);
        layout.set_metadata_collapsed(true);
        let header_end = layout.row(0).source_end();
        let body = source.find("body").unwrap();

        // Leaving the card horizontally must not land in a zero-height row.
        assert_eq!(layout.move_caret(source, body, CaretMotion::Left), body);
        assert_eq!(
            layout.move_caret(source, header_end, CaretMotion::Right),
            header_end
        );
        assert_eq!(layout.move_caret(source, body, CaretMotion::WordLeft), body);

        // Vertical motion treats the collapsed block as one visual stop.
        assert_eq!(
            layout.row_for_offset(layout.move_caret(source, body, CaretMotion::Up)),
            0
        );
        assert_eq!(
            layout.row_for_offset(layout.move_caret(source, header_end, CaretMotion::Down)),
            9
        );
        assert_eq!(
            layout.row_for_offset(layout.move_caret(source, 0, CaretMotion::Down)),
            9,
            "the collapsed card is a single visual stop"
        );
        assert!(layout.row(8).hidden);
    }

    #[test]
    fn incomplete_table_prefix_is_an_editable_paragraph() {
        let source = "|";
        let layout = layout(source);
        assert_eq!(layout.row(0).kind, RowKind::Paragraph);
        assert!(!layout.row(0).readonly);
        assert!(layout.readonly_ranges().is_empty());
        assert!(layout.is_editable_range(&(0..1)));
        assert!(layout.is_editable_range(&(1..1)));
    }

    #[test]
    fn incomplete_table_prefix_after_a_table_is_not_readonly() {
        let source = "| a |\n| - |\n\n|\n";
        let layout = layout(source);
        let pipe = source.rfind('|').unwrap();
        let row = layout.row(layout.row_for_offset(pipe));
        assert_eq!(row.kind, RowKind::Paragraph);
        assert!(!row.readonly);
        assert!(layout.is_editable_range(&(pipe..pipe)));
        assert!(
            !layout
                .readonly_ranges()
                .iter()
                .any(|range| range.contains(&pipe))
        );
    }

    #[test]
    fn table_cell_editing_geometry_and_navigation() {
        let source = "| a | b |
| - | - |
| 1 | 2 |
";
        let layout = layout(source);
        let header = layout.row(0);
        let a = source.find('a').unwrap();
        let b = source.find('b').unwrap();
        let one = source.find('1').unwrap();
        let two = source.find('2').unwrap();

        assert_eq!(header.table_cell_at_offset(a), Some((0, 0)));
        assert_eq!(header.table_cell_at_offset(b), Some((1, 0)));
        assert_eq!(header.table_cell_at_x(header.content_x + 8.0).unwrap().0, 0);
        assert_eq!(
            header.table_cell_caret_x(0, 0),
            Some(header.content_x + 8.0)
        );
        assert_eq!(header.table_cell_raw_text(0), Some("a"));
        assert_eq!(
            header.table_cell_relative_x_padded(0, 1),
            header.table_cell_relative_x(0, 1),
            "leading cell padding must not shift the caret"
        );

        assert_eq!(layout.move_caret(source, a, CaretMotion::Right), a + 1);
        assert_eq!(
            layout.move_caret(source, a + 1, CaretMotion::Right),
            b,
            "Right at the cell end enters the next cell"
        );
        assert_eq!(
            layout.move_caret(source, b, CaretMotion::Left),
            a + 1,
            "Left at the cell start enters the previous cell end"
        );
        assert_eq!(layout.move_caret(source, a, CaretMotion::Left), a);
        assert_eq!(layout.move_caret(source, a, CaretMotion::LineStart), a);
        assert_eq!(layout.move_caret(source, a, CaretMotion::LineEnd), a + 1);
        assert_eq!(
            layout.move_caret(source, b + 1, CaretMotion::Right),
            one,
            "the header's last cell crosses into the first body cell"
        );
        assert_eq!(
            layout.move_caret(source, one, CaretMotion::Left),
            b + 1,
            "the first body cell crosses back to the header's last cell"
        );
        assert_eq!(
            layout.move_caret(source, a, CaretMotion::Left),
            a,
            "the first cell of the table keeps the caret"
        );
        assert_eq!(
            layout.move_caret(source, two + 1, CaretMotion::Right),
            two + 1,
            "the last cell of the table keeps the caret"
        );

        assert_eq!(layout.move_caret(source, one, CaretMotion::Up), a);
        assert_eq!(layout.move_caret(source, a, CaretMotion::Down), one);
        assert_eq!(layout.move_caret(source, b, CaretMotion::Down), two);

        assert_eq!(header.table_next_cell(a, true), Some(b));
        assert_eq!(header.table_next_cell(b, true), Some(one));
        assert_eq!(layout.row(2).table_next_cell(one, true), Some(two));
        assert_eq!(layout.row(2).table_next_cell(two, true), None);
        assert_eq!(layout.row(2).table_next_cell(one, false), Some(b));

        assert!(layout.is_editable_range(&(a..a + 1)));
        assert!(!layout.is_editable_range(&(0..1)));
        assert!(!layout.is_editable_range(
            &(source.find("| - |").unwrap()..source.find("| - |").unwrap() + 1)
        ));
        assert!(!layout.is_readonly_at(a));
        assert!(layout.is_readonly_at(0));
    }

    #[test]
    fn enter_on_the_last_table_row_appends_a_line_after_the_table() {
        // A table that ends the document without a trailing newline has no
        // row below its last body row, and the row's own newline is table
        // chrome, so Down cannot leave the table.
        let source = "| a | b |\n| - | - |\n| 1 | 2 |";
        let layout = layout(source);
        let two = source.rfind('2').unwrap();
        assert_eq!(layout.move_caret(source, two, CaretMotion::Down), two);

        let edit = layout
            .table_exit_edit(source, two)
            .expect("table exit edit");
        assert_eq!(edit.range, source.len()..source.len());
        assert_eq!(edit.replacement, "\n");
        let cursor_after = source.len() + 1;
        assert_eq!(edit.cursor_after, cursor_after);
        assert_eq!(edit.anchor_after, cursor_after);

        let updated = format!("{source}{}", edit.replacement);
        assert!(matches!(
            markdown::parse(&updated).blocks.last(),
            Some(markdown::Block::Table { .. })
        ));
        let updated_layout = self::layout(&updated);
        let row = updated_layout.row(updated_layout.row_for_offset(cursor_after));
        assert_eq!(row.kind, RowKind::Blank);
        assert_eq!(row.text, "");
        assert!(updated_layout.is_editable_range(&(cursor_after..cursor_after)));
    }

    #[test]
    fn table_exit_edit_only_applies_to_a_table_ending_the_document() {
        // A trailing newline already creates the empty line below the table,
        // so Down moves there and Enter keeps its normal behaviour.
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let layout = layout(source);
        let two = source.rfind('2').unwrap();
        assert!(layout.table_exit_edit(source, two).is_none());
        assert_eq!(
            layout.move_caret(source, two, CaretMotion::Down),
            source.len()
        );

        // A table followed by a prose line has a real target below it.
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\ntail";
        let layout = self::layout(source);
        let two = source.rfind('2').unwrap();
        assert!(layout.table_exit_edit(source, two).is_none());
        assert_ne!(layout.move_caret(source, two, CaretMotion::Down), two);

        // Only the final editable row may leave the table, and only from
        // inside a cell (never from table chrome or the delimiter row).
        let source = "| a | b |\n| - | - |\n| 1 | 2 |";
        let layout = self::layout(source);
        let a = source.find('a').unwrap();
        assert!(layout.table_exit_edit(source, a).is_none());
        assert!(layout.table_exit_edit(source, 0).is_none());
    }

    #[test]
    fn table_exit_edit_handles_a_header_only_table() {
        let source = "| a | b |\n| - | - |";
        let layout = layout(source);
        let b = source.find('b').unwrap();
        assert_eq!(layout.move_caret(source, b, CaretMotion::Down), b);
        let edit = layout
            .table_exit_edit(source, b)
            .expect("header-only table exit edit");
        assert_eq!(edit.range, source.len()..source.len());
        assert_eq!(edit.replacement, "\n");
    }

    #[test]
    fn table_exit_edit_keeps_quote_and_list_prefixes() {
        let source = "> | a | b |\n> | - | - |\n> | 1 | 2 |";
        let layout = layout(source);
        let two = source.rfind('2').unwrap();
        let edit = layout
            .table_exit_edit(source, two)
            .expect("quoted table exit edit");
        assert_eq!(edit.replacement, "\n> ");
        let updated = format!("{source}{}", edit.replacement);
        let updated_layout = self::layout(&updated);
        let row = updated_layout.row(updated_layout.row_for_offset(edit.cursor_after));
        assert_eq!(row.text, "> ");

        // A list item's continuation lines use the same indent as generated
        // table rows, so the new line stays inside the item.
        let source = "- | a | b |\n  | - | - |\n  | 1 | 2 |";
        let layout = self::layout(source);
        let two = source.rfind('2').unwrap();
        let edit = layout
            .table_exit_edit(source, two)
            .expect("listed table exit edit");
        assert_eq!(edit.replacement, "\n  ");
        let updated = format!("{source}{}", edit.replacement);
        let updated_layout = self::layout(&updated);
        let row = updated_layout.row(updated_layout.row_for_offset(edit.cursor_after));
        assert_eq!(row.kind, RowKind::Blank);
        assert!(updated_layout.is_editable_range(&(edit.cursor_after..edit.cursor_after)));
    }

    #[test]
    fn vertical_motion_into_a_table_lands_inside_a_cell() {
        let source = "before\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nafter\n";
        let layout = layout(source);
        // One row above the header: a blanket column-to-offset mapping used to
        // land on the leading pipe or cell padding, where the caret is not
        // painted and typing is rejected.
        let above = layout.row(1).source_start();
        let down = layout.move_caret(source, above, CaretMotion::Down);
        let header = layout.row(layout.row_for_offset(down));
        assert!(header.table.is_some(), "Down enters the table header");
        assert_eq!(header.table_cell_at_offset(down), Some((0, 0)));
        assert!(layout.is_editable_range(&(down..down)));

        // One row below the table: the last body row keeps the caret inside a
        // cell instead of on its trailing pipe.
        let body_row = layout.row_for_offset(source.find('1').unwrap());
        let below = layout.row(body_row + 1).source_start();
        let up = layout.move_caret(source, below, CaretMotion::Up);
        let body = layout.row(layout.row_for_offset(up));
        assert!(body.table.is_some(), "Up enters the last table row");
        assert!(body.table_cell_at_offset(up).is_some());
        assert!(layout.is_editable_range(&(up..up)));
    }

    #[test]
    fn table_chrome_carets_snap_to_the_nearest_cell_content() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |";
        let layout = layout(source);
        let a = source.find('a').unwrap();
        let two = source.rfind('2').unwrap();
        // The line-start byte before the leading pipe and the document end
        // after the trailing pipe have no editable cell; both used to hide
        // the caret.
        assert_eq!(layout.snap_table_caret(0), a);
        assert_eq!(layout.snap_table_caret(source.len()), two + 1);

        // Content and padding inside a cell keep their exact position.
        for offset in [a, a + 1, two, two + 1, source.len() - 1] {
            assert_eq!(layout.snap_table_caret(offset), offset);
        }

        // The newline terminating the table line is chrome too, while a
        // trailing newline after the table leaves an editable blank line.
        let with_newline = format!("{source}\n");
        let layout = self::layout(&with_newline);
        assert_eq!(layout.snap_table_caret(source.len()), two + 1);
        assert_eq!(
            layout.snap_table_caret(with_newline.len()),
            with_newline.len()
        );

        // A top-level offset outside any table is untouched.
        let prose = format!("before\n\n{source}");
        let layout = self::layout(&prose);
        let before = prose.find("before").unwrap();
        assert_eq!(layout.snap_table_caret(before), before);
    }

    #[test]
    fn table_chrome_snapping_handles_headers_and_quotes() {
        // A header-only table ends on its delimiter line; the header directly
        // above provides the nearest editable cell boundary.
        let source = "| a | b |\n| - | - |";
        let layout = layout(source);
        let b = source.find('b').unwrap();
        assert_eq!(layout.snap_table_caret(source.len()), b + 1);

        // A quoted table's block prefix is chrome as well.
        let source = "> | a | b |\n> | - | - |\n> | 1 | 2 |";
        let layout = self::layout(source);
        let a = source.find('a').unwrap();
        let two = source.rfind('2').unwrap();
        assert_eq!(layout.snap_table_caret(0), a);
        assert_eq!(layout.snap_table_caret(source.len()), two + 1);
    }

    #[test]
    fn horizontal_motion_across_a_table_line_stays_inside_a_cell() {
        let source = "before\n\n| a | b |\n| - | - |\n| 1 | 2 |\nafter";
        let layout = layout(source);
        let table_start = source.find('|').unwrap();
        let a = source.find('a').unwrap();
        let two = source.rfind('2').unwrap();
        let after = source.find("after").unwrap();

        // Right from the newline directly above the table used to enter the
        // leading pipe; Left from the first byte below the table used to
        // enter the trailing newline. Both left the caret invisible.
        assert_eq!(
            layout.move_caret(source, table_start - 1, CaretMotion::Right),
            a
        );
        assert_eq!(layout.move_caret(source, after, CaretMotion::Left), two + 1);
    }

    #[test]
    fn document_jumps_do_not_leave_the_caret_on_table_chrome() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |";
        let layout = layout(source);
        let a = source.find('a').unwrap();
        let two = source.rfind('2').unwrap();
        assert_eq!(layout.move_caret(source, two, CaretMotion::DocStart), a);
        assert_eq!(layout.move_caret(source, a, CaretMotion::DocEnd), two + 1);

        // A table followed by a trailing newline ends on the virtual blank
        // line, which stays a valid editable caret position.
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let layout = self::layout(source);
        let two = source.rfind('2').unwrap();
        assert_eq!(
            layout.move_caret(source, two, CaretMotion::DocEnd),
            source.len()
        );
    }

    #[test]
    fn trailing_space_in_a_table_cell_stays_editable() {
        // The parser trims cell padding, so the caret after a space typed at
        // the end of "a" sits between the content and the closing pipe. It
        // must stay in cell 0: the caret has to remain visible and the next
        // keystroke must land after the typed space instead of being
        // swallowed as padding.
        let source = "| a  | b |
| - | - |
| 1 | 2 |
";
        let layout = layout(source);
        let header = layout.row(0);
        let a = source.find('a').unwrap();
        let typed_space = a + 1;
        let caret = typed_space + 1;

        assert_eq!(header.table_cell_at_offset_for_caret(caret), Some((0, 3)));
        assert_eq!(header.table_cell_at_offset(caret), Some((0, 1)));
        assert_eq!(header.table_cell_padded_text(0), Some(" a  "));
        let input = header.table_cell_input_local(0, caret).expect("cell input");
        assert_eq!(&header.text[input.clone()], "a ");
        assert_eq!(
            header.source_start() + input.start,
            a,
            "hidden input starts at the trimmed content"
        );

        assert!(
            header.table_cell_relative_x_padded(0, 2) > header.table_cell_relative_x_padded(0, 1),
            "the caret must advance over the typed space"
        );
        assert!(layout.is_editable_range(&(caret..caret)));
        assert!(layout.is_editable_range(&(typed_space..caret)));
        assert_eq!(
            layout.move_caret(source, caret, CaretMotion::Left),
            typed_space
        );
        assert_eq!(
            layout.move_caret(source, caret, CaretMotion::Right),
            source.find('b').unwrap(),
            "Right after the typed trailing space enters the next cell"
        );
        assert_eq!(layout.table_snap_editable_offset(caret), caret);
        assert_eq!(
            header.table_next_cell(caret, true),
            Some(source.find('b').unwrap())
        );

        // Typing the next character after the space keeps it as cell content
        // and leaves the table's original padding untouched.
        let (range, replacement) = line_diff("a ", "a b").expect("insert b");
        assert_eq!(range, 2..2);
        assert_eq!(replacement, "b");
        let mut typed = source.to_owned();
        let at = header.source_start() + input.start + range.start;
        typed.replace_range(at..at, &replacement);
        assert!(typed.starts_with("| a b | b |"), "{typed:?}");
        let reparsed = WysiwygLayout::build(&typed, &markdown::parse(&typed));
        assert_eq!(
            reparsed.row(0).table.as_ref().unwrap().cells()[0].text,
            "a b"
        );
    }

    #[test]
    fn table_cell_visible_click_skips_markers() {
        let source = "| **a** | b |
| - | - |
| 1 | 2 |
";
        let layout = layout(source);
        let row = layout.row(0);
        let raw = row.table_cell_raw_text(0).unwrap();
        let start = row.content_x + 8.0;
        let (cell, local) = row.table_cell_at_x_visible(0, start).unwrap();
        assert_eq!(cell, 0);
        assert_eq!(&raw[local..], "a**");
        let end = start + row.char_width();
        let (_, local) = row.table_cell_at_x_visible(0, end).unwrap();
        assert_eq!(&raw[local..], "**");
        assert_eq!(
            row.table_cell_editable_start(0),
            Some(row.source_start() + 4)
        );
        assert_eq!(row.table_cell_editable_end(0), Some(row.source_start() + 5));
        let start = row.source_start() + 4;
        let end = row.source_start() + 5;
        let content_start = row.source_start() + 2;
        let content_end = row.source_start() + 7;
        // Plain arrows move over whole marker runs so the caret can reach the
        // cell content edges (before/after the `**` pair).
        assert_eq!(
            layout.move_caret(source, start, CaretMotion::LineStart),
            content_start
        );
        assert_eq!(
            layout.move_caret(source, start, CaretMotion::Left),
            content_start,
            "Left steps over the whole opening marker run"
        );
        assert_eq!(
            layout.move_caret(source, content_start, CaretMotion::Left),
            content_start
        );
        assert_eq!(
            layout.move_caret(source, end, CaretMotion::LineEnd),
            content_end
        );
        assert_eq!(
            layout.move_caret(source, end, CaretMotion::Right),
            content_end,
            "Right steps over the whole closing marker run"
        );
        assert_eq!(
            layout.move_caret(source, content_end, CaretMotion::Right),
            source.find('b').unwrap(),
            "Right at the cell end enters the next cell"
        );
    }

    #[test]
    fn table_cell_click_in_padding_reaches_content_edges() {
        let source = "| **a** | b |\n| - | - |\n| 1 | 2 |\n";
        let layout = layout(source);
        let row = layout.row(0);
        let cell_x = row.table_cell_x(0).unwrap();
        let width = row.table.as_ref().unwrap().widths[0];
        let (_, local) = row.table_cell_at_x_visible(0, cell_x + 1.0).unwrap();
        assert_eq!(local, 0, "left padding reaches the content start");
        let (_, local) = row
            .table_cell_at_x_visible(0, cell_x + width - 1.0)
            .unwrap();
        assert_eq!(
            local,
            "**a**".len(),
            "right padding reaches the content end"
        );
    }

    #[test]
    fn table_cell_arrows_reach_the_edges_around_markers() {
        let source = "| **test** |\n| - |\n| a |\n";
        let layout = layout(source);
        let row = layout.row(0);
        let content = row.table_cell_content_local(0).expect("cell content");
        let content_start = row.source_start() + content.start;
        let content_end = row.source_start() + content.end;
        let inside = source.find("test").unwrap() + 2;

        let mut left = inside;
        for _ in 0.."**test**".len() {
            left = layout.move_caret(source, left, CaretMotion::Left);
        }
        assert_eq!(left, content_start, "Left reaches before the opening **");

        let mut right = inside;
        while right < content_end {
            let next = layout.move_caret(source, right, CaretMotion::Right);
            assert!(next > right, "Right must advance toward the cell end");
            right = next;
        }
        assert_eq!(right, content_end, "Right reaches after the closing **");
        let body = layout.row(2);
        let body_start = body.source_start() + body.table_cell_content_local(0).unwrap().start;
        assert_eq!(
            layout.move_caret(source, content_end, CaretMotion::Right),
            body_start,
            "one more Right crosses into the next table row"
        );

        assert_eq!(
            layout.move_caret(source, inside, CaretMotion::LineStart),
            content_start
        );
        assert_eq!(
            layout.move_caret(source, inside, CaretMotion::LineEnd),
            content_end
        );
        assert_eq!(
            layout.move_caret(source, inside, CaretMotion::WordLeft),
            content_start + 2,
            "word motion still skips the leading marker run"
        );
        assert_eq!(
            layout.move_caret(source, inside, CaretMotion::WordRight),
            content_end - 2,
            "word motion still skips the trailing marker run"
        );
        assert_eq!(
            layout.move_caret(source, content_start, CaretMotion::WordLeft),
            content_start
        );
        assert_eq!(
            layout.move_caret(source, content_end, CaretMotion::WordRight),
            content_end
        );
    }

    #[test]
    fn table_cell_marker_snap_is_scoped_to_the_cell() {
        let source = "| a | **b** |
| - | - |
| 1 | 2 |
";
        let layout = layout(source);
        let row = layout.row(0);
        let content_start = row.table_cell_content_local(1).unwrap().start;
        let start = row.table_cell_editable_start(1).unwrap() - row.source_start() - content_start;
        let end = row.table_cell_editable_end(1).unwrap() - row.source_start() - content_start;
        assert_eq!(start, 2);
        assert_eq!(end, 3);
        assert_eq!(row.table_cell_snap_editable_local(1, 1), Some(start));
        assert_eq!(row.table_cell_snap_editable_local(1, 4), Some(end));
    }

    #[test]
    fn markdown_text_for_range_keeps_markers_and_completes_whole_runs() {
        let source = "# **bold** and [link](https://example.com)\n\nplain **a**b\n";
        let layout = layout(source);

        let bold = source.find("bold").unwrap();
        assert_eq!(
            layout.markdown_text_for_range(source, &(bold..bold + "bold".len())),
            "**bold**"
        );

        let link = source.find("link").unwrap();
        assert_eq!(
            layout.markdown_text_for_range(source, &(link..link + "link".len())),
            "[link](https://example.com)"
        );

        // Plain text after a styled run must not absorb its closing `**`.
        let plain_run = source.find("plain **a**b").unwrap();
        let b = plain_run + "plain **a**b".len() - 1;
        assert_eq!(layout.markdown_text_for_range(source, &(b..b + 1)), "b");

        // A partial selection inside a styled run keeps exactly its bytes.
        assert_eq!(
            layout.markdown_text_for_range(source, &(bold + 1..bold + 3)),
            "ol"
        );

        // Mouse hit testing puts the start after the opening marker and the end
        // at the row end, so the clipboard path must complete the opening pair.
        let rendered = WysiwygLayout::build("**bold**", &markdown::parse("**bold**"));
        let row = rendered.row(0);
        let start = rendered.offset_for_line_visible_x(0, 0, row.content_x, &[]);
        let end = rendered.offset_for_line_visible_x(
            0,
            0,
            row.x_at_local_visible(row.text.len(), &[]),
            &[],
        );
        assert_eq!(
            rendered.markdown_text_for_range("**bold**", &(start..end)),
            "**bold**"
        );
    }

    #[test]
    fn markdown_text_for_range_omits_block_prefixes_from_partial_blocks() {
        // The prefix and a trailing ATX closing run stay out of inline runs.
        let heading = "# **bold** ##\n";
        let heading_layout = layout(heading);

        let source = "# title\n\n- item\n\n> quote\n";
        let body = layout(source);

        let title = source.find("title").unwrap();
        assert_eq!(
            body.markdown_text_for_range(source, &(title..title + "title".len())),
            "title"
        );
        let item = source.find("item").unwrap();
        assert_eq!(
            body.markdown_text_for_range(source, &(item..item + "item".len())),
            "item"
        );
        let quote = source.find("quote").unwrap();
        assert_eq!(
            body.markdown_text_for_range(source, &(quote..quote + "quote".len())),
            "quote"
        );

        // Selecting the whole source line still keeps every block marker.
        assert_eq!(
            body.markdown_text_for_range(source, &(0.."# title".len())),
            "# title"
        );

        let bold = heading.find("bold").unwrap();
        assert_eq!(
            heading_layout.markdown_text_for_range(heading, &(bold..bold + "bold".len())),
            "**bold**"
        );
    }

    #[test]
    fn markdown_text_for_range_does_not_borrow_adjacent_inline_markers() {
        let source =
            "[a](https://a.example)[b](https://b.example) **bold**`code` ~~strike~~**bold2**\n";
        let layout = layout(source);
        let copy = |range: Range<usize>| layout.markdown_text_for_range(source, &range);

        let a = source.find("[a]").unwrap() + 1;
        assert_eq!(copy(a..a + 1), "[a](https://a.example)");
        let b = source.find("[b]").unwrap() + 1;
        assert_eq!(copy(b..b + 1), "[b](https://b.example)");

        let bold = source.find("**bold**").unwrap() + 2;
        assert_eq!(copy(bold..bold + "bold".len()), "**bold**");
        let code = source.find("`code`").unwrap() + 1;
        assert_eq!(copy(code..code + "code".len()), "`code`");
        let strike = source.find("~~strike~~").unwrap() + 2;
        assert_eq!(copy(strike..strike + "strike".len()), "~~strike~~");
        let bold2 = source.rfind("**bold2**").unwrap() + 2;
        assert_eq!(copy(bold2..bold2 + "bold2".len()), "**bold2**");
    }

    #[test]
    fn markdown_text_for_range_completes_nested_and_multiline_runs() {
        let source = "**hello *world***\n";
        let hello_layout = layout(source);
        let world = source.find("world").unwrap();
        assert_eq!(
            hello_layout.markdown_text_for_range(source, &(world..world + "world".len())),
            "*world*"
        );
        let content_start = source.find("hello").unwrap();
        let content_end = world + "world".len();
        assert_eq!(
            hello_layout.markdown_text_for_range(source, &(content_start..content_end)),
            "**hello *world***"
        );

        let adjacent = "*a***b**\n";
        let adjacent_layout = layout(adjacent);
        assert_eq!(
            adjacent_layout.markdown_text_for_range(adjacent, &(1..2)),
            "*a*"
        );
        let b = adjacent.find('b').unwrap();
        assert_eq!(
            adjacent_layout.markdown_text_for_range(adjacent, &(b..b + 1)),
            "**b**"
        );

        let source = "**第一行\n第二行**\n";
        let multiline_layout = layout(source);
        let start = source.find("第一行").unwrap();
        let end = source.find("第二行").unwrap() + "第二行".len();
        assert_eq!(
            multiline_layout.markdown_text_for_range(source, &(start..end)),
            "**第一行\n第二行**"
        );
        let line_end = source.find('\n').unwrap();
        assert_eq!(
            multiline_layout.markdown_text_for_range(source, &(start..line_end)),
            "第一行"
        );
    }

    #[test]
    fn markdown_text_for_range_resolves_references_and_escaped_punctuation() {
        let source = "[引用][ref]\n\n[ref]: https://example.com/ref\n";
        let reference_layout = layout(source);
        let label = source.find("引用").unwrap();
        assert_eq!(
            reference_layout.markdown_text_for_range(source, &(label..label + "引用".len())),
            "[引用][ref]"
        );

        let source = "\\*literal\\* and **bold**\n";
        let escape_layout = layout(source);
        let start = source.find("\\*").unwrap() + 1;
        let end = source.rfind("\\*").unwrap() + 2;
        assert_eq!(
            escape_layout.markdown_text_for_range(source, &(start..end)),
            "\\*literal\\*"
        );
        let bold = source.find("bold").unwrap();
        assert_eq!(
            escape_layout.markdown_text_for_range(source, &(bold..bold + "bold".len())),
            "**bold**"
        );

        // A hit-tested end can sit after the hidden backslash but before the
        // punctuation; the lone backslash must not be copied.
        let source = "abc\\*def\n";
        let escape_layout = layout(source);
        let star = source.find('*').unwrap();
        assert_eq!(
            escape_layout.markdown_text_for_range(source, &(0..star)),
            "abc"
        );
        assert_eq!(
            escape_layout.markdown_text_for_range(source, &(star..star + 1)),
            "\\*"
        );

        let source = "see <https://example.com/auto> end\n";
        let autolink_layout = layout(source);
        let url = source.find("https://example.com/auto").unwrap();
        assert_eq!(
            autolink_layout
                .markdown_text_for_range(source, &(url..url + "https://example.com/auto".len())),
            "<https://example.com/auto>"
        );
    }

    #[test]
    fn cut_range_removes_the_hidden_escape_backslash() {
        let source = "\\*literal\\* and **bold**\n";
        let literal_layout = layout(source);
        let start = source.find("\\*").unwrap() + 1;
        let end = source.rfind("\\*").unwrap() + 2;
        assert_eq!(literal_layout.cut_range(&(start..end)), start - 1..end);

        let bold = source.find("bold").unwrap();
        assert_eq!(
            literal_layout.cut_range(&(bold..bold + "bold".len())),
            bold..bold + "bold".len()
        );

        let source = "abc\\*def\n";
        let escape_layout = layout(source);
        let star = source.find('*').unwrap();
        assert_eq!(escape_layout.cut_range(&(0..star)), 0..star - 1);
    }

    #[test]
    fn markdown_text_for_range_spans_rows_and_keeps_intermediate_markers() {
        let source = "# Title\n\n**bold** text\n- item\n";
        let layout = layout(source);
        let start = source.find("Title").unwrap();
        let end = source.find("item").unwrap() + "item".len();
        assert_eq!(
            layout.markdown_text_for_range(source, &(start..end)),
            "Title\n\n**bold** text\n- item"
        );
    }

    #[test]
    fn table_cell_raw_text_and_links_are_available_for_editing() {
        let source = "| **a** | `b` |
| - | - |
| [link](https://example.com) | 2 |
";
        let layout = layout(source);
        let header = layout.row(0);
        assert_eq!(header.table_cell_raw_text(0), Some("**a**"));
        assert_eq!(header.table_cell_raw_text(1), Some("`b`"));
        assert!(
            header
                .spans
                .iter()
                .any(|span| { span.marker && header.text[span.range.clone()].contains("**") })
        );
        assert_eq!(
            layout.visible_text_for_range(source, &(0..header.source_end())),
            "a\tb"
        );
        assert_eq!(
            layout.markdown_text_for_range(source, &(0..header.source_end())),
            "| **a** | `b` |"
        );
        let link = source.find("link").unwrap();
        assert_eq!(
            layout
                .link_at(link)
                .map(|target| target.destination.as_ref()),
            Some("https://example.com")
        );
        assert!(layout.is_editable_range(&(link..link + "link".len())));
    }

    #[test]
    fn table_visible_relative_x_skips_hidden_markers() {
        let source = "| **ab** | c |\n| - | - |\n| 1 | 2 |\n";
        let layout = layout(source);
        let row = layout.row(0);
        let unit = row.char_width();
        let pad = TABLE_CELL_PADDING_X;
        assert_eq!(row.table_cell_raw_text(0), Some("**ab**"));
        assert!((row.table_cell_relative_x_visible(0, 0).unwrap() - pad).abs() < 0.01);
        assert!(
            (row.table_cell_relative_x_visible(0, 2).unwrap() - pad).abs() < 0.01,
            "the opening markers stay zero-width"
        );
        assert!((row.table_cell_relative_x_visible(0, 3).unwrap() - (pad + unit)).abs() < 0.01);
        assert!(
            (row.table_cell_relative_x_visible(0, 6).unwrap() - (pad + 2.0 * unit)).abs() < 0.01,
            "only the painted `ab` counts, not all six raw bytes"
        );
        assert!(
            (row.table_cell_relative_x_padded(0, 6).unwrap() - (pad + 6.0 * unit)).abs() < 0.01,
            "raw geometry still counts the markers for the active cell"
        );
    }

    #[test]
    fn visible_text_renders_table_cells_as_tab_separated_rows() {
        let source =
            "before\n\n| **a** | `b` |\n| - | - |\n| [x](https://example.com) | 2 |\n\nafter\n";
        let layout = layout(source);
        let first = source.find("**a**").unwrap();
        let last = source.find('2').unwrap() + 1;
        assert_eq!(
            layout.visible_text_for_range(source, &(first..last)),
            "a\tb\nx\t2"
        );

        // A full-document selection keeps the surrounding rows but replaces
        // the Markdown table with its painted cells and drops the delimiter.
        assert_eq!(
            layout.visible_text_for_range(source, &(0..source.len())),
            "before\n\na\tb\nx\t2\n\nafter\n"
        );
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
    fn emphasis_style_wraps_a_selection_that_includes_markers() {
        fn apply(source: &str, edit: FormatEdit) -> String {
            let mut text = source.to_owned();
            text.replace_range(edit.range, &edit.replacement);
            text
        }

        let source = "**bold** and *italic*";
        let selection = source.find("bold").unwrap()..source.len();
        let edit = toggle_inline_style(source, selection, InlineStyle::Strikethrough).unwrap();
        assert_eq!(apply(source, edit), "~~**bold** and *italic*~~");

        // Selecting text plus only the closing marker expands to the complete
        // strike run before italic wraps it.
        let source = "~~strike~~ text";
        let selection = 0..source.find(" text").unwrap();
        let edit = toggle_inline_style(source, selection, InlineStyle::Italic).unwrap();
        assert_eq!(apply(source, edit), "*~~strike~~* text");
    }

    #[test]
    fn emphasis_style_normalizes_existing_markers_when_wrapping() {
        fn apply(source: &str, edit: FormatEdit) -> String {
            let mut text = source.to_owned();
            text.replace_range(edit.range, &edit.replacement);
            text
        }

        let source = "~~a~~ ~~b~~";
        let edit =
            toggle_inline_style(source, 0..source.len(), InlineStyle::Strikethrough).unwrap();
        assert_eq!(apply(source, edit), "~~a b~~");

        let source = "**a** and **b**";
        let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Bold).unwrap();
        assert_eq!(apply(source, edit), "**a and b**");
    }

    #[test]
    fn emphasis_style_keeps_nested_formatting_inside_a_long_run() {
        fn apply(source: &str, edit: FormatEdit) -> String {
            let mut text = source.to_owned();
            text.replace_range(edit.range, &edit.replacement);
            text
        }

        let source = "**hello world**";
        let start = source.find("world").unwrap();
        let edit =
            toggle_inline_style(source, start..start + "world".len(), InlineStyle::Italic).unwrap();
        assert_eq!(apply(source, edit), "**hello *world***");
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
    fn remove_link_keeps_link_text_and_ignores_rejected_destinations() {
        let source = "see [**text**](https://example.com) here";
        let offset = source.find("text").unwrap();
        let edit = remove_link(source, offset).unwrap();
        assert_eq!(
            source.get(edit.range.clone()),
            Some("[**text**](https://example.com)")
        );
        assert_eq!(edit.replacement, "**text**");
        assert_eq!(edit.cursor_after, edit.range.start + edit.replacement.len());
        assert_eq!(edit.anchor_after, edit.cursor_after);

        let local = "see [text](notes/a.md) here";
        let edit = remove_link(local, local.find("text").unwrap()).unwrap();
        assert_eq!(edit.replacement, "text");

        let rejected = "see [text](javascript:alert(1)) here";
        let offset = rejected.find("text").unwrap();
        assert!(remove_link(rejected, offset).is_none());
    }

    #[test]
    fn reference_block_left_edges_share_one_text_column() {
        let source = "# 标题

正文

> 引用

- 列表

```
code
```
";
        let layout = layout(source);
        let block_left = layout.block_left();
        assert!((block_left - PADDING_X).abs() < 0.01);
        let row = |text: &str| {
            layout
                .rows
                .iter()
                .find(|row| row.text == text)
                .unwrap_or_else(|| panic!("missing row {text:?}"))
        };
        assert!((row("# 标题").content_x - block_left).abs() < 0.01);
        assert!((row("正文").content_x - block_left).abs() < 0.01);
        assert!((row("> 引用").content_x - (block_left + QUOTE_INDENT)).abs() < 0.01);
        assert!((row("> 引用").quote_bar_positions()[0] - block_left).abs() < 0.01);
        assert!((row("- 列表").content_x - (block_left + LIST_INDENT)).abs() < 0.01);
        let code = row("code");
        assert!((code.content_x - (block_left + CODE_INDENT)).abs() < 0.01);
        assert!((row("```").content_x - (block_left + CODE_INDENT)).abs() < 0.01);
    }

    #[test]
    fn lazy_continuations_without_list_markers_use_the_text_column() {
        // CommonMark folds a column-zero line after an item into that item, but
        // it has neither a marker nor source indentation. It must render at the
        // plain paragraph column instead of the list item's text column.
        let source = "- 列表项\n没有标记的文本\n";
        let lazy = layout(source);
        assert_eq!(lazy.row(0).list_depth, 1);
        assert_eq!(lazy.row(0).content_x, PADDING_X + LIST_INDENT);
        assert_eq!(lazy.row(1).list_depth, 0);
        assert_eq!(lazy.row(1).content_x, PADDING_X);

        // An explicitly indented continuation line still aligns with the item
        // text, so the fix does not flatten real continuation lines.
        let source = "- 列表项\n  续行\n";
        let indented = layout(source);
        assert_eq!(indented.row(1).list_depth, 1);
        assert_eq!(indented.row(1).content_x, PADDING_X + LIST_INDENT);

        // A lazy line after a nested list drops every inherited list level.
        let source = "- 列表项\n  - 嵌套\n没有标记的文本\n";
        let nested = layout(source);
        assert_eq!(nested.row(2).list_depth, 0);
        assert_eq!(nested.row(2).content_x, PADDING_X);

        // A quote that lazily continues a list keeps the quote indent only.
        let source = "> - 列表项\n> 没有标记的文本\n";
        let quoted = layout(source);
        assert_eq!(quoted.row(1).quote_depth, 1);
        assert_eq!(quoted.row(1).list_depth, 0);
        assert_eq!(quoted.row(1).content_x, PADDING_X + QUOTE_INDENT);

        // A blank-separated paragraph outside the list is unchanged.
        let source = "- 列表项\n\n普通段落\n";
        let separated = layout(source);
        assert_eq!(separated.row(2).list_depth, 0);
        assert_eq!(separated.row(2).content_x, PADDING_X);
    }

    #[test]
    fn lazy_quote_continuations_without_markers_use_the_text_column() {
        // CommonMark folds a column-zero line after a quote into that quote as
        // a lazy continuation. It has no `>` marker, so it must not render
        // with quote bars, tint or indentation.
        let source = "> 引用\n普通文本\n";
        let lazy = layout(source);
        assert_eq!(lazy.row(0).kind, RowKind::BlockQuote);
        assert_eq!(lazy.row(0).quote_depth, 1);
        assert_eq!(lazy.row(1).quote_depth, 0);
        assert_eq!(lazy.row(1).content_x, PADDING_X);
        assert!(lazy.row(1).quote_bar_positions().is_empty());

        // The marker does not need a following space.
        let tight = layout(">引用\n普通文本\n");
        assert_eq!(tight.row(0).quote_depth, 1);
        assert_eq!(tight.row(1).quote_depth, 0);
        assert_eq!(tight.row(1).content_x, PADDING_X);

        // A nested quote continuation with one explicit marker renders one
        // level instead of inheriting the parser's nested depth.
        let source = "> > 嵌套\n> 引用\n";
        let nested = layout(source);
        assert_eq!(nested.row(0).quote_depth, 2);
        assert_eq!(nested.row(1).quote_depth, 1);
        assert_eq!(nested.row(1).content_x, PADDING_X + QUOTE_INDENT);

        // Marked continuation lines and code blocks inside a quote keep their
        // full depth.
        let source = "> 引用\n> 续行\n>\n> ```\n> code\n> ```\n";
        let continued = layout(source);
        for row in continued.rows.iter_range(0..6) {
            assert_eq!(row.quote_depth, 1, "{:?}", row.text);
        }

        // A quote nested in a list still drops the quote indent for a lazy
        // plain line while keeping the item's explicit list indent.
        let source = "- 列表项\n  > 引用\n  普通文本\n";
        let listed = layout(source);
        assert_eq!(listed.row(2).quote_depth, 0);
        assert_eq!(listed.row(2).list_depth, 1);
        assert_eq!(listed.row(2).content_x, PADDING_X + LIST_INDENT);
    }

    #[test]
    fn nested_lists_and_indented_child_blocks_keep_their_list_depth() {
        let source = "- 列表项\n  - 嵌套\n    - 更深\n";
        let nested = layout(source);
        assert_eq!(nested.row(0).list_depth, 1);
        assert_eq!(nested.row(1).list_depth, 2);
        assert_eq!(nested.row(1).content_x, PADDING_X + 2.0 * LIST_INDENT);
        assert_eq!(nested.row(2).list_depth, 3);
        assert_eq!(nested.row(2).content_x, PADDING_X + 3.0 * LIST_INDENT);

        // A quote/code block indented under the item keeps the item indent.
        let source = "- 列表项\n  > 引用\n  ```\n  code\n  ```\n";
        let with_children = layout(source);
        assert_eq!(with_children.row(1).kind, RowKind::BlockQuote);
        assert_eq!(with_children.row(1).list_depth, 1);
        assert_eq!(with_children.row(1).quote_depth, 1);
        assert_eq!(
            with_children.row(1).content_x,
            PADDING_X + QUOTE_INDENT + LIST_INDENT
        );
        for row in with_children.rows.iter_range(2..5) {
            assert_eq!(row.kind, RowKind::CodeBlock);
            assert_eq!(row.list_depth, 1);
            assert_eq!(row.content_x, PADDING_X + CODE_INDENT + LIST_INDENT);
        }

        // Whitespace after the quote marker still counts as item indentation.
        let source = "> - 列表项\n>   续行\n";
        let continued = layout(source);
        assert_eq!(continued.row(1).list_depth, 1);
        assert_eq!(continued.row(1).quote_depth, 1);
        assert_eq!(
            continued.row(1).content_x,
            PADDING_X + QUOTE_INDENT + LIST_INDENT
        );
    }

    #[test]
    fn active_block_prefix_is_inline_and_shifts_only_the_active_line() {
        let source = "# 标题

- 列表项

> 引用

> ## 引用标题
";
        let layout = layout(source);
        for text in ["# 标题", "- 列表项", "> 引用", "> ## 引用标题"] {
            let row = layout
                .rows
                .iter()
                .find(|row| row.text == text)
                .unwrap_or_else(|| panic!("missing row {text:?}"));
            let visible = visible_markers_for_caret(&row, 0);
            let content_start = row
                .spans
                .iter()
                .find(|span| !span.marker)
                .map_or(0, |span| span.range.start);
            // The revealed prefix starts on the plain-text column (PADDING_X),
            // matching Source mode; the following text keeps the source
            // indentation. Hiding the prefix restores the rich-text indent.
            let text_start = row.visible_text_start(&visible, 0);
            assert!(
                (text_start - PADDING_X).abs() < 0.01,
                "{text:?} prefix must start on the plain-text column"
            );
            assert!(
                (row.x_at_local_visible(0, &visible) - text_start).abs() < 0.01,
                "{text:?} first visible span must start at the plain-text column"
            );
            let with_prefix = row.x_at_local_visible(content_start, &visible);
            let without_prefix = row.x_at_local_visible(content_start, &[]);
            assert!(
                with_prefix > text_start + 0.01,
                "{text:?} text after the prefix must move right from the plain-text column"
            );
            assert!(
                (without_prefix - row.content_x).abs() < 0.01,
                "{text:?} hidden prefix must keep the rich text at content_x"
            );
            assert_eq!(
                row.local_at_visible_x(text_start, &visible),
                0,
                "{text:?} click on the prefix start maps to local 0"
            );
            if !matches!(row.kind, RowKind::Heading(_)) {
                assert!(
                    text_start < row.content_x - 0.01,
                    "{text:?} list/quote source start is left of the rich indent"
                );
            }

            // Any caret position on the active row keeps the block prefix
            // visible; the text follows the same source column.
            let content_visible = visible_markers_for_caret(&row, content_start);
            assert!(
                content_visible
                    .iter()
                    .any(|range| range.start == 0 && range.end >= content_start),
                "{text:?} must keep its prefix visible from the content caret"
            );
            assert!(
                row.x_at_local_visible(content_start, &content_visible) > text_start + 0.01,
                "{text:?} content caret keeps the source prefix inline"
            );
        }
    }

    #[test]
    fn block_prefixes_stay_on_the_active_row_and_inline_styles_follow_the_caret() {
        let source = "# 标题 **粗体** 文本";
        let layout = layout(source);
        let row = layout.row(0);
        assert!(
            visible_markers_for_caret(&row, 0)
                .iter()
                .any(|range| range.start == 0)
        );
        let middle = source.find('题').unwrap();
        let visible = visible_markers_for_caret(&row, middle);
        assert!(visible.iter().any(|range| range.start == 0));
        assert_eq!(visible.len(), 1);

        let bold = source.find('粗').unwrap();
        let visible = visible_markers_for_caret(&row, bold);
        assert!(visible.iter().any(|range| range.end == bold));
        assert!(
            visible
                .iter()
                .any(|range| range.start == bold + "粗体".len())
        );
        assert!(visible.iter().any(|range| range.start == 0));

        let task = "- [ ] todo";
        let task_layout = WysiwygLayout::build(task, &markdown::parse(task));
        let task_row = task_layout.row(0);
        assert!(
            visible_markers_for_caret(&task_row, 0)
                .iter()
                .any(|range| range.start == 0)
        );
        let task_content = task.find("todo").unwrap();
        assert!(
            visible_markers_for_caret(&task_row, task_content).is_empty(),
            "task rows keep the checkbox; the raw `- [ ] ` stays near the marker"
        );
        assert!(
            visible_markers_for_caret(&task_row, 0)
                .iter()
                .any(|range| range.start == 0),
            "the task prefix is visible when the caret reaches the marker"
        );

        let strike = "~~删除线~~、后续";
        let strike_layout = WysiwygLayout::build(strike, &markdown::parse(strike));
        let strike_row = strike_layout.row(0);
        let strike_end = strike.find('、').unwrap();
        for caret in [0, 1, 2, 5, strike_end - 1, strike_end] {
            let visible = visible_markers_for_caret(&strike_row, caret);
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
    fn block_prefix_split_keeps_inline_markers_local_to_their_run() {
        assert_eq!(block_prefix_end("- - *foo*"), 4);
        assert_eq!(block_prefix_end("- [ ] *foo*"), 6);
        assert_eq!(block_prefix_end("- ## *foo*"), 5);

        let source = "- *foo* bar";
        let list_layout = layout(source);
        let row = list_layout.row(0);
        assert_eq!(
            row.spans[0].range,
            0..2,
            "the list prefix must not absorb the following emphasis marker"
        );
        assert_eq!(row.spans[1].range, 2..3);
        let plain = source.find("bar").unwrap();
        assert_eq!(
            visible_markers_for_caret(&row, plain),
            vec![0..2],
            "plain text after the emphasis keeps only the list prefix"
        );
        let italic = source.find('f').unwrap();
        let visible = visible_markers_for_caret(&row, italic);
        assert!(visible.contains(&(0..2)));
        assert!(visible.contains(&(2..3)));
        assert!(visible.contains(&(6..7)));

        let bold = "- **foo** bar";
        let bold_layout = layout(bold);
        let bold_row = bold_layout.row(0);
        assert_eq!(bold_row.spans[0].range, 0..2);
        assert_eq!(
            visible_markers_for_caret(&bold_row, bold.find("bar").unwrap()),
            vec![0..2]
        );

        let nested = "- - *foo* bar";
        let nested_layout = layout(nested);
        let nested_row = nested_layout.row(0);
        assert_eq!(nested_row.spans[0].range, 0..4);
        assert_eq!(
            visible_markers_for_caret(&nested_row, nested.find("bar").unwrap()),
            vec![0..4],
            "nested list markers stay structural while the emphasis marker stays inline"
        );

        let task = "- [ ] *foo* bar";
        let task_layout = layout(task);
        let task_row = task_layout.row(0);
        assert_eq!(task_row.spans[0].range, 0..6);
        let task_italic = task.find('f').unwrap();
        let visible = visible_markers_for_caret(&task_row, task_italic);
        assert!(
            !visible.iter().any(|range| range.start == 0),
            "the raw task prefix stays hidden while the checkbox is shown: {visible:?}"
        );
        assert!(visible.contains(&(6..7)));
        assert!(visible.contains(&(10..11)));
        assert!(
            visible_markers_for_caret(&task_row, task.find("bar").unwrap()).is_empty(),
            "plain task text keeps the checkbox and hides the raw prefix"
        );
    }

    #[test]
    fn leading_indentation_is_visible_content_not_a_marker() {
        // A paragraph line's leading indentation is ordinary text, not hidden
        // Markdown syntax: it occupies its source cells on every row state.
        let paragraph = "one\n    two\n";
        let paragraph_layout = layout(paragraph);
        let second = paragraph_layout.row(1);
        assert!(
            second.spans.iter().all(|span| !span.marker),
            "leading indentation must stay visible: {:?}",
            second.spans
        );
        assert_eq!(
            second.spans.len(),
            1,
            "indentation merges into the prose run"
        );
        assert_eq!(second.spans[0].range, 0..second.text.len());
        assert!(!second.is_marker_at(0));
        assert_eq!(second.display_columns_up_to(4, true), 4.0);
        assert!(second.x_at_local_visible(4, &[]) > second.content_x);

        // Container prefixes stay hidden markers; only the indentation after
        // the structural prefix (or the heading marker) becomes content.
        let quote_layout = layout("> one\n>     two\n");
        let quote = quote_layout.row(1);
        assert!(quote.is_marker_at(0), "the `> ` prefix stays a marker");
        assert!(!quote.is_marker_at(2), "indentation after `> ` is visible");
        assert!(
            quote
                .spans
                .iter()
                .any(|span| { span.marker && span.range == (0..2) })
        );
        assert!(
            quote
                .spans
                .iter()
                .any(|span| { !span.marker && span.range == (2..quote.text.len()) })
        );

        let heading_layout = layout("#     title\n");
        let heading = heading_layout.row(0);
        assert!(heading.is_marker_at(0));
        assert!(!heading.is_marker_at(2));
        assert!(
            heading
                .spans
                .iter()
                .any(|span| span.marker && span.range == (0..2))
        );
        assert!(
            heading
                .spans
                .iter()
                .any(|span| !span.marker && span.range == (2..heading.text.len()))
        );

        let task_layout = layout("- [ ]     task\n");
        let task = task_layout.row(0);
        assert!(task.is_marker_at(0));
        assert!(task.is_marker_at(5), "the task separator stays structural");
        assert!(
            !task.is_marker_at(6),
            "indentation after the task prefix is visible"
        );
        assert!(
            task.spans
                .iter()
                .any(|span| !span.marker && span.range == (6..task.text.len()))
        );

        let emphasis_layout = layout("one\n  *two*\n");
        let emphasis = emphasis_layout.row(1);
        assert!(!emphasis.is_marker_at(0));
        assert!(!emphasis.is_marker_at(1));
        assert!(emphasis.is_marker_at(2), "the emphasis marker stays hidden");

        // Adjacent nested prefixes keep their required space; only the
        // whitespace after the innermost prefix is content indentation.
        let nested_layout = layout("> -   item\n");
        let nested = nested_layout.row(0);
        assert!(nested.is_marker_at(0));
        assert!(nested.is_marker_at(3), "the list marker stays structural");
        assert!(
            !nested.is_marker_at(4),
            "indentation after `> - ` is visible"
        );

        // Spaces before a block quote are part of the quote's block prefix.
        let quoted_layout = layout("  > quote\n");
        let quoted = quoted_layout.row(0);
        assert!(quoted.is_marker_at(0));
        assert!(quoted.is_marker_at(1));
        assert!(!quoted.is_marker_at(4));
    }

    #[test]
    fn leading_spaces_stay_ordinary_text_at_block_start_and_after_blank() {
        // Up to three leading spaces stay ordinary paragraph text.
        for (source, target) in [("   first\n", "first"), ("first\n\n   second\n", "second")] {
            let built = layout(source);
            let row = built
                .rows
                .iter()
                .find(|row| row.text.trim_start() == target)
                .expect("ordinary text row");
            assert_eq!(row.kind, RowKind::Paragraph, "{}", row.text);
            assert!(
                row.spans.iter().all(|span| !span.marker),
                "leading indentation and text must stay visible: {:?}",
                row.spans
            );
            assert_eq!(row.display_columns_up_to(3, true), 3.0);
            assert!(row.x_at_local_visible(3, &[]) > row.content_x + 2.0);
        }

        // Four or more leading spaces at a block start follow CommonMark and
        // render as an indented code block card. The four-space syntax indent
        // is hidden while extra content indentation stays visible.
        for (source, target) in [
            ("    first\n", "first"),
            ("first\n\n    second\n", "second"),
        ] {
            let built = layout(source);
            let row = built
                .rows
                .iter()
                .find(|row| row.text.trim_start() == target)
                .expect("indented code row");
            assert_eq!(row.kind, RowKind::CodeBlock, "{}", row.text);
            assert!(row.is_marker_at(0));
            assert!(!row.is_marker_at(4));
            assert!(
                row.spans
                    .iter()
                    .any(|span| !span.marker && span.code && span.range.start == 4),
                "the code content starts after the hidden four-space indent: {:?}",
                row.spans
            );
            assert!(
                (row.x_at_local_visible(4, &[]) - row.content_x).abs() < 0.01,
                "hidden syntax indentation must not shift the code content"
            );
        }

        // Seven spaces hide only the four-space syntax indent; the remaining
        // three spaces are code content, so `# 1` stays literal code.
        let indented = layout("       # 1\n       ABC\n");
        for (index, expected) in ["   # 1", "   ABC"].into_iter().enumerate() {
            let row = indented.row(index);
            assert_eq!(row.kind, RowKind::CodeBlock);
            assert!(row.is_marker_at(0));
            assert!(!row.is_marker_at(4));
            let code = row
                .spans
                .iter()
                .find(|span| !span.marker && span.code)
                .expect("code content span");
            assert_eq!(code.range, 4..row.text.len());
            assert_eq!(&row.text[code.range.clone()], expected);
            let active = visible_markers_for_caret(&row, row.text.len());
            assert!(
                active.iter().any(|range| range == &(0..4)),
                "the caret anywhere on the code row reveals the four-space syntax indent: {active:?}"
            );
        }

        // Fenced code blocks still render as code cards with their own kind,
        // including up to three leading spaces allowed before the fence. A
        // four-space indented line that happens to start with ``` is an
        // indented code block whose literal ``` stays visible as code content.
        let fenced = layout("```\n    code\n```\n");
        assert_eq!(fenced.row(0).kind, RowKind::CodeBlock);
        assert_eq!(fenced.row(1).kind, RowKind::CodeBlock);
        assert_eq!(fenced.row(2).kind, RowKind::CodeBlock);
        let spaced_fence = layout("   ```\ncode\n   ```\n");
        assert_eq!(spaced_fence.row(0).kind, RowKind::CodeBlock);
        let indented_fence = layout("    ```\n    code\n");
        assert_eq!(indented_fence.row(0).kind, RowKind::CodeBlock);
        assert!(indented_fence.row(0).is_marker_at(0));
        assert!(!indented_fence.row(0).is_marker_at(4));
        assert!(
            indented_fence
                .row(0)
                .spans
                .iter()
                .any(|span| !span.marker && span.code && span.range == (4..7)),
            "the backticks are literal indented-code content: {:?}",
            indented_fence.row(0).spans
        );
    }

    #[test]
    fn list_continuation_indent_hides_and_heading_prefix_reveals() {
        let source = "- 123\n    # 1\n    ABC\n";
        let built = layout(source);
        let item = built.row(0);
        assert_eq!(item.kind, RowKind::List);
        assert_eq!(item.list_depth, 1);

        // The four spaces before `#` are the list container continuation
        // indent plus the heading's own indentation. Inactive rows hide all of
        // them together with `# ` so the heading text aligns with `123`.
        let heading = built.row(1);
        assert_eq!(heading.kind, RowKind::Heading(1));
        assert_eq!(heading.text, "    # 1");
        assert!(heading.is_marker_at(0));
        assert!(heading.is_marker_at(4));
        assert!(!heading.is_marker_at(6));
        assert!(
            (heading.x_at_local_visible(6, &[]) - item.x_at_local_visible(2, &[])).abs() < 0.01,
            "inactive heading text aligns with the list item text"
        );
        let heading_markers = visible_markers_for_caret(&heading, 7);
        assert!(
            heading_markers.iter().any(|range| range == &(0..4))
                && heading_markers.iter().any(|range| range == &(4..6)),
            "the caret anywhere on the heading row reveals its indent and `# `: {heading_markers:?}"
        );
        assert!(
            (heading.x_at_local_visible(0, &heading_markers) - heading.content_x).abs() < 0.01,
            "the revealed heading prefix starts at the continuation content column"
        );

        // All four continuation indentation spaces stay hidden on every row,
        // so `ABC` keeps the same left edge whether it is active or inactive.
        let body = built.row(2);
        assert_eq!(body.kind, RowKind::Paragraph);
        assert_eq!(body.text, "    ABC");
        assert!(body.is_marker_at(0));
        assert!(body.is_marker_at(2));
        assert!(!body.is_marker_at(4));
        let body_markers = visible_markers_for_caret(&body, 7);
        assert!(
            body_markers.iter().any(|range| range == &(0..4)),
            "the caret anywhere on the paragraph row reveals its indent: {body_markers:?}"
        );
        let boundary_markers = visible_markers_for_caret(&body, 4);
        assert!(
            boundary_markers.iter().any(|range| range == &(0..4)),
            "caret at the content boundary reveals the hidden indent for editing: {boundary_markers:?}"
        );
        let inactive_text = body.x_at_local_visible(4, &[]);
        assert!(
            (inactive_text - body.content_x).abs() < 0.01,
            "inactive paragraph text aligns with the list item text"
        );
        assert!(
            (inactive_text - heading.x_at_local_visible(6, &[])).abs() < 0.01,
            "heading and paragraph continuation text share the same left edge"
        );
        let active_text = body.x_at_local_visible(4, &body_markers);
        assert!(
            (active_text - (inactive_text + 4.0 * body.char_width())).abs() < 1.0,
            "the active row shows its four-space continuation indent: {active_text}"
        );
    }

    #[test]
    fn list_continuation_heading_and_paragraph_share_line_start_x() {
        let source = "- 123\n    # 1\n    ABC\n";
        let built = layout(source);
        let heading = built.row(1);
        let body = built.row(2);
        let heading_markers = visible_markers_for_caret(&heading, 0);
        let body_markers = visible_markers_for_caret(&body, 0);
        assert!(
            heading_markers.iter().any(|range| range == &(0..4))
                && heading_markers.iter().any(|range| range == &(4..6)),
            "line start reveals the heading indent and marker: {heading_markers:?}"
        );
        assert!(
            body_markers.iter().any(|range| range == &(0..4)),
            "line start reveals the paragraph continuation indent: {body_markers:?}"
        );
        let heading_x = heading.x_at_local_visible(0, &heading_markers);
        let body_x = body.x_at_local_visible(0, &body_markers);
        assert!(
            (heading_x - body_x).abs() < 0.01,
            "heading line start {heading_x} and paragraph line start {body_x} must match"
        );
        assert!(
            (heading_x - heading.content_x).abs() < 0.01,
            "line start stays on the list content column"
        );
    }

    #[test]
    fn list_continuation_prefix_applies_to_nested_lists_quotes_and_code() {
        let nested = layout("- a\n    - b\n");
        let nested_item = nested.row(1);
        assert_eq!(nested_item.kind, RowKind::List);
        assert_eq!(nested_item.list_depth, 2);
        assert!(nested_item.is_marker_at(0));
        assert!(!nested_item.is_marker_at(6));
        assert!(
            (nested_item.x_at_local_visible(6, &[]) - nested_item.content_x).abs() < 0.01,
            "the nested bullet row aligns with its own list level"
        );
        let nested_markers = visible_markers_for_caret(&nested_item, nested_item.text.len());
        assert!(
            nested_markers.iter().any(|range| range == &(0..6)),
            "caret row reveals the indented list marker: {nested_markers:?}"
        );

        let quoted = layout("> - 列表项\n>   续行\n");
        let quote_body = quoted.row(1);
        assert!(quote_body.is_marker_at(0));
        assert!(!quote_body.is_marker_at(4));
        assert!(
            visible_markers_for_caret(&quote_body, quote_body.text.len())
                .iter()
                .any(|range| range == &(0..4)),
            "the quote marker and list continuation indent hide/reveal together"
        );

        let code = layout("- 123\n    ```\n    code\n    ```\n");
        let code_body = code.row(2);
        assert_eq!(code_body.kind, RowKind::CodeBlock);
        assert!(code_body.is_marker_at(0));
        assert!(!code_body.is_marker_at(2));
        assert!(
            code_body
                .spans
                .iter()
                .any(|span| !span.marker && span.code && span.range == (2..8)),
            "code content keeps its extra indentation: {:?}",
            code_body.spans
        );
        assert!(
            (code_body.x_at_local_visible(2, &[]) - code_body.content_x).abs() < 0.01,
            "the required list indent no longer double-indents code"
        );
        let code_markers = visible_markers_for_caret(&code_body, code_body.text.len());
        assert!(
            code_markers.iter().any(|range| range == &(0..2)),
            "the caret row reveals the code row's leading marker: {code_markers:?}"
        );
        let active_code = code_body.x_at_local_visible(2, &code_markers);
        assert!(
            active_code > code_body.content_x + code_body.char_width(),
            "the revealed marker shifts the active code line right"
        );
    }

    #[test]
    fn removing_list_marker_keeps_four_space_hash_line_as_paragraph() {
        let source = "123\n    # 1\n    ABC\n";
        let built = layout(source);
        let line = built.row(1);
        assert_eq!(line.kind, RowKind::Paragraph);
        assert_eq!(line.text, "    # 1");
        assert!(
            line.spans.iter().all(|span| !span.marker),
            "the indented `# 1` stays ordinary paragraph text: {:?}",
            line.spans
        );

        let mut incremental = layout("- 123\n    # 1\n    ABC\n");
        let edit = incremental
            .apply_local_edit(0..2, "")
            .expect("removing the list marker stays editable");
        assert_eq!(edit.byte_delta, -2);
        let line = incremental.row(1);
        assert_eq!(line.kind, RowKind::Paragraph);
        assert_eq!(line.text, "    # 1");
        assert!(line.spans.iter().all(|span| !span.marker));
    }

    #[test]
    fn caret_touching_hidden_list_continuation_indent_reveals_it_for_backspace() {
        let source = "1. item\n   123\n       # 1\n       ABC\n";
        let mut built = layout(source);
        let hash = source.find('#').unwrap();
        let row_index = built.row_for_offset(hash);
        let row = built.row(row_index);
        let local = hash - row.source_start();
        assert_eq!(local, 7);
        let visible = visible_markers_for_caret(&row, local);
        assert!(
            visible.iter().any(|range| range == &(0..7)),
            "caret before `#` reveals the hidden indentation: {visible:?}"
        );
        assert!(
            visible_markers_for_caret(&row, row.text.len())
                .iter()
                .any(|range| range == &(0..7)),
            "caret anywhere on the row reveals the hidden indentation"
        );

        // The same applies before `A` on the following continuation line.
        let a = source.find('A').unwrap();
        let row_index = built.row_for_offset(a);
        let row = built.row(row_index);
        let local = a - row.source_start();
        assert_eq!(local, 7);
        assert!(
            visible_markers_for_caret(&row, local)
                .iter()
                .any(|range| range == &(0..7)),
            "caret before `A` reveals the hidden indentation"
        );

        let edit = built
            .apply_local_edit(hash - 1..hash, "")
            .expect("Backspace removes the last indentation space");
        assert_eq!(edit.byte_delta, -1);
        let row_index = built.row_for_offset(hash - 1);
        let row = built.row(row_index);
        assert_eq!(row.text, "      # 1");
        let visible = visible_markers_for_caret(&row, local - 1);
        assert!(
            visible.iter().any(|range| range == &(0..6)),
            "the revealed indentation follows the caret after Backspace: {visible:?}"
        );
    }

    #[test]
    fn marker_reveal_follows_the_caret_across_adjacent_marker_groups() {
        // Leading indentation is normal content now, so a caret inside it does
        // not borrow the emphasis markers. At the left text boundary the caret
        // still reveals the emphasis marker group that touches it.
        let indented = "  *foo*";
        let indented_layout = layout(indented);
        let indented_row = indented_layout.row(0);
        assert!(!indented_row.is_marker_at(0));
        assert!(indented_row.is_marker_at(2));
        assert!(
            visible_markers_for_caret(&indented_row, 0).is_empty(),
            "indentation is plain content, not an inline marker"
        );
        let boundary = visible_markers_for_caret(&indented_row, 2);
        assert!(
            boundary.contains(&(2..3)) && boundary.contains(&(6..7)),
            "italic markers at the text boundary: {boundary:?}"
        );

        // The heading prefix owns the first span at the content boundary; the
        // inline marker immediately after it must still be revealed.
        let heading = "# *foo*";
        let heading_layout = layout(heading);
        let heading_row = heading_layout.row(0);
        let visible = visible_markers_for_caret(&heading_row, 2);
        assert!(visible.contains(&(0..2)), "heading prefix: {visible:?}");
        assert!(
            visible.contains(&(2..3)) && visible.contains(&(6..7)),
            "heading emphasis markers: {visible:?}"
        );

        // List content starts after `- `; the italic marker at that boundary
        // is local to the styled run, while the plain marker further left
        // stays structural.
        let list = "- *foo*";
        let list_layout = layout(list);
        let list_row = list_layout.row(0);
        let visible = visible_markers_for_caret(&list_row, 2);
        assert!(visible.contains(&(0..2)), "list prefix: {visible:?}");
        assert!(
            visible.contains(&(2..3)) && visible.contains(&(6..7)),
            "list emphasis markers: {visible:?}"
        );

        // Task content keeps the checkbox and hides `- [ ] `, but the inline
        // marker at the start of the task text is selected by the caret and
        // must be shown.
        let task = "- [ ] *foo*";
        let task_layout = layout(task);
        let task_row = task_layout.row(0);
        let visible = visible_markers_for_caret(&task_row, 6);
        assert!(
            !visible.iter().any(|range| range.start == 0),
            "raw task prefix stays hidden: {visible:?}"
        );
        assert!(
            visible.contains(&(6..7)) && visible.contains(&(10..11)),
            "task emphasis markers: {visible:?}"
        );
    }

    #[test]
    fn hidden_markers_map_display_columns_back_to_source() {
        let source = "a **b** c";
        let layout = layout(source);
        let row = layout.row(0);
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
    fn enter_on_a_completed_header_starts_a_table() {
        let source = "| a | b |";
        let edit = enter_edit(source, source.len()).expect("table header enter edit");
        assert_eq!(edit.range, source.len()..source.len());
        assert_eq!(edit.replacement, "\n| --- | --- |\n|  |  |");
        let edited = format!("{source}{}", edit.replacement);
        assert_eq!(edited, "| a | b |\n| --- | --- |\n|  |  |");
        assert_eq!(
            edit.cursor_after,
            edited.rfind("|  |  |").unwrap() + 2,
            "caret starts inside the first body cell"
        );
        let layout = layout(&edited);
        let header = layout.rows[0].table.as_ref().expect("parsed header grid");
        assert_eq!(header.cells().len(), 2);
        assert!(layout.row(2).table.is_some());

        let no_trailing_pipe = "| a | b";
        let edit = enter_edit(no_trailing_pipe, no_trailing_pipe.len()).expect("header edit");
        assert_eq!(edit.replacement, "\n| --- | --- |\n|  |  |");

        let escaped = r"| a \| b | c |";
        let edit = enter_edit(escaped, escaped.len()).expect("escaped pipe header edit");
        assert_eq!(edit.replacement, "\n| --- | --- |\n|  |  |");
    }

    #[test]
    fn table_header_enter_keeps_quote_and_list_continuation_prefixes() {
        let quoted = "> | a | b";
        let edit = enter_edit(quoted, quoted.len()).expect("quoted header edit");
        assert_eq!(edit.replacement, "\n> | --- | --- |\n> |  |  |");
        let edited = format!("{quoted}{}", edit.replacement);
        let quoted_layout = layout(&edited);
        assert!(
            quoted_layout
                .rows
                .iter()
                .any(|row| row.table.is_some() && row.quote_depth == 1)
        );

        let listed = "- | a | b |";
        let edit = enter_edit(listed, listed.len()).expect("list header edit");
        assert_eq!(edit.replacement, "\n  | --- | --- |\n  |  |  |");
        let edited = format!("{listed}{}", edit.replacement);
        assert!(layout(&edited).rows.iter().any(|row| row.table.is_some()));

        let nested = "> - | a | b |";
        let edit = enter_edit(nested, nested.len()).expect("nested header edit");
        assert_eq!(edit.replacement, "\n>   | --- | --- |\n>   |  |  |");
        let edited = format!("{nested}{}", edit.replacement);
        assert!(layout(&edited).rows.iter().any(|row| row.table.is_some()));
    }

    #[test]
    fn table_header_enter_requires_complete_header_text() {
        assert!(enter_edit("|", 1).is_none());
        assert!(enter_edit("| |", 3).is_none());
        assert!(enter_edit("plain | a |", "plain | a |".len()).is_none());
        assert!(
            enter_edit("| a |", 2).is_none(),
            "only the end of the header row starts a table"
        );
        assert!(
            enter_edit("    | a | b |", "    | a | b |".len()).is_none(),
            "four-space indentation remains a code block"
        );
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

    #[test]
    fn multiline_inline_formatting_wraps_each_non_empty_line() {
        let source = "first\n\n第二行\n";
        let selection = 0..source.trim_end().len();
        let edit = toggle_inline_style(source, selection, InlineStyle::Bold).unwrap();
        assert_eq!(edit.replacement, "**first**\n\n**第二行**");
        assert_eq!(edit.range, 0..source.trim_end().len());
    }

    #[test]
    fn multiline_inline_formatting_preserves_leading_and_trailing_space() {
        let source = "  alpha  \n  beta\n";
        let selection = 0..source.trim_end().len();
        let edit = toggle_inline_style(source, selection, InlineStyle::Italic).unwrap();
        assert_eq!(edit.replacement, "  *alpha*  \n  *beta*");
    }

    #[test]
    fn setext_underline_rows_are_tagged() {
        let layout = layout(
            "Title
=====

Sub
---
",
        );
        assert_eq!(layout.row(0).kind, RowKind::Heading(1));
        assert!(!layout.row(0).setext_underline);
        assert_eq!(layout.row(1).text, "=====");
        assert!(layout.row(1).setext_underline);
        assert_eq!(layout.row(3).kind, RowKind::Heading(2));
        assert!(layout.row(4).setext_underline);
    }

    #[test]
    fn mixed_heading_selection_end_uses_rendered_span_widths() {
        let source = "## 带 **强调** 和 `代码` 的标题
";
        let layout = layout(source);
        let row = layout.row(0);
        let local = row.source_end() - row.source_start();
        let visible = visible_markers_for_caret(&row, local);
        // Each visible Slint Text span rounds up to whole pixels; the final
        // span contains a leading space and three CJK characters. The heading
        // prefix is inline and part of the visible x geometry.
        assert!((row.x_at_local_visible(3, &visible) - row.content_x).abs() > 0.01);
        assert!((row.x_at_local_visible(local, &visible) - 333.0).abs() < 0.01);
        assert_eq!(
            row.local_at_visible_x(row.x_at_local_visible(local, &visible), &visible),
            local
        );
    }

    #[test]
    fn inline_formatting_includes_selected_block_prefixes() {
        fn apply(source: &str, edit: FormatEdit) -> String {
            let mut text = source.to_owned();
            text.replace_range(edit.range, &edit.replacement);
            text
        }

        let source = "## Title";
        let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Bold).unwrap();
        let formatted = apply(source, edit);
        assert_eq!(formatted, "**## Title**");
        let edit = toggle_inline_style(&formatted, 0..formatted.len(), InlineStyle::Bold).unwrap();
        assert_eq!(apply(&formatted, edit), source);

        // Content-only selections keep the structural prefix outside.
        let edit = toggle_inline_style(source, 3..source.len(), InlineStyle::Italic).unwrap();
        assert_eq!(apply(source, edit), "## *Title*");

        let source = "# Heading";
        let edit =
            toggle_inline_style(source, 0..source.len(), InlineStyle::Strikethrough).unwrap();
        assert_eq!(apply(source, edit), "~~# Heading~~");

        let source = "## Title\n- item";
        let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Italic).unwrap();
        assert_eq!(apply(source, edit), "*## Title*\n*- item*");
    }

    #[test]
    fn inline_code_uses_a_longer_backtick_fence() {
        let source = "a `` b";
        let edit = toggle_inline_style(source, 2..6, InlineStyle::Code).unwrap();
        assert_eq!(edit.replacement, "``` `` b ```");

        let wrapped = "```a `` b```";
        assert_eq!(
            toggle_inline_style(wrapped, 0..wrapped.len(), InlineStyle::Code)
                .unwrap()
                .replacement,
            "a `` b"
        );
    }

    #[test]
    fn inline_code_round_trips_content_that_starts_with_a_backtick() {
        let source = "`x";
        let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Code).unwrap();
        let mut formatted = source.to_owned();
        formatted.replace_range(edit.range.clone(), &edit.replacement);
        assert_eq!(formatted, "`` `x ``");
        let edit = toggle_inline_style(&formatted, 0..formatted.len(), InlineStyle::Code).unwrap();
        let mut restored = formatted.clone();
        restored.replace_range(edit.range, &edit.replacement);
        assert_eq!(restored, source);
    }

    #[test]
    fn block_styles_toggle_lists_tasks_quotes_and_headings() {
        let source = "one\ntwo\n";
        let bullets = toggle_block_style(
            source,
            0..source.trim_end().len(),
            BlockStyle::UnorderedList,
        )
        .unwrap();
        assert_eq!(bullets.replacement, "- one\n- two");
        let numbered = toggle_block_style(
            &bullets.replacement,
            0..bullets.replacement.trim_end().len(),
            BlockStyle::OrderedList,
        )
        .unwrap();
        assert_eq!(numbered.replacement, "1. one\n2. two");
        let tasks = toggle_block_style(
            &numbered.replacement,
            0..numbered.replacement.trim_end().len(),
            BlockStyle::TaskList,
        )
        .unwrap();
        assert_eq!(tasks.replacement, "- [ ] one\n- [ ] two");
        let checked = toggle_block_style(
            &tasks.replacement,
            0..tasks.replacement.trim_end().len(),
            BlockStyle::TaskList,
        )
        .unwrap();
        assert_eq!(checked.replacement, "- [x] one\n- [x] two");
        let quoted = toggle_block_style(
            &checked.replacement,
            0..checked.replacement.trim_end().len(),
            BlockStyle::Quote,
        )
        .unwrap();
        assert_eq!(quoted.replacement, "> - [x] one\n> - [x] two");

        let heading = toggle_block_style("title\nnext", 0..10, BlockStyle::Heading(2)).unwrap();
        assert_eq!(heading.replacement, "## title\n## next");
        let unheading = toggle_block_style(
            &heading.replacement,
            0..heading.replacement.trim_end().len(),
            BlockStyle::Heading(2),
        )
        .unwrap();
        assert_eq!(unheading.replacement, "title\nnext");
    }

    #[test]
    fn block_toggle_removes_existing_list_markers_and_preserves_indent() {
        let source = "  - one\n  - two\n";
        let edit = toggle_block_style(
            source,
            0..source.trim_end().len(),
            BlockStyle::UnorderedList,
        )
        .unwrap();
        assert_eq!(edit.replacement, "  one\n  two");
    }

    #[test]
    fn block_commands_do_not_split_multibyte_characters() {
        let source = "普通中文，结束。";
        let edit = toggle_block_style(source, 0..source.len(), BlockStyle::UnorderedList).unwrap();
        assert_eq!(edit.replacement, "- 普通中文，结束。");
    }

    #[test]
    fn code_fence_uses_a_fence_longer_than_content_and_toggles_off() {
        let source = "a ``` b\nc";
        let edit = toggle_block_style(source, 0..source.len(), BlockStyle::CodeFence).unwrap();
        assert!(edit.replacement.starts_with("````\n"));
        assert_eq!(
            toggle_block_style(
                &edit.replacement,
                0..edit.replacement.trim_end().len(),
                BlockStyle::CodeFence
            )
            .unwrap()
            .replacement,
            source
        );
    }

    #[test]
    fn indentation_uses_four_spaces_and_outdents_up_to_four() {
        let source = "one\n  two\n";
        let edit = indent_selection(source, 0..source.trim_end().len(), false, 4).unwrap();
        assert_eq!(edit.replacement, "    one\n      two");
        let out = indent_selection(
            &edit.replacement,
            0..edit.replacement.trim_end().len(),
            true,
            4,
        )
        .unwrap();
        assert_eq!(out.replacement, source.trim_end());

        let inserted = indent_selection("abc", 1..1, false, 4).unwrap();
        assert_eq!(inserted.replacement, "    ");
        assert_eq!(inserted.cursor_after, 5);

        // A 2-space unit inserts/removes two spaces and remains reversible.
        let two = indent_selection("abc", 0..0, false, 2).unwrap();
        assert_eq!(two.replacement, "  ");
        assert_eq!(two.cursor_after, 2);
        let out_two = indent_selection("  abc", 0..0, true, 2).unwrap();
        assert_eq!(out_two.replacement, "abc");
    }

    fn wrapped(source: &str, width: f32) -> WysiwygLayout {
        WysiwygLayout::build_with_font_wrap(
            source,
            &markdown::parse(source),
            1.0,
            FontMetrics::default(),
            Some(width),
        )
    }

    fn source_layout(source: &str, width: Option<f32>) -> WysiwygLayout {
        WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), width)
    }

    /// Width in pixels that fits `columns` raw character cells after padding.
    fn width_for_columns(columns: f32) -> f32 {
        PADDING_X * 2.0 + columns * 14.0 * FontMetrics::default().cell
    }

    fn visual_texts(row: &Row) -> Vec<&str> {
        row.visual_lines
            .iter()
            .map(|line| &row.text[line.start..line.end])
            .collect()
    }

    #[test]
    fn soft_wrap_covers_every_byte_without_empty_lines() {
        let source = "one two three four five six seven eight nine";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(
            row.line_count() > 1,
            "expected wrapping: {:?}",
            row.visual_lines
        );
        assert_eq!(row.visual_lines[0].start, 0);
        assert_eq!(row.visual_lines.last().unwrap().end, source.len());
        for pair in row.visual_lines.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
            assert!(pair[0].start < pair[0].end);
        }
        assert!(row.visual_lines.iter().all(|line| line.start < line.end));
        assert!((row.height - row.line_height * row.line_count() as f32).abs() < 0.01);
    }

    #[test]
    fn soft_wrap_prefers_word_boundaries_and_breaks_long_words() {
        let source = "alpha beta gamma delta";
        let layout = wrapped(source, width_for_columns(12.0));
        let row = layout.row(0);
        assert!(row.line_count() > 1);
        for line in row.visual_lines.iter().skip(1) {
            assert!(
                !row.text[line.start..].starts_with(' '),
                "line starts with space"
            );
        }

        let long = "abcdefghijklmnopqrstuvwxyz";
        let layout = wrapped(long, width_for_columns(5.0));
        let row = layout.row(0);
        assert!(row.line_count() >= 5);
        assert_eq!(row.visual_lines.last().unwrap().end, long.len());
    }

    #[test]
    fn soft_wrap_breaks_cjk_without_splitting_graphemes() {
        let source = "中文换行测试内容继续延伸";
        let layout = wrapped(source, width_for_columns(6.0));
        let row = layout.row(0);
        assert!(row.line_count() > 1);
        for line in row.visual_lines.iter() {
            assert!(source.is_char_boundary(line.start));
            assert!(source.is_char_boundary(line.end));
        }
    }

    #[test]
    fn soft_wrap_keeps_cjk_closing_punctuation_off_line_start() {
        let source = "测试。后续内容继续延伸";
        let layout = wrapped(source, width_for_columns(6.0));
        let row = layout.row(0);
        assert_eq!(
            visual_texts(&row),
            vec!["测试。", "后续内", "容继续", "延伸"]
        );
        for text in visual_texts(&row).into_iter().skip(1) {
            assert!(
                !text.chars().next().is_some_and(is_cjk_line_start_forbidden),
                "visual line starts with closing punctuation: {text:?}"
            );
        }

        let source = "中。」后续";
        let layout = wrapped(source, width_for_columns(4.0));
        let row = layout.row(0);
        assert_eq!(visual_texts(&row), vec!["中。」", "后续"]);
    }

    #[test]
    fn soft_wrap_keeps_cjk_opening_punctuation_off_line_end() {
        let source = "中文（引用内容）后续";
        let layout = wrapped(source, width_for_columns(6.0));
        let row = layout.row(0);
        assert_eq!(visual_texts(&row), vec!["中文", "（引用", "内容）", "后续"]);
        for text in visual_texts(&row) {
            assert!(
                !text
                    .chars()
                    .next_back()
                    .is_some_and(is_cjk_line_end_forbidden),
                "visual line ends with opening punctuation: {text:?}"
            );
        }
    }

    #[test]
    fn soft_wrap_uses_rendered_width_and_reveals_the_link_on_the_active_row() {
        let source = "普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.com/docs)。";
        let mut layout = wrapped(source, width_for_columns(62.0));
        assert_eq!(visual_texts(&layout.row(0)), vec![source]);

        let caret = source.find("示例链接").unwrap() + 2;
        assert!(layout.set_active_caret(0, caret));
        assert_eq!(
            visual_texts(&layout.row(0)),
            vec![
                "普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.c",
                "om/docs)。",
            ]
        );

        assert!(layout.set_active_caret(0, source.len()));
        assert_eq!(visual_texts(&layout.row(0)), vec![source]);
    }

    fn visible_selection_marker_text(row: &Row, visible: &[Range<usize>]) -> String {
        row.spans
            .iter()
            .filter(|span| {
                span.marker
                    && visible
                        .iter()
                        .any(|range| range.start <= span.range.start && range.end >= span.range.end)
            })
            .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
            .collect()
    }

    #[test]
    fn selection_reveals_markers_of_touched_constructs_only() {
        let source = "# 标题 **粗体** [链接](https://example.com) 结尾";
        let layout = layout(source);
        let row = layout.row(0);
        let reveal = |needle: &str| {
            let start = source.find(needle).unwrap();
            let visible = visible_markers_for_selection(&row, start..start + needle.len());
            visible_selection_marker_text(&row, &visible)
        };

        let heading = reveal("标题");
        assert!(
            heading.contains('#'),
            "heading prefix must show: {heading:?}"
        );
        assert!(
            !heading.contains("**"),
            "untouched bold must stay hidden: {heading:?}"
        );
        assert!(
            !heading.contains('['),
            "untouched link must stay hidden: {heading:?}"
        );

        let bold = reveal("粗体");
        assert!(bold.contains('#'), "row prefix must show: {bold:?}");
        assert_eq!(
            bold.matches("**").count(),
            2,
            "touched bold pair must show: {bold:?}"
        );
        assert!(
            !bold.contains('['),
            "untouched link must stay hidden: {bold:?}"
        );

        let link = reveal("链接");
        assert!(link.contains('#'), "row prefix must show: {link:?}");
        assert!(
            link.contains('[') && link.contains("](https://example.com)"),
            "full link source must show: {link:?}"
        );
        assert!(
            !link.contains("**"),
            "untouched bold must stay hidden: {link:?}"
        );

        let tail = reveal("结尾");
        assert!(tail.contains('#'), "row prefix must show: {tail:?}");
        assert!(
            !tail.contains("**") && !tail.contains('['),
            "tail must reveal no inline marker: {tail:?}"
        );

        assert!(visible_markers_for_selection(&row, 2..2).is_empty());
        assert!(visible_markers_for_selection(&row, 0..0).is_empty());
    }

    #[test]
    fn selection_reveals_footnote_and_reference_definition_prefixes() {
        let source = "[ref]: https://example.com\n\n[^a]: note\n\nsee[^a]\n";
        let layout = layout(source);
        let reference = layout.row(0);
        let visible = visible_markers_for_selection(&reference, 1..4);
        let markers = visible_selection_marker_text(&reference, &visible);
        assert!(
            markers.contains("]: https://example.com"),
            "reference definition source must show: {markers:?}"
        );

        let definition = layout.row(2);
        let visible = visible_markers_for_selection(&definition, 8..12);
        let markers = visible_selection_marker_text(&definition, &visible);
        assert!(
            markers.contains("[^a]:"),
            "footnote definition prefix must show: {markers:?}"
        );

        let citation_row = layout.row(4);
        let citation = source.find("see[^a]").unwrap() + 3;
        let local = citation - citation_row.source_start();
        let visible = visible_markers_for_selection(&citation_row, local..local + 5);
        assert!(
            visible.iter().any(|range| citation_row
                .text
                .get(range.clone())
                .is_some_and(|text| text == "[^a]")),
            "selected footnote citation must reveal its source: {visible:?}"
        );
    }

    #[test]
    fn selection_markers_rewrap_selected_rows_and_clear_when_collapsed() {
        let source =
            "plain\n\n[长链接文字](https://example.com/very/long/path/without/spaces)\n\n# 标题\n";
        let mut layout = wrapped(source, width_for_columns(20.0));
        assert_eq!(layout.row(2).line_count(), 1, "hidden link fits one line");
        let before_heading: String = {
            let row = layout.row(4);
            visual_texts(&row).concat()
        };
        let link_label = source.find("长链接文字").unwrap();

        assert!(layout.set_marker_selection(link_label..link_label + "长链接文字".len()));
        assert!(
            layout.row(2).line_count() > 1,
            "revealed link source must wrap"
        );
        let after_heading: String = {
            let row = layout.row(4);
            visual_texts(&row).concat()
        };
        assert_eq!(after_heading, before_heading);

        assert!(layout.rewrap(Some(width_for_columns(15.0))));
        let wrapped_with_selection: Vec<String> = {
            let row = layout.row(2);
            visual_texts(&row).into_iter().map(str::to_owned).collect()
        };
        assert!(
            wrapped_with_selection.concat() == source.lines().nth(2).expect("selected link row"),
            "rewrap must keep the selected row's revealed markers: {wrapped_with_selection:?}"
        );
        assert!(
            wrapped_with_selection
                .iter()
                .any(|line| line.contains("](htt")),
            "the URL source must stay visible and wrapped: {wrapped_with_selection:?}"
        );

        assert!(layout.set_marker_selection(0..0));
        assert_eq!(
            layout.row(2).line_count(),
            1,
            "collapsing the selection restores hidden-marker wrapping"
        );
    }

    #[test]
    fn rewrap_preserves_the_active_rows_revealed_markers() {
        let source = "普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.com/docs)。";
        let mut layout = wrapped(source, width_for_columns(62.0));
        let caret = source.find("示例链接").unwrap() + 2;
        assert!(layout.set_active_caret(0, caret));
        assert!(layout.rewrap(Some(width_for_columns(50.0))));
        let texts = visual_texts(&layout.rows[0]);
        assert!(texts.iter().any(|line| line.contains("[示例链接](https")));
        assert_eq!(texts.concat(), source);
        assert!(
            texts
                .iter()
                .all(|line| !line.contains("https://example.com/docs")),
            "the visible URL should wrap inside the active row: {texts:?}"
        );

        assert!(layout.rewrap(None));
        assert_eq!(visual_texts(&layout.row(0)), vec![source]);
    }

    #[test]
    fn inactive_rows_ignore_hidden_inline_marker_widths() {
        let source = "前缀 **粗体** 后缀";
        let mut layout = wrapped(source, width_for_columns(15.0));
        assert_eq!(visual_texts(&layout.row(0)), vec![source]);

        let caret = source.find("粗体").unwrap() + 1;
        assert!(layout.set_active_caret(0, caret));
        assert!(
            layout.row(0).line_count() > 1,
            "revealed markers should reflow the active row: {:?}",
            visual_texts(&layout.row(0))
        );
    }

    #[test]
    fn read_only_layout_keeps_active_markers_hidden() {
        let source = "# 标题 **粗体** 后续文本继续延伸\n\nplain";
        let mut layout = wrapped(source, width_for_columns(12.0));
        let hidden = layout.row(0).visual_lines.to_vec();
        let caret = source.find('标').unwrap();
        assert!(layout.set_active_caret(0, caret));
        assert_ne!(layout.row(0).visual_lines.to_vec(), hidden);

        assert!(layout.set_read_only(true));
        assert!(layout.is_read_only());
        assert_eq!(layout.active_caret(), None);
        assert_eq!(layout.row(0).visual_lines.to_vec(), hidden);

        // Clicking/caret moves in read-only mode never reveal markers again.
        assert!(!layout.set_active_caret(0, caret));
        assert_eq!(layout.active_caret(), None);
        assert_eq!(layout.row(0).visual_lines.to_vec(), hidden);

        // Leaving read-only restores the normal caret-driven reveal.
        assert!(!layout.set_read_only(false));
        assert!(!layout.is_read_only());
        assert!(layout.set_active_caret(0, caret));
        assert_ne!(layout.row(0).visual_lines.to_vec(), hidden);
    }

    #[test]
    fn soft_wrap_breaks_an_overlong_link_without_losing_bytes() {
        let source = "[这是一个非常长的链接标签文本](https://example.com/a/very/long/path)";
        let layout = wrapped(source, width_for_columns(8.0));
        let row = layout.row(0);
        assert!(row.line_count() > 2);
        assert_eq!(row.visual_lines[0].start, 0);
        assert_eq!(row.visual_lines.last().unwrap().end, source.len());
        for pair in row.visual_lines.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
            assert!(pair[0].start < pair[0].end);
        }
    }

    #[test]
    fn soft_wrap_keeps_ascii_words_and_hangs_an_unplaceable_closing_mark() {
        let source = "alpha beta.";
        let layout = wrapped(source, width_for_columns(6.0));
        let row = layout.row(0);
        assert_eq!(visual_texts(&row), vec!["alpha ", "beta."]);

        let source = "test 。next";
        let layout = wrapped(source, width_for_columns(6.0));
        let row = layout.row(0);
        assert_eq!(visual_texts(&row), vec!["test 。", "next"]);

        let source = "test 。 next";
        let layout = wrapped(source, width_for_columns(6.0));
        let row = layout.row(0);
        assert_eq!(visual_texts(&row), vec!["test 。 ", "next"]);
    }

    #[test]
    fn source_soft_wrap_applies_the_same_cjk_prohibitions() {
        let source = "测试。后续";
        let layout = source_layout(source, Some(width_for_columns(6.0)));
        let row = layout.row(0);
        assert_eq!(visual_texts(&row), vec!["测试。", "后续"]);
    }

    #[test]
    fn soft_wrap_code_breaks_anywhere_but_tables_do_not_wrap() {
        let code = "```\nlet value = some_really_long_identifier_name;\n```";
        let layout = wrapped(code, width_for_columns(8.0));
        let code_row = layout
            .rows
            .iter()
            .find(|row| row.text.contains("some_really"))
            .expect("code row");
        assert!(code_row.line_count() > 1);

        let table = "| a | b |\n| - | - |\n| 1 | 2 |";
        let layout = wrapped(table, width_for_columns(4.0));
        assert!(
            layout
                .rows
                .iter()
                .filter(|row| row.kind == RowKind::Table)
                .all(|row| row.line_count() == 1)
        );
    }

    #[test]
    fn wrapped_caret_and_hit_test_round_trip() {
        let source = "one two three four five six";
        let layout = wrapped(source, width_for_columns(10.0));
        for (offset, _) in source.char_indices() {
            let position = layout.caret_position(offset).unwrap();
            let info = layout.row(position.row);
            let visual = info.visual_line(position.line);
            let local = offset - info.source_start();
            assert!(local >= visual.start && local <= visual.end);
            let visible: Vec<Range<usize>> = Vec::new();
            let x = info.x_at_local_in_line_visible(local, position.line, &visible);
            let hit = layout.offset_for_line_visible_x(position.row, position.line, x, &visible);
            assert_eq!(hit, offset, "offset {offset}");
        }
    }

    #[test]
    fn up_and_down_cross_visual_lines_and_home_end_stay_logical() {
        let source = "one two three four five six seven eight";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() > 2);
        let first = 0;
        let second = row.visual_lines[1].start;
        let third = row.visual_lines[2].start;
        assert_eq!(layout.move_caret(source, first, CaretMotion::Down), second);
        assert_eq!(layout.move_caret(source, second, CaretMotion::Down), third);
        assert_eq!(layout.move_caret(source, third, CaretMotion::Up), second);
        assert_eq!(layout.move_caret(source, third, CaretMotion::LineStart), 0);
        assert_eq!(
            layout.move_caret(source, first, CaretMotion::LineEnd),
            source.len()
        );
    }

    #[test]
    fn active_wrapped_list_continuation_aligns_with_the_text_after_its_prefix() {
        let source = "- one two three four five six seven eight nine ten";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() > 1, "expected a wrapped list item");
        // The prefix is revealed for the whole active list item.
        let visible = visible_markers_for_caret(&row, 0);
        let prefix = row.spans.first().expect("list prefix");
        assert!(prefix.marker && prefix.range.start == 0);
        let text_start = row
            .spans
            .iter()
            .find(|span| !span.marker)
            .expect("list text")
            .range
            .start;

        // The first line starts at the plain-text column with the prefix in
        // front of the text; continuation lines start where that text starts.
        let first_text_x = row.x_at_local_in_line_visible(text_start, 0, &visible);
        let second = row.visual_line(1);
        let second_text_x = row.x_at_local_in_line_visible(second.start, 1, &visible);
        assert!(
            (first_text_x - second_text_x).abs() < 0.01,
            "wrapped continuation {second_text_x} must align with the first text {first_text_x}"
        );
        assert!(second_text_x > row.visible_text_start(&visible, 0));

        // Without the revealed prefix both visual lines keep the rich indent.
        for line in 0..row.line_count() {
            assert!((row.visible_text_start(&[], line) - row.content_x).abs() < 0.01);
        }
    }

    #[test]
    fn up_down_across_wrapped_list_lines_preserves_horizontal_position() {
        let source = "- one two three four five six seven eight nine ten";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() > 1, "expected a wrapped list item");
        let offset = row.source_start() + row.visual_line(1).start;

        let up = layout.move_caret(source, offset, CaretMotion::Up);
        assert!(up < offset);
        let up_line = row.line_for_local(up - row.source_start());
        assert_eq!(up_line, 0);
        let down_markers = visible_markers_for_caret(&row, offset - row.source_start());
        let up_markers = visible_markers_for_caret(&row, up - row.source_start());
        let x_down = row.x_at_local_in_line_visible(offset - row.source_start(), 1, &down_markers);
        let x_up = row.x_at_local_in_line_visible(up - row.source_start(), 0, &up_markers);
        assert!(
            (x_up - x_down).abs() < row.char_width(),
            "vertical movement must not jump by the whole prefix: {x_up} vs {x_down}"
        );
        assert_eq!(layout.move_caret(source, up, CaretMotion::Down), offset);
    }

    #[test]
    fn selection_geometry_is_split_per_visual_line() {
        let source = "one two three four five six seven";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() > 2);
        let segments = layout.selection_segments_for_row_visible(0, &(0..source.len()), &[]);
        assert_eq!(segments.len(), row.line_count());
        for segment in &segments {
            assert!(segment.x2 > segment.x1);
            assert!(segment.line < row.line_count());
        }
        assert_eq!(
            layout.selection_visual_range(&(0..source.len())),
            Some(0..=row.line_count() - 1)
        );
    }

    #[test]
    fn content_y_anchor_maps_to_visual_lines_and_survives_rewrap() {
        let source = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen";
        let mut layout = wrapped(source, width_for_columns(10.0));
        let count = layout.visual_line_count();
        assert!(count >= 3);
        for (row, info) in layout.rows.iter().enumerate() {
            for line in 0..info.line_count() {
                let visual = info.visual_start() + line;
                let top = layout.visual_top(row, line);
                let y = top + info.line_height * 0.5;
                assert_eq!(
                    layout.visual_at_content_y(y),
                    Some((row, line)),
                    "visual {visual}"
                );
            }
        }

        // Capture the source line at a mid-document viewport top, rewrap, and
        // map the same source offset back to a new visual line.
        let top = layout.total_height * 0.5;
        let (row, line) = layout.visual_at_content_y(top).unwrap();
        let info = layout.row(row);
        let visual_line = info.visual_line(line);
        let within = top - layout.visual_top(row, line);
        assert!(within >= 0.0 && within <= info.line_height);

        assert!(layout.rewrap(Some(width_for_columns(7.0))));
        let info = layout.row(row);
        let new_line = info.line_for_local(visual_line.start.min(info.text.len()));
        let target = layout.visual_top(row, new_line) + within.min(info.line_height);
        assert!(target.is_finite() && target >= 0.0);
        let (hit_row, _) = layout.visual_at_content_y(target + 0.1).unwrap();
        assert_eq!(hit_row, row);
    }

    #[test]
    fn viewport_offsets_map_to_visual_lines_after_the_pressed_row_is_gone() {
        let source = "one two three four five six seven eight nine ten eleven twelve\n\nsecond paragraph continues after the first visual block\n";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() >= 3);
        let line_height = row.line_height;

        // The first visual line is partly scrolled above the viewport: a
        // pointer at the very top still belongs to that line.
        assert_eq!(
            layout.visual_at_viewport_y(1, line_height * 0.5, 0.0),
            Some(1)
        );
        // Half a line below the viewport top selects the next visual line.
        assert_eq!(
            layout.visual_at_viewport_y(1, line_height * 0.5, line_height),
            Some(2)
        );
        // A pointer above the viewport or a tail-row viewport top clamps into
        // the document instead of inventing a row.
        assert_eq!(layout.visual_at_viewport_y(1, 0.0, -line_height), Some(1));
        assert_eq!(
            layout.visual_at_viewport_y(layout.visual_line_count() + 4, 0.0, line_height),
            Some(layout.visual_line_count())
        );
        assert_eq!(
            layout.visual_at_viewport_y(0, 0.0, layout.total_height + 100.0),
            Some(layout.visual_line_count())
        );
    }

    #[test]
    fn drag_offsets_cross_visual_lines_in_both_directions() {
        let source = "one two three four five six seven eight nine ten eleven twelve\n\nsecond paragraph continues after the first visual block\n";
        let layout = wrapped(source, width_for_columns(10.0));
        let row = layout.row(0);
        assert!(row.line_count() >= 3);
        assert_eq!(layout.visual_for_drag(0, 0.0), 0);
        assert_eq!(layout.visual_for_drag(0, row.line_height * 1.5), 1);
        assert_eq!(layout.visual_for_drag(0, row.line_height * 2.5), 2);
        assert_eq!(layout.visual_for_drag(2, -1.0), 1);
        // A press on a later source row still maps to the real visual-line
        // sequence instead of the ListView's average-height virtual space.
        let later = layout.rows.len() - 1;
        let later_visual = layout.row(later).visual_start();
        assert_eq!(layout.visual_for_drag(later_visual, 0.0), later_visual);
        assert_eq!(
            layout.visual_for_drag(0, layout.total_height + 100.0),
            layout.visual_line_count() - 1
        );
    }

    #[test]
    fn drag_offsets_use_real_visual_heights_for_mixed_rows() {
        let source =
            "# Heading\n\nbody one two three four five six seven eight\n\n```\ncode\n```\n";
        let layout = wrapped(source, width_for_columns(10.0));
        // Press on any visual line: half a line height stays on it, and the
        // line's bottom belongs to the next visual line, regardless of the
        // heading/body/code row heights mixed around it.
        for (row, info) in layout.rows.iter().enumerate() {
            for line in 0..info.line_count() {
                let visual = info.visual_start() + line;
                assert_eq!(
                    layout.visual_for_drag(visual, info.line_height * 0.5),
                    visual,
                    "row {row} line {line}"
                );
                if visual + 1 < layout.visual_line_count() {
                    assert_eq!(
                        layout.visual_for_drag(visual, info.line_height),
                        visual + 1,
                        "row {row} line {line} bottom"
                    );
                }
            }
        }
    }

    #[test]
    fn active_row_rewraps_when_markers_are_revealed_and_restores_when_inactive() {
        let source = "# 标题 **粗体** 后续文本继续延伸

plain";
        let mut layout = wrapped(source, width_for_columns(12.0));
        let before = layout.row(0).visual_lines.to_vec();
        let caret = source.find('标').unwrap();
        assert!(layout.set_active_caret(0, caret));
        assert_ne!(layout.row(0).visual_lines.to_vec(), before);
        let visible = visible_markers_for_caret(&layout.row(0), caret);
        assert!(!visible.is_empty());
        for line in 0..layout.row(0).line_count() {
            let _ = layout
                .row(0)
                .x_at_local_in_line_visible(caret, line, &visible);
        }

        assert!(layout.set_active_caret(2, 0));
        assert_eq!(layout.row(0).visual_lines.to_vec(), before);
    }

    #[test]
    fn rewrap_updates_geometry_without_reparsing_and_is_reversible() {
        let source = "one two three four five six seven eight nine ten";
        let mut layout = layout(source);
        let unwrapped_height = layout.total_height;
        assert_eq!(layout.row(0).line_count(), 1);
        assert!(layout.rewrap(Some(width_for_columns(10.0))));
        assert!(layout.row(0).line_count() > 1);
        assert!(layout.total_height > unwrapped_height);
        assert_eq!(layout.visual_line_count(), layout.row(0).line_count());
        assert!(!layout.rewrap(Some(width_for_columns(10.0))));
        assert!(layout.rewrap(None));
        assert_eq!(layout.row(0).line_count(), 1);
        assert!((layout.total_height - unwrapped_height).abs() < 0.01);
        assert_eq!(layout.visual_line_count(), layout.row_count());
    }

    fn normalized_spans(spans: &[StyleSpan]) -> Vec<StyleSpan> {
        let mut out: Vec<StyleSpan> = Vec::new();
        for span in spans {
            if let Some(last) = out.last_mut()
                && last.range.end == span.range.start
                && last.same_style(span)
            {
                last.range.end = span.range.end;
            } else {
                out.push(span.clone());
            }
        }
        out
    }

    fn assert_layout_matches(left: &WysiwygLayout, right: &WysiwygLayout) {
        assert_eq!(left.rows.len(), right.rows.len());
        assert_eq!(left.source_len, right.source_len);
        assert!(
            (left.total_height - right.total_height).abs() < 0.01,
            "total height: {} vs {}",
            left.total_height,
            right.total_height
        );
        assert!(
            (left.content_width - right.content_width).abs() < 0.01,
            "content width: {} vs {}",
            left.content_width,
            right.content_width
        );
        for (index, (left, right)) in left.rows.iter().zip(&right.rows).enumerate() {
            assert_eq!(left.text, right.text, "row {index} text");
            assert_eq!(
                left.source_start(),
                right.source_start(),
                "row {index} start"
            );
            assert_eq!(left.source_end(), right.source_end(), "row {index} end");
            assert_eq!(left.kind, right.kind, "row {index} kind");
            assert_eq!(left.level, right.level, "row {index} level");
            assert_eq!(
                left.code_highlight(),
                right.code_highlight(),
                "row {index} code highlight"
            );
            assert_eq!(
                left.code_content_start(),
                right.code_content_start(),
                "row {index} code content start"
            );
            assert_eq!(left.quote_depth, right.quote_depth, "row {index} quote");
            assert_eq!(left.list_depth, right.list_depth, "row {index} list");
            assert_eq!(left.readonly, right.readonly, "row {index} readonly");
            match (&left.table, &right.table) {
                (None, None) => {}
                (Some(left), Some(right)) => {
                    assert_eq!(left.row, right.row, "row {index} table row");
                    assert_eq!(
                        left.table_index, right.table_index,
                        "row {index} table index"
                    );
                    assert_eq!(left.grid, right.grid, "row {index} table grid");
                    assert_eq!(left.widths, right.widths, "row {index} table widths");
                    assert!(
                        (left.total_width - right.total_width).abs() < 0.01,
                        "row {index} table total width"
                    );
                }
                _ => panic!("row {index} table metadata differs"),
            }
            assert_eq!(
                left.table_after, right.table_after,
                "row {index} table after"
            );
            assert_eq!(
                left.table_add_row, right.table_add_row,
                "row {index} table add row"
            );
            assert_eq!(left.raw_columns, right.raw_columns, "row {index} columns");
            assert_eq!(
                left.visual_start(),
                right.visual_start(),
                "row {index} visual"
            );
            assert_eq!(left.visual_lines, right.visual_lines, "row {index} lines");
            assert_eq!(
                normalized_spans(&left.spans),
                normalized_spans(&right.spans),
                "row {index} spans"
            );
            assert!((left.top() - right.top()).abs() < 0.01, "row {index} top");
            assert!(
                (left.height - right.height).abs() < 0.01,
                "row {index} height"
            );
            match (&left.footnote, &right.footnote) {
                (None, None) => {}
                (Some(left), Some(right)) => {
                    assert_eq!(left.label, right.label, "row {index} footnote label");
                    assert_eq!(left.number, right.number, "row {index} footnote number");
                    assert_eq!(left.prefix, right.prefix, "row {index} footnote prefix");
                }
                _ => panic!("row {index} footnote metadata differs"),
            }
        }
        assert_eq!(
            left.readonly_ranges(),
            right.readonly_ranges(),
            "readonly ranges"
        );
    }

    fn apply_local(source: &str, range: Range<usize>, replacement: &str) -> WysiwygLayout {
        let mut edited = source.to_owned();
        edited.replace_range(range.clone(), replacement);
        let mut local = layout(source);
        local
            .apply_local_edit(range.clone(), replacement)
            .unwrap_or_else(|| {
                panic!(
                    "local edit should be supported: source={source:?} range={range:?} replacement={replacement:?}"
                )
            });
        let rebuilt = layout(&edited);
        assert_layout_matches(&local, &rebuilt);
        local
    }

    /// Apply an edit that may be either incremental or a full-rebuild
    /// fallback; when the local path accepts it, the result must match a full
    /// rebuild exactly. Returns `true` when the local path handled the edit.
    fn apply_local_or_compare(source: &str, range: Range<usize>, replacement: &str) -> bool {
        let mut edited = source.to_owned();
        edited.replace_range(range.clone(), replacement);
        let mut local = layout(source);
        let applied = local.apply_local_edit(range, replacement).is_some();
        if applied {
            assert_layout_matches(&local, &layout(&edited));
        }
        applied
    }

    #[test]
    fn local_insert_updates_text_offsets_and_matches_full_rebuild() {
        let source = "alpha\nbeta\n# heading\n\n- item\n";
        let layout = apply_local(source, 2..2, "X");
        assert_eq!(layout.row(0).text, "alXpha");
        assert_eq!(layout.row(1).source_start(), 7);
        assert_eq!(layout.row(1).visual_start(), 1);
        assert_eq!(layout.source_len, source.len() + 1);
        assert!(spans_cover_text(
            &layout.row(0).spans,
            layout.row(0).text.len()
        ));
    }

    #[test]
    fn local_insert_inside_bold_link_and_code_matches_full_rebuild() {
        let source = "intro **bold** and [link](https://example.com) `code` tail\n";
        let bold = source.find("bold").unwrap();
        apply_local(source, bold + 1..bold + 1, "X");

        let link = source.find("link").unwrap();
        apply_local(source, link + 2..link + 2, "X");

        let code = source.find("code").unwrap();
        apply_local(source, code + 1..code + 1, "X");
    }

    #[test]
    fn local_delete_inside_styled_span_matches_full_rebuild() {
        let source = "intro **bold** tail\n";
        let bold = source.find("bold").unwrap();
        apply_local(source, bold + 1..bold + 2, "");
    }

    #[test]
    fn local_insert_and_delete_cjk_match_full_rebuild() {
        let source = "你好世界\n第二行\n";
        apply_local(source, 3..3, "测试");
        apply_local(source, 3..6, "");
        apply_local(source, 3..3, "😀");
    }

    #[test]
    fn local_edit_on_incomplete_table_prefix_matches_full_rebuild() {
        apply_local("|\n", 1..1, "a");
    }

    #[test]
    fn local_edit_with_wrapping_matches_full_rebuild() {
        let source = "one two three four five six seven eight nine ten\ntail\n";
        let width = width_for_columns(10.0);
        let at = source.find("five").unwrap() + 2;
        let mut edited = source.to_owned();
        edited.replace_range(at..at, " extra words");
        let mut layout = wrapped(source, width);
        let old_visual = layout.row(0).line_count();
        let edit = layout
            .apply_local_edit(at..at, " extra words")
            .expect("wrapped local edit");
        assert!(edit.new_visual_count > old_visual);
        assert_eq!(
            layout.row(1).visual_start(),
            layout.row(0).visual_start() + layout.row(0).line_count()
        );
        assert_layout_matches(&layout, &wrapped(&edited, width));
    }

    #[test]
    fn preview_replacement_supports_single_visual_line_selections() {
        let source = "say hello world\nnext\n";
        let plain = layout(source);
        let hello = source.find("hello").unwrap();
        assert!(plain.supports_preview_replacement(&(hello..hello + "hello".len())));
        assert!(plain.supports_preview_replacement(&(hello..hello)));
        // Cross-row selections cannot be reversed with one local edit.
        assert!(!plain.supports_preview_replacement(&(2..source.find("next").unwrap())));
        // Selections spanning wrapped visual lines use the overlay fallback
        // because the hidden IME input only owns the caret's visual line.
        let wrapped = wrapped("one two three four five six seven\n", 120.0);
        assert!(wrapped.row(0).line_count() > 1);
        assert!(!wrapped.supports_preview_replacement(&(2..30)));
        // Markdown markers need the full parser when the preview ends.
        let markers = layout("**bold** tail\n");
        assert!(!markers.supports_preview_replacement(&(0..8)));
        assert!(markers.supports_preview_replacement(&(2..6)));
        // Table cells keep the overlay path.
        let table = layout("| a | b |\n| - | - |\n| one | two |\n");
        let one = table.row(2).text.find("one").unwrap();
        let start = table.row(2).source_start() + one;
        assert!(!table.supports_preview_replacement(&(start..start + 3)));
        // Source rows are unparsed and accept Markdown marker text in place.
        let source = WysiwygLayout::build_source("# heading\n", 1.0, FontMetrics::default(), None);
        assert!(source.supports_preview_replacement(&(0..9)));
    }

    #[test]
    fn local_edit_incremental_leaves_and_fallback_boundaries() {
        let source = "alpha\nbeta\n";
        let mut alpha = layout(source);
        assert!(alpha.apply_local_edit(2..2, "\n").is_some());
        // Inline Markdown markers inside a leaf paragraph are re-parsed
        // through the bounded block window and match a full rebuild.
        assert!(apply_local_or_compare(source, 2..2, "*"));
        assert!(apply_local_or_compare(source, 2..2, "["));
        assert!(apply_local_or_compare(source, 2..2, "`"));
        assert!(apply_local_or_compare(source, 0..0, " "));
        let mut alpha = layout(source);
        assert!(alpha.apply_local_edit(5..5, "x").is_some());

        // Editing an empty line inside a leaf window is handled by the block
        // re-parse; the committed row still gets the image metadata.
        assert!(apply_local_or_compare("\n", 0..0, "![a](assets/a.png)"));
        let image_layout = layout("![a](assets/a.png)\n");
        assert_eq!(image_layout.row(0).kind, RowKind::Image);
        assert!(image_layout.row(0).image.is_some());
        assert!(apply_local_or_compare("text\n", 4..4, "![a](assets/a.png)"));

        assert!(apply_local_or_compare("1\n", 1..1, "."));

        assert!(apply_local_or_compare("**bold**\n", 0..2, ""));
        assert!(apply_local_or_compare("**bold**\n", 1..1, "x"));
        let mut markers = layout("**bold**\n");
        assert!(markers.apply_local_edit(2..2, "x").is_some());

        let mut heading = layout("# heading\n");
        assert!(heading.apply_local_edit(2..2, "x").is_some());
        assert!(apply_local_or_compare("# heading\n", 0..0, "x"));
    }

    #[test]
    fn random_structural_edits_match_full_rebuild() {
        fn next(seed: &mut u64) -> u64 {
            *seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *seed >> 33
        }
        let sources = [
            "alpha beta\n\ngamma delta\n",
            "# heading\n\nparagraph **bold** text\n\n- list item\n- second\n\ntail\n",
            "- item\n\n  indented\n\npara\n",
            "> quote\n\npara with *em* and _under_\n\n```\ncode\n```\n",
            "| a | b |\n| - | - |\n| 1 | 2 |\n\ntext\n\n---\n\nafter\n",
            "---\ntitle: meta\n---\n\nbody **x**\n",
            "[ref]: https://example.com\n\nsee [ref] and [link](https://a)\n",
            "a\n\nb\n\nc\n",
        ];
        let replacements = [
            "*", "**", "[", "]", "`", "~", "_", "#", "\\", "|", "=", "!", "<", "![i](p)", "[a](b)",
            "\n", "\n\n", "**x**", "`c`", "***", "~~",
        ];
        let marker_chars = [
            '*', '[', ']', '`', '~', '_', '#', '\\', '|', '=', '!', '<', '>', '\n',
        ];
        let mut seed = 0x5eed_beef_u64;
        for source in sources {
            let mut source = source.to_owned();
            let mut current = layout(&source);
            for _ in 0..160 {
                let boundaries: Vec<usize> = source
                    .char_indices()
                    .map(|(index, _)| index)
                    .chain(std::iter::once(source.len()))
                    .collect();
                let a_index = (next(&mut seed) as usize) % boundaries.len();
                let a = boundaries[a_index];
                let replacement = replacements[(next(&mut seed) as usize) % replacements.len()];
                let (b, replacement) = if next(&mut seed).is_multiple_of(3) {
                    let b_index =
                        (a_index + 1 + (next(&mut seed) as usize % 3)).min(boundaries.len() - 1);
                    let b = boundaries[b_index];
                    if source[a..b].chars().any(|c| marker_chars.contains(&c)) {
                        (b, "")
                    } else {
                        (a, replacement)
                    }
                } else {
                    (a, replacement)
                };
                let mut edited = source.clone();
                edited.replace_range(a..b, replacement);
                if current.apply_local_edit(a..b, replacement).is_some() {
                    let rebuilt = layout(&edited);
                    assert_eq!(current.metadata(), rebuilt.metadata());
                    assert_eq!(current.table_count(), rebuilt.table_count());
                    assert_layout_matches(&current, &rebuilt);
                } else {
                    current = layout(&edited);
                }
                source = edited;
            }
        }
    }

    #[test]
    fn block_reparse_preserves_active_caret_wrapping() {
        let source = "alpha **bold** tail\n\nnext\n";
        let width = width_for_columns(10.0);
        let mut local = wrapped(source, width);
        let active_offset = source.find("tail").unwrap();
        let position = local.caret_position(active_offset).expect("caret");
        local.set_active_caret(position.row, position.local);
        let at = source.find("**").unwrap();
        let mut edited = source.to_owned();
        edited.insert(at, '*');
        let mut expected = wrapped(&edited, width);
        let expected_position = expected
            .caret_position(active_offset + 1)
            .expect("mapped caret");
        expected.set_active_caret(expected_position.row, expected_position.local);
        local
            .apply_local_edit(at..at, "*")
            .expect("structural edit with active caret");
        assert_layout_matches(&local, &expected);
    }

    #[test]
    fn emptying_an_interrupting_ordered_list_item_reparses() {
        let source = "para\n1. r\n";
        let body = source.rfind('r').unwrap();
        // The fast path rejects the change and the block window re-parse
        // produces the exact full-rebuild layout.
        assert!(apply_local_or_compare(source, body..body + 1, " "));
    }

    #[test]
    fn repeated_marker_insertion_in_a_paragraph_matches_full_rebuild() {
        let mut source = "前言，包含 **粗体** 与更多文本。\n第二行。\n尾段。\n".to_owned();
        let mut local = layout(&source);
        let at = source.find("包含").unwrap();
        for i in 0..24 {
            let mut edited = source.clone();
            edited.insert(at, '*');
            let result = local.apply_local_edit(at..at, "*");
            assert!(result.is_some(), "iteration {i} source={source:?}");
            assert_layout_matches(&local, &layout(&edited));
            source = edited;
        }
    }

    #[test]
    fn block_reparse_falls_back_for_definitions_raw_html_and_boundaries() {
        let cases: &[(&str, Range<usize>, &str)] = &[
            // Raw HTML blocks stay on the full rebuild path.
            ("<div>html</div>\n\nnext\n", 5..5, "*"),
            // Front matter rows stay read-only metadata.
            ("---\ntitle: x\n---\n\nbody\n", 6..6, "x"),
            // Global definitions resolve spans across blocks.
            ("[ref]: https://example.com\n\ntail\n", 30..30, "*"),
            ("[^a]: note\n\ntail\n", 15..15, "*"),
            // Creating definitions or raw HTML from a paragraph.
            ("text\n", 4..4, "\n[^a]: note\n"),
            ("text\n", 4..4, "\n<div>x</div>\n"),
            // A list can absorb or release indented blocks across blank lines.
            ("- item\n\n  indented\n\npara\n", 0..0, "_"),
            // Editing the closing fence can leave an unclosed code block that
            // would swallow the following rows in the full document.
            ("```\ncode\n```\n\nnext\n", 10..13, "x"),
        ];
        for (source, range, replacement) in cases {
            let mut local = layout(source);
            assert!(
                local.apply_local_edit(range.clone(), replacement).is_none(),
                "edit must fall back to a full rebuild: source={source:?} range={range:?} replacement={replacement:?}"
            );
        }
        // Creating a list/quote/table/code block from a paragraph takes the
        // incremental window path when the result matches a full rebuild.
        for (source, range, replacement) in [
            ("text\n", 4..4, "\n- item"),
            ("text\n", 4..4, "\n> quote"),
            ("text\n", 4..4, "\n```\nx\n```"),
            ("text\n", 4..4, "\n# heading\n\n"),
        ] {
            assert!(apply_local_or_compare(source, range, replacement));
        }
    }

    #[test]
    fn block_reparse_containers_and_tables_match_full_rebuild() {
        // List items, block quotes, fenced code and tables are rebuilt from
        // their bounded window and match a full rebuild exactly.
        assert!(apply_local_or_compare("- item\n- second\n", 2..2, "*"));
        assert!(apply_local_or_compare("- item\n", 6..6, "\n- "));
        assert!(apply_local_or_compare("> quote\n", 2..2, "*"));
        assert!(apply_local_or_compare(
            "```\ncode\n```\n\nnext\n",
            4..4,
            "*"
        ));

        let table = "| a | b |\n| - | - |\n| 1 | 2 |\n\ntail\n";
        let header = table.find('a').unwrap();
        assert!(apply_local_or_compare(
            table,
            header..header + 1,
            "long **bold** cell"
        ));
        let body = table.find('1').unwrap();
        assert!(apply_local_or_compare(table, body..body, "| 3 | 4 |\n"));
        assert!(apply_local_or_compare(table, header..header + 1, "*"));

        // Table geometry at the window boundary: the blank row after a table
        // keeps its add-row width, and later tables keep their indices/grids.
        let two_tables =
            "| a | b |\n| - | - |\n| 1 | 2 |\n\n| c | d |\n| - | - |\n| 3 | 4 |\n\ntail\n";
        let first = two_tables.find('a').unwrap();
        assert!(apply_local_or_compare(
            two_tables,
            first..first + 1,
            "long **bold** header"
        ));
    }

    #[test]
    fn local_edits_reparse_when_inline_delimiter_flanking_can_change() {
        for (source, range, replacement, expected_local) in [
            // Removing the space that made the opener invalid must turn the
            // run into real emphasis, not keep the old plain spans.
            ("*foo *", 4..5, "", true),
            ("_ foo_", 1..2, "", true),
            ("~~ foo~~", 2..3, "", true),
            // Adding whitespace on an emphasis inner edge disables it.
            ("**foo**", 2..2, " ", true),
            ("***foo***", 3..3, " ", true),
            // Replacing the first/last word character with whitespace does
            // the same without touching a marker byte.
            // `* oo*` becomes a bullet list, which the window re-parse covers.
            ("*foo*", 1..2, " ", true),
            ("**foo**", 4..5, " ", true),
        ] {
            assert_eq!(
                apply_local_or_compare(source, range, replacement),
                expected_local,
                "flanking leaf edit: source={source:?} replacement={replacement:?}"
            );
        }

        // Ordinary edits inside a styled run stay on the local path and keep
        // the same emphasis metadata as a full rebuild.
        let mut bold = layout("**foo bar**");
        let edit = bold
            .apply_local_edit(4..5, "")
            .expect("delete inside bold run");
        assert!(edit.byte_delta == -1);
        assert!(
            bold.row(0)
                .spans
                .iter()
                .any(|span| span.bold && span.range == (2..8))
        );

        let mut plain = layout("*foo* bar");
        assert!(plain.apply_local_edit(7..7, "X").is_some());
    }

    #[test]
    fn typing_into_a_toolbar_italic_placeholder_builds_the_styled_run() {
        // `Primary+I` with no selection inserts `**` and puts the caret between
        // the markers. The preview edit must split the literal pair into an
        // italic run immediately, so IME preedit stays inline and the closing
        // markers move with the composition instead of being covered.
        let mut placeholder = layout("**");
        assert!(placeholder.apply_local_preedit(1..1, "中").is_some());
        let run = placeholder.rows[0]
            .spans
            .iter()
            .find(|span| &placeholder.row(0).text[span.range.clone()] == "中")
            .expect("typed run");
        assert!(run.italic && !run.marker);
        assert_eq!(placeholder.row(0).text, "*中*");
    }

    #[test]
    fn empty_toolbar_placeholders_preview_inline_and_reverse() {
        for (source, at, expected) in [
            ("~~~~", 2, "~~中~~"),
            ("****", 2, "**中**"),
            ("**", 1, "*中*"),
            ("``", 1, "`中`"),
        ] {
            let mut preview = layout(source);
            assert!(
                preview.apply_local_preedit(at..at, "中").is_some(),
                "placeholder preview must stay inline: {source:?}"
            );
            assert_eq!(preview.row(0).text, expected);
            let run = preview.rows[0]
                .spans
                .iter()
                .find(|span| &preview.row(0).text[span.range.clone()] == "中")
                .expect("typed run");
            assert!(!run.marker);
            assert!(
                run.bold || run.italic || run.strikethrough || run.code,
                "typed run must carry the placeholder style: {source:?}"
            );

            assert!(
                preview
                    .apply_local_preedit(at..at + "中".len(), "")
                    .is_some(),
                "placeholder preview must reverse locally: {source:?}"
            );
            assert_eq!(preview.row(0).text, source);
            assert_eq!(
                preview
                    .row(0)
                    .spans
                    .iter()
                    .filter(|span| !span.marker)
                    .count(),
                0,
                "the reversed placeholder is marker-only again: {source:?}"
            );

            // Real edits re-parse the bounded leaf window and match a full
            // rebuild, so the committed row keeps the parser's final style.
            // `~~~~` is an unclosed fenced code block, which stays on the
            // container fallback path.
            assert!(
                apply_local_or_compare(source, at..at, "中"),
                "placeholder edit: {source:?}"
            );
        }
    }

    fn assert_row_store_matches_flat(store: &RowStore, expected: &[Row], right_padding: f32) {
        assert_eq!(store.len(), expected.len());
        let mut source = 0usize;
        let mut top = 0.0f64;
        let mut visual = 0usize;
        for (index, row) in expected.iter().enumerate() {
            let view = store.view_at(index);
            assert_eq!(view.source_start(), source, "row {index} source_start");
            assert_eq!(
                view.source_end(),
                source + row.text.len(),
                "row {index} source_end"
            );
            assert_eq!(view.visual_start(), visual, "row {index} visual_start");
            assert!(
                (view.top() - top as f32).abs() < 0.05,
                "row {index} top: {} vs {}",
                view.top(),
                top
            );
            assert_eq!(view.text, row.text, "row {index} text");
            assert_eq!(view.line_count(), row.line_count(), "row {index} lines");
            assert!(
                (store.width_at(index) - row_right_edge(row, right_padding)).abs() < 0.01,
                "row {index} width"
            );
            source += row.text.len() + 1;
            top += row.height as f64;
            visual += row.line_count();
        }
        assert!((store.total_height() - top as f32).abs() < 0.05);
        assert_eq!(store.total_visual(), visual);
    }

    #[test]
    fn chunked_row_store_splits_merges_and_replaces_with_exact_coordinates() {
        let mut source = String::new();
        for index in 0..320 {
            let width = (index % 11) + 3;
            source.push_str(&"x".repeat(width));
            source.push('\n');
        }
        let layout = WysiwygLayout::build_source(&source, 1.0, FontMetrics::default(), Some(180.0));
        let right_padding = layout.right_padding;
        let wrap_width = layout.wrap_width();
        let mut store = layout.rows.clone();
        let mut expected: Vec<Row> = layout.rows.iter().map(|row| row.row().clone()).collect();
        let initial_blocks = store.blocks.len();
        assert!(initial_blocks >= 3);
        assert_row_store_matches_flat(&store, &expected, right_padding);

        let mut previous_blocks = initial_blocks;
        let mut saw_split = false;
        let mut saw_merge = false;
        let template = expected[0].clone();
        for step in 0..180 {
            let index = 20 + (step * 13) % (expected.len().min(200));
            let mut row = template.clone();
            row.text = format!("inserted {step}");
            row.spans = plain_spans(&row.text);
            row.raw_columns = columns_of(&row.text, &row.metrics);
            row.apply_wrap(wrap_width, right_padding, &[]);
            let width = row_right_edge(&row, right_padding);
            expected.insert(index, row.clone());
            store.insert_rows_at(index, vec![row], vec![width]);
            assert_row_store_matches_flat(&store, &expected, right_padding);
            let blocks = store.blocks.len();
            saw_split |= blocks > previous_blocks;
            previous_blocks = blocks;
        }

        // A single large insertion must split every oversized block.
        let mut bulk_rows = Vec::new();
        let mut bulk_widths = Vec::new();
        for index in 0..700 {
            let mut row = template.clone();
            row.text = format!("bulk {index}");
            row.spans = plain_spans(&row.text);
            row.raw_columns = columns_of(&row.text, &row.metrics);
            row.apply_wrap(wrap_width, right_padding, &[]);
            bulk_widths.push(row_right_edge(&row, right_padding));
            bulk_rows.push(row);
        }
        let bulk_at = 17;
        expected.splice(bulk_at..bulk_at, bulk_rows.clone());
        store.insert_rows_at(bulk_at, bulk_rows, bulk_widths);
        assert_row_store_matches_flat(&store, &expected, right_padding);
        assert!(
            store
                .blocks
                .iter()
                .all(|block| !block.rows.is_empty() && block.rows.len() <= ROW_BLOCK_MAX)
        );
        saw_split |= store.blocks.len() > previous_blocks;
        previous_blocks = store.blocks.len();

        // Removing across several blocks shrinks and merges small neighbours.
        let start = 40;
        let end = 260;
        expected.drain(start..end);
        store.remove_range(start..end);
        assert_row_store_matches_flat(&store, &expected, right_padding);
        let blocks = store.blocks.len();
        saw_merge |= blocks < previous_blocks;
        previous_blocks = blocks;
        assert!(
            store
                .blocks
                .iter()
                .all(|block| !block.rows.is_empty() && block.rows.len() <= ROW_BLOCK_MAX)
        );

        // Replace a multi-block range with a different number of rows and
        // fewer rows again to exercise both grow and shrink paths.
        let replacement_count = 190;
        let mut rows = Vec::with_capacity(replacement_count);
        let mut widths = Vec::with_capacity(replacement_count);
        for index in 0..replacement_count {
            let mut row = template.clone();
            row.text = format!("replacement {index}");
            row.spans = plain_spans(&row.text);
            row.raw_columns = columns_of(&row.text, &row.metrics);
            row.apply_wrap(wrap_width, right_padding, &[]);
            widths.push(row_right_edge(&row, right_padding));
            rows.push(row);
        }
        expected.splice(10..120, rows.clone());
        store.replace_range(10..120, rows, widths);
        assert_row_store_matches_flat(&store, &expected, right_padding);
        let blocks = store.blocks.len();
        saw_split |= blocks > previous_blocks;
        saw_merge |= blocks < previous_blocks;
        previous_blocks = blocks;

        let mut shortened = template.clone();
        shortened.text = "short".to_owned();
        shortened.spans = plain_spans(&shortened.text);
        shortened.raw_columns = columns_of(&shortened.text, &shortened.metrics);
        shortened.apply_wrap(wrap_width, right_padding, &[]);
        expected[5] = shortened.clone();
        expected.drain(6..175);
        let width = row_right_edge(&shortened, right_padding);
        store.replace_range(5..175, vec![shortened], vec![width]);
        let blocks = store.blocks.len();
        saw_split |= blocks > previous_blocks;
        saw_merge |= blocks < previous_blocks;
        assert_row_store_matches_flat(&store, &expected, right_padding);

        assert!(saw_split, "direct insert/replace must split a block");
        assert!(saw_merge, "removal must merge or drop blocks");
    }

    #[test]
    fn multi_block_incremental_edits_match_full_rebuild() {
        fn build(source: &str, wrap_width: f32) -> WysiwygLayout {
            WysiwygLayout::build_with_font_wrap(
                source,
                &markdown::parse(source),
                1.0,
                FontMetrics::default(),
                Some(wrap_width),
            )
        }

        let mut source: String = (0..400)
            .map(|index| format!("paragraph {index} with some tail text\n\n"))
            .collect();
        let mut current = build(&source, 120.0);
        assert!(current.rows.blocks.len() >= 3);
        let mut applied = 0usize;
        for step in 0..120 {
            let row_count = current.row_count();
            let mut target = None;
            for probe in 0..row_count {
                let index = (step * 29 + probe) % row_count;
                let row = current.row(index);
                if row.kind == RowKind::Paragraph
                    && row.quote_depth == 0
                    && row.list_depth == 0
                    && !row.readonly
                    && row.table.is_none()
                    && row.spans.len() == 1
                    && !row.spans[0].marker
                    && row.text.chars().count() >= 4
                {
                    target = Some((index, row.text.len()));
                    break;
                }
            }
            let Some((index, len)) = target else {
                continue;
            };
            let row = current.row(index);
            let insert = step % 2 == 0;
            let local = if insert {
                row.text
                    .char_indices()
                    .nth(row.text.chars().count() / 2)
                    .map_or(0, |(offset, _)| offset)
            } else {
                row.text
                    .char_indices()
                    .nth((row.text.chars().count() / 2).max(1))
                    .map_or(len - 1, |(offset, _)| offset)
                    .min(len - 1)
            };
            let end = if insert { local } else { (local + 1).min(len) };
            let global = row.source_start() + local;
            let global_end = row.source_start() + end;
            let replacement = if insert { "x" } else { "" };
            let mut source_after = source.clone();
            source_after.replace_range(global..global_end, replacement);
            assert!(
                current
                    .apply_local_edit(global..global_end, replacement)
                    .is_some(),
                "plain multi-block edit must stay incremental"
            );
            source = source_after;
            assert_layout_matches(&current, &build(&source, 120.0));
            applied += 1;
        }
        assert!(applied >= 80, "edit sequence must exercise the layout");

        // Rewrap and block-window structural edits stay exact across blocks.
        assert!(current.rewrap(Some(90.0)));
        assert_layout_matches(&current, &build(&source, 90.0));
        let row_count = current.row_count();
        let index = (0..row_count)
            .find(|&index| {
                let row = current.row(index);
                row.kind == RowKind::Paragraph
                    && row.quote_depth == 0
                    && row.list_depth == 0
                    && !row.readonly
                    && row.spans.len() == 1
                    && !row.spans[0].marker
                    && row.text.chars().count() >= 4
            })
            .expect("multi-block fixture has a plain paragraph");
        let row = current.row(index);
        let position = row.source_start() + row.text.len() / 2;
        let position = source
            .get(position..)
            .and_then(|rest| rest.chars().next())
            .map(|character| position + character.len_utf8())
            .unwrap_or(position)
            .min(row.source_end());
        let mut source_after = source.clone();
        source_after.insert(position, '*');
        assert!(
            current.apply_local_edit(position..position, "*").is_some(),
            "structural edit must stay on the block-window path"
        );
        assert_layout_matches(&current, &build(&source_after, 90.0));
    }

    #[test]
    fn random_plain_edit_sequences_match_full_rebuild() {
        fn next(seed: &mut u64) -> u64 {
            *seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *seed >> 33
        }

        let sources = [
            "alpha beta gamma delta\nsecond line\n",
            "intro **bold text** and [link](https://example.com) tail\n\nnext\n",
            "# heading with text\n\n- list item with text\n  - nested item\n",
            "你好世界，这是普通段落。\n第二行中文内容。\n",
            "```rust\nfn main() { println!(\"ok\"); }\n```\n",
        ];
        let alphabet = [
            'a', 'Z', '中', '文', ' ', '.', ',', '，', '。', '-', '+', '>', '(', ')', '😀', '#',
            '*',
        ];
        let mut seed = 0x5eed_u64;

        for source in sources {
            let mut source = source.to_owned();
            let mut current = layout(&source);
            for _ in 0..160 {
                let row_index = (next(&mut seed) as usize) % current.rows.len();
                let row = current.row(row_index);
                let Some(span) = row
                    .spans
                    .iter()
                    .filter(|span| !span.marker)
                    .find(|span| span.range.end > span.range.start)
                else {
                    continue;
                };
                let span_text = row.text.get(span.range.clone()).unwrap_or_default();
                let boundaries = span_text
                    .char_indices()
                    .map(|(offset, _)| offset)
                    .collect::<Vec<_>>();
                if boundaries.is_empty() {
                    continue;
                }
                let pick = |seed: &mut u64| boundaries[(next(seed) as usize) % boundaries.len()];
                let insert = next(&mut seed).is_multiple_of(2);
                let (local, replacement) = if insert {
                    let local = pick(&mut seed);
                    let character = alphabet[(next(&mut seed) as usize) % alphabet.len()];
                    (local..local, character.to_string())
                } else {
                    let start = pick(&mut seed);
                    let mut end = start;
                    let mut chars = span_text[start..].chars();
                    if let Some(character) = chars.next() {
                        end = start + character.len_utf8();
                    }
                    if start == end {
                        continue;
                    }
                    (start..end, String::new())
                };
                let global = row.source_start() + span.range.start + local.start;
                let global_end = row.source_start() + span.range.start + local.end;
                let mut source_after = source.clone();
                source_after.replace_range(global..global_end, &replacement);
                if let Some(_edit) = current.apply_local_edit(global..global_end, &replacement) {
                    source = source_after;
                    assert_layout_matches(&current, &layout(&source));
                } else {
                    source = source_after;
                    current = layout(&source);
                }
                if current.rows.is_empty() {
                    break;
                }
            }
        }
    }

    #[test]
    fn local_table_cell_edits_match_full_rebuild() {
        let source = "| A | B |\n| - | - |\n| a | b |\n\n| C | D |\n| - | - |\n| c | d |\n\ntail\n";
        let a = source.find("| a |").unwrap() + 2;
        apply_local(source, a..a, "X");
        apply_local(source, a..a + 1, "alpha");
        apply_local(source, a..a + 1, "");

        let header = source.find("| A |").unwrap() + 2;
        apply_local(source, header..header + 1, "Name");

        let c = source.find("| c |").unwrap() + 2;
        apply_local(source, c..c, "YZ");

        let styled = "| A | B |\n| - | - |\n| **bold** | b |\n";
        let bold = styled.find("bold").unwrap();
        apply_local(styled, bold + 1..bold + 1, "X");
        apply_local(styled, bold..bold + 4, "xy");

        let quoted = "> | A | B |\n> | - | - |\n> | a | b |\n";
        let quoted_a = quoted.find("| a |").unwrap() + 2;
        apply_local(quoted, quoted_a..quoted_a, "Q");

        let list_table = "- | A | B |\n  | - | - |\n  | a | b |\n";
        let list_a = list_table.find("| a |").unwrap() + 2;
        apply_local(list_table, list_a..list_a, "L");

        let aligned = "| A | B |\n| :--- | ---: |\n| a | b |\n";
        let aligned_a = aligned.find("| a |").unwrap() + 2;
        apply_local(aligned, aligned_a..aligned_a, "aligned");

        let no_trailing_pipe = "| A | B\n| - | -\n| a | b\n";
        let plain_a = no_trailing_pipe.find("| a |").unwrap() + 2;
        apply_local(no_trailing_pipe, plain_a..plain_a, "no-pipe");

        // A typed trailing space stays outside the trimmed content but must
        // still match the full rebuild's padding geometry.
        let spaced = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let after_a = spaced.find("a").unwrap() + 1;
        apply_local(spaced, after_a..after_a, " ");

        // A blank line after the table owns the add-row geometry; update its
        // width when a cell edit changes the table width.
        let with_blank = "| a | b |\n| - | - |\n| 1 | 2 |\n\nnext\n";
        let one = with_blank.find("1").unwrap();
        apply_local(with_blank, one..one + 1, "long-cell");

        // A local edit before a table shifts later table grids and rows.
        let before_table = "text\n\n| a | b |\n| - | - |\n| 1 | 2 |\n";
        apply_local(before_table, 1..1, "X");
        apply_local(before_table, 2..2, "\n");
    }

    #[test]
    fn local_table_chrome_edits_match_full_rebuild() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
        let pipe = source.find("| a").unwrap();
        assert!(apply_local_or_compare(source, pipe..pipe, "X"));
        let padding = source.find("| a").unwrap() + 1;
        assert!(apply_local_or_compare(source, padding..padding, "X"));
        let delimiter = source.find("| - |").unwrap();
        assert!(apply_local_or_compare(source, delimiter..delimiter, "X"));
    }

    #[test]
    fn local_blank_line_first_character_matches_full_rebuild() {
        let source = "alpha\n\nbeta\n";
        let blank = source.find("\n\n").unwrap() + 1;
        apply_local(source, blank..blank, "x");
        apply_local(source, blank..blank, "中");
        apply_local("", 0..0, "a");

        assert!(apply_local_or_compare(source, blank..blank, " "));
        let mut blank_layout = layout(source);
        // A lone `-` is plain paragraph text, while a real list marker in the
        // blank separator still needs the full parser.
        assert!(blank_layout.apply_local_edit(blank..blank, "-").is_some());
        // `- ` is a Setext heading underline (a leaf block), while a real
        // list item still needs the full parser.
        assert!(apply_local_or_compare(source, blank..blank, "- "));
        assert!(apply_local_or_compare(source, blank..blank, "- item"));

        // Typing into the blank separator after a table can turn the line into
        // another table row; leave that structural change to the full parser.
        let table = "| a | b |\n| - | - |\n| 1 | 2 |\n\n";
        let after_table = table.len() - 1;
        assert!(apply_local_or_compare(table, after_table..after_table, "x"));
    }

    #[test]
    fn local_selection_replacement_matches_full_rebuild() {
        apply_local("alpha beta\n", 0..5, "A");
        apply_local("alpha beta\n", 6..10, "XY");
        apply_local("alpha\n", 0..5, "");

        let styled = "intro **bold** tail\n";
        let bold = styled.find("bold").unwrap();
        apply_local(styled, bold..bold + 4, "XY");
        apply_local(styled, bold + 1..bold + 3, "XY");

        let link = "a [link](https://example.com) b\n";
        let label = link.find("link").unwrap();
        apply_local(link, label..label + 4, "XY");

        let code = "a `code` b\n";
        let code_start = code.find("code").unwrap();
        apply_local(code, code_start..code_start + 4, "XY");

        let heading = "# heading text\n";
        apply_local(heading, 3..10, "XY");

        apply_local("- item text\n", 4..8, "XY");
        apply_local("> quote text\n", 4..9, "XY");

        let crossed_source = "a **bold** b\n";
        let crossed = layout(crossed_source);
        let bold = crossed.row(0).text.find("bold").unwrap();
        assert!(apply_local_or_compare(
            crossed_source,
            bold - 1..bold + 5,
            "X"
        ));
    }

    #[test]
    fn local_enter_splits_plain_paragraphs() {
        for source in ["alpha beta\n", "alpha beta", "alpha\nbeta\n", ""] {
            for at in [0, source.len() / 2, source.len()] {
                if source.is_char_boundary(at) {
                    apply_local(source, at..at, "\n");
                }
            }
        }

        let source = "one two three four five six\n";
        let width = width_for_columns(12.0);
        let at = source.find("four").unwrap() + 2;
        let mut edited = source.to_owned();
        edited.insert(at, '\n');
        let mut local = wrapped(source, width);
        local
            .apply_local_edit(at..at, "\n")
            .expect("wrapped paragraph Enter");
        assert_layout_matches(&local, &wrapped(&edited, width));

        for source in ["a **bold** b\n", "# heading\n", "- item\n", "> quote\n"] {
            assert!(apply_local_or_compare(source, 2..2, "\n"), "{source:?}");
        }
        let source = "plain\n";
        assert!(apply_local_or_compare(source, 3..3, "\n> "));
    }

    #[test]
    fn local_enter_in_source_layout_matches_full_rebuild() {
        let source = "alpha\nbeta\n";
        let edited = "al\npha\nbeta\n";
        let mut local = source_layout(source, None);
        local.apply_local_edit(2..2, "\n").expect("source Enter");
        assert_layout_matches(&local, &source_layout(edited, None));
    }

    #[test]
    fn image_rows_are_editable_wysiwyg_lines() {
        let source = "before\n![alt](pic.png)\nafter\n";
        let layout = layout(source);
        let row = layout.row(1);
        assert_eq!(row.kind, RowKind::Image);
        assert!(row.image.is_some());
        assert!(!row.readonly);
        assert_eq!(row.line_height, IMAGE_ROW_HEIGHT);
        assert!(layout.is_editable_range(&(row.source_start()..row.source_end())));
        assert!(layout.is_editable_range(&(row.source_end()..row.source_end())));

        // Backspace from the next line deletes the newline that touches the
        // image row; it must stay editable now that image source is a normal
        // Wysiwyg line.
        assert!(layout.is_editable_range(&(row.source_end()..row.source_end() + 1)));
        assert!(
            layout
                .readonly_ranges()
                .iter()
                .all(|range| !range.contains(&row.source_start())),
            "image source must not be in the readonly ranges"
        );
    }

    #[test]
    fn inline_images_use_atomic_slots_and_reveal_source_at_the_caret() {
        let source = "say ![alt](pic.png) now\n";
        let layout = layout(source);
        let row = layout.row(0);
        let image = row
            .spans
            .iter()
            .find(|span| span.image.is_some())
            .expect("inline image span");
        assert!(image.marker);
        assert_eq!(&row.text[image.range.clone()], "![alt](pic.png)");
        assert_eq!(image.image.as_ref().expect("info").destination, "pic.png");

        let width = row.inline_image_width();
        assert!(width > 0.0);
        let start_x = row.x_at_local_in_line_visible(image.range.start, 0, &[]);
        let end_x = row.x_at_local_in_line_visible(image.range.end, 0, &[]);
        assert!((end_x - start_x - width).abs() < 0.01);
        assert!((start_x - row.content_x - row.char_width() * 4.0).abs() <= 1.0);

        // Hit-testing inside the bounded slot lands on the syntax start so a
        // click activates the editable Markdown; the end still maps past it.
        assert_eq!(
            row.local_at_x_in_line_visible(start_x + width * 0.25, 0, &[]),
            image.range.start
        );
        let after = row.local_at_x_in_line_visible(end_x + 1.0, 0, &[]);
        assert!(after >= image.range.end);

        // The caret touching the syntax reveals the raw Markdown and restores
        // the source width; positions outside keep the bounded image slot.
        assert!(
            visible_markers_for_caret(&row, image.range.start)
                .iter()
                .any(|range| range == &image.range)
        );
        assert!(
            !visible_markers_for_caret(&row, image.range.start.saturating_sub(1))
                .iter()
                .any(|range| range == &image.range)
        );
        let visible = visible_markers_for_caret(&row, image.range.start);
        let source_start = row.x_at_local_in_line_visible(image.range.start, 0, &visible);
        let source_end = row.x_at_local_in_line_visible(image.range.end, 0, &visible);
        assert!(source_end - source_start > width);
    }

    #[test]
    fn inline_image_at_a_lazy_quote_continuation_start_is_not_a_block_prefix() {
        let source = "> quote\n![alt](pic.png) text\n";
        let layout = layout(source);
        let row = layout.row(1);
        let image = row
            .spans
            .iter()
            .find(|span| span.image.is_some())
            .expect("inline image span");
        let caret = row.text.find("text").expect("text");
        let visible = visible_markers_for_caret(&row, caret);
        assert!(
            !visible.iter().any(|range| range == &image.range),
            "a caret in the continuation text must not reveal the leading image"
        );
        assert!(!row.has_inline_block_prefix());
    }

    #[test]
    fn inline_images_stay_atomic_when_soft_wrapping() {
        let source = "one two three four ![alt](pic.png) five six";
        let layout = wrapped(source, width_for_columns(14.0));
        let row = layout.row(0);
        let image = row
            .spans
            .iter()
            .find(|span| span.image.is_some())
            .expect("inline image span");
        assert!(row.line_count() > 1);
        for line in row.visual_lines.iter() {
            let intersects = line.start < image.range.end && line.end > image.range.start;
            assert!(
                !intersects || (line.start <= image.range.start && line.end >= image.range.end),
                "visual line {:?} split inline image {:?}",
                line,
                image.range
            );
        }
        assert!(
            row.visual_lines
                .iter()
                .any(|line| line.start <= image.range.start && line.end >= image.range.end)
        );
    }

    #[test]
    fn table_and_nested_link_images_stay_source_text() {
        let table = "| a | b |\n| - | - |\n| ![x](pic.png) | y |\n";
        let table_layout = layout(table);
        assert_eq!(table_layout.row(2).kind, RowKind::Table);
        assert!(
            table_layout
                .row(2)
                .spans
                .iter()
                .all(|span| span.image.is_none())
        );

        let nested = "[![alt](pic.png)](https://example.com)\n";
        let nested_layout = layout(nested);
        assert!(
            nested_layout
                .row(0)
                .spans
                .iter()
                .all(|span| span.image.is_none()),
            "images nested in links keep the ordinary link source rendering"
        );
    }

    #[test]
    fn readonly_ranges_exclude_table_cell_content() {
        let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\ntext\n\n![x](y.png)\n";
        let layout = layout(source);
        let ranges = layout.readonly_ranges();
        let covered = |offset: usize| ranges.iter().any(|range| range.contains(&offset));
        let a = source.find('a').unwrap();
        assert!(covered(0));
        assert!(!covered(a));
        assert!(!covered(a - 1), "leading cell padding stays editable");
        assert!(!covered(a + 1), "trailing cell padding stays editable");
        assert!(covered(a + 2), "the cell pipe stays read-only");
        assert!(!covered(source.find('b').unwrap()));
        assert!(covered(source.find("| - |").unwrap()));
        assert!(!covered(source.find("text").unwrap()));
        assert!(
            !covered(source.find("![x]").unwrap()),
            "image rows are editable Wysiwyg lines now"
        );
    }

    #[test]
    fn blank_lines_after_a_code_block_are_blank() {
        let source = "```rust\nfn main() {}\n```\n\n\n文本\n";
        let layout = layout(source);
        assert_eq!(layout.row(0).kind, RowKind::CodeBlock);
        assert_eq!(layout.row(2).kind, RowKind::CodeBlock);
        assert_eq!(layout.row(3).kind, RowKind::Blank);
        assert_eq!(layout.row(4).kind, RowKind::Blank);
        assert_eq!(layout.row(5).kind, RowKind::Paragraph);
    }

    #[test]
    fn blank_lines_inside_a_code_block_stay_code() {
        let source = "```\na\n\nb\n```\n";
        let layout = layout(source);
        assert_eq!(layout.row(2).kind, RowKind::CodeBlock);
        assert!(layout.row(2).text.is_empty());
    }

    #[test]
    fn visual_index_maps_back_to_source_rows() {
        let source = "one two three four five\n\nshort\n";
        let layout = wrapped(source, width_for_columns(9.0));
        for (row, info) in layout.rows.iter().enumerate() {
            for line in 0..info.line_count() {
                let visual = info.visual_start() + line;
                assert_eq!(layout.row_for_visual(visual), Some((row, line)));
                assert_eq!(layout.visual_for_row(row), info.visual_start());
            }
        }
    }

    #[test]
    fn source_layout_keeps_markdown_markers_and_source_offsets() {
        let source = "# 标题\n\n- [ ] task **bold**\n| a | b |\n";
        let layout = source_layout(source, None);
        assert_eq!(layout.rows.len(), 5);
        assert_eq!(layout.row(0).text, "# 标题");
        assert_eq!(layout.row(0).kind, RowKind::Paragraph);
        assert!(!layout.row(0).readonly);
        assert_eq!(layout.row(0).spans.len(), 1);
        assert_eq!(layout.row(0).spans[0].range, 0.."# 标题".len());
        assert!(!layout.row(0).spans[0].marker);
        assert_eq!(layout.row(1).source_start(), "# 标题\n".len());
        assert_eq!(layout.row(2).source_start(), "# 标题\n\n".len());
        assert!(layout.readonly_ranges().is_empty());
        assert_eq!(layout.table_count(), 0);
        assert!(layout.rows.iter().all(|row| row.table.is_none()));
    }

    #[test]
    fn source_layout_uses_the_enclosed_advance_for_circled_numbers() {
        let metrics = FontMetrics {
            cell: 0.5,
            space: 0.5,
            wide: 1.0,
            enclosed: 1.0,
            ..FontMetrics::default()
        };
        let layout = WysiwygLayout::build_source("①a", 1.0, metrics, None);
        let row = layout.row(0);
        assert!((row.column_at_local("①".len()) - 2.0).abs() < 1e-4);
        assert!((row.column_at_local(row.text.len()) - 3.0).abs() < 1e-4);
    }

    #[test]
    fn source_layout_wraps_and_round_trips_caret_offsets() {
        let source = "one two three four five six seven\nsecond line";
        let layout = source_layout(source, Some(width_for_columns(10.0)));
        assert!(layout.row(0).line_count() > 1);
        for (offset, _) in source
            .char_indices()
            .chain(std::iter::once((source.len(), ' ')))
        {
            let position = layout.caret_position(offset).unwrap();
            let round_trip =
                layout.offset_for_line_col(position.row, position.line, position.column);
            assert_eq!(round_trip, offset, "offset {offset} via {position:?}");
        }
        assert_eq!(
            layout.visual_line_count(),
            layout
                .rows
                .iter()
                .map(|row| row.line_count())
                .sum::<usize>()
        );
    }

    #[test]
    fn source_layout_local_edit_keeps_later_rows_in_sync() {
        let mut layout = source_layout("abc\ndef\n", None);
        let edit = layout.apply_local_edit(1..1, "X").unwrap();
        assert_eq!(layout.row(0).text, "aXbc");
        assert_eq!(layout.row(1).source_start(), 5);
        assert_eq!(layout.row(1).source_end(), 8);
        assert_eq!(edit.visual, 0);
        assert_eq!(edit.byte_delta, 1);
    }

    #[test]
    fn source_layout_local_edit_allows_markers_and_empty_lines() {
        let mut layout = source_layout(
            "## heading

",
            None,
        );
        assert!(layout.row(0).plain);
        let marker = layout.apply_local_edit(0..0, "#").unwrap();
        assert_eq!(marker.byte_delta, 1);
        assert_eq!(layout.row(0).text, "### heading");

        let empty = layout.row(1).source_start();
        let first = layout.apply_local_edit(empty..empty, "x").unwrap();
        assert_eq!(first.byte_delta, 1);
        assert_eq!(layout.row(1).text, "x");
        assert_eq!(layout.row(1).spans.len(), 1);
        assert_eq!(layout.row(1).spans[0].range, 0..1);
        assert!(!layout.row(1).spans[0].marker);
    }

    #[test]
    fn source_layout_selection_segments_cover_each_visual_line() {
        let source = "first line\nsecond line with more words\nthird";
        let layout = source_layout(source, Some(width_for_columns(12.0)));
        let selection = 2..source.len() - 2;
        for (row, info) in layout.rows.iter().enumerate() {
            let segments = layout.selection_segments_for_row_visible(row, &selection, &[]);
            let expected =
                if selection.start < info.source_end() && selection.end > info.source_start() {
                    info.line_count()
                } else {
                    0
                };
            assert_eq!(segments.len(), expected, "row {row}");
            for segment in segments {
                assert!(segment.x2 >= segment.x1);
            }
        }
    }

    // Test-only reference implementation: the retired per-character
    // `style_line` loop. Keep it small and use it only to prove the
    // range-based production path produces identical spans.
    fn reference_style_line(
        text: &str,
        kind: RowKind,
        readonly: bool,
        line_start: usize,
        runs: &[LayoutInline],
    ) -> Box<[StyleSpan]> {
        if text.is_empty() {
            return Box::new([]);
        }
        if readonly {
            return vec![StyleSpan {
                range: 0..text.len(),
                bold: false,
                italic: false,
                strikethrough: false,
                code: false,
                link: false,
                footnote: false,
                footnote_number: None,
                url: None,
                marker: false,

                image: None,
            }]
            .into_boxed_slice();
        }
        if kind == RowKind::CodeBlock {
            let marker =
                text.trim_start().starts_with("```") || text.trim_start().starts_with("~~~");
            return vec![StyleSpan {
                range: 0..text.len(),
                bold: false,
                italic: false,
                strikethrough: false,
                code: true,
                link: false,
                footnote: false,
                footnote_number: None,
                url: None,
                marker,

                image: None,
            }]
            .into_boxed_slice();
        }
        if kind == RowKind::Rule {
            return vec![StyleSpan {
                range: 0..text.len(),
                bold: false,
                italic: false,
                strikethrough: false,
                code: false,
                link: false,
                footnote: false,
                footnote_number: None,
                url: None,
                marker: true,

                image: None,
            }]
            .into_boxed_slice();
        }

        let prefix_end = block_prefix_end(text);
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
                    footnote: false,
                    footnote_number: None,
                    url: None,
                    marker: true,

                    image: None,
                },
                |run| StyleSpan {
                    range: 0..0,
                    bold: run.bold,
                    italic: run.italic,
                    strikethrough: run.strikethrough,
                    code: run.code,
                    link: run.link_syntax,
                    footnote: run.footnote.is_some(),
                    footnote_number: run.footnote.as_ref().map(|footnote| footnote.number),
                    url: run.link.clone(),
                    marker: run.footnote.is_some() && kind != RowKind::Table,

                    image: None,
                },
            );
            if style.marker {
                style.bold = false;
                style.italic = false;
                style.strikethrough = false;
                style.code = false;
                style.link = false;
                style.footnote = false;
                style.url = None;
            }
            let start = local;
            let end = local + character.len_utf8();
            style.range = start..end;
            if let Some(last) = spans.last_mut()
                && last.range.end == style.range.start
                && !(style.marker && style.range.start == prefix_end)
                && last.same_style(&style)
            {
                last.range.end = style.range.end;
            } else {
                spans.push(style);
            }
        }
        let mut spans = split_inline_code_markers(spans, text, kind);
        unmark_trailing_whitespace_markers(&mut spans, text);
        unmark_empty_heading_markers(&mut spans, text, kind);
        unmark_leading_indentation_markers(&mut spans, text, kind, 0);
        spans.into_boxed_slice()
    }

    #[test]
    fn style_line_matches_the_per_character_reference() {
        let sources = [
            SAMPLE,
            "# *foo* bar\n- [ ] *foo* bar\n  *foo*\n> **bold** quote\nplain text\n`code` and [link](https://example.com)\n[^1] footnote\n![alt](x.png)\n- - *foo* bar\n",
            "**bold** and *italic* and ~~strike~~ and `code`\n",
            "a [link](relative.md) b [unsafe](file:///x) c\n",
            "   leading indent *foo* trailing  \n\n#\n- [ ]\n",
        ];
        for source in sources {
            let doc = markdown::parse(source);
            let block_spans = layout_parts(source, &doc);
            let layout = WysiwygLayout::build(source, &doc);
            for row in &layout.rows {
                let line_runs = block_spans
                    .block_spans
                    .iter()
                    .filter(|span| {
                        span.range.start <= row.source_end() && span.range.end > row.source_start()
                    })
                    .filter_map(|span| {
                        span.runs
                            .as_ref()
                            .map(|runs| (span.range.end - span.range.start, runs.clone()))
                    })
                    .min_by_key(|(len, _)| *len)
                    .map(|(_, runs)| runs);
                let runs = line_runs.as_deref().unwrap_or(&[]);
                let expected = reference_style_line(
                    &row.text,
                    row.kind,
                    row.readonly,
                    row.source_start(),
                    runs,
                );
                let actual = style_line(
                    &row.text,
                    row.kind,
                    row.readonly,
                    row.source_start(),
                    runs,
                    0,
                    false,
                );
                assert_eq!(
                    actual.as_ref(),
                    expected.as_ref(),
                    "style mismatch for line {:?} ({:?})",
                    row.text,
                    row.kind
                );
            }
        }

        let inline = |range: std::ops::Range<usize>,
                      bold: bool,
                      italic: bool,
                      code: bool,
                      link_syntax: bool,
                      url: Option<&str>| LayoutInline {
            range,
            bold,
            italic,
            strikethrough: false,
            code,
            link: url.map(|url| Arc::new(LinkTarget::external(url))),
            link_syntax,
            footnote: None,
            image: None,
        };
        let cases: Vec<(&str, usize, Vec<LayoutInline>)> = vec![
            (
                "abcdef",
                10,
                vec![inline(8..14, false, false, false, false, None)],
            ),
            (
                "abcdef",
                10,
                vec![inline(8..11, true, false, false, false, None)],
            ),
            (
                "**bold**",
                0,
                vec![inline(2..6, true, false, false, false, None)],
            ),
            (
                "a`code`b",
                0,
                vec![inline(1..7, false, false, true, false, None)],
            ),
            (
                "x [^1] y",
                0,
                vec![inline(0..7, false, false, false, false, None)],
            ),
            (
                "overlap text",
                0,
                vec![
                    inline(0..7, true, false, false, false, None),
                    inline(3..11, false, true, false, false, None),
                ],
            ),
            (
                "a [link](https://example.com) b",
                0,
                vec![
                    inline(2..7, false, false, false, true, Some("https://example.com")),
                    inline(
                        8..27,
                        false,
                        false,
                        false,
                        true,
                        Some("https://example.com"),
                    ),
                ],
            ),
        ];
        for (text, line_start, mut runs) in cases {
            runs.sort_by_key(|run| run.range.start);
            let expected = reference_style_line(text, RowKind::Paragraph, false, line_start, &runs);
            let actual = style_line(text, RowKind::Paragraph, false, line_start, &runs, 0, false);
            assert_eq!(
                actual.as_ref(),
                expected.as_ref(),
                "style mismatch for {text:?}"
            );
        }
    }

    // Test-only reference implementation: the retired grapheme-based wrap
    // loop. It is the cross-check for the tokenized production path.
    fn reference_can_break_between(previous: &str, current: &str, current_width: f32) -> bool {
        let previous_is_space = previous.chars().all(char::is_whitespace);
        let current_is_space = current.chars().all(char::is_whitespace);
        let current_is_wide = current_width > 1.0 + 0.001;
        let current_is_closing = current
            .chars()
            .next()
            .is_some_and(is_cjk_line_start_forbidden);
        let previous_is_closing = previous
            .chars()
            .next()
            .is_some_and(is_cjk_line_start_forbidden);
        let previous_is_opening = previous
            .chars()
            .next()
            .is_some_and(is_cjk_line_end_forbidden);
        !current_is_space
            && !current_is_closing
            && !previous_is_opening
            && (previous_is_space || current_is_wide || previous_is_closing)
    }

    // Intentional `Vec<Range>` payloads; the lint targets accidental whole-range inits.
    #[allow(clippy::single_range_in_vec_init)]
    fn reference_wrap_ranges(
        text: &str,
        columns: f32,
        max_columns: f32,
        break_words: bool,
        mask: &WrapMask,
        metrics: &FontMetrics,
    ) -> Vec<std::ops::Range<usize>> {
        let max_columns = max_columns.max(1.0);
        if text.is_empty() {
            return vec![0..0];
        }
        let hidden_columns: f32 = mask
            .hidden
            .iter()
            .map(|range| {
                let start = range.start.min(text.len());
                let end = range.end.min(text.len()).max(start);
                columns_of(&text[start..end], metrics)
            })
            .sum();
        if (columns - hidden_columns).max(0.0) <= max_columns + 0.01 {
            return vec![0..text.len()];
        }

        let mut ranges = Vec::new();
        let mut line_start = 0usize;
        let mut line_columns = 0.0f32;
        let mut last_break: Option<(usize, f32)> = None;
        let mut previous: Option<&str> = None;
        let mut hidden_index = 0usize;
        let mut atomic_index = 0usize;
        let mut anywhere_index = 0usize;
        for (start, grapheme) in text.grapheme_indices(true) {
            let end = start + grapheme.len();
            hidden_index = advance_range_index(&mask.hidden, hidden_index, start);
            let hidden_here = mask
                .hidden
                .get(hidden_index)
                .is_some_and(|range| range.start <= start && end <= range.end);
            if hidden_here {
                continue;
            }
            let width = grapheme_columns(grapheme, metrics);
            atomic_index = advance_range_index(&mask.atomic, atomic_index, start);
            let inside_atomic = mask
                .atomic
                .get(atomic_index)
                .is_some_and(|range| range.start < start && start < range.end);
            anywhere_index = advance_range_index(&mask.break_anywhere, anywhere_index, start);
            let inside_anywhere = mask
                .break_anywhere
                .get(anywhere_index)
                .is_some_and(|range| range.start < start && start < range.end);
            let boundary_here = (break_words && start > line_start && !inside_atomic)
                .then(|| {
                    if inside_anywhere {
                        Some((start, line_columns))
                    } else {
                        previous
                            .filter(|previous| {
                                reference_can_break_between(previous, grapheme, width)
                            })
                            .map(|_| (start, line_columns))
                    }
                })
                .flatten();
            if boundary_here.is_some() {
                last_break = boundary_here;
            }
            if start > line_start && line_columns + width > max_columns + 0.01 {
                let candidate = last_break.filter(|(position, _)| *position > line_start);
                if let Some((break_at, break_columns)) = candidate {
                    ranges.push(line_start..break_at);
                    line_start = break_at;
                    line_columns = (line_columns - break_columns).max(0.0);
                    last_break = boundary_here
                        .filter(|(position, _)| *position > line_start)
                        .map(|(position, _)| (position, line_columns));
                } else if grapheme
                    .chars()
                    .next()
                    .is_some_and(is_cjk_line_start_forbidden)
                    || (grapheme.chars().all(char::is_whitespace)
                        && line_columns > max_columns + 0.01)
                {
                    last_break = None;
                } else {
                    ranges.push(line_start..start);
                    line_start = start;
                    line_columns = 0.0;
                    last_break = None;
                }
            }
            line_columns += width;
            previous = Some(grapheme);
        }
        ranges.push(line_start..text.len());
        ranges
    }

    #[test]
    fn word_selection_skips_markdown_markers() {
        let source = "**粗体** plain [链接](https://example.com) `代码`\n";
        let rich = layout(source);
        let row = rich.row(0);
        let cjk = row.text.find("粗体").unwrap();
        assert_eq!(word_range_excluding_markers(&row, cjk + 1), 2..8);
        // Selecting from either end of the word never absorbs the markers.
        assert_eq!(word_range_excluding_markers(&row, 0), 2..8);
        assert_eq!(word_range_excluding_markers(&row, 8), 2..8);
        let plain = row.text.find("plain").unwrap();
        assert_eq!(
            word_range_excluding_markers(&row, plain + 1),
            plain..plain + "plain".len()
        );
        let link = row.text.find("链接").unwrap();
        assert_eq!(
            word_range_excluding_markers(&row, link + 1),
            link..link + "链接".len()
        );
        let code = row.text.find("代码").unwrap();
        assert_eq!(
            word_range_excluding_markers(&row, code + 1),
            code..code + "代码".len()
        );

        // Table chrome and inline syntax are markers too, so a double-click in
        // a cell stays inside that cell and inside the clicked run.
        let table = "| **a** | b |\n| - | - |\n| one | two |\n";
        let table = layout(table);
        let header = table.row(0);
        let a = header.text.find('a').unwrap();
        assert_eq!(word_range_excluding_markers(&header, a), a..a + 1);
        let b = header.text.find('b').unwrap();
        assert_eq!(word_range_excluding_markers(&header, b), b..b + 1);
        let body = table.row(2);
        let two = body.text.find("two").unwrap();
        assert_eq!(
            word_range_excluding_markers(&body, two + 1),
            two..two + "two".len()
        );

        // Plain prose keeps the old whitespace-delimited range (including
        // adjacent punctuation) and Source rows keep their raw source bytes.
        let prose = layout("hello, world\n");
        let row = prose.row(0);
        assert_eq!(word_range_excluding_markers(&row, 1), 0..6);
        let source = WysiwygLayout::build_source("**bold**\n", 1.0, FontMetrics::default(), None);
        assert_eq!(word_range_excluding_markers(&source.row(0), 3), 0..8);
    }

    #[test]
    fn word_motion_skips_markdown_markers() {
        let source = "**bold** tail";
        let bold = layout(source);
        assert_eq!(bold.move_caret(source, 2, CaretMotion::WordRight), 6);
        assert_eq!(bold.move_caret(source, 6, CaretMotion::WordRight), 13);
        assert_eq!(bold.move_caret(source, 13, CaretMotion::WordLeft), 9);
        assert_eq!(bold.move_caret(source, 9, CaretMotion::WordLeft), 2);
        assert_eq!(bold.move_caret(source, 2, CaretMotion::WordLeft), 2);

        let source = "[text](url) after";
        let link = layout(source);
        assert_eq!(link.move_caret(source, 1, CaretMotion::WordRight), 5);
        assert_eq!(link.move_caret(source, 5, CaretMotion::WordRight), 17);
        assert_eq!(link.move_caret(source, 17, CaretMotion::WordLeft), 12);
        assert_eq!(link.move_caret(source, 12, CaretMotion::WordLeft), 1);
    }

    #[test]
    fn selection_preedit_over_styled_text_keeps_the_closing_marker() {
        let mut layout = layout("~~文本~~");
        assert!(
            layout.apply_local_preedit(2..8, "nihao").is_some(),
            "selection preview must replace the visible run"
        );
        assert_eq!(layout.row(0).text, "~~nihao~~");
        assert_eq!(
            layout.row(0).spans.last().map(|span| span.range.clone()),
            Some(7..9),
            "the closing marker must stay after the replacement run"
        );

        // Replacing the preview run with the original selection text reverses
        // the preview without collapsing the row to marker-only.
        assert!(
            layout.apply_local_preedit(2..7, "文本").is_some(),
            "selection preview must reverse locally"
        );
        assert_eq!(layout.row(0).text, "~~文本~~");
        assert_eq!(
            layout.row(0).spans.last().map(|span| span.range.clone()),
            Some(8..10)
        );
    }

    #[test]
    fn selection_preedit_over_other_inline_styles_keeps_markers() {
        for (source, selection, expected) in [
            ("**abc**", 2..5, "**nihao**"),
            ("*abc*", 1..4, "*nihao*"),
            ("***abc***", 3..6, "***nihao***"),
            ("`abc`", 1..4, "`nihao`"),
            ("[abc](url)", 1..4, "[nihao](url)"),
            ("# abc #", 2..5, "# nihao #"),
            ("- **abc**", 4..7, "- **nihao**"),
            ("> ~~abc~~", 4..7, "> ~~nihao~~"),
        ] {
            let mut layout = layout(source);
            assert!(
                layout.apply_local_preedit(selection, "nihao").is_some(),
                "selection preview must stay local: {source:?}"
            );
            assert_eq!(layout.row(0).text, expected);
            assert!(
                spans_cover_text(&layout.row(0).spans, layout.row(0).text.len()),
                "preview spans must cover the row: {source:?}"
            );
            let marker_end = layout
                .row(0)
                .spans
                .iter()
                .rposition(|span| span.marker)
                .map(|index| layout.row(0).spans[index].range.end);
            assert_eq!(
                marker_end,
                Some(layout.row(0).text.len()),
                "closing marker must stay after the run: {source:?}"
            );
        }
    }

    #[test]
    fn preedit_near_inline_markers_stays_inline_and_reverses() {
        // A collapsed composition near `[`, `]`, `*`, backticks or link
        // destinations must stay in the temporary layout so the following
        // text moves instead of being covered by the overlay fallback.
        let cases: &[(&str, usize)] = &[
            ("[abc](url) after", 0),
            ("[abc](url) after", 5),
            ("[abc](url) after", 6),
            ("[abc](url) after", 10),
            ("before [abc](url) after", 7),
            ("before [abc](url) after", 12),
            ("before [abc](url) after", 17),
            ("**bold** after", 0),
            ("**bold** after", 1),
            ("**bold** after", 7),
            ("**bold** after", 8),
            ("**bold**", 0),
            ("**bold**", 8),
            ("before **bold** after", 7),
            ("before **bold** after", 14),
            ("before **bold** after", 15),
            ("`code` after", 0),
            ("`code` after", 6),
            ("[ref]: destination", 0),
            ("[ref]: destination", 5),
            ("见 [链接](https://example.com) 后续文字", 4),
            ("见 [链接](https://example.com) 后续文字", 12),
            ("见 [链接](https://example.com) 后续文字", 33),
            ("a[^note] b **bold**", 2),
            ("a[^note] b **bold**", 7),
            ("前![alt](pic.png)后 after", 4),
            ("前![alt](pic.png)后 after", 17),
        ];
        for &(source, local) in cases {
            let original = layout(source);
            let row_index = 0;
            let row = original.row(row_index);
            let at = row.source_start() + local;
            let mut expected: String = row.text[..local].to_owned();
            expected.push('n');
            expected.push_str(&row.text[local..]);

            // Real edits re-parse the bounded leaf window; only the temporary
            // preview takes the marker-placeholder shortcut.
            let expected_incremental = source != "[ref]: destination";
            assert_eq!(
                apply_local_or_compare(source, at..at, "n"),
                expected_incremental,
                "real edit near a marker: {source:?} @ {local}"
            );

            let mut preview = layout(source);
            assert!(
                preview.apply_local_preedit(at..at, "n").is_some(),
                "preedit must stay inline: {source:?} @ {local}"
            );
            assert_eq!(
                preview.row(row_index).text,
                expected,
                "{source:?} @ {local}"
            );
            assert!(
                spans_cover_text(&preview.row(row_index).spans, expected.len()),
                "preview spans must cover the row: {source:?} @ {local}"
            );

            assert!(
                preview.apply_local_preedit(at..at + 1, "").is_some(),
                "preedit reversal must stay local: {source:?} @ {local}"
            );
            assert_eq!(
                preview.row(row_index).text,
                row.text,
                "{source:?} @ {local}"
            );
            assert!(
                spans_cover_text(&preview.row(row_index).spans, row.text.len()),
                "reversed spans must cover the row: {source:?} @ {local}"
            );
            assert_eq!(
                preview.row(row_index).spans,
                row.spans,
                "reversal must restore the original spans: {source:?} @ {local}"
            );
        }
    }

    #[test]
    fn preedit_updates_inside_a_link_marker_stay_inline() {
        let source = "[abc](url) after";
        let original = layout(source);
        let mut preview = layout(source);
        let at = source.find("(").expect("link destination");

        assert!(preview.apply_local_preedit(at..at, "ni").is_some());
        assert_eq!(preview.row(0).text, "[abc]ni(url) after");
        let marker = preview.rows[0]
            .spans
            .iter()
            .find(|span| span.marker && span.range.start <= at && at + 2 <= span.range.end)
            .expect("composition stays inside the extended marker span");
        assert_eq!(&preview.row(0).text[marker.range.clone()], "]ni(url)");

        // Appending and replacing the candidate keep the composition folded into
        // the same marker span instead of falling back mid-composition.
        assert!(preview.apply_local_preedit(at + 2..at + 2, "h").is_some());
        assert_eq!(preview.row(0).text, "[abc]nih(url) after");
        assert!(preview.apply_local_preedit(at..at + 3, "你好").is_some());
        assert_eq!(preview.row(0).text, "[abc]你好(url) after");
        assert!(spans_cover_text(
            &preview.row(0).spans,
            preview.row(0).text.len()
        ));

        let replaced_len = "你好".len();
        assert!(
            preview
                .apply_local_preedit(at..at + replaced_len, "")
                .is_some()
        );
        assert_eq!(preview.row(0).text, source);
        assert_eq!(preview.row(0).spans, original.row(0).spans);
    }

    #[test]
    fn preedit_keeps_inline_layout_after_revealed_inline_markers() {
        for (source, local) in [
            ("# **bold** after", 2),
            ("- **bold** after", 2),
            ("> **bold** after", 2),
            ("> **bold** after", 1),
        ] {
            let original = layout(source);
            let at = original.row(0).source_start() + local;
            let mut expected = original.row(0).text.clone();
            expected.insert(local, 'n');
            let mut preview = layout(source);
            assert!(
                preview.apply_local_preedit(at..at, "n").is_some(),
                "preedit must stay inline after a block prefix: {source:?} @ {local}"
            );
            assert_eq!(preview.row(0).text, expected, "{source:?} @ {local}");
            assert!(preview.apply_local_preedit(at..at + 1, "").is_some());
            assert_eq!(preview.row(0).text, source, "{source:?} @ {local}");
            assert!(
                spans_cover_text(&preview.row(0).spans, source.len()),
                "reversed spans must cover the row: {source:?} @ {local}"
            );
        }
    }

    #[test]
    fn empty_marker_preview_works_inside_lines_and_block_prefixes() {
        for (source, at, expected) in [
            ("a~~~~b", 3, "a~~中~~b"),
            ("a****b", 3, "a**中**b"),
            ("a**b", 2, "a*中*b"),
            ("a``b", 2, "a`中`b"),
            ("# ~~~~", 4, "# ~~中~~"),
            ("- ~~~~", 4, "- ~~中~~"),
            ("> ~~~~", 4, "> ~~中~~"),
        ] {
            let mut preview = layout(source);
            assert!(
                preview.apply_local_preedit(at..at, "中").is_some(),
                "inline placeholder preview must stay local: {source:?}"
            );
            assert_eq!(preview.row(0).text, expected);
            assert!(
                spans_cover_text(&preview.row(0).spans, preview.row(0).text.len()),
                "preview spans must cover the row: {source:?}"
            );
            let run = preview.rows[0]
                .spans
                .iter()
                .find(|span| &preview.row(0).text[span.range.clone()] == "中")
                .expect("typed run");
            assert!(
                run.bold || run.italic || run.strikethrough || run.code,
                "typed run keeps the placeholder style: {source:?}"
            );

            assert!(
                apply_local_or_compare(source, at..at, "中"),
                "real edit must keep the placeholder style: {source:?}"
            );
        }
    }

    #[test]
    fn spaced_empty_marker_pair_previews_inline() {
        for (source, at, expected) in [
            ("~~ ~~", 2, "~~中 ~~"),
            ("~~ ~~", 3, "~~ 中~~"),
            ("** **", 2, "**中 **"),
        ] {
            let mut preview = layout(source);
            assert!(
                preview.apply_local_preedit(at..at, "中").is_some(),
                "spaced placeholder preview must stay inline: {source:?}"
            );
            assert_eq!(preview.row(0).text, expected);
            let run = preview.rows[0]
                .spans
                .iter()
                .find(|span| &preview.row(0).text[span.range.clone()] == "中")
                .expect("typed run");
            assert!(!run.marker);
            assert!(
                run.bold || run.strikethrough,
                "typed run keeps the placeholder style: {source:?}"
            );

            // The controller path re-parses the bounded leaf window, so a
            // spaced pair that GFM does not recognize stays literal plain
            // text after commit and matches a full rebuild.
            assert!(
                apply_local_or_compare(source, at..at, "中"),
                "spaced placeholder edit should stay incremental: {source:?}"
            );
        }
    }

    #[test]
    fn edit_at_the_end_of_an_inline_run_keeps_the_closing_marker() {
        // The caret can sit at the end of the styled run, directly before
        // `~~`, `**`, a closing backtick or `](...)`. The local edit must
        // extend that run instead of falling back to the overlay and covering
        // the marker.
        for (source, at, expected) in [
            ("~~abc~~", 5, "~~abcnihao~~"),
            ("**abc**", 5, "**abcnihao**"),
            ("*abc*", 4, "*abcnihao*"),
            ("***abc***", 6, "***abcnihao***"),
            ("`abc`", 4, "`abcnihao`"),
            ("[abc](url)", 4, "[abcnihao](url)"),
            ("# abc #", 5, "# abcnihao #"),
            ("- **abc**", 7, "- **abcnihao**"),
            ("> ~~abc~~", 7, "> ~~abcnihao~~"),
        ] {
            let mut layout = layout(source);
            let edit = layout
                .apply_local_edit(at..at, "nihao")
                .unwrap_or_else(|| panic!("run-end edit must stay local: {source:?}"));
            assert_eq!(layout.row(0).text, expected);
            assert!(edit.byte_delta == "nihao".len() as isize);
            assert!(
                layout
                    .row(0)
                    .spans
                    .iter()
                    .any(|span| span.marker && span.range.end == expected.len()),
                "closing marker must remain the final span: {source:?}"
            );
        }
    }

    #[test]
    // The mask vectors intentionally hold concrete source ranges.
    #[allow(clippy::single_range_in_vec_init)]
    fn wrap_ranges_match_the_grapheme_reference() {
        let metrics = FontMetrics::default();
        let texts = [
            "",
            "hello world this is a long line with spaces",
            "https://example.com/a/very/long/path?with=query",
            "这是第 1 段，包含 **粗体**、*斜体*、`代码` 与 [链接](https://example.com/1)。",
            "。。。。。，。，。",
            "（开头）结尾。",
            "e\u{301}e\u{301}e\u{301}e\u{301}",
            "🙂🙂🙂🙂🙂🙂🙂🙂",
            "👨‍👩‍👧‍👦👨‍👩‍👧‍👦",
            "🇨🇳🇺🇸🇯🇵",
            "❤️❤️❤️",
            "한글 자모 각각",
            "a\tb\tc\td\te",
            "  leading and trailing  ",
            "supercalifragilisticexpialidocious",
            "中文English混合 long words 和 URLs https://example.com/abc/def",
        ];
        for text in texts {
            let columns = columns_of(text, &metrics);
            let boundaries: Vec<usize> = text
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(text.len()))
                .collect();
            let boundary = |index: usize| boundaries[index.min(boundaries.len() - 1)];
            let masks = if text.is_empty() {
                vec![WrapMask::default()]
            } else {
                let second = boundary(1);
                let third = boundary(2.min(boundaries.len() - 1));
                let fourth = boundary(3.min(boundaries.len() - 1));
                vec![
                    WrapMask::default(),
                    WrapMask {
                        hidden: vec![boundary(0)..second],
                        ..WrapMask::default()
                    },
                    WrapMask {
                        atomic: vec![boundary(0)..third],
                        ..WrapMask::default()
                    },
                    WrapMask {
                        break_anywhere: vec![boundary(0)..fourth],
                        ..WrapMask::default()
                    },
                    WrapMask {
                        hidden: vec![boundary(0)..second],
                        atomic: vec![second..third],
                        break_anywhere: vec![third..fourth],
                        ..WrapMask::default()
                    },
                ]
            };
            for max_columns in [1.0, 2.5, 5.0, 11.0, 30.0, 80.0] {
                for break_words in [true, false] {
                    for mask in &masks {
                        let expected = reference_wrap_ranges(
                            text,
                            columns,
                            max_columns,
                            break_words,
                            mask,
                            &metrics,
                        );
                        let actual =
                            wrap_ranges(text, columns, max_columns, break_words, mask, &metrics);
                        let actual: Vec<std::ops::Range<usize>> =
                            actual.iter().map(|line| line.start..line.end).collect();
                        assert_eq!(
                            actual, expected,
                            "wrap mismatch for {text:?} width={max_columns} break_words={break_words} mask={mask:?}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod diagram_layout_tests {
    use super::*;
    use crate::core::markdown;

    const DIAGRAM: &str =
        "```mermaid\nflowchart LR\n    A[开始] --> B{判断}\n    B --> C[结束]\n```\n";

    fn layout(source: &str) -> WysiwygLayout {
        WysiwygLayout::build(source, &markdown::parse(source))
    }

    fn wrapped(source: &str, width: f32) -> WysiwygLayout {
        WysiwygLayout::build_with_font_wrap(
            source,
            &markdown::parse(source),
            1.0,
            FontMetrics::default(),
            Some(width),
        )
    }

    #[test]
    fn mermaid_block_collapses_into_a_diagram_card_when_inactive() {
        let layout = layout(DIAGRAM);
        assert!(layout.has_diagrams());
        let opening = layout.row(0);
        assert!(opening.line_height > 40.0);
        assert_eq!(opening.height, opening.line_height);
        assert!(layout.diagram_display(0).is_some());
        for index in 1..=3 {
            assert!(layout.diagram_hidden_member(index), "row {index} hidden");
            assert!(layout.row(index).hidden);
            assert_eq!(layout.row(index).height, 0.0);
            assert!(layout.diagram_display(index).is_none());
        }
        assert_eq!(
            layout.row(0).height,
            layout.diagram_display(0).unwrap().geometry.card_height
        );
        assert!(
            layout
                .diagram_display(0)
                .unwrap()
                .scene
                .labels
                .iter()
                .any(|label| label.text == "开始")
        );
    }

    #[test]
    fn caret_inside_diagram_expands_source_and_leaving_collapses() {
        let source = DIAGRAM;
        let mut layout = layout(source);
        let inside = source.find("A[").unwrap();
        let position = layout.caret_position(inside).unwrap();
        assert!(
            layout.diagram_focus_would_change(
                Some((position.row, position.local)),
                &(inside..inside)
            )
        );
        assert!(layout.set_active_caret(position.row, position.local));
        assert!(layout.diagram_display(0).is_none());
        for index in 0..=3 {
            let row = layout.row(index);
            assert!(!row.hidden, "row {index} visible while editing");
            assert!(row.line_height < 40.0);
            assert_eq!(row.height, row.line_height * row.line_count() as f32);
        }

        let eof = source.len();
        let position = layout.caret_position(eof).unwrap();
        assert!(
            layout.diagram_focus_would_change(Some((position.row, position.local)), &(eof..eof))
        );
        layout.set_active_caret(position.row, position.local);
        assert!(layout.diagram_display(0).is_some());
        for index in 1..=3 {
            assert!(layout.row(index).hidden);
        }
    }

    #[test]
    fn selection_spanning_diagram_expands_it_without_a_caret_inside() {
        let mut layout = layout(DIAGRAM);
        let eof = DIAGRAM.len();
        let position = layout.caret_position(eof).unwrap();
        let affected = layout.set_marker_focus(Some((position.row, position.local)), 0..eof);
        assert!(!affected.is_empty());
        assert!(layout.diagram_display(0).is_none());
        assert!(!layout.row(1).hidden);

        layout.set_marker_focus(None, 0..0);
        assert!(layout.diagram_display(0).is_some());
        assert!(layout.row(1).hidden);
    }

    #[test]
    fn read_only_preview_keeps_the_diagram_rendered() {
        let source = DIAGRAM;
        let mut layout = layout(source);
        let inside = source.find("A[").unwrap();
        let position = layout.caret_position(inside).unwrap();
        layout.set_active_caret(position.row, position.local);
        assert!(layout.diagram_display(0).is_none());
        layout.set_read_only(true);
        assert!(layout.diagram_display(0).is_some());
        assert!(layout.row(1).hidden);
    }

    #[test]
    fn invalid_or_unsupported_mermaid_falls_back_to_plain_code_rows() {
        for source in [
            "```mermaid\nxychart-beta\ntitle demo\n```\n",
            "```mermaid\nflowchart TD\nsubgraph x\nA-->B\nend\n```\n",
            "```mermaid\nA -x-> B\n```\n",
            "```mermaid\n\n```\n",
        ] {
            let layout = layout(source);
            assert!(!layout.has_diagrams(), "must fall back: {source:?}");
            assert!(layout.diagram_display(0).is_none());
            assert!(!layout.row(1).hidden);
            assert_eq!(layout.row(0).kind, RowKind::CodeBlock);
        }
    }

    #[test]
    fn other_mermaid_diagram_types_collapse_into_cards() {
        let source =
            "```mermaid\nsequenceDiagram\n    participant U as 用户\n    U->>U: 记录\n```\n";
        let layout = layout(source);
        assert!(layout.has_diagrams());
        assert!(layout.diagram_display(0).is_some());
        assert!(
            layout
                .diagram_display(0)
                .unwrap()
                .scene
                .labels
                .iter()
                .any(|label| label.text.contains("用户"))
        );
        assert!(layout.row(1).hidden);
    }

    #[test]
    fn containers_indented_and_empty_fences_stay_code_blocks() {
        for source in [
            "> ```mermaid\n> flowchart TD\n> A-->B\n> ```\n",
            "-   ```mermaid\n    flowchart TD\n    A-->B\n    ```\n",
            "    ```mermaid\n    flowchart TD\n    A-->B\n    ```\n",
            "```rust\nflowchart TD\nA-->B\n```\n",
        ] {
            let layout = layout(source);
            assert!(!layout.has_diagrams(), "must stay code: {source:?}");
        }
        let mixed_case = layout("```Mermaid\nflowchart TD\nA-->B\n```\n");
        assert!(mixed_case.has_diagrams());
    }

    #[test]
    fn rewrap_recomputes_the_card_height_without_changing_source_mapping() {
        let mut layout = wrapped(DIAGRAM, 900.0);
        let narrow = layout.diagram_display(0).unwrap().geometry;
        assert!(layout.rewrap(Some(260.0)));
        let wide = layout.diagram_display(0).unwrap().geometry;
        assert!(wide.card_width < narrow.card_width);
        assert!(wide.scale <= narrow.scale);
        assert!(wide.card_height.is_finite() && wide.card_height > 0.0);
        assert_eq!(layout.row(0).line_height, wide.card_height);
        assert_eq!(layout.row(0).text, "```mermaid");
        assert!(layout.row(1).hidden);
        assert!(layout.rewrap(None));
        let natural = layout.diagram_display(0).unwrap().geometry;
        assert!(natural.card_width <= DIAGRAM_MAX_WIDTH + 0.01);
        assert!(layout.row(0).height.is_finite());
    }

    #[test]
    fn edits_in_a_diagram_document_fall_back_to_a_full_rebuild() {
        let mut layout = layout(DIAGRAM);
        assert!(layout.apply_local_edit(0..0, "x").is_none());
        assert!(layout.apply_local_preedit(0..0, "x").is_none());
    }

    #[test]
    fn source_mode_layout_never_renders_diagrams() {
        let source = DIAGRAM;
        let source_layout = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
        assert!(!source_layout.has_diagrams());
        for index in 0..4 {
            assert!(!source_layout.row(index).hidden);
            assert!(source_layout.diagram_display(index).is_none());
        }
    }
}
