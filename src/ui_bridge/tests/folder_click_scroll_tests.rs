use super::*;

#[test]
fn clicking_active_folder_row_and_link_text_keeps_editor_viewport() {
    i_slint_backend_testing::init_integration_test_with_mock_time();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("note.md");
    std::fs::write(&note, "line\n".repeat(200)).unwrap();
    let rich = root.join("rich.md");
    let mut source = String::new();
    for index in 0..130 {
        if index % 5 == 0 {
            source.push_str(&format!("## Heading {index}\n"));
        } else if index == 11 {
            source.push_str("[first long link](https://example.com/one/two/three/four/five/six/seven/eight/nine/ten/eleven/twelve/thirteen/fourteen/fifteen/sixteen/seventeen/eighteen/nineteen/twenty/twentyone/twentytwo/twentythree/twentyfour/twentyfive/twentysix/twentyseven/twentyeight/twentynine/thirty/one/two/three/four/five/six/seven/eight/nine/ten/eleven/twelve/thirteen/fourteen/fifteen/sixteen/seventeen/eighteen/nineteen/twenty/twentyone/twentytwo/twentythree/twentyfour/twentyfive/twentysix/twentyseven/twentyeight/twentynine/thirty)\n");
        } else if index == 52 {
            source.push_str("see [second long link](https://example.com/some/very/long/url/that/wraps-around/on/a/narrow/viewport/and/more/very/long/path/segments/to/force/multiple/wrapped/lines/for/test)\n");
        } else {
            source.push_str(&format!("plain line {index}\n"));
        }
    }
    std::fs::write(&rich, &source).unwrap();
    let meta = root.join("meta.md");
    let mut meta_source = String::from("---\ntitle: demo\ntags:\n  - a\n  - b\n---\n");
    for index in 0..80 {
        meta_source.push_str(&format!("body line {index}\n"));
    }
    std::fs::write(&meta, &meta_source).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.reveal(&note);
    let shared = Shared::new(manager, Settings::default(), tree, Some(root.clone()));
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(700.0, 800.0));
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    assert!(
        ui.get_editor_content_height() > ui.get_editor_visible_height(),
        "the test document must be scrollable"
    );
    ui.set_wysiwyg_scroll_y(-500.0);
    let row = (0..shared.folder_model.row_count())
        .find(|index| shared.folder_model.row_data(*index).unwrap().active)
        .expect("active row");
    activate_folder_row(&ui, &shared, row as i32);
    assert_eq!(
        ui.get_wysiwyg_scroll_y(),
        -500.0,
        "clicking the active file must keep the editor viewport"
    );
    assert_eq!(shared.tabs.borrow().active_view().wysiwyg_scroll, -500.0);

    // Clicking a link reflows that active row and collapses the previously
    // active link above the viewport. The row model must adjust in place
    // instead of resetting and restoring an average-height scroll target.
    shared.tabs.borrow_mut().open_in_new_tab(&rich).unwrap();
    let first_link = source.find("first long").unwrap();
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .update_cursor(first_link, first_link);
    load_active_tab(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let viewport_anchor = |ui: &AppWindow, shared: &Shared| -> (usize, f32) {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let rows_at = ui.get_editor_estimate_rows().max(1) as f32;
        let average = (ui.get_editor_content_height() / rows_at).max(1.0);
        let scroll = -ui.get_wysiwyg_scroll_y();
        let derived = (scroll / average).floor().max(0.0) as usize;
        let reported = ui.get_editor_first_row();
        let (visual, within) = if reported >= 0 && (reported as f32 - derived as f32).abs() <= 2.0 {
            (reported as usize, ui.get_editor_first_offset().max(0.0))
        } else {
            (derived, (scroll - average * derived as f32).max(0.0))
        };
        let (source_row, line) = layout.row_for_visual(visual).unwrap();
        let info = layout.row(source_row);
        (info.source_start() + info.visual_line(line).start, within)
    };
    ui.set_wysiwyg_scroll_y(-1200.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let before = viewport_anchor(&ui, &shared);
    let target = source.find("second long").unwrap();
    let (target_visual, x) = {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let row = layout.row_for_offset(target);
        let info = layout.row(row);
        let local = target - info.source_start();
        (info.visual_start(), info.x_at_local_visible(local + 2, &[]))
    };
    wysiwyg::handle_row_pointer(&ui, &shared, target_visual as i32, x, 0.0, false, false);
    wysiwyg::handle_row_release(&ui, &shared);
    let cursor = shared.tabs.borrow().cursor();
    assert!(
        cursor >= target && cursor <= target + "second long".len(),
        "the click must place the caret inside the target link"
    );
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let after = viewport_anchor(&ui, &shared);
    assert_eq!(
        after.0, before.0,
        "clicking a link must keep the viewport top source line"
    );
    assert!(
        (after.1 - before.1).abs() < 0.5,
        "clicking a link must not shift the viewport within-row offset: {before:?} -> {after:?}"
    );

    // Right-clicking a visible row near the bottom of the viewport moves
    // the caret for the context menu. It must not run the caret-reveal
    // scroll (which uses the average-height coordinate space).
    ui.set_wysiwyg_scroll_y(-1200.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let before_context = viewport_anchor(&ui, &shared);
    let context_visual = {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let rows_at = ui.get_editor_estimate_rows().max(1) as f32;
        let average = (ui.get_editor_content_height() / rows_at).max(1.0);
        let top = (-ui.get_wysiwyg_scroll_y() / average).floor() as usize;
        let visible_rows = (ui.get_editor_visible_height() / average).floor() as usize;
        (top + visible_rows.saturating_sub(1)).min(layout.visual_line_count() - 1)
    };
    wysiwyg::handle_row_context_menu(&ui, &shared, context_visual as i32, 30.0, 100.0, 300.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let after_context = viewport_anchor(&ui, &shared);
    assert_eq!(
        after_context.0, before_context.0,
        "right-clicking a visible row must keep the viewport top source line"
    );
    assert!(
        (after_context.1 - before_context.1).abs() < 0.5,
        "right-clicking a visible row must not scroll the caret into view"
    );
    assert!(ui.get_context_menu_visible());
    wysiwyg::copy_link_from_menu(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let after_menu_copy = viewport_anchor(&ui, &shared);
    assert_eq!(
        after_menu_copy.0, before_context.0,
        "context-menu copy must keep the viewport top source line"
    );
    assert!(
        (after_menu_copy.1 - before_context.1).abs() < 0.5,
        "context-menu copy must not scroll the caret into view"
    );
    wysiwyg::dismiss_context_menu(&ui, &shared);

    // Clicking the front-matter header while the caret is far below the
    // viewport toggles the card without scrolling to that caret.
    shared.tabs.borrow_mut().open_in_new_tab(&meta).unwrap();
    let meta_cursor = meta_source.find("body line 60").unwrap();
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .update_cursor(meta_cursor, meta_cursor);
    load_active_tab(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert_eq!(ui.get_wysiwyg_scroll_y(), 0.0);
    wysiwyg::handle_row_pointer(&ui, &shared, 0, 20.0, 0.0, false, false);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    assert_eq!(
        ui.get_wysiwyg_scroll_y(),
        0.0,
        "clicking the front-matter header must not jump to an off-screen caret"
    );
    assert!(
        !shared
            .wysiwyg
            .borrow()
            .layout
            .as_ref()
            .unwrap()
            .metadata()
            .unwrap()
            .collapsed,
        "the header click must expand the front-matter card"
    );

    // Clicking a tall diagram card partially scrolled above the viewport
    // must keep the viewport document position. Resetting the lazy row
    // model here would clear the visible instances while Slint keeps its
    // cached average height, triggering a random seek and scroll jump.
    let diagram_note = root.join("diagram.md");
    let mut diagram = String::from("flowchart TD\n");
    for index in 0..40 {
        diagram.push_str(&format!("    N{index}[节点 {index}]\n"));
        if index > 0 {
            diagram.push_str(&format!("    N{} --> N{index}\n", index - 1));
        }
    }
    diagram.push_str("    N0 --> N39\n");
    let diagram_source = format!(
        "intro\n```mermaid\n{}```\n{}",
        diagram,
        "below\n".repeat(200)
    );
    std::fs::write(&diagram_note, &diagram_source).unwrap();
    shared
        .tabs
        .borrow_mut()
        .open_in_new_tab(&diagram_note)
        .unwrap();
    load_active_tab(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let card_row = {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        (0..layout.row_count())
            .find(|&row| layout.diagram_display(row).is_some())
            .expect("rendered diagram card")
    };
    let card_visual = shared
        .wysiwyg
        .borrow()
        .layout
        .as_ref()
        .unwrap()
        .visual_for_row(card_row);
    ui.set_wysiwyg_scroll_y(-1100.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let viewport_visual_top = |ui: &AppWindow, shared: &Shared| -> (usize, f32, f32) {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let visual = ui.get_editor_first_row().max(0) as usize;
        let offset = ui.get_editor_first_offset();
        let (row, _line) = layout.row_for_visual(visual).expect("visible row");
        let top = layout.row(row).top();
        (row, offset, top + offset)
    };
    let (before_row, before_offset, before_y) = viewport_visual_top(&ui, &shared);
    assert_eq!(before_row, card_row, "viewport top must be inside the card");
    assert!(
        before_offset > 0.0,
        "card row must be partially above the viewport"
    );
    let resets_before = shared.wysiwyg.borrow().rows_model.reset_count();
    wysiwyg::handle_row_pointer(&ui, &shared, card_visual as i32, 20.0, 0.0, false, false);
    wysiwyg::handle_row_release(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert!(
        shared
            .wysiwyg
            .borrow()
            .layout
            .as_ref()
            .unwrap()
            .diagram_display(card_row)
            .is_none(),
        "clicking the card must expand its source rows"
    );
    assert_eq!(
        shared.wysiwyg.borrow().rows_model.reset_count(),
        resets_before,
        "toggling a diagram card must update rows incrementally, not reset the ListView model"
    );
    let (_, _, after_y) = viewport_visual_top(&ui, &shared);
    assert!(
        (after_y - before_y).abs() <= 1.0,
        "clicking a partially visible diagram card must keep the viewport document position: {before_y} -> {after_y}"
    );
}
