//! Caret/selection marker visibility helpers and types.

use super::*;
/// Add the rows in `left` that are not covered by `right` to `candidates`.
pub(crate) fn add_selection_row_difference(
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
pub(crate) fn marker_ranges_for_row_state(
    row: &Row,
    source_start: usize,
    row_index: usize,
    active: Option<ActiveCaret>,
    selection: &Range<usize>,
    read_only: bool,
    code_fences: Option<CodeFenceRows>,
) -> Vec<Range<usize>> {
    if read_only || row.readonly || (active.is_none() && selection.start >= selection.end) {
        return Vec::new();
    }
    if !row.spans.iter().any(|span| span.marker) {
        return Vec::new();
    }
    // While the caret is inside a fenced code block, both its opening and
    // closing fence rows display their source markers so the block boundaries
    // stay visible without moving onto the fence lines.
    if active.is_some() && code_fences.is_some_and(|fences| fences.contains(row_index)) {
        return row
            .spans
            .iter()
            .filter(|span| span.marker)
            .map(|span| span.range.clone())
            .collect();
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
                if row.kind != RowKind::CodeBlock {
                    add_enclosing_style_markers(row, index, block_prefix, &mut visible);
                }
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
            add_style_marker_pair(row, index, block_prefix, &mut visible);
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
            if row.kind != RowKind::CodeBlock {
                add_enclosing_style_markers(row, index, block_prefix, &mut visible);
            }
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
            add_style_marker_pair(row, index, block_prefix, &mut visible);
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
pub(crate) fn next_non_marker_span(
    row: &Row,
    index: usize,
    block_prefix: Option<usize>,
) -> Option<usize> {
    let mut next = index + 1;
    while next < row.spans.len() && !style_content_span(&row.spans[next]) {
        if Some(next) == block_prefix {
            return None;
        }
        next += 1;
    }
    (next < row.spans.len() && style_content_span(&row.spans[next])).then_some(next)
}
/// Last non-marker span before a contiguous marker group.
pub(crate) fn previous_non_marker_span(
    row: &Row,
    index: usize,
    block_prefix: Option<usize>,
) -> Option<usize> {
    let mut previous = index;
    while previous > 0 && !style_content_span(&row.spans[previous - 1]) {
        if Some(previous - 1) == block_prefix {
            return None;
        }
        previous -= 1;
    }
    (previous > 0 && style_content_span(&row.spans[previous - 1])).then(|| previous - 1)
}
/// Styled content anchor: an ordinary text run or a marker-rendered inline
/// image/footnote that still carries its enclosing inline style flags.
fn style_content_span(span: &StyleSpan) -> bool {
    !span.marker || span.image.is_some() || span.footnote
}
/// Span index of the structural block prefix (`# `, `- `, `> `), if any.
///
/// Shared by caret marker reveal and wrapping: neither may pull the prefix
/// into a link source range.
pub(crate) fn block_prefix_span_index(row: &Row) -> Option<usize> {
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
pub(crate) fn add_link_source_markers(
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
pub(crate) fn link_source_spans(
    row: &Row,
    index: usize,
    block_prefix: Option<usize>,
) -> Option<Range<usize>> {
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
#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineMarkerStyle {
    Bold,
    Italic,
    Strikethrough,
    Code,
}
/// Whether a marker span carries the delimiter run for `style`.
///
/// Marker spans only contain delimiter characters when they came from an
/// inline style. Structural markers (list bullets, quote bars, link brackets,
/// task checkboxes) contain other characters or prose and never qualify, so a
/// scan for an enclosing style cannot borrow them.
fn marker_has_style_delimiter(text: &str, style: InlineMarkerStyle) -> bool {
    if text.is_empty()
        || !text
            .chars()
            .all(|character| matches!(character, '~' | '*' | '_' | '`'))
    {
        return false;
    }
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        let mut run = 1usize;
        while characters.peek() == Some(&character) {
            characters.next();
            run += 1;
        }
        let matched = match (style, character) {
            (InlineMarkerStyle::Bold, '*' | '_') => run >= 2,
            (InlineMarkerStyle::Italic, '*' | '_') => run % 2 == 1,
            (InlineMarkerStyle::Strikethrough, '~') => true,
            (InlineMarkerStyle::Code, '`') => true,
            _ => false,
        };
        if matched {
            return true;
        }
    }
    false
}
fn span_has_style(span: &StyleSpan, style: InlineMarkerStyle) -> bool {
    match style {
        InlineMarkerStyle::Bold => span.bold,
        InlineMarkerStyle::Italic => span.italic,
        InlineMarkerStyle::Strikethrough => span.strikethrough,
        InlineMarkerStyle::Code => span.code,
    }
}
/// Push every marker delimiter of `style` in the contiguous styled region
/// around `span_index`.
///
/// Nested inline runs separate an outer marker from the touched run: in
/// ``~~`#` 删除线~~`` the strikethrough pair is separated from `删除线` by the
/// inline-code run and its backticks, and same-style nested constructs such as
/// `**a __b__ c**` put inner delimiters between the touched run and its outer
/// pair. Walk the surrounding content runs that keep the style and collect all
/// delimiters of that style inside the region, leaving other styles' markers
/// hidden. The block prefix is a hard barrier.
fn push_enclosing_style_markers(
    row: &Row,
    span_index: usize,
    block_prefix: Option<usize>,
    style: InlineMarkerStyle,
    visible: &mut Vec<Range<usize>>,
) {
    let Some(anchor) = row.spans.get(span_index) else {
        return;
    };
    if !span_has_style(anchor, style) {
        return;
    }
    let mut left = span_index;
    while left > 0 {
        let previous_index = left - 1;
        if Some(previous_index) == block_prefix {
            break;
        }
        let previous = &row.spans[previous_index];
        if style_content_span(previous) && !span_has_style(previous, style) {
            break;
        }
        left = previous_index;
    }
    let mut right = span_index;
    while right + 1 < row.spans.len() {
        let next_index = right + 1;
        if Some(next_index) == block_prefix {
            break;
        }
        let next = &row.spans[next_index];
        if style_content_span(next) && !span_has_style(next, style) {
            break;
        }
        right = next_index;
    }
    for span in &row.spans[left..=right] {
        if !span.marker || span.image.is_some() || span.footnote {
            continue;
        }
        let Some(text) = row.text.get(span.range.clone()) else {
            continue;
        };
        if marker_has_style_delimiter(text, style) {
            visible.push(span.range.clone());
        }
    }
}
/// Reveal the complete marker groups before/after a styled text run.
///
/// `~~删除线~~` therefore shows both `~~` whether the caret is on the opening
/// marker, inside the CJK text, or on the closing marker. Nested styles such
/// as ``~~`#` 删除线~~`` reveal each active style's own enclosing pair, so a
/// caret in the outer run shows both `~~` without exposing unmatched inner
/// backticks, while a caret in the inline code run also shows both backticks.
/// The block prefix is never pulled in: `- [ ] *text*` keeps its checkbox
/// instead of exposing the raw task prefix when the caret enters the italic
/// run.
pub(crate) fn add_style_marker_pair(
    row: &Row,
    text_index: usize,
    block_prefix: Option<usize>,
    visible: &mut Vec<Range<usize>>,
) {
    let Some(text) = row.spans.get(text_index) else {
        return;
    };
    if text.marker && text.image.is_none() && !text.footnote {
        return;
    }
    if !(text.bold || text.italic || text.strikethrough || text.code || text.link) {
        return;
    }
    add_enclosing_style_markers(row, text_index, block_prefix, visible);
}
/// Reveal the active inline style pairs around a span (text or inline image).
///
/// The span's own style flags tell which enclosing constructs wrap it, so an
/// inline image source nested in bold/strike still shows the outer pair while
/// the image source itself is being edited.
fn add_enclosing_style_markers(
    row: &Row,
    span_index: usize,
    block_prefix: Option<usize>,
    visible: &mut Vec<Range<usize>>,
) {
    let Some(text) = row.spans.get(span_index) else {
        return;
    };
    for style in [
        InlineMarkerStyle::Bold,
        InlineMarkerStyle::Italic,
        InlineMarkerStyle::Strikethrough,
        InlineMarkerStyle::Code,
    ] {
        if !span_has_style(text, style) {
            continue;
        }
        push_enclosing_style_markers(row, span_index, block_prefix, style, visible);
    }
}
