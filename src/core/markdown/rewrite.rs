//! Rewrite Markdown destination tokens in place.
//!
//! This is the single source-span locator for inline links/images and link
//! reference definitions. Callers provide the replacement spelling so the core
//! stays filesystem-free; every byte outside the destination token is kept as
//! written.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};

/// One destination replacement produced by [`rewrite_destinations`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationEdit {
    /// Byte range of the raw destination content in the original source.
    ///
    /// Angle brackets (`<...>`) stay outside this range.
    pub range: Range<usize>,
    /// New raw destination content (without surrounding angle brackets).
    pub replacement: String,
}

/// One destination token offered to a rewrite callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestinationToken<'a> {
    /// Raw destination spelling as written in the source (angle brackets
    /// excluded).
    pub raw: &'a str,
    /// CommonMark-decoded destination reported by the parser.
    pub decoded: &'a str,
    /// Whether the source wraps the token in `<...>`.
    pub angle_bracketed: bool,
}

struct CollectedToken {
    range: Range<usize>,
    decoded: String,
    angle_bracketed: bool,
}

struct PendingConstruct {
    start: usize,
    decoded: String,
    inline: bool,
}

/// Collect replacement edits for every destination token accepted by
/// `rewrite`.
///
/// `rewrite` returns replacement raw content (without angle brackets) or
/// `None` to keep the original spelling. Reference-style links are left alone
/// because their destination lives in a reference definition, which is
/// offered separately. Code blocks, inline code, raw HTML, front matter and
/// tasks outside inline links/images are never reported.
pub fn rewrite_destinations<F>(source: &str, mut rewrite: F) -> Vec<DestinationEdit>
where
    F: FnMut(&DestinationToken<'_>) -> Option<String>,
{
    let tokens = collect_tokens(source);
    let mut edits = Vec::new();
    for token in tokens {
        let Some(raw) = source.get(token.range.clone()) else {
            continue;
        };
        let view = DestinationToken {
            raw,
            decoded: &token.decoded,
            angle_bracketed: token.angle_bracketed,
        };
        if let Some(replacement) = rewrite(&view)
            && replacement != raw
        {
            edits.push(DestinationEdit {
                range: token.range,
                replacement,
            });
        }
    }
    edits
}

/// Apply source-ordered destination edits to `source`.
///
/// Returns `None` when `edits` is empty or contains an invalid, overlapping or
/// out-of-order range.
pub fn apply_destination_edits(source: &str, edits: &[DestinationEdit]) -> Option<String> {
    if edits.is_empty() {
        return None;
    }
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0usize;
    for edit in edits {
        if edit.range.start < cursor
            || edit.range.end > source.len()
            || !source.is_char_boundary(edit.range.start)
            || !source.is_char_boundary(edit.range.end)
        {
            return None;
        }
        output.push_str(source.get(cursor..edit.range.start)?);
        output.push_str(&edit.replacement);
        cursor = edit.range.end;
    }
    output.push_str(source.get(cursor..)?);
    Some(output)
}

fn collect_tokens(source: &str) -> Vec<CollectedToken> {
    let front_matter = super::front_matter_range(source);
    let mut tokens = Vec::new();
    let parser = Parser::new_ext(source, super::options());
    let definitions: Vec<(Range<usize>, String)> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| (definition.span.clone(), definition.dest.to_string()))
        .collect();
    for (span, decoded) in definitions {
        if let Some((range, angle_bracketed)) = locate_reference_destination(source, &span)
            && !in_front_matter(source, front_matter.as_ref(), &range)
        {
            tokens.push(CollectedToken {
                range,
                decoded,
                angle_bracketed,
            });
        }
    }

    let mut links: Vec<PendingConstruct> = Vec::new();
    let mut images: Vec<PendingConstruct> = Vec::new();
    for (event, range) in parser.into_offset_iter() {
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => links.push(PendingConstruct {
                start: range.start,
                decoded: dest_url.to_string(),
                inline: link_type == LinkType::Inline,
            }),
            Event::End(TagEnd::Link) => {
                if let Some(pending) = links.pop()
                    && pending.inline
                    && let Some((range, angle_bracketed)) =
                        locate_inline_destination(source, pending.start..range.end)
                    && !in_front_matter(source, front_matter.as_ref(), &range)
                {
                    tokens.push(CollectedToken {
                        range,
                        decoded: pending.decoded,
                        angle_bracketed,
                    });
                }
            }
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                ..
            }) => images.push(PendingConstruct {
                start: range.start,
                decoded: dest_url.to_string(),
                inline: link_type == LinkType::Inline,
            }),
            Event::End(TagEnd::Image) => {
                if let Some(pending) = images.pop()
                    && pending.inline
                    && let Some((range, angle_bracketed)) =
                        locate_inline_destination(source, pending.start..range.end)
                    && !in_front_matter(source, front_matter.as_ref(), &range)
                {
                    tokens.push(CollectedToken {
                        range,
                        decoded: pending.decoded,
                        angle_bracketed,
                    });
                }
            }
            _ => {}
        }
    }

    tokens.sort_by_key(|token| token.range.start);
    let mut deduped: Vec<CollectedToken> = Vec::with_capacity(tokens.len());
    for token in tokens {
        let Some(raw) = source.get(token.range.clone()) else {
            continue;
        };
        if raw.is_empty()
            || deduped
                .last()
                .is_some_and(|previous| token.range.start < previous.range.end)
        {
            continue;
        }
        deduped.push(token);
    }
    deduped
}

fn in_front_matter(
    _source: &str,
    front_matter: Option<&Range<usize>>,
    token: &Range<usize>,
) -> bool {
    front_matter.is_some_and(|range| token.start >= range.start && token.start < range.end)
}

fn locate_inline_destination(
    source: &str,
    construct: Range<usize>,
) -> Option<(Range<usize>, bool)> {
    let slice = source.get(construct.clone())?;
    let label_open = if slice.starts_with("![") {
        1
    } else if slice.starts_with('[') {
        0
    } else {
        return None;
    };
    let destination_open = find_inline_destination_open(slice, label_open)?;
    let start = construct.start.checked_add(destination_open)?;
    if start >= construct.end {
        return None;
    }
    let separator = skip_inline_separator(source, start, construct.end);
    locate_destination_token(source, separator, construct.end, true)
}

fn find_inline_destination_open(slice: &str, label_open: usize) -> Option<usize> {
    let bytes = slice.as_bytes();
    let mut depth = 1usize;
    let mut index = label_open + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index = advance_escaped(slice, index),
            b'`' => {
                index = skip_code_span(slice, index).unwrap_or(index + 1);
            }
            b'[' => {
                depth += 1;
                index += 1;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if bytes.get(index + 1) == Some(&b'(') {
                        return Some(index + 2);
                    }
                    return None;
                }
                index += 1;
            }
            _ => index += char_len(slice, index),
        }
    }
    None
}

fn skip_code_span(slice: &str, index: usize) -> Option<usize> {
    let bytes = slice.as_bytes();
    let run = bytes[index..]
        .iter()
        .take_while(|byte| **byte == b'`')
        .count();
    let mut probe = index + run;
    while probe < bytes.len() {
        if bytes[probe] == b'`' {
            let close = bytes[probe..]
                .iter()
                .take_while(|byte| **byte == b'`')
                .count();
            if close == run {
                return Some(probe + close);
            }
            probe += close;
        } else {
            probe += char_len(slice, probe);
        }
    }
    None
}

fn locate_reference_destination(source: &str, span: &Range<usize>) -> Option<(Range<usize>, bool)> {
    let slice = source.get(span.clone())?;
    let bytes = slice.as_bytes();
    if bytes.first() != Some(&b'[') {
        return None;
    }
    let mut index = 1usize;
    let mut colon = None;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index = advance_escaped(slice, index),
            b']' if bytes.get(index + 1) == Some(&b':') => {
                colon = Some(index + 1);
                break;
            }
            b'\n' => break,
            _ => index += char_len(slice, index),
        }
    }
    let colon = colon?;
    let start = span
        .start
        .checked_add(skip_reference_separator(slice, colon + 1, slice.len()))?;
    if start >= span.end {
        return None;
    }
    locate_destination_token(source, start, span.end.min(source.len()), true)
}

fn locate_destination_token(
    source: &str,
    start: usize,
    limit: usize,
    stop_at_rparen: bool,
) -> Option<(Range<usize>, bool)> {
    if start >= limit || limit > source.len() || !source.is_char_boundary(start) {
        return None;
    }
    if source.as_bytes().get(start) != Some(&b'<') {
        let (range, angle_bracketed) = scan_bare_destination(source, start, limit, stop_at_rparen)?;
        return (!range.is_empty()).then_some((range, angle_bracketed));
    }
    let mut index = start + 1;
    while index < limit {
        match *source.as_bytes().get(index)? {
            b'\\' => {
                index = advance_escaped(source, index).min(limit);
            }
            b'>' => {
                let range = start + 1..index;
                return (!range.is_empty()).then_some((range, true));
            }
            b'\n' | b'\r' => return None,
            _ => index += char_len(source, index),
        }
    }
    None
}

fn scan_bare_destination(
    source: &str,
    start: usize,
    limit: usize,
    stop_at_rparen: bool,
) -> Option<(Range<usize>, bool)> {
    let mut index = start;
    let mut depth = 0usize;
    while index < limit {
        let character = source.get(index..limit)?.chars().next()?;
        match character {
            '\\' => {
                index = advance_escaped(source, index).min(limit);
            }
            '(' => {
                depth += 1;
                index += character.len_utf8();
            }
            ')' => {
                if stop_at_rparen && depth == 0 {
                    break;
                }
                depth = depth.saturating_sub(1);
                index += character.len_utf8();
            }
            _ if character.is_whitespace() || character.is_control() => break,
            _ => index += character.len_utf8(),
        }
    }
    (index > start).then_some((start..index, false))
}

fn skip_inline_separator(source: &str, start: usize, limit: usize) -> usize {
    skip_separator(source, start, limit)
}

fn skip_reference_separator(slice: &str, start: usize, limit: usize) -> usize {
    skip_separator(slice, start, limit)
}

/// Skip destination-leading whitespace and at most one line break.
///
/// Continuation `>` prefixes inside block quotes are skipped after a line
/// break. Callers still bound the token scan to the construct range.
fn skip_separator(source: &str, start: usize, limit: usize) -> usize {
    let mut index = start;
    let mut newlines = 0usize;
    while index < limit {
        let Some(character) = source
            .get(index..limit)
            .and_then(|rest| rest.chars().next())
        else {
            break;
        };
        match character {
            ' ' | '\t' | '\r' => index += character.len_utf8(),
            '\n' => {
                newlines += 1;
                if newlines > 1 {
                    break;
                }
                index += 1;
            }
            '>' if newlines > 0 => index += 1,
            _ => break,
        }
    }
    index
}

fn advance_escaped(source: &str, index: usize) -> usize {
    let Some(next) = source.get(index + 1..).and_then(|rest| rest.chars().next()) else {
        return index + 1;
    };
    if next.is_ascii_punctuation() {
        index + 1 + next.len_utf8()
    } else {
        index + 1
    }
}

fn char_len(source: &str, index: usize) -> usize {
    source
        .get(index..)
        .and_then(|rest| rest.chars().next())
        .map_or(1, char::len_utf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_inline_links_images_and_reference_definitions_only() {
        let source = "\
[inline](notes/a.md \"title\") and ![alt](assets/a.png)
[ref][id] and [short]

[id]: docs/b.md \"Title\"
[short]: <my docs/c.md> 'T'

```md
[code](inside.md)
```
`[code](inside.md)` [html](ok.md)

<div>
[raw](inside.md)
</div>
";
        let edits = rewrite_destinations(source, |token| Some(format!("new:{}", token.decoded)));
        let rewritten = apply_destination_edits(source, &edits).expect("rewritten");
        assert!(rewritten.contains("[inline](new:notes/a.md \"title\")"));
        assert!(rewritten.contains("![alt](new:assets/a.png)"));
        assert!(rewritten.contains("[ref][id] and [short]"));
        assert!(rewritten.contains("[id]: new:docs/b.md \"Title\""));
        assert!(rewritten.contains("[short]: <new:my docs/c.md> 'T'"));
        assert!(rewritten.contains("[code](inside.md)"));
        assert!(rewritten.contains("`[code](inside.md)`"));
        assert!(rewritten.contains("[html](new:ok.md)"));
        assert!(rewritten.contains("[raw](inside.md)"));
    }

    #[test]
    fn preserves_angle_destinations_titles_and_adjacent_bytes() {
        let source = "[x](<a b c.md> \"title\") after";
        let edits = rewrite_destinations(source, |token| {
            assert!(token.angle_bracketed);
            assert_eq!(token.raw, "a b c.md");
            assert_eq!(token.decoded, "a b c.md");
            Some("replacement.md".to_owned())
        });
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].range, 5..13);
        assert_eq!(
            apply_destination_edits(source, &edits).as_deref(),
            Some("[x](<replacement.md> \"title\") after")
        );
    }

    #[test]
    fn skips_front_matter_and_returns_no_edits_when_callback_declines() {
        let source = "---\nlink: [x](fm.md)\n---\n\n[x](body.md)\n";
        let edits = rewrite_destinations(source, |token| {
            assert_eq!(token.raw, "body.md");
            None
        });
        assert!(edits.is_empty());
        assert_eq!(apply_destination_edits(source, &edits), None);
    }

    #[test]
    fn nested_brackets_code_spans_and_balanced_parentheses_stay_intact() {
        let source = "[a [b] `](`](dir/a(b).md \"t\") ![a [b]](img.png)\n";
        let edits = rewrite_destinations(source, |token| Some(format!("R{}", token.raw)));
        let rewritten = apply_destination_edits(source, &edits).expect("rewritten");
        assert!(rewritten.contains("[a [b] `](`](Rdir/a(b).md \"t\")"));
        assert!(rewritten.contains("![a [b]](Rimg.png)"));
    }
}
