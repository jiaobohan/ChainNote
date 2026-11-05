//! Slint bridge for the single-document editor.
//!
//! This module is part of the binary crate, so it may use the generated
//! `AppWindow` type. The controller itself stays in the Slint-free library.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::{CloseRequestResponse, ComponentHandle, ModelRc, Timer, VecModel};

use chainnote::app::editor_controller::{
    ActionDecision, EditorController, LinkDecision, PendingAction, UnsavedChoice,
    UnsavedResolution, ViewMode,
};
use chainnote::app::platform::{file_dialog, opener, shortcut};
use chainnote::core::analysis::{self, OutlineItem};
use chainnote::core::wysiwyg::{BlockStyle, InlineStyle};

use crate::{AppWindow, OutlineEntry};

mod preview_model;
mod wysiwyg;

/// M5: parse the document 150 ms after the last edit.
const PREVIEW_DEBOUNCE_MS: u64 = 150;
/// Rebuild estimated row heights after the split/resize settles.
const PREVIEW_RESIZE_DEBOUNCE_MS: u64 = 120;
/// M7: outline and word statistics refresh after typing settles.
const DOCUMENT_META_DEBOUNCE_MS: u64 = 200;

#[derive(Clone)]
pub(crate) struct Shared {
    controller: Rc<RefCell<EditorController>>,
    wysiwyg: Rc<RefCell<wysiwyg::WysiwygState>>,
    suppress: Rc<Cell<bool>>,
    load_generation: Rc<Cell<u64>>,
    edge_swap_scheduled: Rc<Cell<bool>>,
    rebalance_scheduled: Rc<Cell<bool>>,
    last_scroll_y: Rc<Cell<f32>>,
    preview_generation: Rc<Cell<u64>>,
    preview_resize_generation: Rc<Cell<u64>>,
    last_preview_width: Rc<Cell<f32>>,
    preview_auto_hidden: Rc<Cell<bool>>,
    outline: Rc<RefCell<Vec<OutlineItem>>>,
    outline_collapsed: Rc<RefCell<HashSet<usize>>>,
    outline_model: Rc<VecModel<OutlineEntry>>,
    meta_generation: Rc<Cell<u64>>,
    meta_key: Rc<Cell<Option<(u64, u64)>>>,
    top_scroll_generation: Rc<Cell<u64>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            controller: Rc::new(RefCell::new(EditorController::new())),
            wysiwyg: Rc::new(RefCell::new(wysiwyg::WysiwygState::new())),
            suppress: Rc::new(Cell::new(false)),
            load_generation: Rc::new(Cell::new(0)),
            edge_swap_scheduled: Rc::new(Cell::new(false)),
            rebalance_scheduled: Rc::new(Cell::new(false)),
            last_scroll_y: Rc::new(Cell::new(0.0)),
            preview_generation: Rc::new(Cell::new(0)),
            preview_resize_generation: Rc::new(Cell::new(0)),
            last_preview_width: Rc::new(Cell::new(0.0)),
            preview_auto_hidden: Rc::new(Cell::new(false)),
            outline: Rc::new(RefCell::new(Vec::new())),
            outline_collapsed: Rc::new(RefCell::new(HashSet::new())),
            outline_model: Rc::new(VecModel::<OutlineEntry>::default()),
            meta_generation: Rc::new(Cell::new(0)),
            meta_key: Rc::new(Cell::new(None)),
            top_scroll_generation: Rc::new(Cell::new(0)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollTarget {
    Top,
    Bottom,
    Caret,
}

pub fn run(initial_path: Option<PathBuf>) -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let shared = Shared::new();
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));

    install_callbacks(&ui, &shared);
    install_close_handler(&ui, &shared);
    if let Ok(preview) = std::env::var("CHAINNOTE_WYSIWYG_PREEDIT") {
        ui.set_preedit_preview(preview.into());
    }

    if let Some(path) = initial_path.as_deref() {
        let result = shared.controller.borrow_mut().open_path(path);
        match result {
            Ok(()) => load_window(&ui, &shared, ScrollTarget::Top),
            Err(_) => {
                load_window(&ui, &shared, ScrollTarget::Top);
                refresh_status(&ui, &shared.controller.borrow());
            }
        }
    } else {
        load_window(&ui, &shared, ScrollTarget::Top);
    }

    ui.run()
}

fn install_callbacks(ui: &AppWindow, shared: &Shared) {
    ui.on_new_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_action(&ui, &shared, PendingAction::New);
            }
        }
    });

    ui.on_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_action(&ui, &shared, PendingAction::Open);
            }
        }
    });

    ui.on_save_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_current(&ui, &shared);
            }
        }
    });

    ui.on_save_as_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_as_current(&ui, &shared);
            }
        }
    });

    ui.on_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_close(&ui, &shared);
            }
        }
    });

    ui.on_undo_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                undo(&ui, &shared);
            }
        }
    });

    ui.on_redo_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                redo(&ui, &shared);
            }
        }
    });

    ui.on_find_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |replace_mode| {
            if let Some(ui) = weak.upgrade() {
                open_search(&ui, &shared, replace_mode);
            }
        }
    });

    ui.on_search_query_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_text| {
            if let Some(ui) = weak.upgrade() {
                apply_search_query(&ui, &shared);
            }
        }
    });

    ui.on_search_options_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_case_sensitive, _whole_word| {
            if let Some(ui) = weak.upgrade() {
                apply_search_query(&ui, &shared);
                ui.invoke_focus_search_input();
            }
        }
    });

    ui.on_search_next_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |backwards| {
            if let Some(ui) = weak.upgrade() {
                step_search(&ui, &shared, backwards);
                ui.invoke_focus_search_input();
            }
        }
    });

    ui.on_search_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                close_search(&ui, &shared);
            }
        }
    });

    ui.on_replace_current_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                replace_current(&ui, &shared);
            }
        }
    });

    ui.on_replace_all_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                replace_all(&ui, &shared);
            }
        }
    });

    ui.on_preview_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let visible = !ui.get_preview_visible();
            ui.set_preview_visible(visible);
            shared.preview_auto_hidden.set(false);
            if visible {
                refresh_preview_now(&ui, &shared);
            }
            ui.invoke_focus_editor();
        }
    });

    ui.on_preview_link_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |url| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let decision = shared.controller.borrow_mut().request_link(url.as_str());
            match decision {
                LinkDecision::Confirm => {
                    ui.set_link_url(url);
                    ui.set_link_visible(true);
                    ui.invoke_focus_link();
                }
                LinkDecision::Rejected => {
                    refresh_status(&ui, &shared.controller.borrow());
                    ui.invoke_focus_editor();
                }
            }
        }
    });

    ui.on_link_open_confirmed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_link_visible(false);
            let url = shared.controller.borrow_mut().take_pending_link();
            if let Some(url) = url
                && let Err(error) = opener::open_external(&url)
            {
                shared.controller.borrow_mut().set_error(error.to_string());
            }
            ui.invoke_focus_editor();
            refresh_status(&ui, &shared.controller.borrow());
        }
    });

    ui.on_preview_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !ui.get_preview_visible() {
                return;
            }
            let width = ui.get_preview_content_width();
            if (width - shared.last_preview_width.get()).abs() < 1.0 {
                return;
            }
            shared.last_preview_width.set(width);
            let generation = shared.preview_resize_generation.get().wrapping_add(1);
            shared.preview_resize_generation.set(generation);
            let weak = weak.clone();
            let shared = shared.clone();
            Timer::single_shot(
                Duration::from_millis(PREVIEW_RESIZE_DEBOUNCE_MS),
                move || {
                    if shared.preview_resize_generation.get() != generation {
                        return;
                    }
                    let Some(ui) = weak.upgrade() else {
                        return;
                    };
                    if !ui.get_preview_visible() {
                        return;
                    }
                    if shared.controller.borrow().preview().is_some() {
                        rebuild_preview(&ui, &shared, width);
                    } else {
                        refresh_preview_now(&ui, &shared);
                    }
                },
            );
        }
    });

    ui.on_link_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            shared.controller.borrow_mut().cancel_pending_link();
            ui.set_link_visible(false);
            ui.invoke_focus_editor();
            refresh_status(&ui, &shared.controller.borrow());
        }
    });

    ui.on_search_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            search_key(&ui, &shared, text.as_str(), control, shift)
        }
    });

    ui.on_replace_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            replace_key(&ui, &shared, text.as_str(), control, shift)
        }
    });

    ui.on_error_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shared.controller.borrow_mut().dismiss_error();
                ui.invoke_focus_editor();
                refresh_status(&ui, &shared.controller.borrow());
            }
        }
    });

    ui.on_notice_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_notice_suppressed(true);
                ui.invoke_focus_editor();
                refresh_status(&ui, &shared.controller.borrow());
            }
        }
    });

    ui.on_unsaved_save({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_save(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_discard({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_discard(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shared
                    .controller
                    .borrow_mut()
                    .resolve_unsaved(UnsavedChoice::Cancel);
                ui.set_unsaved_visible(false);
                ui.invoke_focus_editor();
                refresh_status(&ui, &shared.controller.borrow());
            }
        }
    });

    ui.on_shortcut({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            if text == "\u{9}" && !control {
                apply_indent(&ui, &shared, shift);
                return true;
            }
            if shortcut::is_primary(control) {
                let lowered = text.to_lowercase();
                if let Some(style) = block_shortcut(&lowered, shift) {
                    apply_block_style(&ui, &shared, style);
                    return true;
                }
                match lowered.as_str() {
                    "n" if !shift => {
                        request_action(&ui, &shared, PendingAction::New);
                        true
                    }
                    "o" if shift => {
                        toggle_outline(&ui);
                        true
                    }
                    "o" => {
                        request_action(&ui, &shared, PendingAction::Open);
                        true
                    }
                    "s" if shift => {
                        save_as_current(&ui, &shared);
                        true
                    }
                    "s" => {
                        save_current(&ui, &shared);
                        true
                    }
                    "w" if !shift => {
                        request_close(&ui, &shared);
                        true
                    }
                    "q" if !shift => {
                        request_action(&ui, &shared, PendingAction::Quit);
                        true
                    }
                    "e" if shift => {
                        toggle_mode(&ui, &shared);
                        true
                    }
                    "e" => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Code);
                        true
                    }
                    "`" if !shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Code);
                        true
                    }
                    "b" if !shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Bold);
                        true
                    }
                    "i" if !shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Italic);
                        true
                    }
                    "x" if shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Strikethrough);
                        true
                    }
                    "k" if !shift => {
                        wysiwyg::prepare_link_edit(&ui, &shared);
                        true
                    }
                    "z" if shift => {
                        redo(&ui, &shared);
                        true
                    }
                    "z" => {
                        undo(&ui, &shared);
                        true
                    }
                    "y" => {
                        redo(&ui, &shared);
                        true
                    }
                    "f" if !shift => {
                        open_search(&ui, &shared, false);
                        true
                    }
                    "h" if !shift => {
                        open_search(&ui, &shared, true);
                        true
                    }
                    _ => false,
                }
            } else if text.as_str() == "\u{F706}" {
                if ui.get_search_visible() {
                    step_search(&ui, &shared, shift);
                    true
                } else {
                    false
                }
            } else if text.as_str() == "\u{001b}" && ui.get_search_visible() {
                close_search(&ui, &shared);
                true
            } else {
                false
            }
        }
    });

    ui.on_mode_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_mode(&ui, &shared);
            }
        }
    });

    ui.on_format_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |style| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            use chainnote::core::wysiwyg::InlineStyle;
            let style = match style.as_str() {
                "bold" => InlineStyle::Bold,
                "italic" => InlineStyle::Italic,
                "strike" => InlineStyle::Strikethrough,
                "code" => InlineStyle::Code,
                _ => return,
            };
            wysiwyg::toggle_format(&ui, &shared, style);
        }
    });

    ui.on_outline_item_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                jump_to_outline(&ui, &shared, index);
            }
        }
    });

    ui.on_outline_toggle_child({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |source_index| {
            if let Some(ui) = weak.upgrade() {
                toggle_outline_item(&ui, &shared, source_index);
            }
        }
    });

    ui.on_block_format_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |style| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let style = match style.as_str() {
                "ul" => BlockStyle::UnorderedList,
                "ol" => BlockStyle::OrderedList,
                "task" => BlockStyle::TaskList,
                "quote" => BlockStyle::Quote,
                "fence" => BlockStyle::CodeFence,
                "h1" => BlockStyle::Heading(1),
                "h2" => BlockStyle::Heading(2),
                "h3" => BlockStyle::Heading(3),
                "h4" => BlockStyle::Heading(4),
                "h5" => BlockStyle::Heading(5),
                "h6" => BlockStyle::Heading(6),
                "indent" => {
                    apply_indent(&ui, &shared, false);
                    return;
                }
                "outdent" => {
                    apply_indent(&ui, &shared, true);
                    return;
                }
                _ => return,
            };
            apply_block_style(&ui, &shared, style);
        }
    });

    ui.on_link_edit_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::prepare_link_edit(&ui, &shared);
            }
        }
    });

    ui.on_link_edit_confirm({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::confirm_link_edit(&ui, &shared);
            }
        }
    });

    ui.on_link_edit_cancel({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::cancel_link_edit(&ui);
            }
        }
    });

    ui.on_row_pointer({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y, shift, control| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_pointer(&ui, &shared, row, x, y, shift, control);
            }
        }
    });

    ui.on_row_drag({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_drag(&ui, &shared, row, x, y);
            }
        }
    });

    ui.on_row_release({
        let shared = shared.clone();
        move || wysiwyg::handle_row_release(&shared)
    });

    ui.on_row_double_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_double_click(&ui, &shared, row, x);
            }
        }
    });

    ui.on_editor_key({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift, alt| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            wysiwyg::handle_key(&ui, &shared, text.as_str(), control, shift, alt)
        }
    });

    ui.on_hidden_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_hidden_edited(&ui, &shared, text.as_str());
            }
        }
    });

    ui.on_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            if shared.suppress.get() {
                return;
            }
            if shared.controller.borrow().view_mode() != ViewMode::Source {
                return;
            }
            let text = text.to_string();
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let (cursor, anchor) = (
                ui.get_editor_cursor().max(0) as usize,
                ui.get_editor_anchor().max(0) as usize,
            );
            let (changed, oversized, needs_reload) = {
                let mut controller = shared.controller.borrow_mut();
                let changed = controller.on_text_edited_with_cursor(text.clone(), cursor, anchor);
                let oversized =
                    changed && controller.window_line_count() > controller.window_capacity();
                // `on_text_edited` normalizes CRLF/CR to LF; if the UI text
                // still contains carriage returns, reload so offsets and the
                // displayed text stay in sync even when the normalized text is
                // otherwise unchanged.
                let needs_reload = controller.window_text() != text;
                (changed, oversized, needs_reload)
            };
            if !changed {
                if needs_reload {
                    load_window(&ui, &shared, ScrollTarget::Caret);
                }
                return;
            }
            if oversized {
                refresh_status(&ui, &shared.controller.borrow());
                schedule_rebalance(&ui, &shared);
            } else if needs_reload {
                load_window(&ui, &shared, ScrollTarget::Caret);
            } else {
                refresh_status(&ui, &shared.controller.borrow());
                schedule_edge_swap(&ui, &shared);
            }
            schedule_preview(&ui, &shared);
            schedule_document_meta(&ui, &shared);
        }
    });

    ui.on_cursor_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if shared.suppress.get()
                || shared.controller.borrow().pending_action().is_some()
                || shared.controller.borrow().view_mode() != ViewMode::Source
            {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let cursor = ui.get_editor_cursor().max(0) as usize;
            let anchor = ui.get_editor_anchor().max(0) as usize;
            shared
                .controller
                .borrow_mut()
                .update_cursor_from_window(cursor, anchor);
            refresh_status(&ui, &shared.controller.borrow());
            refresh_outline_active(&ui, &shared);
            if shared.controller.borrow().window_line_count()
                > shared.controller.borrow().window_capacity()
            {
                schedule_rebalance(&ui, &shared);
            } else {
                schedule_edge_swap(&ui, &shared);
            }
        }
    });

    ui.on_scroll_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |scroll_y, content_height, visible_height| {
            let previous = shared.last_scroll_y.replace(scroll_y);
            if shared.suppress.get() || shared.controller.borrow().view_mode() != ViewMode::Source {
                return;
            }
            if content_height <= visible_height + 0.5 {
                return;
            }

            // `ScrollView.content-y` is zero at the top and becomes more
            // negative when scrolling down. Keep that direction explicit:
            // down = decreasing content-y; up = increasing content-y.
            let at_top = scroll_y >= -0.5;
            let at_bottom = scroll_y <= visible_height - content_height + 0.5;
            let target = {
                let mut controller = shared.controller.borrow_mut();
                if !controller.selection().is_empty() {
                    None
                } else if scroll_y > previous + 0.01 && at_top && controller.can_previous_window() {
                    controller.previous_window().then_some(ScrollTarget::Bottom)
                } else if scroll_y < previous - 0.01 && at_bottom && controller.can_next_window() {
                    controller.next_window().then_some(ScrollTarget::Top)
                } else {
                    None
                }
            };

            if let Some(target) = target
                && let Some(ui) = weak.upgrade()
            {
                load_window(&ui, &shared, target);
                shared.last_scroll_y.set(match target {
                    ScrollTarget::Top | ScrollTarget::Caret => 0.0,
                    ScrollTarget::Bottom => f32::NEG_INFINITY,
                });
            }
        }
    });

    ui.on_previous_window_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.controller.borrow().view_mode() != ViewMode::Source {
                return;
            }
            if shared.controller.borrow_mut().previous_window() {
                load_window(&ui, &shared, ScrollTarget::Bottom);
                shared.last_scroll_y.set(f32::NEG_INFINITY);
            }
        }
    });

    ui.on_next_window_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.controller.borrow().view_mode() != ViewMode::Source {
                return;
            }
            if shared.controller.borrow_mut().next_window() {
                load_window(&ui, &shared, ScrollTarget::Top);
                shared.last_scroll_y.set(0.0);
            }
        }
    });

    ui.invoke_scroll_top();
    refresh_status(ui, &shared.controller.borrow());
}

fn install_close_handler(ui: &AppWindow, shared: &Shared) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else {
            return CloseRequestResponse::KeepWindowShown;
        };
        if request_close(&ui, &shared) {
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
}

fn request_close(ui: &AppWindow, shared: &Shared) -> bool {
    let decision = shared
        .controller
        .borrow_mut()
        .request_action(PendingAction::Close);
    match decision {
        ActionDecision::Proceed => {
            let _ = ui.hide();
            true
        }
        ActionDecision::NeedsDecision => {
            show_unsaved(ui, shared, PendingAction::Close);
            false
        }
    }
}

pub(crate) fn request_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    let decision = shared.controller.borrow_mut().request_action(action);
    match decision {
        ActionDecision::Proceed => perform_action(ui, shared, action),
        ActionDecision::NeedsDecision => show_unsaved(ui, shared, action),
    }
}

fn perform_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    match action {
        PendingAction::New => {
            shared.controller.borrow_mut().new_document();
            reset_search_ui(ui, shared);
            ui.set_notice_suppressed(false);
            load_window(ui, shared, ScrollTarget::Top);
        }
        PendingAction::Open => match file_dialog::open_file() {
            Ok(Some(path)) => open_path(ui, shared, &path),
            Ok(None) => ui.invoke_focus_editor(),
            Err(error) => {
                shared.controller.borrow_mut().set_error(error.to_string());
                ui.invoke_focus_editor();
                refresh_status(ui, &shared.controller.borrow());
            }
        },
        PendingAction::Close | PendingAction::Quit => {
            let _ = ui.hide();
        }
    }
}

fn open_path(ui: &AppWindow, shared: &Shared, path: &Path) {
    let result = shared.controller.borrow_mut().open_path(path);
    match result {
        Ok(()) => {
            reset_search_ui(ui, shared);
            ui.set_notice_suppressed(false);
            load_window(ui, shared, ScrollTarget::Top);
        }
        Err(_) => {
            ui.invoke_focus_editor();
            refresh_status(ui, &shared.controller.borrow());
        }
    }
}

pub(crate) fn save_current(ui: &AppWindow, shared: &Shared) {
    let has_path = shared.controller.borrow().path().is_some();
    if !has_path {
        save_as_current(ui, shared);
        return;
    }
    let _ = shared.controller.borrow_mut().save();
    ui.invoke_focus_editor();
    refresh_status(ui, &shared.controller.borrow());
}

pub(crate) fn save_as_current(ui: &AppWindow, shared: &Shared) {
    let Some(path) = choose_save_path(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    let result = shared.controller.borrow_mut().save_as(&path);
    ui.invoke_focus_editor();
    refresh_status(ui, &shared.controller.borrow());
    if result.is_err() {
        return;
    }
    if let Some(action) = shared.controller.borrow_mut().take_pending_action() {
        ui.set_unsaved_visible(false);
        perform_action(ui, shared, action);
    }
}

fn choose_save_path(ui: &AppWindow, shared: &Shared) -> Option<PathBuf> {
    let default_name = shared.controller.borrow().save_default_name();
    match file_dialog::save_file(&default_name) {
        Ok(path) => path,
        Err(error) => {
            shared.controller.borrow_mut().set_error(error.to_string());
            refresh_status(ui, &shared.controller.borrow());
            None
        }
    }
}

fn show_unsaved(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    let label = match action {
        PendingAction::New => "新建",
        PendingAction::Open => "打开",
        PendingAction::Close => "关闭",
        PendingAction::Quit => "退出",
    };
    ui.set_unsaved_action(label.into());
    ui.set_unsaved_visible(true);
    ui.invoke_focus_unsaved();
    refresh_status(ui, &shared.controller.borrow());
}

fn resolve_save(ui: &AppWindow, shared: &Shared) {
    let resolution = shared
        .controller
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Save);
    match resolution {
        UnsavedResolution::Continue(action) => {
            ui.set_unsaved_visible(false);
            perform_action(ui, shared, action);
        }
        UnsavedResolution::NeedsSaveAs => {
            ui.set_unsaved_visible(false);
            let Some(path) = choose_save_path(ui, shared) else {
                shared.controller.borrow_mut().cancel_pending();
                ui.invoke_focus_editor();
                refresh_status(ui, &shared.controller.borrow());
                return;
            };
            let result = shared.controller.borrow_mut().save_as(&path);
            if result.is_ok()
                && let Some(action) = shared.controller.borrow_mut().take_pending_action()
            {
                perform_action(ui, shared, action);
                return;
            }
            ui.invoke_focus_editor();
            refresh_status(ui, &shared.controller.borrow());
        }
        UnsavedResolution::SaveFailed | UnsavedResolution::Cancelled => {
            ui.set_unsaved_visible(false);
            ui.invoke_focus_editor();
            refresh_status(ui, &shared.controller.borrow());
        }
    }
}

fn resolve_discard(ui: &AppWindow, shared: &Shared) {
    let resolution = shared
        .controller
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Discard);
    if let UnsavedResolution::Continue(action) = resolution {
        ui.set_unsaved_visible(false);
        perform_action(ui, shared, action);
    }
}

fn undo(ui: &AppWindow, shared: &Shared) {
    if shared.controller.borrow_mut().undo() {
        load_window(ui, shared, ScrollTarget::Caret);
    } else {
        ui.invoke_focus_editor();
        refresh_status(ui, &shared.controller.borrow());
    }
}

fn redo(ui: &AppWindow, shared: &Shared) {
    if shared.controller.borrow_mut().redo() {
        load_window(ui, shared, ScrollTarget::Caret);
    } else {
        ui.invoke_focus_editor();
        refresh_status(ui, &shared.controller.borrow());
    }
}

pub(crate) fn open_search(ui: &AppWindow, shared: &Shared, replace_mode: bool) {
    let was_visible = ui.get_search_visible();
    if !was_visible {
        ensure_search_fits(ui, shared);
        let selected = shared
            .controller
            .borrow()
            .selected_text()
            .map(str::to_owned);
        if let Some(selected) = selected {
            ui.set_search_query(selected.into());
        }
    }
    ui.set_search_visible(true);
    ui.set_search_replace_mode(replace_mode);
    if !was_visible {
        apply_search_query(ui, shared);
    }
    ui.invoke_focus_search();
    if !was_visible {
        // Showing the find bar changes the editor's layout. Re-apply the
        // selection after that layout pass; otherwise a prefilled match can be
        // present in the controller but not painted until the next F3/Enter.
        let weak = ui.as_weak();
        let shared = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.controller.borrow().view_mode() == ViewMode::Source {
                let (cursor, anchor) = {
                    let controller = shared.controller.borrow();
                    (
                        controller.global_to_window_local(controller.cursor()),
                        controller.global_to_window_local(controller.anchor()),
                    )
                };
                ui.invoke_apply_selection(cursor as i32, anchor as i32);
            }
            ui.invoke_scroll_to_caret();
        });
    }
}

fn apply_search_query(ui: &AppWindow, shared: &Shared) {
    let needle = ui.get_search_query().to_string();
    let selection_changed = {
        let mut controller = shared.controller.borrow_mut();
        let before = controller.selection();
        controller.set_search_query(
            needle.clone(),
            ui.get_search_case_sensitive(),
            ui.get_search_whole_word(),
        );
        controller.selection() != before
    };
    if selection_changed {
        // Reload only when the controller actually moved/collapsed the
        // selection. When the prefilled match is already selected, reloading
        // would clear the visible highlight until the next F3.
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    } else {
        refresh_status(ui, &shared.controller.borrow());
    }
}

fn step_search(ui: &AppWindow, shared: &Shared, backwards: bool) {
    let status = {
        let mut controller = shared.controller.borrow_mut();
        if backwards {
            controller.find_previous()
        } else {
            controller.find_next()
        }
    };
    if status.total > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    } else {
        refresh_status(ui, &shared.controller.borrow());
    }
}

fn close_search(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    shared.controller.borrow_mut().clear_search();
    restore_preview_after_search(ui, shared);
    ui.invoke_focus_editor();
    refresh_status(ui, &shared.controller.borrow());
}

fn reset_search_ui(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    ui.set_search_replace_mode(false);
    ui.set_search_query("".into());
    ui.set_search_replacement("".into());
    shared.controller.borrow_mut().clear_search();
    restore_preview_after_search(ui, shared);
}

fn replace_current(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.controller.borrow_mut().replace_current(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    } else {
        refresh_status(ui, &shared.controller.borrow());
    }
    ui.invoke_focus_search_input();
}

fn replace_all(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.controller.borrow_mut().replace_all(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    } else {
        refresh_status(ui, &shared.controller.borrow());
    }
    ui.invoke_focus_search_input();
}

fn search_key(ui: &AppWindow, shared: &Shared, text: &str, control: bool, shift: bool) -> bool {
    if text == "\u{001b}" {
        close_search(ui, shared);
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

fn replace_key(ui: &AppWindow, shared: &Shared, text: &str, control: bool, shift: bool) -> bool {
    if text == "\u{001b}" {
        close_search(ui, shared);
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

fn ensure_search_fits(ui: &AppWindow, shared: &Shared) {
    if ui.get_preview_visible() && ui.get_editor_width() < 600.0 {
        ui.set_preview_visible(false);
        shared.preview_auto_hidden.set(true);
    }
}

fn restore_preview_after_search(ui: &AppWindow, shared: &Shared) {
    if shared.preview_auto_hidden.replace(false) && !ui.get_preview_visible() {
        ui.set_preview_visible(true);
        refresh_preview_now(ui, shared);
    }
}

/// Recompute the outline and word count for the current document revision.
fn refresh_document_meta(ui: &AppWindow, shared: &Shared) {
    let (key, document_analysis) = {
        let controller = shared.controller.borrow();
        let key = (
            controller.document_serial(),
            controller.document().revision(),
        );
        if shared.meta_key.get() == Some(key) {
            drop(controller);
            refresh_outline_active(ui, shared);
            return;
        }
        (key, controller.analysis())
    };

    if shared
        .meta_key
        .get()
        .is_some_and(|(serial, _)| serial != key.0)
    {
        shared.outline_collapsed.borrow_mut().clear();
    }
    *shared.outline.borrow_mut() = document_analysis.outline;
    shared.meta_key.set(Some(key));
    ui.set_status_words(
        format!(
            "{} 词 · 约 {} 分钟",
            document_analysis.stats.words, document_analysis.stats.reading_minutes
        )
        .into(),
    );
    refresh_outline_model(ui, shared);
}

/// Rebuild the visible outline rows from the current collapse state.
fn refresh_outline_model(ui: &AppWindow, shared: &Shared) {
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
                text: item.text.as_str().into(),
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
    let cursor = shared.controller.borrow().cursor();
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

fn schedule_document_meta(ui: &AppWindow, shared: &Shared) {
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
    let Some(item) = shared.outline.borrow().get(index.max(0) as usize).cloned() else {
        return;
    };
    // Cancel a top-scroll animation from a previous click before moving.
    shared
        .top_scroll_generation
        .set(shared.top_scroll_generation.get().wrapping_add(1));
    shared
        .controller
        .borrow_mut()
        .jump_to(item.source_range.start);
    if shared.controller.borrow().view_mode() == ViewMode::Wysiwyg {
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
        let scroll = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().map(|layout| {
                let target_row = layout.row_for_offset(item.source_range.start);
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
    refresh_status(ui, &shared.controller.borrow());
}

fn start_top_scroll(ui: &AppWindow, shared: &Shared) {
    let generation = shared.top_scroll_generation.get().wrapping_add(1);
    shared.top_scroll_generation.set(generation);
    step_top_scroll(ui.as_weak(), shared.clone(), generation, 0);
}

fn step_top_scroll(weak: slint::Weak<AppWindow>, shared: Shared, generation: u64, attempt: u8) {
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
    let changed = shared.controller.borrow_mut().toggle_block_style(style);
    if changed {
        after_edit(ui, shared);
    } else {
        refresh_status(ui, &shared.controller.borrow());
        ui.invoke_focus_editor();
    }
}

pub(crate) fn apply_indent(ui: &AppWindow, shared: &Shared, outdent: bool) {
    let changed = shared.controller.borrow_mut().indent_selection(outdent);
    if changed {
        after_edit(ui, shared);
    } else {
        refresh_status(ui, &shared.controller.borrow());
        ui.invoke_focus_editor();
    }
}

pub(crate) fn after_edit(ui: &AppWindow, shared: &Shared) {
    if shared.controller.borrow().view_mode() == ViewMode::Wysiwyg {
        wysiwyg::after_document_change(ui, shared);
    } else {
        load_window(ui, shared, ScrollTarget::Caret);
    }
}

fn schedule_preview(ui: &AppWindow, shared: &Shared) {
    if !ui.get_preview_visible() {
        return;
    }
    let generation = shared.preview_generation.get().wrapping_add(1);
    shared.preview_generation.set(generation);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(PREVIEW_DEBOUNCE_MS), move || {
        if shared.preview_generation.get() != generation {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        refresh_preview_now(&ui, &shared);
    });
}

fn refresh_preview_now(ui: &AppWindow, shared: &Shared) {
    if !ui.get_preview_visible() {
        return;
    }
    let width = ui.get_preview_content_width();
    let width_changed = (width - shared.last_preview_width.get()).abs() >= 1.0;
    let updated = shared.controller.borrow_mut().refresh_preview();
    if !updated && !width_changed {
        return;
    }
    shared.last_preview_width.set(width);
    let status = {
        let controller = shared.controller.borrow();
        let Some(doc) = controller.preview() else {
            return;
        };
        format!("Markdown 预览 · {} 块", doc.block_count())
    };
    rebuild_preview(ui, shared, width);
    ui.set_preview_status(status.into());
}

fn rebuild_preview(ui: &AppWindow, shared: &Shared, width: f32) {
    let scroll_y = ui.get_preview_scroll_y();
    let rows = {
        let controller = shared.controller.borrow();
        let Some(doc) = controller.preview() else {
            return;
        };
        preview_model::rows(doc, width)
    };
    ui.set_preview_rows(ModelRc::new(VecModel::from(rows)));
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(0), move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_preview_scroll_y(scroll_y);
            // The virtualized ListView can take focus when it first lays out.
            // Keep keyboard input (typing, clipboard) in the editor unless a
            // search bar or modal dialog owns focus.
            if !ui.get_search_visible() && !ui.get_link_visible() && !ui.get_unsaved_visible() {
                ui.invoke_focus_editor();
            }
        }
    });
}

pub(crate) fn refresh_status(ui: &AppWindow, controller: &EditorController) {
    let status = controller.status();
    ui.set_window_title(controller.title().into());
    ui.set_status_path(status.path_label.into());
    ui.set_status_position(format!("Ln {}, Col {}", status.line, status.column).into());
    ui.set_status_selection(format!("Sel {}", status.selection_chars).into());
    ui.set_status_chars(format!("{} chars", status.char_count).into());
    ui.set_status_encoding(status.encoding.into());
    ui.set_status_line_ending(status.line_ending.into());
    ui.set_can_previous_window(controller.can_previous_window());
    ui.set_can_next_window(controller.can_next_window());
    ui.set_can_undo(controller.can_undo());
    ui.set_can_redo(controller.can_redo());
    ui.set_search_count(controller.search_status().label().into());
    ui.set_status_dirty(
        if status.dirty {
            "已修改"
        } else {
            "已保存"
        }
        .into(),
    );
    match controller.error_message() {
        Some(message) => {
            ui.set_error_message(message.into());
            ui.set_error_visible(true);
        }
        None => {
            ui.set_error_message("".into());
            ui.set_error_visible(false);
        }
    }

    if controller.view_mode() == ViewMode::Source
        && !ui.get_notice_suppressed()
        && controller.line_count() > controller.window_line_count()
    {
        ui.set_notice_message(
            format!(
                "窗口化编辑：当前显示第 {}–{} 行，共 {} 行；全选/复制仅作用于当前窗口；撤销/重做由编辑器历史处理。",
                controller.window_start_line(),
                controller.window_last_line(),
                controller.line_count()
            )
            .into(),
        );
        ui.set_notice_visible(true);
    } else {
        ui.set_notice_message("".into());
        ui.set_notice_visible(false);
    }
}

pub(crate) fn toggle_mode(ui: &AppWindow, shared: &Shared) {
    let mode = {
        let mut controller = shared.controller.borrow_mut();
        let mode = controller.toggle_view_mode();
        if mode == ViewMode::Source {
            let line = controller.line_col().line;
            controller.relocate_window_to_line(line);
        }
        mode
    };
    ui.set_source_mode(mode == ViewMode::Source);
    match mode {
        ViewMode::Source => load_window(ui, shared, ScrollTarget::Caret),
        ViewMode::Wysiwyg => {
            wysiwyg::rebuild(ui, shared);
            ui.invoke_focus_hidden();
        }
    }
}

fn load_window(ui: &AppWindow, shared: &Shared, target: ScrollTarget) {
    load_window_with_focus(ui, shared, target, true);
}

fn load_window_with_focus(
    ui: &AppWindow,
    shared: &Shared,
    target: ScrollTarget,
    focus_editor: bool,
) {
    if shared.controller.borrow().view_mode() == ViewMode::Wysiwyg {
        let generation = shared.load_generation.get().wrapping_add(1);
        shared.load_generation.set(generation);
        shared.suppress.set(false);
        ui.set_source_mode(false);
        wysiwyg::rebuild(ui, shared);
        match target {
            ScrollTarget::Top => ui.invoke_reset_wysiwyg_scroll(),
            ScrollTarget::Bottom => ui.invoke_scroll_bottom(),
            ScrollTarget::Caret => ui.invoke_scroll_to_caret(),
        }
        if focus_editor {
            ui.invoke_focus_hidden();
        }
        refresh_document_meta(ui, shared);
        return;
    }

    let generation = shared.load_generation.get().wrapping_add(1);
    shared.load_generation.set(generation);
    shared.suppress.set(true);

    let (text, cursor, anchor) = {
        let controller = shared.controller.borrow();
        (
            controller.window_text().to_owned(),
            controller.global_to_window_local(controller.cursor()),
            controller.global_to_window_local(controller.anchor()),
        )
    };
    ui.set_editor_text(text.into());
    ui.invoke_apply_selection(cursor as i32, anchor as i32);
    if focus_editor {
        ui.invoke_focus_editor();
    }
    refresh_status(ui, &shared.controller.borrow());
    refresh_document_meta(ui, shared);
    schedule_preview(ui, shared);

    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if shared.load_generation.get() != generation {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            match target {
                ScrollTarget::Top => ui.invoke_scroll_top(),
                ScrollTarget::Bottom => ui.invoke_scroll_bottom(),
                ScrollTarget::Caret => {}
            }
            if target == ScrollTarget::Caret {
                ui.invoke_scroll_to_caret();
            }
        }
        shared.suppress.set(false);
    });
}

fn schedule_rebalance(ui: &AppWindow, shared: &Shared) {
    if shared.suppress.get() || shared.rebalance_scheduled.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        shared.rebalance_scheduled.set(false);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.suppress.get() {
            return;
        }
        let (cursor, anchor) = (
            ui.get_editor_cursor().max(0) as usize,
            ui.get_editor_anchor().max(0) as usize,
        );
        let rebalanced = {
            let mut controller = shared.controller.borrow_mut();
            controller.update_cursor_from_window(cursor, anchor);
            controller.rebalance_window()
        };
        if rebalanced {
            load_window(&ui, &shared, ScrollTarget::Caret);
        } else {
            refresh_status(&ui, &shared.controller.borrow());
        }
    });
}

fn schedule_edge_swap(ui: &AppWindow, shared: &Shared) {
    if shared.suppress.get() || shared.edge_swap_scheduled.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        shared.edge_swap_scheduled.set(false);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.suppress.get() || shared.controller.borrow().pending_action().is_some() {
            return;
        }

        let (line, start, last, can_previous, can_next, has_selection) = {
            let controller = shared.controller.borrow();
            (
                controller.line_col().line,
                controller.window_start_line(),
                controller.window_last_line(),
                controller.can_previous_window(),
                controller.can_next_window(),
                !controller.selection().is_empty(),
            )
        };
        if has_selection {
            return;
        }

        if line >= last && can_next {
            if shared.controller.borrow_mut().next_window() {
                load_window(&ui, &shared, ScrollTarget::Top);
                shared.last_scroll_y.set(0.0);
            }
        } else if line <= start && can_previous && shared.controller.borrow_mut().previous_window()
        {
            load_window(&ui, &shared, ScrollTarget::Bottom);
        }
    });
}
