//! Word motion and clipboard boundary helpers.

use super::*;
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
pub(crate) fn word_range(text: &str, offset: usize) -> (usize, usize) {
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
pub(crate) fn visible_segments(row: &Row) -> Vec<Range<usize>> {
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
pub(crate) fn visible_word_motion(row: &Row, local: usize, left: bool) -> Option<usize> {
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
pub(crate) fn word_left(text: &str, offset: usize) -> usize {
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
pub(crate) fn word_right(text: &str, offset: usize) -> usize {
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
pub(crate) fn clipboard_boundary_is_span_boundary(row: &Row, local: usize) -> bool {
    let local = local.min(row.text.len());
    local == 0
        || local == row.text.len()
        || row
            .spans
            .iter()
            .any(|span| span.range.start == local || span.range.end == local)
}
pub(crate) fn style_span_has_inline_style(span: &StyleSpan) -> bool {
    span.bold || span.italic || span.strikethrough || span.code || span.link
}
/// Non-marker span that starts exactly at a row-local clipboard boundary.
pub(crate) fn clipboard_span_at_or_after(row: &Row, local: usize) -> Option<&StyleSpan> {
    row.spans
        .iter()
        .find(|span| !span.marker && span.range.start == local)
}
/// Non-marker span that ends exactly at a row-local clipboard boundary.
pub(crate) fn clipboard_span_at_or_before(row: &Row, local: usize) -> Option<&StyleSpan> {
    row.spans
        .iter()
        .find(|span| !span.marker && span.range.end == local)
}
/// Include the hidden backslash that escapes the first selected character.
///
/// Wysiwyg hides `\` before ASCII punctuation. Copying a range that starts at
/// the escaped character must keep the backslash, otherwise pasting changes
/// literal punctuation back into Markdown syntax (`\*text` vs `*text`).
pub(crate) fn clipboard_escape_start(row: &Row, row_start: usize, start: usize) -> usize {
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
pub(crate) fn clipboard_escape_end(row: &Row, row_start: usize, end: usize) -> usize {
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
