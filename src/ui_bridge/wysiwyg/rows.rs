//! Row DTO construction, spans and styling for the Slint model.

use super::*;
/// Distance from the top of a row's text flow to the painted strike line.
///
/// Slint top-aligns the line box at the text-flow origin, so the font ascent
/// is the baseline offset for that origin. The line is centered on the cap
/// body (`cap-height / 2` above the baseline), which matches the reference
/// rendering for mixed `abcABC中文` runs. When the face does not report a cap
/// height, the x-height and finally a design fallback are used. The ascent and
/// cap height are measured from Slint's own text layout so the line follows a
/// fallback font instead of a per-size magic fraction.
pub(crate) fn strike_offset_for_row(row: &LayoutRow) -> f32 {
    /// Typical strikeout position when the face reports neither a cap height
    /// nor an x-height.
    const STRIKE_ABOVE_BASELINE_EM: f32 = 0.30;
    let metrics = row.metrics();
    let above_baseline = if metrics.cap_height > 0.0 {
        metrics.cap_height / 2.0
    } else if metrics.x_height > 0.0 {
        metrics.x_height / 2.0
    } else {
        STRIKE_ABOVE_BASELINE_EM
    };
    row.font_size * (metrics.ascent - above_baseline)
}
/// Distance from the text-flow top to the link underline.
///
/// The line sits just below the baseline, using the same measured ascent as the
/// strikeout and caret box so fallback fonts and font scaling stay aligned.
pub(crate) fn link_offset_for_row(row: &LayoutRow) -> f32 {
    const UNDERLINE_BELOW_BASELINE_EM: f32 = 0.08;
    let offset = row.font_size * (row.metrics().ascent + UNDERLINE_BELOW_BASELINE_EM);
    let max_offset = (row.line_height - 1.0 - text_top_for_row(row)).max(0.0);
    offset.min(max_offset)
}
/// Horizontal segments of decorated runs on one visual line.
///
/// Link underlines, strikethrough lines and footnote pills all measure the
/// same visible-marker geometry; keeping one implementation prevents the
/// decorations from drifting apart when the active row reveals markers or an
/// IME composition replaces the text underneath.
pub(crate) fn decorated_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
    ime: Option<&Range<usize>>,
    decorated: impl Fn(&wysiwyg::StyleSpan) -> bool,
) -> Vec<RichStrike> {
    let visual = row.visual_line(line);
    row.spans
        .iter()
        .filter(|span| decorated(span))
        .filter_map(|span| {
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                return None;
            }
            // The preedit box replaces the hidden selection text, so its
            // decoration must not paint through it.
            if ime.is_some_and(|ime| ime.start < end && ime.end > start) {
                return None;
            }
            let x1 = row.x_at_local_in_line_visible(start, line, visible_markers);
            let x2 = row.x_at_local_in_line_visible(end, line, visible_markers);
            (x2 > x1).then_some(RichStrike { x1, x2 })
        })
        .collect()
}
/// Horizontal segments of openable link text on one visual line.
///
/// Link text already uses the accent color; the underline is a second
/// affordance that does not rely on color alone. Markers and rejected
/// destinations stay undecorated.
pub(crate) fn link_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
    ime: Option<&Range<usize>>,
) -> Vec<RichStrike> {
    decorated_segments_for_line(row, line, visible_markers, ime, |span| {
        span.link && span.url.is_some() && !span.marker
    })
}
/// Horizontal segments of strikethrough runs on one visual line.
///
/// Slint's `Text` has no strikethrough property, so the UI paints a 1 px line
/// over each run.
pub(crate) fn strike_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
    ime: Option<&Range<usize>>,
) -> Vec<RichStrike> {
    decorated_segments_for_line(row, line, visible_markers, ime, |span| {
        span.strikethrough && !span.marker
    })
}
/// Decorative quote-bar positions for one row.
///
/// Bars are hidden while the literal `>` prefix is revealed on the active row,
/// otherwise the same quote level would be painted twice.
pub(crate) fn quote_bars_for_row(row: &LayoutRow, visible_markers: &[Range<usize>]) -> Vec<f32> {
    if wysiwyg::quote_prefix_visible(row, visible_markers) {
        Vec::new()
    } else {
        row.quote_bar_positions()
    }
}
/// Row-local IME replacement range clipped to one visual line.
///
/// `row` offsets are document-wide; the returned range is local to `row.text`.
pub(crate) fn ime_range_on_line(
    row: wysiwyg::RowView<'_>,
    visual: &wysiwyg::VisualLine,
    ime: Option<&Range<usize>>,
) -> Option<Range<usize>> {
    let ime = ime?;
    if ime.is_empty() {
        return None;
    }
    let start = ime
        .start
        .max(row.source_start())
        .saturating_sub(row.source_start())
        .clamp(visual.start, visual.end);
    let end = ime
        .end
        .min(row.source_end())
        .saturating_sub(row.source_start())
        .clamp(visual.start, visual.end);
    (start < end).then_some(start..end)
}
// The row DTO needs the layout cursor plus the IME replacement range; grouping
// them would only add indirection at the single model/test call sites.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_row(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    images: &mut ImageCache,
) -> RichRow {
    build_row_with_preedit(
        layout,
        index,
        line_index,
        selection,
        caret_row,
        caret_local,
        ime_selection,
        None,
        images,
    )
}
/// Test helper for rows without syntax highlighting.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_row_with_preedit(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    preedit: Option<&Range<usize>>,
    images: &mut ImageCache,
) -> RichRow {
    build_row_with_preedit_with_syntax(
        layout,
        index,
        line_index,
        selection,
        caret_row,
        caret_local,
        ime_selection,
        preedit,
        images,
        &[],
        app_settings::DEFAULT_INDENT_WIDTH,
    )
}
/// Resolve and decode the hidden inline images of one visual line.
///
/// The row geometry reserves a bounded slot independent of the decoded image,
/// so loading never changes wrapping. Cached failures keep the same slot and
/// show the compact alt/error placeholder.
pub(crate) fn inline_images_for_line(
    row: &LayoutRow,
    line_index: usize,
    visual: &Range<usize>,
    visible_markers: &[Range<usize>],
    images: &mut ImageCache,
) -> Vec<RichInlineImage> {
    let width = row.inline_image_width();
    let height = row.inline_image_height();
    let y = ((row.line_height - height) * 0.5).max(0.0);
    let mut result = Vec::new();
    for span in &row.spans {
        let Some(info) = span.image.as_ref() else {
            continue;
        };
        if !span.marker {
            continue;
        }
        let visible = visible_markers
            .iter()
            .any(|range| range.start <= span.range.start && range.end >= span.range.end);
        if visible || span.range.start < visual.start || span.range.end > visual.end {
            continue;
        }
        let cached = images.get(info);
        let show_image = cached.image.is_some();
        let image = cached.image.unwrap_or_default();
        let x = row.x_at_local_in_line_visible(span.range.start, line_index, visible_markers);
        result.push(RichInlineImage {
            x,
            y,
            width,
            height,
            image,
            show_image,
            alt: info.alt.as_str().into(),
            error: cached.error.unwrap_or_default().into(),
        });
    }
    result
}
/// Vertical guide positions for visible leading indentation on ordinary text
/// rows and whitespace-only blank lines. Each complete indent unit gets one
/// guide at the text edge it introduces.
pub(crate) fn indent_guides_for_row(
    row: &LayoutRow,
    prefix_start: f32,
    indent_width: u8,
    visible_markers: &[Range<usize>],
) -> Vec<f32> {
    if row.plain || !matches!(row.kind, RowKind::Paragraph | RowKind::Blank) {
        return Vec::new();
    }
    let leading = row.text.len() - row.text.trim_start_matches([' ', '\t']).len();
    if leading == 0 {
        return Vec::new();
    }
    let Some(prefix) = row.text.get(..leading) else {
        return Vec::new();
    };
    // Hidden structural indentation (for example the list container indent on
    // a continuation paragraph) occupies no cells, so it must not add a guide.
    // Whitespace-only blank rows still show guides for their Tab spaces even
    // though those marker spans are hidden.
    let visible_prefix = if row.kind == RowKind::Blank {
        prefix.to_owned()
    } else {
        let mut visible = String::with_capacity(leading);
        for offset in 0..leading {
            let hidden = row.spans.iter().any(|span| {
                span.marker
                    && span.range.start <= offset
                    && offset < span.range.end
                    && !visible_markers
                        .iter()
                        .any(|range| range.start <= span.range.start && range.end >= span.range.end)
            });
            if !hidden && let Some(byte) = prefix.as_bytes().get(offset) {
                visible.push(char::from(*byte));
            }
        }
        visible
    };
    let unit = if matches!(indent_width, 2 | 4) {
        f32::from(indent_width)
    } else {
        f32::from(app_settings::DEFAULT_INDENT_WIDTH)
    };
    let metrics = row.metrics();
    let columns = wysiwyg::columns_of(&visible_prefix, &metrics);
    let levels = (columns / unit + 0.001).floor() as usize;
    if levels == 0 {
        return Vec::new();
    }
    let char_width = row.char_width();
    (1..=levels)
        .map(|level| prefix_start + level as f32 * unit * char_width)
        .collect()
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_row_with_preedit_with_syntax(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    preedit: Option<&Range<usize>>,
    images: &mut ImageCache,
    syntax_segments: &[SyntaxSegment],
    indent_width: u8,
) -> RichRow {
    let row = layout.row(index);
    let read_only = layout.is_read_only();
    let diagram_display = layout.diagram_display(index);
    let diagram_hidden = layout.diagram_hidden_member(index);
    let suppress_diagram = diagram_display.is_some() || diagram_hidden;
    let footnote_body = row.footnote_body;
    // Adjacent definitions share the body flag; a row that carries its own
    // `footnote` metadata starts a new card even when the previous row is also
    // part of a definition.
    let footnote_first = footnote_body
        && (index == 0 || !layout.row(index - 1).footnote_body || row.footnote.is_some());
    let footnote_last = footnote_body
        && (index + 1 == layout.rows.len()
            || !layout.row(index + 1).footnote_body
            || layout.row(index + 1).footnote.is_some());
    let visible_markers =
        visible_markers_for_row(layout, row, index, caret_row, caret_local, selection);
    let visual = row.visual_line(line_index);
    // The active heading/list/quote prefix starts on the plain-text column on
    // visual line 0; wrapped continuation lines start after it, and inactive
    // rows use the rich indent.
    let prefix_start = row.visible_text_start(&visible_markers, line_index);
    let indent_guides = if line_index == 0 {
        indent_guides_for_row(&row, prefix_start, indent_width, &visible_markers)
    } else {
        Vec::new()
    };
    let ime_on_line = ime_range_on_line(row, &visual, ime_selection);
    let preedit_on_line = ime_range_on_line(row, &visual, preedit);
    let (preedit_x1, preedit_x2) = preedit_on_line.as_ref().map_or((0.0, 0.0), |range| {
        (
            row.x_at_local_in_line_visible_with_syntax(
                range.start,
                line_index,
                &visible_markers,
                syntax_segments,
            ),
            row.x_at_local_in_line_visible_with_syntax(
                range.end,
                line_index,
                &visible_markers,
                syntax_segments,
            ),
        )
    });
    // While an IME composition replaces a selection, its text is not rendered:
    // the preedit box takes its place on the caret row and the remaining rows
    // show only the unselected parts.
    let spans = if let Some(ime) = ime_on_line.as_ref() {
        let mut spans = ui_spans_for_range_with_syntax(
            &row,
            visual.start..ime.start,
            &visible_markers,
            syntax_segments,
        );
        spans.extend(ui_spans_for_range_with_syntax(
            &row,
            ime.end..visual.end,
            &visible_markers,
            syntax_segments,
        ));
        spans
    } else {
        ui_spans_for_range_with_syntax(
            &row,
            visual.start..visual.end,
            &visible_markers,
            syntax_segments,
        )
    };
    let caret_local = caret_local.min(row.text.len());
    let caret_on_line = index == caret_row && line_index == row.line_for_local(caret_local);
    let (prefix_spans, suffix_spans) = if caret_on_line {
        let suffix_start = ime_on_line
            .as_ref()
            .map_or(caret_local, |ime| ime.end.max(caret_local));
        (
            ui_spans_for_range_with_syntax(
                &row,
                visual.start..caret_local,
                &visible_markers,
                syntax_segments,
            ),
            ui_spans_for_range_with_syntax(
                &row,
                suffix_start..visual.end,
                &visible_markers,
                syntax_segments,
            ),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let geometry = layout.selection_segment_for_line_visible_with_syntax(
        index,
        line_index,
        selection,
        &visible_markers,
        syntax_segments,
    );
    let quote_bars = quote_bars_for_row(&row, &visible_markers);
    let first_line = line_index == 0;
    let metadata = layout
        .metadata()
        .filter(|_| row.kind == RowKind::FrontMatter);
    let metadata_first = metadata.is_some() && index == 0 && first_line;
    let metadata_last = metadata.as_ref().is_some_and(|info| {
        index + 1 == info.visible_lines() && line_index + 1 == row.line_count()
    });
    let metadata_collapsed = metadata.as_ref().is_some_and(|info| info.collapsed);
    let metadata_collapsible = metadata.as_ref().is_some_and(|info| info.collapsible());
    let metadata_lines = metadata.as_ref().map_or(0, |info| info.lines);
    let metadata_label = if metadata_first {
        i18n::trf(
            "Front Matter · {lines} lines",
            &[("lines", metadata_lines.to_string())],
        )
    } else {
        String::new()
    };
    // Both YAML fences are panel chrome: the header title replaces the
    // opening fence, and the closing fence only leaves its bottom padding.
    // Keeping their rows (and text) in the layout preserves byte mapping.
    let metadata_fence = metadata_first
        || metadata
            .as_ref()
            .is_some_and(|info| index + 1 == info.lines);
    // Fence bytes stay in the layout for mapping/copy but are not painted.
    let (spans, prefix_spans, suffix_spans) = if metadata_fence {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        (spans, prefix_spans, suffix_spans)
    };
    let image_info = row.image.as_ref().filter(|_| first_line);
    let image_selected = image_info.is_some()
        && !selection.is_empty()
        && selection.start < row.source_end()
        && selection.end > row.source_start();
    let image_active = image_info.is_some() && (caret_on_line || image_selected) && !read_only;
    let (image_handle, image_error, image_alt) = match image_info {
        Some(info) if !image_active => {
            let cached = images.get(info);
            (
                cached.image,
                cached.error.unwrap_or_default(),
                info.alt.clone(),
            )
        }
        Some(info) => (None, String::new(), info.alt.clone()),
        None => (None, String::new(), String::new()),
    };
    let show_image = image_handle.is_some();
    let show_image_placeholder = image_info.is_some() && !image_active && !show_image;
    let inline_images = inline_images_for_line(
        &row,
        line_index,
        &(visual.start..visual.end),
        &visible_markers,
        images,
    );
    let task = task_state_for_row(&row);
    // A revealed footnote prefix is source too: hide the decorative number
    // chip so the caret row reads `[^label]: body`, not `1 [^label]: body`.
    let footnote_prefix_visible = row.footnote.as_ref().is_some_and(|info| {
        visible_markers
            .iter()
            .any(|range| range.start <= info.prefix.start && range.end >= info.prefix.end)
    });
    // Keep the footnote badge's original hanging position next to the body
    // while shifting the whole definition (card included) right so the badge
    // stays inside the writing column. The editing row reveals its source
    // prefix on the plain-text column like other active block prefixes, so
    // its card returns to the normal block edge.
    let block_left = layout.block_left()
        + if footnote_body && !footnote_prefix_visible {
            row.footnote_indent()
        } else {
            0.0
        };
    let raw_prefix_visible = footnote_prefix_visible
        || (first_line
            && matches!(row.kind, RowKind::List | RowKind::ListItem)
            && leading_block_marker_visible(&row, &visible_markers));
    let bullet = if first_line && !raw_prefix_visible {
        if let Some(footnote) = row.footnote.as_ref() {
            // Inactive definition rows use the number as the margin cue; the
            // caret row reveals the source prefix and hides this chip.
            footnote
                .number
                .map_or_else(|| "·".to_owned(), |number| number.to_string())
        } else if row.kind == RowKind::Table
            && row.list_depth > 0
            && row
                .table
                .as_ref()
                .is_some_and(|info| info.kind() == markdown::TableRowKind::Header)
        {
            // A table can be the first block of a list item; the source list
            // marker is hidden by the table renderer, so keep one bullet or
            // ordered number on the header row (not on every physical row).
            list_bullet(&row.text, RowKind::List, None)
        } else {
            list_bullet(&row.text, row.kind, task)
        }
    } else {
        String::new()
    };
    let table = row.table.as_ref();
    // A table paints its selection per cell inside the cell rectangles. The
    // flat row-wide rectangle uses the raw source line's character grid, so it
    // ignores cell padding/pipes and would show a second, misplaced band (for
    // example a selection in the second cell also appearing inside the first).
    let row_selection = if table.is_some() { None } else { geometry };
    // The checkbox sits where the list bullet would be. Exposing one value for
    // painting and pointer hit-testing keeps the two from drifting apart.
    let task_x = (row.content_x - row.list_indent() + 2.0).max(2.0);
    let table_scroll_limit = table.map_or(0.0, |_| layout.table_scroll_limit(&row));
    let table_visible_width = table.map_or(0.0, |_| layout.table_visible_width(&row));
    let strike_segments = if table.is_some() || image_info.is_some() || metadata_fence {
        Vec::new()
    } else {
        strike_segments_for_line(&row, line_index, &visible_markers, ime_on_line.as_ref())
    };
    let link_segments = if table.is_some() || image_info.is_some() || metadata_fence {
        Vec::new()
    } else {
        link_segments_for_line(&row, line_index, &visible_markers, ime_on_line.as_ref())
    };
    let table_cells = table_cells_for_row(
        row,
        index,
        selection,
        caret_row,
        caret_local,
        ime_on_line.as_ref(),
        read_only,
    );
    // One add-column action spans the whole table. Anchor it to the last
    // non-delimiter row so it paints after the other table rows; negative y
    // reaches the table top and the + icon sits at the true table midpoint.
    let (table_action_table, table_action_center, table_action_y, table_action_height) = table
        .map_or((-1, false, 0.0, 0.0), |info| {
            let table_id = info.grid.range.start as i32;
            let mut total_height = 0.0f32;
            let mut anchor = None;
            for grid_row in &info.grid.rows {
                let row_index = layout.row_for_offset(grid_row.range.start);
                let height = layout
                    .rows
                    .get(row_index)
                    .map_or(0.0, |layout_row| layout_row.line_height);
                if grid_row.kind != markdown::TableRowKind::Delimiter {
                    anchor = Some((row_index, total_height));
                }
                total_height += height;
            }
            let Some((anchor_index, anchor_top)) = anchor else {
                return (table_id, false, 0.0, total_height);
            };
            if index != anchor_index {
                return (table_id, false, 0.0, total_height);
            }
            (table_id, true, -anchor_top, total_height)
        });
    let preedit_visible = preedit_on_line.is_some()
        && table.is_none()
        && (image_info.is_none() || image_active)
        && !suppress_diagram;
    let (
        spans,
        prefix_spans,
        suffix_spans,
        strike_segments,
        link_segments,
        indent_guides,
        quote_bars,
        bullet,
        inline_images,
        row_selection,
        preedit_visible,
    ) = if suppress_diagram {
        (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            String::new(),
            Vec::new(),
            None,
            false,
        )
    } else {
        (
            spans,
            prefix_spans,
            suffix_spans,
            strike_segments,
            link_segments,
            indent_guides,
            quote_bars,
            bullet,
            inline_images,
            row_selection,
            preedit_visible,
        )
    };
    let (
        diagram_card,
        diagram_card_x,
        diagram_card_y,
        diagram_card_width,
        diagram_card_height,
        diagram_x,
        diagram_y,
        diagram_width,
        diagram_height,
        diagram_viewbox_width,
        diagram_viewbox_height,
        diagram_node_commands,
        diagram_palette_fills,
        diagram_node_detail_commands,
        diagram_edge_commands,
        diagram_thick_edge_commands,
        diagram_edge_fill_commands,
        diagram_labels,
    ) = if let Some(display) = diagram_display.as_ref() {
        let geometry = display.geometry;
        let scale = geometry.scale;
        let labels: Vec<DiagramLabel> = display
            .scene
            .labels
            .iter()
            .map(|label| DiagramLabel {
                x: geometry.diagram_x + label.x * scale,
                y: geometry.diagram_y + label.y * scale,
                width: label.width * scale,
                height: label.height * scale,
                text: label.text.as_str().into(),
                font_size: label.font_size * scale,
                edge_label: label.edge_label,
            })
            .collect();
        let palette_fills: Vec<DiagramPaletteFill> = display
            .scene
            .palette_fills
            .iter()
            .map(|fill| DiagramPaletteFill {
                commands: fill.commands.as_str().into(),
                palette_index: i32::from(fill.palette_index),
            })
            .collect();
        (
            true,
            geometry.card_x,
            geometry.card_y,
            geometry.card_width,
            geometry.card_height,
            geometry.diagram_x,
            geometry.diagram_y,
            geometry.diagram_width,
            geometry.diagram_height,
            display.scene.width,
            display.scene.height,
            slint::SharedString::from(display.scene.node_commands.as_str()),
            palette_fills,
            slint::SharedString::from(display.scene.node_detail_commands.as_str()),
            slint::SharedString::from(display.scene.edge_commands.as_str()),
            slint::SharedString::from(display.scene.edge_thick_commands.as_str()),
            slint::SharedString::from(display.scene.edge_fill_commands.as_str()),
            labels,
        )
    } else {
        (
            false,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            1.0,
            slint::SharedString::from(""),
            Vec::new(),
            slint::SharedString::from(""),
            slint::SharedString::from(""),
            slint::SharedString::from(""),
            slint::SharedString::from(""),
            Vec::new(),
        )
    };
    RichRow {
        text: row
            .text
            .get(visual.start..visual.end)
            .unwrap_or_default()
            .into(),
        spans: ModelRc::new(VecModel::from(spans)),
        prefix_spans: ModelRc::new(VecModel::from(prefix_spans)),
        suffix_spans: ModelRc::new(VecModel::from(suffix_spans)),
        strike_segments: ModelRc::new(VecModel::from(strike_segments)),
        strike_offset: strike_offset_for_row(&row),
        link_segments: ModelRc::new(VecModel::from(link_segments)),
        link_offset: link_offset_for_row(&row),
        kind: row.kind.label().into(),
        level: row.level as i32,
        font_size: row.font_size,
        height: if row.hidden { 0.0 } else { row.line_height },
        text_top: text_top_for_row(&row),
        indent: row.content_x,
        block_left,
        prefix_start,
        indent_guides: ModelRc::new(VecModel::from(indent_guides)),
        bullet_offset: if row.footnote.is_some() {
            wysiwyg::FOOTNOTE_BADGE_WIDTH
        } else {
            row.list_indent()
        },
        quote: row.quote_depth as i32,
        quote_bars: ModelRc::new(VecModel::from(quote_bars)),
        readonly: row.readonly,
        metadata: metadata.is_some(),
        metadata_first,
        metadata_last,
        metadata_collapsed,
        metadata_collapsible,
        metadata_label: metadata_label.as_str().into(),
        code_block: row.kind == RowKind::CodeBlock && !suppress_diagram,
        bullet: bullet.into(),
        footnote_link: row
            .footnote
            .as_ref()
            .is_some_and(|info| info.number.is_some()),
        footnote_body,
        footnote_first,
        footnote_last,
        task_x,
        task: task.is_some() && first_line,
        task_checked: task == Some(true),
        show_task: first_line && task.is_some() && !raw_prefix_visible && table.is_none(),
        sel_x1: row_selection.map_or(0.0, |value| value.x1),
        sel_x2: row_selection.map_or(0.0, |value| value.x2),
        sel_visible: row_selection.is_some(),
        preedit_x1,
        preedit_x2,
        preedit_visible,
        source_start: row.source_start() as i32,
        table: table.is_some(),
        table_header: table.is_some_and(|info| info.kind() == markdown::TableRowKind::Header),
        table_delimiter: table.is_some_and(|info| info.kind() == markdown::TableRowKind::Delimiter),
        table_width: table.map_or(0.0, |info| info.total_width),
        table_cells: ModelRc::new(VecModel::from(table_cells)),
        table_scroll_index: table.map_or(-1, |info| info.table_index as i32),
        table_scroll_limit,
        table_visible_width,
        table_scrollbar_row: table.is_some_and(|info| info.is_scrollbar_row()),
        table_action_center: table_action_center && !read_only,
        table_action_table,
        table_action_y,
        table_action_height,
        table_after: row.table_after.is_some() && !read_only,
        table_after_indent: row.table_after.map_or(0.0, |info| info.indent),
        table_after_width: row.table_after.map_or(0.0, |info| info.width),
        table_add_row: row.table_add_row && !read_only,
        image: image_handle.unwrap_or_default(),
        show_image,
        show_image_placeholder,
        inline_images: ModelRc::new(VecModel::from(inline_images)),
        image_row: row.kind == RowKind::Image,
        image_source: image_active,
        image_alt: image_alt.into(),
        image_error: image_error.into(),
        diagram_card,
        diagram_card_x,
        diagram_card_y,
        diagram_card_width,
        diagram_card_height,
        diagram_x,
        diagram_y,
        diagram_width,
        diagram_height,
        diagram_viewbox_width,
        diagram_viewbox_height,
        diagram_node_commands,
        diagram_palette_fills: ModelRc::new(VecModel::from(diagram_palette_fills)),
        diagram_node_detail_commands,
        diagram_edge_commands,
        diagram_thick_edge_commands,
        diagram_edge_fill_commands,
        diagram_labels: ModelRc::new(VecModel::from(diagram_labels)),
    }
}
/// Link underlines inside one rendered table cell.
///
/// Table cells are laid out from their rendered spans (not the row's raw text),
/// so the segments are measured with the same visible spans and alignment that
/// Slint paints. This keeps markers, emphasis and IME-split content from
/// shifting the line.
pub(crate) fn link_segments_for_table_cell(
    row: &LayoutRow,
    alignment: markdown::TableAlignment,
    width: f32,
    spans: &[RichSpan],
) -> Vec<RichStrike> {
    let metrics = row.metrics();
    let char_width = row.char_width();
    let span_width = |text: &str| wysiwyg::columns_of(text, &metrics) * char_width;
    let text_width: f32 = spans.iter().map(|span| span_width(&span.text)).sum();
    let inner = (width - wysiwyg::TABLE_CELL_PADDING_X * 2.0).max(0.0);
    let alignment_offset = match alignment {
        markdown::TableAlignment::Center => (inner - text_width) * 0.5,
        markdown::TableAlignment::Right => inner - text_width,
        markdown::TableAlignment::None | markdown::TableAlignment::Left => 0.0,
    }
    .max(0.0);
    let mut x = wysiwyg::TABLE_CELL_PADDING_X + alignment_offset;
    let mut segments = Vec::new();
    for span in spans {
        let width = span_width(&span.text);
        if span.link && span.openable && !span.marker && width > 0.0 {
            segments.push(RichStrike {
                x1: x,
                x2: x + width,
            });
        }
        x += width;
    }
    segments
}
pub(crate) fn table_alignment_index(alignment: markdown::TableAlignment) -> i32 {
    match alignment {
        markdown::TableAlignment::Center => 1,
        markdown::TableAlignment::Right => 2,
        markdown::TableAlignment::None | markdown::TableAlignment::Left => 0,
    }
}
pub(crate) fn table_cells_for_row(
    row: wysiwyg::RowView<'_>,
    index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
    ime_selection: Option<&Range<usize>>,
    read_only: bool,
) -> Vec<RichTableCell> {
    let Some(info) = row.table.as_ref() else {
        return Vec::new();
    };
    if info.kind() == markdown::TableRowKind::Delimiter {
        return Vec::new();
    }
    let marker_ranges = all_marker_ranges(&row);
    let table_selection = info.grid.cell_selection(selection);
    let active_cell = if index == caret_row {
        row.table_cell_at_offset(row.source_start() + caret_local)
            .map(|(cell, _)| cell)
    } else {
        None
    };
    info.cells()
        .iter()
        .enumerate()
        .map(|(column, cell)| {
            let caret_in_cell = active_cell == Some(column);
            // Read-only preview keeps the rendered cell text (no raw markers)
            // but still highlights a selection anchored in this cell.
            let active = caret_in_cell && !read_only;
            let in_rectangle = table_selection.as_ref().is_some_and(|table_selection| {
                table_selection.rows.contains(&info.row)
                    && table_selection.columns.contains(&column)
            });
            let content_local = row.table_cell_content_local(column).unwrap_or(0..0);
            // Hide the part of the cell text the active composition replaces.
            // `ime_selection` uses the row-local offsets of `caret_local`.
            let ime_local = ime_selection.and_then(|ime| {
                let start = ime.start.clamp(content_local.start, content_local.end);
                let end = ime.end.clamp(content_local.start, content_local.end);
                (start < end).then_some(start..end)
            });
            let spans = if active {
                if let Some(ime) = ime_local.as_ref() {
                    let mut spans =
                        ui_spans_for_range(&row, content_local.start..ime.start, &marker_ranges);
                    spans.extend(ui_spans_for_range(
                        &row,
                        ime.end..content_local.end,
                        &marker_ranges,
                    ));
                    spans
                } else {
                    ui_spans_for_range(&row, content_local.clone(), &marker_ranges)
                }
            } else {
                rich_spans_from_runs(&cell.runs)
            };
            let (prefix_spans, suffix_spans) = if active {
                // Include spaces typed after the content in the preedit
                // prefix so the IME box stays anchored at the visible caret.
                let padded_end = cell
                    .range
                    .end
                    .saturating_sub(row.source_start())
                    .min(row.text.len());
                let local_caret = caret_local
                    .min(row.text.len())
                    .clamp(content_local.start, padded_end);
                let suffix_start = ime_local
                    .as_ref()
                    .map_or(local_caret, |ime| ime.end.max(local_caret));
                (
                    ui_spans_for_range(&row, content_local.start..local_caret, &marker_ranges),
                    if suffix_start < content_local.end {
                        ui_spans_for_range(&row, suffix_start..content_local.end, &marker_ranges)
                    } else {
                        Vec::new()
                    },
                )
            } else {
                (Vec::new(), Vec::new())
            };
            let width = info.widths.get(column).copied().unwrap_or(0.0);
            let link_segments = link_segments_for_table_cell(&row, cell.alignment, width, &spans);
            // A selection that starts before or ends after this cell spans more
            // than one cell, so the whole cell is covered even when
            // `cell_selection` returns None because the endpoints leave the
            // table (for example document-wide Ctrl+A). An exact same-cell
            // content selection keeps the partial highlight below. Partial
            // highlight does not depend on which end owns the caret: a
            // selection dragged into or out of a cell must paint the same text
            // in both directions.
            let cell_fully_selected = !selection.is_empty()
                && selection.start <= cell.content.start
                && selection.end >= cell.content.end
                && (selection.start < cell.content.start || selection.end > cell.content.end);
            let overlaps_cell = !selection.is_empty()
                && selection.start < cell.range.end
                && selection.end > cell.range.start;
            let selected = if table_selection.is_some() {
                in_rectangle
            } else {
                cell_fully_selected || overlaps_cell
            };
            let highlight = if selected {
                if in_rectangle || cell_fully_selected {
                    Some((0.0, width))
                } else {
                    let content_len = content_local.len();
                    let start = selection
                        .start
                        .max(cell.content.start)
                        .saturating_sub(cell.content.start)
                        .min(content_len);
                    // Only painted text is highlighted: selection endpoints in
                    // the unpainted trailing padding stay at the content end.
                    let end = selection
                        .end
                        .min(cell.content.end)
                        .saturating_sub(cell.content.start)
                        .min(content_len);
                    let snap = |local: usize| {
                        row.table_cell_snap_editable_local(column, local)
                            .unwrap_or(local)
                    };
                    let start = snap(start);
                    let end = snap(end);
                    (start < end).then(|| {
                        // The active cell paints raw Markdown (markers
                        // visible); every other cell paints marker-free runs,
                        // so its highlight must use the rendered geometry.
                        let relative_x = |local: usize| {
                            if active {
                                row.table_cell_relative_x(column, local)
                            } else {
                                row.table_cell_relative_x_visible(column, local)
                            }
                            .unwrap_or(0.0)
                        };
                        (relative_x(start), relative_x(end))
                    })
                }
            } else {
                None
            };
            RichTableCell {
                spans: ModelRc::new(VecModel::from(spans)),
                prefix_spans: ModelRc::new(VecModel::from(prefix_spans)),
                suffix_spans: ModelRc::new(VecModel::from(suffix_spans)),
                link_segments: ModelRc::new(VecModel::from(link_segments)),
                width,
                alignment: table_alignment_index(cell.alignment),
                active,
                sel_x1: highlight.map_or(0.0, |value| value.0),
                sel_x2: highlight.map_or(0.0, |value| value.1),
                sel_visible: highlight.is_some(),
            }
        })
        .collect()
}
pub(crate) fn rich_spans_from_runs(runs: &[markdown::StyledRun]) -> Vec<RichSpan> {
    runs.iter()
        .map(|run| RichSpan {
            text: run.text.as_str().into(),
            bold: run.bold,
            italic: run.italic,
            strike: run.strikethrough,
            code: run.code,
            link: run.link_syntax,
            footnote: run.footnote.is_some(),
            chip: false,
            openable: run.link.is_some(),
            marker: false,
            inline_image: false,
            slot_width: 0.0,
            syntax: 0,
        })
        .collect()
}
pub(crate) fn visible_markers_for_row(
    layout: &WysiwygLayout,
    row: wysiwyg::RowView<'_>,
    index: usize,
    caret_row: usize,
    caret_local: usize,
    selection: &Range<usize>,
) -> Vec<Range<usize>> {
    if row.readonly {
        return all_marker_ranges(row.row());
    }
    // Read-only mode is a rendered preview: no row may reveal Markdown source
    // markers, even when the caret or a selection moves onto it.
    if layout.is_read_only() {
        return Vec::new();
    }
    // A caret anywhere inside a fenced code block reveals both fence rows so
    // the block's start (language info) and end stay visible while editing.
    if let Some((opening, closing)) =
        layout.code_fence_rows_for_caret(Some((caret_row, caret_local)))
        && (index == opening || closing == Some(index))
    {
        return all_marker_ranges(row.row());
    }
    let mut visible = Vec::new();
    if index != caret_row {
        if row.setext_underline && setext_underline_is_active(layout, index, caret_row, selection) {
            return all_marker_ranges(row.row());
        }
    } else {
        visible = visible_markers_at_caret(layout, row.row(), caret_local);
    }
    if !selection.is_empty() {
        let row_start = row.source_start();
        let row_end = row.source_end();
        if selection.start < row_end && selection.end > row_start {
            let start = selection
                .start
                .saturating_sub(row_start)
                .min(row.text.len());
            let end = selection.end.saturating_sub(row_start).min(row.text.len());
            if start < end {
                visible.extend(wysiwyg::visible_markers_for_selection(
                    row.row(),
                    start..end,
                ));
            }
        }
    }
    visible.sort_by(|left, right| left.start.cmp(&right.start).then(left.end.cmp(&right.end)));
    visible.dedup();
    visible
}
/// Marker ranges for the caret row, honoring the layout's read-only preview.
pub(crate) fn visible_markers_at_caret(
    layout: &WysiwygLayout,
    row: &LayoutRow,
    local: usize,
) -> Vec<Range<usize>> {
    if layout.is_read_only() && !row.readonly {
        Vec::new()
    } else {
        wysiwyg::visible_markers_for_caret(row, local)
    }
}
/// Show a Setext underline while its heading text row is active or selected.
pub(crate) fn setext_underline_is_active(
    layout: &WysiwygLayout,
    index: usize,
    caret_row: usize,
    selection: &Range<usize>,
) -> bool {
    let Some(owner_index) = index.checked_sub(1) else {
        return false;
    };
    let Some(owner) = layout.rows.get(owner_index) else {
        return false;
    };
    if owner.setext_underline || !matches!(owner.kind, RowKind::Heading(_)) {
        return false;
    }
    caret_row == owner_index
        || (!selection.is_empty()
            && selection.start < owner.source_end()
            && selection.end > owner.source_start())
}
pub(crate) fn all_marker_ranges(row: &LayoutRow) -> Vec<Range<usize>> {
    row.spans
        .iter()
        .filter(|span| span.marker)
        .map(|span| span.range.clone())
        .collect()
}
pub(crate) fn leading_block_marker_visible(row: &LayoutRow, visible: &[Range<usize>]) -> bool {
    row.spans
        .iter()
        .find(|span| span.marker && span.range.start == 0)
        .is_some_and(|span| {
            visible
                .iter()
                .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        })
}
pub(crate) fn ui_spans_for_range(
    row: &LayoutRow,
    range: Range<usize>,
    visible_markers: &[Range<usize>],
) -> Vec<RichSpan> {
    ui_spans_for_range_with_syntax(row, range, visible_markers, &[])
}
/// Convert one row byte range into Slint spans, splitting Source-mode plain
/// rows by their line-local syntax segments. Syntax color never changes the
/// byte ranges or geometry; it only fills the per-span category code.
pub(crate) fn ui_spans_for_range_with_syntax(
    row: &LayoutRow,
    range: Range<usize>,
    visible_markers: &[Range<usize>],
    syntax_segments: &[SyntaxSegment],
) -> Vec<RichSpan> {
    let mut spans = Vec::new();
    let footnote_prefix = row.footnote.as_ref().map(|info| info.prefix.clone());
    for span in &row.spans {
        let visible = visible_markers
            .iter()
            .any(|visible| visible.start <= span.range.start && visible.end >= span.range.end);
        // The definition's revealed `[^label]:` prefix keeps the footnote
        // accent instead of the generic marker gray.
        let footnote_prefix_span = footnote_prefix.as_ref().is_some_and(|prefix| {
            span.marker && span.range.start <= prefix.end && span.range.end >= prefix.start
        });
        let hidden = span.marker && !visible;
        if hidden {
            if span.image.is_some() {
                if span.range.start >= range.start && span.range.end <= range.end {
                    spans.push(RichSpan {
                        text: "".into(),
                        bold: false,
                        italic: false,
                        strike: false,
                        code: false,
                        link: false,
                        footnote: false,
                        chip: false,
                        openable: false,
                        marker: false,
                        inline_image: true,
                        slot_width: row.inline_image_width(),
                        syntax: 0,
                    });
                }
                continue;
            }
            // Inactive citation rows paint the resolved number as a smaller
            // superscript; the source bytes stay in the document.
            if span.footnote
                && let Some(number) = span.footnote_number
                && span.range.start >= range.start
                && span.range.end <= range.end
            {
                spans.push(RichSpan {
                    text: number.to_string().into(),
                    bold: false,
                    italic: false,
                    strike: false,
                    code: false,
                    link: false,
                    footnote: true,
                    chip: true,
                    openable: false,
                    marker: false,
                    inline_image: false,
                    slot_width: 0.0,
                    syntax: 0,
                });
            }
            continue;
        }
        let start = span.range.start.max(range.start);
        let end = span.range.end.min(range.end);
        if start >= end {
            continue;
        }
        if syntax_segments.is_empty() || span.marker {
            let Some(text) = row.text.get(start..end) else {
                continue;
            };
            spans.push(rich_span_for_text(row, span, text, footnote_prefix_span, 0));
            continue;
        }
        // Split the painted span at syntax boundaries while keeping any
        // uncovered gap (for example a container prefix that shares the span
        // in a nested code block) in the span's base style.
        let mut cursor = start;
        for segment in syntax_segments {
            let segment_start = segment.range.start.max(start);
            let segment_end = segment.range.end.min(end);
            if segment_start >= segment_end {
                continue;
            }
            if segment_start >= cursor {
                if segment_start > cursor
                    && let Some(text) = row.text.get(cursor..segment_start)
                {
                    spans.push(rich_span_for_text(row, span, text, footnote_prefix_span, 0));
                }
                if let Some(text) = row.text.get(segment_start..segment_end) {
                    spans.push(rich_span_for_text(
                        row,
                        span,
                        text,
                        footnote_prefix_span,
                        syntax_code(segment.kind),
                    ));
                }
                cursor = segment_end;
            } else if segment_end > cursor {
                if let Some(text) = row.text.get(cursor..segment_end) {
                    spans.push(rich_span_for_text(
                        row,
                        span,
                        text,
                        footnote_prefix_span,
                        syntax_code(segment.kind),
                    ));
                }
                cursor = segment_end;
            }
            if cursor >= end {
                break;
            }
        }
        if cursor < end
            && let Some(text) = row.text.get(cursor..end)
        {
            spans.push(rich_span_for_text(row, span, text, footnote_prefix_span, 0));
        }
    }
    spans
}
pub(crate) fn rich_span_for_text(
    row: &LayoutRow,
    span: &wysiwyg::StyleSpan,
    text: &str,
    footnote_prefix_span: bool,
    syntax: i32,
) -> RichSpan {
    // Slint's `Text` paints a literal tab as a missing-glyph box. Source
    // rows geometrically count a tab as four cells, so expand it for
    // painting only; the document and hidden IME input keep the original
    // tab byte.
    let text: slint::SharedString = if row.plain {
        text.replace('\t', "    ").into()
    } else {
        text.into()
    };
    RichSpan {
        text,
        bold: span.bold,
        italic: span.italic,
        strike: span.strikethrough,
        code: span.code,
        link: span.link,
        footnote: span.footnote || footnote_prefix_span,
        chip: false,
        openable: span.url.is_some(),
        marker: span.marker,
        inline_image: false,
        slot_width: 0.0,
        syntax,
    }
}
/// Stable category codes consumed by the Slint row DTO (`syntax-color`).
pub(crate) fn syntax_code(kind: SyntaxKind) -> i32 {
    match kind {
        SyntaxKind::Plain => 0,
        SyntaxKind::Comment => 1,
        SyntaxKind::Keyword => 2,
        SyntaxKind::String => 3,
        SyntaxKind::Number => 4,
        SyntaxKind::Constant => 5,
        SyntaxKind::CommentLine => 6,
        SyntaxKind::CommentBlock => 7,
        SyntaxKind::CommentDoc => 8,
        SyntaxKind::KeywordControl => 9,
        SyntaxKind::KeywordDeclaration => 10,
        SyntaxKind::KeywordImport => 11,
        SyntaxKind::StringEscape => 12,
        SyntaxKind::StringTemplate => 13,
        SyntaxKind::StringRaw => 14,
        SyntaxKind::Heredoc => 15,
        SyntaxKind::Type => 16,
        SyntaxKind::Class => 17,
        SyntaxKind::Interface => 18,
        SyntaxKind::Enum => 19,
        SyntaxKind::TypeParameter => 20,
        SyntaxKind::BuiltinType => 21,
        SyntaxKind::Function => 22,
        SyntaxKind::FunctionDeclaration => 23,
        SyntaxKind::Method => 24,
        SyntaxKind::MethodDeclaration => 25,
        SyntaxKind::Constructor => 26,
        SyntaxKind::Property => 27,
        SyntaxKind::Field => 28,
        SyntaxKind::Variable => 29,
        SyntaxKind::Parameter => 30,
        SyntaxKind::Decorator => 31,
        SyntaxKind::Attribute => 32,
        SyntaxKind::Annotation => 33,
        SyntaxKind::Operator => 34,
        SyntaxKind::Punctuation => 35,
        SyntaxKind::SqlKeyword => 36,
        SyntaxKind::SqlFunction => 37,
        SyntaxKind::CssProperty => 38,
        SyntaxKind::CssSelector => 39,
        SyntaxKind::CssValue => 40,
        SyntaxKind::CssUnit => 41,
        SyntaxKind::CssAtRule => 42,
    }
}
/// Visible list bullet/number for inactive rows (source markers are hidden).
pub(crate) fn list_bullet(text: &str, kind: RowKind, task: Option<bool>) -> String {
    if task.is_some() || !matches!(kind, RowKind::List | RowKind::ListItem) {
        return String::new();
    }
    let trimmed = strip_quote_prefixes(text);
    for marker in ["- ", "* ", "+ "] {
        if trimmed.starts_with(marker) {
            return "•".to_owned();
        }
    }
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() {
        let rest = &trimmed[digits.len()..];
        if rest.starts_with(". ") || rest.starts_with(") ") {
            return format!("{digits}.");
        }
    }
    String::new()
}
pub(crate) fn strip_quote_prefixes(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(next) = rest.strip_prefix('>') {
        rest = next.trim_start();
    }
    rest
}
/// Checkbox state for a rich GFM list row.
///
/// Source rows and literal code/HTML blocks can contain text that looks like
/// `- [ ]`; only parsed list rows may paint or hit-test a task checkbox.
pub(crate) fn task_state_for_row(row: &LayoutRow) -> Option<bool> {
    if row.plain || !matches!(row.kind, RowKind::List | RowKind::ListItem) {
        return None;
    }
    task_state(&row.text)
}
/// Detect GFM task-list source lines. W1 keeps the checkbox read-only.
pub(crate) fn task_state(text: &str) -> Option<bool> {
    let trimmed = strip_quote_prefixes(text);
    let rest = if let Some(value) = trimmed.strip_prefix("- ") {
        value
    } else if let Some(value) = trimmed.strip_prefix("* ") {
        value
    } else if let Some(value) = trimmed.strip_prefix("+ ") {
        value
    } else {
        let dot = trimmed.find(". ")?;
        if !trimmed[..dot]
            .chars()
            .all(|character| character.is_ascii_digit())
        {
            return None;
        }
        &trimmed[dot + 2..]
    };
    if rest.starts_with("[ ]") {
        Some(false)
    } else if rest.starts_with("[x]") || rest.starts_with("[X]") {
        Some(true)
    } else {
        None
    }
}
pub(crate) fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}
