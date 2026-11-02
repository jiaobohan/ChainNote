//! Typed errors for UI-independent document operations.

/// Errors produced by document model operations that need to reject an input.
///
/// M1's line/column lookup APIs use `Option` for hot paths; this type is the
/// shared, typed description for callers that need to explain why a range was
/// rejected (for example the M3 UI bridge).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    #[error("byte offset {offset} is not a UTF-8 character boundary")]
    NotCharBoundary { offset: usize },

    #[error("line {line} is out of range for a {line_count}-line document")]
    LineOutOfRange { line: usize, line_count: usize },

    #[error("column {column} is out of range for line {line}")]
    ColumnOutOfRange { line: usize, column: usize },
}
