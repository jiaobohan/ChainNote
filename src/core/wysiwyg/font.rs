//! Font metrics, grapheme widths and column/bi-byte mapping helpers.

use super::*;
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
pub(crate) fn sanitized_ratio(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && (0.05..=4.0).contains(&value) {
        value
    } else {
        fallback
    }
}
/// Like [`sanitized_ratio`], but preserves zero as "metric not reported".
pub(crate) fn sanitized_optional_ratio(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && (0.0..=4.0).contains(&value) {
        value
    } else {
        fallback
    }
}
/// Columns occupied by one grapheme cluster.
///
/// Emoji clusters are classified before falling back to per-code-point
/// widths: ZWJ sequences, regional-indicator pairs and VS16 sequences are
/// shaped into a single glyph by the fallback emoji font, so summing their
/// code points would over-count the advance several times.
pub(crate) fn grapheme_columns(grapheme: &str, metrics: &FontMetrics) -> f32 {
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
pub(crate) fn is_cluster_special(character: char) -> bool {
    matches!(character, '\u{200D}' | '\u{FE0F}')
        || is_regional_indicator(character)
        || is_emoji_presentation(character)
}
/// Columns of ASCII text, honoring a measured space advance that differs from
/// the cell advance (non-monospace fonts).
pub(crate) fn ascii_columns(text: &str, metrics: &FontMetrics) -> f32 {
    let spaces = text.bytes().filter(|byte| *byte == b' ').count() as f32;
    let tabs = text.bytes().filter(|byte| *byte == b'\t').count() as f32;
    let other = text.len() as f32 - spaces - tabs;
    other + spaces * (metrics.space / metrics.cell) + tabs * 4.0
}
pub(crate) fn columns_up_to(text: &str, local: usize, metrics: &FontMetrics) -> f32 {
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
pub(crate) fn columns_up_to_graphemes(text: &str, local: usize, metrics: &FontMetrics) -> f32 {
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
pub(crate) fn is_right_half(target: f32, start: f32, width: f32) -> bool {
    target >= start + width * 0.5
}
/// Map a column to the nearest grapheme boundary.
///
/// A target in the left half of a glyph stays before that glyph; a target in
/// the right half advances after it. Iterating grapheme clusters prevents a
/// click from splitting combining marks or emoji sequences.
pub(crate) fn local_at_column(text: &str, target: f32, metrics: &FontMetrics) -> usize {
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
pub(crate) fn local_at_grapheme_column(text: &str, target: f32, metrics: &FontMetrics) -> usize {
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
pub(crate) fn grapheme_em(grapheme: &str, metrics: &FontMetrics) -> f32 {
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
pub(crate) fn character_em(character: char, metrics: &FontMetrics) -> f32 {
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
pub(crate) fn is_regional_indicator(character: char) -> bool {
    matches!(character as u32, 0x1F1E6..=0x1F1FF)
}
/// East Asian Ambiguous enclosed alphanumerics that fall back to a CJK face.
///
/// The configured programming font usually has no glyph for ①/⑴/㈠, so Slint
/// renders them with the CJK fallback at full width. `unicode-width` reports
/// one cell for these; using its narrow width makes every following caret
/// drift left by one half-cell.
pub(crate) fn is_enclosed_alphanumeric(character: char) -> bool {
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
pub(crate) fn is_emoji_presentation(character: char) -> bool {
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
pub(crate) fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}
pub(crate) fn previous_grapheme(text: &str, offset: usize) -> usize {
    text[..offset]
        .graphemes(true)
        .next_back()
        .map_or(0, |grapheme| offset - grapheme.len())
}
pub(crate) fn next_grapheme(text: &str, offset: usize) -> usize {
    text[offset..]
        .graphemes(true)
        .next()
        .map_or(text.len(), |grapheme| offset + grapheme.len())
}
