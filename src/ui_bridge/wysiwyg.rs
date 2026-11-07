//! W1 rich-text bridge: Markdown source -> Slint rows -> controller edits.
//!
//! The controller remains the single source of truth. This module only turns
//! the current document into row DTOs, maps pointer/caret/selection geometry,
//! and funnels every edit through `EditorController::replace_source_range` so
//! Wysiwyg and Source share one history and one save path.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, Timer, VecModel};
use unicode_segmentation::UnicodeSegmentation;

use chainnote::app::editor_controller::ViewMode;
use chainnote::app::settings as app_settings;
use chainnote::core::markdown;
use chainnote::core::wysiwyg::{
    self, CaretMotion, FontMetrics, InlineStyle, LayoutEdit, Row as LayoutRow, RowKind,
    WysiwygLayout,
};

use crate::{AppWindow, RichRow, RichSpan, RichStrike};

use super::Shared;

/// Layout/selection/caret shared with the lazy Slint row model.
#[derive(Default)]
struct RowModelData {
    layout: Option<Rc<WysiwygLayout>>,
    selection: Range<usize>,
    caret: (usize, usize),
}

/// Lazy `Model` for Wysiwyg rows.
///
/// A 10 MB document can contain 500k+ rows. Materializing every `RichRow`
/// (with three nested span models) would dominate the memory budget, so the
/// model builds a row only when Slint's `ListView` asks for it. Changes notify
/// just the affected rows.
pub(crate) struct WysiwygRowsModel {
    data: Rc<RefCell<RowModelData>>,
    notify: ModelNotify,
    #[cfg(test)]
    resets: std::cell::Cell<usize>,
    #[cfg(test)]
    added: std::cell::Cell<usize>,
    #[cfg(test)]
    removed: std::cell::Cell<usize>,
    #[cfg(test)]
    changed: std::cell::Cell<usize>,
}

impl WysiwygRowsModel {
    fn new(data: Rc<RefCell<RowModelData>>) -> Self {
        Self {
            data,
            notify: ModelNotify::default(),
            #[cfg(test)]
            resets: std::cell::Cell::new(0),
            #[cfg(test)]
            added: std::cell::Cell::new(0),
            #[cfg(test)]
            removed: std::cell::Cell::new(0),
            #[cfg(test)]
            changed: std::cell::Cell::new(0),
        }
    }

    fn reset(&self, layout: Rc<WysiwygLayout>, selection: Range<usize>, caret: (usize, usize)) {
        {
            let mut data = self.data.borrow_mut();
            data.layout = Some(layout);
            data.selection = selection;
            data.caret = caret;
        }
        #[cfg(test)]
        self.resets.set(self.resets.get() + 1);
        self.notify.reset();
    }

    /// Drop the model's layout reference so the shared `Rc` can be mutated in
    /// place for a resize rewrap. The caller must reset the model synchronously
    /// before the next UI pass.
    fn detach_layout(&self) {
        self.data.borrow_mut().layout = None;
    }

    /// Install a layout after an in-place edit without resetting the model.
    fn update_layout(&self, layout: Rc<WysiwygLayout>) {
        self.data.borrow_mut().layout = Some(layout);
    }

    /// Notify only the rows affected by an in-place local edit.
    ///
    /// The layout must already be installed in the model. Structural
    /// notifications happen first so Slint's repeater sees the new visual-line
    /// count before individual rows are refreshed.
    fn notify_local_edit(
        &self,
        edit: LayoutEdit,
        old_selection_rows: &[usize],
        old_caret_row: Option<usize>,
        selection: Range<usize>,
        caret: (usize, usize),
    ) {
        {
            let mut data = self.data.borrow_mut();
            data.selection = selection.clone();
            data.caret = caret;
        }

        if edit.new_visual_count > edit.old_visual_count {
            #[cfg(test)]
            self.added
                .set(self.added.get() + edit.new_visual_count - edit.old_visual_count);
            self.notify.row_added(
                edit.visual + edit.old_visual_count,
                edit.new_visual_count - edit.old_visual_count,
            );
        } else if edit.new_visual_count < edit.old_visual_count {
            #[cfg(test)]
            self.removed
                .set(self.removed.get() + edit.old_visual_count - edit.new_visual_count);
            self.notify.row_removed(
                edit.visual + edit.new_visual_count,
                edit.old_visual_count - edit.new_visual_count,
            );
        }

        let row_count = self.row_count();
        let visual_delta = edit.visual_delta();
        let map_old_row = |old: usize| -> Option<usize> {
            if old < edit.visual {
                Some(old)
            } else if old < edit.visual + edit.old_visual_count {
                None
            } else {
                let mapped = old as isize + visual_delta;
                (mapped >= 0).then_some(mapped as usize)
            }
        };

        let mut changed: Vec<usize> = (edit.visual..edit.visual + edit.new_visual_count).collect();
        changed.extend(
            old_selection_rows
                .iter()
                .filter_map(|row| map_old_row(*row)),
        );
        changed.extend(old_caret_row.and_then(map_old_row));
        {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                if let Some(rows) = layout.selection_visual_range(&selection) {
                    changed.extend(*rows.start()..=*rows.end());
                }
                if let Some(info) = layout.rows.get(caret.0) {
                    changed.push(info.visual_start + info.line_for_local(caret.1));
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Update selection/caret and notify the rows whose geometry changed.
    fn update(&self, selection: Range<usize>, caret: (usize, usize), extra_rows: &[usize]) {
        let (old_selection, old_caret, row_count) = {
            let mut data = self.data.borrow_mut();
            let old = (data.selection.clone(), data.caret);
            data.selection = selection.clone();
            data.caret = caret;
            let row_count = data
                .layout
                .as_ref()
                .map_or(0, |layout| layout.visual_line_count());
            (old.0, old.1, row_count)
        };

        let mut changed = Vec::new();
        {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                for (row, local) in [old_caret, caret] {
                    if let Some(info) = layout.rows.get(row) {
                        changed.push(info.visual_start + info.line_for_local(local));
                    }
                }
                if old_selection != selection {
                    if let Some(lines) = layout.selection_visual_range(&old_selection) {
                        changed.extend(lines);
                    }
                    if let Some(lines) = layout.selection_visual_range(&selection) {
                        changed.extend(lines);
                    }
                }
            }
        }
        changed.extend_from_slice(extra_rows);
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                self.notify.row_changed(row);
            }
        }
    }
}

impl Model for WysiwygRowsModel {
    type Data = RichRow;

    fn row_count(&self) -> usize {
        self.data
            .borrow()
            .layout
            .as_ref()
            .map_or(0, |layout| layout.visual_line_count())
    }

    fn row_data(&self, visual: usize) -> Option<Self::Data> {
        let data = self.data.borrow();
        let layout = data.layout.as_ref()?;
        if visual >= layout.visual_line_count() {
            return None;
        }
        let (row, line) = layout.row_for_visual(visual)?;
        Some(build_row(
            layout,
            row,
            line,
            &data.selection,
            data.caret.0,
            data.caret.1,
        ))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

/// Top-of-viewport anchor captured before a rewrap.
///
/// Rewrap resets the Slint row model and `sync_caret` may scroll the caret
/// back into view; restoring the source line at the old viewport top keeps a
/// mouse-wheel/session scroll position stable across width changes.
#[derive(Clone, Copy)]
struct ScrollAnchor {
    row: usize,
    local: usize,
    within: f32,
}

/// Slint-side state for the rich editor.
pub(crate) struct WysiwygState {
    pub(crate) layout: Option<Rc<WysiwygLayout>>,
    pub(crate) rows_model: Rc<WysiwygRowsModel>,
    pub(crate) dragging: bool,
}

impl WysiwygState {
    pub(crate) fn new() -> Self {
        let data = Rc::new(RefCell::new(RowModelData::default()));
        Self {
            layout: None,
            rows_model: Rc::new(WysiwygRowsModel::new(data)),
            dragging: false,
        }
    }
}

/// Rebuild the layout and all row DTOs from the controller document.
pub(crate) fn rebuild(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, false);
}

/// Rebuild after an edit and keep the current viewport top stable.
///
/// Every edit resets the lazy `ListView` model. Slint recalculates its
/// `content-height` from the instantiated rows, so a changed wrapped line can
/// move `content-y` and make the text jump under the caret. Capturing the top
/// pixel before the reset and restoring it after the next layout pass keeps
/// typing (including CJK/IME commits) visually anchored.
fn rebuild_preserving_scroll(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, true);
}

fn rebuild_inner(ui: &AppWindow, shared: &Shared, preserve_scroll: bool) {
    let started = Instant::now();
    let scroll_before = if preserve_scroll {
        ui.get_editor_scroll_y()
    } else {
        0.0
    };
    let scroll_generation = shared.wysiwyg_scroll_generation.get().wrapping_add(1);
    shared.wysiwyg_scroll_generation.set(scroll_generation);
    let (source, selection, cursor, mode) = {
        let controller = shared.tabs.borrow();
        (
            controller.document().text().to_owned(),
            controller.selection(),
            controller.cursor(),
            controller.view_mode(),
        )
    };
    let doc = markdown::parse(&source);
    ui.set_link_hover_row(-1);
    let (font_scale, metrics) = layout_metrics(shared);
    let wrap_width = current_wrap_width(ui, shared);
    let layout = Rc::new(WysiwygLayout::build_owned_with_font_wrap(
        &source, doc, font_scale, metrics, wrap_width,
    ));
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    let scroll_anchor = if scroll_before.is_finite() && scroll_before < -0.5 {
        scroll_anchor_at_content_y(&layout, -scroll_before)
    } else {
        None
    };
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state
            .rows_model
            .reset(layout.clone(), selection.clone(), (caret_row, caret_local));
        state.layout = Some(layout);
    }

    let content_width = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .map_or(0.0, |layout| {
            if layout.wrap_width().is_some() {
                0.0
            } else {
                layout.content_width
            }
        });
    ui.set_wysiwyg_content_width(content_width);
    ui.set_source_mode(mode == ViewMode::Source);
    if let Some(anchor) = scroll_anchor {
        // Keep the synchronous caret sync from scrolling with a stale
        // `content-height`; the deferred pass runs after the new layout.
        ui.set_suppress_caret_scroll(true);
        sync_caret(ui, shared);
        restore_scroll_anchor(ui, shared, anchor);
        ui.set_suppress_caret_scroll(false);
        schedule_scroll_caret_sync(ui, shared, anchor, scroll_generation);
    } else {
        sync_caret(ui, shared);
    }
    super::refresh_ui_status(ui, shared);
    if std::env::var_os("CHAINNOTE_WYSIWYG_TRACE").is_some() {
        use std::io::Write as _;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/wysiwyg-w1-perf.log")
        {
            let rows = shared
                .wysiwyg
                .borrow()
                .layout
                .as_ref()
                .map_or(0, |layout| layout.row_count());
            let _ = writeln!(
                log,
                "rebuild_ms={:.3} bytes={} rows={} caret_row={} caret_local={}",
                started.elapsed().as_secs_f64() * 1000.0,
                source.len(),
                rows,
                caret_row,
                caret_local
            );
        }
    }
}

/// Rebuild rows after an edit/history change and return focus to the rich
/// editor. Source mode never calls this path.
pub(crate) fn after_document_change(ui: &AppWindow, shared: &Shared) {
    rebuild_preserving_scroll(ui, shared);
    super::schedule_document_meta(ui, shared);
    super::schedule_recovery(ui, shared);
    if !ui.get_hidden_focused() {
        ui.invoke_focus_hidden();
    }
}

/// Current soft-wrap width in pixels, or `None` when the setting is off.
///
/// The UI reports the real editor viewport width after its first layout pass;
/// before that the layout stays single-line and is rewrapped as soon as the
/// width arrives.
fn current_wrap_width(ui: &AppWindow, shared: &Shared) -> Option<f32> {
    if !shared.settings.borrow().editor.word_wrap {
        return None;
    }
    let stored = shared.wysiwyg_viewport_width.get();
    if stored.is_finite() && stored > 1.0 {
        return Some(stored);
    }
    let measured = ui.get_wysiwyg_viewport_width();
    (measured.is_finite() && measured > 1.0).then_some(measured)
}

fn capture_scroll_anchor(ui: &AppWindow, layout: &WysiwygLayout) -> Option<ScrollAnchor> {
    let scroll = ui.get_editor_scroll_y();
    if !scroll.is_finite() || scroll > -0.5 {
        return None;
    }
    scroll_anchor_at_content_y(layout, -scroll)
}

/// Anchor the source position currently painted at `top`.
fn scroll_anchor_at_content_y(layout: &WysiwygLayout, top: f32) -> Option<ScrollAnchor> {
    if !top.is_finite() || top < 0.5 {
        return None;
    }
    let (row, line) = layout.visual_at_content_y(top)?;
    let info = &layout.rows[row];
    let visual_line = info.visual_line(line);
    let line_top = layout.visual_top(row, line);
    Some(ScrollAnchor {
        row,
        local: visual_line.start,
        within: (top - line_top).clamp(0.0, info.line_height),
    })
}

fn restore_scroll_anchor(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor) {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let Some(info) = layout.rows.get(anchor.row) else {
        return;
    };
    let line = info.line_for_local(anchor.local.min(info.text.len()));
    let target = (layout.visual_top(anchor.row, line) + anchor.within).max(0.0);
    if target <= 0.5 {
        ui.invoke_reset_wysiwyg_scroll();
    } else {
        ui.invoke_scroll_wysiwyg_to(target);
    }
}

/// Apply the anchor immediately (before the next paint when possible), then
/// again on the next event-loop turn after Slint has recomputed
/// `content-height`. The generation guards against a newer rewrite/load.
fn schedule_scroll_restore(ui: &AppWindow, shared: &Shared, anchor: ScrollAnchor, generation: u64) {
    restore_scroll_anchor(ui, shared, anchor);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if shared.wysiwyg_scroll_generation.get() != generation {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
            return;
        }
        restore_scroll_anchor(&ui, &shared, anchor);
    });
}

/// Restore the viewport anchor after an edit, then run the caret visibility
/// pass with the `content-height` Slint has recomputed for the new model.
fn schedule_scroll_caret_sync(
    ui: &AppWindow,
    shared: &Shared,
    anchor: ScrollAnchor,
    generation: u64,
) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if shared.wysiwyg_scroll_generation.get() != generation {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
            return;
        }
        restore_scroll_anchor(&ui, &shared, anchor);
        sync_caret(&ui, &shared);
    });
}

/// Rewrap the existing layout for a new viewport width without re-parsing
/// Markdown. Used by the debounced resize path and by the word-wrap setting.
pub(crate) fn rewrap(ui: &AppWindow, shared: &Shared, wrap_width: Option<f32>) {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let Some(current) = state.layout.as_ref() else {
        return;
    };
    let normalized = wrap_width.filter(|width| width.is_finite() && *width > 1.0);
    let same = match (current.wrap_width(), normalized) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() <= 0.5,
        _ => false,
    };
    if same {
        return;
    }
    let anchor = capture_scroll_anchor(ui, current);
    let scroll_generation = shared.wysiwyg_scroll_generation.get().wrapping_add(1);
    shared.wysiwyg_scroll_generation.set(scroll_generation);
    let Some(mut layout) = state.layout.take() else {
        return;
    };
    state.rows_model.detach_layout();
    let changed = Rc::make_mut(&mut layout).rewrap(normalized);
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    state
        .rows_model
        .reset(layout.clone(), selection, (caret_row, caret_local));
    let content_width = if layout.wrap_width().is_some() {
        0.0
    } else {
        layout.content_width
    };
    state.layout = Some(layout);
    drop(state);
    ui.set_wysiwyg_content_width(content_width);
    if changed {
        sync_caret(ui, shared);
        super::refresh_outline_active(ui, shared);
    }
    if let Some(anchor) = anchor {
        schedule_scroll_restore(ui, shared, anchor, scroll_generation);
    }
}

/// Re-apply the current wrap setting/width (settings toggle or mode entry).
pub(crate) fn rewrap_current(ui: &AppWindow, shared: &Shared) {
    let width = current_wrap_width(ui, shared);
    rewrap(ui, shared, width);
}

/// Font scale and measured advances for Wysiwyg geometry.
///
/// The settings font size is relative to the 14 px design baseline. The
/// advances are supplied by the hidden Slint measurement texts; before the
/// first layout pass (or when measurement fails) `FontMetrics::default`
/// keeps the calibrated monospace design values.
fn layout_metrics(shared: &Shared) -> (f32, FontMetrics) {
    let settings = shared.settings.borrow();
    let size = settings.editor.font_size.max(1.0);
    let scale = size / app_settings::DEFAULT_FONT_SIZE;
    (scale, shared.font_metrics.get())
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
fn listview_row_height(ui: &AppWindow, layout: &WysiwygLayout) -> f32 {
    let row_count = layout.visual_line_count();
    if row_count == 0 {
        return 0.0;
    }
    let content_height = ui.get_editor_content_height();
    let average = if content_height > 1.0 {
        content_height / row_count as f32
    } else {
        layout.total_height / row_count as f32
    };
    average.max(1.0)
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
    let anchor = layout.anchor_visual_for_context(visual, context);
    (listview_row_height(ui, layout) * anchor as f32).max(0.0)
}

/// Update the visible caret and the hidden IME input for the current line.
pub(crate) fn sync_caret(ui: &AppWindow, shared: &Shared) {
    let (cursor, anchor, mode, selection) = {
        let controller = shared.tabs.borrow();
        (
            controller.cursor(),
            controller.anchor(),
            controller.view_mode(),
            controller.selection(),
        )
    };
    if mode == ViewMode::Source {
        return;
    }

    let (
        visual,
        caret_x,
        caret_y,
        caret_row_top,
        caret_height,
        line_text,
        line_cursor,
        line_anchor,
        local_cursor,
        readonly,
        offset,
        width,
        height,
        font_size,
        caret_row,
    ) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        if layout.rows.is_empty() {
            return;
        }
        let Some(position) = layout.caret_position(cursor) else {
            return;
        };
        let caret_row = position.row;
        let row = &layout.rows[caret_row];
        let line = position.line;
        let visual_line = row.visual_line(line);
        let local_cursor = position.local;
        let local_anchor = anchor.clamp(row.source_start, row.source_end) - row.source_start;
        let line_text = row
            .text
            .get(visual_line.start..visual_line.end)
            .unwrap_or_default()
            .to_owned();
        let line_cursor = local_cursor.saturating_sub(visual_line.start);
        let line_anchor = local_anchor
            .clamp(visual_line.start, visual_line.end)
            .saturating_sub(visual_line.start);
        let visible = wysiwyg::visible_markers_for_caret(row, local_cursor);
        let caret_height = row.font_size * 1.2;
        let caret_x = row.x_at_local_in_line_visible(local_cursor, line, &visible);
        // Keep `caret-y` in the same virtual space as `ListView.content-y`.
        // Each visual line is its own ListView row, so the visual index is the
        // row anchor and the line offset is zero.
        let visual = row.visual_start + line;
        let caret_row_top = listview_row_height(ui, layout) * visual as f32;
        let caret_y = caret_row_top + (row.line_height - caret_height) * 0.5;
        (
            visual,
            caret_x,
            caret_y,
            caret_row_top,
            caret_height,
            line_text,
            line_cursor,
            line_anchor,
            local_cursor,
            row.readonly,
            row.column_in_line(local_cursor) * row.char_width(),
            row.column_in_line(visual_line.end) * row.char_width() + 240.0,
            row.line_height,
            row.font_size,
            caret_row,
        )
    };

    shared
        .wysiwyg
        .borrow()
        .rows_model
        .update(selection, (caret_row, local_cursor), &[]);

    ui.set_caret_row(visual as i32);
    ui.set_caret_x(caret_x);
    ui.set_caret_y(caret_y);
    ui.set_caret_row_top(caret_row_top);
    ui.set_caret_height(caret_height);
    ui.set_caret_visible(true);
    ui.invoke_ensure_caret_visible(caret_y, caret_height);
    ui.invoke_sync_hidden(
        line_text.as_str().into(),
        line_cursor as i32,
        line_anchor as i32,
        readonly,
        offset,
        width,
        height,
        font_size,
    );
    super::refresh_outline_active(ui, shared);
}

/// Update only the rows whose selection geometry changed.
pub(crate) fn update_selection(shared: &Shared) {
    let (selection, cursor) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    state
        .rows_model
        .update(selection, (caret_row, caret_local), &[]);
}

/// Keyboard commands from the hidden input.
pub(crate) fn handle_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if shared.tabs.borrow().is_closing() || ui.get_unsaved_visible() {
        return true;
    }
    if control {
        if text == "	" {
            super::switch_tab(ui, shared, shift);
            return true;
        }
        let lowered = text.to_lowercase();
        if let Some(style) = super::block_shortcut(&lowered, shift) {
            super::apply_block_style(ui, shared, style);
            return true;
        }
        match lowered.as_str() {
            "," if !shift => {
                super::open_settings(ui, shared);
                return true;
            }
            "z" if shift => {
                redo(ui, shared);
                return true;
            }
            "z" => {
                undo(ui, shared);
                return true;
            }
            "y" => {
                redo(ui, shared);
                return true;
            }
            "a" => {
                let end = shared.tabs.borrow().document().text().len();
                shared.tabs.borrow_mut().update_cursor(end, 0);
                finish_selection(ui, shared);
                return true;
            }
            "c" => {
                copy(ui, shared);
                return true;
            }
            "x" if shift => {
                toggle_format(ui, shared, InlineStyle::Strikethrough);
                return true;
            }
            "x" => {
                cut(ui, shared);
                return true;
            }
            "v" => {
                paste(ui, shared);
                return true;
            }
            "f" => {
                super::open_search(ui, shared, false);
                return true;
            }
            "h" => {
                super::open_search(ui, shared, true);
                return true;
            }
            "s" if shift => {
                super::save_as_current(ui, shared);
                return true;
            }
            "s" => {
                super::save_current(ui, shared);
                return true;
            }
            "o" if shift => {
                super::toggle_outline(ui);
                return true;
            }
            "o" => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Open,
                );
                return true;
            }
            "n" => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::New,
                );
                return true;
            }
            "w" if !shift => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Close,
                );
                return true;
            }
            "q" if !shift => {
                super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Quit,
                );
                return true;
            }
            "e" if shift => {
                super::toggle_mode(ui, shared);
                return true;
            }
            "e" => {
                toggle_format(ui, shared, InlineStyle::Code);
                return true;
            }
            "b" => {
                toggle_format(ui, shared, InlineStyle::Bold);
                return true;
            }
            "i" => {
                toggle_format(ui, shared, InlineStyle::Italic);
                return true;
            }
            "k" => {
                prepare_link_edit(ui, shared);
                return true;
            }
            "`" => {
                toggle_format(ui, shared, InlineStyle::Code);
                return true;
            }
            _ => {}
        }
        // Ctrl+Insert / Shift+Insert are native clipboard aliases. Slint may
        // report either the key name or a private-use code point depending on
        // the platform backend.
        if !shift && (text == "Insert" || text == "\u{F727}") {
            copy(ui, shared);
            return true;
        }
    }
    if shift && !control && (text == "Insert" || text == "\u{F727}") {
        paste(ui, shared);
        return true;
    }
    if control {
        return match text {
            "\u{F702}" => move_or_select(ui, shared, CaretMotion::WordLeft, shift),
            "\u{F703}" => move_or_select(ui, shared, CaretMotion::WordRight, shift),
            "\u{F729}" => move_or_select(ui, shared, CaretMotion::DocStart, shift),
            "\u{F72B}" => move_or_select(ui, shared, CaretMotion::DocEnd, shift),
            _ => false,
        };
    }
    if alt {
        return false;
    }

    match text {
        "\u{8}" => {
            delete_backward(ui, shared);
            true
        }
        "\u{7f}" => {
            delete_forward(ui, shared);
            true
        }
        "\u{a}" => {
            insert_newline(ui, shared);
            true
        }
        "\u{1b}" => {
            let cursor = shared.tabs.borrow().cursor();
            shared.tabs.borrow_mut().update_cursor(cursor, cursor);
            finish_selection(ui, shared);
            true
        }
        "\u{9}" => {
            super::apply_indent(ui, shared, shift);
            true
        }
        "\u{F702}" => move_or_select(ui, shared, CaretMotion::Left, shift),
        "\u{F703}" => move_or_select(ui, shared, CaretMotion::Right, shift),
        "\u{F700}" => move_or_select(ui, shared, CaretMotion::Up, shift),
        "\u{F701}" => move_or_select(ui, shared, CaretMotion::Down, shift),
        "\u{F729}" => move_or_select(ui, shared, CaretMotion::LineStart, shift),
        "\u{F72B}" => move_or_select(ui, shared, CaretMotion::LineEnd, shift),
        "\u{F72C}" => page_move(ui, shared, true, shift),
        "\u{F72D}" => page_move(ui, shared, false, shift),
        _ => {
            if !is_text_input(text) {
                return false;
            }
            if shared.tabs.borrow().selection().is_empty() {
                // Let the hidden native input handle composition/carets.
                false
            } else {
                // Replace a custom cross-line selection with the committed
                // text instead of letting the native line-local input edit
                // only the current line.
                insert_text(ui, shared, text);
                true
            }
        }
    }
}

/// Whether a Slint key event carries committed text rather than a named key.
///
/// Modifier/special keys arrive as control characters (Shift `U+0010`, ShiftR
/// `U+0015`, CapsLock `U+0014`, ...) or the `U+F700..=U+F748` private-use key
/// codes. Replacing a selection with those values inserts a control glyph/tofu
/// box into the document.
fn is_text_input(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|character| {
            !character.is_control() && !matches!(character, '\u{F700}'..='\u{F748}')
        })
}

/// Apply the hidden input's line text to the controller.
pub(crate) fn handle_hidden_edited(ui: &AppWindow, shared: &Shared, text: &str) {
    let (mode, selection, cursor) = {
        let controller = shared.tabs.borrow();
        (
            controller.view_mode(),
            controller.selection(),
            controller.cursor(),
        )
    };
    if mode != ViewMode::Wysiwyg || ui.get_suppress_input() {
        return;
    }

    let (line_start, line_text, readonly) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some(position) = layout.caret_position(cursor) else {
            return;
        };
        let row = &layout.rows[position.row];
        let visual = row.visual_line(position.line);
        (
            row.source_start + visual.start,
            row.text
                .get(visual.start..visual.end)
                .unwrap_or_default()
                .to_owned(),
            row.readonly,
        )
    };
    if readonly {
        sync_caret(ui, shared);
        return;
    }
    if line_text == text {
        sync_caret(ui, shared);
        return;
    }

    if !selection.is_empty() {
        let inserted = wysiwyg::line_diff(&line_text, text)
            .map(|(_, replacement)| replacement)
            .unwrap_or_default();
        let cursor_after = selection.start + inserted.len();
        apply_range(ui, shared, selection, &inserted, cursor_after, cursor_after);
        return;
    }

    let hidden_cursor = ui.get_hidden_cursor().max(0) as usize;
    let hidden_anchor = ui.get_hidden_anchor().max(0) as usize;
    let cursor_after = line_start + clamp_to_char_boundary(text, hidden_cursor);
    let anchor_after = line_start + clamp_to_char_boundary(text, hidden_anchor);
    let Some((local_range, replacement)) = wysiwyg::line_diff(&line_text, text) else {
        sync_caret(ui, shared);
        return;
    };
    let range = line_start + local_range.start..line_start + local_range.end;
    apply_range(ui, shared, range, &replacement, cursor_after, anchor_after);
}

/// Pointer down/click on a row.
pub(crate) fn handle_row_pointer(
    ui: &AppWindow,
    shared: &Shared,
    row: i32,
    x: f32,
    _y: f32,
    shift: bool,
    control: bool,
) {
    let row = row.max(0) as usize;
    let Some((offset, readonly)) = row_offset_at(shared, row, x) else {
        return;
    };

    if control
        && let Some(url) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.link_at(offset))
                .map(str::to_owned)
        }
    {
        let decision = shared.tabs.borrow_mut().request_link(&url);
        match decision {
            chainnote::app::editor_controller::LinkDecision::Confirm => {
                ui.set_link_url(url.as_str().into());
                ui.set_link_visible(true);
                ui.invoke_focus_link();
            }
            chainnote::app::editor_controller::LinkDecision::Rejected => {
                super::refresh_ui_status(ui, shared);
            }
        }
        return;
    }

    let anchor = if shift {
        shared.tabs.borrow().anchor()
    } else {
        offset
    };
    shared.tabs.borrow_mut().update_cursor(offset, anchor);
    if !readonly {
        shared.tabs.borrow_mut().dismiss_error();
    }
    // Read-only rows already show a persistent "只读占位" badge. Do not open
    // the error strip on click: its layout height would shift the whole
    // document while the user is inspecting a table/image/HTML placeholder.
    finish_selection(ui, shared);
    ui.invoke_focus_hidden();
}

/// Toggle the task checkbox of the visual row clicked in the UI.
///
/// Only the first visual line of a task row owns the checkbox. The handler
/// preserves the document caret and funnels the marker edit through the
/// controller so it shares history and the Wysiwyg readonly guard.
pub(crate) fn toggle_task_at_visual(ui: &AppWindow, shared: &Shared, visual: i32) {
    let visual = visual.max(0) as usize;
    let offset = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some((row, line)) = layout.row_for_visual(visual) else {
            return;
        };
        if line != 0 {
            return;
        }
        layout.rows[row].source_start
    };
    let changed = shared.tabs.borrow_mut().toggle_task_at(offset);
    if changed {
        super::after_edit(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_hidden();
}

/// Dragging extends the selection from the existing anchor.
pub(crate) fn handle_row_drag(ui: &AppWindow, shared: &Shared, row: i32, x: f32, y: f32) {
    let row = row.max(0) as usize;
    // The pressed visual row keeps receiving drag events even when the pointer
    // moves over later visual lines, so map the pointer's y offset to the
    // visual line currently under it.
    let target = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .map_or(row, |layout| layout.visual_for_drag(row, y))
    };
    let Some((offset, _)) = row_offset_at(shared, target, x) else {
        return;
    };
    let anchor = shared.tabs.borrow().anchor();
    shared.tabs.borrow_mut().update_cursor(offset, anchor);
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state.dragging = true;
    }
    finish_selection(ui, shared);
}

/// Hovering a link switches the row cursor to a pointer without changing text
/// selection. The hit test uses the same visible-marker geometry as clicking.
pub(crate) fn handle_row_hover(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    let row = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        ui.set_link_hover_row(-1);
        return;
    };
    let is_link = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .and_then(|layout| layout.link_at(offset))
        .is_some();
    ui.set_link_hover_row(if is_link { row as i32 } else { -1 });
}

pub(crate) fn handle_row_hover_exit(ui: &AppWindow, row: i32) {
    if ui.get_link_hover_row() == row {
        ui.set_link_hover_row(-1);
    }
}

pub(crate) fn handle_row_release(shared: &Shared) {
    shared.wysiwyg.borrow_mut().dragging = false;
}

/// Double-click selects one word (grapheme-safe, whitespace-delimited).
pub(crate) fn handle_row_double_click(ui: &AppWindow, shared: &Shared, row: i32, x: f32) {
    let row = row.max(0) as usize;
    let Some((offset, _)) = row_offset_at(shared, row, x) else {
        return;
    };
    let (start, end) = {
        let controller = shared.tabs.borrow();
        word_range(controller.document().text(), offset)
    };
    shared.tabs.borrow_mut().update_cursor(end, start);
    finish_selection(ui, shared);
    ui.invoke_focus_hidden();
}

/// Map a pointer x position on a visual row to a source offset and read-only
/// flag. Clicking, dragging, double-clicking and link hover all share this
/// geometry.
fn row_offset_at(shared: &Shared, visual: usize, x: f32) -> Option<(usize, bool)> {
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref()?;
    let (row, line) = layout.row_for_visual(visual)?;
    let info = &layout.rows[row];
    let tabs = shared.tabs.borrow();
    let cursor = tabs.cursor();
    let position = layout.caret_position(cursor)?;
    let selection = tabs.selection();
    let visible =
        visible_markers_for_row(layout, info, row, position.row, position.local, &selection);
    Some((
        layout.offset_for_line_visible_x(row, line, x, &visible),
        info.readonly,
    ))
}

/// Toolbar/shortcut inline formatting.
pub(crate) fn toggle_format(ui: &AppWindow, shared: &Shared, style: InlineStyle) {
    if !selection_editable(shared) {
        shared
            .tabs
            .borrow_mut()
            .set_error("该块为只读占位；请切换到 Source 模式编辑表格、图片或 HTML。");
        super::refresh_ui_status(ui, shared);
        return;
    }
    let changed = shared.tabs.borrow_mut().toggle_inline_style(style);
    if changed {
        super::after_edit(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
}

/// Prefill and show the link dialog from the current selection/link.
pub(crate) fn prepare_link_edit(ui: &AppWindow, shared: &Shared) {
    let (selection, cursor, source) = {
        let controller = shared.tabs.borrow();
        (
            controller.selection(),
            controller.cursor(),
            controller.document().text().to_owned(),
        )
    };
    let mut text = source.get(selection.clone()).unwrap_or_default().to_owned();
    let mut url = String::new();
    if text.is_empty()
        && let Some(range) = wysiwyg::link_source_range(&source, cursor)
        && let Some(link_source) = source.get(range.clone())
        && let Some(close) = link_source.find("](")
    {
        text = link_source
            .strip_prefix('[')
            .and_then(|rest| rest.get(..close.saturating_sub(1)))
            .unwrap_or_default()
            .to_owned();
        url = link_source
            .get(close + 2..link_source.len().saturating_sub(1))
            .unwrap_or_default()
            .to_owned();
    }
    if url.is_empty()
        && let Some(link) = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| layout.link_at(cursor))
                .map(str::to_owned)
        }
    {
        url = link;
    }
    let insert_placeholder = text.is_empty() && url.is_empty();
    if insert_placeholder {
        text = "链接文字".to_owned();
    }
    ui.set_link_edit_text(text.as_str().into());
    ui.set_link_edit_url(url.as_str().into());
    ui.set_link_edit_visible(true);
    if insert_placeholder {
        ui.invoke_focus_link_text();
    } else {
        ui.invoke_focus_link_edit();
    }
}

/// Apply the link dialog and close it.
pub(crate) fn confirm_link_edit(ui: &AppWindow, shared: &Shared) {
    let text = ui.get_link_edit_text().to_string();
    let url = ui.get_link_edit_url().to_string();
    if !selection_editable(shared) {
        ui.set_link_edit_visible(false);
        shared
            .tabs
            .borrow_mut()
            .set_error("该块为只读占位；请切换到 Source 模式编辑表格、图片或 HTML。");
        super::refresh_ui_status(ui, shared);
        return;
    }
    ui.set_link_edit_visible(false);
    let changed = shared.tabs.borrow_mut().apply_link(&text, &url);
    if changed {
        super::after_edit(ui, shared);
    } else {
        super::refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}

pub(crate) fn cancel_link_edit(ui: &AppWindow) {
    ui.set_link_edit_visible(false);
    ui.invoke_focus_editor();
}

fn selection_editable(shared: &Shared) -> bool {
    let controller = shared.tabs.borrow();
    if controller.view_mode() != ViewMode::Wysiwyg {
        return true;
    }
    let selection = controller.selection();
    let state = shared.wysiwyg.borrow();
    state
        .layout
        .as_ref()
        .is_some_and(|layout| layout.is_editable_range(&selection))
}

fn undo(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow_mut().undo() {
        after_document_change(ui, shared);
    } else {
        super::refresh_ui_status(ui, shared);
    }
}

fn redo(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow_mut().redo() {
        after_document_change(ui, shared);
    } else {
        super::refresh_ui_status(ui, shared);
    }
}

fn move_or_select(ui: &AppWindow, shared: &Shared, motion: CaretMotion, shift: bool) -> bool {
    let (next, anchor) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let cursor = controller.cursor();
        let selection = controller.selection();
        let next = {
            let state = shared.wysiwyg.borrow();
            let Some(layout) = state.layout.as_ref() else {
                return true;
            };
            if !shift {
                collapse_selection(motion, &selection)
                    .unwrap_or_else(|| layout.move_caret(source, cursor, motion))
            } else {
                layout.move_caret(source, cursor, motion)
            }
        };
        let anchor = if shift { controller.anchor() } else { next };
        (next, anchor)
    };
    shared.tabs.borrow_mut().update_cursor(next, anchor);
    finish_selection(ui, shared);
    true
}

/// Target caret for a plain horizontal arrow over a non-empty selection.
///
/// Left collapses to the first selected character and Right to the right of
/// the last one, independently of whether the mouse or Shift+arrow created
/// the selection (and thus of which end currently owns the focus).
fn collapse_selection(motion: CaretMotion, selection: &Range<usize>) -> Option<usize> {
    if selection.is_empty() {
        return None;
    }
    match motion {
        CaretMotion::Left => Some(selection.start),
        CaretMotion::Right => Some(selection.end),
        _ => None,
    }
}

fn page_move(ui: &AppWindow, shared: &Shared, up: bool, shift: bool) -> bool {
    let (cursor, anchor) = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let mut cursor = controller.cursor();
        let motion = if up {
            CaretMotion::Up
        } else {
            CaretMotion::Down
        };
        for _ in 0..12 {
            let next = {
                let state = shared.wysiwyg.borrow();
                state
                    .layout
                    .as_ref()
                    .map_or(cursor, |layout| layout.move_caret(source, cursor, motion))
            };
            if next == cursor {
                break;
            }
            cursor = next;
        }
        let anchor = if shift { controller.anchor() } else { cursor };
        (cursor, anchor)
    };
    shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    finish_selection(ui, shared);
    true
}

fn finish_selection(ui: &AppWindow, shared: &Shared) {
    update_selection(shared);
    sync_caret(ui, shared);
    super::refresh_ui_status(ui, shared);
}

/// Whether the source range touches a WYSIWYG code-block row.
fn layout_touches_code_block(layout: &WysiwygLayout, selection: &Range<usize>) -> bool {
    if selection.is_empty() {
        return layout
            .caret_position(selection.start)
            .is_some_and(|position| layout.rows[position.row].kind == RowKind::CodeBlock);
    }
    let first = layout.row_for_offset(selection.start);
    let last = layout.row_for_offset(selection.end.saturating_sub(1));
    layout.rows[first..=last]
        .iter()
        .any(|row| row.kind == RowKind::CodeBlock)
}

/// Whether the source offset is on a WYSIWYG code-block row.
fn offset_is_code_block(shared: &Shared, offset: usize) -> bool {
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    layout_touches_code_block(layout, &(offset..offset))
}

/// Whether any row touched by the current selection is a code block.
///
/// Block-level list/quote commands must not rewrite fenced or indented code
/// content in Wysiwyg mode.
pub(crate) fn selection_touches_code_block(shared: &Shared) -> bool {
    let selection = shared.tabs.borrow().selection();
    let state = shared.wysiwyg.borrow();
    let Some(layout) = state.layout.as_ref() else {
        return false;
    };
    layout_touches_code_block(layout, &selection)
}

fn delete_backward(ui: &AppWindow, shared: &Shared) {
    let range = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        if selection.is_empty()
            && !offset_is_code_block(shared, cursor)
            && let Some(range) = wysiwyg::list_prefix_removal(source, cursor)
        {
            range
        } else if selection.is_empty() {
            if cursor == 0 {
                return;
            }
            let previous = {
                let state = shared.wysiwyg.borrow();
                state.layout.as_ref().map_or(cursor, |layout| {
                    layout.move_caret(source, cursor, CaretMotion::Left)
                })
            };
            previous..cursor
        } else {
            selection
        }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}

fn delete_forward(ui: &AppWindow, shared: &Shared) {
    let range = {
        let controller = shared.tabs.borrow();
        let source = controller.document().text();
        let selection = controller.selection();
        let cursor = controller.cursor();
        if selection.is_empty() {
            if cursor >= source.len() {
                return;
            }
            let next = {
                let state = shared.wysiwyg.borrow();
                state.layout.as_ref().map_or(cursor, |layout| {
                    layout.move_caret(source, cursor, CaretMotion::Right)
                })
            };
            cursor..next
        } else {
            selection
        }
    };
    let cursor_after = range.start;
    apply_range(ui, shared, range, "", cursor_after, cursor_after);
}

fn insert_text(ui: &AppWindow, shared: &Shared, text: &str) {
    let selection = shared.tabs.borrow().selection();
    let range = if selection.is_empty() {
        let cursor = shared.tabs.borrow().cursor();
        cursor..cursor
    } else {
        selection
    };
    let cursor_after = range.start + text.len();
    apply_range(ui, shared, range, text, cursor_after, cursor_after);
}

fn insert_newline(ui: &AppWindow, shared: &Shared) {
    let code_context = {
        let selection = shared.tabs.borrow().selection();
        if selection.is_empty() {
            offset_is_code_block(shared, selection.start)
        } else {
            selection_touches_code_block(shared)
        }
    };
    let (range, inserted, cursor_after, anchor_after) = {
        let controller = shared.tabs.borrow();
        let selection = controller.selection();
        let cursor = controller.cursor();
        let source = controller.document().text();
        if code_context {
            if selection.is_empty() {
                let inserted = "
"
                .to_owned();
                let after = cursor + inserted.len();
                (cursor..cursor, inserted, after, after)
            } else {
                let inserted = "
"
                .to_owned();
                let after = selection.start + inserted.len();
                (selection, inserted, after, after)
            }
        } else if !selection.is_empty() {
            let inserted = wysiwyg::block_continuation(source, selection.start)
                .unwrap_or_else(|| "\n".to_owned());
            let after = selection.start + inserted.len();
            (selection, inserted, after, after)
        } else if let Some(edit) = wysiwyg::empty_list_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::empty_quote_exit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else if let Some(edit) = wysiwyg::enter_edit(source, cursor) {
            (
                edit.range,
                edit.replacement,
                edit.cursor_after,
                edit.anchor_after,
            )
        } else {
            let inserted = "\n".to_owned();
            let after = cursor + inserted.len();
            (cursor..cursor, inserted, after, after)
        }
    };
    apply_range(ui, shared, range, &inserted, cursor_after, anchor_after);
}

fn apply_range(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement: &str,
    cursor: usize,
    anchor: usize,
) {
    let editable = {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .is_some_and(|layout| layout.is_editable_range(&range))
    };
    if !editable {
        shared
            .tabs
            .borrow_mut()
            .set_error("该块为只读占位；请切换到 Source 模式编辑表格、图片或 HTML。");
        super::refresh_ui_status(ui, shared);
        sync_caret(ui, shared);
        return;
    }

    // Capture the old selection/caret rows before the controller changes the
    // document. The local-edit notification path needs the pre-edit visual
    // indices to clear selection painting on rows that are about to shift.
    let (old_selection_rows, old_caret_row) = {
        let controller = shared.tabs.borrow();
        let old_selection = controller.selection();
        let old_caret = controller.cursor();
        let state = shared.wysiwyg.borrow();
        state.layout.as_ref().map_or((Vec::new(), None), |layout| {
            let selection_rows = layout
                .selection_visual_range(&old_selection)
                .map(|rows| (*rows.start()..=*rows.end()).collect::<Vec<_>>())
                .unwrap_or_default();
            let caret_row = layout
                .caret_position(old_caret)
                .map(|position| layout.rows[position.row].visual_start + position.line);
            (selection_rows, caret_row)
        })
    };

    let applied = shared.tabs.borrow_mut().replace_source_range_applied(
        range.clone(),
        replacement,
        cursor,
        anchor,
    );
    if let Some(applied) = applied {
        shared.tabs.borrow_mut().dismiss_error();
        // Ordered-list renumbering can expand the edit beyond this row; use
        // the controller's actual range/replacement so the local layout path
        // never misses a marker change. Multi-row edits fall back to rebuild.
        if !try_apply_local_edit(
            ui,
            shared,
            &applied.range,
            &applied.replacement,
            &old_selection_rows,
            old_caret_row,
        ) {
            super::after_edit(ui, shared);
        }
    } else {
        sync_caret(ui, shared);
        super::refresh_ui_status(ui, shared);
    }
}

/// Apply a single-row edit without reparsing Markdown or resetting the
/// `ListView` model. Returns `false` when the layout says the edit is
/// structural and must take the full rebuild path.
fn try_apply_local_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: &Range<usize>,
    replacement: &str,
    old_selection_rows: &[usize],
    old_caret_row: Option<usize>,
) -> bool {
    let started = Instant::now();
    let (selection, caret) = {
        let controller = shared.tabs.borrow();
        (controller.selection(), controller.cursor())
    };
    let mut state = shared.wysiwyg.borrow_mut();
    let Some(mut layout) = state.layout.take() else {
        return false;
    };
    state.rows_model.detach_layout();
    let Some(edit) = Rc::make_mut(&mut layout).apply_local_edit(range.clone(), replacement) else {
        state.rows_model.update_layout(layout.clone());
        state.layout = Some(layout);
        return false;
    };

    let caret_position = layout
        .caret_position(caret)
        .map_or((0, 0), |position| (position.row, position.local));
    let content_width = if layout.wrap_width().is_some() {
        0.0
    } else {
        layout.content_width
    };
    state.rows_model.update_layout(layout.clone());
    state.rows_model.notify_local_edit(
        edit,
        old_selection_rows,
        old_caret_row,
        selection,
        caret_position,
    );
    state.layout = Some(layout);
    drop(state);

    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .touch_wysiwyg_readonly_cache();
    ui.set_wysiwyg_content_width(content_width);
    sync_caret(ui, shared);
    super::refresh_ui_status(ui, shared);
    super::schedule_document_meta(ui, shared);
    super::schedule_recovery(ui, shared);
    if !ui.get_hidden_focused() {
        ui.invoke_focus_hidden();
    }
    if std::env::var_os("CHAINNOTE_WYSIWYG_TRACE").is_some() {
        use std::io::Write as _;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/wysiwyg-w1-perf.log")
        {
            let _ = writeln!(
                log,
                "local_edit_ms={:.3} row={} visual_delta={} old_lines={} new_lines={}",
                started.elapsed().as_secs_f64() * 1000.0,
                edit.row,
                edit.visual_delta(),
                edit.old_visual_count,
                edit.new_visual_count,
            );
        }
    }
    true
}

/// Plain text for clipboard/search seeding from the current selection.
///
/// Wysiwyg selections use the painted text (Markdown syntax markers removed)
/// while Source mode keeps the exact source bytes.
pub(crate) fn selected_display_text(shared: &Shared) -> Option<String> {
    let controller = shared.tabs.borrow();
    let selection = controller.selection();
    let source_text = controller.selected_text().map(str::to_owned);
    if controller.view_mode() != ViewMode::Wysiwyg {
        return source_text;
    }
    let state = shared.wysiwyg.borrow();
    match state.layout.as_ref() {
        Some(layout) => {
            let text = layout.visible_text_for_range(controller.document().text(), &selection);
            (!text.is_empty()).then_some(text)
        }
        None => source_text,
    }
}

fn copy(ui: &AppWindow, shared: &Shared) {
    if let Some(text) = selected_display_text(shared)
        && let Ok(mut clipboard) = arboard::Clipboard::new()
    {
        let _ = clipboard.set_text(text);
    }
    sync_caret(ui, shared);
    super::refresh_ui_status(ui, shared);
}

fn cut(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().selection().is_empty() {
        return;
    }
    copy(ui, shared);
    let range = shared.tabs.borrow().selection();
    let cursor = range.start;
    apply_range(ui, shared, range, "", cursor, cursor);
}

fn paste(ui: &AppWindow, shared: &Shared) {
    let text = arboard::Clipboard::new()
        .ok()
        .and_then(|mut clipboard| clipboard.get_text().ok())
        .unwrap_or_default();
    if text.is_empty() {
        sync_caret(ui, shared);
        return;
    }
    insert_text(ui, shared, &text);
}

/// Horizontal segments of strikethrough runs on one visual line.
///
/// Slint's `Text` has no strikethrough property, so the UI paints a 1 px line
/// over each run. Using the same visible-marker geometry as caret/selection
/// keeps the line aligned when the active row reveals `~~` markers.
fn strike_segments_for_line(
    row: &LayoutRow,
    line: usize,
    visible_markers: &[Range<usize>],
) -> Vec<RichStrike> {
    let visual = row.visual_line(line);
    row.spans
        .iter()
        .filter(|span| span.strikethrough && !span.marker)
        .filter_map(|span| {
            let start = span.range.start.max(visual.start);
            let end = span.range.end.min(visual.end);
            if start >= end {
                return None;
            }
            let x1 = row.x_at_local_in_line_visible(start, line, visible_markers);
            let x2 = row.x_at_local_in_line_visible(end, line, visible_markers);
            (x2 > x1).then_some(RichStrike { x1, x2 })
        })
        .collect()
}

/// Decorative quote-bar positions for one row.
///
/// Bars are hidden while the literal `>` prefix is revealed on the active row,
/// otherwise the same quote level would be painted twice.
fn quote_bars_for_row(row: &LayoutRow, visible_markers: &[Range<usize>]) -> Vec<f32> {
    if wysiwyg::quote_prefix_visible(row, visible_markers) {
        Vec::new()
    } else {
        row.quote_bar_positions()
    }
}

fn build_row(
    layout: &WysiwygLayout,
    index: usize,
    line_index: usize,
    selection: &Range<usize>,
    caret_row: usize,
    caret_local: usize,
) -> RichRow {
    let row = &layout.rows[index];
    let visible_markers =
        visible_markers_for_row(layout, row, index, caret_row, caret_local, selection);
    let visual = row.visual_line(line_index);
    let spans = ui_spans_for_range(row, visual.start..visual.end, &visible_markers);
    let caret_local = caret_local.min(row.text.len());
    let caret_on_line = index == caret_row && line_index == row.line_for_local(caret_local);
    let (prefix_spans, suffix_spans) = if caret_on_line {
        (
            ui_spans_for_range(row, visual.start..caret_local, &visible_markers),
            ui_spans_for_range(row, caret_local..visual.end, &visible_markers),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let geometry = layout
        .selection_segments_for_row_visible(index, selection, &visible_markers)
        .into_iter()
        .find(|segment| segment.line == line_index);
    let strike_segments = strike_segments_for_line(row, line_index, &visible_markers);
    let quote_bars = quote_bars_for_row(row, &visible_markers);
    let first_line = line_index == 0;
    let task = task_state(&row.text);
    let raw_prefix_visible = first_line
        && matches!(row.kind, RowKind::List | RowKind::ListItem)
        && leading_block_marker_visible(row, &visible_markers);
    let bullet = if first_line && !raw_prefix_visible {
        list_bullet(&row.text, row.kind, task)
    } else {
        String::new()
    };
    RichRow {
        text: row.text.as_str().into(),
        spans: ModelRc::new(VecModel::from(spans)),
        prefix_spans: ModelRc::new(VecModel::from(prefix_spans)),
        suffix_spans: ModelRc::new(VecModel::from(suffix_spans)),
        strike_segments: ModelRc::new(VecModel::from(strike_segments)),
        kind: row.kind.label().into(),
        level: row.level as i32,
        font_size: row.font_size,
        height: row.line_height,
        indent: row.content_x,
        quote: row.quote_depth as i32,
        quote_bars: ModelRc::new(VecModel::from(quote_bars)),
        readonly: row.readonly,
        show_badge: first_line && row.readonly && (index == 0 || !layout.rows[index - 1].readonly),
        code_block: row.kind == RowKind::CodeBlock,
        bullet: bullet.into(),
        task: task.is_some() && first_line,
        task_checked: task == Some(true),
        show_task: first_line && task.is_some() && !raw_prefix_visible,
        sel_x1: geometry.map_or(0.0, |value| value.x1),
        sel_x2: geometry.map_or(0.0, |value| value.x2),
        sel_visible: geometry.is_some(),
        source_start: row.source_start as i32,
    }
}

fn visible_markers_for_row(
    layout: &WysiwygLayout,
    row: &LayoutRow,
    index: usize,
    caret_row: usize,
    caret_local: usize,
    selection: &Range<usize>,
) -> Vec<Range<usize>> {
    if row.readonly {
        return all_marker_ranges(row);
    }
    if index != caret_row {
        if row.setext_underline && setext_underline_is_active(layout, index, caret_row, selection) {
            return all_marker_ranges(row);
        }
        return Vec::new();
    }
    wysiwyg::visible_markers_for_caret(row, caret_local)
}

/// Show a Setext underline while its heading text row is active or selected.
fn setext_underline_is_active(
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
            && selection.start < owner.source_end
            && selection.end > owner.source_start)
}

fn all_marker_ranges(row: &LayoutRow) -> Vec<Range<usize>> {
    row.spans
        .iter()
        .filter(|span| span.marker)
        .map(|span| span.range.clone())
        .collect()
}

fn leading_block_marker_visible(row: &LayoutRow, visible: &[Range<usize>]) -> bool {
    row.spans
        .iter()
        .find(|span| span.marker && span.range.start == 0)
        .is_some_and(|span| {
            visible
                .iter()
                .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        })
}

fn ui_spans_for_range(
    row: &LayoutRow,
    range: Range<usize>,
    visible_markers: &[Range<usize>],
) -> Vec<RichSpan> {
    row.spans
        .iter()
        .filter(|span| {
            !span.marker
                || visible_markers.iter().any(|visible| {
                    visible.start <= span.range.start && visible.end >= span.range.end
                })
        })
        .filter_map(|span| {
            let start = span.range.start.max(range.start);
            let end = span.range.end.min(range.end);
            if start >= end {
                return None;
            }
            let text = row.text.get(start..end)?;
            Some(RichSpan {
                text: text.into(),
                bold: span.bold,
                italic: span.italic,
                strike: span.strikethrough,
                code: span.code,
                link: span.link,
                marker: span.marker,
            })
        })
        .collect()
}

/// Visible list bullet/number for inactive rows (source markers are hidden).
fn list_bullet(text: &str, kind: RowKind, task: Option<bool>) -> String {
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

fn strip_quote_prefixes(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(next) = rest.strip_prefix('>') {
        rest = next.trim_start();
    }
    rest
}

/// Detect GFM task-list source lines. W1 keeps the checkbox read-only.
fn task_state(text: &str) -> Option<bool> {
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

fn word_range(text: &str, offset: usize) -> (usize, usize) {
    let offset = clamp_to_char_boundary(text, offset);
    let mut start = offset;
    while start > 0 {
        let previous = previous_boundary(text, start);
        if !text[previous..start].chars().all(char::is_whitespace) {
            start = previous;
        } else {
            break;
        }
    }
    let mut end = offset;
    while end < text.len() {
        let next = next_boundary(text, end);
        if !text[end..next].chars().all(char::is_whitespace) {
            end = next;
        } else {
            break;
        }
    }
    (start, end)
}

fn previous_boundary(text: &str, offset: usize) -> usize {
    text[..offset]
        .graphemes(true)
        .next_back()
        .map_or(0, |grapheme| offset - grapheme.len())
}

fn next_boundary(text: &str, offset: usize) -> usize {
    text[offset..]
        .graphemes(true)
        .next()
        .map_or(text.len(), |grapheme| offset + grapheme.len())
}

fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;
    use chainnote::core::document::LineIndex;

    #[test]
    fn code_block_rows_are_detected_for_prefix_command_guards() {
        let source = "```\n1. literal\n```\n\nparagraph\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let code = source.find("literal").unwrap();
        assert!(layout_touches_code_block(&layout, &(code..code + 1)));
        assert!(layout_touches_code_block(&layout, &(0..0)));
        let paragraph = source.find("paragraph").unwrap();
        assert!(!layout_touches_code_block(
            &layout,
            &(paragraph..paragraph + 1)
        ));
        assert!(!layout_touches_code_block(&layout, &(paragraph..paragraph)));
    }

    #[test]
    fn lazy_row_model_builds_rows_on_demand_and_updates_caret() {
        let source = "# 标题\n\n正文 **粗体**\n";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout, 0..0, (0, 0));

        assert_eq!(model.row_count(), LineIndex::new(source).line_count());
        assert!(model.row_data(0).is_some());
        assert!(model.row_data(model.row_count()).is_none());
        let body = model.row_data(2).expect("body row");
        assert!(body.text.contains("粗体"));

        // Moving the caret changes which markers are visible without
        // materializing the whole document.
        model.update(0..0, (2, 0), &[]);
        let body = model.row_data(2).expect("body row");
        assert!(body.text.contains("粗体"));
    }

    #[test]
    fn named_keys_are_not_inserted_as_text() {
        assert!(is_text_input("a"));
        assert!(is_text_input("中"));
        assert!(is_text_input("😀"));
        assert!(is_text_input(" "));
        assert!(!is_text_input(""));
        assert!(!is_text_input("\u{10}"), "Shift");
        assert!(!is_text_input("\u{11}"), "Control");
        assert!(!is_text_input("\u{12}"), "Alt");
        assert!(!is_text_input("\u{14}"), "CapsLock");
        assert!(!is_text_input("\u{15}"), "ShiftR");
        assert!(!is_text_input("\u{F704}"), "F1");
        assert!(!is_text_input("\u{F735}"), "Menu");
    }

    #[test]
    fn plain_arrows_collapse_a_selection_to_its_edges() {
        let selection = 3..9;
        assert_eq!(collapse_selection(CaretMotion::Left, &selection), Some(3));
        assert_eq!(collapse_selection(CaretMotion::Right, &selection), Some(9));
        assert_eq!(collapse_selection(CaretMotion::Up, &selection), None);
        assert_eq!(collapse_selection(CaretMotion::Left, &(3..3)), None);
    }

    #[test]
    fn strike_segments_cover_only_the_styled_run() {
        let source = "~~done~~ and plain";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = &layout.rows[0];
        let segments = strike_segments_for_line(row, 0, &[]);
        assert_eq!(segments.len(), 1);
        assert!(segments[0].x2 > segments[0].x1);
        assert!(segments[0].x1 >= row.content_x);

        let visible = wysiwyg::visible_markers_for_caret(row, 0);
        let active_segments = strike_segments_for_line(row, 0, &visible);
        assert_eq!(active_segments.len(), 1);
        assert!(active_segments[0].x2 > active_segments[0].x1);
    }

    #[test]
    fn quote_bars_follow_depth_and_hide_when_the_prefix_is_visible() {
        let source = "> plain\n> > nested\n> > > deep\n";
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let bars = |index: usize, caret: usize| {
            let row = &layout.rows[index];
            let visible = wysiwyg::visible_markers_for_caret(row, caret);
            quote_bars_for_row(row, &visible)
        };

        let content = layout.rows[1].text.find('n').unwrap();
        assert_eq!(bars(0, layout.rows[0].text.len()).len(), 1);
        assert_eq!(bars(1, content).len(), 2);
        assert_eq!(bars(2, layout.rows[2].text.find('d').unwrap()).len(), 3);
        assert!(bars(1, 0).is_empty(), "revealed `>` must replace the bar");
    }

    #[test]
    fn row_model_marks_selection_on_non_first_rows() {
        let source = "one\ntwo three\nfour";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let row_start = layout.rows[1].source_start;
        let row_end = layout.rows[1].source_end;
        let caret_local = row_end - row_start;
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout, row_start + 2..row_end, (1, caret_local));

        let selected = model.row_data(1).expect("selected row");
        assert!(selected.sel_visible);
        assert!(selected.sel_x2 > selected.sel_x1);
        assert!(!model.row_data(0).expect("earlier row").sel_visible);
        assert!(!model.row_data(2).expect("later row").sel_visible);
    }

    #[test]
    fn visual_row_model_splits_wrapped_rows_and_keeps_markers_per_line() {
        let source = "- one two three four five six seven eight nine ten eleven twelve
";
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        ));
        let line_count = layout.rows[0].line_count();
        assert!(line_count > 1);
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 5));
        assert_eq!(model.row_count(), layout.visual_line_count());

        let first = model.row_data(0).expect("first visual line");
        let second = model.row_data(1).expect("second visual line");
        assert_eq!(first.height, layout.rows[0].line_height);
        assert_eq!(second.height, layout.rows[0].line_height);
        assert!(!first.bullet.is_empty(), "first line keeps the bullet");
        assert!(second.bullet.is_empty(), "continuation has no bullet");
        assert!(!first.spans.iter().next().is_none());
        assert!(!second.spans.iter().next().is_none());
        assert_eq!(model.row_data(model.row_count()), None);

        // The caret line owns the IME prefix/suffix split; other visual lines
        // of the same source row do not.
        let caret_local = layout.rows[0].visual_line(1).start + 2;
        model.update(0..0, (0, caret_local), &[]);
        let first = model.row_data(0).expect("first visual line");
        let second = model.row_data(1).expect("second visual line");
        assert!(first.prefix_spans.iter().next().is_none());
        assert!(!second.prefix_spans.iter().next().is_none());
    }

    #[test]
    fn local_edit_notifies_rows_without_resetting_the_model() {
        let source = "alpha\nbeta\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        assert_eq!(model.resets.get(), 1);

        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(2..2, "X")
            .expect("local insert");
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 3..3, (0, 3));

        assert_eq!(model.resets.get(), 1, "local edit must not reset");
        assert_eq!(model.added.get(), 0);
        assert_eq!(model.removed.get(), 0);
        assert!(model.changed.get() > 0);
        assert!(model.row_data(0).expect("row").text.contains("alXpha"));

        let source = "one two three four five six seven eight nine ten\n";
        let doc = markdown::parse(source);
        let mut layout = Rc::new(WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        ));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        model.reset(layout.clone(), 0..0, (0, 0));
        assert_eq!(model.resets.get(), 1);
        let before = model.row_count();
        model.detach_layout();
        let edit = Rc::make_mut(&mut layout)
            .apply_local_edit(9..9, "more words here")
            .expect("wrapped local insert");
        assert!(edit.new_visual_count > edit.old_visual_count);
        model.update_layout(layout.clone());
        model.notify_local_edit(edit, &[], None, 9..9, (0, 9));
        assert_eq!(model.resets.get(), 1);
        assert!(model.added.get() > 0);
        assert_eq!(model.row_count(), before + model.added.get());
    }

    #[test]
    fn scroll_anchor_maps_the_top_pixel_to_a_visual_line() {
        let source = "- one two three four five six seven eight nine ten eleven twelve\n";
        let doc = markdown::parse(source);
        let layout = WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(120.0),
        );
        assert!(layout.rows[0].line_count() > 1);

        let within = 3.5;
        let top = layout.visual_top(0, 1) + within;
        let anchor = scroll_anchor_at_content_y(&layout, top).expect("anchor");
        assert_eq!(anchor.row, 0);
        assert_eq!(anchor.local, layout.rows[0].visual_line(1).start);
        assert!((anchor.within - within).abs() < 0.01);

        // A viewport at the very top has nothing to restore; using an anchor
        // there would fight `reset-wysiwyg-scroll` on tab loads.
        assert!(scroll_anchor_at_content_y(&layout, 0.0).is_none());
        assert!(scroll_anchor_at_content_y(&layout, f32::NAN).is_none());
    }
}
