//! Editor keyboard, formatting, link, table, row and clipboard callbacks.

use super::*;

pub(crate) fn install_editor_callbacks(ui: &AppWindow, shared: &Shared, ime_timer: &Rc<Timer>) {
    ui.on_tabs_viewport_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let active = shared.tabs.borrow().active_index();
            keep_active_tab_visible(&ui, &shared, active);
        }
    });

    ui.on_tabs_wheel_scrolled({
        let weak = ui.as_weak();
        move |delta| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if ui.get_tab_stacking() {
                return;
            }
            let Some(scroll_x) = tab_wheel_target(
                delta,
                ui.get_tabs_scroll_x(),
                ui.get_tabs_visible_width(),
                ui.get_tabs_content_width(),
            ) else {
                return;
            };
            ui.set_tabs_scroll_x(scroll_x);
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

    ui.on_link_open_confirmed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_link_visible(false);
            let url = shared.tabs.borrow_mut().take_pending_link();
            if let Some(url) = url
                && let Err(error) = opener::open_external(&url)
            {
                shared.tabs.borrow_mut().set_error(error.user_message());
            }
            ui.invoke_focus_editor();
            refresh_ui_status(&ui, &shared);
        }
    });

    ui.on_wysiwyg_viewport_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |height| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !height.is_finite() || height <= 1.0 {
                return;
            }
            // Height changes arrive during layout (window resize, search bar,
            // child nodes panel). Defer the model edit until after the pass
            // so the `ListView` is not mutated while it computes its viewport.
            let weak = ui.as_weak();
            let shared = shared.clone();
            Timer::single_shot(Duration::from_millis(0), move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                wysiwyg::update_tail_padding(&ui, &shared);
            });
        }
    });

    ui.on_wysiwyg_content_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if has_pending_folder_search_scroll(&shared) {
                on_editor_content_resized(&ui, &shared);
                return;
            }
            if !wysiwyg::has_pending_click_anchor(&shared) {
                return;
            }
            // The callback runs while `ListView` is computing its content
            // height; defer the pointer-click pixel correction so it does not
            // create a layout/callback chain.
            let weak = weak.clone();
            let shared = shared.clone();
            Timer::single_shot(Duration::from_millis(0), move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                wysiwyg::apply_pending_click_anchor(&ui, &shared);
            });
        }
    });

    ui.on_wysiwyg_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |width| {
            let Some(_ui) = weak.upgrade() else {
                return;
            };
            let width = width.max(0.0);
            if !width.is_finite() || width <= 1.0 {
                return;
            }
            let previous = shared.wysiwyg_viewport_width.replace(width);
            if !shared.settings.borrow().editor.word_wrap {
                return;
            }
            if (previous - width).abs() < 0.5 {
                return;
            }
            let generation = shared.wysiwyg_resize_generation.get().wrapping_add(1);
            shared.wysiwyg_resize_generation.set(generation);
            let weak = weak.clone();
            let shared = shared.clone();
            Timer::single_shot(
                Duration::from_millis(WYSIWYG_RESIZE_DEBOUNCE_MS),
                move || {
                    if shared.wysiwyg_resize_generation.get() != generation {
                        return;
                    }
                    let Some(ui) = weak.upgrade() else {
                        return;
                    };
                    let width = shared.wysiwyg_viewport_width.get();
                    wysiwyg::rewrap(&ui, &shared, Some(width));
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
            shared.tabs.borrow_mut().cancel_pending_link();
            ui.set_link_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(&ui, &shared);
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

    ui.on_mode_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_mode(&ui, &shared);
            }
        }
    });

    ui.on_read_only_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                // The checkable button flips the bound property before invoking
                // this callback; apply that value to the controller.
                let read_only = ui.get_read_only();
                wysiwyg::apply_read_only(&ui, &shared, read_only);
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
                clear_folder_selection(&shared);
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

    ui.on_link_heading_move({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |delta| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::move_link_heading(&ui, &shared, delta);
            }
        }
    });

    ui.on_link_heading_chosen({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::choose_link_heading(&ui, &shared, index);
            }
        }
    });

    ui.on_link_url_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::refresh_link_heading_suggestions(&ui, &shared, text.as_str());
            }
        }
    });

    ui.on_inline_link_suggestion_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::apply_inline_link_completion(&ui, &shared, index);
            }
        }
    });

    ui.on_row_pointer({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y, shift, control| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::handle_row_pointer(&ui, &shared, row, x, y, shift, control);
            }
        }
    });

    ui.on_editor_pane_pointer({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |y, shift, control| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::handle_pane_pointer(&ui, &shared, y, shift, control);
            }
        }
    });

    ui.on_task_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::toggle_task_at_visual(&ui, &shared, row);
            }
        }
    });

    ui.on_footnote_definition_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |visual| {
            if let Some(ui) = weak.upgrade() {
                clear_folder_selection(&shared);
                ui.invoke_focus_editor();
                wysiwyg::footnote_definition_clicked(&ui, &shared, visual);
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

    ui.on_selection_drag_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |x, y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_selection_drag_viewport(&ui, &shared, x, y);
            }
        }
    });

    ui.on_row_hover({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_hover(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_hover_exit({
        let weak = ui.as_weak();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_hover_exit(&ui, row);
            }
        }
    });

    ui.on_row_release({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_release(&ui, &shared);
            }
        }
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

    ui.on_row_middle_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_middle_click(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_context_menu_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, window_x, window_y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_context_menu(&ui, &shared, row, x, window_x, window_y);
            }
        }
    });

    ui.on_copy_markdown_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_markdown_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_copy_plain_text_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_plain_text(&ui, &shared);
            }
        }
    });

    ui.on_context_cut_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::cut_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_paste_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::paste_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_select_all_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::select_all_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_find_selected_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                find_selected_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_insert_image_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_image_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_insert_table_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_table_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_open_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::open_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_refresh_image_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::refresh_image_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_copy_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_edit_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::edit_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_remove_link_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::remove_link_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_insert_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_table_row_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_insert_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::insert_table_column_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_delete_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_row_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_delete_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_column_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_table_select_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::select_table_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_context_task_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::toggle_context_task(&ui, &shared);
            }
        }
    });

    ui.on_table_add_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::add_table_row(&ui, &shared, row);
            }
        }
    });

    ui.on_table_add_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::add_table_column(&ui, &shared, row);
            }
        }
    });

    ui.on_table_delete_row_at_cursor_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_row_at_cursor(&ui, &shared);
            }
        }
    });

    ui.on_table_delete_column_at_cursor_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_column_at_cursor(&ui, &shared);
            }
        }
    });

    ui.on_editor_key({
        let weak = ui.as_weak();
        let shared = shared.clone();
        let ime_timer = ime_timer.clone();
        move |text, control, shift, alt| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            handle_editor_key_event(&ui, &shared, &ime_timer, text.as_str(), control, shift, alt)
        }
    });

    ui.on_hidden_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() {
                return;
            }
            wysiwyg::handle_hidden_edited(&ui, &shared, text.as_str());
        }
    });

    ui.on_hidden_preedit_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() {
                return;
            }
            wysiwyg::handle_hidden_preedit(&ui, &shared, text.as_str());
        }
    });
}
