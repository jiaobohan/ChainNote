//! P15: non-UTF-8 text files open as Source read-only documents.

mod ui_source;

use std::fs;
use std::path::{Path, PathBuf};

use chainnote::Document;
use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::app::file_service::{self, FileError, SaveError};
use chainnote::app::i18n;
use chainnote::app::recovery::{self, RecoverySnapshot, StoredSnapshot};
use chainnote::app::session::{self, WindowBounds};
use chainnote::app::tab_manager::TabManager;
use chainnote::core::encoding::SourceEncoding;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join(name)
}

const GBK_TEXT: &str =
    "# 标题\n正文\n这是一个使用 GBK 编码的中文 Markdown 文件，用于验证非 UTF-8 文件只读打开。\n";
const UTF16LE_LOSSY_TEXT: &str = "标题\n\u{FFFD}";
const UTF16LE_TEXT: &str = "标题\n";
const WINDOWS1252_TEXT: &str = "café naïve\n";
const DECODE_WARNING: &str = "Some bytes could not be decoded with this file's encoding and were replaced with U+FFFD; the file is read-only.";
const RECOVERY_WARNING: &str = "The original file is not UTF-8 and cannot be overwritten; the recovered draft was opened as an untitled document.";

#[test]
fn document_read_decodes_supported_non_utf8_fixtures() {
    let (gbk, _) = file_service::read_with_stamp(&fixture("gbk.md")).unwrap();
    assert_eq!(gbk.encoding, SourceEncoding::Gbk);
    assert_eq!(gbk.text, GBK_TEXT);
    assert_eq!(gbk.decode_errors, 0);

    let (utf16, _) = file_service::read_with_stamp(&fixture("utf16le.md")).unwrap();
    assert_eq!(utf16.encoding, SourceEncoding::Utf16Le);
    assert_eq!(utf16.text, UTF16LE_TEXT);
    assert!(utf16.has_bom);

    let (win1252, _) = file_service::read_with_stamp(&fixture("windows1252.txt")).unwrap();
    assert_eq!(win1252.encoding, SourceEncoding::Windows1252);
    assert_eq!(win1252.text, WINDOWS1252_TEXT);

    let (lossy, _) = file_service::read_with_stamp(&fixture("utf16le-lossy.md")).unwrap();
    assert_eq!(lossy.encoding, SourceEncoding::Utf16Le);
    assert_eq!(lossy.decode_errors, 1);
    assert_eq!(lossy.text, UTF16LE_LOSSY_TEXT);

    let mut document = Document::from_file(fixture("gbk.md"), gbk);
    assert!(document.is_encoding_read_only());
    assert_eq!(document.source_encoding(), SourceEncoding::Gbk);
    assert!(matches!(
        file_service::save_document(&mut document),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    assert!(matches!(
        file_service::save_document_as(&mut document, Path::new("copy.md")),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
}

#[test]
fn strict_read_and_binary_open_errors_remain_typed() {
    assert!(matches!(
        file_service::read(&fixture("gbk.md")),
        Err(FileError::InvalidUtf8 { .. })
    ));
    assert!(matches!(
        file_service::read_with_stamp(&fixture("binary.bin")),
        Err(FileError::BinaryFile(_))
    ));
}

#[test]
fn opening_non_utf8_is_source_read_only_and_cannot_write() {
    let original = fs::read(fixture("gbk.md")).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&fixture("gbk.md")).unwrap();

    assert!(controller.is_encoding_read_only());
    assert!(controller.is_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.view_mode_is_manual());
    assert_eq!(controller.status().encoding, "GBK");
    assert_eq!(controller.status().line_ending, "LF");
    assert!(!controller.is_dirty());
    assert!(controller.error_message().is_none());

    assert!(!controller.on_text_edited("changed\n".to_owned()));
    assert!(!controller.replace_source_range(0..1, "x", 1, 1));
    assert!(!controller.undo());
    assert!(!controller.redo());
    assert!(!controller.set_read_only(false));
    assert!(!controller.set_view_mode(ViewMode::Wysiwyg));
    assert_eq!(controller.toggle_view_mode(), ViewMode::Source);
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(controller.is_read_only());

    assert!(matches!(
        controller.save(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    let copy = controller.path().unwrap().with_file_name("copy.md");
    assert!(matches!(
        controller.save_as(&copy),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    assert!(matches!(
        controller.save_force(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    assert!(!copy.exists());
    assert_eq!(fs::read(fixture("gbk.md")).unwrap(), original);
    assert!(!controller.is_dirty());
}

#[test]
fn rename_keeps_encoding_lock_and_skips_reference_rewrites() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, fs::read(fixture("gbk.md")).unwrap()).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    let before = controller.document().text().to_owned();

    let renamed = directory.path().join("renamed.md");
    controller.rename_path(renamed.clone());
    assert!(controller.is_encoding_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert_eq!(controller.path(), Some(renamed.as_path()));
    assert!(!controller.sync_node_move_references(&path));
    assert_eq!(controller.document().text(), before);
    assert!(matches!(
        controller.save(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
}

#[test]
fn bom_utf16_with_too_many_errors_and_utf32_are_typed_open_errors() {
    let directory = tempfile::tempdir().unwrap();
    let too_many = directory.path().join("broken-utf16.md");
    fs::write(&too_many, [0xFF, 0xFE, 0x00, 0xD8, 0x00, 0xD8]).unwrap();
    assert!(matches!(
        file_service::read_with_stamp(&too_many),
        Err(FileError::EncodingErrors { .. })
    ));

    let utf32 = directory.path().join("utf32.md");
    fs::write(&utf32, [0xFF, 0xFE, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00]).unwrap();
    match file_service::read_with_stamp(&utf32) {
        Err(FileError::UnsupportedEncoding { encoding, .. }) => {
            assert_eq!(encoding, "UTF-32");
        }
        other => panic!("expected UTF-32 rejection, got {other:?}"),
    }
}

#[test]
fn bom_less_utf16_file_opens_read_only_as_utf16() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    let mut bytes = Vec::new();
    for unit in "hello\n".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, bytes).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(controller.status().encoding, "UTF-16LE");
    assert_eq!(controller.document().text(), "hello\n");
    assert!(controller.is_encoding_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
}

#[test]
fn restore_view_mode_cannot_unlock_or_switch_a_locked_document() {
    let mut controller = EditorController::new();
    controller.open_path(&fixture("gbk.md")).unwrap();
    controller.restore_view_mode(ViewMode::Wysiwyg, true);
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.view_mode_is_manual());
    assert!(controller.is_read_only());
}

#[test]
fn lossy_decode_shows_a_warning_and_reload_clears_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, fs::read(fixture("utf16le-lossy.md")).unwrap()).unwrap();

    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(controller.status().encoding, "UTF-16LE");
    assert_eq!(controller.error_message(), Some(i18n::tr(DECODE_WARNING)));
    assert_eq!(controller.document().text(), UTF16LE_LOSSY_TEXT);

    fs::write(&path, fs::read(fixture("gbk.md")).unwrap()).unwrap();
    controller.reload_from_disk().unwrap();
    assert!(controller.is_encoding_read_only());
    assert!(controller.error_message().is_none());
    assert_eq!(controller.document().text(), GBK_TEXT);
}

#[test]
fn reload_recomputes_encoding_lock_both_ways() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("note.md");
    fs::write(&path, fs::read(fixture("gbk.md")).unwrap()).unwrap();

    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert!(controller.is_encoding_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);

    fs::write(&path, "# 标题\n正文\n").unwrap();
    controller.reload_from_disk().unwrap();
    assert!(!controller.is_encoding_read_only());
    assert!(!controller.is_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    assert_eq!(controller.status().encoding, "UTF-8");
    assert!(controller.on_text_edited("# 标题\n正文\nchanged\n".to_owned()));
    assert!(controller.is_dirty());

    fs::write(&path, fs::read(fixture("gbk.md")).unwrap()).unwrap();
    controller.reload_from_disk().unwrap();
    assert!(controller.is_encoding_read_only());
    assert!(controller.is_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.is_dirty());
    assert!(!controller.on_text_edited("nope".to_owned()));
    assert!(matches!(
        controller.save(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
}

#[test]
fn session_restore_redetects_encoding_and_forced_source_does_not_become_manual() {
    let mut manager = TabManager::new();
    manager
        .open_in_new_tab(&fixture("gbk.md"))
        .expect("open GBK tab");
    assert!(manager.active().is_encoding_read_only());
    let dto = session::to_dto(&manager, WindowBounds::default());
    assert_eq!(dto.tabs.len(), 1);
    assert_eq!(dto.tabs[0].view_mode, "source");
    assert!(!dto.tabs[0].view_mode_manual);

    let restored = session::restore(&dto);
    assert!(restored.warnings.is_empty());
    assert!(restored.manager.active().is_encoding_read_only());
    assert_eq!(restored.manager.active().view_mode(), ViewMode::Source);
    assert!(!restored.manager.active().view_mode_is_manual());
    assert_eq!(restored.manager.active().status().encoding, "GBK");
}

#[test]
fn recovery_draft_for_a_now_non_utf8_path_opens_untitled_and_leaves_the_file_alone() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("note.md");
    fs::write(&target, fs::read(fixture("gbk.md")).unwrap()).unwrap();
    let snapshot_file = directory.path().join("recovery-1.json");
    fs::write(&snapshot_file, b"placeholder").unwrap();
    let stored = StoredSnapshot {
        file: snapshot_file,
        snapshot: RecoverySnapshot {
            tab_id: 1,
            path: Some(target.to_string_lossy().into_owned()),
            text: "recovered draft\n".to_owned(),
            cursor: 16,
            anchor: 16,
            ..RecoverySnapshot::default()
        },
        disk_conflict: false,
    };

    let mut manager = TabManager::new();
    recovery::restore_into(&mut manager, &stored).unwrap();
    assert_eq!(manager.active().path(), None);
    assert!(manager.active().is_dirty());
    assert_eq!(manager.active().document().text(), "recovered draft\n");
    assert_eq!(
        manager.active().error_message(),
        Some(i18n::tr(RECOVERY_WARNING))
    );
    assert!(matches!(
        manager.active_mut().save(),
        Err(SaveError::NoPath)
    ));
    assert_eq!(
        fs::read(&target).unwrap(),
        fs::read(fixture("gbk.md")).unwrap()
    );
}

#[test]
fn non_utf8_ui_locks_controls_and_exposes_encoding_state() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
    assert!(
        crate::ui_source::window().contains("in-out property <bool> encoding-read-only: false;")
    );
    assert!(crate::ui_source::window().contains("This file is not UTF-8 and is read-only"));
    assert!(
        crate::ui_source::window()
            .contains("enabled: !root.image-tab && !root.encoding-read-only;")
    );
    assert!(BRIDGE.contains("ui.set_encoding_read_only(controller.is_encoding_read_only());"));
    assert!(BRIDGE.contains("active().is_encoding_read_only()"));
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
