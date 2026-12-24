//! Enter/continuation edits for lists, quotes, tables, footnotes and fences.

use super::*;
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
pub(crate) fn renumber_ordered_lists_in_ranges(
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
pub(crate) fn literal_block_ranges(source: &str) -> Vec<Range<usize>> {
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
    let doc = crate::core::markdown::parse(source);
    let mut ranges = Vec::new();
    collect(&doc.blocks, &mut ranges);
    ranges
}
/// A structural edit can add/remove list items or change marker digits.
///
/// Newlines always qualify. Otherwise only edits inside the line's block
/// prefix (leading whitespace, quote markers, list marker) can change list
/// numbering; typing in the item content must not trigger a list scan.
pub(crate) fn edit_may_change_list(source: &str, start: usize, end: usize, inserted: &str) -> bool {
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
pub(crate) fn ordered_list_run(source: &str, seed_start: usize) -> Vec<(usize, ListPrefix)> {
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
pub(crate) fn same_list_level(left: &ListPrefix, right: &ListPrefix) -> bool {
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
pub(crate) fn innermost_list_prefix(line: &str) -> Option<(ListPrefix, usize)> {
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
pub(crate) fn table_header_enter(source: &str, cursor: usize) -> Option<FormatEdit> {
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
    let parsed = crate::core::markdown::parse(&candidate);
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
pub(crate) fn table_continuation_prefix(line: &str) -> Option<String> {
    let pipe_start = line.find('|')?;
    Some(continuation_prefix(line.get(..pipe_start)?))
}
/// Number of GFM columns in an unparsed header row.
///
/// Pipes inside inline code still separate GFM cells, while `\|` stays literal.
/// A row with no actual cell text does not become a table.
pub(crate) fn table_header_column_count(header: &str) -> Option<usize> {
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
pub(crate) fn contains_table_with_columns(blocks: &[Block], columns: usize) -> bool {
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
pub(crate) fn innermost_list_continuation(source: &str, cursor: usize) -> Option<(String, usize)> {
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
pub(crate) fn footnote_continuation(source: &str, cursor: usize) -> Option<String> {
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
    let doc = crate::core::markdown::parse(source);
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
    let doc = crate::core::markdown::parse(source);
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
pub(crate) enum FootnoteEnterKind {
    FirstLine {
        prefix_start: usize,
        prefix_end: usize,
    },
    Continuation,
    EmptyContinuation {
        prefix_start: usize,
    },
}
pub(crate) fn range_contains_cursor(
    range: &Range<usize>,
    cursor: usize,
    source_len: usize,
) -> bool {
    range.start <= cursor
        && (cursor < range.end || (cursor == range.end && range.end == source_len))
}
/// Find whether `cursor` is on a footnote definition's first line or in a
/// plain continuation paragraph directly owned by that definition.
///
/// Nested lists/quotes/tables/code inside the definition keep their own Enter
/// rules, so only direct paragraph children return `Continuation`.
pub(crate) fn footnote_enter_context(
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
pub(crate) fn continuation_prefix(prefix: &str) -> String {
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
pub(crate) fn footnote_first_line_continuation_prefix(
    line: &str,
    marker_start: usize,
) -> Option<String> {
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
pub(crate) fn mark_footnote_continuation_prefix(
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
pub(crate) fn structural_block_continuation(source: &str, cursor: usize) -> Option<String> {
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
pub(crate) fn fence_opening_line(line: &str) -> Option<(usize, char, usize)> {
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
pub(crate) fn closing_fence_line(
    line: &str,
    quote_depth: usize,
    marker: char,
    min_len: usize,
) -> bool {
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
pub(crate) fn code_block_range_starting_at(blocks: &[Block], start: usize) -> Option<Range<usize>> {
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
pub(crate) fn fenced_block_is_closed(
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
    let parsed = crate::core::markdown::parse(source);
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
pub(crate) struct ListPrefix {
    pub(crate) quote_end: usize,
    pub(crate) marker_start: usize,
    pub(crate) content_start: usize,
    pub(crate) next_marker: String,
    pub(crate) kind: ListMarkerKind,
    pub(crate) number: Option<u64>,
    pub(crate) delimiter: Option<char>,
}
pub(crate) fn parse_list_prefix(line: &str) -> Option<ListPrefix> {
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
pub(crate) struct ListMarker {
    pub(crate) marker_len: usize,
    pub(crate) next_marker: String,
    pub(crate) kind: ListMarkerKind,
    pub(crate) checked: Option<bool>,
    pub(crate) number: Option<u64>,
    pub(crate) delimiter: Option<char>,
}
pub(crate) fn parse_list_marker(rest: &str) -> Option<ListMarker> {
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
