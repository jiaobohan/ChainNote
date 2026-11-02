//! Mapping between the full document and the line window shown by Slint.
//!
//! ADR-0001 keeps the complete document in [`crate::core::document::Document`]
//! and only hands a bounded slice of lines to the native text control. This
//! module is the single implementation of that slice's byte range, local/global
//! offset conversion, and window-edit application.

use std::ops::Range;

use crate::core::document::Document;
use crate::core::history::Edit;

/// A replacement produced by diffing window text against the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowDiff {
    /// Global edit to apply to the full document.
    pub edit: Edit,
    /// Number of lines in the replacement window text.
    pub line_count: usize,
}

/// A contiguous range of lines loaded into the editor control.
///
/// `start_line` is 1-based to match [`crate::core::document::LineIndex`].
/// The window text excludes the newline after the last line, mirroring
/// [`crate::core::document::LineIndex::line_end`]. Applying an edit replaces
/// exactly that byte range, so the separator before the next line is preserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorWindow {
    start_line: usize,
    line_count: usize,
}

impl EditorWindow {
    /// Create a window starting at `start_line`, clamped to the document.
    pub fn at_line(document: &Document, start_line: usize, max_lines: usize) -> Self {
        let total_lines = document.line_index().line_count();
        let max_lines = max_lines.max(1);
        let start_line = start_line.clamp(1, total_lines);
        let line_count = max_lines.min(total_lines - start_line + 1);
        Self {
            start_line,
            line_count,
        }
    }

    /// Create a window that contains `line`, as close to its centre as possible.
    pub fn around_line(document: &Document, line: usize, max_lines: usize) -> Self {
        let total_lines = document.line_index().line_count();
        let max_lines = max_lines.max(1).min(total_lines);
        let line = line.clamp(1, total_lines);
        let before = max_lines / 2;
        let max_start = total_lines - max_lines + 1;
        let start_line = line.saturating_sub(before).clamp(1, max_start);
        Self {
            start_line,
            line_count: max_lines,
        }
    }

    /// Create a window from an already validated line range.
    pub(crate) fn from_parts(start_line: usize, line_count: usize) -> Self {
        Self {
            start_line: start_line.max(1),
            line_count: line_count.max(1),
        }
    }

    /// First line in the window (1-based).
    pub fn start_line(self) -> usize {
        self.start_line
    }

    /// Number of lines loaded in the window.
    pub fn line_count(self) -> usize {
        self.line_count
    }

    /// Last line in the window (1-based, inclusive).
    pub fn last_line(self) -> usize {
        self.start_line + self.line_count - 1
    }

    /// Exclusive line number immediately after the window.
    pub fn end_line(self) -> usize {
        self.start_line + self.line_count
    }

    /// Byte range of the window's text in the full document.
    pub fn byte_range(self, document: &Document) -> Range<usize> {
        let line_index = document.line_index();
        let text_len = document.text().len();
        let start = line_index.line_start(self.start_line).unwrap_or(text_len);
        let end = if self.end_line() <= line_index.line_count() {
            line_index
                .line_start(self.end_line())
                .unwrap_or(text_len)
                .saturating_sub(1)
        } else {
            text_len
        };
        start.min(end)..end
    }

    /// The window's text, excluding the newline after its last line.
    pub fn text(self, document: &Document) -> &str {
        let range = self.byte_range(document);
        document.text().get(range).unwrap_or_default()
    }

    /// Convert a window-local byte offset to a global document offset.
    ///
    /// Returns `None` when `local` is outside the window text or not on a
    /// UTF-8 character boundary.
    pub fn local_to_global(self, document: &Document, local: usize) -> Option<usize> {
        let range = self.byte_range(document);
        let text = document.text();
        if local > range.len() || !text.is_char_boundary(range.start + local) {
            return None;
        }
        Some(range.start + local)
    }

    /// Convert a global document offset to a window-local byte offset.
    ///
    /// The end offset of the window is valid (it is the caret position before
    /// the newline that separates the window from the next line).
    pub fn global_to_local(self, document: &Document, global: usize) -> Option<usize> {
        let range = self.byte_range(document);
        if global < range.start || global > range.end {
            return None;
        }
        if !document.text().is_char_boundary(global) {
            return None;
        }
        Some(global - range.start)
    }

    /// Apply replacement text coming from the editor control.
    ///
    /// Returns `true` only when the full document changed. The window's line
    /// count is updated from the replacement text so the next mapping is
    /// correct.
    pub fn apply_text(self, document: &mut Document, text: &str) -> bool {
        self.updated(document, text).is_some()
    }

    /// Diff replacement text against the current window without mutating the
    /// document. Returns `None` when the text is unchanged.
    pub fn diff(self, document: &Document, text: &str) -> Option<WindowDiff> {
        let old = self.text(document);
        if old == text {
            return None;
        }
        let prefix = common_prefix_len(old, text);
        let suffix = common_suffix_len(&old[prefix..], &text[prefix..]);
        let old_end = old.len().saturating_sub(suffix);
        let new_end = text.len().saturating_sub(suffix);
        let start = self.byte_range(document).start + prefix;
        Some(WindowDiff {
            edit: Edit {
                range: start..start + old_end.saturating_sub(prefix),
                removed: old[prefix..old_end].to_owned(),
                inserted: text[prefix..new_end].to_owned(),
            },
            line_count: text.split('\n').count().max(1),
        })
    }

    /// Apply replacement text and return the new window on success.
    pub fn updated(self, document: &mut Document, text: &str) -> Option<Self> {
        let diff = self.diff(document, text)?;
        if !document.replace_range(diff.edit.range.clone(), &diff.edit.inserted) {
            return None;
        }
        Some(Self::from_parts(self.start_line, diff.line_count))
    }

    /// Whether `global` is inside this window's byte range (including its end).
    pub fn contains_offset(self, document: &Document, global: usize) -> bool {
        self.global_to_local(document, global).is_some()
    }
}

fn common_prefix_len(left: &str, right: &str) -> usize {
    let max = left.len().min(right.len());
    let mut prefix = 0;
    while prefix < max && left.as_bytes()[prefix] == right.as_bytes()[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!left.is_char_boundary(prefix) || !right.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    prefix
}

fn common_suffix_len(left: &str, right: &str) -> usize {
    let max = left.len().min(right.len());
    let mut suffix = 0;
    while suffix < max
        && left.as_bytes()[left.len() - 1 - suffix] == right.as_bytes()[right.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while suffix > 0
        && (!left.is_char_boundary(left.len() - suffix)
            || !right.is_char_boundary(right.len() - suffix))
    {
        suffix -= 1;
    }
    suffix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> Document {
        Document::from_text(text.to_owned())
    }

    #[test]
    fn at_line_clamps_to_document() {
        let document = document("a\nb\nc\nd\ne\n");
        assert_eq!(
            EditorWindow::at_line(&document, 1, 3),
            EditorWindow {
                start_line: 1,
                line_count: 3
            }
        );
        assert_eq!(EditorWindow::at_line(&document, 5, 3).start_line(), 5);
        assert_eq!(EditorWindow::at_line(&document, 5, 3).line_count(), 2);
        assert_eq!(EditorWindow::at_line(&document, 99, 3).start_line(), 6);
        assert_eq!(EditorWindow::at_line(&document, 99, 3).line_count(), 1);
    }

    #[test]
    fn around_line_centres_and_clamps() {
        let document = document("1\n2\n3\n4\n5\n6");
        assert_eq!(EditorWindow::around_line(&document, 1, 3).start_line(), 1);
        assert_eq!(EditorWindow::around_line(&document, 3, 3).start_line(), 2);
        assert_eq!(EditorWindow::around_line(&document, 6, 3).start_line(), 4);
        assert_eq!(EditorWindow::around_line(&document, 99, 3).start_line(), 4);
    }

    #[test]
    fn byte_range_excludes_the_separator_after_the_last_line() {
        let document = document("a\nb\nc\nd");
        let window = EditorWindow::at_line(&document, 2, 2);
        assert_eq!(window.text(&document), "b\nc");
        assert_eq!(window.byte_range(&document), 2..5);
        assert_eq!(window.last_line(), 3);
        assert_eq!(window.end_line(), 4);
    }

    #[test]
    fn trailing_newline_creates_a_final_empty_line_in_the_window() {
        let document = document("a\nb\n");
        let window = EditorWindow::at_line(&document, 1, 500);
        assert_eq!(window.line_count(), 3);
        assert_eq!(window.text(&document), "a\nb\n");
        assert_eq!(window.byte_range(&document), 0..4);
    }

    #[test]
    fn empty_document_window_is_empty() {
        let document = document("");
        let window = EditorWindow::at_line(&document, 1, 500);
        assert_eq!(window.start_line(), 1);
        assert_eq!(window.line_count(), 1);
        assert_eq!(window.text(&document), "");
        assert_eq!(window.byte_range(&document), 0..0);
    }

    #[test]
    fn local_and_global_offsets_round_trip() {
        let document = document("a\nbc\nd");
        let window = EditorWindow::at_line(&document, 2, 1);
        assert_eq!(window.text(&document), "bc");
        for local in 0..=2 {
            let global = window.local_to_global(&document, local).unwrap();
            assert_eq!(global, 2 + local);
            assert_eq!(window.global_to_local(&document, global), Some(local));
        }
        assert_eq!(window.local_to_global(&document, 2), Some(4));
        assert_eq!(window.local_to_global(&document, 3), None);
        assert_eq!(window.global_to_local(&document, 1), None);
        assert_eq!(window.global_to_local(&document, 5), None);
    }

    #[test]
    fn local_offsets_must_be_character_boundaries() {
        let document = document("a😀b");
        let window = EditorWindow::at_line(&document, 1, 1);
        assert_eq!(window.local_to_global(&document, 1), Some(1));
        assert_eq!(window.local_to_global(&document, 2), None);
        assert_eq!(window.local_to_global(&document, 3), None);
        assert_eq!(window.local_to_global(&document, 4), None);
        assert_eq!(window.local_to_global(&document, 5), Some(5));
    }

    #[test]
    fn apply_text_inserts_lines_without_duplicating_the_separator() {
        let mut document = document("a\nb\nc\nd");
        let window = EditorWindow::at_line(&document, 2, 2);
        assert!(window.apply_text(&mut document, "b\nB\nc"));
        assert_eq!(document.text(), "a\nb\nB\nc\nd");
    }

    #[test]
    fn updated_returns_window_with_new_line_count() {
        let mut document = document("a\nb\nc\nd");
        let window = EditorWindow::at_line(&document, 2, 2);
        let window = window.updated(&mut document, "b\nB\nc").unwrap();
        assert_eq!(window.start_line(), 2);
        assert_eq!(window.line_count(), 3);
        assert_eq!(window.text(&document), "b\nB\nc");
    }

    #[test]
    fn apply_text_removes_lines_and_preserves_surrounding_text() {
        let mut document = document("a\nb\nc\nd\ne");
        let window = EditorWindow::at_line(&document, 2, 3);
        assert_eq!(window.text(&document), "b\nc\nd");
        assert!(window.apply_text(&mut document, "b\nd"));
        assert_eq!(document.text(), "a\nb\nd\ne");
    }

    #[test]
    fn applying_identical_text_is_a_no_op() {
        let mut document = document("a\nb\nc");
        let window = EditorWindow::at_line(&document, 2, 1);
        let revision = document.revision();
        assert!(!window.apply_text(&mut document, "b"));
        assert_eq!(document.revision(), revision);
        assert_eq!(document.text(), "a\nb\nc");
    }

    #[test]
    fn replacing_the_whole_window_can_leave_an_empty_line() {
        let mut document = document("a\nb\nc");
        let window = EditorWindow::at_line(&document, 1, 2);
        assert!(window.apply_text(&mut document, ""));
        assert_eq!(document.text(), "\nc");
    }

    #[test]
    fn diff_reports_the_minimal_global_edit_and_line_count() {
        let document = document("a\nb\nc\nd");
        let window = EditorWindow::at_line(&document, 2, 2);

        let diff = window.diff(&document, "b\nB\nnew\nc").unwrap();
        assert_eq!(diff.edit.range, 4..4);
        assert_eq!(diff.edit.removed, "");
        assert_eq!(diff.edit.inserted, "B\nnew\n");
        assert_eq!(diff.line_count, 4);
        assert_eq!(window.diff(&document, "b\nc"), None);
    }

    #[test]
    fn diff_handles_deletions_and_utf8_boundaries() {
        let document = document("a😀b\nc");
        let window = EditorWindow::at_line(&document, 1, 2);

        let diff = window.diff(&document, "a😀\nc").unwrap();
        assert_eq!(diff.edit.range, 5..6);
        assert_eq!(diff.edit.removed, "b");
        assert_eq!(diff.edit.inserted, "");
        assert_eq!(diff.line_count, 2);

        let diff = window.diff(&document, "a😀c\nc").unwrap();
        assert_eq!(diff.edit.range, 5..6);
        assert_eq!(diff.edit.removed, "b");
        assert_eq!(diff.edit.inserted, "c");
    }

    #[test]
    fn from_parts_keeps_window_bounds_valid() {
        let window = EditorWindow::from_parts(0, 0);
        assert_eq!(window.start_line(), 1);
        assert_eq!(window.line_count(), 1);
    }
}
