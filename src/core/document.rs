//! UI- and filesystem-independent document model.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::core::encoding::SourceEncoding;

/// The newline style used when a document is written back to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    /// Unix-style `\n`.
    #[default]
    Lf,
    /// Windows-style `\r\n`.
    Crlf,
}

impl LineEnding {
    /// The byte sequence used by this line ending.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }

    /// A short label suitable for a status bar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }
}

/// A 1-based line/column position.
///
/// Columns count Unicode scalar values (`char`), not bytes and not grapheme
/// clusters. This is the M1 contract; changing it requires updating the
/// tests and the UI bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    pub line: usize,
    pub column: usize,
}

impl LineCol {
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// Metadata and normalized text returned by the file service.
///
/// `text` is guaranteed by the file service to use `\n` internally. The type
/// lives in `core` (rather than `app`) so that `Document` can accept it
/// without `core` depending on `app`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileContent {
    pub text: String,
    pub line_ending: LineEnding,
    pub has_bom: bool,
    pub mixed_line_endings: bool,
    /// Source encoding detected by the file service. Non-UTF-8 content is
    /// decoded for display only.
    pub encoding: SourceEncoding,
    /// Malformed byte sequences replaced with U+FFFD during decoding.
    pub decode_errors: usize,
}

/// The content to serialize through [`crate::app::file_service::write_atomic`].
#[derive(Debug, Clone, Copy)]
pub struct SaveContent<'a> {
    pub text: &'a str,
    pub line_ending: LineEnding,
    pub has_bom: bool,
}

/// Precomputed line start offsets for a normalized (`\n`-only) text.
///
/// `line_starts` always contains `0`, even for an empty document. A trailing
/// newline therefore creates a final empty line, as required by M1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    line_starts: Vec<usize>,
    text_len: usize,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut line_starts = Vec::with_capacity(text.bytes().filter(|b| *b == b'\n').count() + 1);
        line_starts.push(0);
        for (offset, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(offset + 1);
            }
        }
        Self {
            line_starts,
            text_len: text.len(),
        }
    }

    /// Number of lines. An empty document has one line; a document ending in
    /// `\n` has one more line than it has newline characters.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Byte length of the text this index was built for.
    pub fn text_len(&self) -> usize {
        self.text_len
    }

    /// The raw line start offsets, in ascending order.
    pub fn line_starts(&self) -> &[usize] {
        &self.line_starts
    }

    /// 1-based line start byte offset.
    pub fn line_start(&self, line: usize) -> Option<usize> {
        line.checked_sub(1)
            .and_then(|index| self.line_starts.get(index).copied())
    }

    /// Text of a 1-based line, excluding its `\n` terminator.
    pub fn line_text<'a>(&self, text: &'a str, line: usize) -> Option<&'a str> {
        debug_assert_eq!(text.len(), self.text_len);
        let start = self.line_start(line)?;
        let end = self.line_end(line)?;
        text.get(start..end)
    }

    /// Convert a UTF-8 byte offset into a 1-based line/column.
    ///
    /// Returns `None` for offsets past the end of the text or offsets that are
    /// not on a UTF-8 character boundary.
    pub fn line_col(&self, text: &str, byte_offset: usize) -> Option<LineCol> {
        debug_assert_eq!(text.len(), self.text_len);
        if byte_offset > text.len() || !text.is_char_boundary(byte_offset) {
            return None;
        }

        let line_index = self
            .line_starts
            .partition_point(|start| *start <= byte_offset)
            .saturating_sub(1);
        let line_start = self.line_starts[line_index];
        let column = text[line_start..byte_offset].chars().count() + 1;
        Some(LineCol::new(line_index + 1, column))
    }

    /// Convert a 1-based line/column into a UTF-8 byte offset.
    ///
    /// A column immediately after the last character of a line is valid and
    /// points at the line's terminating `\n` (or at the end of the text).
    /// Returns `None` for out-of-range lines or columns.
    pub fn byte_offset(&self, text: &str, line: usize, column: usize) -> Option<usize> {
        debug_assert_eq!(text.len(), self.text_len);
        let start = self.line_start(line)?;
        let end = self.line_end(line)?;
        if column == 0 {
            return None;
        }

        let mut offset = start;
        let mut current_column = 1;
        for character in text.get(start..end)?.chars() {
            if current_column == column {
                return Some(offset);
            }
            offset += character.len_utf8();
            current_column += 1;
        }

        (current_column == column).then_some(end)
    }

    fn line_end(&self, line: usize) -> Option<usize> {
        self.line_start(line)?;
        Some(
            self.line_starts
                .get(line)
                .map_or(self.text_len, |next_start| next_start - 1),
        )
    }

    /// Update the index after one in-place ranged replacement.
    ///
    /// Only line starts inside the replaced range are removed, new starts in
    /// the replacement are inserted, and later starts are shifted by the byte
    /// delta. This keeps editing O(edited range + shifted line table) instead
    /// of rescanning the whole document for every keystroke.
    pub(crate) fn apply_edit(&mut self, range: Range<usize>, replacement: &str) {
        debug_assert!(range.start <= range.end);
        debug_assert!(range.end <= self.text_len);

        let removed = range.end - range.start;
        let added = replacement.len();
        let delta = added as isize - removed as isize;

        // Keep the line start at `range.start`; remove starts created by
        // newlines inside the replaced range (including one at its end).
        let keep = self
            .line_starts
            .partition_point(|start| *start <= range.start);
        let remove_end = self
            .line_starts
            .partition_point(|start| *start <= range.end);
        self.line_starts.drain(keep..remove_end);

        let inserted_starts = replacement
            .bytes()
            .enumerate()
            .filter_map(|(offset, byte)| (byte == b'\n').then_some(range.start + offset + 1))
            .collect::<Vec<_>>();

        for start in &mut self.line_starts[keep..] {
            *start = (*start as isize + delta) as usize;
        }
        self.line_starts.splice(keep..keep, inserted_starts);
        self.text_len = (self.text_len as isize + delta) as usize;
    }
}

/// An open document: normalized text plus path, revision and encoding metadata.
///
/// The internal text always uses `\n`. `revision` is bumped only when the text
/// actually changes; `saved_revision` is the revision most recently written to
/// disk. BOM flags are metadata and deliberately do not affect dirty state.
#[derive(Debug, Clone)]
pub struct Document {
    /// Copy-on-write text storage: folder search snapshots share this buffer
    /// without copying on the UI thread; the first edit while a snapshot is
    /// alive clones the text once.
    text: Arc<String>,
    path: Option<PathBuf>,
    revision: u64,
    saved_revision: u64,
    line_ending: LineEnding,
    has_bom: bool,
    mixed_line_endings: bool,
    /// Encoding detected from the source bytes. The strict UTF-8 path keeps
    /// this equal to `display_encoding`.
    source_encoding: SourceEncoding,
    /// Encoding currently used to decode the display text. A manual display
    /// override can differ from `source_encoding` for non-UTF-8 documents.
    display_encoding: SourceEncoding,
    decode_errors: usize,
    line_index: LineIndex,
    char_count: usize,
}

impl Default for Document {
    fn default() -> Self {
        Self::untitled()
    }
}

impl Document {
    /// Create an empty, unmodified, path-less document.
    pub fn untitled() -> Self {
        Self::from_text(String::new())
    }

    /// Create an in-memory document with default metadata.
    pub fn from_text(text: String) -> Self {
        let line_index = LineIndex::new(&text);
        let char_count = text.chars().count();
        let text = Arc::new(text);
        Self {
            text,
            path: None,
            revision: 0,
            saved_revision: 0,
            line_ending: LineEnding::Lf,
            has_bom: false,
            mixed_line_endings: false,
            source_encoding: SourceEncoding::Utf8,
            display_encoding: SourceEncoding::Utf8,
            decode_errors: 0,
            line_index,
            char_count,
        }
    }

    /// Create a clean, empty document bound to `path` without touching disk.
    ///
    /// This is used for folder nodes whose same-name Markdown note does not
    /// exist yet. Closing the document without editing does not create the
    /// file; the first save writes it through the normal atomic save path only
    /// when the text has content. Saving blank text to a folder note removes
    /// an existing note instead of writing an empty file.
    pub fn empty_at(path: PathBuf) -> Self {
        let text = String::new();
        let line_index = LineIndex::new(&text);
        Self {
            text: Arc::new(text),
            path: Some(path),
            revision: 0,
            saved_revision: 0,
            line_ending: LineEnding::Lf,
            has_bom: false,
            mixed_line_endings: false,
            source_encoding: SourceEncoding::Utf8,
            display_encoding: SourceEncoding::Utf8,
            decode_errors: 0,
            line_index,
            char_count: 0,
        }
    }

    /// Create a clean document from a successfully read file.
    pub fn from_file(path: PathBuf, content: FileContent) -> Self {
        let source_encoding = content.encoding;
        Self::from_file_with_source_encoding(path, source_encoding, content)
    }

    /// Create a clean document from a display decode whose detected source
    /// encoding may differ from the active display encoding (manual switch).
    pub fn from_file_with_source_encoding(
        path: PathBuf,
        source_encoding: SourceEncoding,
        content: FileContent,
    ) -> Self {
        let line_index = LineIndex::new(&content.text);
        let char_count = content.text.chars().count();
        Self {
            text: Arc::new(content.text),
            path: Some(path),
            revision: 0,
            saved_revision: 0,
            line_ending: content.line_ending,
            has_bom: content.has_bom,
            mixed_line_endings: content.mixed_line_endings,
            source_encoding,
            display_encoding: content.encoding,
            decode_errors: content.decode_errors,
            line_index,
            char_count,
        }
    }

    /// Create a dirty document from a crash-recovery draft.
    ///
    /// The draft keeps the original path when present but starts with a save
    /// point older than its revision, so the user must explicitly save. This
    /// is the only constructor that creates a dirty document.
    pub fn from_draft(
        path: Option<PathBuf>,
        text: String,
        line_ending: LineEnding,
        has_bom: bool,
        mixed_line_endings: bool,
    ) -> Self {
        let line_index = LineIndex::new(&text);
        let char_count = text.chars().count();
        let text = Arc::new(text);
        Self {
            text,
            path,
            revision: 1,
            saved_revision: 0,
            line_ending,
            has_bom,
            mixed_line_endings,
            source_encoding: SourceEncoding::Utf8,
            display_encoding: SourceEncoding::Utf8,
            decode_errors: 0,
            line_index,
            char_count,
        }
    }

    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// A reference-counted, immutable snapshot of the current text.
    ///
    /// Cloning the returned handle is O(1) and does not copy the document;
    /// folder search uses this to scan dirty editor buffers on its worker.
    pub fn text_snapshot(&self) -> Arc<String> {
        Arc::clone(&self.text)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn saved_revision(&self) -> u64 {
        self.saved_revision
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn has_bom(&self) -> bool {
        self.has_bom
    }

    pub fn mixed_line_endings(&self) -> bool {
        self.mixed_line_endings
    }

    /// Source encoding detected when the document was loaded from disk.
    pub fn source_encoding(&self) -> SourceEncoding {
        self.source_encoding
    }

    /// Encoding currently used to decode the display text.
    pub fn display_encoding(&self) -> SourceEncoding {
        self.display_encoding
    }

    /// Whether the active display encoding was manually chosen and differs
    /// from the detected source encoding.
    pub fn is_display_encoding_manual(&self) -> bool {
        self.display_encoding != self.source_encoding
    }

    /// True when non-UTF-8 source bytes make the document display-only.
    pub fn is_encoding_read_only(&self) -> bool {
        self.source_encoding.is_read_only()
    }

    /// Number of malformed source byte sequences replaced during decoding.
    pub fn decode_errors(&self) -> usize {
        self.decode_errors
    }

    pub fn line_index(&self) -> &LineIndex {
        &self.line_index
    }

    /// Number of Unicode scalar values in the document.
    ///
    /// Kept in sync with [`Document::replace_range`] so the status bar does
    /// not rescan the whole document on every keystroke.
    pub fn char_count(&self) -> usize {
        self.char_count
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Replace the full document text.
    ///
    /// Returns `true` only if the content actually changed. Replacing with
    /// identical text is a no-op and does not bump the revision.
    pub fn replace_all(&mut self, text: String) -> bool {
        if self.text.as_str() == text {
            return false;
        }
        self.text = Arc::new(text);
        self.rebuild_after_change();
        self.char_count = self.text.chars().count();
        true
    }

    /// Replace a byte range with new text.
    ///
    /// Returns `true` only when the document changed. The range must be valid
    /// and start/end on UTF-8 character boundaries; invalid ranges are treated
    /// as no-ops so callers can safely clamp stale UI offsets first.
    pub fn replace_range(&mut self, range: Range<usize>, text: &str) -> bool {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
            || self.text.get(range.clone()) == Some(text)
        {
            return false;
        }
        let removed_chars = self.text[range.clone()].chars().count();
        let inserted_chars = text.chars().count();
        self.line_index.apply_edit(range.clone(), text);
        Arc::make_mut(&mut self.text).replace_range(range, text);
        self.char_count = self.char_count - removed_chars + inserted_chars;
        self.revision = self.revision.saturating_add(1);
        true
    }

    fn rebuild_after_change(&mut self) {
        self.line_index = LineIndex::new(&self.text);
        self.revision = self.revision.saturating_add(1);
    }

    /// Mark the current revision as successfully saved.
    ///
    /// A successful save writes a single newline style, so a previously mixed
    /// document is no longer mixed after this call.
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
        self.mixed_line_endings = false;
    }

    /// Mark the current revision as saved under a new path.
    pub fn mark_saved_as(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.mark_saved();
    }

    /// Change the path after a filesystem rename.
    ///
    /// Text, revision, dirty state and line-ending metadata are unchanged; only
    /// subsequent saves use the new location.
    pub fn rename_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    /// Set the revision used for history/save-point bookkeeping.
    ///
    /// Only [`crate::core::history::EditHistory`] should move the revision
    /// backwards (undo). Normal edits must keep using [`Self::replace_range`].
    pub(crate) fn set_revision(&mut self, revision: u64) {
        self.revision = revision;
    }

    /// Metadata needed to write this document through the file service.
    pub fn save_content(&self) -> SaveContent<'_> {
        SaveContent {
            text: self.text.as_str(),
            line_ending: self.line_ending,
            has_bom: self.has_bom,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_snapshot_shares_storage_and_edits_copy_on_write() {
        let mut document = Document::from_text("alpha\nbeta".to_owned());
        let snapshot = document.text_snapshot();
        assert!(Arc::ptr_eq(&snapshot, &document.text_snapshot()));
        assert_eq!(snapshot.as_str(), "alpha\nbeta");
        assert!(document.replace_range(0..5, "gamma"));
        assert_eq!(snapshot.as_str(), "alpha\nbeta");
        assert_eq!(document.text(), "gamma\nbeta");
        assert!(!Arc::ptr_eq(&snapshot, &document.text_snapshot()));
        assert!(document.replace_all("next".to_owned()));
        assert_eq!(snapshot.as_str(), "alpha\nbeta");
        assert_eq!(document.text(), "next");
    }

    #[test]
    fn untitled_document_is_clean_with_one_empty_line() {
        let document = Document::untitled();
        assert_eq!(document.text(), "");
        assert_eq!(document.path(), None);
        assert!(!document.is_dirty());
        assert_eq!(document.revision(), 0);
        assert_eq!(document.saved_revision(), 0);
        assert_eq!(document.line_ending(), LineEnding::Lf);
        assert!(!document.has_bom());
        assert!(!document.mixed_line_endings());
        assert_eq!(document.line_index().line_count(), 1);
        assert_eq!(
            document.line_index().line_col(document.text(), 0),
            Some(LineCol::new(1, 1))
        );
    }

    #[test]
    fn replace_all_tracks_revision_and_dirty_state() {
        let mut document = Document::untitled();
        assert!(document.replace_all("hello".to_owned()));
        assert_eq!(document.revision(), 1);
        assert!(document.is_dirty());

        assert!(!document.replace_all("hello".to_owned()));
        assert_eq!(document.revision(), 1);

        assert!(document.replace_all("hello\nworld\n".to_owned()));
        assert_eq!(document.revision(), 2);
        assert_eq!(document.line_index().line_count(), 3);

        document.mark_saved();
        assert_eq!(document.saved_revision(), 2);
        assert!(!document.is_dirty());

        assert!(document.replace_all("changed".to_owned()));
        assert!(document.is_dirty());
    }

    #[test]
    fn mark_saved_as_updates_path_and_clears_mixed_flag() {
        let content = FileContent {
            text: "a\nb\n".to_owned(),
            line_ending: LineEnding::Lf,
            has_bom: false,
            mixed_line_endings: true,
            encoding: SourceEncoding::Utf8,
            decode_errors: 0,
        };
        let mut document = Document::from_file(PathBuf::from("old.md"), content);
        assert!(document.mixed_line_endings());
        document.mark_saved_as(PathBuf::from("new.md"));
        assert_eq!(document.path(), Some(Path::new("new.md")));
        assert!(!document.mixed_line_endings());
        assert!(!document.is_dirty());
    }

    #[test]
    fn from_file_preserves_encoding_metadata() {
        let content = FileContent {
            text: "first\nsecond\n".to_owned(),
            line_ending: LineEnding::Crlf,
            has_bom: true,
            mixed_line_endings: false,
            encoding: SourceEncoding::Utf8,
            decode_errors: 0,
        };
        let document = Document::from_file(PathBuf::from("notes.md"), content);
        assert_eq!(document.path(), Some(Path::new("notes.md")));
        assert_eq!(document.line_ending(), LineEnding::Crlf);
        assert!(document.has_bom());
        assert!(!document.mixed_line_endings());
        assert!(!document.is_dirty());
        assert_eq!(document.save_content().text, "first\nsecond\n");
    }

    #[test]
    fn manual_display_encoding_keeps_detected_source_encoding() {
        let content = FileContent {
            text: "decoded\n".to_owned(),
            line_ending: LineEnding::Lf,
            has_bom: false,
            mixed_line_endings: false,
            encoding: SourceEncoding::Windows1252,
            decode_errors: 0,
        };
        let document = Document::from_file_with_source_encoding(
            PathBuf::from("legacy.md"),
            SourceEncoding::Gbk,
            content,
        );
        assert_eq!(document.source_encoding(), SourceEncoding::Gbk);
        assert_eq!(document.display_encoding(), SourceEncoding::Windows1252);
        assert!(document.is_display_encoding_manual());
        assert!(document.is_encoding_read_only());
        assert!(!document.is_dirty());
    }

    #[test]
    fn from_draft_starts_dirty_and_keeps_recovery_metadata() {
        let document = Document::from_draft(
            Some(PathBuf::from("notes.md")),
            "draft\n".to_owned(),
            LineEnding::Crlf,
            true,
            false,
        );
        assert!(document.is_dirty());
        assert_eq!(document.revision(), 1);
        assert_eq!(document.saved_revision(), 0);
        assert_eq!(document.path(), Some(Path::new("notes.md")));
        assert_eq!(document.line_ending(), LineEnding::Crlf);
        assert!(document.has_bom());
        assert_eq!(document.text(), "draft\n");
        document.save_content();
    }

    #[test]
    fn empty_at_is_clean_and_does_not_touch_disk() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("folder.md");
        let document = Document::empty_at(path.clone());
        assert_eq!(document.text(), "");
        assert_eq!(document.path(), Some(path.as_path()));
        assert!(!document.is_dirty());
        assert_eq!(document.revision(), 0);
        assert_eq!(document.saved_revision(), 0);
        assert_eq!(document.line_ending(), LineEnding::Lf);
        assert!(!document.has_bom());
        assert_eq!(document.line_index().line_count(), 1);
        assert!(!path.exists());
    }

    #[test]
    fn replace_range_updates_revision_only_when_text_changes() {
        let mut document = Document::from_text("a\nb\nc".to_owned());
        assert!(document.replace_range(2..3, "B"));
        assert_eq!(document.text(), "a\nB\nc");
        assert_eq!(document.revision(), 1);

        assert!(!document.replace_range(2..3, "B"));
        assert_eq!(document.revision(), 1);

        assert!(document.replace_range(0..0, "prefix"));
        assert_eq!(document.text(), "prefixa\nB\nc");
        assert_eq!(document.revision(), 2);
    }

    #[test]
    fn replace_range_rejects_invalid_ranges_and_non_boundaries() {
        let mut document = Document::from_text("a😀b".to_owned());
        let reversed_start = 3;
        let reversed_end = 2;
        assert!(!document.replace_range(reversed_start..reversed_end, "x"));
        assert!(!document.replace_range(0..99, "x"));
        assert!(!document.replace_range(1..2, "x"));
        assert!(!document.replace_range(2..5, "x"));
        assert_eq!(document.text(), "a😀b");
        assert_eq!(document.revision(), 0);
    }

    #[test]
    fn replace_range_keeps_incremental_line_index_in_sync() {
        let cases: &[(&str, Range<usize>, &str)] = &[
            ("a\nb\nc", 2..3, "B"),
            ("a\nb\nc", 1..2, "\n\n"),
            ("a\nb\nc", 0..0, "x\n"),
            ("a\nb\nc", 2..4, ""),
            ("a\nb\nc", 5..5, "\n"),
            ("a\nb\nc", 0..5, ""),
            ("", 0..0, "a\nb"),
            ("one", 3..3, "\n\ntwo"),
            ("one\n\n", 0..3, "ONE"),
            ("a\nb\n", 0..4, "x"),
        ];
        for (case, (source, range, replacement)) in cases.iter().enumerate() {
            let mut document = Document::from_text((*source).to_owned());
            assert!(
                document.replace_range(range.clone(), replacement),
                "case {case}: source={source:?} range={range:?} replacement={replacement:?}"
            );
            let fresh = LineIndex::new(document.text());
            assert_eq!(
                document.line_index().line_starts(),
                fresh.line_starts(),
                "source={source:?} range={range:?} replacement={replacement:?}"
            );
            assert_eq!(document.line_index().text_len(), document.text().len());
            assert_eq!(document.char_count(), document.text().chars().count());
            for offset in [0, document.text().len()] {
                assert_eq!(
                    document.line_index().line_col(document.text(), offset),
                    fresh.line_col(document.text(), offset)
                );
            }
        }
    }

    #[test]
    fn random_replacements_keep_line_index_and_char_count_in_sync() {
        fn next(seed: &mut u64) -> u64 {
            *seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *seed >> 33
        }

        let mut document = Document::from_text("start\nline two\n中文行\n\nend".to_owned());
        let replacements = ["x", "\n", "\n\n", "", "中文", "a\nb\n", "😀", "\nend\n"];
        let mut seed = 0x1234_5678_u64;
        for step in 0..500 {
            let text = document.text().to_owned();
            let boundaries = text
                .char_indices()
                .map(|(offset, _)| offset)
                .chain(std::iter::once(text.len()))
                .collect::<Vec<_>>();
            let start = boundaries[(next(&mut seed) as usize) % boundaries.len()];
            let end = boundaries[(next(&mut seed) as usize) % boundaries.len()];
            let (start, end) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            let replacement = replacements[(next(&mut seed) as usize) % replacements.len()];
            document.replace_range(start..end, replacement);
            let fresh = LineIndex::new(document.text());
            assert_eq!(
                document.line_index().line_starts(),
                fresh.line_starts(),
                "step {step} text={:?}",
                document.text()
            );
            assert_eq!(document.line_index().text_len(), document.text().len());
            assert_eq!(document.char_count(), document.text().chars().count());
        }
    }

    #[test]
    fn char_count_tracks_unicode_replacements() {
        let mut document = Document::from_text("a😀b".to_owned());
        assert_eq!(document.char_count(), 3);
        assert!(document.replace_range(1..5, "X"));
        assert_eq!(document.text(), "aXb");
        assert_eq!(document.char_count(), 3);
        assert!(document.replace_range(1..2, "😀😀"));
        assert_eq!(document.text(), "a😀😀b");
        assert_eq!(document.char_count(), 4);
        assert!(document.replace_all(String::new()));
        assert_eq!(document.char_count(), 0);
    }

    #[test]
    fn line_index_empty_text() {
        let text = "";
        let index = LineIndex::new(text);
        assert_eq!(index.line_count(), 1);
        assert_eq!(index.line_start(1), Some(0));
        assert_eq!(index.line_start(2), None);
        assert_eq!(index.byte_offset(text, 1, 1), Some(0));
        assert_eq!(index.byte_offset(text, 1, 2), None);
        assert_eq!(index.byte_offset(text, 2, 1), None);
        assert_eq!(index.line_col(text, 0), Some(LineCol::new(1, 1)));
    }

    #[test]
    fn line_index_trailing_newline_creates_empty_last_line() {
        let text = "a\n";
        let index = LineIndex::new(text);
        assert_eq!(index.line_count(), 2);
        assert_eq!(index.line_text(text, 1), Some("a"));
        assert_eq!(index.line_text(text, 2), Some(""));
        assert_eq!(index.byte_offset(text, 1, 1), Some(0));
        assert_eq!(index.byte_offset(text, 1, 2), Some(1));
        assert_eq!(index.byte_offset(text, 1, 3), None);
        assert_eq!(index.byte_offset(text, 2, 1), Some(2));
        assert_eq!(index.line_col(text, 2), Some(LineCol::new(2, 1)));
    }

    #[test]
    fn line_index_without_trailing_newline_allows_end_position() {
        let text = "abc";
        let index = LineIndex::new(text);
        assert_eq!(index.line_count(), 1);
        assert_eq!(index.byte_offset(text, 1, 4), Some(3));
        assert_eq!(index.byte_offset(text, 1, 5), None);
        assert_eq!(index.line_col(text, 3), Some(LineCol::new(1, 4)));
        assert_eq!(index.line_col(text, 4), None);
    }

    #[test]
    fn line_index_counts_unicode_scalar_values() {
        let text = "a😀é\n你好\n";
        let index = LineIndex::new(text);
        assert_eq!(index.line_count(), 3);

        assert_eq!(index.byte_offset(text, 1, 1), Some(0));
        assert_eq!(index.byte_offset(text, 1, 2), Some(1));
        assert_eq!(index.byte_offset(text, 1, 3), Some(5));
        assert_eq!(index.byte_offset(text, 1, 4), Some(7));
        assert_eq!(index.byte_offset(text, 1, 5), None);

        assert_eq!(index.byte_offset(text, 2, 1), Some(8));
        assert_eq!(index.byte_offset(text, 2, 2), Some(11));
        assert_eq!(index.byte_offset(text, 2, 3), Some(14));
        assert_eq!(index.byte_offset(text, 3, 1), Some(15));

        assert_eq!(index.line_col(text, 1), Some(LineCol::new(1, 2)));
        assert_eq!(index.line_col(text, 5), Some(LineCol::new(1, 3)));
        assert_eq!(index.line_col(text, 7), Some(LineCol::new(1, 4)));
        assert_eq!(index.line_col(text, 8), Some(LineCol::new(2, 1)));
        assert_eq!(index.line_col(text, 14), Some(LineCol::new(2, 3)));
        assert_eq!(index.line_col(text, 15), Some(LineCol::new(3, 1)));
    }

    #[test]
    fn line_index_rejects_non_boundary_offsets() {
        let text = "a😀b";
        let index = LineIndex::new(text);
        assert_eq!(index.line_col(text, 2), None);
        assert_eq!(index.line_col(text, 3), None);
        assert_eq!(index.line_col(text, 4), None);
        assert_eq!(index.line_col(text, 5), Some(LineCol::new(1, 3)));
        assert_eq!(index.line_col(text, 6), Some(LineCol::new(1, 4)));
        assert_eq!(index.line_col(text, 7), None);
    }

    #[test]
    fn line_index_counts_combining_marks_as_separate_columns() {
        let text = "e\u{301}";
        let index = LineIndex::new(text);
        assert_eq!(text.chars().count(), 2);
        assert_eq!(index.byte_offset(text, 1, 2), Some(1));
        assert_eq!(index.byte_offset(text, 1, 3), Some(3));
        assert_eq!(index.line_col(text, 1), Some(LineCol::new(1, 2)));
    }

    #[test]
    fn line_index_handles_consecutive_and_trailing_newlines() {
        let text = "a\n\n";
        let index = LineIndex::new(text);
        assert_eq!(index.line_count(), 3);
        assert_eq!(index.line_text(text, 1), Some("a"));
        assert_eq!(index.line_text(text, 2), Some(""));
        assert_eq!(index.line_text(text, 3), Some(""));
        assert_eq!(index.byte_offset(text, 2, 1), Some(2));
        assert_eq!(index.byte_offset(text, 2, 2), None);
        assert_eq!(index.byte_offset(text, 3, 1), Some(3));
        assert_eq!(index.line_col(text, 2), Some(LineCol::new(2, 1)));
        assert_eq!(index.line_col(text, 3), Some(LineCol::new(3, 1)));
    }
}
