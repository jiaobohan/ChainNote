//! Search/replace UI state and keyboard handling.

use super::*;
pub(crate) fn open_search(ui: &AppWindow, shared: &Shared, replace_mode: bool) {
    if shared.tabs.borrow().active().is_image() {
        ui.invoke_focus_editor();
        return;
    }
    wysiwyg::hide_inline_link_completion(ui, shared);
    let was_visible = ui.get_search_visible();
    if !was_visible {
        let selected = wysiwyg::selected_display_text(shared);
        if let Some(selected) = selected {
            ui.set_search_query(to_single_line_search_display(&selected).into());
        }
    }
    ui.set_search_visible(true);
    ui.set_search_replace_mode(replace_mode);
    if !was_visible {
        apply_search_query(ui, shared);
    }
    ui.invoke_focus_search();
}
/// Context-menu “find selected” updates an already-open find bar instead of
/// leaving its previous query in place. When the bar is hidden, defer to the
/// normal `open_search` seeding path.
pub(crate) fn find_selected_from_menu(ui: &AppWindow, shared: &Shared) {
    if ui.get_search_visible() {
        if let Some(selected) = wysiwyg::selected_display_text(shared) {
            ui.set_search_query(to_single_line_search_display(&selected).into());
            apply_search_query(ui, shared);
        }
        ui.invoke_focus_search();
    } else {
        open_search(ui, shared, false);
    }
}
pub(crate) fn apply_search_query(ui: &AppWindow, shared: &Shared) {
    let needle = search_needle_from_display(&ui.get_search_query());
    let selection_changed = {
        let mut controller = shared.tabs.borrow_mut();
        let before = controller.selection();
        controller.set_search_query(
            needle.clone(),
            ui.get_search_case_sensitive(),
            ui.get_search_whole_word(),
        );
        controller.selection() != before
    };
    if selection_changed {
        // Find navigation only moves the selection; the parsed layout is still
        // valid, so reveal it in place instead of rebuilding the document.
        reveal_search_selection(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
}
pub(crate) fn step_search(ui: &AppWindow, shared: &Shared, backwards: bool) {
    let status = {
        let mut controller = shared.tabs.borrow_mut();
        if backwards {
            controller.find_previous()
        } else {
            controller.find_next()
        }
    };
    if status.total > 0 {
        reveal_search_selection(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
}
/// Reveal a search selection in the current layout without rebuilding it.
///
/// F3/Shift+F3 and query edits never change the document revision. Repainting
/// the existing row model is enough; a full rebuild would also re-parse the
/// whole document.
pub(crate) fn reveal_search_selection(ui: &AppWindow, shared: &Shared) {
    if shared.wysiwyg.borrow().layout.is_none() {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        // The rebuild may have scheduled a deferred restore of the viewport
        // from before the search. The match scroll below owns the viewport, so
        // that restore must not run afterwards.
        shared.claim_viewport();
        scroll_search_match_into_view(ui, shared);
        return;
    }
    // A match inside collapsed front matter would be painted on a zero-height
    // row. Expand the card first; the rebuild keeps the viewport anchored.
    wysiwyg::expand_metadata_for_selection(ui, shared);
    wysiwyg::update_selection(shared);
    // `sync_caret` would scroll with `caret-y`, which lives in the
    // `ListView` average-height space; tall image/table rows make that
    // estimate drift. The match scroll below owns the viewport instead.
    ui.set_suppress_caret_scroll(true);
    wysiwyg::sync_caret(ui, shared);
    // Moving the selection changes the active row and can reveal its Markdown
    // markers. That rewrap makes `sync_caret` schedule a deferred restore of
    // the pre-search viewport. Search navigation owns the viewport: without
    // invalidating the restore, its timer runs after the reveal and pulls the
    // viewport back to the old section, so Enter appears to do nothing even
    // though the match is selected.
    shared.claim_viewport();
    scroll_search_match_into_view(ui, shared);
    ui.set_suppress_caret_scroll(false);
    refresh_ui_status(ui, shared);
}
/// Put the current search match near the viewport top.
///
/// Uses the same source-row anchor as outline jumps: the target row is chosen
/// from the real row heights and the `ListView` anchor is the average-height
/// row index, so fixed-height image rows, tables and headings between the old
/// and new viewport cannot push the match out of view.
pub(crate) fn scroll_search_match_into_view(ui: &AppWindow, shared: &Shared) {
    let scroll = {
        let controller = shared.tabs.borrow();
        let state = shared.wysiwyg.borrow();
        let Some(layout) = state.layout.as_ref() else {
            return;
        };
        let offset = controller.selection().start;
        let row = layout.row_for_offset(offset);
        wysiwyg::scroll_top_for_row(ui, layout, row, 120.0)
    };
    ui.invoke_scroll_wysiwyg_to(scroll);
}
pub(crate) fn close_search(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    shared.tabs.borrow_mut().clear_search();
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
}
/// Esc closes the find/replace bar from any editor focus owner, not only while
/// the find or replace input itself has focus.
pub(crate) fn close_search_on_escape(ui: &AppWindow, shared: &Shared, text: &str) -> bool {
    if is_search_escape(text, ui.get_search_visible()) {
        close_search(ui, shared);
        true
    } else {
        false
    }
}
pub(crate) fn is_search_escape(text: &str, search_visible: bool) -> bool {
    text == "\u{001b}" && search_visible
}
/// A single-line `LineEdit` cannot render a raw line break. Multi-line
/// selections are shown with a visible marker while the controller still
/// receives the original newline, so a prefilled search keeps matching
/// multi-line source text.
pub(crate) const SEARCH_LINE_BREAK_MARKER: char = '↵';
pub(crate) fn to_single_line_search_display(text: &str) -> String {
    let mut display = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                display.push(SEARCH_LINE_BREAK_MARKER);
            }
            '\n' => display.push(SEARCH_LINE_BREAK_MARKER),
            other => display.push(other),
        }
    }
    display
}
pub(crate) fn search_needle_from_display(display: &str) -> String {
    let mut needle = String::with_capacity(display.len());
    let mut chars = display.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            SEARCH_LINE_BREAK_MARKER | '\n' => needle.push('\n'),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                needle.push('\n');
            }
            other => needle.push(other),
        }
    }
    needle
}
pub(crate) fn reset_search_ui(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    ui.set_search_replace_mode(false);
    ui.set_search_query("".into());
    ui.set_search_replacement("".into());
    shared.tabs.borrow_mut().clear_search();
}
pub(crate) fn replace_current(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.tabs.borrow_mut().replace_current(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        schedule_recovery(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_search_input();
}
pub(crate) fn replace_all(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.tabs.borrow_mut().replace_all(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        schedule_recovery(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_search_input();
}
pub(crate) fn search_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if close_search_on_escape(ui, shared, text) {
        return true;
    }
    if text == "\n" || text == "\u{F706}" {
        step_search(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        match text.to_lowercase().as_str() {
            "f" => {
                ui.set_search_replace_mode(false);
                ui.invoke_focus_search();
                return true;
            }
            "h" => {
                ui.set_search_replace_mode(true);
                ui.invoke_focus_search();
                return true;
            }
            _ => {}
        }
    }
    false
}
pub(crate) fn replace_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if close_search_on_escape(ui, shared, text) {
        return true;
    }
    if text == "\n" {
        replace_current(ui, shared);
        return true;
    }
    if text == "\u{F706}" {
        step_search(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        match text.to_lowercase().as_str() {
            "f" => {
                ui.set_search_replace_mode(false);
                ui.invoke_focus_search();
                return true;
            }
            "h" => {
                ui.set_search_replace_mode(true);
                ui.invoke_focus_search();
                return true;
            }
            _ => {}
        }
    }
    false
}
