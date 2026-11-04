//! W1 rich-text editing, mode switching and formatting tests.
//!
//! These are headless controller tests; the Windows IME/pointer smoke script
//! and screenshots are recorded separately in `doc/evidence/W1/`.

use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::core::wysiwyg::InlineStyle;

fn controller_with(text: &str) -> EditorController {
    let mut controller = EditorController::new();
    let end = text.len();
    assert!(controller.on_full_text_edited_with_cursor(text.to_owned(), end, end));
    controller.update_cursor(end, end);
    controller
}

#[test]
fn view_mode_switch_preserves_text_cursor_history_and_dirty_state() {
    let mut controller = controller_with("hello world\n");
    controller.update_cursor(5, 2);
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    assert!(controller.is_dirty());
    assert!(controller.can_undo());
    let before = controller.document().text().to_owned();
    let selection = (controller.cursor(), controller.anchor());

    assert!(controller.set_view_mode(ViewMode::Source));
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert_eq!(controller.document().text(), before);
    assert_eq!((controller.cursor(), controller.anchor()), selection);
    assert!(controller.can_undo());
    assert!(controller.is_dirty());

    assert_eq!(controller.toggle_view_mode(), ViewMode::Wysiwyg);
    assert_eq!(controller.document().text(), before);
    assert_eq!((controller.cursor(), controller.anchor()), selection);
    assert!(!controller.set_view_mode(ViewMode::Wysiwyg));
}

#[test]
fn bold_toggle_is_one_undoable_edit_and_restores_selection() {
    let mut controller = controller_with("hello world");
    controller.update_cursor(11, 6);
    assert!(controller.toggle_inline_style(InlineStyle::Bold));
    assert_eq!(controller.document().text(), "hello **world**");
    assert_eq!(controller.selection(), 8..13);

    assert!(controller.undo());
    assert_eq!(controller.document().text(), "hello world");
    assert_eq!(controller.selection(), 6..11);

    assert!(controller.redo());
    assert_eq!(controller.document().text(), "hello **world**");
}

#[test]
fn formatting_toggles_existing_markers_and_rejects_readonly_blocks() {
    let mut controller = controller_with("hello **world**");
    controller.update_cursor(13, 8);
    assert!(controller.toggle_inline_style(InlineStyle::Bold));
    assert_eq!(controller.document().text(), "hello world");

    let table = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let mut controller = controller_with(table);
    controller.update_cursor(table.len(), 0);
    assert!(!controller.toggle_inline_style(InlineStyle::Bold));
    assert_eq!(controller.document().text(), table);
    assert!(
        controller
            .error_message()
            .is_some_and(|message| message.contains("只读占位"))
    );

    // The same range is editable in Source mode.
    assert!(controller.set_view_mode(ViewMode::Source));
    controller.update_cursor(3, 0);
    assert!(controller.toggle_inline_style(InlineStyle::Bold));
    assert!(controller.document().text().starts_with("**| a"));
}

#[test]
fn link_commands_insert_and_edit_links_as_one_transaction() {
    let mut controller = controller_with("see text here");
    controller.update_cursor(8, 4);
    assert!(controller.apply_link("text", "https://example.com"));
    assert_eq!(
        controller.document().text(),
        "see [text](https://example.com) here"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "see text here");

    let linked = "a [old](https://old.example) b";
    let mut controller = controller_with(linked);
    let caret = linked.find("old").unwrap();
    controller.update_cursor(caret, caret);
    assert!(controller.apply_link("new", "https://new.example"));
    assert_eq!(
        controller.document().text(),
        "a [new](https://new.example) b"
    );

    assert!(!controller.apply_link("bad", "javascript:alert(1)"));
    assert_eq!(
        controller.document().text(),
        "a [new](https://new.example) b"
    );
    assert!(controller.error_message().is_some());
}

#[test]
fn formatting_round_trips_through_markdown_parse() {
    let mut controller = controller_with("普通段落 **粗体**\n\n- 列表\n");
    controller.update_cursor("普通".len(), 0);
    assert!(controller.toggle_inline_style(InlineStyle::Italic));
    let text = controller.document().text().to_owned();
    assert!(text.starts_with("*普通*段落"));

    let doc = chainnote::core::markdown::parse(&text);
    assert!(
        doc.blocks
            .iter()
            .any(|block| matches!(block, chainnote::core::markdown::Block::Paragraph { .. }))
    );

    let layout = chainnote::core::wysiwyg::WysiwygLayout::build(&text, &doc);
    assert!(layout.is_editable_range(&(0..text.find('\n').unwrap())));
}

#[test]
fn consecutive_typing_merges_into_one_undo() {
    let mut controller = controller_with("abc");
    controller.update_cursor(3, 3);
    assert!(controller.replace_source_range(3..3, "d", 4, 4));
    assert!(controller.replace_source_range(4..4, "e", 5, 5));
    assert_eq!(controller.document().text(), "abcde");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "abc");
    assert!(controller.redo());
    assert_eq!(controller.document().text(), "abcde");
}

#[test]
fn find_replace_does_not_edit_readonly_placeholders_in_wysiwyg() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\nparagraph a\n";
    let mut controller = controller_with(source);
    controller.set_search_query("a".to_owned(), false, false);
    assert_eq!(controller.replace_current("x"), 0);
    assert_eq!(controller.replace_all("x"), 0);
    assert_eq!(controller.document().text(), source);
    assert!(
        controller
            .error_message()
            .is_some_and(|message| message.contains("只读占位"))
    );

    assert!(controller.set_view_mode(ViewMode::Source));
    controller.set_search_query("a".to_owned(), false, true);
    assert!(controller.replace_all("x") > 0);
    assert!(controller.document().text().contains("| x | b |"));
    assert!(controller.document().text().contains("paragraph x"));
}
