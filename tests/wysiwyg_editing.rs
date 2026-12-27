//! W1 rich-text editing, mode switching and formatting tests.
//!
//! These are headless controller tests.

use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::core::markdown;
use chainnote::core::wysiwyg::{InlineStyle, WysiwygLayout};

fn controller_with(text: &str) -> EditorController {
    let mut controller = EditorController::new();
    let end = text.len();
    assert!(controller.on_full_text_edited_with_cursor(text.to_owned(), end, end));
    controller.update_cursor(end, end);
    controller
}

#[test]
fn paragraph_leading_spaces_stay_visible_after_tab_indent() {
    use chainnote::core::wysiwyg::visible_markers_for_caret;

    let source = "one\ntwo\n";
    let mut controller = controller_with(source);
    controller.update_cursor(4, 4);
    assert!(controller.indent_selection(false, 4));
    assert_eq!(controller.document().text(), "one\n    two\n");
    let text = controller.document().text().to_owned();
    let layout = WysiwygLayout::build(&text, &markdown::parse(&text));
    let row = layout.row(1);
    let visible = visible_markers_for_caret(&row, 0);
    assert!(
        visible.is_empty(),
        "indent is not a hidden marker: {visible:?}"
    );
    assert!(
        row.spans.iter().all(|span| !span.marker),
        "paragraph indentation must stay visible: {:?}",
        row.spans
    );
    assert_eq!(row.display_columns_up_to(4, true), 4.0);
    assert!(
        row.x_at_local_in_line_visible(4, 0, &visible) - row.content_x > 3.0,
        "text after the indentation must start four cells right"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn tab_indentation_after_a_blank_line_follows_indented_code_block_rule() {
    use chainnote::core::wysiwyg::RowKind;

    let source = "first\n\nsecond\n";
    let mut controller = controller_with(source);
    let line_start = source.find("second").unwrap();
    controller.update_cursor(line_start, line_start);
    assert!(controller.indent_selection(false, 4));
    assert_eq!(controller.document().text(), "first\n\n    second\n");
    let text = controller.document().text().to_owned();
    let layout = WysiwygLayout::build(&text, &markdown::parse(&text));
    let row = layout.row(2);
    assert_eq!(row.kind, RowKind::CodeBlock);
    assert!(row.is_marker_at(0));
    assert!(!row.is_marker_at(4));
    assert!(
        row.spans
            .iter()
            .any(|span| !span.marker && span.code && span.range == (4..10)),
        "the four-space indent is code-block syntax: {:?}",
        row.spans
    );
    assert!((row.x_at_local_visible(4, &[]) - row.content_x).abs() < 0.01);
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn tab_indentation_uses_the_configured_two_space_width() {
    let source = "first\n\nsecond\n";
    let mut controller = controller_with(source);
    let line_start = source.find("second").unwrap();
    controller.update_cursor(line_start, line_start);
    assert!(controller.indent_selection(false, 2));
    assert_eq!(controller.document().text(), "first\n\n  second\n");
    assert!(controller.indent_selection(true, 2));
    assert_eq!(controller.document().text(), source);
}

#[test]
fn fence_enter_auto_closes_unclosed_code_block_as_one_undo() {
    use chainnote::core::wysiwyg::fence_enter;

    let source = "before\n\n```rust";
    let mut controller = controller_with(source);
    let caret = source.len();
    let edit = fence_enter(source, caret).expect("unclosed fence edit");
    let applied = controller
        .replace_source_range_applied(
            edit.range.clone(),
            &edit.replacement,
            edit.cursor_after,
            edit.anchor_after,
        )
        .expect("fence auto-close transaction");
    assert_eq!(applied.range, caret..caret);
    assert_eq!(controller.document().text(), "before\n\n```rust\n\n```");
    assert_eq!(controller.cursor(), caret + 1);
    assert_eq!(controller.selection(), caret + 1..caret + 1);
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
    assert!(controller.redo());
    assert_eq!(controller.document().text(), "before\n\n```rust\n\n```");

    let quoted = "> ```rust";
    let edit = fence_enter(quoted, quoted.len()).expect("quoted fence edit");
    assert_eq!(edit.replacement, "\n> \n> ```");
    let closed = "```rust\ncode\n```\n";
    assert!(fence_enter(closed, "```rust".len()).is_none());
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
fn find_replace_edits_cells_images_and_html_but_skips_table_chrome() {
    let source =
        "| a | b |\n| - | - |\n| 1 | 2 |\n\nparagraph a\n\n![x](y.png)\n\n<div>raw y</div>\n";
    let mut controller = controller_with(source);
    controller.set_search_query("a".to_owned(), false, true);
    assert_eq!(controller.replace_current("x"), 1);
    assert_eq!(controller.replace_all("x"), 1);
    assert_eq!(
        controller.document().text(),
        "| x | b |\n| - | - |\n| 1 | 2 |\n\nparagraph x\n\n![x](y.png)\n\n<div>raw y</div>\n"
    );

    // Image source is editable, so the first match is the destination.
    controller.set_search_query("y".to_owned(), false, false);
    assert_eq!(controller.replace_current("z"), 1);
    assert!(controller.document().text().contains("![x](z.png)"));

    // Raw HTML is literal, editable text now.
    assert_eq!(controller.replace_current("z"), 1);
    assert!(controller.document().text().contains("<div>raw z</div>"));

    // Table delimiter chrome stays read-only.
    controller.set_search_query("-".to_owned(), false, false);
    assert_eq!(controller.replace_current("+"), 0);
    assert!(
        controller
            .error_message()
            .is_some_and(|message| message.contains("只读占位"))
    );

    assert!(controller.set_view_mode(ViewMode::Source));
    controller.set_search_query("<div>".to_owned(), false, false);
    assert!(controller.replace_all("<section>") > 0);
    assert!(
        controller
            .document()
            .text()
            .contains("<section>raw z</div>")
    );
}

#[test]
fn task_checkboxes_toggle_without_moving_the_caret() {
    let source = "- [ ] one\n- [x] two\n\n> - [ ] quoted\n\n1. [ ] ordered\n";
    let mut controller = controller_with(source);
    let caret = source.find("one").unwrap() + 1;
    controller.update_cursor(caret, caret);

    assert!(controller.toggle_task_at(source.find("one").unwrap()));
    assert_eq!(
        controller.document().text(),
        "- [x] one\n- [x] two\n\n> - [ ] quoted\n\n1. [ ] ordered\n"
    );
    assert_eq!((controller.cursor(), controller.anchor()), (caret, caret));

    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
    assert!(controller.redo());
    assert!(controller.document().text().starts_with("- [x] one"));

    let text = controller.document().text().to_owned();
    assert!(controller.toggle_task_at(text.find("two").unwrap()));
    assert!(controller.document().text().contains("- [ ] two"));
    let text = controller.document().text().to_owned();
    assert!(controller.toggle_task_at(text.find("quoted").unwrap()));
    assert!(controller.document().text().contains("> - [x] quoted"));
    let text = controller.document().text().to_owned();
    assert!(controller.toggle_task_at(text.find("ordered").unwrap()));
    assert!(controller.document().text().contains("1. [x] ordered"));

    let mut plain = controller_with("- see [x] text\n");
    assert!(!plain.toggle_task_at(7));
    assert_eq!(plain.document().text(), "- see [x] text\n");

    let mut nested = controller_with("  - [ ] nested\n");
    assert!(nested.toggle_task_at("  - [ ] nested".len()));
    assert_eq!(nested.document().text(), "  - [x] nested\n");

    let mut upper = controller_with("- [X] upper\n");
    assert!(upper.toggle_task_at("- [X] upper".len()));
    assert_eq!(upper.document().text(), "- [ ] upper\n");
}

#[test]
fn core_quote_continuation_preserves_nested_prefixes_and_skips_empty_quotes() {
    use chainnote::core::wysiwyg::{empty_quote_exit, quote_continuation};

    assert_eq!(
        quote_continuation("> quote", "> quote".len()),
        Some("\n> ".to_owned())
    );
    assert_eq!(
        quote_continuation("> > nested", "> > nested".len()),
        Some("\n> > ".to_owned())
    );
    assert_eq!(quote_continuation("plain", 5), None);
    assert_eq!(quote_continuation("> ", 2), None);
    assert_eq!(quote_continuation("> quote", 0), None);
    assert_eq!(quote_continuation("> - item", "> - item".len()), None);

    // First Enter continues the quote; the second Enter on the created empty
    // quote line exits it instead of leaving a ghost `> ` line behind.
    let mut document = "> quote".to_owned();
    document.push_str(&quote_continuation(&document, document.len()).unwrap());
    assert_eq!(document, "> quote\n> ");
    let edit = empty_quote_exit(&document, document.len()).unwrap();
    document.replace_range(edit.range.clone(), &edit.replacement);
    assert_eq!(document, "> quote\n");
    assert_eq!(edit.cursor_after, "> quote\n".len());

    let edit = empty_quote_exit("> ", 2).unwrap();
    assert_eq!(edit.range, 0..2);
    assert_eq!(edit.replacement, "");
    assert_eq!(edit.cursor_after, 0);

    let edit = empty_quote_exit("> > ", 4).unwrap();
    assert_eq!(edit.range, 0..4);

    assert!(empty_quote_exit("> quote", "> quote".len()).is_none());
    assert!(
        empty_quote_exit("> ", 1).is_none(),
        "caret inside the marker"
    );
    assert!(empty_quote_exit("- ", 2).is_none());
}

#[test]
fn visible_text_omits_markdown_markers_and_preserves_placeholders() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::WysiwygLayout;

    let source = "# Title\n\n- [ ] task\n\n**bold** and [link](https://example.com)\n\n| a | b |\n| - | - |\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));

    let end = source.find("link").unwrap() + "link".len();
    assert_eq!(
        layout.visible_text_for_range(source, &(0..end)),
        "Title\n\ntask\n\nbold and link"
    );
    assert_eq!(layout.visible_text_for_range(source, &(end..end)), "");

    let table = source.find("| a | b |").unwrap();
    let table_end = table + "| a | b |".len();
    assert_eq!(
        layout.visible_text_for_range(source, &(table..table_end)),
        "a\tb"
    );
}

#[test]
fn caret_inside_link_text_reveals_the_whole_link_source() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{Row, WysiwygLayout, visible_markers_for_caret};

    fn visible_text(row: &Row, caret: usize) -> String {
        let visible = visible_markers_for_caret(row, caret.min(row.text.len()));
        row.spans
            .iter()
            .filter(|span| {
                !span.marker
                    || visible
                        .iter()
                        .any(|range| range.start <= span.range.start && range.end >= span.range.end)
            })
            .filter_map(|span| row.text.get(span.range.clone()))
            .collect()
    }

    let cases: &[(&str, &str, &str)] = &[
        (
            "[link](https://example.com)",
            "link",
            "[link](https://example.com)",
        ),
        (
            "[**bold** text](https://example.com)",
            "bold",
            "[**bold** text](https://example.com)",
        ),
        (
            "[**bold** text](https://example.com)",
            "text",
            "[**bold** text](https://example.com)",
        ),
        (
            "[text **bold**](https://example.com)",
            "text",
            "[text **bold**](https://example.com)",
        ),
        (
            "[text **bold**](https://example.com)",
            "bold",
            "[text **bold**](https://example.com)",
        ),
        (
            "[a `code` b](https://example.com)",
            "code",
            "[a `code` b](https://example.com)",
        ),
        (
            "- [**bold** text](https://example.com)",
            "bold",
            "[**bold** text](https://example.com)",
        ),
        (
            "> [text `code`](https://example.com)",
            "code",
            "[text `code`](https://example.com)",
        ),
        (
            "# [a **b**](https://example.com)",
            "b",
            "[a **b**](https://example.com)",
        ),
        (
            "[![alt](pic.png) here](https://example.com)",
            "alt",
            "[![alt](pic.png) here](https://example.com)",
        ),
        ("[link][ref]", "link", "[link][ref]"),
        (
            "text <https://example.com> more",
            "example",
            "<https://example.com>",
        ),
        // Destinations rejected by the opener whitelist are still link syntax:
        // Wysiwyg must show their source even though Ctrl+click will not open.
        (
            "[青子链接](./picture.jpg)",
            "青子",
            "[青子链接](./picture.jpg)",
        ),
        (
            "[**rel** text](./picture.jpg)",
            "rel",
            "[**rel** text](./picture.jpg)",
        ),
        (
            "[bad](javascript:alert(1))",
            "bad",
            "[bad](javascript:alert(1))",
        ),
    ];

    for (source, needle, expected) in cases {
        let layout = WysiwygLayout::build(source, &markdown::parse(source));
        let row = &layout.rows[0];
        let caret = row
            .text
            .find(needle)
            .unwrap_or_else(|| panic!("{source:?}"))
            + 1;
        let visible = visible_text(row, caret);
        assert!(
            visible.contains(expected),
            "{source:?} caret {caret} should reveal {expected:?}, got {visible:?}"
        );
    }

    // The link tail is part of the same unit: keeping the caret in `](url)`
    // must not collapse the opening markers of a styled link.
    let source = "[**bold** text](https://example.com)";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = &layout.rows[0];
    let url_caret = row.text.find("example.com").unwrap();
    assert!(visible_text(row, url_caret).contains(source));

    // Outside the link, the source stays collapsed as before.
    let source = "before [**bold**](https://example.com) after";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = &layout.rows[0];
    let caret = row.text.find("after").unwrap();
    assert_eq!(visible_text(row, caret), "before bold after");

    // Adjacent links keep independent sources even when the closing/opening
    // markers merge into one span.
    let source = "[a](https://a.example) [b](https://b.example)";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = &layout.rows[0];
    let caret = row.text.find('a').unwrap();
    let visible = visible_text(row, caret);
    assert!(visible.contains("[a](https://a.example)"));
    assert!(!visible.contains("](https://b.example)"));
}

#[test]
fn image_only_line_renders_as_an_editable_image_row_without_a_blank_line() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{self, RowKind, WysiwygLayout};

    // CommonMark joins these two lines into one paragraph; the image line must
    // still use the same image-row rendering as a standalone image block, but
    // its source stays editable in Wysiwyg.
    let source = "[link](./a.jpg)\n![alt](./a.jpg)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.rows[0].kind, RowKind::Paragraph);
    assert!(!layout.rows[0].readonly);
    assert_eq!(layout.rows[1].kind, RowKind::Image);
    assert!(!layout.rows[1].readonly);
    assert!(
        layout.is_editable_range(&(layout.row(1).source_start()..layout.row(1).source_start() + 1))
    );
    assert_eq!(layout.rows[1].text, "![alt](./a.jpg)");
    assert!(layout.rows[1].spans.iter().all(|span| !span.marker));
    assert_eq!(
        layout.rows[1]
            .image
            .as_ref()
            .map(|image| image.destination.as_str()),
        Some("./a.jpg"),
        "an image-only line folded into a paragraph still gets image metadata"
    );
    assert_eq!(layout.rows[1].line_height, wysiwyg::IMAGE_ROW_HEIGHT);

    let source = "[link](./a.jpg)\n\n![alt](./a.jpg)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.rows[2].kind, RowKind::Image);
    assert!(!layout.rows[2].readonly);
    let image = layout.rows[2].image.as_ref().expect("image metadata");
    assert_eq!(image.alt, "alt");
    assert_eq!(image.destination, "./a.jpg");
    assert_eq!(layout.rows[2].line_height, wysiwyg::IMAGE_ROW_HEIGHT);
    assert!(layout.rows[0].image.is_none());

    // A list item whose only content is an image keeps the image row too.
    let source = "- ![alt](./a.jpg)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.rows[0].kind, RowKind::Image);
    assert!(!layout.rows[0].readonly);
    assert_eq!(
        layout.rows[0]
            .image
            .as_ref()
            .map(|image| image.destination.as_str()),
        Some("./a.jpg")
    );
    assert_eq!(layout.rows[0].line_height, wysiwyg::IMAGE_ROW_HEIGHT);
    let visible: String = layout.rows[0]
        .spans
        .iter()
        .filter_map(|span| layout.rows[0].text.get(span.range.clone()))
        .collect();
    assert!(visible.contains("![alt](./a.jpg)"));

    // Inline images that share the line with text stay ordinary editable prose
    // and keep their raw Markdown display.
    let source = "text ![alt](./a.jpg)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.rows[0].kind, RowKind::Paragraph);
    assert!(!layout.rows[0].readonly);
}

#[test]
fn nested_image_runs_stay_editable_prose() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{RowKind, WysiwygLayout};

    // A link-wrapped image has two overlapping runs; only a line whose sole
    // run is the image may become an image row. This guards the overlap
    // requirement preserved by the fast image-line probe.
    let source = "[![alt](./a.jpg)](https://example.com)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.rows[0].kind, RowKind::Paragraph);
    assert!(!layout.rows[0].readonly);
    assert!(layout.rows[0].image.is_none());
}

#[test]
fn rejected_links_stay_styled_but_only_classified_targets_are_openable() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::WysiwygLayout;

    let source = "[rel](./picture.jpg) [bad](javascript:alert(1)) [ok](https://example.com)\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = &layout.rows[0];
    for (needle, openable) in [("rel", true), ("bad", false), ("ok", true)] {
        let offset = row.text.find(needle).unwrap();
        let span = row
            .spans
            .iter()
            .find(|span| span.range.contains(&offset))
            .unwrap_or_else(|| panic!("missing span for {needle:?}"));
        assert!(span.link, "{needle:?} should paint as a link");
        assert_eq!(
            span.url.is_some(),
            openable,
            "{needle:?} keeps a classified destination"
        );
        assert_eq!(
            layout.link_at(offset).is_some(),
            openable,
            "{needle:?} openability follows link classification"
        );
    }
    let rel = layout.link_at(row.text.find("rel").unwrap()).unwrap();
    assert_eq!(rel.kind, markdown::LinkKind::Local);
    assert_eq!(rel.destination.as_ref(), "./picture.jpg");
}

#[test]
fn raw_html_rows_use_the_normal_text_background() {
    let ui = include_str!("../ui/app-window.slint");
    // Raw HTML is literal prose: no code-card background (and no other
    // per-kind visual), so it reads exactly like the surrounding text.
    assert!(
        !ui.contains("\"raw-html\""),
        "raw HTML must not have a kind-specific row visual"
    );
}

#[test]
fn task_checkbox_hit_area_is_wired_in_the_ui() {
    let ui = include_str!("../ui/app-window.slint");
    assert!(ui.contains("callback task-toggle-requested(int);"));
    assert!(ui.contains("root.task-toggle-requested(index);"));
    assert!(ui.contains("row.show-task"));
    // Painting and hit-testing must share the bridge-provided origin; the old
    // `row.indent - 16px` hit box sat to the right of the painted checkbox.
    assert!(ui.contains("x: row.task-x;"));
    assert!(ui.contains("self.mouse-x >= row.task-x"));
    assert!(ui.contains("self.mouse-x <= row.task-x + root.task-box-size"));
    assert!(ui.contains("commands: Icons.check;"));
    assert!(ui.contains("row-item.task-hovered"));
    assert!(!ui.contains("row.indent - 16px"));
}

#[test]
fn scrollbar_thumb_length_uses_the_stable_row_model_height() {
    let ui = include_str!("../ui/app-window.slint");
    let controls = include_str!("../ui/controls.slint");
    let bridge = source_tree("src/ui_bridge/wysiwyg");

    // `ListView.content-height` is an average-height estimate that is
    // recomputed from the instantiated rows while scrolling. Dragging the bar
    // to the bottom made the thumb resize under the pointer, so its length
    // must come from the complete row-model height instead.
    assert!(ui.contains("in-out property <length> editor-scroll-content-height: 0px;"));
    assert!(ui.contains("document-height: root.editor-scroll-content-height;"));
    assert!(controls.contains("in property <length> document-height: 0px;"));
    assert!(controls.contains("document-height > 0px ? document-height : content-height"));
    assert!(controls.contains("self.thumb-content-height > viewport-height + 0.5px"));
    assert!(controls.contains("min(1.0, viewport-height / max(self.thumb-content-height, 1px))"));
    assert!(bridge.contains("fn total_height(&self) -> f32"));
    assert!(bridge.contains("layout.total_height + data.tail.rows as f32 * data.tail.height"));
    assert!(bridge.contains("fn publish_scroll_content_height("));
    assert!(bridge.contains("ui.set_editor_scroll_content_height(height);"));
}

#[test]
fn editor_wheel_scrolls_from_the_scrollbar_and_pane_edges() {
    let ui = include_str!("../ui/app-window.slint");
    let controls = include_str!("../ui/controls.slint");

    // A `ListView` only receives wheel events inside its own geometry. The
    // side margins, centered writing column and scrollbar gutter must still
    // scroll the document when word wrap is on (or off) instead of dropping
    // the wheel at the editor edge.
    let pane_start = ui.find("wysiwyg-pane := Rectangle {").expect("editor pane");
    let list_start = ui.find("editor-view := ListView {").expect("editor list");
    let pane = &ui[pane_start..list_start];
    for needle in [
        "editor-pane-wheel := TouchArea {",
        "enabled: !root.image-tab;",
        "scroll-event(event) => {",
        "if (event.delta-y == 0px)",
        "root.scroll-editor-by(event.delta-y);",
    ] {
        assert!(
            pane.contains(needle),
            "pane wheel fallback is missing: {needle}"
        );
    }
    assert!(
        pane.find("editor-pane-wheel").unwrap() < pane.find("hidden := TextInput").unwrap(),
        "pane fallback must sit behind the hidden input, list and scrollbar"
    );

    // Wheel over the overlay scrollbar itself must update the document scroll
    // through the shared clamp instead of being rejected by its `TouchArea`.
    let bar_start = controls
        .find("export component AppScrollBar {")
        .expect("AppScrollBar");
    let bar_end = controls
        .find("export component AppHScrollBar {")
        .expect("AppHScrollBar");
    let bar = &controls[bar_start..bar_end];
    for needle in [
        "callback wheel-scrolled(length);",
        "scroll-event(event) => {",
        "if (event.delta-y == 0px)",
        "root.wheel-scrolled(event.delta-y);",
    ] {
        assert!(
            bar.contains(needle),
            "scrollbar wheel handling is missing: {needle}"
        );
    }
    assert!(ui.contains("wheel-scrolled(delta-y) => {"));
    assert!(ui.contains("root.scroll-editor-by(delta-y);"));

    // One shared clamp keeps the list, scrollbar and drag-selection scroll in
    // sync at both ends of the document.
    assert!(ui.contains("function scroll-editor-by(delta-y: length)"));
    assert!(ui.contains("function editor-scroll-min-y() -> length {"));
    assert!(ui.contains("if (!editor-scrollbar.has-overflow)"));
    assert!(
        ui.contains("return min(0px, editor-view.visible-height - editor-view.content-height);")
    );
    assert!(ui.contains("let min-y = root.editor-scroll-min-y();"));
    assert!(
        ui.contains("editor-view.content-y = clamp(editor-view.content-y + delta-y, min-y, 0px);")
    );
    assert!(ui.contains("editor-view.content-y = root.editor-scroll-min-y();"));
    assert!(ui.contains("max(root.editor-scroll-min-y(), -y)"));
    assert!(ui.contains("root.scroll-editor-by(delta-y);"));
}

#[test]
fn clicking_the_blank_pane_below_the_text_targets_the_document_end() {
    let ui = include_str!("../ui/app-window.slint");
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    let mod_rs = source_tree("src/ui_bridge");

    let pane_start = ui
        .find("editor-pane-wheel := TouchArea {")
        .expect("editor pane");
    let list_start = ui.find("editor-view := ListView {").expect("editor list");
    let pane = &ui[pane_start..list_start];
    assert!(pane.contains("root.editor-pane-pointer("));
    assert!(pane.contains("self.mouse-y"));
    assert!(ui.contains("callback editor-pane-pointer(length, bool, bool);"));
    assert!(mod_rs.contains("ui.on_editor_pane_pointer"));
    assert!(mod_rs.contains("wysiwyg::handle_pane_pointer(&ui, &shared, y, shift, control);"));
    assert!(bridge.contains("pub(crate) fn handle_pane_pointer("));
    assert!(bridge.contains("fn tail_row_for_viewport_y("));
    assert!(bridge.contains("layout.visual_at_viewport_y(first_visual, first_offset, y)?"));
    assert!(bridge.contains("handle_row_pointer("));
}

#[test]
fn undo_change_drives_the_incremental_layout_edit() {
    let mut controller = EditorController::new();
    assert!(controller.replace_source_range(0..0, "a", 1, 1));
    assert!(controller.replace_source_range(1..1, "hello", 6, 6));
    let source = controller.document().text().to_owned();
    let mut layout = WysiwygLayout::build(&source, &markdown::parse(&source));

    let change = controller.undo_applied().unwrap();
    assert_eq!(change.range, 1..6);
    assert!(change.replacement.is_empty());
    assert!(
        layout
            .apply_local_edit(change.range, &change.replacement)
            .is_some()
    );
    assert_eq!(layout.rows[0].text, "a");

    let redo = controller.redo_applied().unwrap();
    assert_eq!(redo.range, 1..1);
    assert_eq!(redo.replacement, "hello");
    assert!(
        layout
            .apply_local_edit(redo.range, &redo.replacement)
            .is_some()
    );
    assert_eq!(layout.rows[0].text, "ahello");
}

#[test]
fn undo_preserves_the_viewport_and_avoids_a_full_row_model_reset() {
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    let mod_rs = source_tree("src/ui_bridge");

    // Ctrl+Z in the editor and the toolbar/context-menu entry points share one
    // history path. Ordinary edits update the existing row model in place, so
    // the ListView (and the overlay scrollbar) is not reset after every undo.
    assert!(bridge.contains("pub(crate) fn undo(ui: &AppWindow, shared: &Shared)"));
    assert!(bridge.contains("fn apply_history(ui: &AppWindow, shared: &Shared"));
    assert!(bridge.contains("shared.tabs.borrow_mut().undo_applied()"));
    assert!(bridge.contains("shared.tabs.borrow_mut().redo_applied()"));
    assert!(bridge.contains("old_caret_row,\n        false,\n    )"));
    assert!(bridge.contains("let preserve_anchor = if reveal_caret {"));
    assert!(bridge.contains("RebuildScroll::KeepSourceEdited {"));
    assert!(bridge.contains("finish_document_change(ui, shared);"));

    // An off-screen caret must not pull the reader's viewport back. Both the
    // full-rebuild fallback and the no-anchor path suppress caret scrolling.
    assert!(bridge.contains("fn sync_caret_preserving_viewport("));
    assert!(bridge.contains("sync_caret_preserving_viewport(ui, shared);"));

    let undo_start = mod_rs
        .find("fn undo(ui: &AppWindow, shared: &Shared)")
        .unwrap();
    let undo_end = mod_rs[undo_start..].find("\n}\n").unwrap() + undo_start + 3;
    let body = &mod_rs[undo_start..undo_end];
    assert!(body.contains("wysiwyg::undo(ui, shared);"));
    assert!(!body.contains("load_window"));
    assert!(!body.contains("ScrollTarget::Caret"));
}

#[test]
fn read_only_lock_button_and_status_are_wired_in_the_ui() {
    let ui = include_str!("../ui/app-window.slint");
    let controls = include_str!("../ui/controls.slint");
    assert!(ui.contains("in-out property <bool> read-only: false;"));
    assert!(ui.contains("callback read-only-toggled();"));
    assert!(ui.contains("icon: root.read-only ? Icons.lock : Icons.unlock;"));
    assert!(ui.contains("checked <=> root.read-only;"));
    assert!(ui.contains("root.read-only-toggled();"));
    assert!(
        ui.contains("if root.read-only : Text {\n                    text: @tr(\"Read-only\");")
    );
    assert!(ui.contains("if root.format-bar-visible && !root.read-only : Rectangle {"));
    assert!(ui.contains("read-only: root.hidden-readonly;"));
    assert!(controls.contains("out property <string> lock:"));
    assert!(controls.contains("out property <string> unlock:"));
}

#[test]
fn ime_preedit_uses_inline_layout_with_an_overflow_fallback() {
    let ui = include_str!("../ui/app-window.slint");
    // One measurement feeds both the painted preedit box and the hidden input
    // that positions the native composition/candidate window.
    assert!(
        ui.contains("private property <length> ime-preedit-width: ime-measure.preferred-width;")
    );
    assert!(ui.contains(
        "root.painted-caret-x - root.caret-table-offset() + root.ime-preedit-width + 2px"
    ));
    // Inline compositions are inserted into `row.spans`; the yellow
    // background is painted per visual line from the bridge-provided segment.
    assert!(ui.contains("in-out property <bool> preedit-inline: false;"));
    assert!(ui.contains("row.preedit-visible"));
    assert!(ui.contains("x: row.preedit-x1;"));
    assert!(ui.contains("width: max(0px, row.preedit-x2 - row.preedit-x1);"));
    // The overlay remains the fallback for table cells, cross-line/styled
    // selections and layout edits that cannot be applied incrementally. It
    // keeps its overflow shift and is hidden while the inline path is active.
    assert!(ui.contains("x: root.painted-caret-x - root.ime-preedit-shift;"));
    assert!(ui.contains("&& !root.preedit-inline"));
    assert_eq!(
        ui.matches("width: max(2px, preedit-text.preferred-width);")
            .count(),
        1,
        "the fallback box is the only standalone preedit layout"
    );
    assert!(
        !ui.contains("for span in row.prefix-spans")
            && !ui.contains("for span in row.suffix-spans"),
        "normal rows must keep rendering row.spans while composing"
    );
    // The hidden bridge uses the overflow shift only in the overlay fallback,
    // and the native IME cursor area is re-announced on a shift.
    assert!(ui.contains("(root.preedit-inline ? 0px : root.ime-preedit-shift)"));
    assert!(ui.contains("changed ime-preedit-shift => {"));
    assert!(ui.contains("hidden.set-selection-offsets("));
}

#[test]
fn plain_text_copy_context_menu_is_wired_in_the_ui() {
    let ui = include_str!("../ui/app-window.slint");
    assert!(ui.contains("callback row-context-menu-requested(int, length, length, length);"));
    assert!(ui.contains("event.button == PointerEventButton.right"));
    assert!(ui.contains("root.row-context-menu-requested("));
    assert!(ui.contains("in-out property <bool> context-menu-visible: false;"));
    assert!(ui.contains("icon: Icons.copy;"));
    assert!(ui.contains("text: @tr(\"Copy\");"));
    assert!(ui.contains("text: @tr(\"Copy as plain text\")"));
    assert!(ui.contains("root.copy-plain-text-requested();"));
}

#[test]
fn context_menu_exposes_editing_and_context_actions() {
    let ui = include_str!("../ui/app-window.slint");
    for callback in [
        "callback context-cut-requested();",
        "callback context-paste-requested();",
        "callback context-select-all-requested();",
        "callback context-find-selected-requested();",
        "callback context-insert-table-requested();",
        "callback context-open-link-requested();",
        "callback context-copy-link-requested();",
        "callback context-edit-link-requested();",
        "callback context-remove-link-requested();",
        "callback context-table-insert-row-requested();",
        "callback context-table-insert-column-requested();",
        "callback context-table-delete-row-requested();",
        "callback context-table-delete-column-requested();",
        "callback context-table-select-requested();",
        "callback context-task-toggle-requested();",
    ] {
        assert!(ui.contains(callback), "missing {callback}");
    }
    for label in [
        "Cut",
        "Paste",
        "Undo",
        "Redo",
        "Select all",
        "Find selection",
        "Format",
        "Insert",
        "Table",
        "Open link",
        "Edit link…",
        "Copy link address",
        "Remove link",
        "Insert row below",
        "Insert column to the right",
        "Delete current row",
        "Delete current column",
        "Select table",
    ] {
        assert!(
            ui.contains(&format!("text: @tr(\"{label}\")")),
            "missing {label}"
        );
    }
    assert!(ui.contains("@tr(\"Mark as incomplete\")"));
    assert!(ui.contains("@tr(\"Mark as complete\")"));
    for label in [
        "Bold",
        "Italic",
        "Strikethrough",
        "Inline code",
        "Link…",
        "Bullet list",
        "Numbered list",
        "Task list",
        "Blockquote",
    ] {
        assert!(
            ui.contains(&format!("text: @tr(\"{label}\")")),
            "missing format item {label}"
        );
    }
    assert!(ui.contains("text: @tr(\"Code block\")"));
    assert!(ui.contains("block-format-requested(\"fence\")"));
    assert!(ui.contains("context-menu-in-table"));
    assert!(ui.contains("context-menu-on-link"));
    assert!(ui.contains("context-menu-on-task"));
    assert!(ui.contains("context-format-menu-visible"));
    assert!(ui.contains("context-insert-menu-visible"));
    assert!(ui.contains("Icons.table"));
    assert!(ui.contains("Icons.copy-text"));
    assert!(ui.contains("Icons.format"));
    assert!(ui.contains("format-requested(\"bold\")"));
    assert!(ui.contains("block-format-requested(\"ul\")"));
    assert!(!ui.contains("text: \"一级标题\""));
    assert!(!ui.contains("text: \"‹ 返回\""));
}

#[test]
fn block_quotes_keep_depth_and_render_nested_blocks() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{
        PADDING_X, RowKind, WysiwygLayout, quote_prefix_visible, visible_markers_for_caret,
    };

    let source = "> quote\n> > nested\n> > > deep\n> # heading\n> - item\n- single\n\n```\n> literal\n```\n\n> \n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = |text: &str| {
        layout
            .rows
            .iter()
            .find(|row| row.text == text)
            .unwrap_or_else(|| panic!("missing row {text:?}"))
    };

    assert_eq!(row("> quote").kind, RowKind::BlockQuote);
    assert_eq!(row("> quote").quote_depth, 1);
    let quote = row("> quote");
    let quote_content = quote.text.find('q').unwrap();
    assert_eq!(
        quote.x_at_local_visible(quote_content, &[]),
        quote.content_x,
        "hidden quote markers must not shift the active content"
    );
    let revealed = visible_markers_for_caret(&quote, 0);
    let prefix_start = quote.visible_text_start(&revealed, 0);
    assert_eq!(prefix_start, PADDING_X);
    assert_eq!(
        quote.x_at_local_visible(0, &revealed),
        prefix_start,
        "the revealed `> ` prefix starts on the plain-text column"
    );
    let shifted = quote.x_at_local_visible(quote_content, &revealed);
    let marker_width = shifted - prefix_start;
    assert!(
        marker_width > 0.0,
        "the inline quote prefix occupies its source cells"
    );
    let content_visible = visible_markers_for_caret(&quote, quote.text.len());
    assert!(
        !content_visible.is_empty(),
        "the active quote row keeps its real prefix visible from the content caret"
    );
    assert!(quote_prefix_visible(&quote, &content_visible));
    assert!(
        (quote.x_at_local_visible(quote_content, &content_visible) - (prefix_start + marker_width))
            .abs()
            < 0.01,
        "the active quote text keeps the source indentation after the prefix"
    );
    assert!(
        !visible_markers_for_caret(&quote, 0).is_empty(),
        "the prefix is visible at the line start too"
    );
    assert!(quote_prefix_visible(
        &quote,
        &visible_markers_for_caret(&quote, 0)
    ));
    assert_eq!(row("> > nested").quote_depth, 2);
    assert_eq!(
        row("> > nested").quote_bar_positions().len(),
        2,
        "nested quotes get one gutter bar per level"
    );
    assert_eq!(row("> > > deep").quote_bar_positions().len(), 3);
    assert_eq!(row("> # heading").kind, RowKind::Heading(1));
    assert_eq!(row("> # heading").quote_depth, 1);
    assert_eq!(row("> - item").kind, RowKind::List);
    assert_eq!(row("> - item").quote_depth, 1);
    assert_eq!(row("> - item").list_depth, 1);
    assert_eq!(row("- single").kind, RowKind::List);
    assert_eq!(row("- single").list_depth, 1);
    assert_eq!(row("> literal").kind, RowKind::CodeBlock);
    assert_eq!(row("> literal").quote_depth, 0);

    let empty_quote = row("> ");
    assert_eq!(empty_quote.quote_depth, 1);
    assert!(!visible_markers_for_caret(&empty_quote, empty_quote.text.len()).is_empty());
}

#[test]
fn ordered_list_enter_renumbers_following_siblings() {
    use chainnote::core::wysiwyg::{empty_list_exit, ordered_list_enter};

    let source = "1. one\n2. two\n3. three\n";
    let edit = ordered_list_enter(source, "1. one".len()).unwrap();
    let mut result = source.to_owned();
    result.replace_range(edit.range.clone(), &edit.replacement);
    assert_eq!(result, "1. one\n2. \n3. two\n4. three\n");
    assert_eq!(edit.cursor_after, "1. one\n2. ".len());

    let nested = "1. one\n   - nested\n2. two\n";
    let edit = ordered_list_enter(nested, "1. one".len()).unwrap();
    let mut result = nested.to_owned();
    result.replace_range(edit.range.clone(), &edit.replacement);
    assert_eq!(result, "1. one\n2. \n   - nested\n3. two\n");

    let loose = "1. one\n\n2. two\n";
    let edit = ordered_list_enter(loose, "1. one".len()).unwrap();
    let mut result = loose.to_owned();
    result.replace_range(edit.range.clone(), &edit.replacement);
    assert_eq!(result, "1. one\n2. \n\n3. two\n");

    let empty = source.find("2. two").unwrap();
    assert!(ordered_list_enter(source, empty).is_none());

    let edit = empty_list_exit("- \n", 2).unwrap();
    assert_eq!(edit.range, 0..2);
    assert_eq!(edit.replacement, "");
    assert_eq!(edit.cursor_after, 0);

    let quoted = "> 1. \n";
    let edit = empty_list_exit(quoted, 5).unwrap();
    let mut result = quoted.to_owned();
    result.replace_range(edit.range.clone(), &edit.replacement);
    assert_eq!(result, "> \n");
    assert_eq!(edit.cursor_after, 2);
    assert!(empty_list_exit("- item\n", 2).is_none());
}

#[test]
fn front_matter_is_readonly_while_reference_definitions_edit_like_links() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{RowKind, WysiwygLayout};

    let source = "---\ntitle: Demo\n---\n\n[ref]: https://example.com\n\nbody\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = |text: &str| {
        layout
            .rows
            .iter()
            .find(|row| row.text == text)
            .unwrap_or_else(|| panic!("missing row {text:?}"))
    };

    // Front matter stays a readonly metadata card.
    for text in ["---", "title: Demo"] {
        let info = row(text);
        assert!(info.readonly, "{text:?} should be a readonly placeholder");
        assert!(
            info.spans.iter().all(|span| !span.marker),
            "{text:?} metadata must stay visible"
        );
        assert!(!layout.is_editable_range(&(info.source_start()..info.source_start() + 1)));
    }

    // A reference definition is editable prose: only `[ref]` shows while the
    // caret is elsewhere; the label renders like a link.
    let definition = row("[ref]: https://example.com");
    assert_eq!(definition.kind, RowKind::ReferenceDefinition);
    assert!(!definition.readonly);
    let visible: String = definition
        .spans
        .iter()
        .filter(|span| !span.marker)
        .map(|span| definition.text.get(span.range.clone()).unwrap_or_default())
        .collect();
    assert_eq!(visible, "ref");
    assert!(
        definition
            .spans
            .iter()
            .any(|span| span.link && !span.marker)
    );
    assert!(layout.is_editable_range(&(definition.source_start()..definition.source_start() + 1)));

    assert!(!row("body").readonly);
    assert!(
        layout.is_editable_range(&(source.find("body").unwrap()..source.find("body").unwrap() + 4))
    );
}

#[test]
fn reference_definition_edits_apply_like_prose() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::WysiwygLayout;

    let source = "see [text][ref]\n\n[ref]: https://example.com/a\n";
    let mut controller = controller_with(source);
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());

    let at = source.find("example.com").unwrap();
    assert!(layout.is_editable_range(&(at..at + 1)));
    controller.update_cursor(at, at);
    assert!(controller.replace_source_range(at..at, "www.", at + 4, at + 4));
    assert_eq!(
        controller.document().text(),
        "see [text][ref]\n\n[ref]: https://www.example.com/a\n"
    );
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn definition_like_paragraph_lines_stay_editable_prose() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{RowKind, WysiwygLayout};

    // A link reference definition cannot interrupt a paragraph; the second
    // line is prose even though it looks like `[label]: destination`.
    let source = "foo\n[bar]: https://example.com\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    assert_eq!(layout.rows[0].kind, RowKind::Paragraph);
    assert_eq!(layout.rows[1].kind, RowKind::Paragraph);
    assert!(!layout.rows[1].readonly);
    assert!(layout.is_editable_range(&(4..5)));
}

#[test]
fn footnote_prefix_and_body_edits_are_editable() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::WysiwygLayout;

    let source = "ref[^a]\n\n[^a]: note\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let marker = source.rfind("[^a]:").unwrap();

    // The definition prefix is ordinary editable source: the whole line is
    // editable, including the label and the `[^…]:` syntax.
    assert!(layout.is_editable_range(&(marker..marker + 5)));
    assert!(layout.is_editable_range(&(marker..marker)));
    assert!(!layout.is_readonly_at(marker));
    assert!(layout.readonly_ranges().is_empty());

    // Label renames go through the same document history as body edits; the
    // citation is not rewritten automatically.
    let mut controller = controller_with(source);
    controller.set_wysiwyg_readonly_ranges(layout.readonly_ranges());
    assert!(controller.replace_source_range(marker..marker + 5, "[^b]:", marker + 5, marker + 5));
    assert_eq!(controller.document().text(), "ref[^a]\n\n[^b]: note\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    // The body is ordinary editable prose and shares the document history.
    let body = source.find("note").unwrap();
    controller.update_cursor(body + 4, body + 4);
    assert!(controller.replace_source_range(body..body + 4, "updated", body + 7, body + 7));
    assert_eq!(controller.document().text(), "ref[^a]\n\n[^a]: updated\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn footnote_enter_continues_and_unindented_line_is_paragraph() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{RowKind, WysiwygLayout, enter_edit};

    let source = "ref[^a]\n\n[^a]: first\n";
    let caret = source.find("first").unwrap() + "first".len();
    let edit = enter_edit(source, caret).expect("footnote continuation");
    assert_eq!(edit.replacement, "\n    ");
    let mut controller = controller_with(source);
    controller.update_cursor(caret, caret);
    assert!(controller.replace_source_range(
        edit.range,
        &edit.replacement,
        edit.cursor_after,
        edit.anchor_after
    ));
    let typed = edit.cursor_after;
    assert!(controller.replace_source_range(
        typed..typed,
        "second",
        typed + "second".len(),
        typed + "second".len()
    ));
    let edited = controller.document().text().to_owned();
    assert_eq!(edited, "ref[^a]\n\n[^a]: first\n    second\n");
    let layout = WysiwygLayout::build(&edited, &markdown::parse(&edited));
    let continued = layout
        .rows
        .iter()
        .find(|row| row.text == "    second")
        .expect("continuation row");
    assert_eq!(continued.kind, RowKind::Paragraph);
    assert!(continued.footnote_body);

    let unindented = "ref[^a]\n\n[^a]: first\nsecond\n";
    let layout = WysiwygLayout::build(unindented, &markdown::parse(unindented));
    let paragraph = layout
        .rows
        .iter()
        .find(|row| row.text == "second")
        .expect("ordinary paragraph row");
    assert_eq!(paragraph.kind, RowKind::Paragraph);
    assert!(!paragraph.footnote_body);

    // An empty continuation line created by Enter stays in the footnote card;
    // the next Enter removes that line's leading spaces and exits the card.
    use chainnote::core::wysiwyg::empty_footnote_exit;
    let first = enter_edit("[^a]: 第一段", "[^a]: 第一段".len()).expect("first Enter");
    let continued = format!("[^a]: 第一段{}", first.replacement);
    let layout = WysiwygLayout::build(&continued, &markdown::parse(&continued));
    assert!(layout.rows[1].footnote_body);
    let exit = empty_footnote_exit(&continued, continued.len()).expect("second Enter");
    assert_eq!(exit.replacement, "");
    let mut exited = continued;
    exited.replace_range(exit.range, &exit.replacement);
    assert_eq!(exited, "[^a]: 第一段\n");
    let layout = WysiwygLayout::build(&exited, &markdown::parse(&exited));
    assert!(!layout.rows[1].footnote_body);
}

#[test]
fn footnote_definition_badge_jumps_back_to_the_first_citation() {
    let ui = include_str!("../ui/app-window.slint");
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    let mod_rs = source_tree("src/ui_bridge");

    // W5-AC7 needs both directions: the citation jumps to the definition and
    // the definition's number badge jumps back to the first citation.
    assert!(ui.contains("callback footnote-definition-clicked(int);"));
    assert!(ui.contains("footnote-link: bool,"));
    assert!(ui.contains("root.footnote-definition-clicked(index);"));
    assert!(ui.contains("private property <bool> footnote-hovered:"));
    assert!(ui.contains("row-item.footnote-hovered"));
    assert!(bridge.contains("pub(crate) fn footnote_definition_clicked("));
    assert!(bridge.contains("layout.footnote_reference_offset(&info.label)"));
    assert!(mod_rs.contains("wysiwyg::footnote_definition_clicked(&ui, &shared, visual);"));
}

#[test]
fn footnote_middle_click_jumps_references_and_definitions() {
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    let start = bridge
        .find("pub(crate) fn handle_row_middle_click")
        .expect("middle-click handler");
    let end = start + bridge[start..].find("\n}\n").expect("handler end");
    let body = &bridge[start..end];
    assert!(body.contains("footnote_reference_label_at"));
    assert!(body.contains("footnote_definition_offset"));
    assert!(body.contains("footnote_definition_target_at"));
    assert!(body.contains("jump_to_source_offset"));
    // Links keep priority when both targets overlap; the citation branch runs
    // before the definition-content branch.
    assert!(
        body.contains("} else if let Some(target) = footnote_at(offset)"),
        "the citation jump must stay behind the link branch"
    );
    assert!(
        body.contains("} else if let Some(target) = definition_at(offset)"),
        "the definition jump must stay behind the citation branch"
    );
}

#[test]
fn footnote_primary_click_on_definition_content_jumps_back_to_citation() {
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    let start = bridge
        .find("pub(crate) fn handle_row_pointer")
        .expect("pointer handler");
    let end = start + bridge[start..].find("\n}\n").expect("handler end");
    let body = &bridge[start..end];
    // The citation lookup runs before the definition-content fallback so a
    // citation inside a definition body still jumps to its own definition.
    let reference = body
        .find("footnote_reference_label_at")
        .expect("citation jump branch");
    let definition = body
        .find("footnote_definition_target_at")
        .expect("definition-content jump branch");
    assert!(reference < definition);
    assert!(body.contains("super::jump_to_source_offset(ui, shared, target);"));

    let helper_start = bridge
        .find("fn footnote_definition_target_at")
        .expect("definition target helper");
    let helper_end = helper_start + bridge[helper_start..].find("\n}\n").expect("helper end");
    let helper = &bridge[helper_start..helper_end];
    assert!(helper.contains("footnote_definition_label"));
    assert!(helper.contains("footnote_reference_offset"));
}

#[test]
fn front_matter_detection_requires_column_zero_fences() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{RowKind, WysiwygLayout};

    // A YAML block scalar may contain an indented `---`; it must not close the
    // metadata early or turn the following lines into Setext headings.
    let block_scalar = "---\ndesc: |\n  line1\n  ---\n  line2\n---\n\nbody\n";
    let layout = WysiwygLayout::build(block_scalar, &markdown::parse(block_scalar));
    let mut readonly: Vec<&str> = Vec::new();
    for index in 0..layout.row_count() {
        let row = &layout.rows[index];
        if !row.readonly {
            break;
        }
        readonly.push(row.text.as_str());
    }
    assert_eq!(
        readonly,
        vec!["---", "desc: |", "  line1", "  ---", "  line2", "---"]
    );
    assert!(
        !layout
            .rows
            .iter()
            .any(|row| matches!(row.kind, RowKind::Heading(_))),
        "metadata must not render as headings"
    );
    let body = layout
        .rows
        .iter()
        .find(|row| row.text == "body")
        .expect("body row");
    assert!(!body.readonly);
    assert!(layout.is_editable_range(&(body.source_start()..body.source_end())));

    // An indented `---` is a Markdown rule, not a front-matter opener.
    let indented = "  ---\ntitle: Demo\n---\n\nbody\n";
    let layout = WysiwygLayout::build(indented, &markdown::parse(indented));
    assert!(layout.rows.iter().all(|row| !row.readonly));
    assert!(layout.readonly_ranges().is_empty());

    // An unterminated block falls back to ordinary Markdown instead of making
    // the rest of the document read-only.
    let unterminated = "---\ntitle: Demo\n\nbody\n";
    let layout = WysiwygLayout::build(unterminated, &markdown::parse(unterminated));
    assert_eq!(layout.rows[0].kind, RowKind::Rule);
    assert!(layout.rows.iter().all(|row| !row.readonly));
}

#[test]
fn front_matter_rows_keep_column_zero_indent_and_no_table_grid() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{RowKind, WysiwygLayout};

    let source = "---\ntags:\n  - a\nnote: |\n  | x | y |\n  | - | - |\n---\n\nbody\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let front: Vec<_> = layout.rows.iter().take_while(|row| row.readonly).collect();
    assert_eq!(front.len(), 7);
    let base_x = front[0].content_x;
    for row in front {
        assert_eq!(row.kind, RowKind::FrontMatter, "{:?}", row.text);
        assert_eq!(row.content_x, base_x, "{:?}", row.text);
        assert_eq!(row.list_depth, 0, "{:?}", row.text);
        assert!(row.table.is_none(), "{:?}", row.text);
    }
}

#[test]
fn front_matter_is_excluded_from_outline_and_word_count() {
    use chainnote::core::analysis::analyze_source;

    let source = "---\ntitle: Demo\ntags: [alpha, beta]\n# not a heading\n---\n\n# Real\nbody\n";
    let analysis = analyze_source(source);
    assert_eq!(analysis.outline.len(), 1, "YAML must not reach the outline");
    assert_eq!(analysis.outline[0].text, "Real");
    assert_eq!(analysis.stats.words, 2, "only body prose is counted");
}

#[test]
fn front_matter_fixture_stays_metadata() {
    use chainnote::core::analysis::{analyze, preview_text};
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::WysiwygLayout;

    let source =
        std::fs::read_to_string("fixtures/markdown/front-matter.md").expect("front matter fixture");
    let doc = markdown::parse(&source);
    let range = doc
        .front_matter()
        .expect("fixture starts with front matter");
    assert!(source[..range.end].ends_with("---"));
    assert!(source[range.clone()].contains("仍在 front matter 内"));

    let analysis = analyze(&doc);
    let outline: Vec<&str> = analysis
        .outline
        .iter()
        .map(|item| item.text.as_str())
        .collect();
    assert_eq!(outline, vec!["正文标题"]);
    let preview = preview_text(&doc);
    assert!(!preview.contains("title:"), "{preview:?}");
    assert!(!preview.contains("not a table"), "{preview:?}");

    let layout = WysiwygLayout::build(&source, &doc);
    let front: Vec<_> = layout.rows.iter().take_while(|row| row.readonly).collect();
    assert!(front.len() >= 10, "whole block stays read-only");
    assert!(front.iter().all(|row| row.table.is_none()));
}

#[test]
fn metadata_card_is_wired_in_the_ui() {
    let ui = include_str!("../ui/app-window.slint");
    for needle in [
        "row.metadata-label",
        "row.metadata-first",
        "Icons.chevron-right",
        "Icons.chevron-down",
        "row.metadata-collapsed ?",
    ] {
        assert!(ui.contains(needle), "app-window.slint is missing {needle}");
    }
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    for needle in [
        "metadata_toggle_at",
        "toggle_metadata_card",
        "expand_metadata_for_selection",
    ] {
        assert!(bridge.contains(needle), "bridge is missing {needle}");
    }
    let core = source_tree("src/core/wysiwyg");
    for needle in [
        "METADATA_COLLAPSED_LINES",
        "fn set_metadata_collapsed",
        "RowKind::FrontMatter",
    ] {
        assert!(core.contains(needle), "core is missing {needle}");
    }
}

#[test]
fn inline_footnote_reference_is_a_superscript_on_inactive_rows() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{WysiwygLayout, visible_markers_for_caret};

    let source = "see[^1] and [ref]\n\n[^1]: note\n[ref]: https://example.com\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = layout
        .rows
        .iter()
        .find(|row| row.text == "see[^1] and [ref]")
        .expect("paragraph row");
    let footnote = row
        .spans
        .iter()
        .find(|span| span.footnote)
        .expect("footnote reference span");

    // Inactive rows paint the resolved number; the source bytes stay intact
    // for copy/save and reappear on the caret row.
    assert!(footnote.marker);
    assert_eq!(footnote.footnote_number, Some(1));
    assert_eq!(row.text.get(footnote.range.clone()), Some("[^1]"));
    // The caret must be on the citation itself; elsewhere on the line the
    // superscript stays rendered.
    let far = visible_markers_for_caret(&row, 0);
    assert!(
        !far.iter().any(|range| {
            range.start <= footnote.range.start && range.end >= footnote.range.end
        })
    );
    let visible = visible_markers_for_caret(&row, footnote.range.start);
    assert!(
        visible.iter().any(|range| {
            range.start <= footnote.range.start && range.end >= footnote.range.end
        })
    );
}

#[test]
fn italic_and_strike_rendering_is_wired_in_the_ui() {
    let ui = include_str!("../ui/app-window.slint");
    assert!(ui.contains("strike-segments: [RichStrike]"));
    assert!(ui.contains("for strike in row.strike-segments"));
    assert!(ui.contains("strike-offset: length"));
    assert!(ui.contains("row.text-top + row.strike-offset"));
    assert!(ui.contains("measure-text.font-metrics.x-height"));
    assert!(ui.contains("span.italic ? Theme.color.text-muted"));
}

#[test]
fn ordered_lists_renumber_after_structural_edits() {
    use chainnote::core::wysiwyg::renumber_ordered_lists_after_edit;

    fn apply(source: &str, range: std::ops::Range<usize>, inserted: &str) -> String {
        let edits = renumber_ordered_lists_after_edit(source, range.clone(), inserted);
        let mut result = format!(
            "{}{}{}",
            &source[..range.start],
            inserted,
            &source[range.end..]
        );
        let mut edits = edits;
        edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
        for edit in edits {
            result.replace_range(edit.range, &edit.replacement);
        }
        result
    }

    let source = "1. one\n2. two\n3. three\n";
    let start = source.find("2. two").unwrap();
    let end = start + "2. two\n".len();
    assert_eq!(apply(source, start..end, ""), "1. one\n2. three\n");

    let lazy = "1. a\nlazy\n2. b\n3. c\n";
    let start = lazy.find("2. b").unwrap();
    let end = start + "2. b\n".len();
    assert_eq!(apply(lazy, start..end, ""), "1. a\nlazy\n2. c\n");

    let first = "1. a\n2. b\n3. c\n";
    let end = "1. a\n".len();
    assert_eq!(apply(first, 0..end, ""), "1. b\n2. c\n");

    let quoted_first = "  > 1. a\n  > 3. c\n";
    let end = "  > 1. a\n".len();
    assert_eq!(apply(quoted_first, 0..end, ""), "  > 1. c\n");

    let starts_at_five = "5. a\n6. b\n7. c\n";
    let end = "5. a\n".len();
    assert_eq!(apply(starts_at_five, 0..end, ""), "1. b\n2. c\n");

    let prefaced = "# heading\n2. a\n3. b\n";
    let end = "# heading\n".len();
    assert_eq!(apply(prefaced, 0..end, ""), "2. a\n3. b\n");

    let separate = "1. a\n2. b\n\nparagraph\n\n1. c\n2. d\n";
    let start = separate.find("1. c").unwrap();
    let end = start + "1. c\n".len();
    assert_eq!(
        apply(separate, start..end, ""),
        "1. a\n2. b\n\nparagraph\n\n1. d\n",
        "a paragraph between lists must not merge the runs"
    );

    let source = "1. one\n2. two\n";
    let start = source.find("2. two").unwrap();
    assert_eq!(
        apply(source, start..start, "1. inserted\n"),
        "1. one\n2. inserted\n3. two\n"
    );

    let nested = "1. one\n   1. a\n   2. b\n   3. c\n2. two\n";
    let start = nested.find("   2. b").unwrap();
    let end = start + "   2. b\n".len();
    assert_eq!(
        apply(nested, start..end, ""),
        "1. one\n   1. a\n   2. c\n2. two\n"
    );

    let delimited = "3) a\n5) b\n7) c\n";
    let start = delimited.find("5) b").unwrap();
    let end = start + "5) b\n".len();
    assert_eq!(apply(delimited, start..end, ""), "3) a\n4) c\n");

    // Deleting a two-digit item shrinks the following marker to one digit.
    let wide = "9. a\n10. b\n11. c\n";
    let start = wide.find("10. b").unwrap();
    let end = start + "10. b\n".len();
    assert_eq!(apply(wide, start..end, ""), "9. a\n10. c\n");

    let quoted = "> 1. a\n> 3. c\n";
    let start = quoted.find("> 3. c").unwrap() + 2;
    assert_eq!(
        apply(quoted, start..start, "1. b\n> "),
        "> 1. a\n> 2. b\n> 3. c\n"
    );

    // Typing in item content must not scan or rewrite the list.
    let content = "1. one\n2. two\n3. three\n";
    let start = content.find("two").unwrap() + 1;
    assert!(
        renumber_ordered_lists_after_edit(content, start..start, "X").is_empty(),
        "content-only typing must not trigger renumbering"
    );

    // Number-like lines inside code/read-only placeholders are literal content.
    let code = "```\n1. one\n5. two\n```\n";
    let start = code.find("5. two").unwrap();
    assert!(
        renumber_ordered_lists_after_edit(code, start..start, "X").is_empty(),
        "code-block content must never be renumbered"
    );
    let html = "<pre>\n1. one\n5. two\n</pre>\n";
    let start = html.find("5. two").unwrap();
    assert!(
        renumber_ordered_lists_after_edit(html, start..start, "X").is_empty(),
        "raw HTML content must never be renumbered"
    );
}

#[test]
fn controller_renumbers_ordered_lists_as_one_undoable_edit() {
    let source = "1. one\n2. two\n3. three\n";
    let mut controller = controller_with(source);
    let start = source.find("2. two").unwrap();
    let end = start + "2. two\n".len();
    let applied = controller
        .replace_source_range_applied(start..end, "", start, start)
        .expect("rename transaction");
    let mut replayed = source.to_owned();
    replayed.replace_range(applied.range.clone(), &applied.replacement);
    assert_eq!(replayed, "1. one\n2. three\n");
    assert_eq!(controller.document().text(), replayed);
    assert_eq!(controller.cursor(), start);

    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
    assert!(controller.redo());
    assert_eq!(controller.document().text(), "1. one\n2. three\n");

    let first = "1. one\n2. two\n3. three\n";
    let mut controller = controller_with(first);
    let end = "1. one\n".len();
    assert!(controller.replace_source_range(0..end, "", 0, 0));
    assert_eq!(controller.document().text(), "1. two\n2. three\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), first);

    let source = "1. one\n2. two\n";
    let mut controller = controller_with(source);
    let at = source.find("2. two").unwrap();
    let inserted = "1. inserted\n";
    let after = at + inserted.len();
    assert!(controller.replace_source_range(at..at, inserted, after, after));
    assert_eq!(
        controller.document().text(),
        "1. one\n2. inserted\n3. two\n"
    );
    assert_eq!(controller.cursor(), after);
}

#[test]
fn leading_space_quotes_use_the_same_quote_rules() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{
        RowKind, WysiwygLayout, empty_quote_exit, enter_edit, quote_continuation,
        quote_prefix_visible, visible_markers_for_caret,
    };

    let source = "  > quote\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = &layout.rows[0];
    assert_eq!(row.kind, RowKind::BlockQuote);
    assert_eq!(row.quote_depth, 1);
    let caret = source.find('q').unwrap() + 1;
    assert_eq!(quote_continuation(source, caret), Some("\n  > ".to_owned()));
    let edit = enter_edit(source, caret).expect("quote continuation edit");
    assert_eq!(edit.replacement, "\n  > ");
    assert_eq!(edit.cursor_after, caret + edit.replacement.len());
    assert!(quote_prefix_visible(
        row,
        &visible_markers_for_caret(row, 0)
    ));

    let toggled = chainnote::core::wysiwyg::toggle_block_style(
        source,
        0..0,
        chainnote::core::wysiwyg::BlockStyle::Quote,
    )
    .expect("toggle leading-space quote");
    assert_eq!(toggled.replacement, "  quote");

    let edit = empty_quote_exit("  > ", 4).expect("empty indent quote exit");
    assert_eq!(edit.range, 0..4);
    assert_eq!(edit.cursor_after, 0);

    // Four-space indentation is an indented code block, not a quote.
    assert!(quote_continuation("    > quote", 10).is_none());
    assert!(empty_quote_exit("    > ", 6).is_none());

    let quoted = "  > 1. a\n  > 3. c\n";
    let layout = WysiwygLayout::build(quoted, &markdown::parse(quoted));
    assert!(matches!(
        layout.rows[0].kind,
        RowKind::List | RowKind::ListItem
    ));
    assert_eq!(layout.rows[0].quote_depth, 1);
    assert_eq!(layout.rows[0].list_depth, 1);
    let start = quoted.find("3. c").unwrap();
    let edit = chainnote::core::wysiwyg::renumber_ordered_lists_after_edit(
        quoted,
        start..start,
        "1. b\n  > ",
    );
    assert_eq!(
        edit.len(),
        1,
        "quoted ordered list renumbers the inserted sibling"
    );
}

#[test]
fn quotes_inside_list_items_render_and_continue() {
    use chainnote::core::markdown;
    use chainnote::core::wysiwyg::{
        LIST_INDENT, PADDING_X, QUOTE_INDENT, RowKind, WysiwygLayout, empty_quote_exit, enter_edit,
        quote_prefix_visible, visible_markers_for_caret,
    };

    let source = "- > quote\n1. > ordered\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    for row in layout.rows.iter().take(2) {
        assert_eq!(row.kind, RowKind::List);
        assert_eq!(row.quote_depth, 1);
        assert_eq!(row.list_depth, 1);
        assert_eq!(row.content_x, PADDING_X + QUOTE_INDENT + LIST_INDENT);
        assert_eq!(row.quote_bar_positions().len(), 1);
        assert!(quote_prefix_visible(
            &row,
            &visible_markers_for_caret(&row, 0)
        ));
    }

    let caret = source.find("quote").unwrap() + 1;
    let edit = enter_edit(source, caret).expect("quote in list continues quote");
    assert_eq!(edit.replacement, "\n- > ");
    assert_eq!(edit.cursor_after, caret + edit.replacement.len());

    let ordered = source.find("ordered").unwrap() + 1;
    let edit = enter_edit(source, ordered).expect("quote in ordered list continues quote");
    assert_eq!(edit.replacement, "\n1. > ");

    let edit = empty_quote_exit("- > ", 4).expect("quote-in-list exit");
    assert_eq!(edit.range, 2..4);
    assert_eq!(edit.cursor_after, 2);
    let edit = empty_quote_exit("> - > ", 6).expect("nested quote-in-list exit");
    assert_eq!(edit.range, 4..6);
    assert_eq!(edit.cursor_after, 4);
}

#[test]
fn nested_list_quote_list_continuation_preserves_the_chain() {
    use chainnote::core::wysiwyg::{block_continuation, enter_edit};

    let unordered = "- > - nested item";
    let edit = enter_edit(unordered, unordered.len()).expect("nested unordered item");
    assert_eq!(edit.replacement, "\n- > - ");

    let ordered = "1. > 2. ordered item";
    let edit = enter_edit(ordered, ordered.len()).expect("nested ordered item");
    assert_eq!(edit.replacement, "\n1. > 3. ");

    let quote = "> - > nested item";
    assert_eq!(
        block_continuation(quote, quote.len()).as_deref(),
        Some("\n> - > ")
    );

    let source = "1. > 2. a\n1. > 3. b\n";
    let cursor = "1. > 2. a".len();
    let edit = enter_edit(source, cursor).expect("nested ordered continuation");
    let mut controller = controller_with(source);
    controller.update_cursor(edit.range.start, edit.range.start);
    assert!(controller.replace_source_range(
        edit.range,
        &edit.replacement,
        edit.cursor_after,
        edit.anchor_after
    ));
    assert_eq!(
        controller.document().text(),
        "1. > 2. a\n1. > 3. \n1. > 4. b\n"
    );
}

#[test]
fn find_replace_renumbers_ordered_lists() {
    let source = "1. one\n2. two\n3. three\n";
    let mut controller = controller_with(source);
    controller.set_search_query("1.".to_owned(), true, false);
    assert_eq!(controller.replace_current("5."), 1);
    assert_eq!(controller.document().text(), "5. one\n6. two\n7. three\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);

    // Renumbering the middle marker back to the first-item sequence cancels
    // the replacement instead of recording a no-op history entry.
    let mut controller = controller_with(source);
    controller.set_search_query("2.".to_owned(), true, false);
    assert_eq!(controller.replace_current("9."), 0);
    assert_eq!(controller.document().text(), source);

    let source = "1. one\n3. three\n";
    let mut controller = controller_with(source);
    controller.set_search_query("1.".to_owned(), true, false);
    assert_eq!(controller.replace_all("5."), 1);
    assert_eq!(controller.document().text(), "5. one\n6. three\n");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), source);
}

#[test]
fn plain_click_release_does_not_scroll_the_caret_into_view() {
    let bridge = source_tree("src/ui_bridge/wysiwyg");
    assert!(bridge.contains("enum CaretSyncMode"));
    assert!(bridge.contains("CaretSyncMode::PointerClick"));
    assert!(bridge.contains("fn sync_caret_after_pointer_click("));
    assert!(bridge.contains("CaretSyncMode::for_pointer_release(moved)"));
    assert!(
        bridge.contains("if matches!(mode, CaretSyncMode::Full) {"),
        "only a full sync or released drag may invoke ensure-caret-visible"
    );
    assert!(
        bridge.contains("if matches!(mode, CaretSyncMode::Full | CaretSyncMode::PointerClick) {"),
        "click release still applies the deferred active-row marker wrap"
    );
    assert!(bridge.contains("pointer_selection_moved"));
}

#[test]
fn multi_line_mouse_drag_survives_row_recycling() {
    let ui = include_str!("../ui/app-window.slint");
    let bridge = source_tree("src/ui_bridge/wysiwyg");

    // The `ListView` destroys row items when the active-row marker wrap resets
    // the lazy model or when auto-scroll moves the pressed row out of the
    // viewport. That drops the mouse grab owned by the row `TouchArea`, so the
    // gesture must:
    // 1. keep the initial press on the row and pass the pointer offset from it,
    //    while raw x lets the bridge add the target table's pan offset;
    assert!(ui.contains("root.row-drag(index, self.mouse-x, self.mouse-y)"));
    assert!(ui.contains("root.row-hover(index, content-x)"));
    // 2. hand the rest of the gesture to a window-level overlay once the row
    //    is recycled; keep it above regular controls and pause (not end) on
    //    hover loss/pointer exit so back-and-forth drags survive;
    assert!(ui.contains("selection-drag-active"));
    assert!(ui.contains("selection-drag-overlay"));
    assert!(ui.contains("root.selection-drag-requested("));
    assert!(ui.contains("z: 50;"));
    assert!(ui.contains("x: -4096px;"));
    assert!(ui.contains("width: root.width + 8192px;"));
    assert!(ui.contains("function selection-drag-pause()"));
    assert!(ui.contains("root.selection-drag-pause();"));
    assert!(ui.contains("event.kind == PointerEventKind.cancel"));
    // 3. scroll the document from the grabbed row (the wheel is consumed while
    //    it owns the grab) and auto-scroll in the pointer's direction while at
    //    an edge (`content-y` is negative when scrolled down);
    assert!(ui.contains("root.selection-drag-scroll(event.delta-x, event.delta-y)"));
    assert!(ui.contains("selection-scroll-timer"));
    assert!(ui.contains("selection-drag-refresh-timer"));
    assert!(ui.contains("root.selection-drag-direction > 0 ? 0px - step : step"));
    // 4. defer the active-row rewrap and the caret auto-scroll until release,
    //    and only re-apply them when a text selection gesture actually ran
    //    (task-checkbox / link clicks must keep the viewport);
    assert!(bridge.contains("fn sync_caret_for_pointer("));
    assert!(bridge.contains("fn finish_pointer_selection("));
    assert!(bridge.contains("visual_for_drag(row, y)"));
    assert!(bridge.contains("fn handle_selection_drag_viewport("));
    assert!(bridge.contains("visual_at_viewport_y("));
    assert!(bridge.contains("fn drag_content_x("));
    assert!(bridge.contains("pointer_selection_active"));
    assert!(bridge.contains("pub(crate) fn handle_row_release(ui: &AppWindow, shared: &Shared)"));
}

fn source_tree(relative: &str) -> String {
    fn visit(dir: &std::path::Path, out: &mut String) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("source directory")
            .map(|entry| entry.expect("source entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push_str(&std::fs::read_to_string(&path).expect("source file"));
                out.push('\n');
            }
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let mut out = String::new();
    visit(&dir, &mut out);
    out
}
