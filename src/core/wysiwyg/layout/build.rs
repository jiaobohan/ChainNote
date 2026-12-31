//! Layout construction from Markdown blocks and spans.

use super::*;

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
            fenced_code_blocks: Vec::new(),
            has_global_definitions: false,
        }
    }

    pub(crate) fn from_parts(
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
        let fenced_code_blocks = collect_fenced_code_blocks(source, &block_spans);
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
            fenced_code_blocks,
            has_global_definitions,
        }
    }
}
