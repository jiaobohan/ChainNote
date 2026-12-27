//! Guard rails for the Slint/Rust translation catalogs.
//!
//! A missing `.po` entry silently falls back to the English source string, so
//! these tests fail before an untranslated dialog or Rust message can reach a
//! release build.

mod ui_source;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PO: &str = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po");

/// Git may check the catalog out with CRLF on Windows. Catalog assertions are
/// about entries, not line endings, so normalize before parsing.
fn normalized_po() -> String {
    PO.replace("\r\n", "\n")
}

#[test]
fn every_slint_translation_has_a_zh_cn_entry() {
    let tr = regex::Regex::new(r#"@tr\("([^"]*)""#).expect("valid @tr pattern");
    let msgid = regex::Regex::new(r#"(?m)^msgid "([^"]*)"$"#).expect("valid msgid pattern");
    let po = normalized_po();

    let translated: BTreeSet<&str> = msgid
        .captures_iter(&po)
        .filter_map(|capture| capture.get(1).map(|value| value.as_str()))
        .filter(|value| !value.is_empty())
        .collect();

    for capture in tr.captures_iter(crate::ui_source::window()) {
        let source = capture.get(1).expect("captured source string").as_str();
        assert!(
            translated.contains(source),
            "missing zh_CN translation for @tr({source:?})"
        );
    }
}

#[test]
fn zh_cn_catalog_has_no_empty_translation() {
    let po = normalized_po();
    let mut current_msgid: Option<&str> = None;
    for line in po.lines() {
        if let Some(msgid) = line.strip_prefix("msgid \"") {
            current_msgid = Some(msgid.trim_end_matches('"'));
        } else if let Some(msgstr) = line.strip_prefix("msgstr \"") {
            let msgstr = msgstr.trim_end_matches('"');
            if let Some(msgid) = current_msgid.take()
                && !msgid.is_empty()
            {
                assert!(!msgstr.is_empty(), "empty zh_CN translation for {msgid:?}");
            }
        }
    }
}

/// Two off-screen probes deliberately contain CJK glyphs to measure the
/// editor line box and CJK advance. Every other Han literal in the window
/// source must be behind `@tr(...)`.
#[test]
fn slint_sources_have_no_untranslated_chinese_literals() {
    const CJK_PROBES: [&str; 2] = [
        r"中\n中\n中\n中\n中\n中\n中\n中\n中\n中",
        "中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中",
    ];
    let literal = regex::Regex::new(r#""((?:[^"\\]|\\.)*)""#).expect("valid literal pattern");
    for capture in literal.captures_iter(crate::ui_source::window()) {
        let value = capture.get(1).expect("captured literal").as_str();
        if value
            .chars()
            .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
        {
            assert!(
                CJK_PROBES.contains(&value),
                "untranslated Chinese literal in app-window.slint: {value:?}"
            );
        }
    }
}

#[test]
fn rust_ui_sources_have_no_untranslated_chinese_literals() {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read source directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                collect(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(path);
            }
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect(&root.join("src/app"), &mut files);
    collect(&root.join("src/ui_bridge"), &mut files);
    let literal = regex::Regex::new(r#""((?:[^"\\]|\\.)*)""#).expect("valid literal pattern");
    let test_start = regex::Regex::new(r"(?m)^#\[cfg\(test\)\]\s*\n(?:pub\s+)?(?:fn|mod)\s")
        .expect("valid test module pattern");
    for path in files {
        // Split-out unit-test modules contain fixture literals, not UI strings.
        if path
            .components()
            .any(|component| component.as_os_str() == "tests")
            || path.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                name == "tests.rs" || name.ends_with("_tests.rs")
            })
        {
            continue;
        }
        if path.file_name().is_some_and(|name| name == "i18n.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("read Rust source");
        let source = test_start
            .find(&source)
            .map_or(source.as_str(), |match_| &source[..match_.start()]);
        for (line_number, line) in source.lines().enumerate() {
            let code = line.split("//").next().unwrap_or(line);
            for capture in literal.captures_iter(code) {
                let value = capture.get(1).expect("captured literal").as_str();
                if value
                    .chars()
                    .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
                {
                    panic!(
                        "untranslated Chinese literal in {}:{}: {value:?}",
                        path.display(),
                        line_number + 1
                    );
                }
            }
        }
    }
}

#[test]
fn language_setting_is_wired_through_settings_and_the_dialog() {
    let settings = include_str!("../src/app/settings.rs");
    assert!(settings.contains("pub language: Language"));
    assert!(settings.contains("pub const SETTINGS_VERSION: u32 = 2"));
    assert!(crate::ui_source::window().contains("settings-language-mode"));
    assert!(crate::ui_source::window().contains("settings-language-menu-visible"));
    assert!(crate::ui_source::window().contains("language-select := SelectButton"));
    assert!(crate::ui_source::window().contains("label: @tr(\"Language\")"));
    assert!(crate::ui_source::window().contains("text: @tr(\"Simplified Chinese\")"));
    assert!(PO.contains("msgid \"Language\""));
}

#[test]
fn source_and_wysiwyg_mode_labels_are_translated() {
    let po = normalized_po();
    for text in ["Src", "Source", "Wys", "Wysiwyg"] {
        assert!(
            crate::ui_source::window().contains(&format!("@tr(\"{text}\")")),
            "missing @tr for {text}"
        );
        assert!(
            po.contains(&format!("msgid \"{text}\"")),
            "missing .po entry for {text}"
        );
    }
    assert!(po.contains("msgid \"Wys\"\nmsgstr \"渲染\""));
    assert!(po.contains("msgid \"Wysiwyg\"\nmsgstr \"渲染\""));
    assert!(!po.contains("所见即所得"));
}
