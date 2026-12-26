//! P28: OS file watching for the active saved text document.
//!
//! Platform delivery is covered by `app::platform::watch` unit tests; this
//! suite covers the controller's event-driven content check, save protection,
//! and the Slint bridge wiring that keeps the watch scoped to the active tab.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chainnote::app::editor_controller::{
    EditorController, ExternalEventOutcome, ReloadOutcome, ViewMode,
};
use chainnote::app::file_service::FileError;

static BRIDGE: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
const PLATFORM: &str = include_str!("../src/app/platform/watch.rs");
const CONTROLLER: &str = include_str!("../src/app/editor_controller.rs");

fn temp_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

fn restore_modified(path: &Path, time: SystemTime) {
    let file = OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn replace_with_same_stamp(path: &Path, text: &str) {
    let old_time = modified(path);
    let old_len = fs::metadata(path).unwrap().len();
    assert_eq!(
        old_len,
        text.len() as u64,
        "same-stamp test content must keep the file length"
    );
    fs::write(path, text).unwrap();
    restore_modified(path, old_time);
}

#[test]
fn watcher_scope_is_only_the_active_saved_text_path() {
    for needle in [
        "pub fn watch_file(",
        "RecursiveMode::NonRecursive",
        "EventKindMask::CORE",
        "event_relevant(&event, &handler_parent, &handler_file_name)",
    ] {
        assert!(
            PLATFORM.contains(needle),
            "missing platform watcher hook: {needle}"
        );
    }
    for needle in [
        "mod external_watch;",
        "sync_external_watch(shared);",
        "reload_active_tab_keep_layout_without_focus",
        "install_external_watch_ui(&ui, &shared);",
        "uninstall_external_watch_ui(&shared);",
        "WindowActiveChanged",
        "watch_file(&watch_target",
        "paths::storage_path(&path)",
        "invoke_from_event_loop",
        "pending",
        "debounce",
        "Only the current tab's saved text path is watched",
    ] {
        assert!(BRIDGE.contains(needle), "missing bridge wiring: {needle}");
    }
    for needle in [
        "pub fn recheck_external_event",
        "ExternalEventOutcome",
        "external_event_conflict",
        "base_fingerprint",
    ] {
        assert!(
            CONTROLLER.contains(needle),
            "missing controller hook: {needle}"
        );
    }
}

#[test]
fn clean_event_recheck_detects_same_stamp_replacement_and_preserves_view() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "aaaa\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert!(controller.set_view_mode(ViewMode::Source));
    controller.update_cursor(2, 2);

    replace_with_same_stamp(&path, "bbbb\n");
    assert_eq!(
        controller.check_external_change(),
        None,
        "metadata-only checks cannot see same-stamp replacements"
    );

    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Reloaded
    );
    assert_eq!(controller.document().text(), "bbbb\n");
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert_eq!(controller.cursor(), 2);
    assert!(!controller.is_dirty());
    assert_eq!(controller.check_external_change(), None);
}

#[test]
fn clean_event_recheck_does_not_reload_when_content_is_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "same\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.set_error("stale error");

    let old_time = modified(&path);
    fs::write(&path, "same\n").unwrap();
    restore_modified(&path, old_time);
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged
    );
    assert_eq!(controller.document().text(), "same\n");
    assert!(
        controller.error_message().is_none(),
        "a successful event recheck clears a stale reload/missing error"
    );
}

#[test]
fn dirty_event_recheck_detects_same_stamp_change_and_keeps_save_guard() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "aaaa\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    replace_with_same_stamp(&path, "bbbb\n");
    assert_eq!(controller.check_external_change(), None);
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::DirtyModified
    );
    assert_eq!(controller.document().text(), "local\n");
    assert!(controller.is_dirty());
    assert!(matches!(
        controller.save(),
        Err(chainnote::app::file_service::SaveError::ExternalChange { .. })
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "bbbb\n");

    controller.save_force().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "local\n");
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged
    );
}

#[test]
fn dirty_event_recheck_treats_same_content_touch_as_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    let old_time = modified(&path);
    fs::write(&path, "disk\n").unwrap();
    restore_modified(&path, old_time);
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged
    );
    assert_eq!(controller.document().text(), "local\n");
    assert!(controller.is_dirty());
    controller
        .save()
        .expect("same baseline content should not block save");
    assert_eq!(fs::read_to_string(&path).unwrap(), "local\n");
}

#[test]
fn dirty_event_recheck_acknowledged_version_does_not_reprompt() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::DirtyModified
    );
    controller.keep_local_changes();
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged,
        "the acknowledged disk version must not prompt again on every event"
    );
    assert!(matches!(
        controller.save(),
        Err(chainnote::app::file_service::SaveError::ExternalChange { .. })
    ));
}

#[test]
fn dirty_event_recheck_clears_conflict_when_disk_returns_to_baseline() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);

    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "external\n").unwrap();
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::DirtyModified
    );
    fs::write(&path, "disk\n").unwrap();
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged
    );
    controller
        .save()
        .expect("returning to the baseline clears the conflict flag");
}

#[test]
fn missing_and_non_saved_documents_keep_buffer_without_reloading() {
    let mut untitled = EditorController::new();
    assert_eq!(
        untitled.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged
    );

    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "disk\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller.on_full_text_edited_with_cursor("local\n".to_owned(), 6, 6);
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        controller.recheck_external_event(),
        Err(FileError::NotFound(_))
    ));
    assert_eq!(controller.document().text(), "local\n");
    assert!(controller.is_dirty());

    let image = directory.path().join("picture.png");
    fs::write(&image, b"png").unwrap();
    let mut image_controller = EditorController::new();
    image_controller.open_path(&image).unwrap();
    assert_eq!(
        image_controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Unchanged
    );
}

#[test]
fn clean_readonly_event_recheck_uses_existing_reload_rules() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join("gbk.md");
    let path = directory.path().join("legacy.md");
    fs::copy(fixture, &path).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert!(controller.is_encoding_read_only());

    fs::write(&path, "now utf-8\n").unwrap();
    assert_eq!(
        controller.recheck_external_event().unwrap(),
        ExternalEventOutcome::Reloaded
    );
    assert_eq!(controller.document().text(), "now utf-8\n");
    assert!(!controller.is_encoding_read_only());
}

#[test]
fn clean_refresh_still_reports_unchanged_outcome() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_file(&directory, "note.md", "same\n");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Unchanged
    );
}

fn source_tree(relative: &str) -> String {
    fn visit(dir: &Path, out: &mut String) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .expect("source directory")
            .map(|entry| entry.expect("source entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push_str(&fs::read_to_string(&path).expect("source file"));
                out.push('\n');
            }
        }
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let mut out = String::new();
    visit(&dir, &mut out);
    out
}

fn sample_markdown(target_bytes: usize) -> String {
    use std::fmt::Write as _;

    let mut source = String::with_capacity(target_bytes + 1024);
    let mut index = 0usize;
    while source.len() < target_bytes {
        let _ = write!(
            source,
            "## 标题 {index}\n\n第 {index} 段，包含 **粗体**、*斜体* 与 `代码`。\nLong English text keeps the line layout exercised for scrolling.\n\n- 项目一\n- 项目二\n\n> 引用 {index}\n\n"
        );
        index += 1;
    }
    source
}

fn bench_ms(iterations: usize, mut run: impl FnMut()) -> (f64, f64) {
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let started = std::time::Instant::now();
        run();
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (
        samples[samples.len() / 2],
        samples[((samples.len() * 95) / 100).min(samples.len() - 1)],
    )
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn controller_open_reload_save_and_event_recheck_cost() {
    for (label, bytes, iterations) in [
        ("1mb", 1024 * 1024usize, 15usize),
        ("10mb", 10 * 1024 * 1024, 9usize),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(format!("{label}.md"));
        let source = sample_markdown(bytes);
        fs::write(&path, &source).unwrap();
        // Warm the OS cache and path resolution before timing.
        let mut warm = EditorController::new();
        warm.open_path(&path).unwrap();

        let (open_median, open_p95) = bench_ms(iterations, || {
            let mut controller = EditorController::new();
            controller.open_path(&path).unwrap();
        });
        let mut reload = EditorController::new();
        reload.open_path(&path).unwrap();
        let (reload_median, reload_p95) = bench_ms(iterations, || {
            reload.reload_from_disk().unwrap();
        });
        let mut save = EditorController::new();
        save.open_path(&path).unwrap();
        let (save_median, save_p95) = bench_ms(iterations, || {
            save.save().unwrap();
        });
        let mut event = EditorController::new();
        event.open_path(&path).unwrap();
        let (event_median, event_p95) = bench_ms(iterations, || {
            assert_eq!(
                event.recheck_external_event().unwrap(),
                ExternalEventOutcome::Unchanged
            );
        });
        println!(
            "{label}: open_median_ms={open_median:.2} open_p95_ms={open_p95:.2} reload_median_ms={reload_median:.2} reload_p95_ms={reload_p95:.2} save_median_ms={save_median:.2} save_p95_ms={save_p95:.2} event_recheck_median_ms={event_median:.2} event_recheck_p95_ms={event_p95:.2}"
        );
        assert!(open_median < 150.0, "{label} open exceeded 150 ms");
        assert!(reload_median < 150.0, "{label} reload exceeded 150 ms");
        assert!(save_median < 150.0, "{label} save exceeded 150 ms");
        assert!(
            event_median < 150.0,
            "{label} event recheck exceeded 150 ms"
        );
    }
}
