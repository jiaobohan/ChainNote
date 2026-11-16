//! Short text previews for the folder-document child panel.
//!
//! Previews are read through `app::file_service` with a bounded prefix read;
//! the UI never parses a whole file or retries a failed/empty child. The
//! algorithm collapses whitespace so the 50-character budget describes visible
//! content rather than indentation or blank lines.

use std::path::Path;

use crate::app::file_service;

/// Number of visible Unicode scalar values shown in one child preview.
pub const PREVIEW_CHAR_LIMIT: usize = 50;
/// Maximum bytes read from a child file for one preview.
pub const PREVIEW_READ_BYTES: usize = 4 * 1024;

/// Load a bounded preview for a child node.
///
/// Missing, unreadable and binary files return `None`; preview failures are
/// intentionally silent and never replace the active document's error strip.
pub fn load(path: &Path) -> Option<String> {
    let text = file_service::read_prefix(path, PREVIEW_READ_BYTES).ok()?;
    let preview = collapse_whitespace(&text);
    (!preview.is_empty()).then_some(preview)
}

/// Collapse runs of whitespace and return the first `PREVIEW_CHAR_LIMIT`
/// visible Unicode scalar values.
pub fn collapse_whitespace(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut preview = String::new();
    let mut count = 0;
    let mut pending_space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space = !preview.is_empty();
            continue;
        }
        if pending_space {
            if count >= PREVIEW_CHAR_LIMIT {
                break;
            }
            preview.push(' ');
            count += 1;
            pending_space = false;
        }
        if count >= PREVIEW_CHAR_LIMIT {
            break;
        }
        preview.push(character);
        count += 1;
    }
    while preview.ends_with(' ') {
        preview.pop();
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn collapses_whitespace_and_limits_visible_characters() {
        assert_eq!(
            collapse_whitespace("  # Title\n\n first   line\tbody  "),
            "# Title first line body"
        );
        assert_eq!(collapse_whitespace("# 中文标题\n正文"), "# 中文标题 正文");
        assert_eq!(collapse_whitespace(" \n\t "), "");
        assert_eq!(collapse_whitespace("abcdefghij",).chars().count(), 10);
        let fifty = "字".repeat(60);
        let preview = collapse_whitespace(&fifty);
        assert_eq!(preview.chars().count(), PREVIEW_CHAR_LIMIT);
    }

    #[test]
    fn load_returns_a_bounded_preview_and_strips_a_bom() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.md");
        fs::write(&path, "\u{feff}# 标题\n\n第一行正文".as_bytes()).unwrap();
        assert_eq!(load(&path).as_deref(), Some("# 标题 第一行正文"));
    }

    #[test]
    fn missing_and_binary_children_have_no_preview() {
        let directory = tempfile::tempdir().unwrap();
        assert!(load(&directory.path().join("missing.md")).is_none());

        let binary = directory.path().join("binary.bin");
        fs::write(&binary, [0xFF, 0xFE, 0xFD]).unwrap();
        assert!(load(&binary).is_none());

        let directory_target = directory.path().join("folder.md");
        fs::create_dir(&directory_target).unwrap();
        assert!(load(&directory_target).is_none());
    }

    #[test]
    fn prefix_reads_keep_text_before_a_cut_multibyte_character() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unicode.md");
        fs::write(&path, "abc😀def".as_bytes()).unwrap();
        assert_eq!(file_service::read_prefix(&path, 5).unwrap(), "abc");
    }

    #[test]
    fn prefix_reads_do_not_require_the_whole_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("large.md");
        let mut text = "prefix ".to_owned();
        text.push_str(&"x".repeat(PREVIEW_READ_BYTES * 4));
        fs::write(&path, text.as_bytes()).unwrap();
        let prefix = file_service::read_prefix(&path, 32).unwrap();
        assert_eq!(prefix.len(), 32);
        assert!(prefix.starts_with("prefix "));
    }
}
