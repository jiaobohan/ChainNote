use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::ViewMode;
use chainnote::app::file_service::SaveError;
use chainnote::app::tab_manager::{CloseScope, CloseStep, SaveAsError, TabManager, TabViewState};

fn temp_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

fn type_text(manager: &mut TabManager, text: &str) {
    let cursor = text.len();
    manager.on_full_text_edited_with_cursor(text.to_owned(), cursor, cursor);
}

#[test]
fn missing_folder_note_stays_virtual_when_saved_without_content() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir_all(&folder).unwrap();
    let note = folder.join(".notes.md");
    let mut manager = TabManager::new();
    let id = manager
        .open_node_in_new_tab(&note, true)
        .expect("virtual folder note");
    assert_eq!(manager.active_id(), id);
    assert_eq!(manager.path(), Some(note.as_path()));
    assert_eq!(manager.document().text(), "");
    assert!(!manager.is_dirty());
    assert!(!note.exists(), "opening must not create the note");
    assert!(manager.recent_files().is_empty());

    manager.save_active().unwrap();
    assert!(!note.exists(), "saving empty text must not create the note");
    assert!(!manager.is_dirty());
    assert_eq!(manager.path(), Some(note.as_path()));
    assert!(manager.recent_files().is_empty());

    type_text(&mut manager, "content\n");
    manager.save_active().unwrap();
    assert_eq!(fs::read(&note).unwrap(), b"content\n");
    assert_eq!(manager.recent_files(), std::slice::from_ref(&note));
}

#[test]
fn missing_regular_files_are_not_opened_as_virtual_documents() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing.md");
    let mut manager = TabManager::new();
    assert!(manager.open_node_in_new_tab(&missing, false).is_err());
    assert_eq!(manager.tab_count(), 1);
    assert!(manager.path().is_none());
    assert!(!missing.exists());
}

#[test]
fn invalid_utf8_is_never_treated_as_a_missing_folder_note() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir_all(&folder).unwrap();
    let note = folder.join(".notes.md");
    fs::write(&note, [0x00, 0xFF, 0xFE, 0xFD]).unwrap();
    let mut manager = TabManager::new();
    assert!(manager.open_node_in_new_tab(&note, true).is_err());
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(fs::read(&note).unwrap(), [0x00, 0xFF, 0xFE, 0xFD]);
}

#[test]
fn save_active_reports_external_change_and_force_overwrites() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&path).unwrap();
    type_text(&mut manager, "local\n");

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert!(matches!(
        manager.save_active(),
        Err(SaveError::ExternalChange { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), b"external\n");
    assert!(manager.active().is_dirty());

    manager.save_active_force().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"local\n");
    assert!(!manager.active().is_dirty());
}

#[test]
fn close_save_reports_external_change_and_force_finishes_the_flow() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut manager = TabManager::new();
    let id = manager.open_in_new_tab(&path).unwrap();
    type_text(&mut manager, "local\n");

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Prompt(id)
    );
    assert_eq!(manager.close_save(), CloseStep::ExternalChange(id));
    assert!(manager.is_closing());
    // The opened file replaced the initial Untitled tab, so closing it is
    // also the last-tab/window-close case.
    assert_eq!(
        manager.close_save_force(),
        CloseStep::Done(CloseScope::Window)
    );
    assert_eq!(fs::read(&path).unwrap(), b"local\n");
    assert!(manager.tab_by_id(id).is_none());
}

#[test]
fn close_save_as_to_the_same_changed_path_keeps_the_conflict_step() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut manager = TabManager::new();
    let id = manager.open_in_new_tab(&path).unwrap();
    type_text(&mut manager, "local\n");

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Prompt(id)
    );
    // Save As may resolve to the same path; it must still go through the
    // overwrite confirmation instead of aborting the close flow.
    assert_eq!(manager.close_save_as(&path), CloseStep::ExternalChange(id));
    assert!(manager.is_closing());
    assert_eq!(
        manager.close_save_force(),
        CloseStep::Done(CloseScope::Window)
    );
    assert_eq!(fs::read(&path).unwrap(), b"local\n");
}

#[test]
fn tabs_keep_independent_documents_history_and_mode() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "alpha\n");
    let b = temp_file(&directory, "b.md", "bravo\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    assert_ne!(a_id, b_id);
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), b_id);

    type_text(&mut manager, "bravo edited\n");
    assert!(manager.active().is_dirty());
    assert!(manager.active().can_undo());

    assert!(manager.activate_id(a_id));
    assert_eq!(manager.active().document().text(), "alpha\n");
    assert!(!manager.active().is_dirty());
    assert!(!manager.active().can_undo());

    type_text(&mut manager, "alpha edited\n");
    manager.active_mut().set_view_mode(ViewMode::Source);
    assert!(manager.active().can_undo());
    assert!(manager.active_mut().undo());
    assert_eq!(manager.active().document().text(), "alpha\n");
    assert!(!manager.active().is_dirty());

    assert!(manager.activate_id(b_id));
    assert_eq!(manager.active().document().text(), "bravo edited\n");
    assert!(manager.active().is_dirty());
    assert_eq!(manager.active().view_mode(), ViewMode::Wysiwyg);
}

#[test]
fn duplicate_paths_activate_the_existing_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let mut manager = TabManager::new();
    let first = manager.open_in_new_tab(&a).unwrap();
    manager.new_tab();
    assert_eq!(manager.tab_count(), 2);
    let second = manager.open_in_new_tab(&a).unwrap();
    assert_eq!(first, second);
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), first);

    let report = manager.open_paths(&[a.clone(), a.clone()]);
    assert_eq!(report.opened, [first]);
    assert_eq!(manager.tab_count(), 2);
}

#[test]
fn command_line_paths_open_in_order_and_skip_missing() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let missing = directory.path().join("missing.md");
    let mut manager = TabManager::new();
    let report = manager.open_paths(&[missing.clone(), a.clone(), b.clone()]);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.opened.len(), 2);
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active().path(), Some(a.as_path()));
    assert_eq!(manager.tabs()[0].controller().path(), Some(a.as_path()));
    assert_eq!(manager.tabs()[1].controller().path(), Some(b.as_path()));
}

#[test]
fn close_single_tab_honors_cancel_discard_and_save() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "original\n");
    let mut manager = TabManager::new();
    manager.new_tab();
    let id = manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "changed\n");

    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Prompt(id)
    );
    assert_eq!(manager.close_cancel(), CloseStep::Cancelled);
    assert_eq!(manager.tab_count(), 3);
    assert!(manager.active().is_dirty());

    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Prompt(id)
    );
    assert_eq!(
        manager.close_discard(),
        CloseStep::Done(CloseScope::Tab(id))
    );
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active().document().text(), "");
    assert_eq!(fs::read_to_string(&a).unwrap(), "original\n");

    let b = temp_file(&directory, "b.md", "b\n");
    let id = manager.open_in_new_tab(&b).unwrap();
    type_text(&mut manager, "saved\n");
    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Prompt(id)
    );
    assert_eq!(manager.close_save(), CloseStep::Done(CloseScope::Tab(id)));
    assert_eq!(fs::read_to_string(&b).unwrap(), "saved\n");
}

#[test]
fn close_last_tab_reports_window_scope() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let mut manager = TabManager::new();
    let id = manager.open_in_new_tab(&a).unwrap();
    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Done(CloseScope::Window)
    );
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active().document().text(), "");
}

#[test]
fn window_close_prompts_each_dirty_tab_and_keeps_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "a changed\n");
    let b_id = manager.open_in_new_tab(&b).unwrap();
    type_text(&mut manager, "b changed\n");

    assert_eq!(
        manager.begin_close(CloseScope::Window),
        CloseStep::Prompt(a_id)
    );
    assert_eq!(manager.close_save(), CloseStep::Prompt(b_id));
    assert_eq!(manager.close_discard(), CloseStep::Done(CloseScope::Window));
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(fs::read_to_string(&a).unwrap(), "a changed\n");
    assert_eq!(fs::read_to_string(&b).unwrap(), "b\n");
}

#[test]
fn close_window_cancel_and_save_failure_abort_the_whole_flow() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "a changed\n");
    let b_id = manager.open_in_new_tab(&b).unwrap();
    type_text(&mut manager, "b changed\n");

    assert_eq!(
        manager.begin_close(CloseScope::Window),
        CloseStep::Prompt(a_id)
    );
    assert_eq!(manager.close_discard(), CloseStep::Prompt(b_id));
    assert_eq!(manager.close_cancel(), CloseStep::Cancelled);
    assert!(!manager.is_closing());
    assert_eq!(manager.tab_count(), 2);

    // Save failure keeps the window open and the tab dirty.
    let mut permissions = fs::metadata(&a).unwrap().permissions();
    let original = permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&a, permissions).unwrap();
    assert_eq!(
        manager.begin_close(CloseScope::Window),
        CloseStep::Prompt(a_id)
    );
    assert_eq!(manager.close_save(), CloseStep::SaveFailed);
    assert!(!manager.is_closing());
    assert!(manager.tabs()[0].controller().is_dirty());
    fs::set_permissions(&a, original).unwrap();
    assert_eq!(manager.tab_count(), 2);
}

#[test]
fn save_as_rejects_paths_open_in_another_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    assert!(manager.activate_id(a_id));

    assert!(matches!(
        manager.save_active_as(&b),
        Err(SaveAsError::Conflict(_))
    ));
    assert_eq!(manager.active_id(), a_id);
    assert_eq!(manager.tabs()[1].id(), b_id);
}

#[test]
fn close_save_as_for_untitled_then_remove_tab() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("draft.md");
    let mut manager = TabManager::new();
    let id = manager.new_tab();
    type_text(&mut manager, "draft\n");
    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Prompt(id)
    );
    assert_eq!(manager.close_save(), CloseStep::NeedsSaveAs(id));
    assert_eq!(
        manager.close_save_as(&target),
        CloseStep::Done(CloseScope::Tab(id))
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "draft\n");
}

#[test]
fn close_save_as_conflict_aborts_and_keeps_both_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let untitled = manager.new_tab();
    type_text(&mut manager, "draft\n");
    assert_eq!(
        manager.begin_close(CloseScope::Tab(untitled)),
        CloseStep::Prompt(untitled)
    );
    assert_eq!(manager.close_save(), CloseStep::NeedsSaveAs(untitled));
    assert_eq!(manager.close_save_as(&a), CloseStep::Conflict(a.clone()));
    assert!(!manager.is_closing());
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.tabs()[0].id(), a_id);
}

#[test]
fn view_state_is_stored_per_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    manager.update_active_view(TabViewState {
        editor_scroll: -120.0,
        wysiwyg_scroll: -80.0,
        outline_visible: true,
    });
    let a_id = manager.active_id();
    manager.open_in_new_tab(&b).unwrap();
    let b_view = manager.active_view();
    assert_eq!(b_view, TabViewState::default());

    assert!(manager.activate_id(a_id));
    let a_view = manager.active_view();
    assert_eq!(a_view.editor_scroll, -120.0);
    assert!(a_view.outline_visible);

    manager.update_active_view(TabViewState {
        editor_scroll: f32::NAN,
        ..TabViewState::default()
    });
    let sanitized = manager.active_view();
    assert_eq!(sanitized.editor_scroll, 0.0);
}

#[test]
fn recent_files_record_and_limit() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = TabManager::new();
    for index in 0..12 {
        let path = temp_file(&directory, &format!("note-{index}.md"), "x");
        manager.open_in_new_tab(&path).unwrap();
    }
    assert_eq!(manager.recent_files().len(), 10);
    assert_eq!(manager.recent_files()[0].file_name().unwrap(), "note-11.md");
    let missing = directory.path().join("gone.md");
    manager.remove_recent(&missing);
    assert_eq!(manager.recent_files().len(), 10);
}

#[test]
fn missing_recent_files_are_removed_and_returned() {
    let directory = tempfile::tempdir().unwrap();
    let existing = temp_file(&directory, "exists.md", "x");
    let missing = directory.path().join("missing.md");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&existing).unwrap();
    let _ = manager.open_in_new_tab(&missing);
    // Manually add the missing path as if loaded from a session.
    let dto = chainnote::app::session::SessionDto {
        recent_files: vec![
            missing.to_string_lossy().into_owned(),
            existing.to_string_lossy().into_owned(),
        ],
        ..Default::default()
    };
    manager.set_recent_files(chainnote::app::session::recent_files_from(&dto));
    let removed = manager.remove_missing_recent();
    assert_eq!(removed, vec![missing]);
    assert_eq!(manager.recent_files(), std::slice::from_ref(&existing));
}

#[test]
fn recent_folders_record_newest_first_with_limit() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = TabManager::new();
    let folders: Vec<PathBuf> = (0..12)
        .map(|index| {
            let path = directory.path().join(format!("folder-{index}"));
            fs::create_dir(&path).unwrap();
            path
        })
        .collect();
    for folder in &folders {
        manager.record_recent_folder(folder);
    }
    assert_eq!(manager.recent_folders().len(), 10);
    assert_eq!(manager.recent_folders()[0], folders[11]);
    assert_eq!(manager.recent_folders()[9], folders[2]);

    manager.record_recent_folder(&folders[5]);
    assert_eq!(manager.recent_folders()[0], folders[5]);
    assert_eq!(manager.recent_folders().len(), 10);
}

#[test]
fn missing_recent_folders_are_removed_and_returned() {
    let directory = tempfile::tempdir().unwrap();
    let existing = directory.path().join("notes");
    fs::create_dir(&existing).unwrap();
    let missing = directory.path().join("gone");
    let file = temp_file(&directory, "file.md", "x");
    let dto = chainnote::app::session::SessionDto {
        recent_folders: vec![
            missing.to_string_lossy().into_owned(),
            existing.to_string_lossy().into_owned(),
            file.to_string_lossy().into_owned(),
        ],
        ..Default::default()
    };
    let mut manager = TabManager::new();
    manager.set_recent_folders(chainnote::app::session::recent_folders_from(&dto));
    let removed = manager.remove_missing_recent_folders();
    assert_eq!(removed, [missing, file]);
    assert_eq!(manager.recent_folders(), std::slice::from_ref(&existing));
}

#[test]
fn first_open_replaces_only_the_initial_untitled_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let mut manager = TabManager::new();
    let initial_id = manager.active_id();
    let opened = manager.open_in_new_tab(&a).unwrap();
    assert_ne!(opened, initial_id);
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_id(), opened);
}

#[test]
fn opening_a_document_keeps_the_dirty_active_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "unsaved a\n");

    let b_id = manager.open_in_new_tab(&b).unwrap();
    assert_ne!(a_id, b_id);
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), b_id);
    assert_eq!(manager.active().document().text(), "b\n");

    let a_tab = manager.tab_by_id(a_id).expect("dirty tab stays open");
    assert_eq!(a_tab.controller().document().text(), "unsaved a\n");
    assert!(a_tab.controller().is_dirty());
}

#[test]
fn manager_without_tabs_always_has_an_untitled_tab() {
    let manager = TabManager::from_restored(Vec::new(), 99, Default::default(), true);
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_index(), 0);
    assert_eq!(manager.active().document().text(), "");
}

#[test]
fn close_discard_does_not_touch_other_tabs_history() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "a changed\n");
    let b_id = manager.open_in_new_tab(&b).unwrap();
    type_text(&mut manager, "b changed\n");

    assert_eq!(
        manager.begin_close(CloseScope::Tab(a_id)),
        CloseStep::Prompt(a_id)
    );
    assert_eq!(
        manager.close_discard(),
        CloseStep::Done(CloseScope::Tab(a_id))
    );
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_id(), b_id);
    assert!(manager.active().is_dirty());
    assert!(manager.active().can_undo());
}

#[test]
fn paths_are_compared_through_the_platform_key() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    let mut equivalent = a.clone();
    if cfg!(target_os = "windows") {
        equivalent = PathBuf::from(a.to_string_lossy().to_uppercase());
        assert!(equivalent.is_file() || cfg!(not(target_os = "windows")));
    }
    let found = manager.find_tab_by_path(&equivalent);
    if cfg!(target_os = "windows") {
        assert!(found.is_some());
    }
    let _ = Path::new("unused");
}

#[test]
fn move_tab_reorders_tabs_and_preserves_active_document() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    assert_eq!(manager.active_id(), c_id);

    assert!(manager.move_tab(0, 2));
    assert_eq!(
        manager
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect::<Vec<_>>(),
        [b_id, c_id, a_id]
    );
    assert_eq!(manager.active_id(), c_id);
    assert_eq!(manager.active().document().text(), "c\n");

    assert!(manager.activate_id(a_id));
    assert!(manager.move_tab(2, 0));
    assert_eq!(manager.active_id(), a_id);
    assert_eq!(manager.active().document().text(), "a\n");
    assert_eq!(manager.active_index(), 0);

    assert!(!manager.move_tab(1, 1));
    assert!(!manager.move_tab(0, 3));
}
