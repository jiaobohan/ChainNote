//! M7 navigation, formatting and writing-statistics tests.
//!
//! These are headless controller/core tests.

use std::fs;

use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::core::analysis::{active_outline_index, analyze_source, count_words};
use chainnote::core::markdown;
use chainnote::core::wysiwyg::{BlockStyle, InlineStyle, RowKind, WysiwygLayout};

fn controller_with(text: &str) -> EditorController {
    let mut controller = EditorController::new();
    let end = text.len();
    assert!(controller.on_full_text_edited_with_cursor(text.to_owned(), end, end));
    controller.update_cursor(end, end);
    controller
}

#[test]
fn outline_extracts_headings_and_jumps_without_history_or_dirty_change() {
    let source = "# 一级\n正文\n\n## 二级 **粗体**\nSetext\n======\n";
    let mut controller = controller_with(source);
    let analysis = controller.analysis();
    assert_eq!(analysis.outline.len(), 3);
    assert_eq!(analysis.outline[0].level, 1);
    assert_eq!(analysis.outline[0].text, "一级");
    assert_eq!(analysis.outline[1].level, 2);
    assert_eq!(analysis.outline[1].text, "二级 粗体");
    assert_eq!(analysis.outline[2].level, 1);
    assert_eq!(analysis.outline[2].text, "Setext");

    let dirty = controller.is_dirty();
    let can_undo = controller.can_undo();
    let jump = analysis.outline[1].source_range.start;
    controller.jump_to(jump);
    assert_eq!(controller.cursor(), jump);
    assert_eq!(controller.anchor(), jump);
    assert_eq!(controller.is_dirty(), dirty);
    assert_eq!(controller.can_undo(), can_undo);
    assert_eq!(controller.document().text(), source);

    // The jump itself did not add a history step: one undo goes back to the
    // empty document created by the test fixture.
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "");

    let quoted = "# 一级\n正文\n\n> ## 引用标题\n>\n> 引用正文\n";
    let mut controller = controller_with(quoted);
    let analysis = controller.analysis();
    assert_eq!(analysis.outline.len(), 2);
    assert_eq!(analysis.outline[1].level, 2);
    assert_eq!(analysis.outline[1].text, "引用标题");
    let jump = analysis.outline[1].source_range.start;
    assert_eq!(&quoted[jump..jump + 2], "##");
    let dirty = controller.is_dirty();
    let can_undo = controller.can_undo();
    controller.jump_to(jump);
    assert_eq!(controller.cursor(), jump);
    assert_eq!(controller.anchor(), jump);
    assert_eq!(controller.is_dirty(), dirty);
    assert_eq!(controller.can_undo(), can_undo);
    assert_eq!(controller.document().text(), quoted);

    let layout = WysiwygLayout::build(quoted, &markdown::parse(quoted));
    let row_index = layout.row_for_offset(jump);
    let row = layout.row(row_index);
    assert_eq!(row.kind, RowKind::Heading(2));
    assert_eq!(row.quote_depth, 1);
    assert!(row.source_start() <= jump && jump <= row.source_end());
    assert!(row.text.contains("引用标题"));
}

#[test]
fn outline_active_section_highlights_quoted_headings() {
    let source = "# A\n\n> ## Quoted\n>\n> body\n\n## B\n";
    let analysis = analyze_source(source);
    assert_eq!(analysis.outline.len(), 3);
    let quoted = source.find("## Quoted").unwrap();
    assert_eq!(active_outline_index(&analysis.outline, quoted), Some(1));
    assert_eq!(
        active_outline_index(&analysis.outline, source.find("body").unwrap()),
        Some(1)
    );
    assert_eq!(
        active_outline_index(&analysis.outline, source.find("## B").unwrap()),
        Some(2)
    );
}

#[test]
fn outline_active_section_is_the_last_heading_at_or_before_cursor() {
    let source = "preface\n# A\ntext\n## B\n";
    let analysis = analyze_source(source);
    assert_eq!(active_outline_index(&analysis.outline, 0), None);
    assert_eq!(
        active_outline_index(&analysis.outline, source.find("# A").unwrap()),
        Some(0)
    );
    assert_eq!(
        active_outline_index(&analysis.outline, source.find("## B").unwrap()),
        Some(1)
    );
}

#[test]
fn multiline_inline_formatting_is_one_undo_transaction() {
    let source = "first\n\n第二行\n";
    let mut controller = controller_with(source);
    controller.update_cursor(source.trim_end().len(), 0);
    assert!(controller.toggle_inline_style(InlineStyle::Bold));
    assert_eq!(controller.document().text(), "**first**\n\n**第二行**\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
    assert_eq!(controller.selection(), 0..source.trim_end().len());
}

#[test]
fn block_formatting_commands_are_single_undo_transactions() {
    let source = "one\ntwo\n";
    let mut controller = controller_with(source);
    let selection = 0..source.trim_end().len();
    controller.update_cursor(selection.end, selection.start);

    let commands = [
        BlockStyle::UnorderedList,
        BlockStyle::OrderedList,
        BlockStyle::TaskList,
        BlockStyle::Quote,
        BlockStyle::CodeFence,
        BlockStyle::Heading(2),
    ];
    for (index, style) in commands.iter().enumerate() {
        assert!(
            controller.toggle_block_style(*style),
            "command {index} should change the document"
        );
        assert!(controller.undo(), "command {index} should be undoable once");
        assert_eq!(controller.document().text(), source);
        controller.update_cursor(selection.end, selection.start);
    }

    assert!(controller.indent_selection(false, 4));
    assert_eq!(controller.document().text(), "    one\n    two\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn inline_formatting_a_whole_heading_includes_the_heading_prefix() {
    let source = "## 标题";
    let mut controller = controller_with(source);
    controller.update_cursor(source.len(), 0);
    assert!(controller.toggle_inline_style(InlineStyle::Bold));
    assert_eq!(controller.document().text(), "**## 标题**");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn heading_levels_one_to_six_toggle_and_restore() {
    for level in 1..=6u8 {
        let mut controller = controller_with("title");
        controller.update_cursor(5, 0);
        assert!(controller.toggle_block_style(BlockStyle::Heading(level)));
        assert_eq!(
            controller.document().text(),
            format!("{} title", "#".repeat(level as usize))
        );
        assert!(controller.toggle_block_style(BlockStyle::Heading(level)));
        assert_eq!(controller.document().text(), "title");
    }
}

#[test]
fn block_command_on_empty_line_inserts_a_marker() {
    let mut controller = EditorController::new();
    controller.update_cursor(0, 0);
    assert!(controller.toggle_block_style(BlockStyle::UnorderedList));
    assert_eq!(controller.document().text(), "- ");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "");
}

#[test]
fn block_formatting_rejects_readonly_wysiwyg_blocks_but_source_allows_them() {
    let table = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let mut controller = controller_with(table);
    controller.update_cursor(table.len(), 0);
    assert!(!controller.toggle_block_style(BlockStyle::UnorderedList));
    assert_eq!(controller.document().text(), table);
    assert!(
        controller
            .error_message()
            .is_some_and(|message| message.contains("只读占位"))
    );

    assert!(controller.set_view_mode(ViewMode::Source));
    controller.update_cursor(table.trim_end().len(), 0);
    assert!(controller.toggle_block_style(BlockStyle::Quote));
    assert!(controller.document().text().starts_with("> | a | b |"));
}

#[test]
fn link_escape_is_minimal_and_reparses_as_link_text() {
    let mut controller = controller_with("see text here");
    controller.update_cursor(8, 4);
    assert!(controller.apply_link("a]b", "https://example.com/a)b"));
    let text = controller.document().text();
    assert_eq!(text, "see [a\\]b](https://example.com/a\\)b) here");
    let doc = chainnote::core::markdown::parse(text);
    assert!(matches!(
        doc.blocks.first(),
        Some(chainnote::core::markdown::Block::Paragraph { .. })
    ));
}

#[test]
fn link_insertion_at_a_heading_start_keeps_the_heading_prefix() {
    let source = "## 标题";
    let mut controller = controller_with(source);
    controller.update_cursor(0, 0);
    assert!(controller.apply_link("链接文字", "https://example.com"));
    assert_eq!(
        controller.document().text(),
        "## [链接文字](https://example.com)标题"
    );
}

#[test]
fn empty_link_url_is_a_noop_without_an_error() {
    let mut controller = controller_with("text");
    controller.update_cursor(4, 0);
    assert!(!controller.apply_link("x", "   "));
    assert_eq!(controller.document().text(), "text");
}

#[test]
fn word_count_handles_cjk_unicode_words_and_reading_time() {
    assert_eq!(count_words("hello world"), 2);
    assert_eq!(count_words("你好世界"), 4);
    assert_eq!(count_words("你好 world emoji 😀"), 4);

    let source = "# 标题\n\n```\ncode block\n```\n\nplain words\n";
    let analysis = analyze_source(source);
    assert_eq!(analysis.stats.words, 6);
    assert_eq!(analysis.stats.reading_minutes, 1);

    let long = "word ".repeat(401);
    assert_eq!(analyze_source(&long).stats.reading_minutes, 3);
}

#[test]
fn outdent_without_indent_does_not_create_a_transaction() {
    let mut controller = controller_with("plain");
    controller.update_cursor(2, 2);
    let can_undo = controller.can_undo();
    let dirty = controller.is_dirty();
    assert!(!controller.indent_selection(true, 4));
    assert_eq!(controller.can_undo(), can_undo);
    assert_eq!(controller.is_dirty(), dirty);
}

#[test]
fn tab_inside_a_list_is_applied_as_source_text_by_the_controller() {
    let mut controller = controller_with("- item");
    controller.update_cursor(2, 2);
    assert!(controller.indent_selection(false, 4));
    assert_eq!(controller.document().text(), "-     item");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "- item");
}

#[test]
fn outline_is_limited_to_markdown_wysiwyg_and_untitled_drafts() {
    let directory = tempfile::tempdir().unwrap();
    let markdown = directory.path().join("note.md");
    fs::write(&markdown, "# One\n").unwrap();
    let text = directory.path().join("note.txt");
    fs::write(&text, "# Not an outline\n").unwrap();

    let mut controller = EditorController::new();
    assert!(
        controller.supports_outline(),
        "untitled Wysiwyg is Markdown"
    );
    assert!(controller.set_view_mode(ViewMode::Source));
    assert!(!controller.supports_outline());
    assert!(controller.set_view_mode(ViewMode::Wysiwyg));
    assert!(controller.supports_outline());
    assert!(controller.set_read_only(true));
    assert!(
        controller.supports_outline(),
        "read-only preview stays in Wysiwyg"
    );
    assert!(controller.set_read_only(false));

    controller.open_path(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    assert!(controller.supports_outline());
    assert!(controller.set_view_mode(ViewMode::Source));
    assert!(!controller.supports_outline());

    let mut controller = EditorController::new();
    controller.open_path(&text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.supports_outline());
    assert!(controller.set_view_mode(ViewMode::Wysiwyg));
    assert!(
        !controller.supports_outline(),
        "non-Markdown stays hidden even in manual Wysiwyg"
    );
    controller.rename_path(directory.path().join("note.MD"));
    assert!(controller.supports_outline());
    controller.rename_path(directory.path().join("note.txt"));
    assert!(!controller.supports_outline());

    let mut controller = EditorController::new();
    controller.on_full_text_edited_with_cursor("# Heading\n".to_owned(), 10, 10);
    let saved_text = directory.path().join("saved.txt");
    controller.save_as(&saved_text).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.supports_outline());
    let saved_markdown = directory.path().join("saved.md");
    controller.save_as(&saved_markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    assert!(controller.supports_outline());
}
