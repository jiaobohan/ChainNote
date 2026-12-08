use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::EditorController;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join(name)
}

#[test]
fn continuous_typing_is_one_undo_step() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("a".to_owned()));
    assert!(controller.on_text_edited("ab".to_owned()));
    assert!(controller.on_text_edited("abc".to_owned()));
    assert!(controller.can_undo());
    assert!(!controller.can_redo());

    assert!(controller.undo());
    assert_eq!(controller.document().text(), "");
    assert_eq!(controller.cursor(), 0);
    assert_eq!(controller.selection(), 0..0);
    assert!(!controller.can_undo());
    assert!(controller.can_redo());

    assert!(controller.redo());
    assert_eq!(controller.document().text(), "abc");
    assert_eq!(controller.cursor(), 3);
    assert_eq!(controller.selection(), 3..3);
}

#[test]
fn paste_and_typing_are_separate_undo_steps() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("pasted".to_owned()));
    assert!(controller.on_text_edited("pasted!".to_owned()));

    assert!(controller.undo());
    assert_eq!(controller.document().text(), "pasted");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "");
}

#[test]
fn undo_returns_to_save_point_and_redo_becomes_dirty() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("note.md");
    let mut controller = EditorController::new();

    assert!(controller.on_text_edited("a".to_owned()));
    controller.save_as(&target).unwrap();
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&target).unwrap(), b"a");

    assert!(controller.on_text_edited("ab".to_owned()));
    assert!(controller.is_dirty());
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "a");
    assert!(!controller.is_dirty());
    assert!(controller.redo());
    assert_eq!(controller.document().text(), "ab");
    assert!(controller.is_dirty());
}

#[test]
fn redo_branch_is_truncated_after_a_new_edit() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("a".to_owned()));
    std::thread::sleep(std::time::Duration::from_millis(800));
    assert!(controller.on_text_edited("ab".to_owned()));
    assert!(controller.undo());
    assert!(controller.can_redo());

    assert!(controller.on_text_edited("ac".to_owned()));
    assert!(!controller.can_redo());
    assert_eq!(controller.document().text(), "ac");
}

#[test]
fn opening_a_file_and_new_document_clear_history() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("lf.md")).unwrap();
    assert!(!controller.can_undo());
    assert!(!controller.can_redo());

    let edited = format!("{}changed", controller.window_text());
    assert!(controller.on_text_edited(edited));
    assert!(controller.can_undo());

    controller.new_document();
    assert!(!controller.can_undo());
    assert!(!controller.can_redo());
    assert_eq!(controller.document().text(), "");
}

#[test]
fn search_options_and_navigation_use_literal_matches() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("Cat cat concatenate cat".to_owned()));
    controller.update_cursor(0, 0);

    let status = controller.set_search_query("cat".to_owned(), true, false);
    assert_eq!(status.total, 3);
    assert_eq!(status.current, 1);
    assert_eq!(controller.selection(), 4..7);

    let status = controller.find_next();
    assert_eq!((status.current, status.total), (2, 3));
    assert_eq!(controller.selection(), 11..14);

    let status = controller.find_previous();
    assert_eq!((status.current, status.total), (1, 3));
    assert_eq!(controller.selection(), 4..7);

    let status = controller.set_search_query("cat".to_owned(), true, true);
    assert_eq!(status.total, 2);
    assert_eq!(controller.selection(), 4..7);

    let status = controller.set_search_query("cat".to_owned(), false, true);
    assert_eq!(status.total, 3);
}

#[test]
fn search_handles_unicode_and_multiline_needles() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("a😀b\n你好 你好".to_owned()));

    let status = controller.set_search_query("😀".to_owned(), true, false);
    assert_eq!(status.total, 1);
    assert_eq!(controller.selection(), 1..5);

    let status = controller.set_search_query("你好".to_owned(), true, true);
    assert_eq!(status.total, 2);
    assert_eq!(controller.selection(), 7..13);

    let status = controller.set_search_query("a😀b".to_owned(), true, false);
    assert_eq!(status.total, 1);
    assert_eq!(controller.selection(), 0..6);
}

#[test]
fn find_navigation_wraps_at_both_ends() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("cat dog cat".to_owned()));
    controller.update_cursor(0, 0);
    controller.set_search_query("cat".to_owned(), true, false);

    let status = controller.find_next();
    assert_eq!((status.current, status.total), (2, 2));
    let status = controller.find_next();
    assert_eq!((status.current, status.total), (1, 2));
    let status = controller.find_previous();
    assert_eq!((status.current, status.total), (2, 2));
    let status = controller.find_previous();
    assert_eq!((status.current, status.total), (1, 2));
}

#[test]
fn replace_current_is_one_undoable_edit_and_moves_to_next_match() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo foo".to_owned()));
    controller.update_cursor(0, 0);
    controller.set_search_query("foo".to_owned(), true, false);

    assert_eq!(controller.replace_current("bar"), 1);
    assert_eq!(controller.document().text(), "bar foo");
    assert_eq!(controller.selection(), 4..7);
    assert_eq!(controller.search_status().current, 1);

    assert!(controller.undo());
    assert_eq!(controller.document().text(), "foo foo");
    assert_eq!(controller.selection(), 0..3);

    assert!(controller.redo());
    assert_eq!(controller.document().text(), "bar foo");
    assert_eq!(controller.selection(), 3..3);
}

#[test]
fn replace_all_is_a_single_undoable_transaction() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo foo foo".to_owned()));
    controller.set_search_query("foo".to_owned(), true, false);

    assert_eq!(controller.replace_all("bar"), 3);
    assert_eq!(controller.document().text(), "bar bar bar");

    assert!(controller.undo());
    assert_eq!(controller.document().text(), "foo foo foo");
    assert!(controller.can_redo());
    assert!(controller.redo());
    assert_eq!(controller.document().text(), "bar bar bar");
}

#[test]
fn replace_all_does_not_repeat_matches_created_by_the_replacement() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo".to_owned()));
    controller.set_search_query("foo".to_owned(), true, false);

    assert_eq!(controller.replace_all("foofoo"), 1);
    assert_eq!(controller.document().text(), "foofoo");
    assert_eq!(controller.search_status().total, 2);

    assert!(controller.undo());
    assert_eq!(controller.document().text(), "foo");
}

#[test]
fn same_text_does_not_record_history() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("hello".to_owned()));
    assert!(!controller.on_text_edited("hello".to_owned()));
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "");
    assert!(!controller.undo());
}

#[test]
fn search_relocates_the_window_to_the_current_match() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("long.md");
    let mut text = String::new();
    for index in 0..30 {
        if index == 25 {
            text.push_str("needle\n");
        } else {
            text.push_str(&format!("line {index}\n"));
        }
    }
    fs::write(&path, &text).unwrap();

    let mut controller = EditorController::with_window_lines(5, 1);
    controller.open_path(&path).unwrap();
    assert_eq!(controller.window_start_line(), 1);

    let status = controller.set_search_query("needle".to_owned(), true, false);
    assert_eq!(status.total, 1);
    assert!(controller.window_start_line() <= 26);
    assert!(controller.window_last_line() >= 26);
    assert!(controller.window_text().contains("needle"));
    let selection = controller.selection();
    assert_eq!(selection.end - selection.start, "needle".len());
}

#[test]
fn search_matches_refresh_after_editing() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo".to_owned()));
    controller.set_search_query("foo".to_owned(), true, false);
    assert_eq!(controller.search_status().total, 1);

    assert!(controller.on_text_edited("foo foo".to_owned()));
    assert_eq!(controller.search_status().total, 2);

    controller.clear_search();
    assert_eq!(controller.search_status().total, 0);
}

#[test]
fn replace_all_handles_unicode_offsets() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("😀 a😀b 😀".to_owned()));
    controller.set_search_query("😀".to_owned(), true, false);

    assert_eq!(controller.replace_all("x"), 3);
    assert_eq!(controller.document().text(), "x axb x");
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "😀 a😀b 😀");
}

#[test]
fn replace_all_after_save_can_undo_back_to_a_clean_save_point() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("replace.md");
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo foo".to_owned()));
    controller.save_as(&target).unwrap();

    controller.set_search_query("foo".to_owned(), true, false);
    assert_eq!(controller.replace_all("bar"), 2);
    assert!(controller.is_dirty());
    assert!(controller.undo());
    assert_eq!(controller.document().text(), "foo foo");
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&target).unwrap(), b"foo foo");
}

#[test]
fn replace_all_cross_checks_with_the_standard_library() {
    // Lightweight property test: `str::replace` is the independent reference
    // for literal, case-sensitive, non-overlapping replacement.
    let texts = [
        "",
        "a",
        "aaa",
        "foo foo foo",
        "a😀b a😀b",
        "line1\nline2\nline1",
        "你好你好",
        "aba",
    ];
    let needles = ["a", "aa", "foo", "😀", "line1", "你好", "x"];
    let replacements = ["", "b", "XY", "😀😀", "$1"];

    for text in texts {
        for needle in needles {
            for replacement in replacements {
                let mut controller = EditorController::new();
                if !text.is_empty() {
                    assert!(controller.on_text_edited(text.to_owned()));
                }
                controller.set_search_query(needle.to_owned(), true, false);
                let expected = text.replace(needle, replacement);
                let count = controller.replace_all(replacement);
                assert_eq!(
                    controller.document().text(),
                    expected,
                    "{text:?} {needle:?} {replacement:?}"
                );
                if expected != text {
                    assert!(count > 0);
                    assert!(controller.undo());
                    assert_eq!(controller.document().text(), text);
                }
            }
        }
    }
}

#[test]
fn clearing_the_search_query_removes_the_stale_match_selection() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("你好世界".to_owned()));
    controller.update_cursor(0, 0);

    let status = controller.set_search_query("你好".to_owned(), true, false);
    assert_eq!((status.current, status.total), (1, 1));
    assert_eq!(controller.selection(), 0..6);

    let status = controller.set_search_query(String::new(), true, false);
    assert_eq!((status.current, status.total), (0, 0));
    assert_eq!(controller.selection(), 6..6);
    assert_eq!(controller.document().text(), "你好世界");
}

#[test]
fn opening_an_empty_search_does_not_clear_an_existing_editor_selection() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("abc".to_owned()));
    controller.update_cursor(3, 0);
    assert_eq!(controller.selection(), 0..3);

    let status = controller.set_search_query(String::new(), true, false);
    assert_eq!((status.current, status.total), (0, 0));
    assert_eq!(controller.selection(), 0..3);
}

#[test]
fn toggling_whole_word_to_zero_matches_collapses_the_stale_selection() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("concatenate".to_owned()));
    controller.update_cursor(0, 0);

    let status = controller.set_search_query("cat".to_owned(), true, false);
    assert_eq!((status.current, status.total), (1, 1));
    assert_eq!(controller.selection(), 3..6);

    let status = controller.set_search_query("cat".to_owned(), true, true);
    assert_eq!((status.current, status.total), (0, 0));
    assert_eq!(controller.selection(), 6..6);
}

#[test]
fn toggling_case_sensitivity_to_zero_matches_collapses_the_stale_selection() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("CAT".to_owned()));
    controller.update_cursor(0, 0);

    let status = controller.set_search_query("cat".to_owned(), false, false);
    assert_eq!((status.current, status.total), (1, 1));
    assert_eq!(controller.selection(), 0..3);

    let status = controller.set_search_query("cat".to_owned(), true, false);
    assert_eq!((status.current, status.total), (0, 0));
    assert_eq!(controller.selection(), 3..3);
}

#[test]
fn zero_match_query_preserves_an_unrelated_editor_selection() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("cat dog".to_owned()));
    controller.update_cursor(0, 0);
    controller.set_search_query("cat".to_owned(), true, false);
    assert_eq!(controller.selection(), 0..3);

    controller.update_cursor(6, 4);
    assert_eq!(controller.selection(), 4..6);

    let status = controller.set_search_query("zzz".to_owned(), true, false);
    assert_eq!((status.current, status.total), (0, 0));
    assert_eq!(controller.selection(), 4..6);
}

#[test]
fn clearing_query_preserves_an_unrelated_editor_selection() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("cat dog".to_owned()));
    controller.update_cursor(0, 0);
    controller.set_search_query("cat".to_owned(), true, false);
    assert_eq!(controller.selection(), 0..3);

    controller.update_cursor(6, 4);
    assert_eq!(controller.selection(), 4..6);

    let status = controller.set_search_query(String::new(), true, false);
    assert_eq!((status.current, status.total), (0, 0));
    assert_eq!(controller.selection(), 4..6);
}

#[test]
fn selected_text_is_available_as_a_search_seed() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("你好世界".to_owned()));

    controller.update_cursor(6, 0);
    assert_eq!(controller.selected_text(), Some("你好"));

    controller.update_cursor(6, 6);
    assert_eq!(controller.selected_text(), None);
}

#[test]
fn search_seeded_from_a_selection_keeps_that_occurrence_current() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo foo".to_owned()));
    controller.update_cursor(7, 4);
    assert_eq!(controller.selected_text(), Some("foo"));

    let status = controller.set_search_query("foo".to_owned(), true, false);
    assert_eq!((status.current, status.total), (2, 2));
    assert_eq!(controller.selection(), 4..7);
}

#[test]
fn prefill_search_keeps_a_matching_selection_unchanged() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("foo foo".to_owned()));

    // Backward selection of the second match: cursor at the start, anchor at
    // the end. Opening find must not rewrite it to a forward selection.
    controller.update_cursor(4, 7);
    let status = controller.set_search_query("foo".to_owned(), true, false);
    assert_eq!((status.current, status.total), (2, 2));
    assert_eq!(controller.selection(), 4..7);
    assert_eq!((controller.cursor(), controller.anchor()), (4, 7));
}

#[test]
fn undo_and_redo_report_the_applied_edit_for_incremental_rendering() {
    let mut controller = EditorController::new();
    assert!(controller.replace_source_range(0..0, "abc", 3, 3));

    let undo = controller.undo_applied().unwrap();
    assert_eq!(undo.range, 0..3);
    assert!(undo.replacement.is_empty());
    assert_eq!(controller.document().text(), "");
    assert_eq!(controller.selection(), 0..0);

    let redo = controller.redo_applied().unwrap();
    assert_eq!(redo.range, 0..0);
    assert_eq!(redo.replacement, "abc");
    assert_eq!(controller.document().text(), "abc");
    assert_eq!(controller.selection(), 3..3);
}
