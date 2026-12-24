//! W1 rich-text layout model.
//!
//! Markdown source remains the single source of truth. The layout renders one
//! source line per row; W1 hides syntax markers on inactive rows and reveals
//! them on the caret row. Because every display position maps back to a source
//! byte (including hidden markers), editing ranges, selection and Markdown
//! round-tripping stay byte-exact.
//!
//! This module is intentionally UI- and Slint-independent. The UI bridge is
//! responsible for converting [`Row`] values into Slint DTOs and for choosing
//! the active/inactive marker visibility.

use std::collections::{BTreeMap, HashMap};
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

use super::diagram::{self, DiagramScene};
use super::document::LineIndex;
pub use super::markdown::ImageInfo;
use super::markdown::{
    Block, FootnoteRef, LinkTarget, MarkdownDoc, ReferenceDefinition, StyledRun, TableAlignment,
    TableCellInfo, TableGrid, TableRowKind,
};
use super::syntax::{Language, SyntaxSegment};

mod blocks;
mod diagrams;
mod edit;
mod font;
mod layout;
mod markers;
mod metadata;
mod row;
mod spans;
mod store;
mod text;
mod wrap;

pub use self::blocks::*;
pub use self::diagrams::*;
pub use self::edit::*;
pub use self::font::*;
pub use self::layout::*;
pub use self::markers::*;
pub use self::metadata::*;
pub use self::row::*;
pub(crate) use self::spans::*;
pub use self::store::*;
pub use self::text::*;
pub(crate) use self::wrap::*;

#[cfg(test)]
mod diagram_layout_tests;
#[cfg(test)]
mod tests;
