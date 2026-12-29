//! M9 settings persistence and fault drills.

mod ui_source;

use std::fs;

use chainnote::app::i18n::Language;
use chainnote::app::settings::{
    self, DEFAULT_FONT_FAMILY, DEFAULT_FONT_SIZE, DEFAULT_INDENT_WIDTH, DEFAULT_RECENT_MAX,
    DEFAULT_SEARCH_MAX_RESULTS, EditorSettings, FolderDisplayMode, MAX_SEARCH_MAX_RESULTS,
    MIN_SEARCH_MAX_RESULTS, RecentSettings, RecoverySettings, SearchSettings, SessionSettings,
    Settings, ThemeChoice, WorkspaceSettings,
};

#[test]
fn missing_file_uses_defaults_without_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    assert!(settings::load_from(&path).unwrap().is_none());
    assert!(!path.exists());
}

#[test]
fn save_and_load_roundtrip() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ChainNote").join("config.json");
    let settings = Settings {
        language: Language::ZhCn,
        theme: ThemeChoice::Dark,
        workspace: WorkspaceSettings {
            folder_display: FolderDisplayMode::Document,
            reveal_active_on_tab_switch: true,
            show_folder_notes: true,
            tab_stacking: true,
        },
        editor: EditorSettings {
            font_family: "Consolas".to_owned(),
            font_size: 18.0,
            word_wrap: false,
            center_layout: true,
            source_for_non_markdown: false,
            syntax_highlighting: false,
            indent_width: 2,
        },
        session: SessionSettings { restore: false },
        recovery: RecoverySettings {
            enabled: false,
            interval_secs: 9,
        },
        recent: RecentSettings { max: 4 },
        search: SearchSettings { max_results: 2_500 },
    };
    settings::save_to(&path, &settings).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"version\": 2"));
    assert!(text.contains("\"language\": \"zh_CN\""));
    assert!(text.contains("\"theme\": \"dark\""));
    assert!(text.contains("\"folder_display\": \"document\""));
    assert!(text.contains("\"reveal_active_on_tab_switch\": true"));
    assert!(text.contains("\"show_folder_notes\": true"));
    assert!(text.contains("\"tab_stacking\": true"));
    assert!(text.contains("\"font_size\": 18.0"));
    assert!(text.contains("\"center_layout\": true"));
    assert!(text.contains("\"source_for_non_markdown\": false"));
    assert!(text.contains("\"syntax_highlighting\": false"));
    assert!(text.contains("\"indent_width\": 2"));
    assert!(text.contains("\"max_results\": 2500"));
    assert!(!text.to_lowercase().contains("document text"));

    let loaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(loaded.settings, settings);
    assert!(loaded.warnings.is_empty());
}

#[test]
fn save_never_persists_out_of_range_values() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let invalid = Settings {
        editor: EditorSettings {
            font_size: 999.0,
            ..EditorSettings::default()
        },
        recent: RecentSettings { max: 0 },
        ..Settings::default()
    };
    settings::save_to(&path, &invalid).unwrap();
    let loaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(loaded.settings.editor.font_size, DEFAULT_FONT_SIZE);
    assert_eq!(loaded.settings.recent.max, DEFAULT_RECENT_MAX);
}

#[test]
fn corrupt_json_returns_a_typed_error_and_keeps_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    fs::write(&path, b"{not json").unwrap();
    let error = settings::load_from(&path).unwrap_err();
    assert!(matches!(error, settings::SettingsError::Json(_)));
    let message = error.user_message();
    assert!(
        message.contains("默认设置") || message.contains("defaults are in use"),
        "unexpected settings error message: {message}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"{not json");
}

#[test]
fn unsupported_version_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    fs::write(&path, br#"{"version": 99, "theme": "dark"}"#).unwrap();
    let error = settings::load_from(&path).unwrap_err();
    assert!(matches!(
        error,
        settings::SettingsError::UnsupportedVersion(99)
    ));
}

#[test]
fn invalid_values_are_sanitized_with_warnings() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    fs::write(
        &path,
        br#"{
            "version": 1,
            "theme": "neon",
            "editor": {"font_family": "  ", "font_size": -4, "word_wrap": false},
            "recovery": {"enabled": true, "interval_secs": 0},
            "recent": {"max": 0}
        }"#,
    )
    .unwrap();
    let loaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(loaded.settings.theme, ThemeChoice::System);
    assert_eq!(loaded.settings.editor.font_family, DEFAULT_FONT_FAMILY);
    assert_eq!(loaded.settings.editor.font_size, DEFAULT_FONT_SIZE);
    assert!(!loaded.settings.editor.word_wrap);
    assert!(loaded.settings.editor.center_layout);
    assert_eq!(loaded.settings.recovery.interval_secs, 5);
    assert_eq!(loaded.settings.recent.max, DEFAULT_RECENT_MAX);
    assert!(loaded.warnings.len() >= 5);
    assert!(
        loaded
            .warnings
            .iter()
            .all(|warning| !warning.contains('\n'))
    );
}

#[test]
fn missing_fields_use_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    fs::write(&path, br#"{"version": 1}"#).unwrap();
    let loaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(loaded.settings, Settings::default());
    assert!(loaded.warnings.is_empty());
}

#[test]
fn settings_path_is_config_json() {
    assert_eq!(
        settings::settings_path()
            .file_name()
            .and_then(|name| name.to_str()),
        Some("config.json")
    );
}

#[cfg(target_os = "windows")]
#[test]
fn read_only_settings_file_is_not_replaced() {
    // The test restores the original Windows read-only bit; the Unix
    // permissions lint does not apply here.
    #![allow(clippy::permissions_set_readonly_false)]
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let original = Settings::default();
    settings::save_to(&path, &original).unwrap();
    let bytes = fs::read(&path).unwrap();

    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();

    let changed = Settings {
        theme: ThemeChoice::Dark,
        ..Settings::default()
    };
    let error = settings::save_to(&path, &changed).unwrap_err();
    assert!(matches!(
        error,
        settings::SettingsError::File(chainnote::app::file_service::FileError::ReadOnly(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(false);
    fs::set_permissions(&path, permissions).unwrap();
}

#[test]
fn write_failure_leaves_existing_settings_intact() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    settings::save_to(&path, &Settings::default()).unwrap();
    let before = fs::read(&path).unwrap();

    // A parent path that is a file cannot be created, and a directory target
    // cannot be atomically replaced; neither may corrupt the existing settings.
    let parent_file = directory.path().join("parent-file");
    fs::write(&parent_file, b"x").unwrap();
    let blocked = parent_file.join("config.json");
    let error = settings::save_to(&blocked, &Settings::default()).unwrap_err();
    assert!(matches!(
        error,
        settings::SettingsError::File(chainnote::app::file_service::FileError::Io { .. })
    ));

    let directory_target = directory.path().join("config-dir");
    fs::create_dir(&directory_target).unwrap();
    let error = settings::save_to(&directory_target, &Settings::default()).unwrap_err();
    assert!(matches!(
        error,
        settings::SettingsError::File(chainnote::app::file_service::FileError::IsDirectory(_))
    ));

    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn syntax_highlighting_setting_defaults_on_and_roundtrips_off() {
    assert!(Settings::default().editor.syntax_highlighting);

    let directory = tempfile::tempdir().unwrap();
    let legacy = directory.path().join("legacy.json");
    fs::write(
        &legacy,
        br#"{
            "version": 2,
            "editor": {
                "font_family": "Consolas",
                "font_size": 18,
                "word_wrap": false,
                "center_layout": true,
                "source_for_non_markdown": false
            }
        }"#,
    )
    .unwrap();
    let loaded = settings::load_from(&legacy).unwrap().unwrap();
    assert!(loaded.settings.editor.syntax_highlighting);
    assert!(loaded.warnings.is_empty());

    let disabled = Settings {
        editor: EditorSettings {
            syntax_highlighting: false,
            ..EditorSettings::default()
        },
        ..Settings::default()
    };
    let path = directory.path().join("config.json");
    settings::save_to(&path, &disabled).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"version\": 2"));
    assert!(text.contains("\"syntax_highlighting\": false"));
    let reloaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(reloaded.settings, disabled);
    assert!(reloaded.warnings.is_empty());
}

#[test]
fn syntax_highlighting_setting_is_wired_through_ui_and_bridge() {
    let settings = include_str!("../src/app/settings.rs");
    let window = crate::ui_source::window();
    let bridge = source_tree("src/ui_bridge");
    let row_model = source_tree("src/ui_bridge/wysiwyg");
    let po = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po").replace("\r\n", "\n");

    for needle in [
        "pub syntax_highlighting: bool",
        "syntax_highlighting: true",
        "syntax_highlighting: self.editor.syntax_highlighting",
        "syntax_highlighting: settings.editor.syntax_highlighting",
    ] {
        assert!(settings.contains(needle), "settings.rs missing {needle}");
    }
    for needle in [
        "in-out property <bool> settings-syntax-highlighting: true;",
        "label: @tr(\"Syntax highlighting\");",
        "hint: @tr(\"Code files and fenced code blocks\");",
        "label: @tr(\"Enable syntax highlighting\");",
        "checked <=> root.settings-syntax-highlighting;",
    ] {
        assert!(window.contains(needle), "app-window.slint missing {needle}");
    }
    for needle in [
        "ui.set_settings_syntax_highlighting(settings.editor.syntax_highlighting);",
        "ui.set_settings_syntax_highlighting(defaults.editor.syntax_highlighting);",
        "syntax_highlighting: ui.get_settings_syntax_highlighting(),",
        "set_syntax_highlighting(settings.editor.syntax_highlighting)",
        "else if syntax_changed",
        "wysiwyg::rebuild_preserving_source_anchor(ui, shared);",
    ] {
        assert!(bridge.contains(needle), "ui_bridge/mod.rs missing {needle}");
    }
    for needle in [
        "syntax_highlighting: bool",
        "set_syntax_highlighting",
        "ensure_source_syntax",
    ] {
        assert!(
            row_model.contains(needle),
            "wysiwyg bridge missing {needle}"
        );
    }
    for (msgid, msgstr) in [
        ("Syntax highlighting", "语法高亮"),
        ("Code files and fenced code blocks", "代码文件与围栏代码块"),
        ("Enable syntax highlighting", "启用语法高亮"),
    ] {
        let entry = format!("msgid \"{msgid}\"\nmsgstr \"{msgstr}\"");
        assert!(po.contains(&entry), "chainnote.po missing {entry}");
    }
}

#[test]
fn indent_width_setting_defaults_to_four_and_roundtrips_two() {
    assert_eq!(
        Settings::default().editor.indent_width,
        DEFAULT_INDENT_WIDTH
    );

    let directory = tempfile::tempdir().unwrap();
    let legacy = directory.path().join("legacy.json");
    fs::write(
        &legacy,
        br#"{
            "version": 2,
            "editor": {
                "font_family": "Consolas",
                "font_size": 18,
                "word_wrap": false,
                "center_layout": true,
                "source_for_non_markdown": false,
                "syntax_highlighting": false
            }
        }"#,
    )
    .unwrap();
    let loaded = settings::load_from(&legacy).unwrap().unwrap();
    assert_eq!(loaded.settings.editor.indent_width, DEFAULT_INDENT_WIDTH);
    assert!(loaded.warnings.is_empty());

    let two = Settings {
        editor: EditorSettings {
            indent_width: 2,
            ..EditorSettings::default()
        },
        ..Settings::default()
    };
    let path = directory.path().join("config.json");
    settings::save_to(&path, &two).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"indent_width\": 2"));
    let reloaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(reloaded.settings, two);
    assert!(reloaded.warnings.is_empty());
}

#[test]
fn indent_width_setting_is_wired_through_ui_and_bridge() {
    let settings = include_str!("../src/app/settings.rs");
    let window = crate::ui_source::window();
    let bridge = source_tree("src/ui_bridge");
    let row_model = source_tree("src/ui_bridge/wysiwyg");
    let po = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po").replace("\r\n", "\n");

    for needle in [
        "pub indent_width: u8",
        "indent_width: DEFAULT_INDENT_WIDTH",
        "indent_width: self.editor.indent_width",
        "indent_width: settings.editor.indent_width",
    ] {
        assert!(settings.contains(needle), "settings.rs missing {needle}");
    }
    for needle in [
        "in-out property <int> settings-indent-width: 4;",
        "label: @tr(\"Indent width\");",
        "hint: @tr(\"Spaces inserted by Tab\");",
        "text: @tr(\"2 spaces\");",
        "text: @tr(\"4 spaces\");",
        "checked: root.settings-indent-width == 2;",
        "checked: root.settings-indent-width == 4;",
    ] {
        assert!(window.contains(needle), "app-window.slint missing {needle}");
    }
    for needle in [
        "ui.set_settings_indent_width(i32::from(settings.editor.indent_width));",
        "ui.set_settings_indent_width(i32::from(defaults.editor.indent_width));",
        "indent_width: u8::try_from(ui.get_settings_indent_width())",
        "indent_changed",
        "set_indent_width(settings.editor.indent_width)",
    ] {
        assert!(bridge.contains(needle), "ui_bridge/mod.rs missing {needle}");
    }
    for needle in [
        "indent_width: u8",
        "set_indent_width",
        "indent_guides_for_row",
    ] {
        assert!(
            row_model.contains(needle),
            "wysiwyg bridge missing {needle}"
        );
    }
    for (msgid, msgstr) in [
        ("Indent width", "缩进宽度"),
        ("Spaces inserted by Tab", "Tab 插入的空格数"),
        ("2 spaces", "2 个空格"),
        ("4 spaces", "4 个空格"),
    ] {
        let entry = format!("msgid \"{msgid}\"\nmsgstr \"{msgstr}\"");
        assert!(po.contains(&entry), "chainnote.po missing {entry}");
    }
}

#[test]
fn settings_dialog_uses_two_columns_three_categories_and_fixed_actions() {
    let window = crate::ui_source::window();
    let controls = include_str!("../ui/controls.slint");
    let theme = include_str!("../ui/theme.slint");
    let bridge = include_str!("../src/ui_bridge/settings_ui.rs");
    let po = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po").replace("\r\n", "\n");
    assert!(theme.contains("setting-row-height: 48px,"));
    assert!(theme.contains("setting-row-height: length,"));
    assert!(
        controls.contains("height: Theme.metrics.setting-row-height;"),
        "settings rows must share one fixed height"
    );
    assert!(
        controls.contains("in property <bool> divider-after: true;"),
        "settings rows must expose an inset divider"
    );
    assert_eq!(
        window.matches("divider-after: false;").count(),
        3,
        "the last setting row of each category card must omit its divider"
    );
    for card in [
        "appearance-card-content",
        "editor-card-content",
        "session-card-content",
    ] {
        let start = window
            .find(&format!("{card} := VerticalLayout {{"))
            .unwrap_or_else(|| panic!("missing {card}"));
        let section = &window[start..start + 400];
        assert!(
            section.contains("padding-top: 0px;") && section.contains("padding-bottom: 0px;"),
            "{card} must not add top/bottom padding that makes the first and last rows look taller"
        );
    }

    for needle in [
        "in-out property <int> settings-category: 0;",
        "component SettingsNavItem inherits Rectangle {",
        "settings-sidebar := Rectangle {",
        "settings-content-scroll := ScrollView {",
        "settings-action-bar := Rectangle {",
        "in-out property <string> settings-version: \"\";",
        "label: @tr(\"Appearance\");",
        "label: @tr(\"Editor\");",
        "label: @tr(\"Session and recovery\");",
        "label: @tr(\"About\");",
        "root.settings-category = 0;",
        "root.settings-category = 1;",
        "root.settings-category = 2;",
        "root.settings-category = 3;",
        "if root.settings-category == 0 : Rectangle {",
        "if root.settings-category == 1 : Rectangle {",
        "if root.settings-category == 2 : Rectangle {",
        "if root.settings-category == 3 : Rectangle {",
        "text: root.settings-version;",
    ] {
        assert!(window.contains(needle), "app-window.slint missing {needle}");
    }
    let scroll_pos = window
        .find("settings-content-scroll := ScrollView {")
        .expect("settings scroll area");
    let dialog_start = window
        .find("settings-dialog := Rectangle {")
        .expect("settings dialog");
    let dialog_header = &window[dialog_start..scroll_pos];
    assert!(
        dialog_header.contains("height: 520px;"),
        "settings dialog must use a fixed height"
    );
    let body_start = window
        .find("// Classic two-column settings body")
        .expect("settings body block");
    let body_section = &window[body_start..scroll_pos];
    assert!(
        body_section.matches("max-height: 10000px;").count() >= 3,
        "settings body, sidebar and divider must be allowed to fill the height between header and action bar"
    );
    assert!(
        !window.contains("settings-category-title"),
        "the right content pane must not repeat the selected sidebar category title"
    );
    for label in ["Appearance", "Editor", "Session and recovery", "About"] {
        let needle = format!("label: @tr(\"{label}\");");
        assert_eq!(
            window.matches(&needle).count(),
            1,
            "category label {label} must appear only in the sidebar"
        );
    }
    let action_pos = window
        .find("settings-action-bar := Rectangle {")
        .expect("settings action bar");
    assert!(
        action_pos > scroll_pos,
        "settings action bar must sit outside and below the scrolling content"
    );
    let action_bar = &window[action_pos..];
    for needle in [
        "text: @tr(\"Restore defaults\");",
        "text: @tr(\"Cancel\");",
        "text: @tr(\"Apply\");",
    ] {
        assert!(
            action_bar.contains(needle),
            "settings action bar missing {needle}"
        );
    }
    assert_eq!(
        action_bar.matches("outlined: true;").count(),
        2,
        "Restore defaults and Cancel must carry a visible border"
    );
    assert!(
        bridge.contains("ui.set_settings_category(0);"),
        "open_settings must select the initial Appearance category"
    );
    assert!(
        bridge.contains("ui.set_settings_version(env!(\"CARGO_PKG_VERSION\").into());"),
        "the bridge must publish the package version to the About category"
    );
    assert!(
        po.contains("msgid \"Editor\"\nmsgstr \"编辑器\""),
        "chainnote.po missing the Editor category translation"
    );
    assert!(
        po.contains("msgid \"About\"\nmsgstr \"关于\""),
        "chainnote.po missing the About category translation"
    );
    assert!(
        po.contains("msgid \"Version\"\nmsgstr \"版本\""),
        "chainnote.po missing the Version translation"
    );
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

#[test]
fn search_result_limit_defaults_validates_and_roundtrips() {
    assert_eq!(
        Settings::default().search.max_results,
        DEFAULT_SEARCH_MAX_RESULTS
    );
    assert_eq!(DEFAULT_SEARCH_MAX_RESULTS, 1_000);
    assert_eq!(MIN_SEARCH_MAX_RESULTS, 50);
    assert_eq!(MAX_SEARCH_MAX_RESULTS, 5_000);

    let directory = tempfile::tempdir().unwrap();
    let legacy = directory.path().join("legacy.json");
    fs::write(&legacy, br#"{"version": 2, "theme": "dark"}"#).unwrap();
    let loaded = settings::load_from(&legacy).unwrap().unwrap();
    assert_eq!(
        loaded.settings.search.max_results,
        DEFAULT_SEARCH_MAX_RESULTS
    );
    assert!(loaded.warnings.is_empty());

    let invalid = Settings {
        search: SearchSettings { max_results: 1 },
        ..Settings::default()
    };
    let (sanitized, warnings) = invalid.sanitized();
    assert_eq!(sanitized.search.max_results, DEFAULT_SEARCH_MAX_RESULTS);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("search.max_results"))
    );

    let custom = Settings {
        search: SearchSettings { max_results: 2_500 },
        ..Settings::default()
    };
    let path = directory.path().join("config.json");
    settings::save_to(&path, &custom).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"search\""));
    assert!(text.contains("\"max_results\": 2500"));
    let reloaded = settings::load_from(&path).unwrap().unwrap();
    assert_eq!(reloaded.settings, custom);
    assert!(reloaded.warnings.is_empty());
}

#[test]
fn search_result_limit_setting_is_wired_through_ui_and_bridge() {
    let settings = include_str!("../src/app/settings.rs");
    let window = crate::ui_source::window();
    let bridge = source_tree("src/ui_bridge");
    let po = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po").replace("\r\n", "\n");

    for needle in [
        "pub struct SearchSettings",
        "pub max_results: usize",
        "pub const MIN_SEARCH_MAX_RESULTS: usize = 50;",
        "pub const MAX_SEARCH_MAX_RESULTS: usize = 5_000;",
        "search: SearchSettings",
    ] {
        assert!(settings.contains(needle), "settings.rs missing {needle}");
    }
    for needle in [
        "in-out property <string> settings-search-max-results: \"1000\";",
        "label: @tr(\"Search result limit\");",
        "hint: @tr(\"Matches collected before the scan stops\");",
        "text <=> root.settings-search-max-results;",
    ] {
        assert!(window.contains(needle), "app-window.slint missing {needle}");
    }
    for needle in [
        "ui.set_settings_search_max_results(settings.search.max_results.to_string().into());",
        "ui.set_settings_search_max_results(defaults.search.max_results.to_string().into());",
        "max_results: search_max_results,",
        "schedule_folder_search(ui, shared);",
    ] {
        assert!(bridge.contains(needle), "ui_bridge missing {needle}");
    }
    for (msgid, msgstr) in [
        ("Search result limit", "搜索结果上限"),
        (
            "Matches collected before the scan stops",
            "达到上限后停止扫描前最多收集的匹配数",
        ),
        (
            "Showing first {count} matches; scan stopped at the limit",
            "仅显示前 {count} 条匹配；已达上限并停止扫描",
        ),
    ] {
        let entry = format!("msgid \"{msgid}\"\nmsgstr \"{msgstr}\"");
        assert!(po.contains(&entry), "chainnote.po missing {entry}");
    }
}
