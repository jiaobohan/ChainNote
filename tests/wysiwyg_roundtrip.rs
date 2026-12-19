//! M5.5 WYSIWYG prototype data-safety and round-trip tests.

use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::EditorController;
use chainnote::core::markdown;
use chainnote::core::wysiwyg::WysiwygLayout;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("markdown")
        .join(name)
}

fn open_fixture(name: &str) -> (tempfile::TempDir, PathBuf, EditorController) {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join(name);
    fs::copy(fixture(name), &target).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&target).unwrap();
    (directory, target, controller)
}

fn layout(controller: &EditorController) -> WysiwygLayout {
    let source = controller.document().text();
    WysiwygLayout::build(source, &markdown::parse(source))
}

#[test]
fn line_edit_keeps_unsupported_syntax_bytes_and_round_trips() {
    let (_directory, target, mut controller) = open_fixture("kitchen-sink.md");
    let original = controller.document().text().to_owned();
    let layout = layout(&controller);
    let paragraph = layout
        .rows
        .iter()
        .find(|row| row.text.contains("普通段落"))
        .expect("paragraph row");
    let start = paragraph
        .source_start()
        .saturating_add(paragraph.text.find("普通段落").unwrap());
    let end = start + "普通段落".len();
    assert!(layout.is_editable_range(&(start..end)));

    let expected = format!("{}新段落{}", &original[..start], &original[end..]);
    assert!(controller.replace_source_range(
        start..end,
        "新段落",
        start + "新段落".len(),
        start + "新段落".len()
    ));
    assert!(controller.is_dirty());
    assert_eq!(controller.document().text(), expected);

    controller.save().unwrap();
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&target).unwrap(), expected.as_bytes());

    let reparsed = markdown::parse(&expected);
    assert_eq!(expected.matches("| 左对齐 | 居中 | 右对齐 |").count(), 1);
    assert!(expected.contains("<div class=\"raw-html\">"));
    assert!(expected.contains("![架构示意图](images/architecture.png)"));
    let layout = WysiwygLayout::build(&expected, &reparsed);
    assert!(layout.is_editable_range(&(start..start + "新段落".len())));
}

#[test]
fn full_text_edit_undo_redo_and_savepoint_use_one_history() {
    let (_directory, target, mut controller) = open_fixture("emphasis.md");
    let original = controller.document().text().to_owned();
    let edited = original.replacen("普通", "全量", 1);
    let cursor = edited.find("全量").unwrap() + "全量".len();

    assert!(controller.on_full_text_edited_with_cursor(edited.clone(), cursor, cursor));
    assert!(controller.is_dirty());
    assert_eq!(controller.document().text(), edited);
    assert_eq!((controller.cursor(), controller.anchor()), (cursor, cursor));
    assert!(controller.can_undo());

    assert!(controller.undo());
    assert_eq!(controller.document().text(), original);
    assert!(!controller.is_dirty());
    assert!(controller.can_redo());

    assert!(controller.redo());
    assert_eq!(controller.document().text(), edited);
    assert!(controller.is_dirty());

    controller.save().unwrap();
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&target).unwrap(), edited.as_bytes());

    assert!(controller.undo());
    assert!(controller.is_dirty());
    assert_eq!(controller.document().text(), original);
}

#[test]
fn typing_transactions_merge_and_one_undo_restores_the_line() {
    let (_directory, _target, mut controller) = open_fixture("headings.md");
    let original = controller.document().text().to_owned();
    let cursor = 0;
    let mut text = original.clone();
    for (offset, character) in "新".chars().enumerate() {
        let position = cursor + offset;
        text.insert(position, character);
    }
    assert!(controller.replace_source_range(0..0, "新", 3, 3));
    assert_eq!(controller.document().text(), text);
    assert!(controller.undo());
    assert_eq!(controller.document().text(), original);
    assert!(!controller.is_dirty());
}

#[test]
fn invalid_source_ranges_are_noops() {
    let (_directory, _target, mut controller) = open_fixture("headings.md");
    let before = controller.document().text().to_owned();
    let revision = controller.document().revision();
    assert!(!controller.replace_source_range(999_999..1_000_000, "x", 0, 0));
    assert!(!controller.replace_source_range(0..usize::MAX, "x", 0, 0));
    assert_eq!(controller.document().text(), before);
    assert_eq!(controller.document().revision(), revision);
    assert!(!controller.is_dirty());
}

#[test]
fn readonly_layout_blocks_table_chrome_but_not_html_or_images() {
    let (_directory, target, controller) = open_fixture("kitchen-sink.md");
    let source = controller.document().text().to_owned();
    let layout = layout(&controller);
    let table = source.find("| 左对齐").unwrap();
    let table_row = layout.row_for_offset(table);
    assert!(layout.rows[table_row].readonly, "table rows stay read-only");
    assert!(!layout.is_editable_range(&(table..table + 1)));

    // Raw HTML is literal text now: visible and editable, never executed.
    let html = source.find("<div class").unwrap();
    let html_row = layout.row_for_offset(html);
    assert!(!layout.rows[html_row].readonly);
    assert!(layout.is_editable_range(&(html..html + 1)));
    assert!(!layout.is_readonly_at(html));
    let image = source.find("![架构示意图]").unwrap();
    let image_row = layout.row_for_offset(image);
    assert_eq!(
        layout.rows[image_row].kind,
        chainnote::core::wysiwyg::RowKind::Image
    );
    assert!(!layout.rows[image_row].readonly);
    assert!(layout.is_editable_range(&(image..image + 1)));
    assert!(!layout.is_readonly_at(image));

    let cell = source.find("左对齐").unwrap();
    assert!(layout.is_editable_range(&(cell..cell + "左对齐".len())));
    assert!(!layout.is_readonly_at(cell));
    assert_eq!(controller.document().text(), source);
    assert!(!controller.is_dirty());
    assert_eq!(controller.document().path(), Some(target.as_path()));
}
