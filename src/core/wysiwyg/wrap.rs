//! Soft wrapping tokens, break opportunities and CJK line-break rules.

use super::*;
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
pub(crate) fn wrap_ranges(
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
pub(crate) fn is_simple_wrap_char(character: char) -> bool {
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
pub(crate) fn char_wrap_token(start: usize, character: char, metrics: &FontMetrics) -> WrapToken {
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
pub(crate) struct WrapToken {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) columns: f32,
    pub(crate) is_space: bool,
    pub(crate) is_closing: bool,
    pub(crate) is_opening: bool,
}
pub(crate) fn ascii_wrap_token(start: usize, byte: u8, metrics: &FontMetrics) -> WrapToken {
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
pub(crate) fn grapheme_wrap_token(
    start: usize,
    grapheme: &str,
    metrics: &FontMetrics,
) -> WrapToken {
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
pub(crate) fn wrap_tokens<I>(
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
pub(crate) const CJK_LINE_START_FORBIDDEN: &str = "。，、；：？！．）〕］｝〉》」』】”’…—";
/// CJK punctuation that must not end a visual line (行尾禁则).
pub(crate) const CJK_LINE_END_FORBIDDEN: &str = "（〔［｛〈《「『【“‘";
pub(crate) fn is_cjk_line_start_forbidden(character: char) -> bool {
    CJK_LINE_START_FORBIDDEN.contains(character)
}
pub(crate) fn is_cjk_line_end_forbidden(character: char) -> bool {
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
pub(crate) fn can_break_between(previous: WrapToken, current: WrapToken) -> bool {
    let current_is_wide = current.columns > 1.0 + 0.001;

    !current.is_space
        && !current.is_closing
        && !previous.is_opening
        && (previous.is_space || current_is_wide || previous.is_closing)
}
