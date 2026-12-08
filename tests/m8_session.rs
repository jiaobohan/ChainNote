use std::fs;
use std::path::PathBuf;

use chainnote::app::editor_controller::ViewMode;
use chainnote::app::session::{
    self, SESSION_VERSION, SessionDto, SessionError, SessionTabDto, WindowBounds,
};
use chainnote::app::tab_manager::{TabManager, TabViewState};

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
fn session_roundtrip_preserves_tabs_cursor_mode_and_view() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "# A\nbody\n");
    let b = temp_file(&directory, "b.md", "# B\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    manager.open_in_new_tab(&b).unwrap();
    assert!(manager.activate_id(a_id));
    manager.active_mut().set_view_mode(ViewMode::Source);
    manager.active_mut().update_cursor(3, 5);
    manager.update_active_view(TabViewState {
        editor_scroll: -90.0,
        wysiwyg_scroll: -70.0,
        outline_visible: true,
    });
    manager.open_in_new_tab(&b).unwrap();
    manager.active_mut().set_view_mode(ViewMode::Wysiwyg);
    manager.update_active_view(TabViewState {
        editor_scroll: -10.0,
        wysiwyg_scroll: -20.0,
        outline_visible: false,
    });
    assert!(manager.activate_id(a_id));

    let window = WindowBounds {
        width: 1000.0,
        height: 720.0,
        x: Some(12),
        y: Some(24),
    };
    let dto = session::to_dto(&manager, window);
    assert_eq!(dto.version, SESSION_VERSION);
    assert!(dto.workspace_folder.is_none());
    assert!(!dto.folder_sidebar_visible);
    assert!(!dto.children_panel_enabled);
    assert_eq!(dto.tabs.len(), 2);
    assert_eq!(dto.active_tab, manager.active_index());
    assert_eq!(dto.tabs[0].path.as_deref(), a.to_str());
    assert_eq!(dto.tabs[0].view_mode, "source");
    assert_eq!(dto.tabs[1].view_mode, "wysiwyg");

    let file = directory.path().join("session.json");
    session::save_to(&file, &dto).unwrap();
    let loaded = session::load_from(&file).unwrap().unwrap();
    assert_eq!(loaded, dto);

    let restored = session::restore(&loaded);
    assert!(restored.warnings.is_empty());
    assert_eq!(restored.window, Some(window));
    let mut restored = restored.manager;
    assert_eq!(restored.tab_count(), 2);
    assert_eq!(restored.active_index(), manager.active_index());
    assert_eq!(restored.active().path(), Some(a.as_path()));
    assert_eq!(restored.active().view_mode(), ViewMode::Source);
    assert_eq!(restored.active().cursor(), 3);
    assert_eq!(restored.active().anchor(), 5);
    assert!(restored.active_view().outline_visible);

    assert!(restored.activate_id(restored.tabs()[1].id()));
    assert_eq!(restored.active().view_mode(), ViewMode::Wysiwyg);
    assert_eq!(restored.active_view().wysiwyg_scroll, -20.0);
}

#[test]
fn session_roundtrip_preserves_locked_tabs_in_the_pinned_prefix() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(
        &directory, "a.md", "a
",
    );
    let b = temp_file(
        &directory, "b.md", "b
",
    );
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    assert!(manager.set_tab_locked(b_id, true));

    let dto = session::to_dto(&manager, WindowBounds::default());
    assert_eq!(dto.tabs[0].path.as_deref(), b.to_str());
    assert!(dto.tabs[0].locked);
    assert_eq!(dto.tabs[1].path.as_deref(), a.to_str());
    assert!(!dto.tabs[1].locked);

    let restored = session::restore(&dto);
    assert_eq!(
        restored.manager.tabs()[0].controller().path(),
        Some(b.as_path())
    );
    assert!(restored.manager.tabs()[0].is_locked());
    assert_eq!(
        restored.manager.tabs()[1].controller().path(),
        Some(a.as_path())
    );
    assert!(!restored.manager.tabs()[1].is_locked());
}

#[test]
fn restoring_an_old_locked_tab_order_normalizes_the_pinned_prefix() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(
        &directory, "a.md", "a
",
    );
    let b = temp_file(
        &directory, "b.md", "b
",
    );
    let dto = SessionDto {
        tabs: vec![
            SessionTabDto {
                path: Some(a.to_str().unwrap().to_owned()),
                ..Default::default()
            },
            SessionTabDto {
                path: Some(b.to_str().unwrap().to_owned()),
                locked: true,
                ..Default::default()
            },
        ],
        active_tab: 0,
        ..Default::default()
    };
    let restored = session::restore(&dto);
    assert_eq!(
        restored.manager.tabs()[0].controller().path(),
        Some(b.as_path())
    );
    assert!(restored.manager.tabs()[0].is_locked());
    assert_eq!(
        restored.manager.tabs()[1].controller().path(),
        Some(a.as_path())
    );
}

#[test]
fn session_restore_skips_missing_and_duplicate_paths_with_warnings() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let missing = directory.path().join("missing.md");
    let dto = SessionDto {
        version: SESSION_VERSION,
        active_tab: 99,
        tabs: vec![
            SessionTabDto {
                path: Some(a.to_str().unwrap().to_owned()),
                cursor: 1,
                anchor: 1,
                ..Default::default()
            },
            SessionTabDto {
                path: Some(a.to_str().unwrap().to_owned()),
                ..Default::default()
            },
            SessionTabDto {
                path: Some(missing.to_str().unwrap().to_owned()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let restored = session::restore(&dto);
    assert_eq!(restored.manager.tab_count(), 1);
    assert_eq!(restored.manager.active_index(), 0);
    assert!(restored.warnings.iter().any(|line| line.contains("重复")));
    assert!(
        restored
            .warnings
            .iter()
            .any(|line| line.contains("无法恢复"))
    );
    assert_eq!(restored.manager.active().path(), Some(a.as_path()));
}

#[test]
fn empty_session_restores_one_untitled_tab() {
    let dto = SessionDto::default();
    let restored = session::restore(&dto);
    assert_eq!(restored.manager.tab_count(), 1);
    assert_eq!(restored.manager.active().document().text(), "");
    assert!(!restored.manager.active().is_dirty());
}

#[test]
fn corrupt_and_unknown_sessions_are_reported_without_deleting_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("session.json");
    fs::write(&file, b"{ not json").unwrap();
    assert!(matches!(
        session::load_from(&file),
        Err(SessionError::Json(_))
    ));
    assert!(file.exists());

    let unknown = SessionDto {
        version: SESSION_VERSION + 1,
        ..Default::default()
    };
    session::save_to(&file, &unknown).unwrap();
    assert!(matches!(
        session::load_from(&file),
        Err(SessionError::UnsupportedVersion(_))
    ));
    assert!(file.exists());
}

#[test]
fn missing_session_file_is_not_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("session.json");
    assert!(session::load_from(&file).unwrap().is_none());
}

#[test]
fn changed_tab_state_is_persisted_without_document_text() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "disk\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    type_text(&mut manager, "unsaved draft\n");
    let dto = session::to_dto(&manager, WindowBounds::default());
    let json = serde_json::to_string(&dto).unwrap();
    assert!(!json.contains("unsaved draft"));
    assert!(json.contains("a.md"));
}

#[test]
fn window_bounds_are_clamped_and_invalid_positions_dropped() {
    assert_eq!(
        WindowBounds {
            width: 100.0,
            height: 100.0,
            x: Some(50_000),
            y: Some(-50_000),
        }
        .sanitized(),
        WindowBounds {
            width: 800.0,
            height: 600.0,
            x: None,
            y: None,
        }
    );
    assert_eq!(
        WindowBounds {
            width: f32::NAN,
            height: f32::INFINITY,
            x: None,
            y: None,
        }
        .sanitized(),
        WindowBounds::default()
    );
}

#[test]
fn recent_files_survive_a_session_that_is_not_restored() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let dto = SessionDto {
        recent_files: vec![a.to_string_lossy().into_owned()],
        ..Default::default()
    };
    let recent = session::recent_files_from(&dto);
    assert_eq!(recent.paths(), [a]);
}

#[test]
fn recent_folders_roundtrip_through_the_session_dto() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("notes");
    fs::create_dir(&folder).unwrap();
    let mut manager = TabManager::new();
    manager.record_recent_folder(&folder);

    let dto = session::to_dto(&manager, WindowBounds::default());
    assert_eq!(dto.recent_folders, [folder.to_string_lossy().into_owned()]);
    let restored = session::restore(&dto);
    assert_eq!(restored.manager.recent_folders(), [folder]);
}

#[test]
fn legacy_session_preview_fields_are_ignored() {
    // The M5 split preview panel was removed in 2026-11-07. Older session files
    // still contain preview_* fields; serde must ignore them instead of
    // rejecting the whole session.
    let json = r#"{
        "version": 1,
        "window": {"width": 900.0, "height": 700.0},
        "tabs": [{
            "path": null,
            "cursor": 0,
            "preview_scroll": -30.0,
            "preview_visible": true,
            "preview_ratio": 0.4
        }],
        "recent_files": [],
        "preview_visible": true,
        "preview_ratio": 0.5
    }"#;
    let dto: SessionDto = serde_json::from_str(json).expect("legacy session");
    assert_eq!(dto.tabs.len(), 1);
    assert_eq!(dto.tabs[0].path, None);
    assert_eq!(dto.tabs[0].editor_scroll, 0.0);
    assert_eq!(dto.window.width, 900.0);
}
