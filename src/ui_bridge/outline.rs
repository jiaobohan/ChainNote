//! Document metadata, outline model, anchors and word count.

use super::*;
/// Recompute the outline and word count for the current document revision.
pub(crate) fn refresh_document_meta(ui: &AppWindow, shared: &Shared) {
    let (key, cached, source) = {
        let controller = shared.tabs.borrow();
        let key = (
            controller.document_serial(),
            controller.document().revision(),
        );
        if shared.meta_key.get() == Some(key) {
            drop(controller);
            sync_outline_availability(ui, shared);
            return;
        }
        let cached = shared.analysis_cache_analysis(key);
        let source = cached
            .is_none()
            .then(|| controller.document().text().to_owned());
        (key, cached, source)
    };
    let document_analysis = match cached {
        Some(analysis) => analysis,
        None => {
            let source = source.unwrap_or_default();
            let document = chainnote::core::markdown::parse(&source);
            let cache = AnalysisCache::from_doc(&document);
            let analysis = cache.analysis();
            shared.store_analysis_cache(key, cache);
            analysis
        }
    };
    apply_document_meta(ui, shared, key, document_analysis);
}
/// Publish an analysis that was computed from the same parsed revision.
///
/// Rich-layout rebuilds already parse the document, so the bridge hands that
/// analysis here instead of letting the debounced meta pass parse the whole
/// document a second time. Source-mode and local-edit paths keep using
/// [`refresh_document_meta`].
pub(crate) fn apply_document_meta(
    ui: &AppWindow,
    shared: &Shared,
    key: (u64, u64),
    document_analysis: DocumentAnalysis,
) {
    if shared.meta_key.get() == Some(key) {
        sync_outline_availability(ui, shared);
        return;
    }
    if shared
        .meta_key
        .get()
        .is_some_and(|(serial, _)| serial != key.0)
    {
        shared.outline_collapsed.borrow_mut().clear();
    }
    let availability_changed =
        shared.outline_published_available.get() != active_outline_available(shared);
    let same_shape = {
        let outline = shared.outline.borrow();
        outline.len() == document_analysis.outline.len()
            && outline
                .iter()
                .zip(&document_analysis.outline)
                .all(|(old, new)| old.level == new.level && old.text == new.text)
    };
    if same_shape {
        // Only source offsets/words changed: keep the outline model entries and
        // remap collapsed keys to the shifted heading starts by index.
        {
            let old_outline = shared.outline.borrow();
            let mut collapsed = shared.outline_collapsed.borrow_mut();
            if !collapsed.is_empty() {
                let mut next = HashSet::with_capacity(collapsed.len());
                for (old, new) in old_outline.iter().zip(&document_analysis.outline) {
                    if collapsed.contains(&old.source_range.start) {
                        next.insert(new.source_range.start);
                    }
                }
                *collapsed = next;
            }
        }
        *shared.outline.borrow_mut() = document_analysis.outline;
        shared.meta_key.set(Some(key));
        set_status_words(ui, &document_analysis.stats);
        if availability_changed {
            refresh_outline_model(ui, shared);
        } else {
            refresh_outline_active(ui, shared);
        }
        return;
    }
    *shared.outline.borrow_mut() = document_analysis.outline;
    shared.meta_key.set(Some(key));
    set_status_words(ui, &document_analysis.stats);
    refresh_outline_model(ui, shared);
}
/// Rebuild the visible outline rows from the current collapse state.
pub(crate) fn refresh_outline_model(ui: &AppWindow, shared: &Shared) {
    let available = active_outline_available(shared);
    shared.outline_published_available.set(available);
    if !available {
        shared.outline_model.set_vec(Vec::new());
        refresh_outline_active(ui, shared);
        return;
    }
    let collapsed_flags = {
        let outline = shared.outline.borrow();
        let collapsed = shared.outline_collapsed.borrow();
        outline
            .iter()
            .map(|item| collapsed.contains(&item.source_range.start))
            .collect::<Vec<_>>()
    };
    let outline = shared.outline.borrow();
    let visible = analysis::visible_outline_indices(&outline, &collapsed_flags);
    let entries: Vec<OutlineEntry> = visible
        .iter()
        .map(|&index| {
            let item = &outline[index];
            OutlineEntry {
                level: i32::from(item.level),
                text: if item.text.is_empty() {
                    i18n::tr("(Untitled heading)").into()
                } else {
                    item.text.as_str().into()
                },
                source_index: index as i32,
                has_children: analysis::heading_has_children(&outline, index),
                collapsed: collapsed_flags[index],
            }
        })
        .collect();
    drop(outline);
    shared.outline_model.set_vec(entries);
    refresh_outline_active(ui, shared);
}
pub(crate) fn toggle_outline_item(ui: &AppWindow, shared: &Shared, source_index: i32) {
    if !active_outline_available(shared) {
        return;
    }
    let Some(index) = usize::try_from(source_index).ok() else {
        return;
    };
    let Some(start) = shared
        .outline
        .borrow()
        .get(index)
        .map(|item| item.source_range.start)
    else {
        return;
    };
    if !analysis::heading_has_children(&shared.outline.borrow(), index) {
        return;
    }
    {
        let mut collapsed = shared.outline_collapsed.borrow_mut();
        if !collapsed.remove(&start) {
            collapsed.insert(start);
        }
    }
    refresh_outline_model(ui, shared);
}
pub(crate) fn toggle_outline(ui: &AppWindow) {
    let visible = !ui.get_outline_visible();
    ui.set_outline_visible(visible);
}
pub(crate) fn refresh_outline_active(ui: &AppWindow, shared: &Shared) {
    if !active_outline_available(shared) {
        ui.set_outline_active_index(-1);
        return;
    }
    let cursor = shared.tabs.borrow().cursor();
    let outline = shared.outline.borrow();
    let Some(active) = analysis::active_outline_index(&outline, cursor) else {
        ui.set_outline_active_index(-1);
        return;
    };
    let collapsed_flags = {
        let collapsed = shared.outline_collapsed.borrow();
        outline
            .iter()
            .map(|item| collapsed.contains(&item.source_range.start))
            .collect::<Vec<_>>()
    };
    let visible = analysis::visible_outline_indices(&outline, &collapsed_flags);
    let selected = if visible.contains(&active) {
        Some(active)
    } else {
        visible
            .iter()
            .rev()
            .copied()
            .find(|&index| index < active && outline[index].level < outline[active].level)
    };
    ui.set_outline_active_index(selected.map_or(-1, |index| index as i32));
}
pub(crate) fn schedule_document_meta(ui: &AppWindow, shared: &Shared) {
    let generation = shared.meta_generation.get().wrapping_add(1);
    shared.meta_generation.set(generation);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(
        Duration::from_millis(DOCUMENT_META_DEBOUNCE_MS),
        move || {
            if shared.meta_generation.get() != generation {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            refresh_document_meta(&ui, &shared);
        },
    );
}
pub(crate) fn jump_to_outline(ui: &AppWindow, shared: &Shared, index: i32) {
    if !active_outline_available(shared) {
        return;
    }
    let Some(item) = shared.outline.borrow().get(index.max(0) as usize).cloned() else {
        return;
    };
    jump_to_source_offset(ui, shared, item.source_range.start);
}
/// Jump to a percent-decoded heading fragment in the active document.
///
/// A missing anchor is a status-bar notice, not a modal: the caret, selection,
/// viewport and document bytes stay unchanged.
pub(crate) fn jump_to_anchor(ui: &AppWindow, shared: &Shared, fragment: &str) {
    let offset = {
        let controller = shared.tabs.borrow();
        analysis::anchor_offset(controller.document().text(), fragment)
    };
    let Some(offset) = offset else {
        set_transient_error(
            ui,
            shared,
            i18n::trf(
                "The document has no heading anchor: {anchor}",
                &[("anchor", fragment.to_owned())],
            ),
        );
        ui.invoke_focus_editor();
        return;
    };
    jump_to_source_offset(ui, shared, offset);
}
/// Shared outline/anchor navigation: move the caret, reveal the row and keep
/// the existing Source-mode caret scrolling path.
pub(crate) fn jump_to_source_offset(ui: &AppWindow, shared: &Shared, offset: usize) {
    wysiwyg::hide_inline_link_completion(ui, shared);
    // Cancel a top-scroll animation from a previous click before moving.
    shared
        .top_scroll_generation
        .set(shared.top_scroll_generation.get().wrapping_add(1));
    shared.tabs.borrow_mut().jump_to(offset);
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        ui.set_suppress_caret_scroll(true);
        // Jumping changes only the cursor. Rebuilding every row would reset
        // the ListView model and make the jump a two-step scroll; update the
        // selection/caret rows in place instead.
        if shared.wysiwyg.borrow().layout.is_some() {
            wysiwyg::update_selection(shared);
            wysiwyg::sync_caret(ui, shared);
        } else {
            wysiwyg::rebuild(ui, shared);
        }
        // Moving the active caret reveals the Markdown markers of the target
        // row, which can rewrap it and make `sync_caret` schedule a deferred
        // restore of the pre-jump viewport. This navigation owns the
        // viewport: invalidate every pending restore before setting the
        // destination scroll, otherwise the timer moves the viewport back to
        // the old section after the jump (the caret and the visible section
        // disagree).
        shared.claim_viewport();
        let scroll = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().map(|layout| {
                let target_row = layout.row_for_offset(offset);
                (
                    target_row,
                    wysiwyg::scroll_top_for_row(ui, layout, target_row, 120.0),
                )
            })
        };
        match scroll {
            Some((0, _)) => {
                // A single programmatic scroll to content-y 0 leaves the top
                // rows above the viewport because ListView clamps positive
                // content-y. Step towards the top like a wheel scroll so its
                // prepend path reaches offset 0 and the first heading is
                // actually visible.
                start_top_scroll(ui, shared);
            }
            Some((_, scroll_top)) => {
                ui.invoke_scroll_wysiwyg_to(scroll_top);
            }
            None => {}
        }
        // Clicking the outline row can leave Slint focus on the list.
        // Restore the editor's hidden IME input after the jump so arrows and
        // Enter immediately work at the destination.
        ui.invoke_focus_hidden();
        if !matches!(scroll, Some((0, _))) {
            ui.set_suppress_caret_scroll(false);
        }
    } else {
        load_window(ui, shared, ScrollTarget::Caret);
    }
    refresh_outline_active(ui, shared);
    refresh_ui_status(ui, shared);
}
pub(crate) fn start_top_scroll(ui: &AppWindow, shared: &Shared) {
    let generation = shared.top_scroll_generation.get().wrapping_add(1);
    shared.top_scroll_generation.set(generation);
    step_top_scroll(ui.as_weak(), shared.clone(), generation, 0);
}
pub(crate) fn step_top_scroll(
    weak: slint::Weak<AppWindow>,
    shared: Shared,
    generation: u64,
    attempt: u8,
) {
    let Some(ui) = weak.upgrade() else {
        return;
    };
    if shared.top_scroll_generation.get() != generation {
        return;
    }
    let current = ui.get_editor_scroll_y();
    if current < -1.0 && attempt < 200 {
        // Halve the remaining distance so long documents converge quickly,
        // but keep wheel-sized steps near the top where ListView's prepend
        // path needs several layout passes to settle at offset 0.
        let step = (-current * 0.5).max(120.0);
        let next = (current + step).min(0.0);
        ui.invoke_scroll_wysiwyg_to(-next);
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(16), move || {
            step_top_scroll(weak, shared, generation, attempt + 1);
        });
        return;
    }
    ui.invoke_scroll_wysiwyg_to(0.0);
    ui.invoke_focus_hidden();
    ui.set_suppress_caret_scroll(false);
}
/// Whether the active tab publishes headings to the outline list.
pub(crate) fn active_outline_available(shared: &Shared) -> bool {
    shared.tabs.borrow().active().supports_outline()
}
/// Clear or restore the outline list after a mode/path change without a new
/// analysis pass, or just update the active heading when availability is
/// unchanged.
pub(crate) fn sync_outline_availability(ui: &AppWindow, shared: &Shared) {
    if shared.outline_published_available.get() != active_outline_available(shared) {
        refresh_outline_model(ui, shared);
    } else {
        refresh_outline_active(ui, shared);
    }
}
