//! Layout rebuild, rewrap and document-change refresh flow.

use super::*;
/// Revalidate cached image metadata before a document activation rebuild.
///
/// Only metadata is checked; stale entries are dropped and decoded lazily
/// when their rows are painted after the subsequent model reset.
pub(crate) fn revalidate_document_images(shared: &Shared, document_path: Option<&Path>) {
    let state = shared.wysiwyg.borrow();
    let _ = state
        .rows_model
        .revalidate_images_for_document(document_path);
}
/// Rebuild the layout and all row DTOs from the controller document.
pub(crate) fn rebuild(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::Reset, true);
}
/// Apply the per-tab read-only mode and refresh the rendered surface.
///
/// Wysiwyg rebuilds because marker visibility, wrapping and the image/table
/// preview rows all depend on it. Source only needs a caret sync so the hidden
/// IME input becomes read-only. The viewport is preserved in both modes.
pub(crate) fn apply_read_only(ui: &AppWindow, shared: &Shared, read_only: bool) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    clear_context_menu(ui, shared);
    end_preedit_preview(ui, shared);
    cancel_ime_replacement(shared);
    #[cfg(target_os = "linux")]
    super::super::linux_ime_show_candidates(ui, &[], -1);
    ui.set_link_edit_visible(false);
    ui.set_link_heading_visible(false);
    hide_inline_link_completion(ui, shared);
    let changed = shared.tabs.borrow_mut().set_read_only(read_only);
    // Keep a stale button binding in sync even when the controller value did
    // not change.
    ui.set_read_only(shared.tabs.borrow().is_read_only());
    if !changed {
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        rebuild_keeping_viewport(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_hidden();
}
pub(crate) fn clear_context_menu(ui: &AppWindow, shared: &Shared) {
    ui.set_context_menu_visible(false);
    ui.set_context_menu_on_image(false);
    ui.set_context_format_menu_visible(false);
    ui.set_context_insert_menu_visible(false);
    shared.wysiwyg.borrow_mut().context = None;
}
/// Close the editor context menu when another surface (the file tree) opens
/// its own menu. This keeps the two overlays mutually exclusive.
pub(crate) fn dismiss_context_menu(ui: &AppWindow, shared: &Shared) {
    clear_context_menu(ui, shared);
}
/// Rebuild after an edit and keep the current viewport top stable.
///
/// Every edit resets the lazy `ListView` model. Slint recalculates its
/// `content-height` from the instantiated rows, so a changed wrapped line can
/// move `content-y` and make the text jump under the caret. Capturing the top
/// pixel before the reset and restoring it after the next layout pass keeps
/// typing (including CJK/IME commits) visually anchored.
pub(crate) fn rebuild_preserving_scroll(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::KeepPixel, true);
}
/// Rebuild while keeping the viewport and the (possibly off-screen) caret in
/// place.
///
/// A checkbox toggle deliberately does not move the document caret, so the
/// deferred caret-visibility pass used for typing must not scroll back to it:
/// clicking a task far from the caret would otherwise jump the page away from
/// the row the user just clicked. Same-tab reloads use the same path so
/// rebuilding rows never resets `content-y` to the top first.
pub(crate) fn rebuild_keeping_viewport(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::KeepPixel, false);
}
/// Rebuild after switching between Wysiwyg and Source while keeping the source
/// line at the viewport top.
///
/// Both layouts describe the same document but assign different heights to it
/// (rich headings, code cards, images and tables vs. one plain row per source
/// line). Reusing the old pixel offset would land on another line, and letting
/// `sync_caret` reveal an off-screen caret would jump to the caret. The source
/// anchor captured from the outgoing layout keeps the reading position stable.
pub(crate) fn rebuild_preserving_source_anchor(ui: &AppWindow, shared: &Shared) {
    rebuild_inner(ui, shared, RebuildScroll::KeepSource, false);
}
/// Decide whether the front-matter panel starts collapsed for this snapshot.
///
/// The default is always collapsed; only the user's explicit `展开` keeps it
/// open. Search has its own explicit expansion path before this runs.
pub(crate) fn metadata_should_collapse(layout: &WysiwygLayout, expanded: bool) -> bool {
    !expanded && layout.metadata().is_some_and(|info| info.collapsible())
}
/// Caret target when collapsing would hide the current caret.
///
/// A restored cursor, undo or a Source round-trip can point into the rows the
/// collapsed panel hides. Instead of silently expanding, the build moves the
/// caret to the end of the visible header row so the default stays collapsed.
/// A caret in the document body is never touched: it is outside `hidden_end`.
pub(crate) fn metadata_collapsed_caret_target(
    collapsed: bool,
    cursor: usize,
    boundary: usize,
    hidden_end: usize,
) -> Option<usize> {
    (collapsed && cursor > boundary && cursor <= hidden_end).then_some(boundary)
}
/// Expand or collapse the leading front-matter card.
///
/// Collapsing moves the caret out of the rows that become zero-height so a
/// keyboard user can never end up with an invisible caret. The card state is
/// display-only: the document bytes, history and save point never change.
pub(crate) fn toggle_metadata_card(ui: &AppWindow, shared: &Shared) {
    let (collapse_end, metadata_end, collapsible, collapsed) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let Some(metadata) = layout.metadata() else {
            return;
        };
        (
            // The boundary after collapsing, not the expanded block end:
            // collapsing while the caret sits deep in the YAML must move it
            // into the remaining visible lines.
            layout.metadata_collapse_end().unwrap_or(0),
            metadata.range.end,
            metadata.collapsible(),
            metadata.collapsed,
        )
    };
    if !collapsible {
        return;
    }
    // Toggle the painted state, not the stored preference: a caret in the
    // hidden tail can force the card open while the preference still says
    // "collapsed", and clicking must then collapse it.
    let expanded = collapsed;
    shared.wysiwyg.borrow_mut().metadata_expanded = expanded;
    if !expanded {
        let (cursor, len) = {
            let controller = shared.tabs.borrow();
            (controller.cursor(), controller.document().text().len())
        };
        // Only a caret hidden inside the metadata block moves; a caret in the
        // body must stay where the user left it.
        if cursor > collapse_end && cursor <= metadata_end {
            let target = collapse_end.min(len);
            shared.tabs.borrow_mut().update_cursor(target, target);
        }
    }
    rebuild_keeping_viewport(ui, shared);
    ui.invoke_focus_hidden();
}
/// Expand a collapsed card when a search match lands in its hidden rows.
///
/// `reveal_search_selection` repaints the existing layout instead of
/// rebuilding, so the check lives here rather than in the layout builder.
pub(crate) fn expand_metadata_for_selection(ui: &AppWindow, shared: &Shared) -> bool {
    let hidden_end = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        let Some(metadata) = layout.metadata() else {
            return false;
        };
        if !metadata.collapsed {
            return false;
        }
        layout.metadata_visible_end().unwrap_or(0)
    };
    if shared.tabs.borrow().selection().end <= hidden_end {
        return false;
    }
    shared.wysiwyg.borrow_mut().metadata_expanded = true;
    rebuild_keeping_viewport(ui, shared);
    true
}
pub(crate) fn rebuild_inner(
    ui: &AppWindow,
    shared: &Shared,
    scroll: RebuildScroll,
    reveal_caret: bool,
) {
    let started = Instant::now();
    // A rebuild can move rows, switch tabs or replace the context. The menu's
    // hit-tested target is no longer valid after any of those operations.
    clear_context_menu(ui, shared);
    // The reset below re-derives every row, so a pending IME replacement that
    // referred to the old layout must not survive a document/tab rebuild. The
    // preedit flag stays in sync with the still-running composition; an inline
    // preview, however, cannot be carried across a fresh layout and falls back
    // to the overlay. Restore a selection the preview had collapsed so losing
    // the preview does not also lose the user's selection.
    let preview_restore = {
        let mut state = shared.wysiwyg.borrow_mut();
        state.ime = None;
        state.pointer_selection_active = false;
        state.pointer_selection_moved = false;
        state
            .preedit_preview
            .take()
            .and_then(|preview| preview.restore)
    };
    // A rebuild can replace the tab, the layout or the contextual menu. Any
    // window-level pointer-selection capture from the old context must not
    // keep intercepting events for the new document.
    ui.set_selection_drag_active(false);
    ui.set_selection_drag_refresh_pending(false);
    if let Some((cursor, anchor)) = preview_restore {
        shared.tabs.borrow_mut().update_cursor(cursor, anchor);
    }
    ui.set_preedit_inline(false);
    // Capture the outgoing layout's source position before building the new
    // rows. A viewport at the very top has no anchor to restore, but the
    // fallback still suppresses the caret pass so a caret below the fold
    // cannot pull the view away from the top during a mode switch.
    let source_anchor = if matches!(
        scroll,
        RebuildScroll::KeepSource | RebuildScroll::KeepSourceEdited { .. }
    ) {
        let captured = {
            let state = shared.wysiwyg.borrow();
            state
                .layout
                .as_ref()
                .and_then(|layout| capture_scroll_anchor(ui, layout))
        };
        let anchor = match &scroll {
            RebuildScroll::KeepSourceEdited {
                range,
                replacement_len,
            } => captured.map(|anchor| map_anchor_through_edit(anchor, range, *replacement_len)),
            _ => captured,
        };
        Some(anchor.unwrap_or(ScrollAnchor {
            source: 0,
            within: 0.0,
        }))
    } else {
        None
    };
    // `KeepPixel` must also use the visual row the `ListView` actually paints
    // at the viewport top. Re-deriving it from `content-y` through the real
    // cumulative row tops mixes two coordinate spaces: `ListView` scrolls in
    // average-height space, so a tall heading/image above the viewport makes
    // the two mappings disagree by their accumulated height. Typing hides
    // that drift behind the caret pass, but a task checkbox toggle keeps the
    // old caret untouched, so the mismatch surfaced as a large scroll jump.
    let pixel_anchor = if matches!(scroll, RebuildScroll::KeepPixel) {
        let state = shared.wysiwyg.borrow();
        state
            .layout
            .as_ref()
            .and_then(|layout| capture_scroll_anchor(ui, layout))
    } else {
        None
    };
    let scroll_generation = shared.begin_scroll_restore();
    let (source, mut selection, mut cursor, mode, read_only, document_path, document_key) = {
        let controller = shared.tabs.borrow();
        (
            controller.document().text().to_owned(),
            controller.selection(),
            controller.cursor(),
            controller.view_mode(),
            controller.is_read_only(),
            controller.path().map(Path::to_path_buf),
            (
                controller.document_serial(),
                controller.document().revision(),
            ),
        )
    };
    ui.set_link_hover_row(-1);
    let (font_scale, metrics) = layout_metrics(shared);
    let wrap_width = current_wrap_width(ui, shared);
    // A card expansion belongs to one document/tab. Switching tabs starts
    // collapsed again instead of inheriting another document's choice.
    let metadata_expanded = {
        let mut state = shared.wysiwyg.borrow_mut();
        if state.metadata_serial != Some(document_key.0) {
            state.metadata_serial = Some(document_key.0);
            state.metadata_expanded = false;
        }
        state.metadata_expanded
    };
    let previous_layout = shared.wysiwyg.borrow().layout.clone();
    // Rich rebuilds already parse the document for the layout. Analyze that
    // same parsed revision here so the debounced outline/word-count pass does
    // not parse the whole document again (10 MB costs ~0.2 s).
    let mut document_analysis = None;
    let mut analysis_cache = None;
    let mut layout = if mode == ViewMode::Source {
        WysiwygLayout::build_source(&source, font_scale, metrics, wrap_width)
    } else {
        let document = markdown::parse(&source);
        if shared.meta_key.get() != Some(document_key) {
            let cache = chainnote::core::analysis::AnalysisCache::from_doc(&document);
            document_analysis = Some(cache.analysis());
            analysis_cache = Some(cache);
        }
        WysiwygLayout::build_owned_with_font_wrap(
            &source, document, font_scale, metrics, wrap_width,
        )
    };
    // Front matter starts collapsed unless the user expanded it. A caret or
    // selection restored inside the hidden tail moves to the visible header
    // row instead of widening the default.
    if metadata_should_collapse(&layout, metadata_expanded) {
        layout.set_metadata_collapsed(true);
        let boundary = layout.metadata_visible_end().unwrap_or(0);
        let hidden_end = layout.metadata().map_or(0, |metadata| metadata.range.end);
        if let Some(target) = metadata_collapsed_caret_target(true, cursor, boundary, hidden_end) {
            shared.tabs.borrow_mut().update_cursor(target, target);
            cursor = target;
            selection = target..target;
        }
    }
    // The initial layout is inactive. Apply the caret row once before the row
    // model is installed so the first frame already uses revealed-marker wrap.
    // Read-only pages deliberately leave the active caret unset, so no marker
    // becomes visible after a click.
    layout.set_read_only(read_only);
    if !read_only {
        let caret = layout
            .caret_position(cursor)
            .map(|position| (position.row, position.local));
        layout.set_marker_focus(caret, selection.clone());
    }
    let layout = Rc::new(layout);
    // Preserve one horizontal offset per table across the row-model reset.
    // Tables are matched by their source start, so inserting another table
    // before them cannot hand one table's offset to a different table.
    let table_scroll_offsets =
        table_scroll_offsets_for_layout(ui, previous_layout.as_deref(), &layout);
    ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(table_scroll_offsets)));
    // Block backgrounds start on the body text edge like the reference
    // layout; revealed markers stay inline in the text flow.
    ui.set_editor_block_left(layout.block_left());
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    let scroll_anchor = match scroll {
        RebuildScroll::Reset => None,
        RebuildScroll::KeepPixel => pixel_anchor,
        RebuildScroll::KeepSource | RebuildScroll::KeepSourceEdited { .. } => source_anchor,
    };
    let tail_padding = tail_padding_for(ui, &layout);
    let (syntax_highlighting, indent_width) = {
        let settings = shared.settings.borrow();
        (
            settings.editor.syntax_highlighting,
            settings.editor.indent_width,
        )
    };
    {
        let mut state = shared.wysiwyg.borrow_mut();
        state
            .rows_model
            .set_syntax_highlighting(syntax_highlighting);
        state.rows_model.set_indent_width(indent_width);
        state.rows_model.set_document_path(document_path.as_deref());
        state.rows_model.set_tail_padding_silent(tail_padding);
        state
            .rows_model
            .reset(layout.clone(), selection.clone(), (caret_row, caret_local));
        state.layout = Some(layout);
    }
    reset_first_row_report(ui);

    let content_width = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .map_or(0.0, |layout| layout.ui_content_width());
    publish_layout_geometry(ui, shared, content_width);
    ui.set_source_mode(mode == ViewMode::Source);
    if let Some(anchor) = scroll_anchor {
        // Keep the synchronous caret sync from scrolling with a stale
        // `content-height`; the deferred pass runs after the new layout.
        ui.set_suppress_caret_scroll(true);
        sync_caret(ui, shared);
        restore_scroll_anchor(ui, shared, anchor);
        ui.set_suppress_caret_scroll(false);
        if reveal_caret {
            schedule_scroll_caret_sync(ui, shared, anchor, scroll_generation);
        } else {
            schedule_scroll_restore(ui, shared, anchor, scroll_generation);
        }
    } else if reveal_caret {
        sync_caret(ui, shared);
    } else {
        // A history reload can keep an off-screen caret out of view; the
        // caller owns the viewport and must not pull it back to the caret.
        sync_caret_preserving_viewport(ui, shared);
    }
    if let Some(cache) = analysis_cache {
        shared.store_analysis_cache(document_key, cache);
    }
    if let Some(document_analysis) = document_analysis {
        super::super::apply_document_meta(ui, shared, document_key, document_analysis);
    }
    super::super::refresh_ui_status(ui, shared);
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
///
/// This path reveals the caret after the new layout; checkbox toggles use
/// [`after_task_toggle`] instead because they leave the caret untouched.
pub(crate) fn after_document_change(ui: &AppWindow, shared: &Shared) {
    rebuild_preserving_scroll(ui, shared);
    finish_document_change(ui, shared);
}
/// Rebuild after an edit whose replacement range is known.
///
/// The viewport keeps the same source line at its top. Translating the anchor
/// through `range`/`replacement_len` is what prevents a structural delete such
/// as removing a fixed-height image line from landing on a later line: the
/// controller has already changed the document, so the old absolute source
/// offset would otherwise point past the edit.
pub(crate) fn after_document_change_edited(
    ui: &AppWindow,
    shared: &Shared,
    range: Range<usize>,
    replacement_len: usize,
) {
    rebuild_inner(
        ui,
        shared,
        RebuildScroll::KeepSourceEdited {
            range,
            replacement_len,
        },
        true,
    );
    finish_document_change(ui, shared);
}
/// Rebuild after a task checkbox toggle and return focus to the editor.
///
/// The document caret is intentionally unchanged by the toggle; unlike a text
/// edit, the viewport must not follow that old caret.
pub(crate) fn after_task_toggle(ui: &AppWindow, shared: &Shared) {
    rebuild_keeping_viewport(ui, shared);
    finish_document_change(ui, shared);
}
pub(crate) fn finish_document_change(ui: &AppWindow, shared: &Shared) {
    super::super::schedule_document_meta(ui, shared);
    super::super::schedule_recovery(ui, shared);
    if !ui.get_hidden_focused() {
        ui.invoke_focus_hidden();
    }
}
/// Current soft-wrap width in pixels, or `None` when the setting is off.
///
/// The UI reports the real editor viewport width after its first layout pass;
/// before that the layout stays single-line and is rewrapped as soon as the
/// width arrives.
pub(crate) fn current_wrap_width(ui: &AppWindow, shared: &Shared) -> Option<f32> {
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
/// Forget the previous viewport-first report before the row model resets.
///
/// The new rows seed the report from their first laid-out row; keeping the old
/// document's index would make the drag hit test read a stale line (and its
/// within-row offset) until the user scrolls again.
pub(crate) fn reset_first_row_report(ui: &AppWindow) {
    ui.set_editor_first_row(-1);
    ui.set_editor_first_offset(0.0);
}
/// How far the painted first row may sit from the `ListView` scroll position
/// before the report is treated as stale.
///
/// The row items only notify when a row's viewport position *changes*, so a
/// row that is already at the viewport top when `ListView` creates it never
/// reports. A random seek (outline jump, anchor jump, scrollbar drag,
/// `Ctrl+End`) can therefore leave `editor-first-row` pointing at the old
/// section. `content-y` stays authoritative for the row index; the report
/// only refines the within-row offset, which is a real pixel offset rather
/// than an average-height multiple.
pub(crate) const FIRST_ROW_REPORT_SLACK: f32 = 2.0;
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
    let scroll_generation = shared.begin_scroll_restore();
    let Some(mut layout) = state.layout.take() else {
        return;
    };
    state.rows_model.detach_layout();
    // A width change re-wraps the row, so the hidden input's line (captured
    // before the inline composition) may no longer match the layout. Remove
    // the preview and restore its replaced text, rewrap the real document,
    // and re-install the composition against the new wrap width. If removal
    // fails, keep the old layout untouched; commit still uses the saved
    // offsets.
    let mut reapply_preedit = None;
    if let Some(preview) = state.preedit_preview.take() {
        let range = preview.start..preview.start + preview.text.len();
        let replacement = preview.replaced_text.clone();
        let removed = Rc::make_mut(&mut layout)
            .apply_local_preedit(range, &replacement)
            .is_some();
        if removed {
            if let Some((caret, anchor)) = preview.restore {
                shared.tabs.borrow_mut().update_cursor(caret, anchor);
            }
            reapply_preedit = Some(preview.text);
            ui.set_preedit_inline(false);
        } else {
            state.preedit_preview = Some(preview);
            state.rows_model.update_layout_keep_syntax(layout.clone());
            state.layout = Some(layout);
            return;
        }
    }
    let anchor = capture_scroll_anchor(ui, &layout);
    let changed = Rc::make_mut(&mut layout).rewrap(normalized);
    let table_scroll_offsets = table_scroll_offsets_for_layout(ui, Some(layout.as_ref()), &layout);
    ui.set_table_scroll_offsets(ModelRc::new(VecModel::from(table_scroll_offsets)));
    let (caret_row, caret_local) = layout
        .caret_position(cursor)
        .map_or((0, 0), |position| (position.row, position.local));
    let tail_padding = tail_padding_for(ui, &layout);
    state.rows_model.set_tail_padding_silent(tail_padding);
    state
        .rows_model
        .reset(layout.clone(), selection, (caret_row, caret_local));
    reset_first_row_report(ui);
    let preedit_range = state
        .preedit_preview
        .as_ref()
        .map(|preview| preview.start..preview.start + preview.text.len());
    if let Some(range) = preedit_range {
        state.rows_model.set_preedit(Some(range));
    }
    let content_width = layout.ui_content_width();
    state.layout = Some(layout);
    drop(state);
    publish_layout_geometry(ui, shared, content_width);
    if let Some(preedit) = reapply_preedit {
        if !start_preedit_preview(ui, shared, &preedit) {
            ui.set_preedit_inline(false);
            begin_ime_replacement(ui, shared);
            sync_caret_preserving_viewport(ui, shared);
        }
    } else if changed {
        // A width change must not pull an off-screen caret into view. The
        // captured source anchor (including a viewport already at the top)
        // owns the resulting scroll position below.
        sync_caret_preserving_viewport(ui, shared);
        super::super::refresh_outline_active(ui, shared);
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
/// Expand or collapse rendered diagrams during an active pointer drag.
///
/// Selection markers and soft-wrap changes stay deferred until release so the
/// pressed row keeps its model instance and mouse grab, but a diagram card
/// shown as Markdown source changes only row heights (not the visual-line
/// count), so it can be updated incrementally while dragging. This keeps the
/// selected diagram visible as source immediately and makes later drag moves
/// map their pointer position in the expanded layout.
pub(crate) fn refresh_pointer_diagram_focus(ui: &AppWindow, shared: &Shared) -> bool {
    let (cursor, selection, read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.cursor(),
            controller.selection(),
            controller.is_read_only(),
        )
    };
    let (caret, would_change) = {
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if !layout.has_diagrams() {
            return false;
        }
        let caret = layout
            .caret_position(cursor)
            .map(|position| (position.row, position.local));
        let would_change = layout.diagram_focus_would_change_while_dragging(caret, &selection);
        (caret, would_change)
    };
    if !would_change {
        return false;
    }
    let (affected, content_width) = {
        let mut state = shared.wysiwyg.borrow_mut();
        let Some(mut layout) = state.layout.take() else {
            return false;
        };
        state.rows_model.detach_layout();
        let affected = Rc::make_mut(&mut layout).set_diagram_focus_while_dragging(
            caret,
            if read_only { 0..0 } else { selection.clone() },
        );
        let caret_position = layout
            .caret_position(cursor)
            .map_or((0, 0), |position| (position.row, position.local));
        let content_width = layout.ui_content_width();
        if affected.is_empty() {
            state.rows_model.update_layout_keep_syntax(layout.clone());
        } else {
            let tail_padding = tail_padding_for(ui, &layout);
            state.rows_model.notify_active_wrap_change(
                layout.clone(),
                selection,
                caret_position,
                &affected,
                tail_padding,
            );
        }
        state.layout = Some(layout);
        (affected, content_width)
    };
    publish_layout_geometry(ui, shared, content_width);
    !affected.is_empty()
}
/// Re-wrap the rows whose revealed marker set changed with the caret.
///
/// Inactive rows measure hidden Markdown markers as zero-width; the caret row
/// counts what it paints. Moving into or out of a link therefore changes only
/// that row's visual lines. The caller (`sync_caret`) re-reads the layout after
/// this reset before positioning the caret.
pub(crate) fn refresh_active_wrap(ui: &AppWindow, shared: &Shared) -> bool {
    let (cursor, selection, read_only) = {
        let controller = shared.tabs.borrow();
        (
            controller.cursor(),
            controller.selection(),
            controller.is_read_only(),
        )
    };
    let (caret, needs_update, diagram_change) = {
        let state = shared.wysiwyg.borrow();
        // Replacing the row model would drop an active IME replacement mirror
        // or the inline composition range; leave the wrap state stable until
        // the composition is committed or cancelled. The next caret sync
        // applies it.
        if state.ime.is_some() || state.preedit_preview.is_some() {
            return false;
        }
        let Some(layout) = state.layout.as_ref() else {
            return false;
        };
        if read_only {
            // Read-only layouts never keep an active caret or marker
            // selection; clear any stale state without revealing markers.
            let diagram_change = layout.diagram_focus_would_change(None, &(0..0));
            (
                None,
                layout.active_caret().is_some()
                    || !layout.marker_selection().is_empty()
                    || diagram_change,
                diagram_change,
            )
        } else {
            let Some(position) = layout.caret_position(cursor) else {
                return false;
            };
            let caret = Some((position.row, position.local));
            let diagram_change = layout.diagram_focus_would_change(caret, &selection);
            (
                caret,
                layout.active_caret() != caret
                    || layout.marker_selection() != selection
                    || diagram_change,
                diagram_change,
            )
        }
    };
    if !needs_update {
        return false;
    }
    let (changed, content_width) = {
        let mut state = shared.wysiwyg.borrow_mut();
        let Some(mut layout) = state.layout.take() else {
            return false;
        };
        state.rows_model.detach_layout();
        let affected = Rc::make_mut(&mut layout)
            .set_marker_focus(caret, if read_only { 0..0 } else { selection.clone() });
        let caret_position = layout
            .caret_position(cursor)
            .map_or((0, 0), |position| (position.row, position.local));
        let content_width = layout.ui_content_width();
        if affected.is_empty() {
            state.rows_model.update_layout_keep_syntax(layout.clone());
        } else {
            // Diagram card toggles change row heights and hide/show body rows
            // just like active-row marker wrapping. Notify the affected rows
            // incrementally instead of resetting the ListView model: a reset
            // clears every visible instance while keeping Slint's cached
            // average height and offset, which can trigger a wrong random seek
            // and jump the viewport/scrollbar when a tall diagram card is
            // partially scrolled above the viewport.
            let tail_padding = tail_padding_for(ui, &layout);
            state.rows_model.notify_active_wrap_change(
                layout.clone(),
                selection,
                caret_position,
                &affected,
                tail_padding,
            );
        }
        state.layout = Some(layout);
        (!affected.is_empty() || diagram_change, content_width)
    };
    publish_layout_geometry(ui, shared, content_width);
    changed
}
