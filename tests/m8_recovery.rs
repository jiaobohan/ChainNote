use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chainnote::app::recovery::{self, RECOVERY_MAX_AGE_MS, RECOVERY_PREFIX, RecoverySnapshot};
use chainnote::app::tab_manager::TabManager;

fn temp_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

fn type_text(manager: &mut TabManager, text: &str, cursor: usize, anchor: usize) {
    manager.on_full_text_edited_with_cursor(text.to_owned(), cursor, anchor);
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn dirty_tabs_write_snapshots_and_clean_tabs_do_not() {
    let directory = tempfile::tempdir().unwrap();
    let recovery_dir = directory.path().join("recovery");
    let a = temp_file(&directory, "a.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    recovery::save_for_tab_in(&recovery_dir, &manager.tabs()[0]).unwrap();
    assert!(
        !recovery_dir
            .join(format!(
                "{RECOVERY_PREFIX}{}.json",
                manager.active_id().value()
            ))
            .exists()
    );

    type_text(&mut manager, "unsaved\n", 8, 8);
    recovery::save_for_tab_in(&recovery_dir, &manager.tabs()[0]).unwrap();
    let entries = recovery::scan_in(&recovery_dir, now_ms(), RECOVERY_MAX_AGE_MS).unwrap();
    assert_eq!(entries.len(), 1);
    let snapshot = &entries[0].snapshot;
    assert_eq!(snapshot.text, "unsaved\n");
    assert_eq!(snapshot.path.as_deref(), a.to_str());
    assert_eq!(snapshot.cursor, 8);
    assert_eq!(snapshot.view_mode, "wysiwyg");
    assert!(!entries[0].disk_conflict);
}

#[test]
fn restore_opens_a_dirty_tab_and_removes_the_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let recovery_dir = directory.path().join("recovery");
    let a = temp_file(&directory, "a.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "recovered\ntext", 9, 9);
    recovery::save_for_tab_in(&recovery_dir, &manager.tabs()[0]).unwrap();
    let entries = recovery::scan_in(&recovery_dir, now_ms(), RECOVERY_MAX_AGE_MS).unwrap();
    let stored = entries[0].clone();

    let mut restored = TabManager::new();
    let tab_id = recovery::restore_into(&mut restored, &stored).unwrap();
    assert_eq!(restored.active_id().value(), tab_id);
    assert!(restored.active().is_dirty());
    assert_eq!(restored.active().document().text(), "recovered\ntext");
    assert_eq!(restored.active().path(), Some(a.as_path()));
    assert_eq!(restored.active().cursor(), 9);
    assert!(!stored.file.exists());
}

#[test]
fn restoring_a_draft_for_an_open_path_replaces_that_tab() {
    let directory = tempfile::tempdir().unwrap();
    let recovery_dir = directory.path().join("recovery");
    let a = temp_file(&directory, "a.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "draft\n", 6, 6);
    recovery::save_for_tab_in(&recovery_dir, &manager.tabs()[0]).unwrap();
    let entries = recovery::scan_in(&recovery_dir, now_ms(), RECOVERY_MAX_AGE_MS).unwrap();
    let stored = entries[0].clone();

    let mut restored = TabManager::new();
    restored.open_in_new_tab(&a).unwrap();
    let before = restored.tab_count();
    recovery::restore_into(&mut restored, &stored).unwrap();
    assert_eq!(restored.tab_count(), before);
    assert_eq!(restored.active().document().text(), "draft\n");
    assert!(restored.active().is_dirty());
}

#[test]
fn scan_warns_when_the_original_file_changed() {
    let directory = tempfile::tempdir().unwrap();
    let recovery_dir = directory.path().join("recovery");
    let a = temp_file(&directory, "a.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "draft-content\n", 13, 13);
    recovery::save_for_tab_in(&recovery_dir, &manager.tabs()[0]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&a, "changed on disk\n").unwrap();
    let entries = recovery::scan_in(&recovery_dir, now_ms(), RECOVERY_MAX_AGE_MS).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].disk_conflict);
}

#[test]
fn scan_cleans_expired_snapshots_but_keeps_unrelated_files() {
    let directory = tempfile::tempdir().unwrap();
    let recovery_dir = directory.path().join("recovery");
    let a = temp_file(&directory, "a.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "draft\n", 6, 6);
    recovery::save_for_tab_in(&recovery_dir, &manager.tabs()[0]).unwrap();
    let snapshot_file = recovery_dir.join(format!(
        "{RECOVERY_PREFIX}{}.json",
        manager.active_id().value()
    ));
    let mut snapshot: RecoverySnapshot =
        serde_json::from_str(&fs::read_to_string(&snapshot_file).unwrap()).unwrap();
    snapshot.saved_at_ms = 1_000;
    fs::write(&snapshot_file, serde_json::to_string(&snapshot).unwrap()).unwrap();
    let unrelated = recovery_dir.join("notes.txt");
    fs::write(&unrelated, b"keep me").unwrap();
    let corrupt = recovery_dir.join(format!("{RECOVERY_PREFIX}broken.json"));
    fs::write(&corrupt, b"{not json").unwrap();

    let entries = recovery::scan_in(
        &recovery_dir,
        1_000 + RECOVERY_MAX_AGE_MS + 1,
        RECOVERY_MAX_AGE_MS,
    )
    .unwrap();
    assert!(entries.is_empty());
    assert!(!snapshot_file.exists());
    assert!(unrelated.exists());
    assert!(corrupt.exists());
}

#[test]
fn clear_all_only_removes_recovery_files() {
    let directory = tempfile::tempdir().unwrap();
    let recovery_dir = directory.path().join("recovery");
    fs::create_dir_all(&recovery_dir).unwrap();
    let ours = recovery_dir.join(format!("{RECOVERY_PREFIX}1.json"));
    let other_json = recovery_dir.join("session.json");
    let note = recovery_dir.join("note.md");
    fs::write(&ours, b"{}").unwrap();
    fs::write(&other_json, b"{}").unwrap();
    fs::write(&note, b"x").unwrap();

    recovery::clear_all_in(&recovery_dir).unwrap();
    assert!(!ours.exists());
    assert!(other_json.exists());
    assert!(note.exists());
}

#[test]
fn delete_for_tab_ignores_missing_files() {
    let directory = tempfile::tempdir().unwrap();
    recovery::delete_for_tab_in(&directory.path().join("missing"), 42).unwrap();
    let itself = recovery::delete_for_tab_in(&directory.path().join("recovery"), 42);
    assert!(itself.is_ok());
}

#[test]
fn saved_at_formatter_is_utc_and_stable() {
    assert_eq!(recovery::format_saved_at(0), "1970-01-01 00:00 UTC");
    assert_eq!(
        recovery::format_saved_at(1_704_067_200_000),
        "2024-01-01 00:00 UTC"
    );
}

#[test]
fn snapshot_metadata_roundtrips_through_document_from_snapshot() {
    let snapshot = RecoverySnapshot {
        path: Some("notes.md".to_owned()),
        text: "draft\n".to_owned(),
        line_ending: "crlf".to_owned(),
        has_bom: true,
        mixed_line_endings: false,
        ..Default::default()
    };
    let document = recovery::document_from_snapshot(&snapshot);
    assert!(document.is_dirty());
    assert_eq!(document.text(), "draft\n");
    assert_eq!(document.path(), Some(std::path::Path::new("notes.md")));
    assert!(document.has_bom());
    assert_eq!(
        document.line_ending(),
        chainnote::core::document::LineEnding::Crlf
    );
}
