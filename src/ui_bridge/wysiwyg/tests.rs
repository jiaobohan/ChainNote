use super::*;

#[test]
fn pasted_crlf_caret_uses_the_normalized_text_length() {
    let mut controller = chainnote::app::editor_controller::EditorController::new();
    assert!(controller.on_full_text_edited_with_cursor("line1\nline2\n".to_owned(), 5, 5));
    let pasted = normalize_insert_text("a\r\nb\rc");
    assert_eq!(pasted, "a\nb\nc");
    let range = 5..5;
    let cursor_after = range.start + pasted.len();
    let applied = controller
        .replace_source_range_applied(range, &pasted, cursor_after, cursor_after)
        .expect("paste edit");
    assert_eq!(applied.replacement, "a\nb\nc");
    assert_eq!(controller.document().text(), "line1a\nb\nc\nline2\n");
    // The caret sits after the pasted text, before the existing newline;
    // counting raw CRLF bytes would land two bytes into "line2".
    assert_eq!(cursor_after, 10);
    assert_eq!((controller.cursor(), controller.anchor()), (10, 10));
}

#[test]
fn fence_enter_edit_requires_empty_wysiwyg_selection_and_no_composition() {
    let source = "```rust";
    let mut tabs = chainnote::app::tab_manager::TabManager::new();
    assert!(tabs.active_mut().replace_source_range(0..0, source, 0, 0));
    tabs.active_mut().update_cursor(source.len(), source.len());
    let shared = crate::ui_bridge::Shared::new(
        tabs,
        app_settings::Settings::default(),
        chainnote::app::folder_tree::FolderTree::default(),
        None,
    );

    let edit = enter_fence_edit(&shared).expect("unclosed fence edit");
    assert_eq!(edit.replacement, "\n\n```");
    assert_eq!(edit.cursor_after, source.len() + 1);

    shared.tabs.borrow_mut().update_cursor(0, source.len());
    assert!(
        enter_fence_edit(&shared).is_none(),
        "a selection keeps the literal newline path"
    );
    shared
        .tabs
        .borrow_mut()
        .update_cursor(source.len(), source.len());

    shared.wysiwyg.borrow_mut().preedit_active = true;
    assert!(
        enter_fence_edit(&shared).is_none(),
        "an active IME composition must not auto-close fences"
    );
    shared.wysiwyg.borrow_mut().preedit_active = false;

    shared.tabs.borrow_mut().set_view_mode(ViewMode::Source);
    assert!(enter_fence_edit(&shared).is_none(), "Source stays literal");
}

#[test]
fn double_click_word_range_skips_markdown_markers() {
    let source = "**bold** and [text](url) `code`\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let bold = source.find("bold").unwrap();
    assert_eq!(
        word_range_for_layout(&layout, bold + 1),
        (bold, bold + "bold".len())
    );
    let text = source.find("text").unwrap();
    assert_eq!(
        word_range_for_layout(&layout, text + 1),
        (text, text + "text".len())
    );
    let code = source.find("code").unwrap();
    assert_eq!(
        word_range_for_layout(&layout, code + 1),
        (code, code + "code".len())
    );
}

#[test]
fn double_click_in_a_table_cell_stays_in_the_visible_run() {
    let source = "| **a** | b |\n| - | - |\n| one | two |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let a = source.find('a').unwrap();
    assert_eq!(table_word_range_for_layout(&layout, a), Some((a, a + 1)));
    let two = source.find("two").unwrap();
    assert_eq!(
        table_word_range_for_layout(&layout, two + 1),
        Some((two, two + "two".len()))
    );
}

#[test]
fn select_all_in_a_table_cell_walks_cell_table_document() {
    let source = "before\n\n| a | b |\n| - | - |\n| one | two |\n\nafter\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let one = source.find("one").unwrap();
    let cell = one..one + "one".len();
    let table = table_range_at(&layout, one).expect("table range");
    let document = 0..source.len();

    assert_eq!(
        select_all_range_at(&layout, one, &(one..one), source.len()),
        cell,
        "first press selects the current cell content"
    );
    assert_eq!(
        select_all_range_at(&layout, one + 1, &(one..one + 1), source.len()),
        cell,
        "a partial selection expands to the whole cell first"
    );
    assert_eq!(
        select_all_range_at(&layout, cell.end, &cell, source.len()),
        table,
        "second press expands to the whole table"
    );
    assert_eq!(
        select_all_range_at(&layout, table.end, &table, source.len()),
        document,
        "third press falls back to document select-all"
    );
    assert_eq!(
        select_all_range_at(&layout, one, &(table.start..source.len()), source.len()),
        document,
        "a selection covering the table must not shrink back to its cell"
    );
}

#[test]
fn select_all_outside_a_table_selects_the_document() {
    let source = "before\n\n| a | b |\n| - | - |\n| one | two |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let before = source.find("before").unwrap();
    assert_eq!(
        select_all_range_at(&layout, before, &(before..before), source.len()),
        0..source.len()
    );
}

#[test]
fn select_all_skips_an_empty_table_cell_and_selects_the_table() {
    let source = "| a | b |\n| - | - |\n|  | two |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let two = source.find("two").unwrap();
    let row = layout.row(layout.row_for_offset(two));
    let empty = row.source_start() + row.table_cell_content_local(0).unwrap().start;
    let table = table_range_at(&layout, empty).expect("table range");
    assert_eq!(
        select_all_range_at(&layout, empty, &(empty..empty), source.len()),
        table,
        "an empty cell has nothing to select, so the table comes next"
    );
}

#[test]
fn table_delete_stays_inside_the_cell_instead_of_deleting_chrome() {
    let source = "| a | b | c |\n| - | - | - |\n| 1 |   | 2 |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let a = source.find('a').unwrap();
    let one = source.find('1').unwrap();
    let two = source.find('2').unwrap();

    assert_eq!(
        table_delete_range(&layout, source, one + 1, false),
        Some(one..one + 1),
        "Backspace inside a cell removes the previous grapheme"
    );
    assert_eq!(
        table_delete_range(&layout, source, one, true),
        Some(one..one + 1),
        "Delete inside a cell removes the next grapheme"
    );
    assert_eq!(
        table_delete_range(&layout, source, a, false),
        None,
        "Backspace at the cell start must not delete the pipe/padding"
    );
    assert_eq!(
        table_delete_range(&layout, source, one + 1, true),
        None,
        "Delete at the cell end must not delete the pipe/padding"
    );

    // The middle cell is blank: its content range collapses onto the
    // closing pipe, so every delete direction would cross table chrome.
    let blank = {
        let row = layout.row(layout.row_for_offset(one));
        let info = row.table.as_ref().expect("table row");
        info.grid.rows[info.row].cells[1].content.start
    };
    assert_eq!(table_delete_range(&layout, source, blank, false), None);
    assert_eq!(table_delete_range(&layout, source, blank, true), None);

    // The range the old code passed to `apply_range` crossed the cell
    // edge; the editable guard rejected it and raised the read-only error.
    let previous = layout.move_caret(source, blank, CaretMotion::Left);
    assert!(previous < blank);
    assert!(!layout.is_editable_range(&(previous..blank)));
    assert!(layout.is_editable_range(&(two..two + 1)));
}

#[test]
fn backspace_on_the_line_below_a_table_does_not_report_read_only() {
    // An empty separator row removes its own newline instead of the
    // newline that terminates the table's last row.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\nnext\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let cursor = source.find("\n\n").unwrap() + 1;
    assert_eq!(
        table_boundary_backspace(&layout, source, cursor),
        TableBoundaryBackspace::Remove(cursor..cursor + 1)
    );
    assert!(
        layout.is_editable_range(&(cursor..cursor + 1)),
        "the blank separator line stays editable"
    );
    assert!(
        !layout.is_editable_range(&(cursor - 1..cursor)),
        "the table's terminating newline stays read-only chrome"
    );
    // The chosen range removes only the blank line and keeps the table
    // bytes intact.
    let mut controller = chainnote::app::editor_controller::EditorController::new();
    assert!(controller.on_full_text_edited_with_cursor(source.to_owned(), cursor, cursor));
    controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    assert!(controller.replace_source_range(cursor..cursor + 1, "", cursor, cursor));
    assert_eq!(
        controller.document().text(),
        "| a | b |\n| - | - |\n| 1 | 2 |\nnext\n"
    );

    // Prose directly under the table stays a silent no-op: joining would
    // rewrite the read-only table row.
    let prose = "| a | b |\n| - | - |\n| 1 | 2 |\n**test**\n";
    let prose_layout = WysiwygLayout::build(prose, &markdown::parse(prose));
    let start = prose.find("**test**").unwrap();
    assert_eq!(
        table_boundary_backspace(&prose_layout, prose, start),
        TableBoundaryBackspace::Ignore
    );

    // The virtual empty line after the table's final newline has no
    // newline of its own; stay a no-op instead of deleting the table
    // terminator and parking the caret on table chrome.
    let eof = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let eof_layout = WysiwygLayout::build(eof, &markdown::parse(eof));
    assert_eq!(
        table_boundary_backspace(&eof_layout, eof, eof.len()),
        TableBoundaryBackspace::Ignore
    );

    // Carets inside a cell or in the middle of the line below keep the
    // normal grapheme path.
    assert_eq!(
        table_boundary_backspace(&layout, source, source.find('1').unwrap()),
        TableBoundaryBackspace::Normal
    );
    assert_eq!(
        table_boundary_backspace(&layout, source, cursor + 2),
        TableBoundaryBackspace::Normal
    );
}
use chainnote::core::document::LineIndex;

#[test]
fn file_candidates_filter_relative_and_absolute_queries() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("workspace/doc.md");
    let workspace = directory.path().join("workspace");
    let candidate = |path: PathBuf, title: &str, destination: &str, absolute: &str| FileCandidate {
        path,
        entry: LinkHeadingEntry {
            text: title.into(),
            destination: destination.into(),
            level: 1,
            directory: false,
            linkable: true,
        },
        haystack: format!("{destination} {title}").to_lowercase(),
        absolute: absolute.to_lowercase(),
    };
    let candidates = vec![
        candidate(
            workspace.join("notes/alpha.md"),
            "alpha",
            "notes/alpha.md",
            "/workspace/notes/alpha.md",
        ),
        candidate(
            workspace.join("other/beta.md"),
            "beta",
            "other/beta.md",
            "/workspace/other/beta.md",
        ),
        candidate(
            directory.path().join("parent.md"),
            "parent",
            "../parent.md",
            "/workspace/parent.md",
        ),
        candidate(
            workspace.join("notes/sub/deep.md"),
            "deep",
            "notes/sub/deep.md",
            "/workspace/notes/sub/deep.md",
        ),
        candidate(
            workspace.join("child.md"),
            "child",
            "child.md",
            "/workspace/child.md",
        ),
    ];

    let names = |entries: Vec<LinkHeadingEntry>| {
        entries
            .into_iter()
            .map(|entry| entry.text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(filter_file_candidates(
            &candidates,
            "alpha",
            Some(&document)
        )),
        ["alpha"]
    );
    assert_eq!(
        names(filter_file_candidates(
            &candidates,
            "./other",
            Some(&document)
        )),
        ["beta"]
    );
    assert_eq!(
        names(filter_file_candidates(
            &candidates,
            "/workspace/other/beta.md",
            Some(&document)
        )),
        ["beta"]
    );
    assert_eq!(
        names(filter_file_candidates(&candidates, "../", Some(&document))),
        ["parent"]
    );
    assert_eq!(
        names(filter_file_candidates(
            &candidates,
            "notes/",
            Some(&document)
        )),
        ["alpha"]
    );
    assert!(filter_file_candidates(&candidates, "missing", Some(&document)).is_empty());
}

#[test]
fn directory_candidates_keep_a_trailing_slash() {
    let directory = tempfile::tempdir().expect("tempdir");
    let workspace = directory.path().join("workspace");
    let document = workspace.join("doc.md");
    let notes = workspace.join("notes");
    std::fs::create_dir_all(&notes).expect("mkdir");

    let directory_candidate =
        link_candidate_for_path(notes.clone(), true, Some(&workspace), false).expect("directory");
    assert!(directory_candidate.entry.directory);
    assert_eq!(directory_candidate.entry.destination.as_str(), "notes/");
    assert_eq!(directory_candidate.entry.text.as_str(), "notes");

    let file = workspace.join("note.md");
    std::fs::write(&file, "# note\n").expect("file");
    let file_candidate =
        link_candidate_for_path(file, false, Some(&workspace), false).expect("file");
    assert!(!file_candidate.entry.directory);
    assert_eq!(file_candidate.entry.destination.as_str(), "note.md");
    let _ = document;
}

#[test]
fn suggestion_target_resolves_current_and_cross_file_markdown() {
    assert_eq!(resolve_suggestion_target(None, ""), Some(None));

    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("doc.md");
    let target = directory.path().join("notes/target.md");
    std::fs::create_dir_all(target.parent().expect("target parent")).expect("mkdir");
    std::fs::write(&document, "# Doc\n").expect("write doc");
    std::fs::write(&target, "# Target\n").expect("write target");

    assert_eq!(
        resolve_suggestion_target(Some(&document), "notes/target.md"),
        Some(Some(paths::storage_path(&target)))
    );
    assert_eq!(
        resolve_suggestion_target(Some(&document), "missing.md"),
        None
    );
    assert_eq!(
        resolve_suggestion_target(Some(&document), "notes/target.txt"),
        None
    );

    let promoted = directory.path().join("topic/.topic.md");
    std::fs::create_dir_all(promoted.parent().expect("promoted parent")).expect("mkdir");
    std::fs::write(&promoted, "# Promoted\n").expect("write promoted");
    assert_eq!(
        resolve_suggestion_target(Some(&document), "topic.md"),
        Some(Some(paths::storage_path(&promoted)))
    );
}

#[test]
fn layout_scale_uses_the_design_baseline_not_the_default_size() {
    // The default setting may change without rescaling layout constants.
    assert!((layout_scale(app_settings::DESIGN_FONT_SIZE) - 1.0).abs() < 1e-6);
    assert!((layout_scale(app_settings::DEFAULT_FONT_SIZE) - 16.0 / 14.0).abs() < 1e-6);
}

#[test]
fn metadata_panel_dto_is_one_header_row_plus_zero_height_body() {
    let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---

body
";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert!(layout.set_metadata_collapsed(true));
    let mut images = ImageCache::default();
    let header = build_row_with_preedit(&layout, 0, 0, &(0..0), 0, 0, None, None, &mut images);
    assert!(header.metadata);
    assert!(header.metadata_first);
    assert!(header.metadata_last, "collapsed panel is the header row");
    assert!(header.metadata_collapsed);
    assert!(header.metadata_collapsible);
    assert!(header.metadata_label.starts_with("Front Matter"));
    assert!(header.metadata_label.contains('9'));
    assert!(
        header.spans.iter().next().is_none(),
        "the panel title replaces the raw opening fence"
    );
    assert_eq!(
        header.height,
        layout.row(0).line_height,
        "the header keeps its taller panel height"
    );
    assert!(header.height > layout.row(1).line_height);

    for index in 1..9 {
        let hidden =
            build_row_with_preedit(&layout, index, 0, &(0..0), 0, 0, None, None, &mut images);
        assert!(hidden.metadata);
        assert_eq!(hidden.height, 0.0, "line {index} is collapsed");
    }

    let body_row = layout.rows.len() - 2;
    let body = build_row_with_preedit(&layout, body_row, 0, &(0..0), 0, 0, None, None, &mut images);
    assert!(!body.metadata);
    assert!(body.height > 0.0);

    assert!(layout.set_metadata_collapsed(false));
    let first_body = build_row_with_preedit(&layout, 1, 0, &(0..0), 0, 0, None, None, &mut images);
    assert!(first_body.metadata);
    assert!(!first_body.metadata_first);
    assert!(
        first_body.spans.iter().next().is_some(),
        "expanded YAML body is painted"
    );
    let closing = build_row_with_preedit(&layout, 8, 0, &(0..0), 0, 0, None, None, &mut images);
    assert!(closing.metadata);
    assert!(closing.metadata_last);
    assert!(
        closing.spans.iter().next().is_none(),
        "the closing fence is panel chrome, not body text"
    );
}

#[test]
fn metadata_panel_defaults_to_collapsed_and_keeps_the_caret_visible() {
    let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---

body
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert!(metadata_should_collapse(&layout, false));
    assert!(!metadata_should_collapse(&layout, true));

    let boundary = layout.metadata_collapse_end().expect("collapse boundary");
    let hidden_end = layout.metadata().expect("metadata").range.end;
    assert_eq!(
        metadata_collapsed_caret_target(true, 0, boundary, hidden_end),
        None
    );
    assert_eq!(
        metadata_collapsed_caret_target(true, boundary, boundary, hidden_end),
        None
    );
    let hidden_tail = source.find("g: 7").unwrap();
    assert!(hidden_tail > boundary && hidden_tail <= hidden_end);
    assert_eq!(
        metadata_collapsed_caret_target(true, hidden_tail, boundary, hidden_end),
        Some(boundary),
        "a restored caret inside the hidden tail moves to the header"
    );
    let body = source.find("body").unwrap();
    assert_eq!(
        metadata_collapsed_caret_target(true, body, boundary, hidden_end),
        None,
        "a caret in the document body is never moved"
    );
    assert_eq!(
        metadata_collapsed_caret_target(true, hidden_end + 1, boundary, hidden_end),
        None
    );
    assert_eq!(
        metadata_collapsed_caret_target(false, hidden_tail, boundary, hidden_end),
        None,
        "an expanded panel keeps the caret where it is"
    );

    let short = "---
a: 1
---
body
";
    let short_layout = WysiwygLayout::build(short, &markdown::parse(short));
    assert!(
        metadata_should_collapse(&short_layout, false),
        "every front-matter block starts collapsed by default"
    );
}

#[test]
fn code_block_rows_are_detected_for_prefix_command_guards() {
    let source = "```\n1. literal\n```\n\nparagraph\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let code = source.find("literal").unwrap();
    assert!(layout_touches_code_block(&layout, &(code..code + 1)));
    assert!(layout_touches_code_block(&layout, &(0..0)));
    let paragraph = source.find("paragraph").unwrap();
    assert!(!layout_touches_code_block(
        &layout,
        &(paragraph..paragraph + 1)
    ));
    assert!(!layout_touches_code_block(&layout, &(paragraph..paragraph)));
}

#[test]
fn lazy_row_model_builds_rows_on_demand_and_updates_caret() {
    let source = "# 标题\n\n正文 **粗体**\n";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout, 0..0, (0, 0));

    assert_eq!(model.row_count(), LineIndex::new(source).line_count());
    assert!(model.row_data(0).is_some());
    assert!(model.row_data(model.row_count()).is_none());
    let body = model.row_data(2).expect("body row");
    assert!(body.text.contains("粗体"));

    // Moving the caret changes which markers are visible without
    // materializing the whole document.
    model.update(0..0, (2, 0), &[]);
    let body = model.row_data(2).expect("body row");
    assert!(body.text.contains("粗体"));
}

#[test]
fn tail_padding_fills_documents_up_to_three_quarters_of_the_viewport() {
    let padding = tail_padding_for_viewport(400.0, 600.0, 20.0, 14.0);
    assert_eq!(padding.rows, 10);
    assert!((padding.height - 20.0).abs() < 0.01);
    assert!((padding.font_size - 14.0).abs() < 0.01);
    assert!(
        (400.0 + padding.rows as f32 * padding.height - 600.0).abs() < 0.01,
        "short-document fill rows must end exactly at the viewport bottom"
    );

    let fractional = tail_padding_for_viewport(400.0, 600.0, 30.0, 14.0);
    assert_eq!(fractional.rows, 7);
    assert!(
        (400.0 + fractional.rows as f32 * fractional.height - 600.0).abs() < 0.01,
        "remaining height must be split evenly without overflow"
    );

    let threshold = tail_padding_for_viewport(450.0, 600.0, 20.0, 14.0);
    assert_eq!(threshold.rows, 8);
    assert!(
        (450.0 + threshold.rows as f32 * threshold.height - 600.0).abs() < 0.01,
        "exactly three quarters of the viewport still fills to the bottom"
    );

    let just_over = tail_padding_for_viewport(451.0, 600.0, 20.0, 14.0);
    assert_eq!(just_over.rows, 15);
    assert!((just_over.height - 20.0).abs() < 0.01);
    assert!(
        451.0 + just_over.rows as f32 * just_over.height > 600.0,
        "documents above three quarters of the viewport become scrollable"
    );
}

#[test]
fn blank_area_below_text_maps_to_the_tail_row() {
    let source = "first line\nsecond line\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let real = layout.visual_line_count();
    assert_eq!(tail_row_for_viewport_y(&layout, 0, 0.0, 2.0), None);
    assert_eq!(
        tail_row_for_viewport_y(&layout, 0, 0.0, layout.total_height + 80.0),
        Some(real),
        "a click below the last Wysiwyg line targets the UI-only tail"
    );

    let source_layout = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
    let source_real = source_layout.visual_line_count();
    assert_eq!(tail_row_for_viewport_y(&source_layout, 0, 0.0, 2.0), None);
    assert_eq!(
        tail_row_for_viewport_y(&source_layout, 0, 0.0, source_layout.total_height + 80.0,),
        Some(source_real),
        "the same mapping covers Source mode"
    );
}

#[test]
fn tall_document_tail_reserves_half_the_viewport() {
    let padding = tail_padding_for_viewport(1200.0, 600.0, 20.0, 14.0);
    assert_eq!(padding.rows, 15);
    assert!((padding.height - 20.0).abs() < 0.01);
    assert!((padding.font_size - 14.0).abs() < 0.01);
    assert_eq!(
        tail_padding_for_viewport(f32::NAN, 600.0, 20.0, 14.0),
        TailPadding::default(),
        "invalid metrics never create a tail"
    );
}

#[test]
fn lazy_row_model_appends_blank_tail_rows_without_moving_document_rows() {
    let source = "first
second
";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let real = layout.visual_line_count();
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));

    let tail = TailPadding {
        rows: 3,
        height: 21.0,
        font_size: 14.0,
    };
    model.set_tail_padding(tail);
    assert_eq!(model.row_count(), real + 3);
    assert_eq!(model.added.get(), 3);
    let first_tail = model.row_data(real).expect("first tail row");
    assert!(first_tail.text.is_empty());
    assert!((first_tail.height - 21.0).abs() < 0.01);
    assert_eq!(first_tail.source_start, -1);
    assert!(model.row_data(real + 3).is_none());
    assert!(
        model.row_data(real - 1).is_some(),
        "document rows keep their indices and content"
    );

    model.set_tail_padding(TailPadding::default());
    assert_eq!(model.row_count(), real);
    assert_eq!(model.removed.get(), 3);
    assert!(model.row_data(real).is_none());
}

#[test]
fn row_model_total_height_includes_tail_padding() {
    let source = "# title\n\nbody\n";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let document_height = layout.total_height;
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout, 0..0, (0, 0));
    assert!((model.total_height() - document_height).abs() < 0.01);

    model.set_tail_padding(TailPadding {
        rows: 4,
        height: 21.0,
        font_size: 14.0,
    });
    assert!((model.total_height() - (document_height + 84.0)).abs() < 0.01);
}

#[test]
fn clipboard_text_uses_markdown_source_only_in_wysiwyg_mode() {
    let source = "**bold** and [link](https://example.com)\n";
    let mut tabs = chainnote::app::tab_manager::TabManager::new();
    let inserted = tabs.active_mut().replace_source_range(0..0, source, 0, 0);
    assert!(inserted);
    let bold = source.find("bold").unwrap();
    tabs.active_mut().update_cursor(bold + "bold".len(), bold);
    let shared = crate::ui_bridge::Shared::new(
        tabs,
        app_settings::Settings::default(),
        chainnote::app::folder_tree::FolderTree::default(),
        None,
    );
    shared.wysiwyg.borrow_mut().layout = Some(Rc::new(WysiwygLayout::build(
        source,
        &markdown::parse(source),
    )));

    assert_eq!(
        selected_clipboard_text(&shared).as_deref(),
        Some("**bold**")
    );
    assert_eq!(selected_display_text(&shared).as_deref(), Some("bold"));

    shared.tabs.borrow_mut().set_view_mode(ViewMode::Source);
    assert_eq!(
        selected_clipboard_text(&shared).as_deref(),
        Some(&source[bold..bold + "bold".len()])
    );
}

#[test]
fn clipboard_text_omits_heading_prefix_for_word_selection() {
    let source = "# title\n";
    let mut tabs = chainnote::app::tab_manager::TabManager::new();
    let inserted = tabs.active_mut().replace_source_range(0..0, source, 0, 0);
    assert!(inserted);
    let title = source.find("title").unwrap();
    tabs.active_mut()
        .update_cursor(title + "title".len(), title);
    let shared = crate::ui_bridge::Shared::new(
        tabs,
        app_settings::Settings::default(),
        chainnote::app::folder_tree::FolderTree::default(),
        None,
    );
    shared.wysiwyg.borrow_mut().layout = Some(Rc::new(WysiwygLayout::build(
        source,
        &markdown::parse(source),
    )));

    assert_eq!(selected_clipboard_text(&shared).as_deref(), Some("title"));
    assert_eq!(selected_display_text(&shared).as_deref(), Some("title"));
}

#[test]
fn context_target_exposes_link_table_and_task_actions() {
    let source = "- [ ] task

[link](https://example.com)

| a | b |
| - | - |
| 1 | 2 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));

    let link_offset = source.find("link").unwrap();
    let link =
        context_target_for_layout(&layout, link_offset, layout.visual_for_offset(link_offset))
            .expect("link target");
    assert_eq!(
        link.link.as_ref().map(|target| target.destination.as_ref()),
        Some("https://example.com")
    );
    assert!(link.table.is_none());
    assert!(link.task.is_none());

    let task_offset = source.find("task").unwrap();
    let task =
        context_target_for_layout(&layout, task_offset, layout.visual_for_offset(task_offset))
            .expect("task target");
    assert_eq!(task.task, Some(false));
    assert!(task.table.is_none());

    let cell_offset = source.find('1').unwrap();
    let cell =
        context_target_for_layout(&layout, cell_offset, layout.visual_for_offset(cell_offset))
            .expect("table target");
    let table = cell.table.expect("table metadata");
    assert_eq!(table.column, 0);
    assert!(table.row_deletable);
    assert!(table.column_deletable);

    let header_offset = source.find("| a |").unwrap() + 2;
    let header = context_target_for_layout(
        &layout,
        header_offset,
        layout.visual_for_offset(header_offset),
    )
    .expect("header target");
    let header_table = header.table.expect("header table metadata");
    assert!(!header_table.row_deletable);
    assert!(header_table.column_deletable);

    // Source rows are literal text: a task-like line must not expose the
    // Wysiwyg checkbox command there.
    let source_layout = WysiwygLayout::build_source(
        source,
        1.0,
        chainnote::core::wysiwyg::FontMetrics::default(),
        None,
    );
    let task = context_target_for_layout(
        &source_layout,
        task_offset,
        source_layout.visual_for_offset(task_offset),
    )
    .expect("source task target");
    assert!(task.task.is_none());
}

#[test]
fn source_rows_never_paint_a_task_checkbox() {
    let source = "- [ ] task\n\n```\n- [ ] literal\n```\n";
    let layout = WysiwygLayout::build_source(
        source,
        1.0,
        chainnote::core::wysiwyg::FontMetrics::default(),
        None,
    );
    let mut cache = ImageCache::default();
    for index in 0..layout.rows.len() {
        let row = build_row(&layout, index, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(!row.task, "source row {index} must not expose a task");
        assert!(
            !row.show_task,
            "source row {index} must stay literal Markdown"
        );
    }

    // The source row that contains the actual task marker also stays
    // literal even when the caret sits in its text.
    let caret = source.find("task").unwrap();
    let row = build_row(&layout, 0, 0, &(caret..caret), 0, caret, None, &mut cache);
    assert!(!row.task);
    assert!(!row.show_task);
    assert_eq!(row.text, "- [ ] task");
}

#[test]
fn source_rows_render_syntax_only_for_known_non_markdown_paths() {
    let source = "let ok = true; let n = 42; let s = \"hi\"; // note\n";
    let layout = Rc::new(WysiwygLayout::build_source(
        source,
        1.0,
        FontMetrics::default(),
        None,
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);

    model.set_document_path(Some(Path::new("src/main.rs")));
    model.reset(layout.clone(), 0..0, (0, 0));
    let row = model.row_data(0).expect("source row");
    let styled: Vec<(String, i32)> = row
        .spans
        .iter()
        .map(|span| (span.text.to_string(), span.syntax))
        .collect();
    let keyword_decl = syntax_code(SyntaxKind::KeywordDeclaration);
    assert!(
        styled.contains(&("let".to_owned(), keyword_decl)),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("true".to_owned(), syntax_code(SyntaxKind::Constant))),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("42".to_owned(), syntax_code(SyntaxKind::Number))),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("\"hi\"".to_owned(), syntax_code(SyntaxKind::String))),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("// note".to_owned(), syntax_code(SyntaxKind::CommentLine))),
        "{styled:?}"
    );
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, source.trim_end_matches('\n'));

    // Markdown files, unknown extensions and Untitled documents stay plain.
    for path in [
        Some(Path::new("note.md")),
        Some(Path::new("notes.txt")),
        None,
    ] {
        model.set_document_path(path);
        let row = model.row_data(0).expect("source row");
        assert!(
            row.spans.iter().all(|span| span.syntax == 0),
            "{path:?} must not color Source rows"
        );
    }

    // A rename/save-as path update changes the language without keeping
    // the previous row's tokens.
    model.set_document_path(Some(Path::new("main.py")));
    model.reset(layout.clone(), 0..0, (0, 0));
    let row = model.row_data(0).expect("python row");
    assert!(
        !row.spans.iter().any(|span| {
            span.text.as_str() == "let"
                && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
        }),
        "the Rust keyword classification must not leak into Python"
    );
    assert!(row.spans.iter().any(|span| {
        span.text.as_str() == "let" && span.syntax == syntax_code(SyntaxKind::Variable)
    }));

    // WYSIWYG rows for the same path have `plain == false` and never get
    // code-file syntax colors.
    let rich = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    model.set_document_path(Some(Path::new("src/main.rs")));
    model.reset(rich, 0..0, (0, 0));
    let row = model.row_data(0).expect("rich row");
    assert!(row.spans.iter().all(|span| span.syntax == 0));

    // An in-place layout replacement invalidates the single-row cache.
    model.set_document_path(Some(Path::new("src/main.rs")));
    model.reset(layout, 0..0, (0, 0));
    let before = model.row_data(0).expect("cached row");
    assert!(before.spans.iter().any(|span| {
        span.text.as_str() == "let" && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
    }));
    model.detach_layout();
    let edited = Rc::new(WysiwygLayout::build_source(
        "fn updated() {}\n",
        1.0,
        FontMetrics::default(),
        None,
    ));
    model.update_layout(edited);
    let after = model.row_data(0).expect("edited row");
    assert!(after.spans.iter().any(|span| {
        span.text.as_str() == "fn" && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
    }));
    assert!(!after.spans.iter().any(|span| span.text.as_str() == "let"));
}

#[test]
fn source_rows_keep_syntax_on_ime_prefix_and_suffix() {
    let source = "let ok = \"hello\";\n";
    let layout = Rc::new(WysiwygLayout::build_source(
        source,
        1.0,
        FontMetrics::default(),
        None,
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    let hello = source.find("hello").unwrap();
    model.set_document_path(Some(Path::new("main.rs")));
    model.reset(layout.clone(), 0..0, (0, hello));
    model.set_ime_selection(Some(hello..hello + "hello".len()));

    let row = model.row_data(0).expect("composing row");
    let prefix: String = row
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    let suffix: String = row
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(prefix, "let ok = \"");
    assert_eq!(suffix, "\";");
    assert!(row.prefix_spans.iter().any(|span| {
        span.text.as_str() == "let" && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
    }));
    assert!(row.prefix_spans.iter().any(|span| {
        span.text.as_str() == "\"" && span.syntax == syntax_code(SyntaxKind::String)
    }));
    assert!(row.suffix_spans.iter().any(|span| {
        span.text.as_str() == "\"" && span.syntax == syntax_code(SyntaxKind::String)
    }));
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, "let ok = \"\";");

    model.set_ime_selection(None);
    let row = model.row_data(0).expect("restored row");
    assert!(row.spans.iter().any(|span| {
        span.text.as_str() == "\"hello\"" && span.syntax == syntax_code(SyntaxKind::String)
    }));
}

#[test]
fn source_rows_keep_multiline_state_across_edits_and_random_access() {
    let source = "/* open\nstill comment\n*/\nlet x = 1;\n";
    let layout = Rc::new(WysiwygLayout::build_source(
        source,
        1.0,
        FontMetrics::default(),
        None,
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_document_path(Some(Path::new("main.rs")));
    model.reset(layout.clone(), 0..0, (0, 0));

    let comment_block = syntax_code(SyntaxKind::CommentBlock);
    let line0 = model.row_data(0).expect("row 0");
    assert!(line0.spans.iter().all(|span| span.syntax == comment_block));
    let line1 = model.row_data(1).expect("row 1");
    assert!(line1.spans.iter().all(|span| span.syntax == comment_block));
    let line2 = model.row_data(2).expect("row 2");
    assert!(line2.spans.iter().all(|span| span.syntax == comment_block));

    // Jumping to a later row reconstructs the state from checkpoints.
    model.reset(layout, 0..0, (0, 0));
    let line3 = model.row_data(3).expect("row 3");
    assert!(line3.spans.iter().any(|span| {
        span.text.as_str() == "let" && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
    }));

    // A local edit invalidates checkpoints from the edited row onward.
    let edited = Rc::new(WysiwygLayout::build_source(
        "/* closed */\nstill comment\n// note\nlet x = 1;\n",
        1.0,
        FontMetrics::default(),
        None,
    ));
    model.update_layout_after_edit(edited, 0);
    let line1 = model.row_data(1).expect("edited row 1");
    assert!(
        line1
            .spans
            .iter()
            .all(|span| span.syntax == 0 || span.syntax == syntax_code(SyntaxKind::Variable)),
        "row 1 must no longer inherit the closed block comment: {:?}",
        line1
            .spans
            .iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect::<Vec<_>>()
    );
    let line2 = model.row_data(2).expect("edited row 2");
    assert!(line2.spans.iter().any(|span| {
        span.text.as_str() == "// note" && span.syntax == syntax_code(SyntaxKind::CommentLine)
    }));
    let line3 = model.row_data(3).expect("edited row 3");
    assert!(line3.spans.iter().any(|span| {
        span.text.as_str() == "let" && span.syntax == syntax_code(SyntaxKind::KeywordDeclaration)
    }));
}

#[test]
fn source_caret_measure_prefix_spans_match_painted_syntax_spans() {
    let source = "pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0\n";
    let text = source.trim_end_matches('\n');
    let layout = Rc::new(WysiwygLayout::build_source(
        source,
        1.0,
        FontMetrics::default(),
        None,
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_document_path(Some(Path::new("src/main.rs")));
    model.reset(layout.clone(), 0..0, (0, text.len()));
    let painted = model.row_data(0).expect("painted source row");
    let syntax_segments = model.syntax_segments_for_row(&layout, 0);
    assert!(
        syntax_segments.len() > 1,
        "syntax segments must be available for caret measurement"
    );
    let row = layout.row(0);
    let measured: Vec<(String, i32)> =
        ui_spans_for_range_with_syntax(&row, 0..text.len(), &[], &syntax_segments)
            .into_iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect();
    let painted_spans: Vec<(String, i32)> = painted
        .spans
        .iter()
        .map(|span| (span.text.to_string(), span.syntax))
        .collect();
    assert_eq!(
        measured, painted_spans,
        "measured prefix spans must split like the painted spans"
    );
    assert!(
        painted_spans.iter().any(|(_, syntax)| *syntax != 0),
        "source spans carry syntax scopes"
    );
    let prefix_end = text.len() - 1;
    let prefix: String = ui_spans_for_range_with_syntax(&row, 0..prefix_end, &[], &syntax_segments)
        .into_iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(prefix, &text[..prefix_end]);
}

#[test]
fn source_selection_background_uses_painted_syntax_spans() {
    let source = "System.out.println(cache.get(4)); // 4";
    let start = source.find("cache").unwrap();
    let end = start + "cache".len();
    let layout = Rc::new(WysiwygLayout::build_source(
        source,
        1.0,
        FontMetrics::default(),
        None,
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_document_path(Some(Path::new("src/Main.java")));
    model.reset(layout.clone(), start..end, (0, start));
    let row = model.row_data(0).expect("selected source row");
    assert!(row.sel_visible);
    let segments = syntax::highlight_line(Language::Java, source);
    let expected =
        layout.selection_segments_for_row_visible_with_syntax(0, &(start..end), &[], &segments);
    assert_eq!(expected.len(), 1);
    assert!((row.sel_x1 - expected[0].x1).abs() < 0.01);
    assert!((row.sel_x2 - expected[0].x2).abs() < 0.01);
    let unsplit = layout.selection_segments_for_row_visible(0, &(start..end), &[]);
    assert!(
        (row.sel_x1 - unsplit[0].x1).abs() > 0.01 || (row.sel_x2 - unsplit[0].x2).abs() > 0.01,
        "selection background must use syntax-split rounded widths"
    );
}

#[test]
fn source_rows_disable_highlighting_when_setting_is_off() {
    let source = "pub const CHAR_WIDTH_RATIO: f32 = 7.0 / 12.0\n";
    let text = source.trim_end_matches('\n');
    let layout = Rc::new(WysiwygLayout::build_source(
        source,
        1.0,
        FontMetrics::default(),
        None,
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_document_path(Some(Path::new("src/main.rs")));
    model.set_syntax_highlighting(false);
    model.reset(layout.clone(), 0..0, (0, 0));
    let plain = model.row_data(0).expect("plain source row");
    assert!(
        plain.spans.iter().all(|span| span.syntax == 0),
        "disabled highlighting must keep plain spans"
    );
    assert_eq!(
        plain
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect::<String>(),
        text
    );
    assert!(model.syntax_segments_for_row(&layout, 0).is_empty());
    // Turning it back on updates the single-row cache without a reset.
    model.set_syntax_highlighting(true);
    let highlighted = model.row_data(0).expect("highlighted source row");
    assert!(
        highlighted
            .spans
            .iter()
            .any(|span| span.syntax == syntax_code(SyntaxKind::KeywordDeclaration))
    );
    assert!(!model.syntax_segments_for_row(&layout, 0).is_empty());
}

fn rich_code_model(source: &str) -> (Rc<WysiwygLayout>, WysiwygRowsModel) {
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    (layout, model)
}

fn row_styled_text(row: &RichRow) -> Vec<(String, i32)> {
    row.spans
        .iter()
        .map(|span| (span.text.to_string(), span.syntax))
        .collect()
}

fn rendered_row_text(
    layout: &WysiwygLayout,
    index: usize,
    caret_row: usize,
    caret_local: usize,
) -> String {
    let mut images = ImageCache::default();
    build_row(
        layout,
        index,
        0,
        &(0..0),
        caret_row,
        caret_local,
        None,
        &mut images,
    )
    .spans
    .iter()
    .map(|span| span.text.to_string())
    .collect()
}

#[test]
fn rendered_code_fences_show_while_caret_is_inside_the_block() {
    let source = "before\n\n```rust\nlet x = 1;\n```\n\nafter\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let code = source.find("let x").unwrap();
    let position = layout.caret_position(code).unwrap();
    assert_eq!(
        rendered_row_text(&layout, 2, position.row, position.local),
        "```rust"
    );
    assert_eq!(
        rendered_row_text(&layout, 4, position.row, position.local),
        "```"
    );
    assert_eq!(
        rendered_row_text(&layout, 3, position.row, position.local),
        "let x = 1;"
    );

    let opening = layout
        .caret_position(source.find("```rust").unwrap())
        .unwrap();
    assert_eq!(
        rendered_row_text(&layout, 4, opening.row, opening.local),
        "```",
        "the caret on the opening fence also shows the closing fence"
    );
    let closing = layout
        .caret_position(source.find("```\n\nafter").unwrap())
        .unwrap();
    assert_eq!(
        rendered_row_text(&layout, 2, closing.row, closing.local),
        "```rust",
        "the caret on the closing fence also shows the opening fence"
    );

    let after = layout
        .caret_position(source.find("after").unwrap())
        .unwrap();
    assert_eq!(rendered_row_text(&layout, 2, after.row, after.local), "");
    assert_eq!(rendered_row_text(&layout, 4, after.row, after.local), "");
    assert_eq!(
        rendered_row_text(&layout, 3, after.row, after.local),
        "let x = 1;"
    );

    let mut preview = WysiwygLayout::build(source, &markdown::parse(source));
    preview.set_read_only(true);
    assert_eq!(
        rendered_row_text(&preview, 2, position.row, position.local),
        ""
    );
    assert_eq!(
        rendered_row_text(&preview, 4, position.row, position.local),
        ""
    );

    let mut images = ImageCache::default();
    let selected = build_row(
        &layout,
        2,
        0,
        &(code..code + 3),
        after.row,
        after.local,
        None,
        &mut images,
    );
    let selected_text: String = selected
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(
        selected_text, "",
        "a selection inside the code content does not reveal untouched fence rows"
    );
}

#[test]
fn rendered_code_fences_cover_containers_empty_and_unclosed_blocks() {
    let quoted = "> ```python\n> def run():\n>     return 1\n> ```\n";
    let layout = WysiwygLayout::build(quoted, &markdown::parse(quoted));
    let position = layout
        .caret_position(quoted.find("def run").unwrap())
        .unwrap();
    assert_eq!(
        rendered_row_text(&layout, 0, position.row, position.local),
        "> ```python"
    );
    assert_eq!(
        rendered_row_text(&layout, 3, position.row, position.local),
        "> ```"
    );

    let listed = "-   ```rust\n    let x = 1;\n    ```\n";
    let layout = WysiwygLayout::build(listed, &markdown::parse(listed));
    let position = layout
        .caret_position(listed.find("let x").unwrap())
        .unwrap();
    assert_eq!(
        rendered_row_text(&layout, 0, position.row, position.local),
        "-   ```rust"
    );
    assert_eq!(
        rendered_row_text(&layout, 2, position.row, position.local),
        "    ```"
    );

    let empty = "```\n```\n";
    let layout = WysiwygLayout::build(empty, &markdown::parse(empty));
    assert_eq!(rendered_row_text(&layout, 0, 0, 0), "```");
    assert_eq!(rendered_row_text(&layout, 1, 0, 0), "```");

    let unclosed = "```rust\ncode\n";
    let layout = WysiwygLayout::build(unclosed, &markdown::parse(unclosed));
    let position = layout
        .caret_position(unclosed.find("code").unwrap())
        .unwrap();
    assert_eq!(
        rendered_row_text(&layout, 0, position.row, position.local),
        "```rust"
    );
    assert_eq!(
        rendered_row_text(&layout, 1, position.row, position.local),
        "code"
    );
}

#[test]
fn wysiwyg_fenced_code_blocks_highlight_content_by_fence_language() {
    let source = "```rust\nfn main() { let ok = true; let n = 42; }\n```\n";
    let (_layout, model) = rich_code_model(source);
    let keyword_decl = syntax_code(SyntaxKind::KeywordDeclaration);
    let constant = syntax_code(SyntaxKind::Constant);
    let number = syntax_code(SyntaxKind::Number);

    let opening = model.row_data(0).expect("opening fence");
    assert!(
        opening.spans.iter().all(|span| span.syntax == 0),
        "fence delimiter rows stay uncolored: {:?}",
        row_styled_text(&opening)
    );
    let content = model.row_data(1).expect("code content");
    let styled = row_styled_text(&content);
    assert!(
        styled.contains(&("fn".to_owned(), keyword_decl)),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("let".to_owned(), keyword_decl)),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("true".to_owned(), constant)),
        "{styled:?}"
    );
    assert!(styled.contains(&("42".to_owned(), number)), "{styled:?}");
    let visible: String = content
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "fn main() { let ok = true; let n = 42; }");
    let closing = model.row_data(2).expect("closing fence");
    assert!(closing.spans.iter().all(|span| span.syntax == 0));

    // Unknown/missing fence tags and indented code stay plain even in
    // Wysiwyg.
    let plain_source =
        "```unknown\nfn main() {}\n```\n\n```\nlet x = 1;\n```\n\n    fn indented() {}\n";
    let (_layout, plain_model) = rich_code_model(plain_source);
    for row in 0..6 {
        let built = plain_model.row_data(row).expect("plain row");
        assert!(
            built.spans.iter().all(|span| span.syntax == 0),
            "row {row} must stay plain: {:?}",
            row_styled_text(&built)
        );
    }
}

#[test]
fn wysiwyg_fenced_code_highlight_keeps_container_prefix_uncolored() {
    let quoted = "> ```python\n> def run(x):\n>     return 42  # note\n> ```\n";
    let (_layout, model) = rich_code_model(quoted);
    let def = model.row_data(1).expect("quoted def row");
    let styled = row_styled_text(&def);
    assert!(
        styled
            .iter()
            .any(|(text, syntax)| text == "> " && *syntax == 0),
        "quote marker must stay plain: {styled:?}"
    );
    assert!(
        styled.contains(&(
            "def".to_owned(),
            syntax_code(SyntaxKind::KeywordDeclaration)
        )),
        "{styled:?}"
    );
    assert!(
        styled.contains(&(
            "run".to_owned(),
            syntax_code(SyntaxKind::FunctionDeclaration)
        )),
        "{styled:?}"
    );
    let ret = model.row_data(2).expect("quoted return row");
    let styled = row_styled_text(&ret);
    assert!(
        styled
            .iter()
            .any(|(text, syntax)| text == "> " && *syntax == 0),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("return".to_owned(), syntax_code(SyntaxKind::KeywordControl))),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("42".to_owned(), syntax_code(SyntaxKind::Number))),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("  # note".to_owned(), syntax_code(SyntaxKind::CommentLine)))
            || styled.contains(&("# note".to_owned(), syntax_code(SyntaxKind::CommentLine))),
        "{styled:?}"
    );
    let visible: String = def.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, "> def run(x):");

    let listed = "-   ```rust\n    fn list() {}\n    ```\n";
    let (_layout, list_model) = rich_code_model(listed);
    let body = list_model.row_data(1).expect("listed code row");
    let styled = row_styled_text(&body);
    assert!(
        styled.contains(&("fn".to_owned(), syntax_code(SyntaxKind::KeywordDeclaration))),
        "{styled:?}"
    );
    let visible: String = body
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "  fn list() {}");
}

#[test]
fn wysiwyg_fenced_code_highlight_carries_multiline_state_and_resets_blocks() {
    let mut source = String::from("```rust\n/* open\n");
    for _ in 0..70 {
        source.push_str("still comment\n");
    }
    source.push_str("*/\nlet x = 1;\n```\n\n```python\n# note\nx = 2\n```\n");
    let (_layout, model) = rich_code_model(&source);
    let comment_block = syntax_code(SyntaxKind::CommentBlock);

    // Row 70 lies past the 64-row checkpoint inside the block comment.
    let deep = model.row_data(70).expect("deep comment row");
    assert!(
        deep.spans.iter().all(|span| span.syntax == comment_block),
        "checkpoint jump must keep block-comment state: {:?}",
        row_styled_text(&deep)
    );
    let close = model.row_data(72).expect("closing comment line");
    assert!(
        close.spans.iter().all(|span| span.syntax == comment_block),
        "{:?}",
        row_styled_text(&close)
    );
    let after = model.row_data(73).expect("after block comment");
    let styled = row_styled_text(&after);
    assert!(
        styled.contains(&(
            "let".to_owned(),
            syntax_code(SyntaxKind::KeywordDeclaration)
        )),
        "{styled:?}"
    );
    assert!(
        styled.contains(&("1".to_owned(), syntax_code(SyntaxKind::Number))),
        "{styled:?}"
    );

    // The Python block starts fresh: its comment is a line comment, not
    // the previous Rust block comment state.
    let python = model.row_data(77).expect("python comment row");
    let styled = row_styled_text(&python);
    assert!(
        styled.contains(&("# note".to_owned(), syntax_code(SyntaxKind::CommentLine))),
        "{styled:?}"
    );
    assert!(
        styled.iter().all(|(_, syntax)| *syntax != comment_block),
        "{styled:?}"
    );
}

#[test]
fn wysiwyg_fenced_code_highlight_honors_setting_and_ime_split() {
    let source = "```rust\nlet ok = \"hello\";\n```\n";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    let keyword_decl = syntax_code(SyntaxKind::KeywordDeclaration);

    model.set_syntax_highlighting(false);
    model.reset(layout.clone(), 0..0, (0, 0));
    let plain = model.row_data(1).expect("plain code row");
    assert!(plain.spans.iter().all(|span| span.syntax == 0));
    let visible: String = plain
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "let ok = \"hello\";");

    model.set_syntax_highlighting(true);
    let lit = model.row_data(1).expect("highlighted code row");
    assert!(row_styled_text(&lit).contains(&("let".to_owned(), keyword_decl)));
    assert!(!model.syntax_segments_for_row(&layout, 1).is_empty());
    assert!(model.syntax_segments_for_row(&layout, 0).is_empty());

    let hello = layout.row(1).text.find("hello").unwrap();
    let hello_global = layout.row(1).source_start() + hello;
    model.reset(layout.clone(), 0..0, (1, hello));
    model.set_ime_selection(Some(hello_global..hello_global + "hello".len()));
    let composing = model.row_data(1).expect("IME code row");
    assert!(
        composing
            .prefix_spans
            .iter()
            .any(|span| span.text.as_str() == "let" && span.syntax == keyword_decl),
        "{:?}",
        composing
            .prefix_spans
            .iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect::<Vec<_>>()
    );
    let suffix: String = composing
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(suffix, "\";");
}

#[test]
fn wysiwyg_code_caret_spans_and_geometry_match_painted_syntax() {
    let source = "```rust\nlet value = \"hi\"; // note\n```\n";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    let text = layout.row(1).text.clone();
    model.reset(layout.clone(), 0..0, (0, text.len()));

    let painted = model.row_data(1).expect("painted code row");
    let syntax_segments = model.syntax_segments_for_row(&layout, 1);
    assert!(syntax_segments.len() > 1);
    let measured: Vec<(String, i32)> =
        ui_spans_for_range_with_syntax(&layout.row(1), 0..text.len(), &[], &syntax_segments)
            .into_iter()
            .map(|span| (span.text.to_string(), span.syntax))
            .collect();
    let painted_spans: Vec<(String, i32)> = row_styled_text(&painted);
    assert_eq!(measured, painted_spans);
    let row = layout.row(1);
    for local in 0..=text.len() {
        if !text.is_char_boundary(local) {
            continue;
        }
        let x = row.x_at_local_in_line_visible_with_syntax(local, 0, &[], &syntax_segments);
        let hit = row.local_at_x_in_line_visible_with_syntax(x, 0, &[], &syntax_segments);
        assert_eq!(hit, local, "round-trip at byte {local}");
    }
}

#[test]
fn empty_brackets_without_a_space_stay_literal_list_text() {
    let source = "- []\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    // Keep the list row inactive so the decorative bullet is painted.
    let row = build_row(
        &layout,
        0,
        0,
        &(0..0),
        1,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert!(!row.task);
    assert!(!row.show_task);
    assert_eq!(row.bullet, "•");
    assert_eq!(row.text, "- []");
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, "[]");
}

#[test]
fn code_block_task_like_lines_do_not_paint_a_checkbox() {
    let source = "```\n- [ ] literal\n```\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let offset = source.find("literal").unwrap();
    let index = layout.row_for_offset(offset);
    let local = offset - layout.row(index).source_start();
    let row = build_row(
        &layout,
        index,
        0,
        &(offset..offset),
        index,
        local,
        None,
        &mut ImageCache::default(),
    );
    assert_eq!(row.text, "- [ ] literal");
    assert!(!row.task);
    assert!(!row.show_task);
    let target = context_target_for_layout(&layout, offset, layout.visual_for_offset(offset))
        .expect("code block target");
    assert!(target.task.is_none());
}

#[test]
fn task_checkbox_origin_matches_the_list_geometry() {
    let source = "- [ ] task\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let caret = source.find("task").unwrap();
    let row = build_row(
        &layout,
        0,
        0,
        &(caret..caret),
        0,
        caret,
        None,
        &mut ImageCache::default(),
    );
    assert!(row.task);
    assert!(row.show_task);
    assert!((row.task_x - (row.indent - row.bullet_offset + 2.0)).abs() < 0.01);
}

#[test]
fn selected_display_text_renders_table_cells_without_markup() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let mut tabs = chainnote::app::tab_manager::TabManager::new();
    let inserted = tabs.active_mut().replace_source_range(0..0, source, 0, 0);
    assert!(inserted);
    let first = source.find('a').unwrap();
    let last = source.find('2').unwrap() + 1;
    tabs.active_mut().update_cursor(last, first);
    let shared = crate::ui_bridge::Shared::new(
        tabs,
        app_settings::Settings::default(),
        chainnote::app::folder_tree::FolderTree::default(),
        None,
    );
    shared.wysiwyg.borrow_mut().layout = Some(Rc::new(WysiwygLayout::build(
        source,
        &markdown::parse(source),
    )));

    assert_eq!(
        selected_display_text(&shared).as_deref(),
        Some("a\tb\n1\t2")
    );
}

#[test]
fn table_rows_expose_rendered_cells_without_raw_pipes() {
    let source = "| Left | Center |
| :--- | :---: |
| a | **b** |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));

    let header = build_row(
        &layout,
        0,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert!(header.table);
    assert!(header.table_header);
    assert!(!header.sel_visible);
    let cells: Vec<_> = header.table_cells.iter().collect();
    assert_eq!(cells.len(), 2);
    let first: Vec<_> = cells[0].spans.iter().collect();
    assert_eq!(first[0].text.as_str(), "Left");
    assert_eq!(cells[0].alignment, 0);
    assert_eq!(cells[1].alignment, 1);
    assert_eq!(
        header.table_width,
        layout.row(0).table.as_ref().unwrap().total_width
    );

    let body = build_row(
        &layout,
        2,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert!(body.table);
    assert!(!body.table_header);
    let cells: Vec<_> = body.table_cells.iter().collect();
    let bold: Vec<_> = cells[1].spans.iter().collect();
    assert!(
        bold.iter()
            .any(|span| span.bold && span.text.as_str() == "b")
    );
    assert!(
        cells
            .iter()
            .flat_map(|cell| cell.spans.iter())
            .all(|span| !span.marker)
    );

    let delimiter = build_row(
        &layout,
        1,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert!(delimiter.table);
    assert!(delimiter.table_delimiter);
    assert_eq!(delimiter.table_cells.iter().count(), 0);
}

#[test]
fn table_cell_editing_exposes_active_raw_spans_and_selection() {
    let source = "| **a** | b |
| - | - |
| 1 | 2 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let a = source.find('a').unwrap();
    let caret_local = a + 1 - row.source_start();
    let rich = build_row(
        &layout,
        0,
        0,
        &(a..a + 1),
        0,
        caret_local,
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = rich.table_cells.iter().collect();
    assert_eq!(cells.len(), 2);
    assert!(cells[0].active);
    assert!(!cells[1].active);
    assert!(cells[0].sel_visible);
    assert!(cells[0].sel_x2 > cells[0].sel_x1);
    let active_text: String = cells[0]
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(active_text, "**a**");
    assert!(cells[0].spans.iter().any(|span| span.marker));
    let prefix: String = cells[0]
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    let suffix: String = cells[0]
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(format!("{prefix}{suffix}"), "**a**");
    let inactive_text: String = cells[1]
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(inactive_text, "b");
    assert!(cells[1].spans.iter().all(|span| !span.marker));
}

#[test]
fn table_selection_delete_mode_promotes_full_rows_and_columns() {
    let source = "| a | b | c |
| - | - | - |
| 1 | 2 | 3 |
| 4 | 5 | 6 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let grid = &layout.rows[0].table.as_ref().expect("table grid").grid;

    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 2..3,
                columns: 0..3,
            },
        ),
        TableSelectionDelete::Rows(2..3),
        "a full body row removes the row"
    );
    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 2..4,
                columns: 0..3,
            },
        ),
        TableSelectionDelete::Rows(2..4),
        "multiple full body rows remove the rows"
    );
    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 0..4,
                columns: 1..2,
            },
        ),
        TableSelectionDelete::Columns(1..2),
        "a full column removes the column"
    );
    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 2..4,
                columns: 0..2,
            },
        ),
        TableSelectionDelete::Clear,
        "a partial rectangle only clears contents"
    );
    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 0..1,
                columns: 0..3,
            },
        ),
        TableSelectionDelete::Rows(0..1),
        "the header row promotes the next body row"
    );
    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 0..3,
                columns: 0..3,
            },
        ),
        TableSelectionDelete::Rows(0..3),
        "header plus body rows promote the next remaining row"
    );
    assert_eq!(
        table_selection_delete_mode(
            grid,
            &markdown::TableCellSelection {
                rows: 0..4,
                columns: 0..3,
            },
        ),
        TableSelectionDelete::Table,
        "the whole table selection removes the table"
    );
}

#[test]
fn table_rectangle_selection_highlights_every_selected_cell() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let one = source.find('1').unwrap();
    let four = source.find('4').unwrap();
    let selection = one..four + 1;
    let caret_local = one - layout.row(2).source_start();

    let row2 = build_row(
        &layout,
        2,
        0,
        &selection,
        2,
        caret_local,
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = row2.table_cells.iter().collect();
    assert!(cells[0].sel_visible);
    assert!(cells[1].sel_visible);
    assert_eq!(cells[0].sel_x1, 0.0);
    assert!((cells[0].sel_x2 - cells[0].width).abs() < 0.01);

    let row3 = build_row(
        &layout,
        3,
        0,
        &selection,
        2,
        caret_local,
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = row3.table_cells.iter().collect();
    assert!(cells[0].sel_visible);
    assert!(cells[1].sel_visible);

    let header = build_row(
        &layout,
        0,
        0,
        &selection,
        2,
        caret_local,
        None,
        &mut ImageCache::default(),
    );
    assert!(header.table_cells.iter().all(|cell| !cell.sel_visible));

    // A normal text selection inside one cell keeps the partial
    // active-cell highlight instead of selecting the whole cell.
    let single = build_row(
        &layout,
        2,
        0,
        &(one..one + 1),
        2,
        caret_local,
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = single.table_cells.iter().collect();
    assert!(cells[0].sel_visible);
    assert!(!cells[1].sel_visible);
    assert!(cells[0].sel_x1 > 0.0);
}

#[test]
fn table_rows_paint_selection_only_inside_cells() {
    let source = "| a | b |\n| - | - |\n| A | B |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let b = source.find('B').unwrap();
    let row = build_row(
        &layout,
        2,
        0,
        &(b..b + 1),
        2,
        b + 1 - layout.row(2).source_start(),
        None,
        &mut ImageCache::default(),
    );
    assert!(row.table);
    assert!(
        !row.sel_visible,
        "the cell highlight replaces the flat row-wide rectangle"
    );
    let cells: Vec<_> = row.table_cells.iter().collect();
    assert!(!cells[0].sel_visible);
    assert!(cells[1].sel_visible);
}

#[test]
fn partial_table_selection_does_not_depend_on_the_caret_end() {
    let source = "before\n\n| a | b |\n| - | - |\n| 12 | 34 |\n\nafter\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let four = source.find('4').unwrap();
    let after = source.find("after").unwrap();
    // The selection starts on the last character of cell 1 and leaves the
    // table to the right, so only part of that cell is selected.
    let selection = four..after + "after".len();
    let table_row = layout.row_for_offset(four);
    let after_row = layout.row_for_offset(after);
    let forward = build_row(
        &layout,
        table_row,
        0,
        &selection,
        after_row,
        after - layout.row(after_row).source_start(),
        None,
        &mut ImageCache::default(),
    );
    // A reversed drag keeps the same selection but the caret inside the
    // cell; both directions must paint the same text.
    let backward = build_row(
        &layout,
        table_row,
        0,
        &selection,
        table_row,
        four - layout.row(table_row).source_start(),
        None,
        &mut ImageCache::default(),
    );
    let unit = layout.row(table_row).char_width();
    let pad = wysiwyg::TABLE_CELL_PADDING_X;
    let forward_cells: Vec<_> = forward.table_cells.iter().collect();
    let backward_cells: Vec<_> = backward.table_cells.iter().collect();
    assert!(!forward_cells[0].sel_visible);
    assert!(forward_cells[1].sel_visible);
    assert!(backward_cells[1].sel_visible);
    assert!((forward_cells[1].sel_x1 - (pad + unit)).abs() < 0.01);
    assert!((forward_cells[1].sel_x2 - (pad + 2.0 * unit)).abs() < 0.01);
    assert!((forward_cells[1].sel_x1 - backward_cells[1].sel_x1).abs() < 0.01);
    assert!((forward_cells[1].sel_x2 - backward_cells[1].sel_x2).abs() < 0.01);
}

#[test]
fn read_only_partial_table_selection_uses_rendered_text_geometry() {
    let source = "| **a** | b |\n| - | - |\n| 1 | 2 |\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    layout.set_read_only(true);
    let a = source.find('a').unwrap();
    let row = build_row(
        &layout,
        0,
        0,
        &(a..a + 1),
        0,
        a + 1 - layout.row(0).source_start(),
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = row.table_cells.iter().collect();
    assert!(!cells[0].active);
    assert!(cells[0].sel_visible);
    let unit = layout.row(0).char_width();
    let pad = wysiwyg::TABLE_CELL_PADDING_X;
    assert!(
        (cells[0].sel_x1 - pad).abs() < 0.01,
        "the highlight starts at the painted `a`, not after `**`"
    );
    assert!(
        (cells[0].sel_x2 - (pad + unit)).abs() < 0.01,
        "the highlight covers one visible glyph, not the raw markers"
    );
}

#[test]
fn document_selection_highlights_every_table_cell() {
    let source = "intro\n\n| a | b |\n| - | - |\n| 1 | 20 |\n\noutro\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let selection = 0..source.len();
    let caret_row = layout.row_for_offset(source.len());
    let caret_local = source.len() - layout.row(caret_row).source_start();

    let mut saw_table_row = false;
    for index in 0..layout.rows.len() {
        let row = build_row(
            &layout,
            index,
            0,
            &selection,
            caret_row,
            caret_local,
            None,
            &mut ImageCache::default(),
        );
        if !row.table || row.table_delimiter {
            continue;
        }
        saw_table_row = true;
        let cells: Vec<_> = row.table_cells.iter().collect();
        assert_eq!(cells.len(), 2);
        for (column, cell) in cells.iter().enumerate() {
            assert!(
                cell.sel_visible,
                "row {index} cell {column} is not selected"
            );
            assert_eq!(cell.sel_x1, 0.0);
            assert!((cell.sel_x2 - cell.width).abs() < 0.01);
        }
    }
    assert!(saw_table_row);

    // A selection that starts before the table still fully highlights the
    // cells it covers; the endpoint cell keeps the partial highlight.
    let two = source.find('2').unwrap();
    let selection = 0..two + 1;
    let row = build_row(
        &layout,
        4,
        0,
        &selection,
        4,
        two + 1 - layout.row(4).source_start(),
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = row.table_cells.iter().collect();
    assert!(cells[0].sel_visible);
    assert_eq!(cells[0].sel_x1, 0.0);
    assert!((cells[0].sel_x2 - cells[0].width).abs() < 0.01);
    assert!(cells[1].sel_visible);
    assert!(cells[1].sel_x1 > 0.0);
    assert!(cells[1].sel_x2 > cells[1].sel_x1);
    assert!(cells[1].sel_x2 < cells[1].width);
}

#[test]
fn table_cell_hidden_input_keeps_a_typed_trailing_space() {
    let source = "| a  | b |
| - | - |
| 1 | 2 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let a = source.find('a').unwrap();
    let caret = a + 2;
    let input = table_cell_input(row, caret).expect("cell input");
    assert_eq!(input.cell, 0);
    assert_eq!(input.start, a);
    assert_eq!(&row.text[input.range.clone()], "a ");
    assert_eq!(input.cursor, 2);

    // The hidden input text and caret must insert after the typed space,
    // before the table's original padding.
    let (range, replacement) = wysiwyg::line_diff("a ", "a b").expect("insert b");
    assert_eq!(range, 2..2);
    assert_eq!(replacement, "b");
    let mut typed = source.to_owned();
    let at = input.start + range.start;
    typed.replace_range(at..at, &replacement);
    assert!(typed.starts_with("| a b | b |"), "{typed:?}");

    // The row model keeps cell 0 active while the caret is in its padding
    // so the caret and the IME preedit stay visible.
    let rich = build_row(
        &layout,
        0,
        0,
        &(0..0),
        0,
        caret - row.source_start(),
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = rich.table_cells.iter().collect();
    assert!(cells[0].active);
    let prefix: String = cells[0]
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    let suffix: String = cells[0]
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    // The preedit prefix includes the typed space so the IME box is
    // anchored at the caret; the normal active spans stay content-only so
    // the table alignment does not shift while the user types.
    assert_eq!(format!("{prefix}{suffix}"), "a ");
    let spans: String = cells[0]
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(spans, "a");
}

#[test]
fn table_cell_caret_measure_uses_raw_marker_spans() {
    let source = "| Left | Center |
| :--- | :---: |
| **a** b | c |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(2);
    let b = source.find("**a** b").unwrap() + "**a** ".len();
    let measure = table_cell_caret_measure(row, b + 1).expect("caret measure");
    let prefix: String = measure
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(prefix, "**a** b");
    assert!(
        measure
            .prefix_spans
            .iter()
            .any(|span| span.marker && span.text.as_str() == "**")
    );
    assert!(
        measure
            .prefix_spans
            .iter()
            .any(|span| span.bold && span.text.as_str() == "a"),
        "the measurement must include the bold run that shifts the painted text"
    );
    assert_eq!(
        measure.prefix_start,
        row.table_cell_x(0).unwrap() + wysiwyg::TABLE_CELL_PADDING_X
    );
    assert_eq!(measure.alignment, 0);
    let cell_text: String = measure
        .cell_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(cell_text, "**a** b");
    assert!(measure.cell_width > 0.0);

    let c = source.rfind('c').unwrap();
    let center = table_cell_caret_measure(row, c + 1).expect("center cell measure");
    assert_eq!(center.alignment, 1);
    assert!(
        center.prefix_start > measure.prefix_start,
        "the second cell starts after the first"
    );
}

#[test]
fn table_cell_caret_measure_keeps_a_typed_trailing_space() {
    let source = "| a  | b |
| - | - |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let a = source.find('a').unwrap();
    let measure = table_cell_caret_measure(row, a + 2).expect("caret measure");
    let prefix: String = measure
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(prefix, "a ");
    assert_eq!(measure.alignment, 0);
}

#[test]
fn table_delete_actions_follow_the_caret_row_and_column_count() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let a = source.find('a').unwrap();
    let one = source.find('1').unwrap();
    let delimiter = source.find("| - |").unwrap();
    assert_eq!(table_delete_actions_at(&layout, a), (false, true));
    assert_eq!(table_delete_actions_at(&layout, one), (true, true));
    assert_eq!(table_delete_actions_at(&layout, delimiter), (false, false));
    assert_eq!(
        table_delete_actions_at(&layout, source.len()),
        (false, false)
    );

    let single = "| a |
| - |
| 1 |
";
    let single_layout = WysiwygLayout::build(single, &markdown::parse(single));
    let single_one = single.find('1').unwrap();
    assert_eq!(
        table_delete_actions_at(&single_layout, single_one),
        (true, false),
        "the last column cannot be deleted"
    );
}

#[test]
fn table_add_column_action_spans_the_table() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
| 3 | 4 |
";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let centers: Vec<bool> = (0..4)
        .map(|index| {
            build_row(
                &layout,
                index,
                0,
                &(0..0),
                0,
                0,
                None,
                &mut ImageCache::default(),
            )
            .table_action_center
        })
        .collect();
    assert_eq!(centers, vec![false, false, false, true]);
    let anchor = build_row(
        &layout,
        3,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert!(anchor.table_action_y < 0.0);
    assert!((anchor.table_action_height - 91.0).abs() < 0.01);
    let header_row = build_row(
        &layout,
        0,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert_eq!(header_row.table_action_table, anchor.table_action_table);
    assert!((header_row.table_action_height - 91.0).abs() < 0.01);
    assert!(!header_row.table_action_center);

    // A header-only table anchors the action on the header row.
    let header_only = "| a | b |
| - | - |
";
    let header_layout = WysiwygLayout::build(header_only, &markdown::parse(header_only));
    let header = build_row(
        &header_layout,
        0,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    assert!(header.table_action_center);
    assert!((header.table_action_y - 0.0).abs() < 0.01);
    assert!((header.table_action_height - 31.0).abs() < 0.01);
    assert!(
        !build_row(
            &header_layout,
            1,
            0,
            &(0..0),
            0,
            0,
            None,
            &mut ImageCache::default()
        )
        .table_action_center
    );
}

#[test]
fn table_grid_lookup_uses_the_live_source_line() {
    let source = "prefix

| a | b |
| - | - |
| 1 | 2 |
";
    let line_start = source.find("| a").unwrap();
    let grid = table_grid_for_line(source, line_start).expect("table grid");
    assert_eq!(grid.column_count, 2);
    assert_eq!(grid.row_for_line_start(line_start), Some(0));

    let shifted = "a longer prefix

| a | b |
| - | - |
| 1 | 2 |
";
    let line_start = shifted.find("| a").unwrap();
    let grid = table_grid_for_line(shifted, line_start).expect("shifted grid");
    assert_eq!(grid.row_for_line_start(line_start), Some(0));
}

#[test]
fn named_keys_are_not_inserted_as_text() {
    assert!(is_text_input("a"));
    assert!(is_text_input("中"));
    assert!(is_text_input("😀"));
    assert!(is_text_input(" "));
    assert!(!is_text_input(""));
    assert!(!is_text_input("\u{10}"), "Shift");
    assert!(!is_text_input("\u{11}"), "Control");
    assert!(!is_text_input("\u{12}"), "Alt");
    assert!(!is_text_input("\u{14}"), "CapsLock");
    assert!(!is_text_input("\u{15}"), "ShiftR");
    assert!(!is_text_input("\u{F704}"), "F1");
    assert!(!is_text_input("\u{F735}"), "Menu");
}

#[test]
fn plain_arrows_collapse_a_selection_to_its_edges() {
    let selection = 3..9;
    assert_eq!(collapse_selection(CaretMotion::Left, &selection), Some(3));
    assert_eq!(collapse_selection(CaretMotion::Right, &selection), Some(9));
    assert_eq!(collapse_selection(CaretMotion::Up, &selection), None);
    assert_eq!(collapse_selection(CaretMotion::Left, &(3..3)), None);
}

#[test]
fn strike_segments_cover_only_the_styled_run() {
    let source = "~~done~~ and plain";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let segments = strike_segments_for_line(&row, 0, &[], None);
    assert_eq!(segments.len(), 1);
    assert!(segments[0].x2 > segments[0].x1);
    assert!(segments[0].x1 >= row.content_x);

    let visible = wysiwyg::visible_markers_for_caret(&row, 0);
    let active_segments = strike_segments_for_line(&row, 0, &visible, None);
    assert_eq!(active_segments.len(), 1);
    assert!(active_segments[0].x2 > active_segments[0].x1);
}

#[test]
fn selection_reveals_markers_on_non_caret_rows_only_when_touched() {
    let source = "plain\n\n# 标题\n\n**粗体** 尾部\n\n未选 **保留**\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    let heading = source.find("标题").unwrap();
    let bold_text = source.find("粗体").unwrap();
    let selection = heading..bold_text + "粗体".len();

    let selected_heading = build_row(&layout, 2, 0, &selection, 0, 0, None, &mut cache);
    let visible: String = selected_heading
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "# 标题");

    let selected_bold = build_row(&layout, 4, 0, &selection, 0, 0, None, &mut cache);
    let visible: String = selected_bold
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "**粗体** 尾部");

    let untouched = build_row(&layout, 6, 0, &selection, 0, 0, None, &mut cache);
    let visible: String = untouched
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "未选 保留");

    let tail = source.find("尾部").unwrap();
    let plain_tail = build_row(
        &layout,
        4,
        0,
        &(tail..tail + "尾部".len()),
        0,
        0,
        None,
        &mut cache,
    );
    let visible: String = plain_tail
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(
        visible, "粗体 尾部",
        "a selection touching only plain text must not reveal untouched inline markers"
    );

    layout.set_read_only(true);
    let preview = build_row(&layout, 4, 0, &selection, 0, 0, None, &mut cache);
    let visible: String = preview
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(
        visible, "粗体 尾部",
        "read-only preview keeps markers hidden"
    );
}

#[test]
fn selecting_a_standalone_image_row_shows_its_source_unless_read_only() {
    let source = "first\n\n![图](missing.png)\n\nlast\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    let start = source.find("first").unwrap();
    let end = source.find("last").unwrap();
    let selected = build_row(&layout, 2, 0, &(start..end), 0, 0, None, &mut cache);
    assert!(selected.image_source);
    assert!(!selected.show_image);
    assert!(!selected.show_image_placeholder);
    let visible: String = selected
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "![图](missing.png)");

    layout.set_read_only(true);
    let preview = build_row(&layout, 2, 0, &(start..end), 0, 0, None, &mut cache);
    assert!(!preview.image_source);
    assert!(preview.show_image_placeholder);
}

#[test]
fn footnote_citations_render_as_superscript_chips_away_from_the_caret() {
    let source = "text[^a] and [^b]\n\n[^a]: note\n\n[^b]: other\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let spans = ui_spans_for_range(&row, 0..row.text.len(), &[]);
    let chips: Vec<_> = spans.iter().filter(|span| span.chip).collect();
    assert_eq!(chips.len(), 2);
    assert_eq!(chips[0].text.as_str(), "1");
    assert_eq!(chips[1].text.as_str(), "2");

    // The chip is narrower than the `[^a]` source it replaces.
    let footnote = row
        .spans
        .iter()
        .find(|span| span.footnote)
        .expect("footnote span");
    let chip = row.footnote_chip_width(footnote).expect("chip width");
    assert!(chip > 0.0 && chip < row.char_width * 4.0);

    // Only the citation under the caret reveals its source; the other
    // stays a superscript chip.
    let visible = wysiwyg::visible_markers_for_caret(&row, footnote.range.start);
    let spans = ui_spans_for_range(&row, 0..row.text.len(), &visible);
    assert!(
        spans
            .iter()
            .any(|span| !span.chip && span.text.as_str() == "[^a]")
    );
    assert_eq!(spans.iter().filter(|span| span.chip).count(), 1);
    assert_eq!(
        spans
            .iter()
            .find(|span| span.chip)
            .expect("second citation chip")
            .text
            .as_str(),
        "2"
    );
}

#[test]
fn footnote_definition_prefix_uses_the_footnote_color() {
    let source = "ref[^a]\n\n[^a]: note\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));

    let definition = layout
        .rows
        .iter()
        .find(|row| row.footnote.is_some())
        .expect("definition row");
    let visible = wysiwyg::visible_markers_for_caret(&definition, 0);
    let spans = ui_spans_for_range(&definition, 0..definition.text.len(), &visible);
    let prefix = spans
        .iter()
        .find(|span| span.text.as_str().contains("[^a]:"))
        .expect("definition prefix");
    assert!(prefix.footnote);
    assert!(!prefix.chip);

    // A citation revealed by the caret uses the same footnote color.
    let body = &layout.row(0);
    let citation = body
        .spans
        .iter()
        .find(|span| span.footnote)
        .expect("citation span");
    let visible = wysiwyg::visible_markers_for_caret(body, citation.range.start);
    let spans = ui_spans_for_range(body, 0..body.text.len(), &visible);
    assert!(
        spans
            .iter()
            .any(|span| span.footnote && !span.chip && span.text.as_str().contains("[^a]"))
    );
}

#[test]
fn footnote_definition_label_resolves_body_and_separator_rows() {
    let source = "[^a]: first\n    second\n    \n    third\n\n[^b]: other\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(footnote_definition_label(&layout, 0), Some("a"));
    assert_eq!(footnote_definition_label(&layout, 1), Some("a"));
    // Blank separators are not clickable content; body rows still resolve
    // across them.
    assert_eq!(footnote_definition_label(&layout, 2), None);
    assert_eq!(footnote_definition_label(&layout, 3), Some("a"));
    assert_eq!(footnote_definition_label(&layout, 5), Some("b"));
    assert_eq!(footnote_definition_label(&layout, 6), None);
}

#[test]
fn footnote_definition_target_resolves_content_to_first_citation() {
    let source = "ref[^a]\n\n[^a]: first\n    second\n\n[^b]: orphan\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let citation = source.find("[^a]").expect("citation");
    for needle in ["[^a]:", "first", "second"] {
        let offset = source.find(needle).expect(needle);
        assert_eq!(
            footnote_definition_target_at(&layout, offset),
            Some(citation),
            "definition content {needle:?} must jump to the first citation"
        );
    }
    // Plain text, blank separators and unreferenced definitions have no
    // jump target.
    assert_eq!(
        footnote_definition_target_at(&layout, source.find("ref").unwrap()),
        None
    );
    let separator = source.find("\n\n[^b]").unwrap() + 1;
    assert_eq!(footnote_definition_target_at(&layout, separator), None);
    assert_eq!(
        footnote_definition_target_at(&layout, source.find("orphan").unwrap()),
        None
    );
}

#[test]
fn footnote_definition_rows_form_one_card_and_split_between_definitions() {
    let source = "[^a]: first\n    second\n\n[^b]: other\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();

    let first = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(first.footnote_body);
    assert!(first.footnote_first);
    assert!(!first.footnote_last);
    // The caret row reveals `[^label]:` and hides the number chip.
    assert!(first.bullet.is_empty());

    let inactive = build_row(&layout, 0, 0, &(0..0), 1, 0, None, &mut cache);
    assert!(!inactive.bullet.is_empty());

    let second = build_row(&layout, 1, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(second.footnote_body);
    assert!(!second.footnote_first);
    assert!(second.footnote_last);

    // A new definition starts a new card even though the previous row was
    // also part of a footnote body.
    let next = build_row(&layout, 3, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(next.footnote_body);
    assert!(next.footnote_first);
    assert!(next.footnote_last);
}

#[test]
fn multi_paragraph_footnote_keeps_one_card_across_internal_blank_rows() {
    let source = "[^a]: first\n    \n    second\n\n[^b]: other\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    let first = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
    let separator = build_row(&layout, 1, 0, &(0..0), 0, 0, None, &mut cache);
    let second = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(first.footnote_first && !first.footnote_last);
    assert!(separator.footnote_body && !separator.footnote_first && !separator.footnote_last);
    assert!(!second.footnote_first && second.footnote_last);
}

#[test]
fn footnote_badge_stays_inside_the_writing_column() {
    let source = "[^a]: note\n    more\n\nref[^a]\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    let inactive = build_row(&layout, 0, 0, &(0..0), 3, 0, None, &mut cache);
    assert_eq!(inactive.kind.as_str(), "footnote-definition");
    assert!(inactive.footnote_body);
    assert!(!inactive.bullet.is_empty());
    let badge_x = (inactive.indent - inactive.bullet_offset).max(2.0);
    assert!(
        (badge_x - layout.block_left()).abs() < 0.01,
        "badge x {badge_x} must start at the writing column edge {}",
        layout.block_left()
    );
    assert!(
        (inactive.indent - (badge_x + wysiwyg::FOOTNOTE_BADGE_WIDTH)).abs() < 0.01,
        "the body keeps its original tight position right of the badge"
    );
    assert!(
        (inactive.block_left - (layout.block_left() + wysiwyg::FOOTNOTE_INDENT)).abs() < 0.01,
        "the definition card moves with the badge and body"
    );
    assert!((inactive.prefix_start - inactive.indent).abs() < 0.01);

    let active = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(active.bullet.is_empty());
    assert!(
        (active.prefix_start - layout.block_left()).abs() < 0.01,
        "the revealed prefix starts on the plain-text column"
    );
    assert!(
        (active.block_left - layout.block_left()).abs() < 0.01,
        "the editing definition card returns to the normal block edge"
    );

    let body = build_row(&layout, 1, 0, &(0..0), 3, 0, None, &mut cache);
    assert!(body.footnote_body);
    assert!((body.indent - inactive.indent).abs() < 0.01);
    assert!((body.block_left - inactive.block_left).abs() < 0.01);
}

#[test]
fn strike_offset_follows_the_measured_vertical_metrics() {
    let source = "~~done~~";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    // Default metrics: 0.93 em ascent and 0.70 em cap height center the
    // line 0.58 em below the text-flow top.
    let default_offset = strike_offset_for_row(&row);
    assert!((default_offset - row.font_size * 0.58).abs() < 0.01);

    // A fallback font with a taller ascent must move the line down with its
    // baseline; otherwise lowercase glyphs end up entirely below the line.
    let metrics = FontMetrics {
        ascent: 1.0,
        cap_height: 0.72,
        ..FontMetrics::default()
    };
    let tall = WysiwygLayout::build_with_font(source, &markdown::parse(source), 1.0, metrics);
    let tall_offset = strike_offset_for_row(&tall.row(0));
    assert!((tall_offset - tall.row(0).font_size * 0.64).abs() < 0.01);
    assert!(tall_offset > default_offset + 0.8);

    // Faces without a cap height use the x-height, and a missing x-height
    // falls back to the conventional 0.30 em strikeout offset.
    let x_only = WysiwygLayout::build_with_font(
        source,
        &markdown::parse(source),
        1.0,
        FontMetrics {
            ascent: 0.9,
            x_height: 0.5,
            cap_height: 0.0,
            ..FontMetrics::default()
        },
    );
    assert!((strike_offset_for_row(&x_only.row(0)) - 14.0 * 0.65).abs() < 0.01);

    let no_vertical = WysiwygLayout::build_with_font(
        source,
        &markdown::parse(source),
        1.0,
        FontMetrics {
            ascent: 0.9,
            x_height: 0.0,
            cap_height: 0.0,
            ..FontMetrics::default()
        },
    );
    assert!((strike_offset_for_row(&no_vertical.row(0)) - 14.0 * 0.60).abs() < 0.01);
}

#[test]
fn link_segments_cover_only_openable_link_text() {
    let source = "before [link](https://example.com) after [bad](javascript:alert(1)) and local [a](notes/a.md)";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let segments = link_segments_for_line(&row, 0, &[], None);
    assert_eq!(segments.len(), 2, "external and local links only");
    assert!(segments.iter().all(|segment| segment.x2 > segment.x1));
    assert!(segments.iter().all(|segment| segment.x1 >= row.content_x));

    let visible = wysiwyg::visible_markers_for_caret(&row, source.find("link").unwrap());
    let active = link_segments_for_line(&row, 0, &visible, None);
    assert_eq!(active.len(), 2);
    assert!(
        active.iter().all(|segment| segment.x2 > segment.x1),
        "revealing markers must not underline them"
    );
}

#[test]
fn link_segments_follow_wrapped_visual_lines() {
    let source = "[a long link label across lines](https://example.com/very/long/path)";
    let layout = WysiwygLayout::build_with_font_wrap(
        source,
        &markdown::parse(source),
        1.0,
        FontMetrics::default(),
        Some(120.0),
    );
    let row = layout.row(0);
    assert!(row.line_count() > 1);
    let mut segments = Vec::new();
    for line in 0..row.line_count() {
        segments.extend(link_segments_for_line(&row, line, &[], None));
    }
    assert!(
        segments.len() >= row.line_count(),
        "each wrapped line carrying link text needs its own segment"
    );
    assert!(segments.iter().all(|segment| segment.x2 > segment.x1));
}

#[test]
fn link_offset_sits_below_the_baseline_inside_the_row() {
    let source = "[link](https://example.com)";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let y = text_top_for_row(&row) + link_offset_for_row(&row);
    assert!(y > row.font_size * row.metrics().ascent);
    assert!(y + 1.0 <= row.line_height + 0.01);
}

#[test]
fn table_link_segments_cover_only_link_text() {
    let source =
        "| [a](https://example.com) | [bad](javascript:alert(1)) |\n| - | - |\n| 1 | 2 |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = build_row(
        &layout,
        0,
        0,
        &(0..0),
        0,
        0,
        None,
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = row.table_cells.iter().collect();
    assert_eq!(cells[0].link_segments.iter().count(), 1);
    assert!(
        cells[0]
            .link_segments
            .iter()
            .all(|segment| segment.x2 > segment.x1)
    );
    assert_eq!(cells[1].link_segments.iter().count(), 0);
    let y = text_top_for_row(&layout.row(0)) + link_offset_for_row(&layout.row(0));
    assert!(y + 1.0 <= layout.row(0).line_height + 0.01);
}

#[test]
fn quote_bars_follow_depth_and_hide_when_the_prefix_is_visible() {
    let source = "> plain\n> > nested\n> > > deep\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let bars = |index: usize, caret: usize| {
        let row = layout.row(index);
        let visible = wysiwyg::visible_markers_for_caret(&row, caret);
        quote_bars_for_row(&row, &visible)
    };

    // Inactive rows keep the decorative bars.
    let inactive = |index: usize| quote_bars_for_row(&layout.row(index), &[]);
    assert_eq!(inactive(0).len(), 1);
    assert_eq!(inactive(1).len(), 2);
    assert_eq!(inactive(2).len(), 3);

    // The caret row always shows its literal `>` chain, so the bar is
    // hidden even when the caret sits in the quote content.
    let content = layout.row(1).text.find('n').unwrap();
    assert!(bars(0, layout.row(0).text.len()).is_empty());
    assert!(bars(1, content).is_empty());
    assert!(bars(2, layout.row(2).text.find('d').unwrap()).is_empty());
    assert!(bars(1, 0).is_empty(), "revealed `>` must replace the bar");
}

#[test]
fn row_model_marks_selection_on_non_first_rows() {
    let source = "one\ntwo three\nfour";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build(source, &doc));
    let row_start = layout.row(1).source_start();
    let row_end = layout.row(1).source_end();
    let caret_local = row_end - row_start;
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout, row_start + 2..row_end, (1, caret_local));

    let selected = model.row_data(1).expect("selected row");
    assert!(selected.sel_visible);
    assert!(selected.sel_x2 > selected.sel_x1);
    assert!(!model.row_data(0).expect("earlier row").sel_visible);
    assert!(!model.row_data(2).expect("later row").sel_visible);
}

#[test]
fn wrapped_row_dto_text_is_bounded_to_the_visual_line() {
    let text = "word ".repeat(20_000);
    let source = format!("{text}\n");
    let doc = markdown::parse(&source);
    let layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(120.0),
    );
    let row = layout.row(0);
    assert!(row.line_count() > 10);
    let mut cache = ImageCache::default();
    for line in [0usize, row.line_count() / 2, row.line_count() - 1] {
        let built = build_row(&layout, 0, line, &(0..0), 1, 0, None, &mut cache);
        let visual = row.visual_line(line);
        let expected = row
            .text
            .get(visual.start..visual.end)
            .expect("visual line slice");
        assert_eq!(
            built.text.as_str(),
            expected,
            "RichRow.text must carry only the requested visual line"
        );
        assert!(built.text.len() < row.text.len());
    }
}

#[test]
fn visual_row_model_splits_wrapped_rows_and_keeps_markers_per_line() {
    let source = "- one two three four five six seven eight nine ten eleven twelve
";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build_with_font_wrap(
        source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(120.0),
    ));
    let line_count = layout.row(0).line_count();
    assert!(line_count > 1);
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 5));
    assert_eq!(model.row_count(), layout.visual_line_count());

    let first = model.row_data(0).expect("first visual line");
    let second = model.row_data(1).expect("second visual line");
    assert_eq!(first.height, layout.row(0).line_height);
    assert_eq!(second.height, layout.row(0).line_height);
    // The caret is on this list row, so the literal prefix is inline and
    // the decorative bullet is hidden; the continuation never has a
    // prefix/bullet.
    assert!(
        first.bullet.is_empty(),
        "active row shows the literal prefix"
    );
    assert!(second.bullet.is_empty(), "continuation has no bullet");
    assert!(first.spans.iter().any(|span| span.marker));
    assert!(!second.spans.iter().next().is_none());
    // Continuation rows start after the revealed prefix so their text
    // lines up with the first visual line's text, not under the marker.
    let row = layout.row(0);
    let visible = wysiwyg::visible_markers_for_caret(&row, 5);
    let text_start = row
        .spans
        .iter()
        .find(|span| !span.marker)
        .expect("list text")
        .range
        .start;
    let first_text_x = row.x_at_local_in_line_visible(text_start, 0, &visible);
    assert!(second.prefix_start > first.prefix_start);
    assert!((second.prefix_start - first_text_x).abs() < 0.01);
    assert_eq!(model.row_data(model.row_count()), None);

    // The caret line owns the IME prefix/suffix split; other visual lines
    // of the same source row do not.
    let caret_local = layout.row(0).visual_line(1).start + 2;
    model.update(0..0, (0, caret_local), &[]);
    let first = model.row_data(0).expect("first visual line");
    let second = model.row_data(1).expect("second visual line");
    assert!(first.prefix_spans.iter().next().is_none());
    assert!(!second.prefix_spans.iter().next().is_none());
    // The caret is on a continuation, but the whole item stays active:
    // the prefix remains inline and every visual line keeps its active
    // indentation.
    assert_eq!(first.prefix_start, layout.block_left());
    assert!((second.prefix_start - first_text_x).abs() < 0.01);
}

#[test]
fn clicking_any_wrapped_list_line_indents_the_whole_item() {
    let source = "- one two three four five six seven eight nine ten
plain
";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build_with_font_wrap(
        source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(120.0),
    ));
    let list = &layout.row(0);
    assert!(list.line_count() > 1);
    let content_x = list.content_x;
    let line1_start = list.visual_line(1).start;
    let text_start = list
        .spans
        .iter()
        .find(|span| !span.marker)
        .expect("list text")
        .range
        .start;
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);

    // Start on the paragraph: both list lines are inactive and share the
    // rich indent.
    model.reset(layout.clone(), 0..0, (1, 0));
    assert_eq!(
        model.row_data(0).expect("first line").prefix_start,
        content_x
    );
    assert_eq!(
        model.row_data(1).expect("second line").prefix_start,
        content_x
    );

    // Clicking any continuation activates the same prefix layout as the
    // first line, so the item shifts as one block.
    model.update(0..0, (0, line1_start), &[]);
    let visible = wysiwyg::visible_markers_for_caret(list, line1_start);
    assert!(!visible.is_empty(), "continuation activates the prefix");
    let first_text_x = list.x_at_local_in_line_visible(text_start, 0, &visible);
    assert_eq!(
        model.row_data(0).expect("first line").prefix_start,
        layout.block_left()
    );
    assert!((model.row_data(1).expect("second line").prefix_start - first_text_x).abs() < 0.01);

    // Clicking the first line keeps the whole-item layout unchanged.
    model.update(0..0, (0, 0), &[]);
    assert_eq!(
        model.row_data(0).expect("first line").prefix_start,
        layout.block_left()
    );
    assert!((model.row_data(1).expect("second line").prefix_start - first_text_x).abs() < 0.01);

    // Leaving from a continuation must refresh every wrapped line so the
    // whole item reverts together instead of keeping a stale indent.
    let before = model.changed.get();
    model.update(0..0, (1, 0), &[]);
    assert!(
        model.changed.get() - before >= list.line_count(),
        "old active wrapped row must refresh all its visual lines: changed {} before {} lines {}",
        model.changed.get(),
        before,
        list.line_count()
    );
    assert_eq!(
        model.row_data(0).expect("first line").prefix_start,
        content_x
    );
    assert_eq!(
        model.row_data(1).expect("second line").prefix_start,
        content_x
    );
}

#[test]
fn selection_marker_wrap_change_notifies_multiple_rows_without_reset() {
    let source = "one [alpha](https://example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) tail\n\nplain\n\ntwo [beta](https://example.com/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb) tail\n";
    let doc = markdown::parse(source);
    let layout =
        WysiwygLayout::build_with_font_wrap(source, &doc, 1.0, FontMetrics::default(), Some(220.0));
    let alpha = source.find("alpha").unwrap();
    let beta_end = source.find("beta").unwrap() + "beta".len();
    let selection = alpha..beta_end;
    let old: Vec<(usize, usize)> = [0usize, 4usize]
        .into_iter()
        .map(|row| (row, layout.row(row).line_count()))
        .collect();
    assert!(
        old.iter().all(|&(_, lines)| lines == 1),
        "hidden link labels must fit on one line: {old:?}"
    );
    let layout = Rc::new(layout);
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    assert_eq!(model.resets.get(), 1);

    let mut next = layout;
    model.detach_layout();
    let affected = Rc::make_mut(&mut next).set_marker_focus(None, selection.clone());
    assert_eq!(
        affected.iter().map(|(row, _)| *row).collect::<Vec<_>>(),
        vec![0, 4],
        "both selected rows must rewrap: {affected:?}"
    );
    assert!(
        (0..3).any(|row| next.row(row).line_count() > 1),
        "revealed link sources must wrap"
    );
    let tail = TailPadding::default();
    model.notify_active_wrap_change(next.clone(), selection, (0, 0), &affected, tail);

    assert_eq!(
        model.resets.get(),
        1,
        "multi-row selection marker wraps must not reset the ListView model"
    );
    assert_eq!(model.row_count(), next.visual_line_count());
    for (source_row, first_visual) in [(0usize, 0usize), (4, next.row(4).visual_start())] {
        let visible: String = (0..next.row(source_row).line_count())
            .flat_map(|line| {
                model
                    .row_data(first_visual + line)
                    .expect("selected row")
                    .spans
                    .iter()
                    .map(|span| span.text.to_string())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(
            visible.contains("https://example.com/"),
            "source row {source_row} must expose its revealed link: {visible:?}"
        );
    }
}

#[test]
fn active_wrap_change_notifies_rows_without_resetting_the_model() {
    let source = "[alpha](https://example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa)\n[beta](https://example.com/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb)\n";
    let doc = markdown::parse(source);
    let mut layout =
        WysiwygLayout::build_with_font_wrap(source, &doc, 1.0, FontMetrics::default(), Some(120.0));
    let alpha = source.find("alpha").unwrap();
    let beta = source.find("beta").unwrap();
    assert!(layout.set_active_caret(0, alpha));
    let old: Vec<(usize, usize)> = (0..2)
        .map(|row| (row, layout.row(row).line_count()))
        .collect();
    assert!(
        old.iter().any(|&(_, lines)| lines > 1),
        "the active link must wrap to multiple visual lines"
    );
    let layout = Rc::new(layout);
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, alpha));
    assert_eq!(model.resets.get(), 1);

    let mut next = layout;
    model.detach_layout();
    assert!(Rc::make_mut(&mut next).set_active_caret(1, beta));
    let tail = TailPadding::default();
    model.notify_active_wrap_change(next.clone(), 0..0, (1, beta), &old, tail);

    assert_eq!(
        model.resets.get(),
        1,
        "an active-row wrap change must not reset the ListView model"
    );
    assert!(
        model.added.get() + model.removed.get() > 0,
        "changing the active link row count must notify structural rows"
    );
    assert_eq!(model.row_count(), next.visual_line_count());
    let active: String = model
        .row_data(next.row(1).visual_start())
        .expect("active link row")
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert!(
        active.contains("[beta]("),
        "the new active link row must expose its full source: {active:?}"
    );
    let inactive: String = model
        .row_data(0)
        .expect("inactive link row")
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert!(
        !inactive.contains("https://"),
        "the old active link row must collapse back to its visible label: {inactive:?}"
    );
}

#[test]
fn caret_row_inline_prefix_spans_follow_the_active_line() {
    let source = "# 标题

- 列表项
";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));

    // The active heading keeps its marker inline at the row's content_x.
    let heading = model.row_data(0).expect("heading row");
    assert_eq!(heading.indent, layout.row(0).content_x);
    assert_eq!(heading.prefix_start, layout.row(0).content_x);
    assert!(
        heading
            .spans
            .iter()
            .any(|span| span.marker && span.text.as_str() == "# "),
        "the active heading exposes its source prefix inline"
    );

    let list_index = 2;
    let list = &layout.row(list_index);

    // Any caret position on the list row reveals the literal prefix; the
    // bullet is hidden and the prefix is part of the inline span flow.
    for caret in [0, list.text.len()] {
        model.update(0..0, (list_index, caret), &[]);
        let item = model.row_data(list_index).expect("active list row");
        assert_eq!(item.indent, list.content_x);
        assert_eq!(item.prefix_start, layout.block_left());
        assert!(
            (item.bullet_offset - wysiwyg::LIST_INDENT * list.font_scale).abs() < 0.01,
            "bullet offset must scale with the editor font"
        );
        assert_eq!(item.bullet.as_str(), "");
        assert!(
            item.spans
                .iter()
                .any(|span| span.marker && span.text.as_str() == "- "),
            "the active list row keeps its real prefix inline at caret {caret}"
        );
    }

    // Moving the caret to another row restores the decorative bullet and
    // hides the marker again.
    model.update(0..0, (0, 0), &[]);
    let inactive = model.row_data(list_index).expect("inactive list row");
    assert_eq!(inactive.prefix_start, list.content_x);
    assert!(inactive.bullet.as_str() == "•");
    assert!(!inactive.spans.iter().any(|span| span.marker));
}

#[test]
fn active_link_row_reveals_the_whole_link_source_through_the_row_model() {
    for (source, needle) in [
        ("[**bold** text](https://example.com)\n", "bold"),
        ("[青子链接](./picture.jpg)\n", "青子"),
        ("[bad](javascript:alert(1))\n", "bad"),
    ] {
        let doc = markdown::parse(source);
        let layout = Rc::new(WysiwygLayout::build(source, &doc));
        let data = Rc::new(RefCell::new(RowModelData::default()));
        let model = WysiwygRowsModel::new(data);
        let caret = source.find(needle).unwrap();
        model.reset(layout, 0..0, (0, caret));
        let text: String = model
            .row_data(0)
            .expect("link row")
            .spans
            .iter()
            .map(|span| span.text.to_string())
            .collect();
        assert_eq!(text, source.trim_end(), "source row {source:?}");
    }
}

#[test]
fn active_list_prefix_does_not_reveal_an_adjacent_emphasis_marker() {
    let source = "- *foo* bar";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    let visible_text = |model: &WysiwygRowsModel| -> String {
        model
            .row_data(0)
            .expect("list row")
            .spans
            .iter()
            .map(|span| span.text.as_str().to_owned())
            .collect()
    };

    let plain = source.find("bar").unwrap();
    model.reset(layout.clone(), 0..0, (0, plain));
    assert_eq!(visible_text(&model), "- foo bar");

    let italic = source.find('f').unwrap();
    model.update(0..0, (0, italic), &[]);
    assert_eq!(visible_text(&model), "- *foo* bar");
}

#[test]
fn italic_runs_keep_their_font_style_active_and_inactive() {
    let source = "*foo* bar
";
    let doc = markdown::parse(source);
    let layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    let italic_text = |model: &WysiwygRowsModel| -> String {
        model
            .row_data(0)
            .expect("italic row")
            .spans
            .iter()
            .filter(|span| span.italic)
            .map(|span| span.text.to_string())
            .collect()
    };

    // Inactive row: markers are hidden, the run keeps `font-italic`.
    model.reset(layout.clone(), 0..0, (0, source.find('b').unwrap()));
    assert_eq!(italic_text(&model), "foo");

    // Active row near the left edge: markers are revealed, the styled run
    // itself must not lose italic.
    model.update(0..0, (0, source.find('f').unwrap()), &[]);
    assert_eq!(italic_text(&model), "foo");
    let visible: String = model
        .row_data(0)
        .expect("active row")
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "*foo* bar");
}

#[test]
fn local_edit_notifies_rows_without_resetting_the_model() {
    let source = "alpha\nbeta\n";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    assert_eq!(model.resets.get(), 1);

    model.detach_layout();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(2..2, "X")
        .expect("local insert");
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, 3..3, (0, 3));

    assert_eq!(model.resets.get(), 1, "local edit must not reset");
    assert_eq!(model.added.get(), 0);
    assert_eq!(model.removed.get(), 0);
    assert!(model.changed.get() > 0);
    assert!(model.row_data(0).expect("row").text.contains("alXpha"));

    let source = "one two three four five six seven eight nine ten\n";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build_with_font_wrap(
        source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(120.0),
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    assert_eq!(model.resets.get(), 1);
    let before = model.row_count();
    model.detach_layout();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(9..9, "more words here")
        .expect("wrapped local insert");
    assert!(edit.new_visual_count > edit.old_visual_count);
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, 9..9, (0, 9));
    assert_eq!(model.resets.get(), 1);
    assert!(model.added.get() > 0);
    assert_eq!(model.row_count(), before + model.added.get());
}

#[test]
fn block_reparse_edit_notifies_without_resetting_the_model() {
    let source = "alpha\n\nbeta\n";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    assert_eq!(model.resets.get(), 1);

    model.detach_layout();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(2..2, "*")
        .expect("block reparse edit");
    assert_eq!(
        (edit.old_visual_count, edit.new_visual_count),
        (1, 1),
        "a single-line marker insert keeps the row count"
    );
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, 3..3, (0, 3));
    assert_eq!(model.resets.get(), 1, "block reparse must not reset");
    assert_eq!(model.added.get(), 0);
    assert_eq!(model.removed.get(), 0);
    assert!(model.changed.get() > 0);
    assert_eq!(model.row_data(0).expect("row").text, "al*pha");

    // A multi-row replacement inside one paragraph changes the visual row
    // count and notifies the removed rows without resetting the model.
    let source = "alpha\nbeta\n\ntail\n";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    let before = model.row_count();
    model.detach_layout();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(2..9, "X")
        .expect("multi-row paragraph edit");
    assert!(edit.old_visual_count > edit.new_visual_count);
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, 3..3, (0, 3));
    assert_eq!(model.resets.get(), 1);
    assert!(model.removed.get() > 0);
    assert_eq!(model.row_count(), before - model.removed.get());
    assert_eq!(model.row_data(0).expect("row").text, "alXa");

    // Splitting one paragraph row inserts a visual row through the same
    // incremental notification path.
    let source = "alpha\n\nbeta\n";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    let before = model.row_count();
    model.detach_layout();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(2..2, "\n")
        .expect("paragraph row split");
    assert_eq!(
        (edit.old_visual_count, edit.new_visual_count),
        (1, 2),
        "the split paragraph publishes two rows"
    );
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, 3..3, (1, 0));
    assert_eq!(model.resets.get(), 1);
    assert_eq!(model.added.get(), 1);
    assert_eq!(model.row_count(), before + 1);
    assert_eq!(model.row_data(0).expect("row").text, "al");
    assert_eq!(model.row_data(1).expect("row").text, "pha");
}

#[test]
fn wrapped_enter_notifies_at_the_second_half_visual() {
    let source = "one two three four five six seven eight nine ten
";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build_with_font_wrap(
        source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(120.0),
    ));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    let before = model.row_count();

    model.detach_layout();
    let at = source.find("five").unwrap();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(
            at..at,
            "
",
        )
        .expect("wrapped Enter");
    let inserted = edit.inserted_visual.expect("inserted visual");
    let old_count = edit.old_visual_count;
    let new_count = edit.new_visual_count;
    assert_eq!(
        inserted.0,
        layout.row(1).visual_start(),
        "the second half starts after the first half's wrapped lines"
    );
    assert_eq!(inserted.1, layout.row(1).line_count());
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, at + 1..at + 1, (1, 0));

    assert_eq!(
        model.row_count(),
        before - old_count + new_count,
        "the split replaces the old visual range with both halves"
    );
    assert_eq!(model.resets.get(), 1);
}

#[test]
fn table_local_edit_notifies_every_physical_row() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
";
    let doc = markdown::parse(source);
    let mut layout = Rc::new(WysiwygLayout::build(source, &doc));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.reset(layout.clone(), 0..0, (0, 0));
    let before = model.changed.get();

    model.detach_layout();
    let at = source.find('a').unwrap();
    let edit = Rc::make_mut(&mut layout)
        .apply_local_edit(at..at, "X")
        .expect("table cell insert");
    assert_eq!(
        edit.table_rows,
        Some(0..4),
        "the blank line after the table also owns add-row geometry"
    );
    model.update_layout(layout.clone());
    model.notify_local_edit(edit, &[], None, at + 1..at + 1, (2, 0));

    assert!(
        model.changed.get() >= before + 4,
        "the table rows and the add-row line must be refreshed"
    );
    assert_eq!(model.resets.get(), 1, "table edit must not reset the model");
}

#[test]
fn viewport_top_splits_the_listview_scroll_position() {
    let average = 25.0;
    let (visual, within) = viewport_top_for(average * 40.0 + 3.0, average, None).expect("top");
    assert_eq!(visual, 40);
    assert!((within - 3.0).abs() < 0.01);

    // A viewport exactly on a row boundary has no within-row offset, and
    // the top of the model is a valid viewport position.
    assert_eq!(viewport_top_for(0.0, average, None), Some((0, 0.0)));
    assert_eq!(
        viewport_top_for(average * 2.0, average, None),
        Some((2, 0.0))
    );

    // Degenerate inputs never produce a row: a negative or non-finite
    // scroll position, a non-finite/zero average, or a negative report.
    assert!(viewport_top_for(-1.0, average, None).is_none());
    assert!(viewport_top_for(f32::NAN, average, None).is_none());
    assert!(viewport_top_for(10.0, 0.0, None).is_none());
    assert!(viewport_top_for(10.0, f32::NAN, None).is_none());
}

#[test]
fn stale_first_row_report_does_not_move_the_viewport_top() {
    // The state that used to jump: a 10 MB document scrolled to the end,
    // where `editor-first-row` still named the first section because the
    // rows created by the `ListView` random seek were already on screen
    // and emitted no change event.
    let average = 20.0;
    let scroll = average * 60.0 + 4.0;
    let (visual, within) = viewport_top_for(scroll, average, Some((0, 0.0))).expect("top");
    assert_eq!(visual, 60, "the scroll position names the painted row");
    assert!((within - 4.0).abs() < 0.01);

    let average_top = average * visual as f32 + within;
    assert!(
        (average_top - scroll).abs() < 0.01,
        "a stale report must not change the restored top: {average_top} vs {scroll}"
    );
}

#[test]
fn matching_first_row_report_refines_the_within_row_offset() {
    // The painted row carries the real within-row offset, which differs
    // from the average-space remainder when a tall row sits at the top.
    let average = 20.0;
    let (visual, within) =
        viewport_top_for(average * 60.0 + 3.0, average, Some((61, 18.0))).expect("top");
    assert_eq!(visual, 61);
    assert!((within - 18.0).abs() < 0.01);

    // Beyond the slack the report is stale again.
    let (visual, within) = viewport_top_for(average * 60.0, average, Some((0, 0.0))).expect("top");
    assert_eq!(visual, 60);
    assert!((within - 0.0).abs() < 0.01);
}

#[test]
fn row_height_uses_the_count_the_listview_measured() {
    // 10 MB sample after a width rewrap: the model grew to 163_114 rows
    // while `content-height` still describes the 151_437 rows `ListView`
    // measured, so that count is the divisor that reproduces its cached
    // average.
    let content_height = 3_967_809.0;
    let rows_at_estimate = 151_437;
    let model_rows = 163_114;
    let layout_total = 3_700_000.0;
    let measured = average_row_height(
        content_height,
        rows_at_estimate,
        model_rows,
        layout_total,
        model_rows,
    );
    assert!((measured - 26.20).abs() < 0.01);

    // The `ListView` divides the same `content-height` by the same cached
    // count when it seeks, so its anchor target lands on the requested
    // row instead of thousands of rows earlier.
    let target = measured * 87_223.0;
    assert_eq!((target / measured).round() as usize, 87_223);
    let mixed = average_row_height(content_height, 0, model_rows, layout_total, model_rows);
    assert!((mixed - 24.33).abs() < 0.01);
    assert!(
        (target / mixed) as usize - 87_223 > 6_000,
        "dividing by the current model length lands ~6k rows early"
    );

    // Before the first estimate (or with no rows) nothing is divided by
    // zero, and an empty layout reports no average.
    let fallback = average_row_height(0.0, 0, 0, layout_total, model_rows);
    assert!((fallback - layout_total / model_rows as f32).abs() < 0.01);
    assert_eq!(
        average_row_height(content_height, 0, 0, layout_total, 0),
        0.0
    );
    // A missing (negative) report falls back to the current model length
    // instead of dividing by zero.
    let unset = average_row_height(content_height, -1, model_rows, layout_total, model_rows);
    assert!((unset - mixed).abs() < 0.01);
}

#[test]
fn scroll_anchor_keeps_the_reported_first_visual_row_and_offset() {
    let source = "intro\n\n![pic](pic.png)\n\nbravo\n\ncharlie\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let image = layout
        .rows
        .iter()
        .position(|row| row.kind == RowKind::Image)
        .expect("image row");
    let visual = layout.visual_for_row(image + 2);
    let within = 6.0;

    let anchor = scroll_anchor_for_visual(&layout, visual, within).expect("anchor");
    assert_eq!(anchor.source, layout.row(image + 2).source_start());
    assert!((anchor.within - within).abs() < 0.01);

    // The reported row wins over the real cumulative top, which is much
    // lower because of the fixed-height image row above it.
    assert!(layout.visual_top(image + 2, 0) > 100.0);
}

#[test]
fn reported_first_row_anchor_round_trips_in_listview_average_space() {
    let source = "intro\n\n![pic](pic.png)\n\nbravo\n\ncharlie\n\ndelta\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let target = layout.rows.len() - 1;
    let visual = layout.visual_for_row(target);
    let within = 4.0;
    let average = 20.0;
    let top = average * visual as f32 + within;

    let anchor = scroll_anchor_for_visual(&layout, visual, within).expect("anchor");
    let restored = scroll_target_for_anchor(&layout, anchor, average).expect("target");
    assert!(
        (restored - top).abs() < 0.01,
        "the reported row must round-trip through the ListView average space"
    );

    // Interpreting the same average-space top as a real-layout offset
    // resolves a different visual line, which is the scroll jump a rebuild
    // would show if the anchor mixed the two spaces (task toggles).
    let (row, line) = layout.visual_at_content_y(top).expect("real line");
    let real_visual = layout.row(row).visual_start() + line;
    assert_ne!(
        real_visual, visual,
        "content-y must not be mapped through the real row tops"
    );
}

#[test]
fn source_anchor_maps_across_source_and_wysiwyg_layouts() {
    let source = "# Heading\n\nfirst body line\n\nsecond body line\n";
    let doc = markdown::parse(source);
    let rich = WysiwygLayout::build(source, &doc);
    let plain = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
    let row = 4;
    let within = 2.5;
    let visual = rich.visual_for_row(row);
    let anchor = scroll_anchor_for_visual(&rich, visual, within).expect("anchor");
    let rich_height = rich.total_height / rich.visual_line_count() as f32;
    let plain_height = plain.total_height / plain.visual_line_count() as f32;
    let top = rich_height * visual as f32 + within;

    assert_eq!(anchor.source, rich.row(row).source_start());
    let restored = scroll_target_for_anchor(&plain, anchor, plain_height).expect("target");
    assert!((restored - (plain_height * plain.visual_for_row(row) as f32 + within)).abs() < 0.01);
    assert!(
        (restored - top).abs() > 1.0,
        "the rich heading row makes the same source line start at a different pixel"
    );
}

#[test]
fn deleting_a_tall_image_line_keeps_the_top_source_line() {
    let source = "alpha\n\n![pic](pic.png)\n\nbravo\n\ncharlie\n";
    let old = WysiwygLayout::build(source, &markdown::parse(source));
    let image = old
        .rows
        .iter()
        .position(|row| row.kind == RowKind::Image)
        .expect("image row");
    let target_row = image + 2;
    let within = 5.0;
    let visual = old.visual_for_row(target_row);
    let anchor = scroll_anchor_for_visual(&old, visual, within).expect("anchor");
    assert_eq!(anchor.source, old.row(target_row).source_start());

    let edit = old.row(image).source_start()..old.row(image).source_end() + 1;
    let shifted = map_anchor_through_edit(anchor, &edit, 0);
    let new_source = source.replacen(&source[edit.clone()], "", 1);
    let new_layout = WysiwygLayout::build(&new_source, &markdown::parse(&new_source));
    let row_height = 20.0;

    // The source line at the new viewport top is still `bravo`, not the
    // later line a stale pixel offset would resolve to.
    assert!(new_source[shifted.source..].starts_with("bravo"));
    let target = scroll_target_for_anchor(&new_layout, shifted, row_height).expect("target");
    assert!(
        (target - (row_height * new_layout.visual_for_offset(shifted.source) as f32 + within))
            .abs()
            < 0.01
    );

    let (row, line) = new_layout
        .visual_at_content_y(old.visual_top(target_row, 0))
        .expect("stale pixel");
    assert_ne!(
        new_layout.row(row).source_start() + new_layout.row(row).visual_line(line).start,
        shifted.source,
        "keeping the old pixel would land on a later source line"
    );
}

#[test]
fn anchor_edit_mapping_handles_insertions_and_containing_deletes() {
    let anchor = |source| ScrollAnchor {
        source,
        within: 7.0,
    };

    // Bytes inserted before the anchor move it by the inserted length.
    let mapped = map_anchor_through_edit(anchor(10), &(2..2), 3);
    assert_eq!((mapped.source, mapped.within), (13, 7.0));

    // Deleted bytes before the anchor pull it back.
    let mapped = map_anchor_through_edit(anchor(20), &(5..12), 1);
    assert_eq!((mapped.source, mapped.within), (14, 7.0));

    // An edit that covers the anchor line returns to the line's top so a
    // pixel offset into the deleted image row does not skip the next line.
    let mapped = map_anchor_through_edit(anchor(20), &(15..30), 0);
    assert_eq!((mapped.source, mapped.within), (15, 0.0));

    // The south edge of a deletion stays after the edit start.
    let mapped = map_anchor_through_edit(anchor(30), &(15..30), 0);
    assert_eq!((mapped.source, mapped.within), (15, 7.0));

    // An insertion exactly at the viewport top keeps showing the inserted
    // content instead of pushing the viewport past it.
    let mapped = map_anchor_through_edit(anchor(10), &(10..10), 3);
    assert_eq!((mapped.source, mapped.within), (10, 7.0));
}

// Minimal valid PNG fixtures. 1×1 and 4×2 differ in size; 4×2 and 7×3
// have the same encoded length so the force path can be separated from a
// metadata change.
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];
const PNG_4X2: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x7f, 0xa8, 0x7d,
    0x63, 0x00, 0x00, 0x00, 0x12, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x19, 0x33, 0xa0, 0x0b, 0x00, 0x00, 0x0f, 0x21, 0x0f, 0xf1, 0x04, 0x37, 0xc6, 0x9f, 0x00,
    0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];
const PNG_7X3: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x03, 0x08, 0x06, 0x00, 0x00, 0x00, 0x5f, 0xc3, 0x15,
    0xc5, 0x00, 0x00, 0x00, 0x12, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x17, 0x66, 0x20, 0x5b, 0x12, 0x00, 0x1c, 0x9d, 0x29, 0xd7, 0x83, 0xf0, 0xc4, 0x34, 0x00,
    0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn write_png(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create image directory");
    }
    std::fs::write(path, bytes).expect("write png fixture");
}

#[test]
fn context_target_marks_standalone_image_rows() {
    let source = "text\n\n![diagram](missing.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let image_offset = source.find("![diagram]").unwrap();
    let target = context_target_for_layout(
        &layout,
        image_offset,
        layout.visual_for_offset(image_offset),
    )
    .expect("image context target");
    assert_eq!(
        target
            .image
            .as_ref()
            .map(|image| image.destination.as_str()),
        Some("missing.png")
    );
    let text_offset = source.find("text").unwrap();
    let text_target =
        context_target_for_layout(&layout, text_offset, layout.visual_for_offset(text_offset))
            .expect("text context target");
    assert!(text_target.image.is_none());
}

#[test]
fn inline_images_render_in_the_text_flow_and_reveal_source_at_the_caret() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    write_png(&directory.path().join("tiny.png"), PNG_1X1);
    let source = "before ![alt](tiny.png) after\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(0);
    let image_span = row
        .spans
        .iter()
        .find(|span| span.image.is_some())
        .expect("inline image span");
    let image_range = image_span.range.clone();
    assert_eq!(&row.text[image_range.clone()], "![alt](tiny.png)");
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));

    let inactive = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
    let inlines: Vec<_> = inactive.inline_images.iter().collect();
    assert_eq!(inlines.len(), 1);
    let inline = &inlines[0];
    assert!(inline.show_image);
    assert!(inline.error.is_empty());
    assert_eq!(inline.alt.as_str(), "alt");
    assert!(inline.width > 0.0 && inline.height > 0.0);
    assert_eq!(inline.width, row.inline_image_width());
    assert_eq!(inline.height, row.inline_image_height());
    assert!(inline.x >= row.content_x);
    let slots: Vec<_> = inactive
        .spans
        .iter()
        .filter(|span| span.inline_image)
        .collect();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].text.as_str(), "");
    assert_eq!(slots[0].slot_width, inline.width);
    let painted: String = inactive
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(painted, "before  after");

    let active = build_row(
        &layout,
        0,
        0,
        &(0..0),
        0,
        image_range.start,
        None,
        &mut cache,
    );
    assert!(active.inline_images.iter().next().is_none());
    let active_text: String = active
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert!(active_text.contains("![alt](tiny.png)"));
}

#[test]
fn inline_images_degrade_to_placeholders_for_missing_and_remote_targets() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    for destination in ["missing.png", "https://example.com/a.png"] {
        let source = format!("see ![alt]({destination}) here\n");
        let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));
        let row = build_row(&layout, 0, 0, &(0..0), 0, 0, None, &mut cache);
        let inlines: Vec<_> = row.inline_images.iter().collect();
        assert_eq!(inlines.len(), 1, "{destination}");
        let inline = &inlines[0];
        assert!(!inline.show_image, "{destination}");
        assert!(!inline.error.is_empty(), "{destination}");
        assert_eq!(inline.alt.as_str(), "alt");
    }
}

#[test]
fn context_target_marks_inline_image_spans() {
    let source = "text ![diagram](missing.png) tail\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let image_offset = source.find("![diagram]").unwrap() + 2;
    let target = context_target_for_layout(
        &layout,
        image_offset,
        layout.visual_for_offset(image_offset),
    )
    .expect("inline image context target");
    assert_eq!(
        target
            .image
            .as_ref()
            .map(|image| image.destination.as_str()),
        Some("missing.png")
    );
    let text_offset = source.find("text").unwrap();
    let text_target =
        context_target_for_layout(&layout, text_offset, layout.visual_for_offset(text_offset))
            .expect("text context target");
    assert!(text_target.image.is_none());
}

#[test]
fn inline_image_refresh_notifies_and_reloads_the_affected_row() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    write_png(&directory.path().join("pic.png"), PNG_1X1);
    let source = "before ![pic](pic.png) after\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let info = layout
        .row(0)
        .spans
        .iter()
        .find_map(|span| span.image.as_ref().cloned())
        .expect("inline image info");
    let model = WysiwygRowsModel::new(Rc::new(RefCell::new(RowModelData::default())));
    model.set_document_path(Some(&document));
    model.reset(Rc::new(layout), 0..0, (0, 0));
    let first = model.row_data(0).expect("inline row");
    let first_inline: Vec<_> = first.inline_images.iter().collect();
    assert_eq!(first_inline.len(), 1);
    assert_eq!(first_inline[0].image.size().width, 1);

    write_png(&directory.path().join("pic.png"), PNG_4X2);
    let error = model.refresh_image(&info);
    assert!(error.is_none());
    assert!(model.changed.get() >= 1);
    let after = model.row_data(0).expect("refreshed inline row");
    let after_inline: Vec<_> = after.inline_images.iter().collect();
    assert_eq!(after_inline.len(), 1);
    assert_eq!(after_inline[0].image.size().width, 4);
    assert_eq!(after_inline[0].image.size().height, 2);
}

#[test]
fn image_cache_revalidation_reloads_changed_images_and_keeps_unchanged_entries() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    write_png(&directory.path().join("pic.png"), PNG_1X1);
    let source = "# title\n\n![pic](pic.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));

    let first = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(first.show_image);
    assert_eq!(first.image.size().width, 1);
    assert_eq!(cache.revalidate(), Vec::<String>::new());
    assert!(cache.entries.contains_key("pic.png"));

    write_png(&directory.path().join("pic.png"), PNG_4X2);
    assert_eq!(cache.revalidate(), vec!["pic.png".to_owned()]);
    assert!(!cache.entries.contains_key("pic.png"));
    assert_eq!(cache.decoded_bytes, 0);

    let second = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(second.show_image);
    assert_eq!(second.image.size().width, 4);
    assert_eq!(second.image.size().height, 2);
}

#[test]
fn image_cache_revalidation_recovers_missing_and_marks_deleted_images() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("assets/a.png");
    let source = "# title\n\n![photo](assets/a.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));

    let missing = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(missing.show_image_placeholder);
    assert_eq!(cache.revalidate(), Vec::<String>::new());

    write_png(&image, PNG_4X2);
    assert_eq!(cache.revalidate(), vec!["assets/a.png".to_owned()]);
    let loaded = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(loaded.show_image);
    assert_eq!(loaded.image.size().width, 4);

    std::fs::remove_file(&image).expect("remove image");
    assert_eq!(cache.revalidate(), vec!["assets/a.png".to_owned()]);
    let deleted = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(deleted.show_image_placeholder);
    assert!(!deleted.image_error.is_empty());
}

#[test]
fn forced_image_refresh_reloads_without_a_metadata_change() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("a.png");
    write_png(&image, PNG_4X2);
    let source = "# title\n\n![alt](a.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let info = layout.row(2).image.as_ref().expect("image info").clone();
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));
    let first = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert_eq!(first.image.size().width, 4);

    // Same encoded length keeps the size stamp equal. Align the cached
    // stamp with the new metadata so automatic revalidation would keep the
    // old pixels; only the forced path reloads them.
    write_png(&image, PNG_7X3);
    let current =
        image_service::probe_local_image_with_raw(Some(document.as_path()), "a.png", None).disk;
    cache.entries.get_mut("a.png").expect("entry").disk = current;
    assert_eq!(cache.revalidate(), Vec::<String>::new());
    let (destinations, error) = cache.force_reload(&info);
    assert_eq!(destinations, vec!["a.png".to_owned()]);
    assert!(error.is_none());
    let fresh = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert_eq!(fresh.image.size().width, 7);
}

#[test]
fn forced_image_refresh_invalidates_aliases_to_the_same_local_file() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("a.png");
    write_png(&image, PNG_1X1);
    let source = "![one](a.png)\n\n![two](./a.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let info = layout.row(0).image.as_ref().expect("image info").clone();
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));
    let first = build_row(&layout, 0, 0, &(0..0), 1, 0, None, &mut cache);
    let second = build_row(&layout, 2, 0, &(0..0), 1, 0, None, &mut cache);
    assert!(first.show_image && second.show_image);
    assert_eq!(cache.entries.len(), 2);

    write_png(&image, PNG_4X2);
    let (mut destinations, error) = cache.force_reload(&info);
    destinations.sort();
    assert_eq!(destinations, vec!["./a.png".to_owned(), "a.png".to_owned()]);
    assert!(error.is_none());
    assert!(cache.entries.contains_key("a.png"));
    assert!(!cache.entries.contains_key("./a.png"));

    let reloaded = build_row(&layout, 2, 0, &(0..0), 1, 0, None, &mut cache);
    assert_eq!(reloaded.image.size().width, 4);
}

#[test]
fn model_revalidation_drops_changed_images_lazily_and_refresh_notifies_rows() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("a.png");
    write_png(&image, PNG_1X1);
    let source = "# title\n\n![pic](a.png)\n\nplain\n";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let info = layout.row(2).image.as_ref().expect("image info").clone();
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_document_path(Some(&document));
    model.reset(layout.clone(), 0..0, (0, 0));
    let first = model.row_data(2).expect("image row");
    assert!(first.show_image);
    assert_eq!(first.image.size().width, 1);

    write_png(&image, PNG_4X2);
    let removed = model.revalidate_images_for_document(Some(&document));
    assert_eq!(removed, vec!["a.png".to_owned()]);
    assert!(
        model.data.borrow().images.entries.is_empty(),
        "activation revalidation must not decode offscreen or stale rows"
    );
    let updated = model.row_data(2).expect("updated image row");
    assert_eq!(updated.image.size().width, 4);

    let before_changed = model.changed.get();
    write_png(&image, PNG_7X3);
    let error = model.refresh_image(&info);
    assert!(error.is_none());
    assert!(
        model.changed.get() > before_changed,
        "manual refresh must notify the affected image row"
    );
    {
        let data = model.data.borrow();
        assert_eq!(data.selection, 0..0);
        assert_eq!(data.caret, (0, 0));
    }
    let refreshed = model.row_data(2).expect("refreshed image row");
    assert_eq!(refreshed.image.size().width, 7);
}

#[test]
fn image_cache_revalidation_retries_unknown_metadata_failures() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("assets/a.png");
    std::fs::create_dir_all(&image).expect("directory in place of image");
    let source = "# title\n\n![photo](assets/a.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));

    let failed = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(failed.show_image_placeholder);
    assert_eq!(
        cache.revalidate(),
        vec!["assets/a.png".to_owned()],
        "unknown metadata is dropped so the next activation retries it"
    );
    let retried = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(retried.show_image_placeholder);

    std::fs::remove_dir(&image).expect("remove placeholder directory");
    write_png(&image, PNG_4X2);
    assert_eq!(cache.revalidate(), vec!["assets/a.png".to_owned()]);
    let loaded = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(loaded.show_image);
    assert_eq!(loaded.image.size().width, 4);
}

#[test]
fn read_only_preview_refreshes_image_rows() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("a.png");
    write_png(&image, PNG_1X1);
    let source = "# title\n\n![pic](a.png)\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    layout.set_read_only(true);
    let info = layout.row(2).image.as_ref().expect("image info").clone();
    let layout = Rc::new(layout);
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_document_path(Some(&document));
    model.reset(layout, 0..0, (2, 0));
    let before = model.row_data(2).expect("read-only image row");
    assert!(before.show_image);
    assert_eq!(before.image.size().width, 1);

    write_png(&image, PNG_4X2);
    assert!(model.refresh_image(&info).is_none());
    let after = model.row_data(2).expect("refreshed read-only image row");
    assert!(after.show_image);
    assert_eq!(after.image.size().width, 4);
    assert!(
        model
            .data
            .borrow()
            .layout
            .as_ref()
            .expect("layout")
            .is_read_only()
    );
}

#[test]
fn image_refresh_leaves_document_state_and_history_unchanged() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let image = directory.path().join("a.png");
    write_png(&image, PNG_1X1);
    let source = "# title\n\n![pic](a.png)\n";
    let mut tabs = chainnote::app::tab_manager::TabManager::new();
    assert!(tabs.active_mut().replace_source_range(0..0, source, 0, 0));
    let shared = crate::ui_bridge::Shared::new(
        tabs,
        app_settings::Settings::default(),
        chainnote::app::folder_tree::FolderTree::default(),
        None,
    );
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let info = layout.row(2).image.as_ref().expect("image info").clone();
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .set_document_path(Some(&document));
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .reset(layout, 0..0, (0, 0));
    let first = shared
        .wysiwyg
        .borrow()
        .rows_model
        .row_data(2)
        .expect("image row");
    assert_eq!(first.image.size().width, 1);

    let before = {
        let tabs = shared.tabs.borrow();
        let controller = tabs.active();
        (
            controller.document().text().to_owned(),
            controller.document().revision(),
            controller.is_dirty(),
            controller.can_undo(),
            controller.can_redo(),
            controller.cursor(),
            controller.selection(),
        )
    };
    write_png(&image, PNG_4X2);
    let error = super::refresh_image_row(&shared, &info);
    assert!(error.is_none());
    let after = {
        let tabs = shared.tabs.borrow();
        let controller = tabs.active();
        (
            controller.document().text().to_owned(),
            controller.document().revision(),
            controller.is_dirty(),
            controller.can_undo(),
            controller.can_redo(),
            controller.cursor(),
            controller.selection(),
        )
    };
    assert_eq!(after, before);
    let refreshed = shared
        .wysiwyg
        .borrow()
        .rows_model
        .row_data(2)
        .expect("refreshed image row");
    assert_eq!(refreshed.image.size().width, 4);
}

#[test]
fn plain_pointer_click_keeps_the_viewport_while_a_drag_scrolls() {
    assert_eq!(
        CaretSyncMode::for_pointer_release(false),
        CaretSyncMode::PointerClick,
        "a plain click must not scroll the caret back into view"
    );
    assert_eq!(
        CaretSyncMode::for_pointer_release(true),
        CaretSyncMode::Full,
        "a released drag keeps the existing final caret reveal"
    );
}

#[test]
fn drag_movement_only_marks_the_selection_when_the_cursor_changes() {
    let mut tabs = chainnote::app::tab_manager::TabManager::new();
    assert!(
        tabs.active_mut()
            .replace_source_range(0..0, "**bold** text", 0, 0)
    );
    let shared = crate::ui_bridge::Shared::new(
        tabs,
        app_settings::Settings::default(),
        chainnote::app::folder_tree::FolderTree::default(),
        None,
    );
    update_drag_cursor(&shared, 0);
    assert!(!shared.wysiwyg.borrow().pointer_selection_moved);
    update_drag_cursor(&shared, 2);
    assert!(shared.wysiwyg.borrow().pointer_selection_moved);
    assert_eq!(shared.tabs.borrow().cursor(), 2);
}

#[test]
fn image_cache_loads_relative_png_and_clears_on_document_switch() {
    // 1x1 transparent PNG encoded as bytes so the test needs no image
    // decoder dependency beyond Slint's built-in PNG support.
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xb5,
        0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64,
        0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    std::fs::write(directory.path().join("tiny.png"), TINY_PNG).expect("write image");
    let source = "# 标题\n\n![架构图](tiny.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));
    let row = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(row.show_image);
    assert!(!row.show_image_placeholder);
    assert!(row.image_row);
    assert!(!row.readonly);
    assert!(!row.image_source);
    assert_eq!(row.image_alt.as_str(), "架构图");
    assert!(cache.entries.contains_key("tiny.png"));

    // Clicking the image row moves the caret there; the image is replaced
    // by its raw editable Markdown source, like other active Wysiwyg rows.
    let active = build_row(&layout, 2, 0, &(0..0), 2, 0, None, &mut cache);
    assert!(!active.show_image);
    assert!(!active.show_image_placeholder);
    assert!(active.image_row);
    assert!(!active.readonly);
    assert!(active.image_source);
    assert!(active.text.contains("![架构图](tiny.png)"));

    // A different document must not reuse the previous thumbnail.
    cache.set_document_path(Some(&directory.path().join("other.md")));
    assert!(cache.entries.is_empty());
    assert_eq!(cache.decoded_bytes, 0);
}

#[test]
fn clearing_the_image_cache_reloads_a_previously_missing_destination() {
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xb5,
        0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64,
        0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    let source = "# title\n\n![photo](assets/photo.png)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    cache.set_document_path(Some(&document));

    let missing = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(missing.show_image_placeholder);

    let assets = directory.path().join("assets");
    std::fs::create_dir_all(&assets).expect("assets");
    std::fs::write(assets.join("photo.png"), TINY_PNG).expect("write image");
    cache.clear();

    let loaded = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(loaded.show_image);
    assert!(!loaded.show_image_placeholder);
}

#[test]
fn image_cache_loads_an_absolute_png_without_a_document_path() {
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xb5,
        0x1c, 0x0c, 0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64,
        0xf8, 0x0f, 0x00, 0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let directory = tempfile::tempdir().expect("tempdir");
    let image = directory.path().join("absolute image.png");
    std::fs::write(&image, TINY_PNG).expect("write image");
    // Angle brackets keep the destination together even with spaces. The
    // cache has no document path, so this also proves absolute paths do not
    // depend on a saved Markdown file.
    let source = format!("# 标题\n\n![absolute](<{}>)\n", image.display());
    let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
    let mut cache = ImageCache::default();
    let row = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
    assert!(row.show_image);
    assert!(!row.show_image_placeholder);
    assert!(row.image_row);
    assert_eq!(row.image_alt.as_str(), "absolute");
}

#[test]
fn missing_and_remote_images_degrade_to_placeholders() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("note.md");
    std::fs::write(&document, b"").expect("write document");
    for destination in ["missing.png", "https://example.com/a.png"] {
        let source = format!("# 标题\n\n![alt]({destination})\n");
        let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
        let mut cache = ImageCache::default();
        cache.set_document_path(Some(&document));
        let row = build_row(&layout, 2, 0, &(0..0), 0, 0, None, &mut cache);
        assert!(!row.show_image, "{destination}");
        assert!(row.show_image_placeholder, "{destination}");
        assert!(row.image_row, "{destination}");
        assert!(!row.image_error.is_empty(), "{destination}");
    }
}

#[test]
fn table_scroll_reveals_only_off_screen_carets() {
    // Fitting tables never pan.
    assert_eq!(table_scroll_after_caret(40.0, 300.0, 600.0, 500.0), 0.0);
    // A caret past the right edge pans just enough to keep the margin.
    let right = table_scroll_after_caret(0.0, 500.0, 300.0, 1000.0);
    assert!((right - 212.0).abs() < 0.01, "{right}");
    // A caret before the left edge pans back.
    let left = table_scroll_after_caret(600.0, 100.0, 300.0, 1000.0);
    assert!((left - 88.0).abs() < 0.01, "{left}");
    // A visible caret keeps the user's current scroll position.
    assert_eq!(table_scroll_after_caret(200.0, 300.0, 300.0, 1000.0), 200.0);
    // Stale offsets are clamped to the current scroll limit.
    let clamped = table_scroll_after_caret(900.0, 720.0, 300.0, 1000.0);
    assert!((clamped - 700.0).abs() < 0.01, "{clamped}");
}

#[test]
fn ime_composition_hides_the_text_it_replaces() {
    let source = "one\nsay hello world\n";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    let row_start = layout.row(1).source_start();
    let hello = source.find("hello").unwrap();
    // The composition collapses the caret to the selection start.
    model.reset(layout.clone(), 0..0, (1, hello - row_start));
    model.set_ime_selection(Some(hello..hello + "hello".len()));

    let row = model.row_data(1).expect("composing row");
    let prefix: String = row
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    let suffix: String = row
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(prefix, "say ");
    assert_eq!(suffix, " world");
    // The hidden text is not rendered anywhere: the preedit box replaces it.
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, "say  world");

    // Ending the composition restores the normal row spans.
    model.set_ime_selection(None);
    let row = model.row_data(1).expect("restored row");
    let suffix: String = row
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(suffix, "hello world");
}

#[test]
fn inline_preedit_marks_the_inserted_range_for_backgrounds() {
    let source = "hello world
";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    let text = "nihaozhongwen";
    layout
        .apply_local_edit(0..0, text)
        .expect("plain preedit insertion");
    assert_eq!(layout.row(0).text, format!("{text}hello world"));
    let mut cache = ImageCache::default();
    let row = build_row_with_preedit(
        &layout,
        0,
        0,
        &(0..0),
        0,
        text.len(),
        None,
        Some(&(0..text.len())),
        &mut cache,
    );
    assert!(row.preedit_visible);
    assert!(row.preedit_x2 > row.preedit_x1);
}

#[test]
fn preedit_reversal_restores_wrap_boundaries() {
    use crate::ui_bridge::wysiwyg::wysiwyg::{FontMetrics, WysiwygLayout};
    let source = include_str!("../../../fixtures/files/long-line.md");
    let doc = markdown::parse(source);
    let at = source.find('\n').unwrap();
    for width in [800.0, 900.0, 1000.0, 1100.0, 1200.0] {
        let mut layout = WysiwygLayout::build_with_font_wrap(
            source,
            &doc,
            16.0 / 14.0,
            FontMetrics::default(),
            Some(width),
        );
        layout.set_active_caret(0, at);
        let row = layout.row(0);
        let before: Vec<_> = (0..row.line_count())
            .map(|line| {
                let v = row.visual_line(line);
                (v.start, v.end)
            })
            .collect();
        layout
            .apply_local_edit(at..at, "nihaozhongwenshurufashurufahenchangdepinyin")
            .unwrap();
        layout
            .apply_local_edit(
                at..at + "nihaozhongwenshurufashurufahenchangdepinyin".len(),
                "",
            )
            .unwrap();
        let row = layout.row(0);
        let after: Vec<_> = (0..row.line_count())
            .map(|line| {
                let v = row.visual_line(line);
                (v.start, v.end)
            })
            .collect();
        assert_eq!(before, after, "width {width}");
    }
}

#[test]
fn preedit_diff_handles_append_delete_and_candidate_replacement() {
    assert_eq!(preedit_diff("nihao", "nihaozh"), (5, 0));
    assert_eq!(preedit_diff("nihaozh", "nihao"), (5, 0));
    assert_eq!(preedit_diff("nihao", "nishi"), (2, 0));
    assert_eq!(preedit_diff("abXcd", "abYcd"), (2, 2));
    assert_eq!(preedit_diff("中文", "中文字"), (6, 0));
    assert_eq!(preedit_diff("nihao", "你好"), (0, 0));
}

#[test]
fn inline_preedit_insertion_rewraps_and_reverses() {
    use crate::ui_bridge::wysiwyg::wysiwyg::FontMetrics;

    let source = "one two three four five six seven
next
";
    let doc = markdown::parse(source);
    let mut layout =
        WysiwygLayout::build_with_font_wrap(source, &doc, 1.0, FontMetrics::default(), Some(120.0));
    let original_lines = layout.visual_line_count();
    let original_height = layout.total_height;
    let at = 4;
    let text = "longpinyin";
    let edit = layout
        .apply_local_edit(at..at, text)
        .expect("preedit insertion");
    assert!(edit.new_visual_count > edit.old_visual_count);
    assert!(layout.row(0).text.starts_with("one longpinyin"));
    let reverse = layout
        .apply_local_edit(at..at + text.len(), "")
        .expect("preedit removal");
    assert_eq!(reverse.new_visual_count, edit.old_visual_count);
    assert_eq!(layout.visual_line_count(), original_lines);
    assert!((layout.total_height - original_height).abs() < 0.01);
    assert_eq!(layout.row(0).text, "one two three four five six seven");
}

#[test]
fn selection_preedit_replaces_and_restores_the_document_layout() {
    let source = "say hello world\nnext\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    let hello = source.find("hello").unwrap();
    let selection = hello..hello + "hello".len();
    assert!(layout.supports_preview_replacement(&selection));

    let preedit = "nihao";
    layout
        .apply_local_edit(selection.clone(), preedit)
        .expect("selection preview replacement");
    assert_eq!(layout.row(0).text, "say nihao world");
    assert_eq!(
        layout.row(1).source_start(),
        source.find("next").unwrap() - "hello".len() + preedit.len()
    );

    layout
        .apply_local_edit(hello..hello + preedit.len(), "hello")
        .expect("selection preview reversal");
    assert_eq!(layout.row(0).text, "say hello world");
    assert_eq!(layout.row(1).source_start(), source.find("next").unwrap());
}

#[test]
fn reset_clears_a_pending_ime_replacement() {
    let source = "say hello world\n";
    let layout = Rc::new(WysiwygLayout::build(source, &markdown::parse(source)));
    let data = Rc::new(RefCell::new(RowModelData::default()));
    let model = WysiwygRowsModel::new(data);
    model.set_ime_selection(Some(4..9));
    model.reset(layout.clone(), 0..0, (0, 4));
    let row = model.row_data(0).expect("row");
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, "say hello world");
}

#[test]
fn ime_composition_hides_the_selected_cell_text() {
    let source = "| a | b |\n| - | - |\n| say hello world | x |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row_start = layout.row(2).source_start();
    let hello = source.find("hello").unwrap();
    let rich = build_row(
        &layout,
        2,
        0,
        &(0..0),
        2,
        hello - row_start,
        Some(&(hello..hello + "hello".len())),
        &mut ImageCache::default(),
    );
    let cells: Vec<_> = rich.table_cells.iter().collect();
    let prefix: String = cells[0]
        .prefix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    let suffix: String = cells[0]
        .suffix_spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert!(!prefix.contains("hello"), "{prefix:?}");
    assert!(!suffix.contains("hello"), "{suffix:?}");
    assert!(suffix.contains("world"), "{suffix:?}");
}

#[test]
fn ime_commit_keeps_characters_shared_with_the_selection() {
    // The restored-selection path: committing over `间` must insert all of
    // `时间`, not only the `时` a minimal diff reports.
    assert_eq!(
        ime_selection_replacement("间", "时间", 0, &(0..3)).as_deref(),
        Some("时间")
    );
    assert_eq!(
        ime_selection_replacement("时间", "时时间", 0, &(3..6)).as_deref(),
        Some("时间")
    );
    // Document offsets are converted to line-local offsets first.
    assert_eq!(
        ime_selection_replacement("say 间 world", "say 时间 world", 100, &(104..107)).as_deref(),
        Some("时间")
    );
}

#[test]
fn ime_commit_handles_the_collapsed_pending_composition() {
    // The platform commits before the empty-preedit update, so the native
    // input inserted at the collapsed caret and still has the old selected
    // text after the commit.
    assert_eq!(
        ime_selection_replacement("ab间cd", "ab时间间cd", 0, &(2..2)).as_deref(),
        Some("时间")
    );
    assert_eq!(
        ime_selection_replacement("间", "时间间", 0, &(0..0)).as_deref(),
        Some("时间")
    );
    // A selection preview also collapses the hidden caret. The committed
    // bytes stay in front of the original selected text, including when
    // the commit is shorter than the selection.
    assert_eq!(
        ime_commit_text("say hello world", "say nihaohello world", 4, 4).as_deref(),
        Some("nihao")
    );
    assert_eq!(
        ime_commit_text("say hello world", "say hehello world", 4, 4).as_deref(),
        Some("he")
    );
    // A cross-line selection reaching this line from the left starts at
    // its first byte.
    assert_eq!(
        ime_selection_replacement("inner", "新ner", 0, &(0..2)).as_deref(),
        Some("新")
    );
}

#[test]
fn ime_commit_rejects_text_that_dropped_the_line_context() {
    // The fallback diff path takes over when the hidden text no longer
    // starts/ends with the line around the selection.
    assert_eq!(ime_selection_replacement("abc", "abd", 0, &(1..2)), None);
    assert_eq!(ime_selection_replacement("abc", "xabc", 0, &(1..2)), None);
}

#[test]
fn inactive_empty_heading_renders_its_marker() {
    let source = "#\n\nbody\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    let row = build_row(&layout, 0, 0, &(0..0), 2, 0, None, &mut cache);
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(visible, "#", "an empty heading must not paint a blank row");
}

#[test]
fn inactive_heading_hides_its_marker_after_text_is_added() {
    let source = "# 标题\n\nbody\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let mut cache = ImageCache::default();
    let row = build_row(&layout, 0, 0, &(0..0), 2, 0, None, &mut cache);
    let visible: String = row.spans.iter().map(|span| span.text.to_string()).collect();
    assert_eq!(
        visible, "标题",
        "once the heading has content its marker must hide again"
    );
}

#[test]
fn read_only_rows_hide_active_markers_and_keep_media_rendered() {
    let source = "# 标题 **粗体**\n\n![x](missing.png)\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    let heading = source.find('标').unwrap();
    layout.set_active_caret(0, heading);
    let mut cache = ImageCache::default();
    let active = build_row(&layout, 0, 0, &(0..0), 0, heading, None, &mut cache);
    assert!(
        active.spans.iter().any(|span| span.marker),
        "the editable active row reveals its Markdown markers"
    );

    layout.set_read_only(true);
    let preview = build_row(&layout, 0, 0, &(0..0), 0, heading, None, &mut cache);
    assert!(
        preview.spans.iter().all(|span| !span.marker),
        "read-only rows never reveal marker spans"
    );
    let visible: String = preview
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(visible, "标题 粗体");

    // Clicking the image row keeps the rendered placeholder instead of
    // switching the row back to its raw Markdown source.
    let image = build_row(&layout, 2, 0, &(0..0), 2, 0, None, &mut cache);
    assert!(image.image_row);
    assert!(!image.image_source);
    assert!(image.show_image_placeholder);
}

#[test]
fn read_only_table_cells_render_inline_styles_without_raw_markers() {
    let source = "| **a** | b |\n| - | - |\n| 1 | 2 |\n";
    let mut layout = WysiwygLayout::build(source, &markdown::parse(source));
    layout.set_active_caret(0, 3);
    layout.set_read_only(true);
    let row = build_row(
        &layout,
        0,
        0,
        &(0..0),
        0,
        3,
        None,
        &mut ImageCache::default(),
    );
    assert!(row.table);
    for cell in row.table_cells.iter() {
        assert!(!cell.active);
        assert!(
            cell.spans.iter().all(|span| !span.marker),
            "read-only table cells must not paint source markers"
        );
    }
    let first_cell = row.table_cells.row_data(0).expect("first cell");
    let first: String = first_cell
        .spans
        .iter()
        .map(|span| span.text.to_string())
        .collect();
    assert_eq!(first, "a");
    assert!(first_cell.spans.iter().any(|span| span.bold));
}

#[test]
fn caret_and_text_top_follow_the_measured_font_box() {
    // Cascadia/Maple-like defaults keep the historical 1.2 em caret; the
    // Source text top moves from 0 to the 0.025 em centering offset so it
    // shares the caret's top edge.
    let source = "text";
    let plain = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
    let row = &plain.row(0);
    let caret = caret_height_for_row(row);
    assert!((caret - row.font_size * 1.2).abs() < 1e-4);
    assert!(caret < row.line_height);
    assert!((text_top_for_row(row) * 2.0 + caret - row.line_height).abs() < 1e-4);

    let rich = WysiwygLayout::build(source, &markdown::parse(source));
    let rich_row = &rich.row(0);
    let rich_caret = caret_height_for_row(rich_row);
    assert!((rich_caret - rich_row.font_size * 1.2).abs() < 1e-4);
    assert!((text_top_for_row(rich_row) * 2.0 + rich_caret - rich_row.line_height).abs() < 1e-4);

    // A Noto-Sans-CJK-like face (ascent 1.16, descent 0.288) grows the
    // caret to the real 1.448 em box and keeps the text top on the caret
    // top, in both modes.
    let metrics = FontMetrics {
        ascent: 1.16,
        descent: 0.288,
        ..FontMetrics::default()
    };
    let tall_source = WysiwygLayout::build_source(source, 1.0, metrics, None);
    let tall_row = &tall_source.row(0);
    let tall_caret = caret_height_for_row(tall_row);
    assert!((tall_caret - tall_row.font_size * 1.448).abs() < 1e-4);
    assert!((tall_row.line_height - tall_caret).abs() < 1e-4);
    assert!(text_top_for_row(tall_row).abs() < 1e-4);

    let tall_rich = WysiwygLayout::build_with_font(source, &markdown::parse(source), 1.0, metrics);
    let tall_rich_row = &tall_rich.row(0);
    let tall_rich_caret = caret_height_for_row(tall_rich_row);
    assert!((tall_rich_caret - tall_rich_row.font_size * 1.448).abs() < 1e-4);
    assert!(tall_rich_caret < tall_rich_row.line_height);
    assert!(
        (text_top_for_row(tall_rich_row) * 2.0 + tall_rich_caret - tall_rich_row.line_height).abs()
            < 1e-4
    );
    assert!(text_top_for_row(tall_rich_row) > 0.0);
}

#[test]
fn indent_guides_mark_leading_spaces_and_whitespace_only_lines() {
    // Four spaces on a paragraph continuation line stay visible ordinary
    // text; after a blank line four spaces would be an indented code block.
    let source = "one\n    text\n\n    \n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let paragraph = layout
        .rows
        .iter()
        .find(|row| row.text == "    text")
        .expect("indented paragraph continuation row");
    assert_eq!(paragraph.kind, RowKind::Paragraph);
    let guides = indent_guides_for_row(&paragraph, paragraph.content_x, 4, &[]);
    assert_eq!(guides.len(), 1);
    assert!(
        (guides[0] - (paragraph.content_x + 4.0 * paragraph.char_width())).abs() < 0.01,
        "four spaces produce one guide at the text edge: {guides:?}"
    );
    let two_space_guides = indent_guides_for_row(&paragraph, paragraph.content_x, 2, &[]);
    assert_eq!(two_space_guides.len(), 2);
    assert!(
        (two_space_guides[1] - (paragraph.content_x + 4.0 * paragraph.char_width())).abs() < 0.01
    );

    let blank = layout
        .rows
        .iter()
        .find(|row| row.text == "    ")
        .expect("whitespace-only blank row");
    assert_eq!(blank.kind, RowKind::Blank);
    let blank_guides = indent_guides_for_row(&blank, blank.content_x, 4, &[]);
    assert_eq!(blank_guides.len(), 1);
    assert!(
        (blank_guides[0] - (blank.content_x + 4.0 * blank.char_width())).abs() < 0.01,
        "Tab spaces on an empty line still show an indent guide"
    );
}

#[test]
fn indent_guides_skip_hidden_list_continuation_prefix() {
    let source = "- 123\n    ABC\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout.row(1);
    assert_eq!(row.kind, RowKind::Paragraph);
    // Inactive rows hide the full four-space continuation indent so the
    // text aligns with the list item; no hidden space produces a guide.
    let four_space = indent_guides_for_row(&row, row.content_x, 4, &[]);
    assert!(
        four_space.is_empty(),
        "hidden continuation indent must not add a guide: {four_space:?}"
    );
    let two_space = indent_guides_for_row(&row, row.content_x, 2, &[]);
    assert!(
        two_space.is_empty(),
        "hidden continuation indent must not add a guide: {two_space:?}"
    );

    // The caret anywhere on the row reveals the continuation indent, so
    // its four visible spaces produce one guide at the text edge.
    let visible = wysiwyg::visible_markers_for_caret(&row, row.text.len());
    assert!(
        visible.iter().any(|range| range == &(0..4)),
        "caret row reveals the continuation indent: {visible:?}"
    );
    let active = indent_guides_for_row(&row, row.content_x, 4, &visible);
    assert_eq!(active.len(), 1);
    assert!(
        (active[0] - (row.content_x + 4.0 * row.char_width())).abs() < 0.01,
        "active row guide follows the revealed indent: {active:?}"
    );
}
