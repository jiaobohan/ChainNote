use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::{
    ActionDecision, EditorController, ExternalChange, PendingAction, ReloadOutcome, UnsavedChoice,
    UnsavedResolution, ViewMode,
};
use chainnote::app::file_service::SaveError;
use chainnote::app::i18n;
use chainnote::core::document::LineEnding;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join(name)
}

fn controller_with_text(
    text: &str,
    window_lines: usize,
    overlap_lines: usize,
) -> (tempfile::TempDir, EditorController) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sample.md");
    fs::write(&path, text).unwrap();
    let mut controller = EditorController::with_window_lines(window_lines, overlap_lines);
    controller.open_path(&path).unwrap();
    (directory, controller)
}

struct ReadOnlyGuard {
    path: PathBuf,
    original_permissions: fs::Permissions,
}

impl ReadOnlyGuard {
    fn new(path: &Path) -> Self {
        let original_permissions = fs::metadata(path).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
        Self {
            path: path.to_path_buf(),
            original_permissions,
        }
    }
}

impl Drop for ReadOnlyGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.original_permissions.clone());
    }
}

#[test]
fn new_controller_is_untitled_and_clean() {
    let controller = EditorController::new();
    assert_eq!(
        controller.title(),
        format!("{} — ChainNote", i18n::tr("Untitled"))
    );
    assert_eq!(controller.tab_title(), i18n::tr("Untitled"));
    assert_eq!(controller.window_text(), "");
    assert!(!controller.is_dirty());

    let status = controller.status();
    assert_eq!(status.path_label, i18n::tr("Untitled"));
    assert_eq!((status.line, status.column), (1, 1));
    assert_eq!(status.selection_chars, 0);
    assert_eq!(status.char_count, 0);
    assert_eq!(status.encoding, "UTF-8");
    assert_eq!(status.line_ending, "LF");
    assert!(!status.dirty);
}

#[test]
fn editing_marks_dirty_and_same_text_does_not_bump_revision() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("hello 世界".to_owned()));
    assert!(controller.is_dirty());
    assert_eq!(controller.status().char_count, 8);
    assert_eq!(
        controller.title(),
        format!("* {} — ChainNote", i18n::tr("Untitled"))
    );
    // The tab strip renders dirty as a dot, so its label never carries `* `.
    assert_eq!(controller.tab_title(), i18n::tr("Untitled"));

    let revision = controller.document().revision();
    assert!(!controller.on_text_edited("hello 世界".to_owned()));
    assert_eq!(controller.document().revision(), revision);
}

#[test]
fn untitled_save_requires_a_path_then_save_as_clears_dirty() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("note.md");
    let mut controller = EditorController::new();
    controller.on_text_edited("hello\n".to_owned());

    assert!(matches!(controller.save(), Err(SaveError::NoPath)));
    assert!(controller.is_dirty());

    controller.save_as(&target).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"hello\n");
    assert!(!controller.is_dirty());
    assert_eq!(controller.path(), Some(target.as_path()));
    assert_eq!(controller.title(), "note — ChainNote");
    assert_eq!(controller.tab_title(), "note");
    assert_eq!(controller.status().path_label, target.display().to_string());
}

#[test]
fn save_failure_keeps_document_dirty_and_path_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("missing").join("note.md");
    let mut controller = EditorController::new();
    controller.on_text_edited("draft".to_owned());

    let error = controller.save_as(&target).unwrap_err();
    assert!(matches!(error, SaveError::File(_)));
    assert!(controller.is_dirty());
    assert_eq!(controller.path(), None);
    assert!(controller.error_message().is_some());
    assert_eq!(controller.document().text(), "draft");
}

#[test]
fn external_edit_is_detected_and_clean_reload_preserves_view() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.update_cursor(4, 4);
    controller.set_view_mode(ViewMode::Source);
    controller.set_read_only(true);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "one changed\nthree\n").unwrap();
    assert_eq!(
        controller.check_external_change(),
        Some(ExternalChange::Modified)
    );
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Reloaded
    );
    assert_eq!(controller.document().text(), "one changed\nthree\n");
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(controller.is_read_only());
    assert!(!controller.is_dirty());
    assert_eq!(controller.check_external_change(), None);
    assert!(controller.cursor() <= controller.document().text().len());
}

#[test]
fn save_refuses_to_overwrite_external_change_until_forced() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, "disk\n").unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    let error = controller.save().unwrap_err();
    assert!(matches!(error, SaveError::ExternalChange { .. }));
    assert_eq!(fs::read(&path).unwrap(), b"external\n");
    assert!(controller.is_dirty());

    controller.save_force().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"local\n");
    assert!(!controller.is_dirty());
    assert_eq!(controller.check_external_change(), None);
}

#[test]
fn clean_save_does_not_overwrite_an_external_edit() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, "disk\n").unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert!(!controller.is_dirty());

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert!(matches!(
        controller.save(),
        Err(SaveError::ExternalChange { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), b"external\n");
    assert!(!controller.is_dirty());
}

#[test]
fn keeping_local_changes_suppresses_repeated_prompts_but_still_guards_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, "disk\n").unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert_eq!(
        controller.check_external_change(),
        Some(ExternalChange::Modified)
    );
    controller.keep_local_changes();
    assert_eq!(controller.check_external_change(), None);
    assert!(matches!(
        controller.save(),
        Err(SaveError::ExternalChange { .. })
    ));
}

#[test]
fn missing_file_is_reported_and_force_save_recreates_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, "disk\n").unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);
    fs::remove_file(&path).unwrap();

    assert_eq!(
        controller.check_external_change(),
        Some(ExternalChange::Missing)
    );
    assert!(matches!(
        controller.save(),
        Err(SaveError::ExternalChange { .. })
    ));
    assert!(!path.exists());

    controller.save_force().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"local\n");
    assert_eq!(controller.check_external_change(), None);
}

#[test]
fn virtual_note_created_externally_conflicts_with_the_first_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("folder-note.md");
    let mut controller = EditorController::new();
    controller.open_empty_at(path.clone());
    assert!(!path.exists());

    fs::write(&path, "created elsewhere\n").unwrap();
    assert_eq!(
        controller.check_external_change(),
        Some(ExternalChange::Modified)
    );
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);
    assert!(matches!(
        controller.save(),
        Err(SaveError::ExternalChange { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), b"created elsewhere\n");
}

#[test]
fn open_preserves_line_endings_and_bom_metadata() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("crlf.md")).unwrap();
    assert_eq!(controller.document().line_ending(), LineEnding::Crlf);
    assert!(!controller.is_dirty());
    assert_eq!(controller.status().line_ending, "CRLF");
    assert_eq!(controller.window_text(), "first line\nsecond line\n");

    controller.open_path(&fixture("bom.md")).unwrap();
    assert!(controller.has_bom());
    assert_eq!(controller.document().text(), "bom line one\nbom line two\n");
}

#[test]
fn mixed_line_endings_are_labeled_for_the_status_bar() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("mixed-endings.md")).unwrap();
    assert!(controller.mixed_line_endings());
    assert_eq!(controller.status().line_ending, "Mixed→LF");
}

#[test]
fn open_error_keeps_current_document_and_window_unchanged() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("lf.md")).unwrap();
    controller.on_text_edited("local edit\n".to_owned());
    let before_text = controller.document().text().to_owned();
    let before_window = controller.window_text().to_owned();
    let before_revision = controller.document().revision();
    let before_path = controller.path().map(Path::to_path_buf);

    let error = controller
        .open_path(&fixture("invalid-utf8.bin"))
        .unwrap_err();
    assert!(matches!(
        error,
        chainnote::app::file_service::FileError::InvalidUtf8 { .. }
    ));
    assert_eq!(controller.document().text(), before_text);
    assert_eq!(controller.window_text(), before_window);
    assert_eq!(controller.document().revision(), before_revision);
    assert_eq!(controller.path().map(Path::to_path_buf), before_path);
    assert!(controller.is_dirty());
    assert!(controller.error_message().is_some());
}

#[test]
fn missing_file_error_keeps_current_document() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("lf.md")).unwrap();
    let before = controller.document().text().to_owned();
    let before_path = controller.path().map(Path::to_path_buf);

    let missing = fixture("does-not-exist.md");
    assert!(controller.open_path(&missing).is_err());
    assert_eq!(controller.document().text(), before);
    assert_eq!(controller.path().map(Path::to_path_buf), before_path);
    assert!(controller.error_message().is_some());
    controller.dismiss_error();
    assert!(controller.error_message().is_none());
}

#[test]
fn pasted_crlf_is_normalized_to_internal_lf() {
    let mut controller = EditorController::new();
    assert!(controller.on_text_edited("a\r\nb\rc\n".to_owned()));
    assert_eq!(controller.document().text(), "a\nb\nc\n");
    assert_eq!(controller.document().line_ending(), LineEnding::Lf);
    assert_eq!(controller.window_text(), "a\nb\nc\n");
    assert_eq!(controller.line_count(), 4);
}

#[test]
fn cursor_and_selection_status_use_unicode_scalars() {
    let mut controller = EditorController::new();
    controller.on_text_edited("a😀é\n你好\n".to_owned());

    controller.update_cursor(5, 0);
    let status = controller.status();
    assert_eq!((status.line, status.column), (1, 3));
    assert_eq!(status.selection_chars, 2);
    assert_eq!(controller.selection(), 0..5);

    controller.update_cursor(15, 5);
    let status = controller.status();
    assert_eq!((status.line, status.column), (3, 1));
    assert_eq!(status.selection_chars, 5);

    controller.update_cursor(999, 999);
    assert_eq!(controller.cursor(), 15);
    assert_eq!(controller.anchor(), 15);
}

#[test]
fn window_edit_is_mapped_back_without_loss_or_duplication() {
    let (_directory, mut controller) = controller_with_text("a\nb\nc\nd", 2, 0);
    assert_eq!(controller.window_text(), "a\nb");

    assert!(controller.on_text_edited("a\nB\nb".to_owned()));
    assert_eq!(controller.document().text(), "a\nB\nb\nc\nd");
    assert_eq!(controller.window_start_line(), 1);
    assert_eq!(controller.window_line_count(), 3);
    assert_eq!(controller.window_text(), "a\nB\nb");
}

#[test]
fn oversized_window_is_recentred_around_the_cursor() {
    let (_directory, mut controller) = controller_with_text(
        "a
b
c
d", 2, 0,
    );
    controller.update_cursor(0, 0);
    assert!(
        controller.on_text_edited(
            "a
1
2
3
b"
            .to_owned()
        )
    );
    assert_eq!(controller.window_line_count(), 5);
    assert!(controller.rebalance_window());
    assert_eq!(controller.window_line_count(), 2);
    assert!(controller.window_start_line() <= controller.line_col().line);
    assert!(controller.window_last_line() >= controller.line_col().line);
    assert!(!controller.rebalance_window());
}

#[test]
fn rebalance_does_not_discard_a_selection() {
    let (_directory, mut controller) = controller_with_text(
        "a
b
c
d", 2, 0,
    );
    controller.update_cursor(1, 0);
    assert!(
        controller.on_text_edited(
            "a
1
2
3
b"
            .to_owned()
        )
    );
    assert!(!controller.rebalance_window());
    assert_eq!(controller.selection().start, 0);
}

#[test]
fn window_navigation_uses_overlap_and_stops_at_edges() {
    let (_directory, mut controller) = controller_with_text("0\n1\n2\n3\n4\n5\n", 2, 1);

    assert_eq!(controller.window_start_line(), 1);
    assert_eq!(controller.window_text(), "0\n1");
    assert!(controller.can_next_window());
    assert!(controller.next_window());
    assert_eq!(controller.window_start_line(), 2);
    assert_eq!(controller.window_text(), "1\n2");
    assert!(controller.previous_window());
    assert_eq!(controller.window_start_line(), 1);

    while controller.next_window() {}
    assert_eq!(controller.window_last_line(), controller.line_count());
    assert!(!controller.can_next_window());
    assert!(!controller.next_window());
}

#[test]
fn window_swap_keeps_a_cursor_that_is_inside_the_overlap() {
    let (_directory, mut controller) = controller_with_text(
        "0
1
2
3", 2, 1,
    );
    controller.update_cursor(2, 2);
    assert!(controller.next_window());
    assert_eq!(controller.window_start_line(), 2);
    assert_eq!(controller.cursor(), 2);
    assert!(controller.selection().is_empty());

    assert!(controller.previous_window());
    assert_eq!(controller.window_start_line(), 1);
    assert_eq!(controller.cursor(), 2);
}

#[test]
fn window_local_and_global_offsets_clamp() {
    let (_directory, controller) = controller_with_text("alpha\nβeta", 1, 0);
    assert_eq!(controller.window_text(), "alpha");

    assert_eq!(controller.window_local_to_global(0), 0);
    assert_eq!(controller.window_local_to_global(5), 5);
    assert_eq!(controller.window_local_to_global(999), 5);
    assert_eq!(controller.global_to_window_local(3), 3);
    assert_eq!(controller.global_to_window_local(999), 5);
}

#[test]
fn unsaved_new_open_and_close_decisions() {
    let mut controller = EditorController::new();
    assert_eq!(
        controller.request_action(PendingAction::New),
        ActionDecision::Proceed
    );

    controller.on_text_edited("draft".to_owned());
    assert_eq!(
        controller.request_action(PendingAction::New),
        ActionDecision::NeedsDecision
    );
    assert_eq!(controller.pending_action(), Some(PendingAction::New));
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Cancel),
        UnsavedResolution::Cancelled
    );
    assert_eq!(controller.pending_action(), None);
    assert!(controller.is_dirty());

    assert_eq!(
        controller.request_action(PendingAction::Open),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Discard),
        UnsavedResolution::Continue(PendingAction::Open)
    );
    assert_eq!(controller.pending_action(), None);
    assert!(controller.is_dirty());
}

#[test]
fn unsaved_save_continues_after_success_and_stops_after_failure() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("note.md");
    let mut controller = EditorController::new();
    controller.on_text_edited("first".to_owned());
    controller.save_as(&target).unwrap();

    controller.on_text_edited("second".to_owned());
    assert_eq!(
        controller.request_action(PendingAction::Close),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Save),
        UnsavedResolution::Continue(PendingAction::Close)
    );
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&target).unwrap(), b"second");

    controller.on_text_edited("third".to_owned());
    let _guard = ReadOnlyGuard::new(&target);
    assert_eq!(
        controller.request_action(PendingAction::Close),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Save),
        UnsavedResolution::SaveFailed
    );
    assert!(controller.is_dirty());
    assert_eq!(controller.pending_action(), Some(PendingAction::Close));
    assert_eq!(controller.path(), Some(target.as_path()));
    assert!(controller.error_message().is_some());
}

#[test]
fn save_needs_save_as_when_document_has_no_path() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("new.md");
    let mut controller = EditorController::new();
    controller.on_text_edited("draft".to_owned());
    assert_eq!(
        controller.request_action(PendingAction::Close),
        ActionDecision::NeedsDecision
    );
    assert_eq!(
        controller.resolve_unsaved(UnsavedChoice::Save),
        UnsavedResolution::NeedsSaveAs
    );
    assert_eq!(controller.pending_action(), Some(PendingAction::Close));
    assert!(controller.is_dirty());

    controller.save_as(&target).unwrap();
    assert_eq!(controller.take_pending_action(), Some(PendingAction::Close));
    assert_eq!(controller.pending_action(), None);
}

#[test]
fn new_document_resets_view_and_clears_errors() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("lf.md")).unwrap();
    controller.on_text_edited("changed".to_owned());
    controller.update_cursor(3, 3);
    controller.new_document();

    assert_eq!(controller.document().text(), "");
    assert_eq!(controller.window_text(), "");
    assert_eq!(controller.cursor(), 0);
    assert_eq!(controller.anchor(), 0);
    assert!(!controller.is_dirty());
    assert!(controller.error_message().is_none());
    assert_eq!(
        controller.title(),
        format!("{} — ChainNote", i18n::tr("Untitled"))
    );
}
