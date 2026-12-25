//! Style span planning, line styling and readonly range helpers.

use super::*;
/// Spans for inserting into an empty inline style placeholder.
///
/// An empty toolbar toggle inserts `****`, `~~~~`, `**` or `` `` `` and leaves
/// the caret between the two marker groups. The generic local-edit path treats
/// the marker-only row as structural, so IME preedit would fall back to the
/// overlay and cover the closing markers. Splitting the marker run around the
/// inserted text keeps the preview inline; the controller document still only
/// changes on commit.
pub(crate) fn empty_marker_pair_insert(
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
pub(crate) fn empty_marker_pair_removal(
    row: &Row,
    range: &Range<usize>,
) -> Option<Box<[StyleSpan]>> {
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
pub(crate) fn plain_spans(text: &str) -> Box<[StyleSpan]> {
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
pub(crate) fn single_plain_span_covers(row: &Row) -> bool {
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
pub(crate) fn plan_replace_spans(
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
pub(crate) fn plan_definition_marker_edit(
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
pub(crate) fn plan_insert_spans(
    spans: &[StyleSpan],
    at: usize,
    len: usize,
) -> Option<Box<[StyleSpan]>> {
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
pub(crate) fn plan_preedit_insert_spans(
    row: &Row,
    at: usize,
    len: usize,
) -> Option<Box<[StyleSpan]>> {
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
pub(crate) fn plan_preedit_replace_spans(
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
pub(crate) fn preedit_plain_span(range: Range<usize>) -> StyleSpan {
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
pub(crate) fn plan_preedit_delete_spans(
    spans: &[StyleSpan],
    range: Range<usize>,
) -> Option<Box<[StyleSpan]>> {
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
pub(crate) fn plan_delete_spans(
    spans: &[StyleSpan],
    range: Range<usize>,
) -> Option<Box<[StyleSpan]>> {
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
pub(crate) fn merge_spans(spans: &mut Vec<StyleSpan>) {
    let mut merged: Vec<StyleSpan> = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        if span.range.start >= span.range.end {
            continue;
        }
        if let Some(last) = merged.last_mut()
            && last.range.end == span.range.start
            && !(last.marker && span.marker)
            && last.same_style(&span)
        {
            last.range.end = span.range.end;
        } else {
            merged.push(span);
        }
    }
    *spans = merged;
}
pub(crate) fn spans_cover_text(spans: &[StyleSpan], text_len: usize) -> bool {
    let mut cursor = 0usize;
    for span in spans {
        if span.range.start != cursor || span.range.end < span.range.start {
            return false;
        }
        cursor = span.range.end;
    }
    cursor == text_len
}
pub(crate) fn push_readonly_range(ranges: &mut Vec<Range<usize>>, range: Range<usize>) {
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
pub(crate) fn row_right_edge(row: &Row, right_padding: f32) -> f32 {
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
pub(crate) fn measure_table_widths(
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
pub(crate) fn row_metrics(kind: RowKind) -> (f32, f32) {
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
pub(crate) fn style_line(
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
    split_style_delimiter_markers(&mut spans, text, prefix_end);
    split_transition_delimiter_markers(&mut spans, text);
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
pub(crate) fn continuation_heading_prefix(
    text: &str,
    container_prefix_len: usize,
) -> Option<Range<usize>> {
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
pub(crate) fn split_marker_range(spans: &mut Vec<StyleSpan>, marker: Range<usize>) {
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
pub(crate) fn reference_definition_spans(
    text: &str,
    line_start: usize,
    definition: &ReferenceDefinition,
) -> Box<[StyleSpan]> {
    if text.is_empty() {
        return Box::new([]);
    }
    let target = crate::core::markdown::classify_link(&definition.destination).map(Arc::new);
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
pub(crate) fn empty_footnote_prefix(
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
pub(crate) fn empty_footnote_spans(text: &str, prefix: &Range<usize>) -> Box<[StyleSpan]> {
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
pub(crate) fn is_empty_atx_heading(text: &str, kind: RowKind) -> bool {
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
pub(crate) fn unmark_empty_heading_markers(spans: &mut [StyleSpan], text: &str, kind: RowKind) {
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
pub(crate) fn unmark_leading_indentation_markers(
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
pub(crate) fn unmark_trailing_whitespace_markers(spans: &mut Vec<StyleSpan>, text: &str) {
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
pub(crate) fn split_inline_code_markers(
    spans: Vec<StyleSpan>,
    text: &str,
    kind: RowKind,
) -> Vec<StyleSpan> {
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
/// Split adjacent inline style delimiters into one marker span per delimiter
/// run.
///
/// Parser runs omit every delimiter between two runs, so `~~**text**~~`
/// produced one `~~**` marker span. Revealing the strikethrough pair for an
/// outer-only run would then also expose the inner `**` opener while its
/// closer stayed hidden. Per-run marker spans keep each style pair
/// independently revealable; single-character runs (`***`) stay together
/// because their bold/italic delimiters share one run.
pub(crate) fn split_style_delimiter_markers(
    spans: &mut Vec<StyleSpan>,
    text: &str,
    prefix_end: usize,
) {
    let is_delimiter = |character: char| matches!(character, '~' | '*' | '_' | '`');
    let push_part = |out: &mut Vec<StyleSpan>, template: &StyleSpan, range: Range<usize>| {
        let mut part = template.clone();
        part.range = range;
        out.push(part);
    };
    let push_delimiter_runs =
        |out: &mut Vec<StyleSpan>, template: &StyleSpan, base: usize, chunk: &str| {
            let mut cursor = 0usize;
            for (index, character) in chunk.char_indices() {
                if index > 0 && !chunk[..index].ends_with(character) {
                    push_part(out, template, base + cursor..base + index);
                    cursor = index;
                }
            }
            if cursor < chunk.len() {
                push_part(out, template, base + cursor..base + chunk.len());
            }
        };
    let mut next = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        if !span.marker || span.image.is_some() || span.footnote {
            next.push(span);
            continue;
        }
        let Some(slice) = text.get(span.range.clone()) else {
            next.push(span);
            continue;
        };
        if slice.is_empty() {
            next.push(span);
            continue;
        }
        if slice.chars().all(is_delimiter) {
            push_delimiter_runs(&mut next, &span, span.range.start, slice);
            continue;
        }
        // Structural prefixes (`* ` list bullets, `> ` quote bars) own their
        // marker span and must stay intact. Inline delimiter runs at the edge
        // of a mixed marker (`~~[`, `](url)~~`) separate so each style pair
        // can be revealed without exposing the link brackets.
        if span.range.start < prefix_end {
            next.push(span);
            continue;
        }
        let leading = slice
            .chars()
            .take_while(|character| is_delimiter(*character))
            .map(char::len_utf8)
            .sum::<usize>();
        let trailing = slice
            .chars()
            .rev()
            .take_while(|character| is_delimiter(*character))
            .map(char::len_utf8)
            .sum::<usize>();
        if leading == 0 && trailing == 0 {
            next.push(span);
            continue;
        }
        let trailing_start = slice.len().saturating_sub(trailing);
        if leading > 0 {
            push_delimiter_runs(&mut next, &span, span.range.start, &slice[..leading]);
        }
        let middle_start = span.range.start + leading;
        if middle_start < span.range.start + trailing_start {
            push_part(
                &mut next,
                &span,
                middle_start..span.range.start + trailing_start,
            );
        }
        if trailing > 0 && trailing_start >= leading {
            push_delimiter_runs(
                &mut next,
                &span,
                span.range.start + trailing_start,
                &slice[trailing_start..],
            );
        }
    }
    *spans = next;
}
/// Split same-character emphasis runs that belong to different constructs.
///
/// `**bold***italic*` has one `***` marker gap: two `*` close the bold run and
/// one opens the italic run. Revealing that whole gap for either run left the
/// other construct with an unmatched delimiter. Compare the styles of the
/// adjacent text runs to assign the exact delimiter length to closing and
/// opening styles.
pub(crate) fn split_transition_delimiter_markers(spans: &mut Vec<StyleSpan>, text: &str) {
    let is_content = |span: &StyleSpan| !span.marker || span.image.is_some();
    let mut next = Vec::with_capacity(spans.len());
    for index in 0..spans.len() {
        let span = spans[index].clone();
        if !span.marker || span.image.is_some() || span.footnote {
            next.push(span);
            continue;
        }
        let Some(slice) = text.get(span.range.clone()) else {
            next.push(span);
            continue;
        };
        let Some(delimiter) = slice.chars().next() else {
            next.push(span);
            continue;
        };
        if !matches!(delimiter, '*' | '_') || !slice.chars().all(|character| character == delimiter)
        {
            next.push(span);
            continue;
        }
        let left = spans[..index].iter().rev().find(|span| is_content(span));
        let right = spans[index + 1..].iter().find(|span| is_content(span));
        let left_bold = left.is_some_and(|span| span.bold);
        let left_italic = left.is_some_and(|span| span.italic);
        let right_bold = right.is_some_and(|span| span.bold);
        let right_italic = right.is_some_and(|span| span.italic);
        let closing_bold = left_bold && !right_bold;
        let closing_italic = left_italic && !right_italic;
        let opening_bold = !left_bold && right_bold;
        let opening_italic = !left_italic && right_italic;
        let closing_len = usize::from(closing_bold) * 2 + usize::from(closing_italic);
        let opening_len = usize::from(opening_bold) * 2 + usize::from(opening_italic);
        if closing_len + opening_len != slice.len() {
            next.push(span);
            continue;
        }
        let push_part = |out: &mut Vec<StyleSpan>, range: Range<usize>| {
            let mut part = span.clone();
            part.range = range;
            out.push(part);
        };
        if closing_len > 0 && opening_len > 0 {
            let split = span.range.start + closing_len;
            push_part(&mut next, span.range.start..split);
            push_part(&mut next, split..span.range.end);
            continue;
        }
        if closing_len == 0 && opening_bold && opening_italic {
            let mut last_bold = None;
            let mut last_italic = None;
            for (offset, candidate) in spans[index + 1..].iter().enumerate() {
                if !is_content(candidate) {
                    continue;
                }
                if candidate.bold {
                    last_bold = Some(offset);
                }
                if candidate.italic {
                    last_italic = Some(offset);
                }
            }
            if let (Some(bold_end), Some(italic_end)) = (last_bold, last_italic)
                && bold_end != italic_end
            {
                // The style whose content extends farther is the outer one, so
                // its delimiter comes first in the opening run.
                let first = if bold_end > italic_end { 2 } else { 1 };
                let split = span.range.start + first;
                push_part(&mut next, span.range.start..split);
                push_part(&mut next, split..span.range.end);
                continue;
            }
        }
        next.push(span);
    }
    *spans = next;
}
pub(crate) fn marker_span(range: Range<usize>) -> StyleSpan {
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
pub(crate) fn merge_ranges(ranges: &mut Vec<Range<usize>>) {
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
pub(crate) fn advance_range_index(
    ranges: &[Range<usize>],
    mut index: usize,
    start: usize,
) -> usize {
    while ranges.get(index).is_some_and(|range| range.end <= start) {
        index += 1;
    }
    index
}
