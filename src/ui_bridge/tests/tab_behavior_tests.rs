use super::*;

fn setup(text: &str, cursor: usize) -> (AppWindow, Shared) {
    i_slint_backend_testing::init_no_event_loop();
    let mut manager = TabManager::new();
    {
        let controller = manager.active_mut();
        assert!(controller.on_full_text_edited_with_cursor(text.to_owned(), cursor, cursor));
        controller.update_cursor(cursor, cursor);
    }
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let ui = AppWindow::new().unwrap();
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    wysiwyg::rebuild(&ui, &shared);
    (ui, shared)
}

fn press_tab(ui: &AppWindow, shared: &Shared, shift: bool) -> bool {
    wysiwyg::handle_key(ui, shared, "\t", false, shift, false)
}

#[test]
fn selecting_multiple_paragraphs_reveals_markdown_markers_without_editing() {
    let source = "first\n\n# 标题\n\n**粗体** 结尾\n";
    let (ui, shared) = setup(source, 0);
    let before = shared.tabs.borrow().document().text().to_owned();
    let heading = source.find("标题").unwrap();
    let bold_text = source.find("粗体").unwrap();
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .update_cursor(bold_text + "粗体".len(), heading);
    wysiwyg::update_selection(&shared);
    wysiwyg::sync_caret(&ui, &shared);

    let rows = shared.wysiwyg.borrow().rows_model.clone();
    let visible = |index: usize| -> String {
        rows.row_data(index)
            .expect("row")
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect()
    };
    assert_eq!(visible(2), "# 标题");
    assert_eq!(visible(4), "**粗体** 结尾");
    assert_eq!(shared.tabs.borrow().document().text(), before);

    shared.tabs.borrow_mut().active_mut().update_cursor(0, 0);
    wysiwyg::update_selection(&shared);
    wysiwyg::sync_caret(&ui, &shared);
    assert_eq!(visible(2), "标题");
    assert_eq!(visible(4), "粗体 结尾");
}

#[test]
fn tab_at_a_normal_line_start_after_a_blank_line_creates_indented_code() {
    let (ui, shared) = setup("first\n\nsecond\n", "first\n\n".len());
    assert!(press_tab(&ui, &shared, false));
    assert_eq!(
        shared.tabs.borrow().active().document().text(),
        "first\n\n    second\n"
    );
    assert!(ui.get_status_hint().is_empty());
    let row = shared.wysiwyg.borrow().rows_model.row_data(2).unwrap();
    assert_eq!(row.kind.as_str(), "code");
    assert_eq!(row.indent_guides.row_count(), 0);
    assert!(press_tab(&ui, &shared, true));
    assert_eq!(
        shared.tabs.borrow().active().document().text(),
        "first\n\nsecond\n"
    );
}

#[test]
fn tab_on_a_whitespace_only_line_keeps_a_visible_indent_guide() {
    let (ui, shared) = setup("first\n\nsecond\n", "first\n".len());
    assert!(press_tab(&ui, &shared, false));
    assert_eq!(
        shared.tabs.borrow().active().document().text(),
        "first\n    \nsecond\n"
    );
    let row = shared.wysiwyg.borrow().rows_model.row_data(1).unwrap();
    assert_eq!(row.indent_guides.row_count(), 1);
}

#[test]
fn tab_in_a_read_only_view_is_reported_without_changing_text() {
    let (ui, shared) = setup("plain\n", 0);
    assert!(shared.tabs.borrow_mut().active_mut().set_read_only(true));
    wysiwyg::rebuild(&ui, &shared);
    assert!(press_tab(&ui, &shared, false));
    assert_eq!(shared.tabs.borrow().active().document().text(), "plain\n");
    assert!(!ui.get_status_hint().is_empty());
}

#[test]
fn tab_before_a_structural_marker_warns_about_block_change() {
    let (ui, shared) = setup("- item\n", 0);
    assert!(press_tab(&ui, &shared, false));
    assert_eq!(
        shared.tabs.borrow().active().document().text(),
        "    - item\n"
    );
    assert!(!ui.get_status_hint().is_empty());
}

#[test]
fn tab_at_the_last_table_cell_reports_the_boundary_without_editing() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let cursor = source.find('2').unwrap();
    let (ui, shared) = setup(source, cursor);
    assert!(press_tab(&ui, &shared, false));
    assert_eq!(shared.tabs.borrow().active().document().text(), source);
    assert!(!ui.get_status_hint().is_empty());
}

#[test]
fn tab_accepts_inline_completion_as_one_action() {
    let source = "# Heading\n\n[x](#";
    let (ui, shared) = setup(source, source.len());
    wysiwyg::refresh_inline_link_completion(&ui, &shared);
    assert!(shared.inline_link_model.row_count() > 0);
    assert!(press_tab(&ui, &shared, false));
    assert_eq!(
        shared.tabs.borrow().active().document().text(),
        "# Heading\n\n[x](#heading"
    );
    assert_eq!(shared.inline_link_model.row_count(), 0);
}

#[test]
fn outdent_without_indentation_reports_a_hint_without_a_transaction() {
    let (ui, shared) = setup("plain\n", 0);
    let undo = shared.tabs.borrow().active().can_undo();
    assert!(press_tab(&ui, &shared, true));
    assert_eq!(shared.tabs.borrow().active().document().text(), "plain\n");
    assert_eq!(shared.tabs.borrow().active().can_undo(), undo);
    assert!(!ui.get_status_hint().is_empty());
}
