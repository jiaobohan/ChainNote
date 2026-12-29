use super::*;
use chainnote::app::folder_search::{FolderSearchMatch, FolderSearchOutcome, FolderSearchStats};
use chainnote::core::document::LineIndex;

fn match_row(line: usize) -> FolderSearchMatch {
    FolderSearchMatch {
        line,
        column: 0,
        length: 6,
        preview_prefix: String::new(),
        preview_match: "needle".to_owned(),
        preview_suffix: String::new(),
    }
}

#[test]
fn results_from_stale_generations_are_discarded() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);
    let ui = AppWindow::new().unwrap();
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    sync_folder_search_root(&ui, &shared);
    shared.folder_search.borrow_mut().query = SearchQuery::new("needle", true, false);
    let generation = shared.folder_search.borrow().generation;
    let file = FolderSearchFile {
        path: root.join("note.md"),
        matches: vec![match_row(0)],
        from_buffer: false,
    };
    push_folder_search_message(FolderSearchMessage {
        generation: generation.wrapping_sub(1),
        kind: FolderSearchMessageKind::File(file.clone()),
    });
    drain_folder_search_results(&ui, &shared);
    assert_eq!(shared.folder_search_model.row_count(), 0);
    assert!(shared.folder_search.borrow().rows.is_empty());

    push_folder_search_message(FolderSearchMessage {
        generation,
        kind: FolderSearchMessageKind::File(file),
    });
    push_folder_search_message(FolderSearchMessage {
        generation,
        kind: FolderSearchMessageKind::Done(FolderSearchOutcome {
            stats: FolderSearchStats {
                scanned_files: 1,
                matched_files: 1,
                matches: 1,
                ..FolderSearchStats::default()
            },
            truncated: false,
            cancelled: false,
        }),
    });
    drain_folder_search_results(&ui, &shared);
    assert_eq!(shared.folder_search_model.row_count(), 2);
    let header = shared.folder_search_model.row_data(0).unwrap();
    assert_eq!(header.kind, 0);
    assert_eq!(header.relative_path, "note.md");
    let matched = shared.folder_search_model.row_data(1).unwrap();
    assert_eq!(matched.kind, 1);
    assert_eq!(matched.line, "1");
    assert_eq!(matched.matched, "needle");
    let state = shared.folder_search.borrow();
    assert!(state.done);
    assert_eq!(state.stats.matches, 1);
    drop(state);
    assert!(!ui.get_folder_search_status().is_empty());
}

#[test]
fn truncated_and_skipped_counts_reach_status_and_model_rows_stay_aligned() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);
    let ui = AppWindow::new().unwrap();
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    sync_folder_search_root(&ui, &shared);
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.result_limit = 123;
    }
    let generation = shared.folder_search.borrow().generation;
    let file = FolderSearchFile {
        path: root.join("dir").join("note.md"),
        matches: vec![match_row(0), match_row(1)],
        from_buffer: true,
    };
    push_folder_search_message(FolderSearchMessage {
        generation,
        kind: FolderSearchMessageKind::File(file),
    });
    push_folder_search_message(FolderSearchMessage {
        generation,
        kind: FolderSearchMessageKind::Done(FolderSearchOutcome {
            stats: FolderSearchStats {
                scanned_files: 3,
                matched_files: 1,
                matches: 2,
                skipped_binary: 1,
                skipped_large: 1,
                skipped_encoding: 1,
                read_errors: 1,
            },
            truncated: true,
            cancelled: false,
        }),
    });
    drain_folder_search_results(&ui, &shared);
    assert_eq!(shared.folder_search_model.row_count(), 3);
    assert_eq!(shared.folder_search.borrow().rows.len(), 3);
    let header = shared.folder_search_model.row_data(0).unwrap();
    assert_eq!(header.relative_path, "dir/note.md");
    assert!(header.unsaved);
    let status = ui.get_folder_search_status().to_string();
    assert!(
        status.contains("4"),
        "skipped total must be visible: {status}"
    );
    assert!(
        status.contains("2") && status.contains('·'),
        "truncated/search counts must be visible: {status}"
    );
    assert!(
        status.contains("123") && !status.contains("1000"),
        "truncation feedback must show the configured limit and that scanning stopped: {status}"
    );
}

#[test]
fn locate_match_prefers_exact_line_then_falls_back_to_nearest_match() {
    let text = "alpha beta\nneedle here\nneedle again\n";
    let line_index = LineIndex::new(text);
    let matcher = LiteralMatcher::new(&SearchQuery::new("needle", true, false)).unwrap();
    let target = |line, column| FolderSearchRowTarget {
        path: PathBuf::new(),
        line,
        column,
    };
    assert_eq!(
        locate_folder_search_match(text, &line_index, &target(1, 0), &matcher),
        Some(11..17)
    );
    // A shifted column still resolves to the match on the same line.
    assert_eq!(
        locate_folder_search_match(text, &line_index, &target(2, 4), &matcher),
        Some(23..29)
    );
    // A removed line falls back to the nearest remaining mention.
    assert_eq!(
        locate_folder_search_match(text, &line_index, &target(10, 0), &matcher),
        Some(23..29)
    );
}

#[test]
fn dirty_overrides_only_include_saved_dirty_tabs_inside_the_root() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let inside = root.join("note.md");
    let nested = root.join("dir").join("child.md");
    std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
    std::fs::write(&inside, "disk\n").unwrap();
    std::fs::write(&nested, "child disk\n").unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&inside).unwrap();
    manager
        .active_mut()
        .on_full_text_edited_with_cursor("draft needle\n".to_owned(), 13, 13);
    assert!(manager.active().is_dirty());
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let snapshot = shared.tabs.borrow().active().document().text_snapshot();
    let overrides = collect_dirty_overrides(&shared, &root);
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].path, inside);
    assert_eq!(overrides[0].text.as_str(), "draft needle\n");
    assert!(
        std::sync::Arc::ptr_eq(&overrides[0].text, &snapshot),
        "dirty overrides must share the document text instead of copying on the UI thread"
    );
}

#[test]
fn search_pane_only_opens_when_a_folder_is_open() {
    i_slint_backend_testing::init_no_event_loop();
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        FolderTree::default(),
        None,
    );
    let ui = AppWindow::new().unwrap();
    open_folder_search(&ui, &shared);
    assert!(!ui.get_folder_search_visible());
    assert!(!ui.get_status_hint().is_empty());
    toggle_folder_search(&ui, &shared);
    assert!(!ui.get_folder_search_visible());
    assert!(!ui.get_status_hint().is_empty());
}

#[test]
fn model_rows_are_appended_in_bounded_batches_without_losing_alignment() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);
    let ui = AppWindow::new().unwrap();
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    sync_folder_search_root(&ui, &shared);
    shared.folder_search.borrow_mut().query = SearchQuery::new("needle", true, false);
    let generation = shared.folder_search.borrow().generation;
    let match_count = FOLDER_SEARCH_DRAIN_MAX_ROWS + 51;
    let file = FolderSearchFile {
        path: root.join("many.md"),
        matches: (0..match_count).map(match_row).collect(),
        from_buffer: false,
    };
    push_folder_search_message(FolderSearchMessage {
        generation,
        kind: FolderSearchMessageKind::File(file),
    });
    drain_folder_search_results(&ui, &shared);
    assert_eq!(
        shared.folder_search_model.row_count(),
        FOLDER_SEARCH_DRAIN_MAX_ROWS,
        "one drain must not append more than the per-frame row budget"
    );
    assert_eq!(
        shared.folder_search.borrow().rows.len(),
        FOLDER_SEARCH_DRAIN_MAX_ROWS
    );
    assert!(
        !shared.folder_search.borrow().pending_rows.is_empty(),
        "remaining rows must stay queued for the next frame"
    );
    drain_folder_search_results(&ui, &shared);
    assert_eq!(
        shared.folder_search_model.row_count(),
        match_count + 1,
        "the next drain must flush the remaining rows including the file header"
    );
    assert_eq!(
        shared.folder_search.borrow().rows.len(),
        shared.folder_search_model.row_count()
    );
    assert!(shared.folder_search.borrow().pending_rows.is_empty());
}

#[test]
fn new_search_captures_configured_result_limit_from_settings() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let settings = Settings {
        search: chainnote::app::settings::SearchSettings { max_results: 77 },
        ..Settings::default()
    };
    let shared = Shared::new(TabManager::new(), settings, tree, None);
    let ui = AppWindow::new().unwrap();
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    ui.set_folder_search_visible(true);
    ui.set_folder_search_query("needle".into());
    sync_folder_search_root(&ui, &shared);
    schedule_folder_search(&ui, &shared);
    let state = shared.folder_search.borrow();
    assert_eq!(state.result_limit, 77);
    assert_eq!(state.query.needle, "needle");
    assert!(state.scheduled);
    drop(state);
    cancel_folder_search(&shared);
    assert_eq!(
        shared.folder_search.borrow().result_limit,
        77,
        "cancelling must not drop the captured configured limit"
    );
}

#[test]
fn opening_and_closing_search_preserves_the_tree_visibility() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);
    let ui = AppWindow::new().unwrap();
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    ui.set_folder_sidebar_visible(false);

    open_folder_search(&ui, &shared);
    assert!(ui.get_folder_search_visible());
    assert!(
        !ui.get_folder_sidebar_visible(),
        "opening search must not mark the hidden file tree as visible"
    );
    close_folder_search(&ui, &shared);
    assert!(!ui.get_folder_search_visible());
    assert!(
        !ui.get_folder_sidebar_visible(),
        "closing search must keep the file tree hidden when it was hidden before"
    );

    ui.set_folder_sidebar_visible(true);
    open_folder_search(&ui, &shared);
    assert!(ui.get_folder_search_visible());
    assert!(ui.get_folder_sidebar_visible());
    close_folder_search(&ui, &shared);
    assert!(!ui.get_folder_search_visible());
    assert!(
        ui.get_folder_sidebar_visible(),
        "closing search must restore a previously visible file tree"
    );
}

#[test]
fn jumping_to_a_search_result_keeps_the_viewport_after_deferred_tab_restore() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("note.md");
    let mut text = String::new();
    let mut match_line = 0;
    for index in 0..400 {
        if index == 260 {
            text.push_str("needle target line\n");
            match_line = index;
        } else {
            text.push_str(&format!("plain line {index}\n"));
        }
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        tree,
        Some(root.clone()),
    );
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: match_line,
            column: 0,
        });
        state.done = true;
    }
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
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));

    activate_folder_search_result(&ui, &shared, 0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let settled = ui.get_wysiwyg_scroll_y();
    assert!(
        settled < -100.0,
        "deferred jump must land after ListView settles: {settled}"
    );
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert!(
        (ui.get_wysiwyg_scroll_y() - settled).abs() < 1.0,
        "later timers must not move the viewport after the jump"
    );

    // Clicking a visible plain row after the jump must not move the viewport
    // or reintroduce a scroll restore.
    let click_visual = {
        let tabs = shared.tabs.borrow();
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().expect("layout");
        layout.visual_for_offset(tabs.active().selection().start) + 2
    };
    wysiwyg::handle_row_pointer(&ui, &shared, click_visual as i32, 20.0, 0.0, false, false);
    wysiwyg::handle_row_release(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let after_click = ui.get_wysiwyg_scroll_y();
    assert!(
        (after_click - settled).abs() < 1.0,
        "clicking the page after a result jump must keep the viewport: {settled} -> {after_click}"
    );
    assert!(shared.folder_search.borrow().pending_scroll.is_none());
}

#[test]
fn clicking_after_a_code_block_result_jump_keeps_the_viewport() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("code.md");
    let mut text = String::new();
    for index in 0..120 {
        text.push_str(&format!("plain line {index}\n"));
    }
    // Blank line + four-space indentation makes a real indented code block.
    // The wrapped line reveals its hidden indent on the active row (two visual
    // lines) and collapses to one line when the caret clicks elsewhere.
    text.push('\n');
    text.push_str("    needle");
    text.push_str(&"x".repeat(55));
    text.push('\n');
    for index in 121..260 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        tree,
        Some(root.clone()),
    );
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: 121,
            column: 4,
        });
        state.done = true;
    }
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
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));

    activate_folder_search_result(&ui, &shared, 0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let before = ui.get_wysiwyg_scroll_y();
    assert!(
        before < -100.0,
        "jump must scroll to the code line: {before}"
    );
    let (click_visual, lines_before) = {
        let tabs = shared.tabs.borrow();
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let row = layout.row_for_offset(tabs.active().selection().start);
        (
            layout.visual_for_row(row) + 10,
            layout.row(row).line_count(),
        )
    };
    assert!(
        lines_before > 1,
        "fixture must wrap the active code line so leaving it changes height"
    );

    wysiwyg::handle_row_pointer(&ui, &shared, click_visual as i32, 20.0, 0.0, false, false);
    wysiwyg::handle_row_release(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
    let after = ui.get_wysiwyg_scroll_y();
    let lines_after = {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        layout.row(121).line_count()
    };
    assert!(
        lines_after < lines_before,
        "leaving the active code line must actually reflow it: {lines_before} -> {lines_after}"
    );
    assert!(
        (after - before).abs() < 1.0,
        "clicking the page after a code-block jump must keep the viewport: {before} -> {after}"
    );
}

#[test]
fn wrapped_heading_link_result_jump_settles_without_a_second_shift() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("heading.md");
    let mut text = String::new();
    for index in 0..120 {
        text.push_str(&format!("filler line {index}\n"));
    }
    text.push_str(
        "## needle heading with [long link](https://example.com/a/very/long/path/that/wraps/around/multiple/visual/lines/in/the/editor/viewport) trailing\n",
    );
    for index in 0..160 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, Some(root.clone()));
    let match_offset = text.find("needle").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let target_line = text[..match_offset].matches('\n').count();
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(280.0, 800.0));
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    ui.set_wysiwyg_scroll_y(-2800.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));

    activate_folder_search_result(&ui, &shared, 0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    let first = ui.get_wysiwyg_scroll_y();
    let scroll = -first;
    let rows = ui.get_editor_estimate_rows().max(1) as f32;
    let average = (ui.get_editor_content_height() / rows).max(1.0);
    let (visual, within, anchor) = {
        let visual = (scroll / average).floor() as usize;
        let within = scroll - average * visual as f32;
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let tabs = shared.tabs.borrow();
        let row = layout.row_for_offset(tabs.active().selection().start);
        let anchor = layout.anchor_visual_for_context(layout.visual_for_row(row), 120.0);
        (visual, within, anchor)
    };
    let expected = average * anchor as f32;
    assert!(
        (scroll - expected).abs() < average + 0.5,
        "jump must land near the anchor: visual={visual} within={within} anchor={anchor} scroll={scroll} expected={expected}"
    );
    for _ in 0..4 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            first,
            "heading/link jump must not shift on a later layout turn"
        );
    }
}

#[test]
fn nearby_wrapped_code_block_result_jump_settles_on_the_match_anchor() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("tree.md");
    let tree_line = format!("└── templates/{}", " ".repeat(25));
    let mut text = String::new();
    for index in 0..120 {
        text.push_str(&format!("filler line {index}\n"));
    }
    text.push_str("```\n");
    for _ in 0..7 {
        text.push('\n');
    }
    let target_line = 128;
    text.push_str(&tree_line);
    text.push('\n');
    text.push_str("```\n");
    for index in 0..160 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, Some(root.clone()));
    let match_offset = text.find("templates/").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("templates/", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
    let ui = AppWindow::new().unwrap();
    // A narrow editor (both sidebars open at the minimum window width) wraps
    // the trailing spaces into multiple visual lines, which is what exposes
    // the cached-average viewport drift during a nearby search jump.
    ui.window().set_size(LogicalSize::new(280.0, 800.0));
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    ui.set_wysiwyg_scroll_y(-2800.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));

    let desired_anchor = {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let row = layout.row_for_offset(match_offset);
        let visual = layout.visual_for_row(row);
        assert!(
            layout.row(row).line_count() > 1,
            "fixture must wrap the trailing spaces of the matched code line"
        );
        layout.anchor_visual_for_context(visual, 120.0)
    };
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    let scroll = -ui.get_wysiwyg_scroll_y();
    let rows = ui.get_editor_estimate_rows().max(1) as f32;
    let average = (ui.get_editor_content_height() / rows).max(1.0);
    let expected = average * desired_anchor as f32;
    assert!(
        (scroll - expected).abs() < average + 0.5,
        "nearby code-block result jump must land near the anchor: scroll={scroll} expected={expected} average={average}"
    );
    let settled = ui.get_wysiwyg_scroll_y();
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    assert_eq!(
        ui.get_wysiwyg_scroll_y(),
        settled,
        "settled search jump must not move again on later layout turns"
    );
}

#[test]
fn clicking_page_after_wrapped_heading_jump_stays_stable_on_later_frames() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("heading.md");
    let mut text = String::new();
    for index in 0..120 {
        text.push_str(&format!("filler line {index}\n"));
    }
    text.push_str(
        "## needle heading with [long link](https://example.com/a/very/long/path/that/wraps/around/multiple/visual/lines/in/the/editor/viewport) trailing\n",
    );
    for index in 0..160 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let mut settings = Settings::default();
    settings.editor.font_size = 15.0;
    let shared = Shared::new(manager, settings, tree, Some(root.clone()));
    let match_offset = text.find("needle").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let target_line = text[..match_offset].matches('\n').count();
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(280.0, 800.0));
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    ui.set_wysiwyg_scroll_y(-2400.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..2 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    let click_visual = {
        let tabs = shared.tabs.borrow();
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let row = layout.row_for_offset(tabs.active().selection().start);
        layout.visual_for_row(row) + 8
    };
    wysiwyg::handle_row_pointer(&ui, &shared, click_visual as i32, 20.0, 0.0, false, false);
    wysiwyg::handle_row_release(&ui, &shared);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    let first = ui.get_wysiwyg_scroll_y();
    let first_content = ui.get_editor_content_height();
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            first,
            "clicking after a wrapped heading jump must not shift on a later frame"
        );
        assert_eq!(ui.get_editor_content_height(), first_content);
    }
}

#[test]
fn source_json_result_jump_updates_in_place_without_rebuilding() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("data.json");
    let mut text = String::from("{\n");
    for index in 0..120 {
        text.push_str(&format!("  \"field{index}\": \"value {index}\",\n"));
    }
    text.push_str("  \"internalField\": \"some internal value\",\n");
    for index in 0..160 {
        text.push_str(&format!(
            "  \"tail{index}\": \"value {index}\"{}\n",
            if index == 159 { "" } else { "," }
        ));
    }
    text.push_str("}\n");
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    assert_eq!(manager.view_mode(), ViewMode::Source);
    let shared = Shared::new(manager, Settings::default(), tree, Some(root.clone()));
    let match_offset = text.find("internalField").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let target_line = text[..match_offset].matches('\n').count();
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("internalField", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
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
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    let resets_before = shared.wysiwyg.borrow().rows_model.reset_count();
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    assert_eq!(
        shared.wysiwyg.borrow().rows_model.reset_count(),
        resets_before,
        "jumping within an active Source document must not rebuild the row model"
    );
    let first = ui.get_wysiwyg_scroll_y();
    assert!(
        first < -100.0,
        "result jump must scroll to the field: {first}"
    );
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            first,
            "Source JSON jump must not shift on a later layout frame"
        );
    }
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
        assert_eq!(
            ui.get_wysiwyg_scroll_y(),
            first,
            "clicking the same Source JSON result again must not move the viewport"
        );
    }
    ui.set_wysiwyg_scroll_y(0.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    assert!(
        ui.get_wysiwyg_scroll_y() < -100.0,
        "clicking the result again after scrolling away must jump back"
    );
    assert_eq!(
        shared.wysiwyg.borrow().rows_model.reset_count(),
        resets_before
    );
}

#[test]
fn long_wrapped_paragraph_result_lands_on_the_match_line() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("long.md");
    let mut text = String::new();
    for index in 0..120 {
        text.push_str(&format!("filler line {index}\n"));
    }
    let paragraph = format!("{}needle {}", "word ".repeat(420), "tail ".repeat(20));
    text.push_str(&paragraph);
    text.push('\n');
    for index in 0..140 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, Some(root.clone()));
    let match_offset = text.find("needle").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let target_line = text[..match_offset].matches('\n').count();
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(280.0, 800.0));
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    let state = shared.wysiwyg.borrow();
    let layout = state.layout.as_ref().unwrap();
    let match_visual = layout.visual_for_offset(match_offset);
    let paragraph_start = layout.visual_for_row(layout.row_for_offset(match_offset));
    assert!(
        match_visual > paragraph_start + 20,
        "fixture must wrap the paragraph into many visual lines: start={paragraph_start} match={match_visual}"
    );
    let expected_anchor = layout.anchor_visual_for_context(match_visual, 120.0);
    let scroll = -ui.get_wysiwyg_scroll_y();
    let rows = ui.get_editor_estimate_rows().max(1) as f32;
    let average = (ui.get_editor_content_height() / rows).max(1.0);
    let top_visual = (scroll / average).floor() as usize;
    let visible_lines = (ui.get_editor_visible_height() / average).ceil() as usize;
    assert!(
        match_visual >= top_visual && match_visual < top_visual + visible_lines,
        "match line must be visible: top={top_visual} match={match_visual} visible={visible_lines}"
    );
    assert!(
        top_visual.abs_diff(expected_anchor) <= 1,
        "viewport must anchor near the match, not the paragraph start: top={top_visual} expected={expected_anchor} paragraph_start={paragraph_start}"
    );
}

#[test]
fn unwrapped_long_paragraph_result_scrolls_horizontally_to_the_match() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("wide.md");
    let line = format!("{}needle{}", "a".repeat(600), "b".repeat(500));
    let mut text = String::new();
    for index in 0..20 {
        text.push_str(&format!("filler line {index}\n"));
    }
    text.push_str(&line);
    text.push('\n');
    for index in 0..40 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let mut settings = Settings::default();
    settings.editor.word_wrap = false;
    let shared = Shared::new(manager, settings, tree, Some(root.clone()));
    let match_offset = text.find("needle").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let target_line = text[..match_offset].matches('\n').count();
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(700.0, 800.0));
    ui.set_settings_word_wrap(false);
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    let scroll_x = ui.get_wysiwyg_scroll_x();
    assert!(
        scroll_x < -100.0,
        "unwrapped long result must scroll horizontally to the match: {scroll_x}"
    );
    let (match_x, viewport_width) = {
        let state = shared.wysiwyg.borrow();
        let layout = state.layout.as_ref().unwrap();
        let row_index = layout.row_for_offset(match_offset);
        let row = layout.row(row_index);
        let local = match_offset - row.source_start();
        let x = row.x_at_local_in_line_visible(local, 0, &[]);
        (x, ui.get_wysiwyg_viewport_width())
    };
    let screen_x = match_x + scroll_x;
    assert!(
        screen_x >= 0.0 && screen_x < viewport_width,
        "match must be inside the viewport horizontally: x={match_x} scroll_x={scroll_x} viewport={viewport_width}"
    );
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    assert_eq!(
        ui.get_wysiwyg_scroll_x(),
        scroll_x,
        "repeated click must keep the horizontal match position"
    );
}

#[test]
fn unwrapped_visible_match_keeps_leftmost_horizontal_scroll() {
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("wide-short-match.md");
    let mut text = format!("{}\n", "w".repeat(3000));
    text.push_str("prefix text needle short line\n");
    for index in 0..20 {
        text.push_str(&format!("tail line {index}\n"));
    }
    std::fs::write(&note, &text).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let mut settings = Settings::default();
    settings.editor.word_wrap = false;
    let shared = Shared::new(manager, settings, tree, Some(root.clone()));
    let match_offset = text.find("needle").unwrap();
    let line_start = text[..match_offset]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let target_line = text[..match_offset].matches('\n').count();
    let column = text[line_start..match_offset].chars().count();
    {
        let mut state = shared.folder_search.borrow_mut();
        state.query = SearchQuery::new("needle", true, false);
        state.root = Some(root.clone());
        state.rows.push(FolderSearchRowTarget {
            path: note.clone(),
            line: target_line,
            column,
        });
        state.done = true;
    }
    let ui = AppWindow::new().unwrap();
    ui.window().set_size(LogicalSize::new(700.0, 800.0));
    ui.set_settings_word_wrap(false);
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_link_headings(ModelRc::new(shared.link_heading_model.clone()));
    ui.set_inline_link_entries(ModelRc::new(shared.inline_link_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_children_items(ModelRc::new(shared.children_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_pinned_tab_items(ModelRc::new(shared.pinned_tab_model.clone()));
    ui.set_recent_folders(ModelRc::new(shared.recent_model.clone()));
    ui.set_folder_search_entries(ModelRc::new(shared.folder_search_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    refresh_tabs(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    assert!(
        ui.get_wysiwyg_content_width() > ui.get_wysiwyg_viewport_width(),
        "fixture must have a horizontal scroll range"
    );
    assert_eq!(ui.get_wysiwyg_scroll_x(), 0.0);
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    assert!(
        ui.get_wysiwyg_scroll_x().abs() < 0.01,
        "a fully visible match must not move the leftmost horizontal scrollbar: {}",
        ui.get_wysiwyg_scroll_x()
    );
    ui.set_wysiwyg_scroll_x(-20.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(20));
    activate_folder_search_result(&ui, &shared, 0);
    for _ in 0..3 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4));
    }
    assert!(
        ui.get_wysiwyg_scroll_x().abs() < 0.01,
        "a match fully visible at the left edge must return the scrollbar to the leftmost position: {}",
        ui.get_wysiwyg_scroll_x()
    );
}
