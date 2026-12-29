//! Editor shortcuts, block formatting, indentation and post-edit refresh.

use super::*;
pub(crate) fn undo(ui: &AppWindow, shared: &Shared) {
    // Shared with the editor's Ctrl+Z path and the toolbar/context menu. The
    // rich editor keeps the viewport and uses an incremental row update for
    // ordinary edits instead of reloading the whole document to the caret.
    wysiwyg::undo(ui, shared);
}
pub(crate) fn redo(ui: &AppWindow, shared: &Shared) {
    wysiwyg::redo(ui, shared);
}
/// Shared block-format keyboard mapping for Wysiwyg and Source.
pub(crate) fn block_shortcut(text: &str, shift: bool) -> Option<BlockStyle> {
    match (text, shift) {
        ("1", false) => Some(BlockStyle::Heading(1)),
        ("2", false) => Some(BlockStyle::Heading(2)),
        ("3", false) => Some(BlockStyle::Heading(3)),
        ("4", false) => Some(BlockStyle::Heading(4)),
        ("5", false) => Some(BlockStyle::Heading(5)),
        ("6", false) => Some(BlockStyle::Heading(6)),
        ("8", true) | ("*", true) => Some(BlockStyle::UnorderedList),
        ("7", true) | ("&", true) => Some(BlockStyle::OrderedList),
        ("9", true) | ("(", true) => Some(BlockStyle::Quote),
        ("t", true) => Some(BlockStyle::TaskList),
        ("`", true) => Some(BlockStyle::CodeFence),
        _ => None,
    }
}
pub(crate) fn apply_block_style(ui: &AppWindow, shared: &Shared, style: BlockStyle) {
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg && wysiwyg::selection_in_table(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error(i18n::tr(
                "Cannot apply block formatting in a table cell; use Tab to move between cells or switch to Source.",
            ));
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg
        && wysiwyg::selection_touches_code_block(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error(i18n::tr(
                "Cannot apply list/quote block formatting inside a code block; leave the code block first.",
            ));
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    let changed = shared.tabs.borrow_mut().toggle_block_style(style);
    if changed {
        after_edit(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}
pub(crate) fn apply_indent(ui: &AppWindow, shared: &Shared, outdent: bool) {
    if shared.tabs.borrow().is_read_only() {
        set_status_hint(ui, shared, i18n::tr("Cannot indent while read-only"));
        ui.invoke_focus_editor();
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg && wysiwyg::selection_in_table(shared)
    {
        set_status_hint(
            ui,
            shared,
            i18n::tr("Cannot indent inside a table cell; use Tab to move between cells."),
        );
        ui.invoke_focus_editor();
        return;
    }
    let indent_width = shared.settings.borrow().editor.indent_width;
    let warn_structure = if !outdent && shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        let tabs = shared.tabs.borrow();
        let controller = tabs.active();
        let selection = controller.selection();
        if selection.is_empty() {
            let source = controller.document().text();
            let cursor = controller.cursor().min(source.len());
            let line_start = source[..cursor].rfind('\n').map_or(0, |index| index + 1);
            let line_end = source[cursor..]
                .find('\n')
                .map_or(source.len(), |index| cursor + index);
            let line = source.get(line_start..line_end).unwrap_or_default();
            let local = cursor.saturating_sub(line_start);
            let first_non_ws = line.len() - line.trim_start_matches([' ', '\t']).len();
            local <= first_non_ws && chainnote::core::wysiwyg::line_starts_structural_marker(line)
        } else {
            false
        }
    } else {
        false
    };
    let changed = shared
        .tabs
        .borrow_mut()
        .indent_selection(outdent, indent_width);
    if changed {
        after_edit(ui, shared);
        if warn_structure {
            set_status_hint(
                ui,
                shared,
                i18n::tr("Indenting before a Markdown marker may change the block type"),
            );
        }
    } else {
        if outdent {
            set_status_hint(ui, shared, i18n::tr("No indentation to remove"));
        }
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}
/// Application-level keyboard shortcuts shared by the native source input and
/// the virtualized editor's hidden IME input.
///
/// Keeping this in one function prevents Source mode from changing Ctrl+N/W
/// (tab vs. document) or losing folder/settings shortcuts when it moves from a
/// native `TextInput` to the Wysiwyg input bridge.
pub(crate) fn handle_shortcut(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if text == "\u{9}" && control {
        switch_tab(ui, shared, shift);
        return true;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if text == "\u{9}" && !control {
        apply_indent(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        let lowered = text.to_lowercase();
        if let Some(style) = block_shortcut(&lowered, shift) {
            apply_block_style(ui, shared, style);
            return true;
        }
        match lowered.as_str() {
            "," if !shift => {
                open_settings(ui, shared);
                true
            }
            "n" if !shift => {
                new_tab(ui, shared);
                true
            }
            "o" if shift => {
                toggle_outline(ui);
                true
            }
            "o" => {
                request_action(ui, shared, PendingAction::Open);
                true
            }
            "k" if shift => {
                choose_workspace_folder(ui, shared);
                true
            }
            "b" if shift => {
                toggle_folder_sidebar(ui, shared);
                true
            }
            "s" if shift => {
                save_as_current(ui, shared);
                true
            }
            "s" => {
                save_current(ui, shared);
                true
            }
            "w" if !shift => {
                request_close_active_tab(ui, shared);
                true
            }
            "q" if !shift => {
                request_window_close(ui, shared);
                true
            }
            "e" if shift => {
                toggle_mode(ui, shared);
                true
            }
            "e" => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Code);
                true
            }
            "`" if !shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Code);
                true
            }
            "b" if !shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Bold);
                true
            }
            "i" if !shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Italic);
                true
            }
            "x" if shift => {
                wysiwyg::toggle_format(ui, shared, InlineStyle::Strikethrough);
                true
            }
            "k" if !shift => {
                wysiwyg::prepare_link_edit(ui, shared);
                true
            }
            "z" if shift => {
                redo(ui, shared);
                true
            }
            "z" => {
                undo(ui, shared);
                true
            }
            "y" => {
                redo(ui, shared);
                true
            }
            "f" if shift => {
                open_folder_search(ui, shared);
                true
            }
            "f" if !shift => {
                open_search(ui, shared, false);
                true
            }
            "h" if !shift => {
                open_search(ui, shared, true);
                true
            }
            _ => false,
        }
    } else if text == "\u{F706}" {
        if ui.get_search_visible() {
            step_search(ui, shared, shift);
            true
        } else {
            false
        }
    } else {
        close_search_on_escape(ui, shared, text)
    }
}
pub(crate) fn after_edit(ui: &AppWindow, shared: &Shared) {
    clear_folder_selection(shared);
    wysiwyg::after_document_change(ui, shared);
    schedule_recovery(ui, shared);
}
/// Rebuild after an edit and translate the viewport anchor through its range.
///
/// Structural deletes (for example removing a fixed-height image line) change
/// the byte offsets before the viewport. Passing the controller's applied edit
/// lets the Wysiwyg bridge keep the same source line at the top instead of
/// resolving the stale offset to a later line.
pub(crate) fn after_edit_with_scroll_edit(
    ui: &AppWindow,
    shared: &Shared,
    range: std::ops::Range<usize>,
    replacement_len: usize,
) {
    clear_folder_selection(shared);
    wysiwyg::after_document_change_edited(ui, shared, range, replacement_len);
    schedule_recovery(ui, shared);
}
/// Shared editor key handling used by both the focused hidden input and keys
/// transferred out of the file tree, so shortcuts and editing never diverge.
pub(crate) fn handle_editor_key_event(
    ui: &AppWindow,
    shared: &Shared,
    ime_timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    // A client-side IME commit is inserted by dispatching a synthetic key
    // event; let the hidden input handle it without running the editor
    // shortcuts or feeding the text back to fcitx5.
    #[cfg(target_os = "linux")]
    if shared.ime.emitting_commit.get() {
        return false;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    #[cfg(target_os = "linux")]
    if linux_ime_process_key(ui, shared, ime_timer, text, control, shift, alt) {
        return true;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = ime_timer;
    wysiwyg::handle_key(ui, shared, text, control, shift, alt)
}
pub(crate) fn toggle_mode(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().active().is_image()
        || shared.tabs.borrow().active().is_encoding_read_only()
    {
        ui.invoke_focus_editor();
        return;
    }
    wysiwyg::hide_inline_link_completion(ui, shared);
    let mode = shared.tabs.borrow_mut().toggle_view_mode();
    ui.set_source_mode(mode == ViewMode::Source);
    // Both modes share the virtualized row surface. Switching only swaps the
    // layout builder (plain source rows vs. rich Markdown rows), so the full
    // document is never handed to a monolithic native text control. Keep the
    // source line at the viewport top: row heights differ between modes, and
    // revealing the caret would move a reader who scrolled away from it.
    wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    ui.invoke_focus_hidden();
}
