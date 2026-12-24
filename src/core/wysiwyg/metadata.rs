//! YAML front-matter metadata card model.

use super::*;
/// Height of the front-matter card header row in design pixels.
///
/// The header is the panel title row; metadata body lines keep the compact
/// 20 px literal line height.
pub(crate) const METADATA_HEADER_HEIGHT: f32 = 30.0;
/// Number of source lines the front-matter card keeps visible when collapsed.
///
/// Only the opening fence row stays visible: it carries the card label and the
/// expand control, while every other YAML line keeps its height at zero.
pub const METADATA_COLLAPSED_LINES: usize = 1;
/// Display state of the leading YAML front-matter card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataInfo {
    /// Whole block range: byte 0 through the closing fence.
    pub range: Range<usize>,
    /// Number of source lines inside the block.
    pub lines: usize,
    /// Whether trailing lines are hidden behind the card's "展开" action.
    pub collapsed: bool,
}
impl MetadataInfo {
    /// Whether the block is long enough to collapse.
    pub fn collapsible(&self) -> bool {
        self.lines > METADATA_COLLAPSED_LINES
    }

    /// Number of visible source lines for the current state.
    pub fn visible_lines(&self) -> usize {
        if self.collapsed {
            METADATA_COLLAPSED_LINES.min(self.lines)
        } else {
            self.lines
        }
    }
}
