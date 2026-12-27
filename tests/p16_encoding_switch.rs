//! P16: manual display-encoding switching for non-UTF-8 read-only tabs.

mod ui_source;

use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::editor_controller::{EditorController, ReloadOutcome, ViewMode};
use chainnote::app::file_service::{self, FileError, SaveError};
use chainnote::app::i18n;
use chainnote::app::session::{self, WindowBounds};
use chainnote::app::tab_manager::TabManager;
use chainnote::core::encoding::{SourceEncoding, decode_for_display};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files")
        .join(name)
}

const GBK_TEXT: &str =
    "# 标题\n正文\n这是一个使用 GBK 编码的中文 Markdown 文件，用于验证非 UTF-8 文件只读打开。\n";

fn temp_copy(directory: &tempfile::TempDir, name: &str, source: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, fs::read(fixture(source)).unwrap()).unwrap();
    path
}

fn windows1252_text_of_gbk_fixture() -> String {
    decode_for_display(
        &fs::read(fixture("gbk.md")).unwrap(),
        SourceEncoding::Windows1252,
    )
    .unwrap()
    .text
}

#[test]
fn explicit_display_read_uses_chosen_encoding_and_preserves_source_bytes() {
    let original = fs::read(fixture("gbk.md")).unwrap();
    let (content, _) = file_service::read_display_with_encoding_with_stamp(
        &fixture("gbk.md"),
        SourceEncoding::Windows1252,
    )
    .unwrap();
    assert_eq!(content.encoding, SourceEncoding::Windows1252);
    assert_eq!(content.text, windows1252_text_of_gbk_fixture());
    assert_ne!(content.text, GBK_TEXT);
    assert_eq!(fs::read(fixture("gbk.md")).unwrap(), original);

    // UTF-16 BOM stripping follows the explicitly selected encoding.
    let (utf16, _) = file_service::read_display_with_encoding_with_stamp(
        &fixture("utf16le.md"),
        SourceEncoding::Utf16Le,
    )
    .unwrap();
    assert!(utf16.has_bom);
    assert_eq!(utf16.text, "标题\n");

    let (lossy, _) = file_service::read_display_with_encoding_with_stamp(
        &fixture("utf16le-lossy.md"),
        SourceEncoding::Utf16Le,
    )
    .unwrap();
    assert_eq!(lossy.decode_errors, 1);
    assert!(lossy.text.ends_with('\u{FFFD}'));

    assert!(matches!(
        file_service::read_display_with_encoding_with_stamp(
            &fixture("gbk.md"),
            SourceEncoding::Utf8
        ),
        Err(FileError::UnsupportedEncoding { .. })
    ));

    // Manual selection always returns decoded text, even when the chosen
    // encoding has more malformed sequences than the automatic open limit.
    let original_utf16 = fs::read(fixture("utf16le.md")).unwrap();
    let (wrong, _) = file_service::read_display_with_encoding_with_stamp(
        &fixture("utf16le.md"),
        SourceEncoding::Gbk,
    )
    .expect("manual decode must be lossy instead of failing");
    assert_eq!(wrong.encoding, SourceEncoding::Gbk);
    assert!(wrong.decode_errors > 1);
    assert!(wrong.text.contains('\u{FFFD}'));
    assert_eq!(fs::read(fixture("utf16le.md")).unwrap(), original_utf16);

    // Control-heavy decodes are also shown for an explicit choice; the
    // automatic open binary screen is not re-applied to manual display.
    let (control_heavy, _) = file_service::read_display_with_encoding_with_stamp(
        &fixture("utf16le.md"),
        SourceEncoding::Windows1252,
    )
    .expect("manual decode must not be blocked by the binary screen");
    assert_eq!(control_heavy.encoding, SourceEncoding::Windows1252);
    assert!(control_heavy.text.chars().any(char::is_control));
    assert_eq!(fs::read(fixture("utf16le.md")).unwrap(), original_utf16);
}

#[test]
fn manual_display_encoding_switches_text_without_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_copy(&directory, "note.md", "gbk.md");
    let original = fs::read(&path).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();

    assert!(controller.is_encoding_switchable());
    assert_eq!(controller.display_encoding(), SourceEncoding::Gbk);
    assert!(!controller.is_display_encoding_manual());

    assert!(
        controller
            .select_display_encoding(SourceEncoding::Windows1252)
            .unwrap()
    );
    assert_eq!(controller.display_encoding(), SourceEncoding::Windows1252);
    assert_eq!(controller.document().source_encoding(), SourceEncoding::Gbk);
    assert!(controller.is_display_encoding_manual());
    assert_eq!(
        controller.document().text(),
        windows1252_text_of_gbk_fixture()
    );
    assert_eq!(controller.status().encoding, "windows-1252");
    assert!(controller.is_encoding_read_only());
    assert!(controller.is_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&path).unwrap(), original);

    // Selecting the same encoding again is a no-op.
    assert!(
        !controller
            .select_display_encoding(SourceEncoding::Windows1252)
            .unwrap()
    );
    // All write and edit paths stay rejected.
    assert!(matches!(
        controller.save(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    assert!(matches!(
        controller.save_force(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    assert!(matches!(
        controller.save_as(&directory.path().join("copy.md")),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));
    assert!(!controller.on_text_edited("changed\n".to_owned()));
    assert!(!controller.set_view_mode(ViewMode::Wysiwyg));
    assert_eq!(fs::read(&path).unwrap(), original);

    assert!(controller.reset_display_encoding().unwrap());
    assert_eq!(controller.display_encoding(), SourceEncoding::Gbk);
    assert!(!controller.is_display_encoding_manual());
    assert_eq!(controller.document().text(), GBK_TEXT);
    assert_eq!(controller.status().encoding, "GBK");
    assert!(!controller.reset_display_encoding().unwrap());
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn manual_encoding_always_displays_lossy_candidates() {
    const DECODE_WARNING: &str = "Some bytes could not be decoded with this file's encoding and were replaced with U+FFFD; the file is read-only.";
    let directory = tempfile::tempdir().unwrap();
    let path = temp_copy(&directory, "note.md", "utf16le.md");
    let original = fs::read(&path).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(controller.display_encoding(), SourceEncoding::Utf16Le);
    assert!(!controller.is_display_encoding_manual());

    // More malformed sequences than the short-file automatic limit still
    // switch successfully and show the replacement warning.
    assert!(
        controller
            .select_display_encoding(SourceEncoding::Gbk)
            .unwrap()
    );
    assert_eq!(controller.display_encoding(), SourceEncoding::Gbk);
    assert_eq!(
        controller.document().source_encoding(),
        SourceEncoding::Utf16Le
    );
    assert!(controller.is_display_encoding_manual());
    assert!(controller.document().decode_errors() > 1);
    assert!(controller.document().text().contains('\u{FFFD}'));
    assert_eq!(controller.error_message(), Some(i18n::tr(DECODE_WARNING)));
    assert!(controller.is_encoding_read_only());
    assert!(controller.is_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert!(!controller.is_dirty());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(matches!(
        controller.save(),
        Err(SaveError::ReadOnlyEncoding { .. })
    ));

    // Control-heavy decodes previously rejected by the binary screen are
    // also shown for an explicit manual choice.
    assert!(
        controller
            .select_display_encoding(SourceEncoding::Windows1252)
            .unwrap()
    );
    assert_eq!(controller.display_encoding(), SourceEncoding::Windows1252);
    assert_eq!(controller.document().decode_errors(), 0);
    assert!(controller.document().text().chars().any(char::is_control));
    assert_eq!(controller.error_message(), None);
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert_eq!(fs::read(&path).unwrap(), original);

    assert!(controller.reset_display_encoding().unwrap());
    assert_eq!(controller.display_encoding(), SourceEncoding::Utf16Le);
    assert!(!controller.is_display_encoding_manual());
    assert_eq!(controller.document().text(), "标题\n");
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn manual_switch_recomputes_decode_warning_and_reset_restores_auto() {
    const DECODE_WARNING: &str = "Some bytes could not be decoded with this file's encoding and were replaced with U+FFFD; the file is read-only.";
    let directory = tempfile::tempdir().unwrap();
    let path = temp_copy(&directory, "lossy.md", "utf16le-lossy.md");
    let original = fs::read(&path).unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(controller.document().decode_errors(), 1);
    assert_eq!(controller.error_message(), Some(i18n::tr(DECODE_WARNING)));
    let auto_text = controller.document().text().to_owned();

    assert!(
        controller
            .select_display_encoding(SourceEncoding::Utf16Be)
            .unwrap()
    );
    assert_eq!(controller.display_encoding(), SourceEncoding::Utf16Be);
    assert_eq!(
        controller.document().source_encoding(),
        SourceEncoding::Utf16Le
    );
    assert!(controller.is_display_encoding_manual());
    assert_eq!(controller.document().decode_errors(), 1);
    assert_eq!(controller.error_message(), Some(i18n::tr(DECODE_WARNING)));
    assert_ne!(controller.document().text(), auto_text);
    assert_eq!(fs::read(&path).unwrap(), original);

    assert!(controller.reset_display_encoding().unwrap());
    assert_eq!(controller.display_encoding(), SourceEncoding::Utf16Le);
    assert_eq!(controller.document().decode_errors(), 1);
    assert_eq!(controller.error_message(), Some(i18n::tr(DECODE_WARNING)));
    assert_eq!(controller.document().text(), auto_text);
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn reload_clears_manual_display_encoding_and_restores_auto_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_copy(&directory, "note.md", "gbk.md");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    controller
        .select_display_encoding(SourceEncoding::Windows1252)
        .unwrap();
    assert!(controller.is_display_encoding_manual());

    assert_eq!(
        controller.reload_from_disk().unwrap(),
        ReloadOutcome::Reloaded
    );
    assert_eq!(controller.display_encoding(), SourceEncoding::Gbk);
    assert_eq!(controller.document().source_encoding(), SourceEncoding::Gbk);
    assert!(!controller.is_display_encoding_manual());
    assert_eq!(controller.document().text(), GBK_TEXT);
    assert!(controller.is_encoding_read_only());
    assert_eq!(controller.view_mode(), ViewMode::Source);
}

#[test]
fn tab_activation_and_reopen_restore_detected_encoding() {
    let directory = tempfile::tempdir().unwrap();
    let gbk = temp_copy(&directory, "gbk.md", "gbk.md");
    let other = directory.path().join("other.md");
    fs::write(&other, "other\n").unwrap();

    let mut manager = TabManager::new();
    let gbk_id = manager.open_in_new_tab(&gbk).unwrap();
    manager
        .active_mut()
        .select_display_encoding(SourceEncoding::Windows1252)
        .unwrap();
    assert!(manager.active().is_display_encoding_manual());
    assert_eq!(
        manager.active().document().text(),
        windows1252_text_of_gbk_fixture()
    );

    manager.open_in_new_tab(&other).unwrap();
    manager.activate_id(gbk_id);
    assert!(!manager.active().is_display_encoding_manual());
    assert_eq!(manager.active().display_encoding(), SourceEncoding::Gbk);
    assert_eq!(manager.active().document().text(), GBK_TEXT);

    manager
        .active_mut()
        .select_display_encoding(SourceEncoding::Windows1252)
        .unwrap();
    assert!(manager.active().is_display_encoding_manual());
    let reopened = manager.open_in_new_tab(&gbk).unwrap();
    assert_eq!(reopened, gbk_id);
    assert!(!manager.active().is_display_encoding_manual());
    assert_eq!(manager.active().display_encoding(), SourceEncoding::Gbk);

    // next/previous tab also reset a manual override on the newly active tab.
    manager
        .active_mut()
        .select_display_encoding(SourceEncoding::Windows1252)
        .unwrap();
    assert!(manager.next_tab());
    assert!(manager.previous_tab());
    assert!(!manager.active().is_display_encoding_manual());
    assert_eq!(manager.active().document().text(), GBK_TEXT);
}

#[test]
fn manual_switch_syncs_external_change_and_exits_when_file_becomes_utf8() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_copy(&directory, "note.md", "gbk.md");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    let new_text = "# 现在已经是 UTF-8\n第二行\n";
    fs::write(&path, new_text).unwrap();

    assert!(
        !controller
            .select_display_encoding(SourceEncoding::Windows1252)
            .unwrap()
    );
    assert!(!controller.is_encoding_read_only());
    assert!(!controller.is_display_encoding_manual());
    assert_eq!(controller.display_encoding(), SourceEncoding::Utf8);
    assert_eq!(controller.document().text(), new_text);
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    assert!(!controller.is_read_only());
    assert!(controller.error_message().is_none());
    assert!(controller.on_text_edited("edited\n".to_owned()));
    assert!(controller.is_dirty());
}

#[test]
fn manual_switch_missing_file_keeps_display_and_reports_not_found() {
    let directory = tempfile::tempdir().unwrap();
    let path = temp_copy(&directory, "note.md", "gbk.md");
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        controller.select_display_encoding(SourceEncoding::Windows1252),
        Err(FileError::NotFound(_))
    ));
    assert_eq!(controller.display_encoding(), SourceEncoding::Gbk);
    assert_eq!(controller.document().text(), GBK_TEXT);
    assert!(!controller.is_display_encoding_manual());
    assert!(controller.error_message().is_some());
}

#[test]
fn session_restore_does_not_persist_manual_display_encoding() {
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&fixture("gbk.md")).unwrap();
    manager
        .active_mut()
        .select_display_encoding(SourceEncoding::Windows1252)
        .unwrap();
    assert!(manager.active().is_display_encoding_manual());

    let dto = session::to_dto(&manager, WindowBounds::default());
    let restored = session::restore(&dto);
    assert!(restored.warnings.is_empty());
    assert!(!restored.manager.active().is_display_encoding_manual());
    assert_eq!(
        restored.manager.active().display_encoding(),
        SourceEncoding::Gbk
    );
    assert_eq!(restored.manager.active().document().text(), GBK_TEXT);
    assert!(restored.manager.active().is_encoding_read_only());
    assert_eq!(restored.manager.active().view_mode(), ViewMode::Source);
}

#[test]
fn non_utf8_encoding_ui_is_wired_and_translated() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));
    const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");
    for needle in [
        "in-out property <string> encoding-detected: \"UTF-8\";",
        "in-out property <bool> encoding-switchable: false;",
        "in-out property <bool> encoding-manual: false;",
        "in-out property <bool> encoding-menu-visible: false;",
        "in-out property <[string]> encoding-options;",
        "in-out property <int> encoding-current: 0;",
        "callback encoding-selected(int);",
        "text: @tr(\"Use detected encoding\");",
        "text: @tr(\"Display encoding…\");",
        "text: @tr(\"Manual\");",
        "accessible-label: root.encoding-manual",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "missing UI hook: {needle}"
        );
    }
    for needle in [
        "fn apply_encoding_choice(",
        "ui.on_encoding_selected({",
        "ui.set_encoding_switchable(encoding_switchable);",
        "ui.set_encoding_manual(controller.is_display_encoding_manual());",
        "ui.set_encoding_options(ModelRc::new(shared.encoding_model.clone()));",
        "controller.select_display_encoding(",
        "controller.reset_display_encoding()",
    ] {
        assert!(BRIDGE.contains(needle), "missing bridge hook: {needle}");
    }
    let file_service = include_str!("../src/app/file_service.rs");
    assert!(
        file_service.contains("decode_for_manual_display"),
        "manual display reads must use the permissive shared decoder"
    );
    for msgid in [
        "Display encoding…",
        "Display encoding",
        "Manual display encoding",
        "Manual",
        "Use detected encoding",
        "Change display encoding (the file is not modified)",
        "Manual display encoding; click to restore or change (the file is not modified)",
    ] {
        assert!(
            PO.contains(&format!("msgid \"{msgid}\"")),
            "missing zh_CN entry: {msgid}"
        );
    }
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
