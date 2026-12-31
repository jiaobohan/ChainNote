//! Block layout input, inline runs and incremental-edit classification.

use super::*;
pub(crate) fn styled_runs(doc: &MarkdownDoc) -> Vec<StyledRun> {
    let mut runs = Vec::new();
    for block in &doc.blocks {
        collect_styled_runs(block, &mut runs);
    }
    runs.sort_by_key(|run| run.range.start);
    runs
}
pub(crate) fn collect_styled_runs(block: &Block, out: &mut Vec<StyledRun>) {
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
pub(crate) fn marker_run_before(source: &str, offset: usize, marker: char) -> usize {
    source[..offset]
        .chars()
        .rev()
        .take_while(|character| *character == marker)
        .count()
}
pub(crate) fn marker_run_after(source: &str, offset: usize, marker: char) -> usize {
    source[offset..]
        .chars()
        .take_while(|character| *character == marker)
        .count()
}
#[derive(Debug, Clone)]
/// Lightweight inline style retained for layout construction. Unlike
/// `StyledRun`, it does not copy the run text; URLs are shared.
pub(crate) struct LayoutInline {
    pub(crate) range: Range<usize>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) strikethrough: bool,
    pub(crate) code: bool,
    /// Destination of an openable link.
    pub(crate) link: Option<Arc<LinkTarget>>,
    /// Whether the run is inside link syntax (also for rejected destinations).
    pub(crate) link_syntax: bool,
    /// Inline image metadata (`![alt](url)`); `None` for ordinary runs.
    pub(crate) image: Option<Arc<ImageInfo>>,
    /// Resolved footnote reference (`[^label]`), if this run is one.
    pub(crate) footnote: Option<Arc<FootnoteRef>>,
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
pub(crate) struct LayoutParts {
    pub(crate) block_spans: Vec<BlockSpan>,
    /// Required continuation prefix source range for each block span, aligned
    /// with `block_spans`. Only list-item spans carry a range; child rows use
    /// the longest matching prefix from their active ancestors.
    pub(crate) continuation_prefixes: Vec<Option<Range<usize>>>,
    /// Definition range and first-line metadata, sorted by definition start.
    pub(crate) footnotes: Vec<(Range<usize>, Arc<FootnoteRowInfo>)>,
    /// Link reference definitions in source order.
    pub(crate) reference_definitions: Vec<ReferenceDefinition>,
}
pub(crate) fn layout_parts(source: &str, doc: &MarkdownDoc) -> LayoutParts {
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
pub(crate) fn layout_parts_owned(source: &str, doc: MarkdownDoc) -> LayoutParts {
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
pub(crate) struct BlockSpan {
    pub(crate) range: Range<usize>,
    pub(crate) kind: RowKind,
    pub(crate) quote: usize,
    pub(crate) list: usize,
    pub(crate) readonly: bool,
    /// Top-level non-fenced indented code block whose four-space syntax
    /// indentation is hidden on inactive rows.
    pub(crate) indented_code: bool,
    /// Recognized fenced code block language and highlightable content range.
    pub(crate) code: Option<CodeBlockSyntax>,
    pub(crate) table: Option<Arc<TableGrid>>,
    pub(crate) image: Option<Arc<ImageInfo>>,
    /// Inline runs owned by this leaf block. Container spans keep `None`;
    /// `from_parts` takes the innermost covering leaf and drops its runs as
    /// soon as the block ends, instead of holding every run in one global Vec.
    pub(crate) runs: Option<Arc<[LayoutInline]>>,
}
/// Fenced code block syntax metadata used while building rows.
#[derive(Debug, Clone)]
pub(crate) struct CodeBlockSyntax {
    pub(crate) language: Option<Language>,
    /// Source byte range covering only the content lines (fences excluded).
    pub(crate) content: Range<usize>,
    /// Whether the fence info string names the Mermaid diagram renderer.
    pub(crate) mermaid: bool,
}
/// One fenced code block whose start/end fence rows can be revealed while the
/// caret is inside the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FencedCodeBlock {
    /// Whole source lines from the opening fence line start through the last
    /// block line end, excluding a trailing newline.
    pub(crate) source: Range<usize>,
    /// Whether the block has a closing fence line.
    pub(crate) closed: bool,
}
/// Collect every fenced code block, including nested, empty and unclosed ones.
///
/// Indented code blocks have no opening fence after their container prefix and
/// are skipped. Only the range and closing-fence flag are kept; rows are
/// resolved from the source range when needed so local edits only have to shift
/// offsets instead of maintaining row indices.
pub(crate) fn collect_fenced_code_blocks(
    source: &str,
    block_spans: &[BlockSpan],
) -> Vec<FencedCodeBlock> {
    let mut blocks = Vec::new();
    for span in block_spans {
        if span.kind != RowKind::CodeBlock {
            continue;
        }
        let block_start = span.range.start.min(source.len());
        let opening_line_start = source[..block_start]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let closed = if let Some(code) = span.code.as_ref() {
            // A fenced block with content already carries the split:
            // `content.end` stays before the closing fence when one exists and
            // equals the block end for an unclosed fence.
            code.content.end < span.range.end
        } else {
            // Empty fenced blocks have no content range; indented code blocks
            // have no opening fence and are skipped here.
            let opening_line_end = source[opening_line_start..]
                .find('\n')
                .map_or(source.len(), |index| opening_line_start + index);
            let Some(opening_line) = source.get(opening_line_start..opening_line_end) else {
                continue;
            };
            let Some((_, marker, marker_len)) = fence_opening_line(opening_line) else {
                continue;
            };
            let quote_depth = scan_block_prefix(opening_line).quote_depth;
            fenced_block_is_closed(
                source,
                &span.range,
                opening_line_end,
                quote_depth,
                marker,
                marker_len,
            )
        };
        let mut end = span.range.end.min(source.len());
        while end > opening_line_start && source.as_bytes().get(end - 1) == Some(&b'\n') {
            end -= 1;
        }
        if end <= opening_line_start {
            continue;
        }
        blocks.push(FencedCodeBlock {
            source: opening_line_start..end,
            closed,
        });
    }
    blocks.sort_by_key(|block| block.source.start);
    blocks
}
/// Derive fence/content rows for a fenced code block.
///
/// The opening fence line may carry quote/list prefixes; the closing fence is
/// recognized only on the final line the parser assigned to the block, and an
/// unclosed block keeps every following line as content. The language is
/// `None` for missing or unsupported info strings, but the fence/content
/// split is still kept so delimiter rows stay distinguishable from content.
pub(crate) fn fenced_code_syntax(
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
pub(crate) fn collect_block_spans(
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
pub(crate) fn is_fenced_code_block_source(source: &str, range: &Range<usize>) -> bool {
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
pub(crate) fn list_item_continuation_prefix(source: &str, offset: usize) -> Option<Range<usize>> {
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
pub(crate) fn indented_code_prefix_len(text: &str, container_prefix_len: usize) -> usize {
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
pub(crate) fn block_inline_runs(block: &Block) -> Option<Arc<[LayoutInline]>> {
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
pub(crate) fn window_row_source(rows: &RowStore, range: Range<usize>) -> String {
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
pub(crate) fn is_incremental_window_row(row: &Row) -> bool {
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
pub(crate) fn block_is_incremental(block: &Block) -> bool {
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
pub(crate) fn map_offset_through_edit(
    offset: usize,
    range: &Range<usize>,
    replacement_len: usize,
) -> usize {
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
pub(crate) fn starts_reference_definition(text: &str) -> bool {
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
pub(crate) fn is_setext_underline(text: &str) -> bool {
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
pub(crate) fn is_plain_insert_char(character: char) -> bool {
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
pub(crate) fn content_block_prefix(text: &str) -> RowKind {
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
pub(crate) fn starts_html_block(text: &str) -> bool {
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
pub(crate) fn strip_list_prefix(text: &str) -> Option<(RowKind, &str)> {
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
pub(crate) fn atx_heading_level(text: &str) -> Option<u8> {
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
pub(crate) fn is_thematic_break(text: &str) -> bool {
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
pub(crate) fn is_inline_syntax_char(character: char) -> bool {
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
pub(crate) fn inline_edit_needs_reparse(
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
pub(crate) fn block_prefix_changed(old_text: &str, new_text: &str, old_kind: RowKind) -> bool {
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
pub(crate) fn list_item_content_blank(text: &str) -> Option<bool> {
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
pub(crate) fn prefix_matches_row(old_kind: RowKind, prefix: RowKind) -> bool {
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
