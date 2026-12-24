//! Keyboard command handling, history and caret motion.

use super::*;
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
    if shared.tabs.borrow().active().is_image() {
        return super::super::handle_image_tab_key(ui, shared, text, control, shift);
    }
    if ui.get_folder_menu_visible() && text == "\u{1b}" {
        super::super::dismiss_folder_menu(ui, shared);
        return true;
    }
    if ui.get_context_menu_visible() {
        // Esc backs out of either submenu first, leaving the first-level menu
        // available for another command.
        if text == "\u{1b}"
            && (ui.get_context_format_menu_visible() || ui.get_context_insert_menu_visible())
        {
            ui.set_context_format_menu_visible(false);
            ui.set_context_insert_menu_visible(false);
            ui.invoke_focus_hidden();
            return true;
        }
        ui.set_context_menu_visible(false);
        ui.set_context_format_menu_visible(false);
        ui.set_context_insert_menu_visible(false);
        if text == "\u{1b}" {
            ui.invoke_focus_hidden();
            return true;
        }
    }
    if super::super::close_search_on_escape(ui, shared, text) {
        return true;
    }
    if inline_link_visible(shared) {
        match text {
            "\u{F700}" => {
                move_inline_link_cursor(ui, shared, -1);
                return true;
            }
            "\u{F701}" => {
                move_inline_link_cursor(ui, shared, 1);
                return true;
            }
            "\u{a}" => {
                apply_inline_link_completion(ui, shared, ui.get_inline_link_cursor());
                return true;
            }
            "\u{1b}" => {
                hide_inline_link_completion(ui, shared);
                return true;
            }
            "\u{9}" if !control && !alt => {
                if !shift {
                    apply_inline_link_completion(ui, shared, ui.get_inline_link_cursor());
                } else {
                    hide_inline_link_completion(ui, shared);
                }
                return true;
            }
            _ => {}
        }
        if control
            || alt
            || matches!(
                text,
                "\u{F702}" | "\u{F703}" | "\u{F729}" | "\u{F72B}" | "\u{F72C}" | "\u{F72D}"
            )
        {
            hide_inline_link_completion(ui, shared);
        }
    }
    // Source mode keeps the application shortcuts it had with the native
    // `TextInput` (Ctrl+N/W select tabs, Ctrl+Shift+K/B fold the workspace,
    // etc.) before the Wysiwyg-specific key handling below.
    if shared.tabs.borrow().view_mode() == ViewMode::Source
        && super::super::handle_shortcut(ui, shared, text, control, shift)
    {
        return true;
    }
    if control {
        if text == "	" {
            super::super::switch_tab(ui, shared, shift);
            return true;
        }
        // Ctrl+Shift+Backspace/Delete remove the whole table row/column. A
        // non-table caret falls through to the normal handling below.
        if shift && (text == "\u{8}" || text == "\u{7f}") {
            let handled = if text == "\u{8}" {
                delete_table_row_at_cursor(ui, shared)
            } else {
                delete_table_column_at_cursor(ui, shared)
            };
            if handled {
                return true;
            }
        }
        let lowered = text.to_lowercase();
        if let Some(style) = super::super::block_shortcut(&lowered, shift) {
            super::super::apply_block_style(ui, shared, style);
            return true;
        }
        match lowered.as_str() {
            "," if !shift => {
                super::super::open_settings(ui, shared);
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
                select_all_at_cursor(ui, shared);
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
                super::super::open_search(ui, shared, false);
                return true;
            }
            "h" => {
                super::super::open_search(ui, shared, true);
                return true;
            }
            "s" if shift => {
                super::super::save_as_current(ui, shared);
                return true;
            }
            "s" => {
                super::super::save_current(ui, shared);
                return true;
            }
            "o" if shift => {
                super::super::toggle_outline(ui);
                return true;
            }
            "o" => {
                super::super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Open,
                );
                return true;
            }
            "n" => {
                super::super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::New,
                );
                return true;
            }
            "w" if !shift => {
                super::super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Close,
                );
                return true;
            }
            "q" if !shift => {
                super::super::request_action(
                    ui,
                    shared,
                    chainnote::app::editor_controller::PendingAction::Quit,
                );
                return true;
            }
            "e" if shift => {
                super::super::toggle_mode(ui, shared);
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
            if !table_enter(ui, shared) {
                insert_newline(ui, shared);
            }
            true
        }
        "\u{1b}" => {
            let cursor = shared.tabs.borrow().cursor();
            shared.tabs.borrow_mut().update_cursor(cursor, cursor);
            finish_selection(ui, shared);
            true
        }
        "\u{9}" => {
            if !move_table_cell(ui, shared, !shift) {
                super::super::apply_indent(ui, shared, shift);
            }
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
pub(crate) fn is_text_input(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|character| {
            !character.is_control() && !matches!(character, '\u{F700}'..='\u{F748}')
        })
}
/// Toolbar/shortcut inline formatting.
pub(crate) fn toggle_format(ui: &AppWindow, shared: &Shared, style: InlineStyle) {
    if shared.tabs.borrow().is_read_only() {
        return;
    }
    if !selection_editable(shared) {
        shared.tabs.borrow_mut().set_error(readonly_block_error());
        super::super::refresh_ui_status(ui, shared);
        return;
    }
    let changed = shared.tabs.borrow_mut().toggle_inline_style(style);
    if changed {
        super::super::after_edit(ui, shared);
    } else {
        sync_caret(ui, shared);
        super::super::refresh_ui_status(ui, shared);
    }
}
#[derive(Clone, Copy)]
pub(crate) enum HistoryDirection {
    Undo,
    Redo,
}
pub(crate) fn undo(ui: &AppWindow, shared: &Shared) {
    apply_history(ui, shared, HistoryDirection::Undo);
}
pub(crate) fn redo(ui: &AppWindow, shared: &Shared) {
    apply_history(ui, shared, HistoryDirection::Redo);
}
/// Apply one history transaction without resetting the reader's viewport.
///
/// A full rebuild recreates the lazy row model, which makes the overlay
/// scrollbar re-estimate `content-height` after every undo. Common edits use
/// the same incremental single-row path as typing; structural transactions
/// fall back to a rebuild whose source anchor is translated through the net
/// edit. Both paths deliberately keep an off-screen caret out of the scroll
/// calculation, so undo never pulls the viewport back to the restored cursor.
pub(crate) fn apply_history(ui: &AppWindow, shared: &Shared, direction: HistoryDirection) {
    hide_inline_link_completion(ui, shared);
    end_preedit_preview(ui, shared);
    clear_context_menu(ui, shared);
    let (old_selection_rows, old_caret_row) = local_edit_visual_context(shared);
    let change = match direction {
        HistoryDirection::Undo => shared.tabs.borrow_mut().undo_applied(),
        HistoryDirection::Redo => shared.tabs.borrow_mut().redo_applied(),
    };
    let Some(change) = change else {
        super::super::refresh_ui_status(ui, shared);
        if !ui.get_hidden_focused() {
            ui.invoke_focus_hidden();
        }
        return;
    };
    super::super::dismiss_all_errors(shared);
    if try_apply_local_edit(
        ui,
        shared,
        &change.range,
        &change.replacement,
        &old_selection_rows,
        old_caret_row,
        false,
    ) {
        return;
    }
    rebuild_inner(
        ui,
        shared,
        RebuildScroll::KeepSourceEdited {
            range: change.range,
            replacement_len: change.replacement.len(),
        },
        false,
    );
    finish_document_change(ui, shared);
}
pub(crate) fn move_or_select(
    ui: &AppWindow,
    shared: &Shared,
    motion: CaretMotion,
    shift: bool,
) -> bool {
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
            let next = if !shift {
                collapse_selection(motion, &selection)
                    .unwrap_or_else(|| layout.move_caret(source, cursor, motion))
            } else {
                layout.move_caret(source, cursor, motion)
            };
            // A plain arrow collapsing a selection can land on table chrome
            // without going through `move_caret`.
            layout.snap_table_caret(next)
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
pub(crate) fn collapse_selection(motion: CaretMotion, selection: &Range<usize>) -> Option<usize> {
    if selection.is_empty() {
        return None;
    }
    match motion {
        CaretMotion::Left => Some(selection.start),
        CaretMotion::Right => Some(selection.end),
        _ => None,
    }
}
pub(crate) fn page_move(ui: &AppWindow, shared: &Shared, up: bool, shift: bool) -> bool {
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
/// Whether the source range touches a WYSIWYG code-block row.
pub(crate) fn layout_touches_code_block(layout: &WysiwygLayout, selection: &Range<usize>) -> bool {
    if selection.is_empty() {
        return layout
            .caret_position(selection.start)
            .is_some_and(|position| layout.row(position.row).kind == RowKind::CodeBlock);
    }
    let first = layout.row_for_offset(selection.start);
    let last = layout.row_for_offset(selection.end.saturating_sub(1));
    layout
        .rows
        .iter_range(first..last + 1)
        .any(|row| row.kind == RowKind::CodeBlock)
}
/// Whether the source offset is on a WYSIWYG code-block row.
pub(crate) fn offset_is_code_block(shared: &Shared, offset: usize) -> bool {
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
