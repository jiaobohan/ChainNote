//! Viewport geometry, scroll anchors, row metrics and tail padding.

use super::*;
/// Size the tail padding from the real document height and the viewport.
///
/// Short documents up to three quarters of the viewport stay non-scrollable:
/// their fill rows sum exactly to the remaining viewport height so the virtual
/// page ends at the bottom edge. Content above that threshold receives a
/// half-viewport scroll-past-end tail and becomes scrollable, letting the last
/// line reach the vertical centre. The row height comes from the trailing text
/// lines so the appended rows blend into the local average height used by the
/// `ListView` anchor.
pub(crate) fn tail_padding_for_viewport(
    content_height: f32,
    viewport_height: f32,
    line_height: f32,
    font_size: f32,
) -> TailPadding {
    if !content_height.is_finite()
        || !viewport_height.is_finite()
        || !line_height.is_finite()
        || viewport_height <= 1.0
    {
        return TailPadding::default();
    }
    let line_height = line_height.max(1.0);
    let font_size = if font_size.is_finite() {
        font_size.max(1.0)
    } else {
        1.0
    };
    if content_height <= viewport_height * TAIL_SCROLL_THRESHOLD_RATIO + 0.5 {
        let remaining = viewport_height - content_height;
        if remaining <= 0.5 {
            return TailPadding::default();
        }
        // Fill the empty area below a short document so clicking it reaches
        // the same end-of-document mapping as a click in the long-document
        // tail. Splitting the remainder across near-line-height rows keeps the
        // ListView's cached average row height close to the real text pitch.
        let rows = ((remaining / line_height).ceil() as usize).clamp(1, TAIL_MAX_ROWS);
        return TailPadding {
            rows,
            height: remaining / rows as f32,
            font_size,
        };
    }
    let rows = ((viewport_height * TAIL_VIEWPORT_RATIO / line_height).ceil() as usize)
        .clamp(1, TAIL_MAX_ROWS);
    TailPadding {
        rows,
        height: line_height,
        font_size,
    }
}
/// Typical text line height near the end of the document.
///
/// Sampling the trailing rows avoids using one tall image/table row as the
/// height of every blank padding row, which would overstate the tail.
pub(crate) fn typical_line_height(layout: &WysiwygLayout) -> f32 {
    let mut total = 0.0;
    let mut lines = 0usize;
    for row in layout.rows.iter().rev() {
        let count = row.line_count().max(1);
        total += row.line_height * count as f32;
        lines += count;
        if lines >= TAIL_LINE_SAMPLE {
            break;
        }
    }
    if lines == 0 {
        0.0
    } else {
        (total / lines as f32).max(1.0)
    }
}
pub(crate) fn tail_padding_for(ui: &AppWindow, layout: &WysiwygLayout) -> TailPadding {
    let font_size = layout.rows.last().map_or(0.0, |row| row.font_size);
    tail_padding_for_viewport(
        layout.total_height,
        ui.get_editor_visible_height(),
        typical_line_height(layout),
        font_size,
    )
}
pub(crate) fn tail_row(index: usize, padding: TailPadding) -> RichRow {
    RichRow {
        height: padding.height,
        font_size: padding.font_size,
        // Negative source offsets mark UI-only rows; real document rows
        // always start at a non-negative byte offset.
        source_start: -1 - index as i32,
        ..Default::default()
    }
}
/// Resolve the viewport top to a visual row and its within-row offset.
///
/// `scroll` is the distance from the start of the `ListView` model in the
/// average-height space the list scrolls in (that is `-content-y`),
/// `row_height` is the same average used by [`listview_row_height`], and
/// `reported` is the row and offset the UI last painted at the viewport top.
///
/// `floor(scroll / row_height)` is the offset `ListView` itself picks for a
/// random seek, so a stale report cannot send the viewport to another
/// section; it is ignored once it disagrees by more than
/// [`FIRST_ROW_REPORT_SLACK`] rows.
pub(crate) fn viewport_top_for(
    scroll: f32,
    row_height: f32,
    reported: Option<(usize, f32)>,
) -> Option<(usize, f32)> {
    if !scroll.is_finite() || !row_height.is_finite() || row_height <= 0.5 || scroll < 0.0 {
        return None;
    }
    let derived = (scroll / row_height).floor().max(0.0);
    if let Some((visual, offset)) = reported
        && offset.is_finite()
        && (visual as f32 - derived).abs() <= FIRST_ROW_REPORT_SLACK
    {
        return Some((visual, offset.max(0.0)));
    }
    Some((derived as usize, (scroll - row_height * derived).max(0.0)))
}
/// Viewport top for the current `ListView` state.
pub(crate) fn viewport_top(ui: &AppWindow, layout: &WysiwygLayout) -> Option<(usize, f32)> {
    let reported = ui.get_editor_first_row();
    let reported = (reported >= 0).then(|| (reported as usize, ui.get_editor_first_offset()));
    viewport_top_for(
        -ui.get_editor_scroll_y(),
        listview_row_height(ui, layout),
        reported,
    )
}
pub(crate) fn capture_scroll_anchor(
    ui: &AppWindow,
    layout: &WysiwygLayout,
) -> Option<ScrollAnchor> {
    // A viewport at the very top has nothing to restore; an anchor there would
    // fight `reset-wysiwyg-scroll` on tab loads.
    if ui.get_editor_scroll_y() > -0.5 {
        return None;
    }
    let (visual, within) = viewport_top(ui, layout)?;
    scroll_anchor_for_visual(layout, visual, within)
}
/// Build an anchor from a flat visual row and its within-row viewport offset.
///
/// The row index and offset are the `ListView` average-height coordinates used
/// by [`viewport_top_for`], so they round-trip through
/// [`scroll_target_for_anchor`] without mixing in the real cumulative row tops.
/// The offset is clamped to the row's real line box.
pub(crate) fn scroll_anchor_for_visual(
    layout: &WysiwygLayout,
    visual: usize,
    offset: f32,
) -> Option<ScrollAnchor> {
    let (row, line) = layout.row_for_visual(visual)?;
    let info = layout.row(row);
    let visual_line = info.visual_line(line);
    let within = if offset.is_finite() { offset } else { 0.0 };
    Some(ScrollAnchor {
        source: info.source_start() + visual_line.start,
        within: within.clamp(0.0, info.line_height),
    })
}
/// Translate a top-of-viewport anchor through the edit that caused a rebuild.
///
/// `range` is in the outgoing document and `replacement_len` is the byte length
/// the controller inserted in its place. An anchor inside removed text lands on
/// the edit start; an anchor after it moves by the byte delta.
pub(crate) fn map_anchor_through_edit(
    anchor: ScrollAnchor,
    range: &Range<usize>,
    replacement_len: usize,
) -> ScrollAnchor {
    let removed = range.end.saturating_sub(range.start);
    let mut within = anchor.within;
    let source =
        if anchor.source < range.start || (anchor.source == range.start && range.is_empty()) {
            // Content before the anchor, or an insertion exactly at its top: the
            // anchor still describes the same source position.
            anchor.source
        } else if anchor.source == range.start {
            // A deletion/replacement starts at the anchor line. Show the new line
            // from its top instead of preserving a pixel offset into a row that no
            // longer exists.
            within = 0.0;
            range.start
        } else if anchor.source >= range.end {
            let delta = replacement_len as isize - removed as isize;
            (anchor.source as isize + delta).max(0) as usize
        } else {
            within = 0.0;
            range.start
        };
    ScrollAnchor { source, within }
}
/// Resolve an anchor against a layout to a `content-y` target.
///
/// The source offset makes the anchor independent of row indices and of the
/// edit that produced the new layout, so the same anchor survives a mode
/// switch, a rewrap and a structural edit. `row_height` is the same
/// average-height scroll space used by [`listview_row_height`]; the real row
/// tops would put a different row at the viewport top.
pub(crate) fn scroll_target_for_anchor(
    layout: &WysiwygLayout,
    anchor: ScrollAnchor,
    row_height: f32,
) -> Option<f32> {
    if !row_height.is_finite() || row_height <= 0.5 || layout.rows.is_empty() {
        return None;
    }
    let visual = layout.visual_for_offset(anchor.source);
    Some((row_height * visual as f32 + anchor.within).max(0.0))
}
pub(crate) fn restore_scroll_anchor(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor) {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let row_height = listview_row_height(ui, layout);
    let Some(target) = scroll_target_for_anchor(layout, anchor, row_height) else {
        return;
    };
    if target <= 0.5 {
        ui.invoke_reset_wysiwyg_scroll();
    } else {
        ui.invoke_scroll_wysiwyg_to(target);
    }
}
/// Correct the estimate from [`restore_scroll_anchor`] against the viewport
/// top the layout pass actually produced.
///
/// The average-height target is exact for ordinary text rows, but a heading or
/// image taller than the cached average can make `row_height * visual +
/// within` select the next visual row. Re-reading the top in the same
/// average-height space (see [`viewport_top`]) keeps the anchored row at its
/// relative position without trusting a row report that a `ListView` random
/// seek may have left on an older section.
pub(crate) fn correct_scroll_anchor(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor) {
    let (desired_visual, row_height, actual) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some(actual) = viewport_top(ui, layout) else {
            return;
        };
        (
            layout.visual_for_offset(anchor.source),
            listview_row_height(ui, layout),
            actual,
        )
    };
    let delta = row_height * (desired_visual as f32 - actual.0 as f32) + (anchor.within - actual.1);
    if delta.is_finite() && delta.abs() > 0.5 {
        ui.invoke_scroll_wysiwyg_to((-ui.get_editor_scroll_y() + delta).max(0.0));
    }
}
/// Whether a pointer-click viewport correction is waiting for layout.
pub(crate) fn has_pending_click_anchor(shared: &Shared) -> bool {
    shared.wysiwyg.borrow().pending_click_scroll.is_some()
}

/// Re-apply the pixel scroll offset after a pointer click's active-row wrap
/// settled the ListView content height below the viewport.
pub(crate) fn apply_pending_click_anchor(ui: &AppWindow, shared: &Shared) {
    let pending = shared.wysiwyg.borrow_mut().pending_click_scroll.take();
    let Some((scroll, generation)) = pending else {
        return;
    };
    if !shared.scroll_restore_is_current(generation) {
        return;
    }
    ui.set_wysiwyg_scroll_y(scroll);
}

/// Apply the anchor immediately (before the next paint when possible), then
/// again on the next event-loop turn after Slint has recomputed
/// `content-height`. The generation guards against a newer rewrite/load.
pub(crate) fn schedule_scroll_restore(
    ui: &AppWindow,
    shared: &Shared,
    anchor: ScrollAnchor,
    generation: u64,
) {
    restore_scroll_anchor(ui, shared, anchor);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if !shared.scroll_restore_is_current(generation) {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        restore_scroll_anchor(&ui, &shared, anchor);
        correct_scroll_anchor(&ui, &shared, anchor);
    });
}
/// Restore the viewport anchor after an edit, then run the caret visibility
/// pass with the `content-height` Slint has recomputed for the new model.
pub(crate) fn schedule_scroll_caret_sync(
    ui: &AppWindow,
    shared: &Shared,
    anchor: ScrollAnchor,
    generation: u64,
) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if !shared.scroll_restore_is_current(generation) {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        restore_scroll_anchor(&ui, &shared, anchor);
        correct_scroll_anchor(&ui, &shared, anchor);
        sync_caret(&ui, &shared);
    });
}
/// Font scale and measured advances for Wysiwyg geometry.
///
/// The settings font size is relative to the 14 px design baseline
/// ([`app_settings::DESIGN_FONT_SIZE`]), which is independent of the default
/// setting. The advances are supplied by the hidden Slint measurement texts;
/// before the first layout pass (or when measurement fails)
/// `FontMetrics::default` keeps the calibrated monospace design values.
pub(crate) fn layout_metrics(shared: &Shared) -> (f32, FontMetrics) {
    let settings = shared.settings.borrow();
    (
        layout_scale(settings.editor.font_size),
        shared.font_metrics.get(),
    )
}
/// Scale layout geometry from the 14 px design baseline to `size`.
pub(crate) fn layout_scale(size: f32) -> f32 {
    size.max(1.0) / app_settings::DESIGN_FONT_SIZE
}
/// Average row height used by the Slint `ListView` anchor.
///
/// `ListView` does not lay rows out at `WysiwygLayout::Row::top`; it anchors
/// the viewport at an offset estimated from the average height of the rows it
/// currently has instantiated, and reports a matching `content-height`
/// (`cached_average * row_count`). Caret geometry and outline jumps must use
/// the same virtual coordinate space, otherwise `content-y` and `caret-y`
/// describe different scroll positions and the hidden IME input can end up
/// outside the clipped pane (which makes Slint drop keyboard focus).
pub(crate) fn listview_row_height(ui: &AppWindow, layout: &WysiwygLayout) -> f32 {
    average_row_height(
        ui.get_editor_content_height(),
        ui.get_editor_estimate_rows(),
        ui.get_wysiwyg_rows().row_count(),
        layout.total_height,
        layout.visual_line_count(),
    )
}
/// Average row height for a `ListView` `content-height` observation.
///
/// `rows_at_estimate` is the model length that measurement was taken with
/// (`editor-estimate-rows`), which is **not** always the current model length:
/// `ListView` keeps its cached average across a row-model reset, so after a
/// rewrap or an active-row wrap change `content-height` still describes the
/// old row count until the next layout pass. Dividing by the current count in
/// that window reports an average scaled by the wrap ratio; an anchor restored
/// with it lands whole screens away from the reading position.
///
/// `content-height` includes the UI-only tail rows, so the divisor is the
/// model length rather than the document line count; otherwise outline jumps
/// and the IME anchor drift once the viewport reserves scroll-past-end space.
pub(crate) fn average_row_height(
    content_height: f32,
    rows_at_estimate: i32,
    model_rows: usize,
    layout_total: f32,
    real_rows: usize,
) -> f32 {
    if real_rows == 0 {
        return 0.0;
    }
    let measured_rows = match usize::try_from(rows_at_estimate) {
        Ok(rows) if rows > 0 => rows,
        // The first layout pass has not reported an estimate yet.
        _ => model_rows.max(real_rows),
    };
    let average = if content_height > 1.0 {
        content_height / measured_rows as f32
    } else {
        layout_total / real_rows as f32
    };
    average.max(1.0)
}
/// Publish layout geometry consumed by the overlay scrollbar.
///
/// `wysiwyg-content-width` drives the horizontal scroll range, while
/// `editor-scroll-content-height` is the stable row-model height used for the
/// vertical thumb length. Both follow layout edits, never the scroll position.
pub(crate) fn publish_layout_geometry(ui: &AppWindow, shared: &Shared, content_width: f32) {
    ui.set_wysiwyg_content_width(content_width);
    publish_scroll_content_height(ui, shared);
}
/// Publish the stable row-model height used by the overlay scrollbar.
///
/// `ListView::content-height` is recomputed from the visible rows and changes
/// as the viewport moves over headings, images or the shorter tail rows. The
/// thumb length must not follow that estimate, otherwise dragging the bar to
/// the bottom resizes the thumb under the pointer.
pub(crate) fn publish_scroll_content_height(ui: &AppWindow, shared: &Shared) {
    let height = shared.wysiwyg.borrow().rows_model.total_height();
    ui.set_editor_scroll_content_height(height);
}
/// Recompute the UI-only scroll-past-end padding from the current viewport.
///
/// Called after viewport height changes and after layout edits that may have
/// made a short document scrollable (or vice versa). The document layout is
/// never modified; only the lazy row model gains/removes trailing blank rows.
pub(crate) fn update_tail_padding(ui: &AppWindow, shared: &Shared) {
    let padding = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        tail_padding_for(ui, layout)
    };
    shared.wysiwyg.borrow().rows_model.set_tail_padding(padding);
    publish_scroll_content_height(ui, shared);
}
/// Scroll offset that brings `row` near the top with at most `context` pixels
/// of preceding rows, in the `ListView` virtual coordinate space.
///
/// The anchor row is chosen from the real row heights so the requested
/// context survives the average-height anchor; a fixed `average * row` target
/// drifts whenever the viewport mixes headings and body text.
pub(crate) fn scroll_top_for_row(
    ui: &AppWindow,
    layout: &WysiwygLayout,
    row: usize,
    context: f32,
) -> f32 {
    if layout.rows.is_empty() {
        return 0.0;
    }
    let visual = layout.visual_for_row(row.min(layout.rows.len() - 1));
    scroll_top_for_visual(ui, layout, visual, context)
}
/// Like [`scroll_top_for_row`], but anchored at a flat visual line. Search
/// matches can sit deep inside one wrapped paragraph; anchoring the paragraph
/// start would leave the match below the viewport.
pub(crate) fn scroll_top_for_visual(
    ui: &AppWindow,
    layout: &WysiwygLayout,
    visual: usize,
    context: f32,
) -> f32 {
    if layout.rows.is_empty() {
        return 0.0;
    }
    let visual = visual.min(layout.visual_line_count().saturating_sub(1));
    let anchor = layout.anchor_visual_for_context(visual, context);
    (listview_row_height(ui, layout) * anchor as f32).max(0.0)
}
/// Horizontal scroll offset (positive pixels from the left) that brings the
/// match range into view when word wrap is off. Returns `None` when the whole
/// match already fits the current horizontal viewport or the row fits.
pub(crate) fn horizontal_scroll_for_offset(
    ui: &AppWindow,
    shared: &Shared,
    range: &Range<usize>,
) -> Option<f32> {
    let controller = shared.tabs.borrow();
    let cursor = controller.cursor();
    let selection = controller.selection();
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    if layout.rows.is_empty() {
        return None;
    }
    let caret = layout.caret_position(cursor)?;
    let row_index = layout.row_for_offset(range.start);
    let row = layout.row(row_index);
    let row_start = row.source_start();
    let row_end = row.source_end();
    let local = range.start.clamp(row_start, row_end) - row_start;
    let local_end = range.end.clamp(range.start, row_end) - row_start;
    let visible =
        visible_markers_for_row(layout, row, row_index, caret.row, caret.local, &selection);
    let line = row.line_for_local(local);
    let start_x = row.x_at_local_in_line_visible(local, line, &visible);
    let end_x = row.x_at_local_in_line_visible(local_end, line, &visible);
    let viewport = ui.get_wysiwyg_viewport_width().max(1.0);
    let content_x = ui.get_wysiwyg_scroll_x();
    let fits_at_left = start_x >= -0.01 && end_x <= viewport + 0.01;
    if fits_at_left {
        return (content_x.abs() > 0.5).then_some(0.0);
    }
    if start_x + content_x >= -0.01 && end_x + content_x <= viewport + 0.01 {
        return None;
    }
    let block_left = layout.block_left();
    let desired = (start_x - block_left).max(0.0);
    let content = ui.get_wysiwyg_content_width().max(viewport);
    let max_scroll = (content - viewport).max(0.0);
    Some(desired.min(max_scroll))
}

/// Reset per-table horizontal offsets when the active document changes.
///
/// Offsets are keyed by table ordinal inside one document. Keeping them
/// across a tab switch would make a different document inherit an unrelated
/// table position.
pub(crate) fn reset_table_scroll_offsets(ui: &AppWindow) {
    ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(Vec::<f32>::new())));
}
/// Clamp preserved per-table offsets to the new layout and extend the vector
/// for tables added since the previous snapshot.
///
/// Offsets are matched by the table's source start rather than its ordinal.
/// Inserting or deleting an earlier table therefore resets only the affected
/// table instead of shifting one table's pan position onto a different table.
pub(crate) fn table_scroll_offsets_for_layout(
    ui: &AppWindow,
    previous_layout: Option<&WysiwygLayout>,
    layout: &WysiwygLayout,
) -> Vec<f32> {
    let previous_offsets = ui.get_table_scroll_offsets();
    let mut offsets_by_table = HashMap::new();
    if let Some(previous) = previous_layout {
        for row in &previous.rows {
            let Some(info) = row.table.as_ref() else {
                continue;
            };
            offsets_by_table
                .entry(row.source_start())
                .or_insert_with(|| previous_offsets.row_data(info.table_index).unwrap_or(0.0));
        }
    }

    let mut offsets = vec![0.0; layout.table_count()];
    let mut initialized = vec![false; layout.table_count()];
    for row in &layout.rows {
        let Some(info) = row.table.as_ref() else {
            continue;
        };
        let index = info.table_index;
        if index >= offsets.len() || initialized[index] {
            continue;
        }
        initialized[index] = true;
        let limit = layout.table_scroll_limit(&row);
        let current = offsets_by_table
            .get(&row.source_start())
            .copied()
            .unwrap_or(0.0);
        offsets[index] = if current.is_finite() {
            current.clamp(0.0, limit)
        } else {
            0.0
        };
    }
    offsets
}
/// Keep the caret inside the visible slice of a table.
///
/// The bar belongs to the table, so moving to an off-screen cell should pan
/// that table instead of creating a document-wide horizontal scroll. The
/// margin keeps a whole character visible next to the viewport edges.
pub(crate) fn table_scroll_after_caret(
    current: f32,
    caret_relative: f32,
    visible_width: f32,
    total_width: f32,
) -> f32 {
    if !visible_width.is_finite() || !total_width.is_finite() {
        return 0.0;
    }
    let limit = (total_width - visible_width).max(0.0);
    if limit <= 0.0 || !caret_relative.is_finite() {
        return 0.0;
    }
    let current = if current.is_finite() {
        current.clamp(0.0, limit)
    } else {
        0.0
    };
    let margin = 12.0f32.min(visible_width * 0.25);
    let next = if caret_relative < current + margin {
        caret_relative - margin
    } else if caret_relative > current + visible_width - margin {
        caret_relative - visible_width + margin
    } else {
        current
    };
    next.clamp(0.0, limit)
}
/// Apply the caret-reveal rule to the model backing the table scrollbars.
pub(crate) fn reveal_table_caret(
    ui: &AppWindow,
    table_index: usize,
    caret_relative: f32,
    visible_width: f32,
    total_width: f32,
) {
    let offsets = ui.get_table_scroll_offsets();
    let Some(current) = offsets.row_data(table_index) else {
        return;
    };
    let next = table_scroll_after_caret(current, caret_relative, visible_width, total_width);
    if (next - current).abs() > 0.01 {
        offsets.set_row_data(table_index, next);
    }
}
/// Vertical height of the painted caret for one row.
///
/// The caret covers the measured font box (ascent plus descent) instead of a
/// font-independent fraction, so switching fonts or hitting a different
/// fallback face on another platform cannot leave the caret shorter or taller
/// than the glyphs. [`FontMetrics::caret_box`] owns the floor/ceiling and is
/// also used for the row height and the text top offset.
pub(crate) fn caret_height_for_row(row: &LayoutRow) -> f32 {
    row.metrics().caret_box() * row.font_size
}
/// Distance from the row top to the text flow origin.
///
/// Slint top-aligns the line box at the text flow origin, so placing the
/// font's ascent/descent box at the vertical center of the row keeps the
/// glyphs and the caret (which is centered in the same row) on one axis.
pub(crate) fn text_top_for_row(row: &LayoutRow) -> f32 {
    ((row.line_height - caret_height_for_row(row)) * 0.5).max(0.0)
}
/// Slint measurement inputs for the current caret.
///
/// Non-table rows measure the visual-line prefix. Table cells measure the raw
/// cell prefix and the full cell text so Slint can place the caret at the same
/// glyph edge the cell paints, including center/right column alignment.
pub(crate) struct CaretMeasure {
    pub(crate) spans: Vec<RichSpan>,
    pub(crate) start: f32,
    pub(crate) font_size: f32,
    pub(crate) heading: bool,
    pub(crate) enabled: bool,
    pub(crate) table_cell: bool,
    pub(crate) cell_spans: Vec<RichSpan>,
    pub(crate) cell_width: f32,
    pub(crate) cell_alignment: i32,
}
impl CaretMeasure {
    pub(crate) fn disabled(font_size: f32) -> Self {
        Self {
            spans: Vec::new(),
            start: 0.0,
            font_size,
            heading: false,
            enabled: false,
            table_cell: false,
            cell_spans: Vec::new(),
            cell_width: 0.0,
            cell_alignment: 0,
        }
    }
}
/// Snap a collapsed caret out of table chrome before painting it.
///
/// Keyboard motions and pointer hit tests snap themselves, but a caret
/// restored from a session or a structural table edit that places the caret
/// on a line boundary can still land on table chrome, where no caret is
/// painted and typing is rejected. Only a collapsed caret is normalized: a
/// selection keeps its source endpoints so select-all and explicit selections
/// still cover the table's pipes.
pub(crate) fn snap_collapsed_table_caret(shared: &Shared) {
    let (cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (controller.cursor(), controller.anchor())
    };
    if cursor != anchor {
        return;
    }
    let snapped = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        layout.snap_table_caret(cursor)
    };
    if snapped != cursor {
        shared.tabs.borrow_mut().update_cursor(snapped, snapped);
    }
}
/// Visual tail row hit by a viewport-space y coordinate, if any.
pub(crate) fn tail_row_for_viewport_y(
    layout: &WysiwygLayout,
    first_visual: usize,
    first_offset: f32,
    y: f32,
) -> Option<usize> {
    let visual = layout.visual_at_viewport_y(first_visual, first_offset, y)?;
    (visual >= layout.visual_line_count()).then_some(layout.visual_line_count())
}
