//! Bounded, transaction-based undo/redo history.
//!
//! The history owns the edit log; [`crate::core::document::Document`] remains
//! the single source of truth for text and revision bookkeeping. Revisions for
//! new transactions are allocated monotonically even when undo moves the
//! document revision backwards, so redo and save points stay unambiguous.

use std::ops::Range;
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::core::document::Document;

/// Default maximum number of retained transactions.
pub const DEFAULT_MAX_TRANSACTIONS: usize = 1000;

/// Default maximum retained undo/redo text (inserted + removed bytes).
pub const DEFAULT_MAX_BYTES: usize = 10 * 1024 * 1024;

/// Default window for merging continuous typing or deletion.
pub const DEFAULT_MERGE_WINDOW: Duration = Duration::from_millis(750);

/// One contiguous replacement in the full document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// UTF-8 byte range in the document *before* the edit is applied.
    pub range: Range<usize>,
    /// Text that was replaced; used to restore the range on undo.
    pub removed: String,
    /// Text that replaces `range`.
    pub inserted: String,
}

impl Edit {
    fn byte_len(&self) -> usize {
        self.removed.len().saturating_add(self.inserted.len())
    }

    fn is_noop(&self) -> bool {
        self.removed == self.inserted
    }
}

/// Selection snapshot stored with a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HistorySelection {
    /// Caret position (UTF-8 byte offset).
    pub cursor: usize,
    /// Selection anchor (UTF-8 byte offset).
    pub anchor: usize,
}

impl HistorySelection {
    pub const fn collapsed(offset: usize) -> Self {
        Self {
            cursor: offset,
            anchor: offset,
        }
    }

    pub const fn is_collapsed(self) -> bool {
        self.cursor == self.anchor
    }
}

/// Net document change produced by one undo or redo.
///
/// `range` is expressed in the document *before* the change and `replacement`
/// is the text that occupies that span afterwards. Multi-edit transactions are
/// collapsed to one containing range so the UI can translate its viewport
/// anchor through the same edit and avoid resetting the scroll position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryChange {
    pub selection: HistorySelection,
    pub range: Range<usize>,
    pub replacement: String,
}

/// How an edit was produced; only continuous typing/deletion kinds merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// A single inserted character (typing or IME commit).
    Typing,
    /// Backspace at a collapsed cursor.
    Backspace,
    /// Forward delete at a collapsed cursor.
    DeleteForward,
    /// Paste or other multi-character insertion.
    Paste,
    /// Replacement of a selection or by a command.
    Replace,
    /// Replace-all command, always one transaction with multiple edits.
    ReplaceAll,
    /// Any other programmatic change.
    Other,
}

impl EditKind {
    const fn is_mergeable(self) -> bool {
        matches!(self, Self::Typing | Self::Backspace | Self::DeleteForward)
    }
}

/// One undoable unit.
#[derive(Debug, Clone)]
pub struct Transaction {
    /// Edits in application order (descending document offsets).
    pub edits: Vec<Edit>,
    pub selection_before: HistorySelection,
    pub selection_after: HistorySelection,
    pub before_revision: u64,
    pub after_revision: u64,
    pub kind: EditKind,
    last_change_at: Instant,
}

impl Transaction {
    fn byte_len(&self) -> usize {
        self.edits.iter().map(Edit::byte_len).sum()
    }
}

/// Errors returned when an edit log is malformed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum HistoryError {
    #[error("edit range is invalid or not on a UTF-8 boundary: {0:?}")]
    InvalidRange(Range<usize>),
    #[error("edit text does not match the document at {0:?}")]
    TextMismatch(Range<usize>),
    #[error("edit ranges overlap: {0:?} and {1:?}")]
    OverlappingRanges(Range<usize>, Range<usize>),
}

/// Transaction history shared by one document/tab.
#[derive(Debug)]
pub struct EditHistory {
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    max_transactions: usize,
    max_bytes: usize,
    merge_window: Duration,
    stored_bytes: usize,
    next_revision: u64,
    merge_enabled: bool,
}

impl Default for EditHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl EditHistory {
    pub fn new() -> Self {
        Self::with_limits(
            DEFAULT_MAX_TRANSACTIONS,
            DEFAULT_MAX_BYTES,
            DEFAULT_MERGE_WINDOW,
        )
    }

    /// Create a history with custom limits (tests and future tuning).
    pub fn with_limits(max_transactions: usize, max_bytes: usize, merge_window: Duration) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_transactions: max_transactions.max(1),
            max_bytes: max_bytes.max(1),
            merge_window,
            stored_bytes: 0,
            next_revision: 1,
            merge_enabled: false,
        }
    }

    /// Drop all history, usually after opening or creating a document.
    pub fn reset(&mut self, document: &Document) {
        self.undo.clear();
        self.redo.clear();
        self.stored_bytes = 0;
        self.next_revision = document.revision().saturating_add(1);
        self.merge_enabled = false;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Prevent the next edit from merging into the previous transaction.
    ///
    /// Called after save, undo/redo and other logical boundaries so that an
    /// undo can always return to a save point.
    pub fn break_merge(&mut self) {
        self.merge_enabled = false;
    }

    /// Apply and record a transaction.
    ///
    /// `edits` may be supplied in any order; they are sorted by descending
    /// offset before validation/application so later edits cannot shift the
    /// ranges of earlier ones. No-op edits are ignored.
    pub fn record(
        &mut self,
        document: &mut Document,
        edits: Vec<Edit>,
        selection_before: HistorySelection,
        selection_after: HistorySelection,
        kind: EditKind,
        now: Instant,
    ) -> Result<(), HistoryError> {
        let mut edits: Vec<Edit> = edits.into_iter().filter(|edit| !edit.is_noop()).collect();
        if edits.is_empty() {
            return Ok(());
        }
        edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
        validate_edits(document.text(), &edits)?;

        // A new edit always discards the redo branch.
        let redo_bytes: usize = self.redo.iter().map(Transaction::byte_len).sum();
        self.stored_bytes = self.stored_bytes.saturating_sub(redo_bytes);
        self.redo.clear();

        let before_revision = document.revision();
        let after_revision = self.next_revision.max(before_revision.saturating_add(1));
        self.next_revision = after_revision.saturating_add(1);

        if self.merge_enabled
            && edits.len() == 1
            && kind.is_mergeable()
            && let Some(last) = self.undo.last_mut()
            && last.edits.len() == 1
            && last.kind == kind
            && now.saturating_duration_since(last.last_change_at) <= self.merge_window
            && merge_into(last, &edits[0], kind)
        {
            let applied = apply_edits(document, &edits);
            debug_assert!(applied, "validated merge edit must apply");
            document.set_revision(after_revision);
            last.after_revision = after_revision;
            last.selection_after = selection_after;
            last.last_change_at = now;
            self.stored_bytes = self.stored_bytes.saturating_add(edits[0].byte_len());
            self.trim();
            self.merge_enabled = true;
            return Ok(());
        }

        let transaction = Transaction {
            edits,
            selection_before,
            selection_after,
            before_revision,
            after_revision,
            kind,
            last_change_at: now,
        };
        let applied = apply_edits(document, &transaction.edits);
        debug_assert!(applied, "validated transaction edits must apply");
        document.set_revision(after_revision);
        self.stored_bytes = self.stored_bytes.saturating_add(transaction.byte_len());
        self.undo.push(transaction);
        self.trim();
        self.merge_enabled = true;
        Ok(())
    }

    /// Undo the newest transaction and return the selection to restore.
    pub fn undo(&mut self, document: &mut Document) -> Option<HistorySelection> {
        let (transaction, selection, _) = self.undo_transaction(document)?;
        self.finish_undo(transaction);
        Some(selection)
    }

    /// Undo the newest transaction and report the net text change.
    ///
    /// The Wysiwyg bridge uses this to apply the same incremental row update
    /// as ordinary typing, so undo does not reset the `ListView` model or the
    /// scroll position.
    pub fn undo_change(&mut self, document: &mut Document) -> Option<HistoryChange> {
        let (transaction, selection, range) = self.undo_transaction(document)?;
        let (_, delta) = change_span(&transaction.edits, true);
        let replacement = text_after_change(document, &range, delta);
        self.finish_undo(transaction);
        Some(HistoryChange {
            selection,
            range,
            replacement,
        })
    }

    /// Redo the newest undone transaction and return the selection to restore.
    pub fn redo(&mut self, document: &mut Document) -> Option<HistorySelection> {
        let (transaction, selection, _) = self.redo_transaction(document)?;
        self.finish_redo(transaction);
        Some(selection)
    }

    /// Redo the newest undone transaction and report the net text change.
    pub fn redo_change(&mut self, document: &mut Document) -> Option<HistoryChange> {
        let (transaction, selection, range) = self.redo_transaction(document)?;
        let (_, delta) = change_span(&transaction.edits, false);
        let replacement = text_after_change(document, &range, delta);
        self.finish_redo(transaction);
        Some(HistoryChange {
            selection,
            range,
            replacement,
        })
    }

    fn undo_transaction(
        &mut self,
        document: &mut Document,
    ) -> Option<(Transaction, HistorySelection, Range<usize>)> {
        let transaction = self.undo.pop()?;
        let (range, _) = change_span(&transaction.edits, true);
        if !apply_edits_reverse(document, &transaction.edits) {
            self.undo.push(transaction);
            return None;
        }
        document.set_revision(transaction.before_revision);
        let selection = transaction.selection_before;
        Some((transaction, selection, range))
    }

    fn finish_undo(&mut self, mut transaction: Transaction) {
        transaction.last_change_at = Instant::now();
        self.redo.push(transaction);
        self.merge_enabled = false;
    }

    fn redo_transaction(
        &mut self,
        document: &mut Document,
    ) -> Option<(Transaction, HistorySelection, Range<usize>)> {
        let transaction = self.redo.pop()?;
        let (range, _) = change_span(&transaction.edits, false);
        if !apply_edits(document, &transaction.edits) {
            self.redo.push(transaction);
            return None;
        }
        document.set_revision(transaction.after_revision);
        let selection = transaction.selection_after;
        Some((transaction, selection, range))
    }

    fn finish_redo(&mut self, mut transaction: Transaction) {
        transaction.last_change_at = Instant::now();
        self.undo.push(transaction);
        self.merge_enabled = false;
    }

    fn trim(&mut self) {
        while self.undo.len() > self.max_transactions
            || (self.stored_bytes > self.max_bytes && self.undo.len() > 1)
        {
            let removed = self.undo.remove(0);
            self.stored_bytes = self.stored_bytes.saturating_sub(removed.byte_len());
        }
    }
}

/// One transaction's containing range in the document before an undo/redo,
/// plus the byte delta of that change.
///
/// All stored edit ranges refer to the pre-edit document. An undo applies them
/// backwards, so a lower-offset replacement length shifts every higher inserted
/// range; the containing span therefore changes length by the transaction's net
/// delta. A redo applies the stored ranges as-is.
fn change_span(edits: &[Edit], undo: bool) -> (Range<usize>, isize) {
    let mut start = usize::MAX;
    let mut end = 0;
    let mut forward_delta = 0isize;
    for edit in edits {
        start = start.min(edit.range.start);
        end = end.max(edit.range.end);
        forward_delta = forward_delta
            .saturating_add(edit.inserted.len() as isize - edit.removed.len() as isize);
    }
    if start == usize::MAX {
        return (0..0, 0);
    }
    if undo {
        let end = (end as isize + forward_delta).max(start as isize) as usize;
        (start..end, -forward_delta)
    } else {
        (start..end, forward_delta)
    }
}

/// Text occupying the affected span after applying the change.
fn text_after_change(document: &Document, range: &Range<usize>, delta: isize) -> String {
    let text = document.text();
    let start = range.start.min(text.len());
    let length = (range.len() as isize + delta).max(0) as usize;
    let end = start.saturating_add(length).min(text.len());
    text.get(start..end).unwrap_or_default().to_owned()
}

fn validate_edits(text: &str, edits: &[Edit]) -> Result<(), HistoryError> {
    for edit in edits {
        if edit.range.start > edit.range.end
            || edit.range.end > text.len()
            || !text.is_char_boundary(edit.range.start)
            || !text.is_char_boundary(edit.range.end)
        {
            return Err(HistoryError::InvalidRange(edit.range.clone()));
        }
        if text.get(edit.range.clone()) != Some(edit.removed.as_str()) {
            return Err(HistoryError::TextMismatch(edit.range.clone()));
        }
    }

    for pair in edits.windows(2) {
        let (later, earlier) = (&pair[0], &pair[1]);
        if later.range.start < earlier.range.start || earlier.range.end > later.range.start {
            return Err(HistoryError::OverlappingRanges(
                later.range.clone(),
                earlier.range.clone(),
            ));
        }
    }
    Ok(())
}

fn apply_edits(document: &mut Document, edits: &[Edit]) -> bool {
    for edit in edits {
        if !document.replace_range(edit.range.clone(), &edit.inserted) {
            return false;
        }
    }
    true
}

fn apply_edits_reverse(document: &mut Document, edits: &[Edit]) -> bool {
    for edit in edits.iter().rev() {
        // The transaction stores the range in the pre-edit text. After the
        // edit, the inserted text occupies this expanded range.
        let range = edit.range.start..edit.range.start + edit.inserted.len();
        if !document.replace_range(range, &edit.removed) {
            return false;
        }
    }
    true
}

fn merge_into(last: &mut Transaction, edit: &Edit, kind: EditKind) -> bool {
    let Some(previous) = last.edits.first() else {
        return false;
    };
    let merged = match kind {
        EditKind::Typing => {
            if !previous.removed.is_empty() || !edit.removed.is_empty() {
                return false;
            }
            if previous.range.start != previous.range.end || edit.range.start != edit.range.end {
                return false;
            }
            if edit.range.start != previous.range.start + previous.inserted.len() {
                return false;
            }
            Edit {
                range: previous.range.clone(),
                removed: String::new(),
                inserted: format!("{}{}", previous.inserted, edit.inserted),
            }
        }
        EditKind::Backspace => {
            if !previous.inserted.is_empty() || !edit.inserted.is_empty() {
                return false;
            }
            if edit.range.end != previous.range.start {
                return false;
            }
            Edit {
                range: edit.range.start..previous.range.end,
                removed: format!("{}{}", edit.removed, previous.removed),
                inserted: String::new(),
            }
        }
        EditKind::DeleteForward => {
            if !previous.inserted.is_empty() || !edit.inserted.is_empty() {
                return false;
            }
            if edit.range.start != previous.range.start {
                return false;
            }
            let end = previous.range.start + previous.removed.len() + edit.removed.len();
            Edit {
                range: previous.range.start..end,
                removed: format!("{}{}", previous.removed, edit.removed),
                inserted: String::new(),
            }
        }
        _ => return false,
    };
    last.edits[0] = merged;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_document(text: &str) -> Document {
        Document::from_text(text.to_owned())
    }

    fn insert(
        history: &mut EditHistory,
        document: &mut Document,
        offset: usize,
        text: &str,
        kind: EditKind,
        now: Instant,
        selection: HistorySelection,
    ) {
        history
            .record(
                document,
                vec![Edit {
                    range: offset..offset,
                    removed: String::new(),
                    inserted: text.to_owned(),
                }],
                selection,
                HistorySelection::collapsed(offset + text.len()),
                kind,
                now,
            )
            .unwrap();
    }

    fn remove(
        history: &mut EditHistory,
        document: &mut Document,
        range: Range<usize>,
        kind: EditKind,
        now: Instant,
        selection: HistorySelection,
    ) {
        let removed = document.text()[range.clone()].to_owned();
        history
            .record(
                document,
                vec![Edit {
                    range: range.clone(),
                    removed,
                    inserted: String::new(),
                }],
                selection,
                HistorySelection::collapsed(range.start),
                kind,
                now,
            )
            .unwrap();
    }

    #[test]
    fn insert_undo_and_redo_restore_text_and_selection() {
        let mut document = text_document("");
        let mut history = EditHistory::new();
        history.reset(&document);
        let now = Instant::now();

        insert(
            &mut history,
            &mut document,
            0,
            "hello",
            EditKind::Paste,
            now,
            HistorySelection::collapsed(0),
        );
        assert_eq!(document.text(), "hello");
        assert_eq!(document.revision(), 1);

        let selection = history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "");
        assert_eq!(selection, HistorySelection::collapsed(0));
        assert!(history.can_redo());

        let selection = history.redo(&mut document).unwrap();
        assert_eq!(document.text(), "hello");
        assert_eq!(selection, HistorySelection::collapsed(5));
        assert!(!history.can_redo());
    }

    #[test]
    fn continuous_typing_merges_within_750ms_and_not_after() {
        let mut document = text_document("");
        let mut history = EditHistory::new();
        history.reset(&document);
        let start = Instant::now();

        insert(
            &mut history,
            &mut document,
            0,
            "a",
            EditKind::Typing,
            start,
            HistorySelection::collapsed(0),
        );
        insert(
            &mut history,
            &mut document,
            1,
            "b",
            EditKind::Typing,
            start + Duration::from_millis(750),
            HistorySelection::collapsed(1),
        );
        insert(
            &mut history,
            &mut document,
            2,
            "c",
            EditKind::Typing,
            start + Duration::from_millis(1501),
            HistorySelection::collapsed(2),
        );
        assert_eq!(document.text(), "abc");

        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "ab");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "");
    }

    #[test]
    fn backspace_and_forward_delete_merge_when_contiguous() {
        let mut document = text_document("abcd");
        let mut history = EditHistory::new();
        history.reset(&document);
        let now = Instant::now();

        // Backspace 'c', then 'b': combined removal must be "bc".
        remove(
            &mut history,
            &mut document,
            2..3,
            EditKind::Backspace,
            now,
            HistorySelection::collapsed(3),
        );
        remove(
            &mut history,
            &mut document,
            1..2,
            EditKind::Backspace,
            now,
            HistorySelection::collapsed(2),
        );
        assert_eq!(document.text(), "ad");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "abcd");

        // Forward-delete 'b', then 'c' at the same position.
        let mut document = text_document("abcd");
        history.reset(&document);
        remove(
            &mut history,
            &mut document,
            1..2,
            EditKind::DeleteForward,
            now,
            HistorySelection::collapsed(1),
        );
        remove(
            &mut history,
            &mut document,
            1..2,
            EditKind::DeleteForward,
            now,
            HistorySelection::collapsed(1),
        );
        assert_eq!(document.text(), "ad");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "abcd");
    }

    #[test]
    fn paste_does_not_merge_and_undo_is_split() {
        let mut document = text_document("");
        let mut history = EditHistory::new();
        history.reset(&document);
        let now = Instant::now();

        insert(
            &mut history,
            &mut document,
            0,
            "pasted",
            EditKind::Paste,
            now,
            HistorySelection::collapsed(0),
        );
        insert(
            &mut history,
            &mut document,
            6,
            "!",
            EditKind::Typing,
            now,
            HistorySelection::collapsed(6),
        );
        assert_eq!(document.text(), "pasted!");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "pasted");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "");
    }

    #[test]
    fn save_point_is_reachable_after_undo_and_redo() {
        let mut document = text_document("");
        let mut history = EditHistory::new();
        history.reset(&document);
        let now = Instant::now();

        insert(
            &mut history,
            &mut document,
            0,
            "a",
            EditKind::Typing,
            now,
            HistorySelection::collapsed(0),
        );
        document.mark_saved();
        history.break_merge();
        insert(
            &mut history,
            &mut document,
            1,
            "b",
            EditKind::Typing,
            now,
            HistorySelection::collapsed(1),
        );
        assert!(document.is_dirty());

        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "a");
        assert_eq!(document.revision(), 1);
        assert!(!document.is_dirty());

        history.redo(&mut document).unwrap();
        assert_eq!(document.text(), "ab");
        assert!(document.is_dirty());
    }

    #[test]
    fn new_edit_after_undo_truncates_redo() {
        let mut document = text_document("");
        let mut history = EditHistory::new();
        history.reset(&document);
        let now = Instant::now();

        insert(
            &mut history,
            &mut document,
            0,
            "a",
            EditKind::Typing,
            now,
            HistorySelection::collapsed(0),
        );
        insert(
            &mut history,
            &mut document,
            1,
            "b",
            EditKind::Typing,
            now + Duration::from_millis(800),
            HistorySelection::collapsed(1),
        );
        history.undo(&mut document).unwrap();
        assert!(history.can_redo());
        insert(
            &mut history,
            &mut document,
            1,
            "c",
            EditKind::Typing,
            now + Duration::from_millis(900),
            HistorySelection::collapsed(1),
        );
        assert!(!history.can_redo());
        assert_eq!(document.text(), "ac");
    }

    #[test]
    fn transaction_limit_drops_oldest_without_panicking() {
        let mut document = text_document("");
        let mut history = EditHistory::with_limits(2, 10 * 1024 * 1024, DEFAULT_MERGE_WINDOW);
        history.reset(&document);
        let now = Instant::now();

        for index in 0..4 {
            let offset = document.text().len();
            insert(
                &mut history,
                &mut document,
                offset,
                &index.to_string(),
                EditKind::Paste,
                now + Duration::from_millis(index as u64 * 1000),
                HistorySelection::collapsed(offset),
            );
        }
        assert_eq!(document.text(), "0123");
        history.undo(&mut document).unwrap();
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "01");
        assert!(!history.can_undo());
        history.undo(&mut document);
        assert_eq!(document.text(), "01");
    }

    #[test]
    fn byte_limit_drops_oldest_transaction() {
        let mut document = text_document("");
        let mut history = EditHistory::with_limits(100, 8, DEFAULT_MERGE_WINDOW);
        history.reset(&document);
        let now = Instant::now();

        insert(
            &mut history,
            &mut document,
            0,
            "aaaa",
            EditKind::Paste,
            now,
            HistorySelection::collapsed(0),
        );
        insert(
            &mut history,
            &mut document,
            4,
            "bbbb",
            EditKind::Paste,
            now + Duration::from_millis(1000),
            HistorySelection::collapsed(4),
        );
        insert(
            &mut history,
            &mut document,
            8,
            "cccc",
            EditKind::Paste,
            now + Duration::from_millis(2000),
            HistorySelection::collapsed(8),
        );
        assert_eq!(document.text(), "aaaabbbbcccc");
        history.undo(&mut document).unwrap();
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "aaaa");
        assert!(!history.can_undo());
    }

    #[test]
    fn unicode_ranges_are_accepted_and_restored() {
        let mut document = text_document("a😀b");
        let mut history = EditHistory::new();
        history.reset(&document);
        let now = Instant::now();
        let removed = document.text()[1..5].to_owned();
        history
            .record(
                &mut document,
                vec![Edit {
                    range: 1..5,
                    removed,
                    inserted: "é".to_owned(),
                }],
                HistorySelection::collapsed(5),
                HistorySelection::collapsed(3),
                EditKind::Replace,
                now,
            )
            .unwrap();
        assert_eq!(document.text(), "aéb");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "a😀b");
        history.redo(&mut document).unwrap();
        assert_eq!(document.text(), "aéb");
    }

    #[test]
    fn invalid_ranges_are_rejected_without_changing_text() {
        let mut document = text_document("abc");
        let mut history = EditHistory::new();
        history.reset(&document);
        let error = history
            .record(
                &mut document,
                vec![Edit {
                    range: 1..2,
                    removed: "x".to_owned(),
                    inserted: "y".to_owned(),
                }],
                HistorySelection::collapsed(0),
                HistorySelection::collapsed(0),
                EditKind::Other,
                Instant::now(),
            )
            .unwrap_err();
        assert!(matches!(error, HistoryError::TextMismatch(_)));
        assert_eq!(document.text(), "abc");
        assert!(!history.can_undo());

        let error = history.record(
            &mut document,
            vec![Edit {
                range: 1..2,
                removed: "b".to_owned(),
                inserted: "y".to_owned(),
            }],
            HistorySelection::collapsed(0),
            HistorySelection::collapsed(0),
            EditKind::Other,
            Instant::now(),
        );
        assert!(error.is_ok());
    }

    #[test]
    fn multiple_edits_apply_as_one_undoable_transaction() {
        let mut document = text_document("aXbXc");
        let mut history = EditHistory::new();
        history.reset(&document);
        history
            .record(
                &mut document,
                vec![
                    Edit {
                        range: 1..2,
                        removed: "X".to_owned(),
                        inserted: "1".to_owned(),
                    },
                    Edit {
                        range: 3..4,
                        removed: "X".to_owned(),
                        inserted: "2".to_owned(),
                    },
                ],
                HistorySelection::collapsed(0),
                HistorySelection::collapsed(0),
                EditKind::ReplaceAll,
                Instant::now(),
            )
            .unwrap();
        assert_eq!(document.text(), "a1b2c");
        history.undo(&mut document).unwrap();
        assert_eq!(document.text(), "aXbXc");
        history.redo(&mut document).unwrap();
        assert_eq!(document.text(), "a1b2c");
    }

    #[test]
    fn undo_and_redo_changes_report_the_net_edit() {
        let mut document = text_document("aXbXc");
        let mut history = EditHistory::new();
        history.reset(&document);
        history
            .record(
                &mut document,
                vec![
                    Edit {
                        range: 1..2,
                        removed: "X".to_owned(),
                        inserted: "12".to_owned(),
                    },
                    Edit {
                        range: 3..4,
                        removed: "X".to_owned(),
                        inserted: "345".to_owned(),
                    },
                ],
                HistorySelection::collapsed(0),
                HistorySelection::collapsed(7),
                EditKind::ReplaceAll,
                Instant::now(),
            )
            .unwrap();
        assert_eq!(document.text(), "a12b345c");

        let undo = history.undo_change(&mut document).unwrap();
        assert_eq!(document.text(), "aXbXc");
        assert_eq!(undo.range, 1..7);
        assert_eq!(undo.replacement, "XbX");
        assert_eq!(undo.selection, HistorySelection::collapsed(0));

        let redo = history.redo_change(&mut document).unwrap();
        assert_eq!(document.text(), "a12b345c");
        assert_eq!(redo.range, 1..4);
        assert_eq!(redo.replacement, "12b345");
        assert_eq!(redo.selection, HistorySelection::collapsed(7));
    }

    #[test]
    fn undo_change_reports_an_empty_replacement_for_a_pure_insert() {
        let mut document = text_document("");
        let mut history = EditHistory::new();
        history.reset(&document);
        history
            .record(
                &mut document,
                vec![Edit {
                    range: 0..0,
                    removed: String::new(),
                    inserted: "hello".to_owned(),
                }],
                HistorySelection::collapsed(0),
                HistorySelection::collapsed(5),
                EditKind::Paste,
                Instant::now(),
            )
            .unwrap();

        let undo = history.undo_change(&mut document).unwrap();
        assert_eq!(document.text(), "");
        assert_eq!(undo.range, 0..5);
        assert!(undo.replacement.is_empty());

        let redo = history.redo_change(&mut document).unwrap();
        assert_eq!(document.text(), "hello");
        assert_eq!(redo.range, 0..0);
        assert_eq!(redo.replacement, "hello");
    }
}
