//! Wysiwyg layout state and core/accessor methods.

use super::*;

mod build;
mod caret;
mod clipboard;
mod geometry;
mod local_edit;

pub use self::local_edit::*;
/// Source caret that owns the currently revealed markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActiveCaret {
    pub(crate) row: usize,
    pub(crate) local: usize,
}
/// Opening/closing fence row indices of the fenced code block under the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CodeFenceRows {
    pub(crate) opening: usize,
    pub(crate) closing: Option<usize>,
}
impl CodeFenceRows {
    pub(crate) fn contains(self, row: usize) -> bool {
        row == self.opening || self.closing == Some(row)
    }
}
/// A parsed row/layout snapshot for one document revision.
#[derive(Debug, Clone)]
pub struct WysiwygLayout {
    pub rows: RowStore,
    pub total_height: f32,
    /// Natural content width when wrapping is disabled (W1 behaviour).
    pub content_width: f32,
    /// Active wrap width; `None` means one visual line per source row.
    pub(crate) wrap_width: Option<f32>,
    /// Right padding in pixels (scaled from `PADDING_X`).
    pub(crate) right_padding: f32,
    /// Left edge of the visual writing column (body/heading text edge).
    ///
    /// Block backgrounds (code cards, quote tint, read-only placeholder and
    /// table header lines) start here, so they share the body/heading left
    /// edge exactly like the reference layout.
    pub(crate) block_left: f32,
    /// Number of rendered GFM tables in this snapshot.
    pub(crate) table_count: usize,
    pub(crate) source_len: usize,
    /// Caret row/local whose markers are currently revealed to the layout.
    ///
    /// Inactive rows treat hidden markers as zero-width; the active row counts
    /// the markers it paints, so clicking a link can reflow that row.
    pub(crate) active: Option<ActiveCaret>,
    /// Non-empty selection whose touched elements reveal their Markdown
    /// markers. Stored in document offsets and mapped to row-local ranges so
    /// selected rows wrap with the same source text the renderer paints.
    pub(crate) marker_selection: Range<usize>,
    /// Read-only snapshots suppress every active-row marker reveal so clicking
    /// Markdown syntax never switches the rendered text back to source.
    pub(crate) read_only: bool,
    /// Leading YAML front-matter card state, when the document has one.
    pub(crate) metadata: Option<MetadataInfo>,
    /// Rendered Mermaid diagram blocks, sorted by row order.
    pub(crate) diagrams: Vec<DiagramPlacement>,
    /// Fenced code block line ranges, sorted by source start.
    pub(crate) fenced_code_blocks: Vec<FencedCodeBlock>,
    /// Whether the document defines link references or footnotes anywhere.
    ///
    /// Reference definitions resolve inline spans across block boundaries and
    /// footnote numbers depend on first-reference order, so documents that
    /// contain them keep taking the full rebuild path for structural edits.
    pub(crate) has_global_definitions: bool,
}

impl WysiwygLayout {
    /// Leading front-matter card state, if the document starts with one.
    pub fn metadata(&self) -> Option<MetadataInfo> {
        self.metadata.clone()
    }

    /// Source end of the last front-matter line that stays visible when the
    /// card is collapsed, independent of the current state.
    ///
    /// Callers use this to decide whether a restored caret or selection would
    /// land behind the card, so a long metadata block does not open with an
    /// invisible caret.
    pub fn metadata_collapse_end(&self) -> Option<usize> {
        let metadata = self.metadata.as_ref()?;
        let visible = METADATA_COLLAPSED_LINES.min(metadata.lines);
        self.rows
            .get(visible.saturating_sub(1))
            .map(|row| row.source_end())
    }

    /// Source end of the last currently visible front-matter line.
    ///
    /// Search and toggle code use this to keep new selections out of the rows
    /// that are hidden right now.
    pub fn metadata_visible_end(&self) -> Option<usize> {
        let metadata = self.metadata.as_ref()?;
        let visible = metadata.visible_lines();
        self.rows
            .get(visible.saturating_sub(1))
            .map(|row| row.source_end())
    }

    /// Whether this layout contains any rendered Mermaid blocks.
    pub fn has_diagrams(&self) -> bool {
        !self.diagrams.is_empty()
    }

    /// Diagram scene and card geometry for a displayed diagram row.
    ///
    /// Returns `None` for body rows, for expanded blocks and for documents
    /// without a rendered diagram at `row_index`.
    pub fn diagram_display(&self, row_index: usize) -> Option<DiagramDisplay<'_>> {
        let placement = self
            .diagrams
            .iter()
            .find(|diagram| diagram.opening_row == row_index && diagram.displayed)?;
        let row = self.rows.get(row_index)?;
        let geometry =
            diagram_geometry(&row, &placement.scene, self.wrap_width, self.right_padding);
        Some(DiagramDisplay {
            scene: placement.scene.as_ref(),
            geometry,
        })
    }

    /// Whether `row_index` is a zero-height body row hidden by a displayed
    /// diagram card.
    pub fn diagram_hidden_member(&self, row_index: usize) -> bool {
        self.diagrams.iter().any(|diagram| {
            diagram.displayed && diagram.rows.start < row_index && diagram.rows.end > row_index
        })
    }

    /// Whether applying `caret`/`selection` would expand or collapse a diagram.
    ///
    /// The UI bridge uses this to perform a full row-model reset when the
    /// diagram card height changes instead of an incremental row update.
    pub fn diagram_focus_would_change(
        &self,
        caret: Option<(usize, usize)>,
        selection: &Range<usize>,
    ) -> bool {
        if self.diagrams.is_empty() {
            return false;
        }
        let active = self.active_caret_for(caret);
        let normalized = self.normalized_selection(selection.clone());
        self.desired_diagram_states(active, &normalized)
            .into_iter()
            .zip(&self.diagrams)
            .any(|(want, diagram)| want != diagram.displayed)
    }

    /// Like [`Self::diagram_focus_would_change`] for an active pointer drag.
    pub fn diagram_focus_would_change_while_dragging(
        &self,
        caret: Option<(usize, usize)>,
        selection: &Range<usize>,
    ) -> bool {
        if self.diagrams.is_empty() {
            return false;
        }
        let active = self.active_caret_for(caret);
        let normalized = self.normalized_selection(selection.clone());
        self.desired_diagram_states_while_dragging(active, &normalized)
            .into_iter()
            .zip(&self.diagrams)
            .any(|(want, diagram)| want != diagram.displayed)
    }

    pub(crate) fn active_caret_for(&self, caret: Option<(usize, usize)>) -> Option<ActiveCaret> {
        if self.read_only || self.rows.is_empty() {
            return None;
        }
        caret.map(|(row, local)| {
            let row = row.min(self.rows.len() - 1);
            let local = local.min(self.rows.view_at(row).text.len());
            ActiveCaret { row, local }
        })
    }

    pub(crate) fn normalized_selection(&self, selection: Range<usize>) -> Range<usize> {
        if self.read_only || self.rows.is_empty() {
            return 0..0;
        }
        let first = selection.start.min(self.source_len);
        let last = selection.end.min(self.source_len);
        if first <= last {
            first..last
        } else {
            last..first
        }
    }

    /// Desired `displayed` flag for every diagram under the given focus.
    pub(crate) fn desired_diagram_states(
        &self,
        active: Option<ActiveCaret>,
        selection: &Range<usize>,
    ) -> Vec<bool> {
        self.desired_diagram_states_for(active, selection, false)
    }

    /// Desired diagram states during a pointer drag.
    ///
    /// A drag expands a diagram as soon as the selection touches it. Once
    /// expanded, it stays open while the pointer gesture remains active even
    /// if remapping the expanded layout moves the selection endpoint outside
    /// the block; otherwise every pointer move would collapse and re-expand
    /// the block and make the endpoint oscillate. The release pass uses the
    /// ordinary selection-coverage rule again.
    fn desired_diagram_states_while_dragging(
        &self,
        active: Option<ActiveCaret>,
        selection: &Range<usize>,
    ) -> Vec<bool> {
        self.desired_diagram_states_for(active, selection, true)
    }

    fn desired_diagram_states_for(
        &self,
        active: Option<ActiveCaret>,
        selection: &Range<usize>,
        keep_expanded_while_selected: bool,
    ) -> Vec<bool> {
        let caret_offset = active.and_then(|active| {
            self.rows
                .get(active.row)
                .map(|view| view.source_start() + active.local.min(view.text.len()))
        });
        self.diagrams
            .iter()
            .map(|diagram| {
                let caret_inside = caret_offset.is_some_and(|offset| {
                    offset >= diagram.source.start && offset <= diagram.source.end
                });
                let selection_active = selection.start < selection.end;
                let selection_inside = selection_active
                    && selection.start < diagram.source.end
                    && selection.end > diagram.source.start;
                let keep_open =
                    keep_expanded_while_selected && selection_active && !diagram.displayed;
                !(caret_inside || selection_inside || keep_open)
            })
            .collect()
    }

    /// Collapse or expand the leading front-matter card.
    ///
    /// Collapsed trailing rows keep their text, spans, source ranges and
    /// visual lines, so mapping and clipboard stays byte-exact, but their
    /// painted height becomes zero. Returns `false` when the document has no
    /// (or no collapsible) front matter, or the state did not change.
    pub fn set_metadata_collapsed(&mut self, collapsed: bool) -> bool {
        let Some(lines) = self.metadata.as_ref().map(|metadata| metadata.lines) else {
            return false;
        };
        let collapsed = collapsed && lines > METADATA_COLLAPSED_LINES;
        let Some(metadata) = self.metadata.as_mut() else {
            return false;
        };
        if metadata.collapsed == collapsed {
            return false;
        }
        metadata.collapsed = collapsed;
        let visible = metadata.visible_lines();
        let touched = lines.min(self.rows.len());
        for index in 0..touched {
            let row = self.rows.row_mut(index);
            row.hidden = index >= visible;
            row.refresh_height();
        }
        self.rows.touch_rows(0..touched);
        self.total_height = self.rows.total_height();
        // Hidden lines must not widen the horizontal scroll range.
        let mut width = self.block_left * 2.0;
        for row in self.rows.iter() {
            if !row.hidden {
                width = width.max(row_right_edge(&row, self.right_padding));
            }
        }
        self.content_width = width;
        true
    }

    /// Active wrap width, if soft wrapping is enabled.
    pub fn wrap_width(&self) -> Option<f32> {
        self.wrap_width
    }

    /// Opening and optional closing fence rows for a caret inside a fenced code
    /// block.
    ///
    /// The range includes the fence lines themselves and is bounded by the
    /// caret's source offset. Indented code blocks have no fence rows; read-only
    /// layouts never reveal markers.
    pub fn code_fence_rows_for_caret(
        &self,
        caret: Option<(usize, usize)>,
    ) -> Option<(usize, Option<usize>)> {
        let active = self.active_caret_for(caret)?;
        let rows = self.code_fence_rows_for_active(Some(active))?;
        Some((rows.opening, rows.closing))
    }

    pub(crate) fn code_fence_rows_for_active(
        &self,
        active: Option<ActiveCaret>,
    ) -> Option<CodeFenceRows> {
        let active = active?;
        if self.fenced_code_blocks.is_empty() {
            return None;
        }
        let row = self.rows.get(active.row)?;
        let offset = row.source_start() + active.local.min(row.text.len());
        let index = self
            .fenced_code_blocks
            .partition_point(|block| block.source.start <= offset);
        let block = self.fenced_code_blocks.get(index.checked_sub(1)?)?;
        if offset > block.source.end {
            return None;
        }
        let opening = self.rows.row_for_offset(block.source.start);
        let closing = block
            .closed
            .then(|| self.rows.row_for_offset(block.source.end.saturating_sub(1)));
        Some(CodeFenceRows { opening, closing })
    }

    /// Source caret currently used for marker-visibility wrapping.
    pub fn active_caret(&self) -> Option<(usize, usize)> {
        self.active.map(|active| (active.row, active.local))
    }

    /// Selection currently revealing Markdown markers in this layout.
    pub fn marker_selection(&self) -> Range<usize> {
        self.marker_selection.clone()
    }

    /// Whether this snapshot suppresses active-row marker reveal.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Mark the snapshot read-only (or restore editable marker reveal).
    ///
    /// Entering read-only mode always clears the active caret and selection
    /// and re-wraps the rows whose markers had been revealed. Callers that
    /// rebuild a layout can set this before installing the row model; callers
    /// that only move the caret apply [`Self::set_read_only`] directly.
    pub fn set_read_only(&mut self, read_only: bool) -> bool {
        if self.read_only == read_only {
            return false;
        }
        if read_only {
            let changed = !self.set_marker_focus(None, 0..0).is_empty();
            self.read_only = true;
            changed
        } else {
            self.read_only = false;
            false
        }
    }

    /// Apply the active caret (or its read-only absence) to marker wrapping.
    ///
    /// Only rows whose revealed marker set changed are re-wrapped. Returns
    /// `true` when any row's marker visibility or geometry changed and the row
    /// model must be refreshed.
    pub fn set_active_caret(&mut self, row: usize, local: usize) -> bool {
        if self.read_only {
            return false;
        }
        let selection = self.marker_selection.clone();
        !self
            .set_marker_focus(Some((row, local)), selection)
            .is_empty()
    }

    /// Apply the selection whose touched elements reveal Markdown markers.
    ///
    /// Only rows whose revealed marker set changed are re-wrapped. Returns
    /// `true` when any row's marker visibility or geometry changed.
    pub fn set_marker_selection(&mut self, selection: Range<usize>) -> bool {
        if self.read_only {
            return false;
        }
        let active = self.active.map(|active| (active.row, active.local));
        !self.set_marker_focus(active, selection).is_empty()
    }

    /// Apply both the active caret and selection marker reveal.
    ///
    /// Returns `(source_row, old_visual_line_count)` for every row whose
    /// revealed marker set changed, sorted by row. Even when the visual line
    /// count stays the same the caller must repaint the returned rows; Slint
    /// uses the same list to emit incremental row insert/remove notifications
    /// without resetting the whole model.
    pub fn set_marker_focus(
        &mut self,
        caret: Option<(usize, usize)>,
        selection: Range<usize>,
    ) -> Vec<(usize, usize)> {
        let new_active = self.active_caret_for(caret);
        let new_selection = self.normalized_selection(selection);
        if self.active == new_active && self.marker_selection == new_selection {
            return Vec::new();
        }
        let old_active = self.active;
        let old_selection = std::mem::replace(&mut self.marker_selection, new_selection.clone());
        self.active = new_active;

        let (mut changed, diagram_toggled) =
            self.apply_desired_diagram_states(new_active, &new_selection, false);

        let old_fences = self.code_fence_rows_for_active(old_active);
        let new_fences = self.code_fence_rows_for_active(new_active);
        let old_bounds = self.selection_row_bounds(&old_selection);
        let new_bounds = self.selection_row_bounds(&new_selection);
        let mut candidates = Vec::new();
        if let Some(active) = old_active {
            candidates.push(active.row);
        }
        if let Some(active) = new_active {
            candidates.push(active.row);
        }
        for fences in [old_fences, new_fences].into_iter().flatten() {
            candidates.push(fences.opening);
            if let Some(closing) = fences.closing {
                candidates.push(closing);
            }
        }
        if old_selection != new_selection {
            for bounds in [old_bounds, new_bounds].into_iter().flatten() {
                candidates.push(bounds.0);
                candidates.push(bounds.1);
            }
            add_selection_row_difference(&mut candidates, old_bounds, new_bounds);
            add_selection_row_difference(&mut candidates, new_bounds, old_bounds);
        }
        candidates.retain(|&row| row < self.rows.len());
        candidates.sort_unstable();
        candidates.dedup();

        for row_index in candidates {
            if self
                .diagrams
                .iter()
                .any(|diagram| diagram.displayed && diagram.rows.contains(&row_index))
            {
                continue;
            }
            let (old_visible, new_visible, old_line_count) = {
                let row = self.rows.view_at(row_index);
                let source_start = row.source_start();
                let old_visible = marker_ranges_for_row_state(
                    &row,
                    source_start,
                    row_index,
                    old_active,
                    &old_selection,
                    self.read_only,
                    old_fences,
                );
                let new_visible = marker_ranges_for_row_state(
                    &row,
                    source_start,
                    row_index,
                    new_active,
                    &new_selection,
                    self.read_only,
                    new_fences,
                );
                (old_visible, new_visible, row.line_count())
            };
            if old_visible == new_visible {
                continue;
            }
            self.rows.row_mut(row_index).apply_wrap(
                self.wrap_width,
                self.right_padding,
                &new_visible,
            );
            changed.push((row_index, old_line_count));
        }
        if !changed.is_empty() {
            changed.sort_unstable_by_key(|(row, _)| *row);
            changed.dedup_by_key(|(row, _)| *row);
            let rows: Vec<usize> = changed.iter().map(|(row, _)| *row).collect();
            self.rows.touch_row_indices(&rows);
            self.total_height = self.rows.total_height();
            if diagram_toggled {
                self.content_width = content_width_with_diagrams(
                    &self.rows,
                    &self.diagrams,
                    self.block_left / PADDING_X,
                    self.wrap_width,
                    self.right_padding,
                );
            }
        }
        changed
    }

    /// Apply the desired diagram card/source states without touching the
    /// active marker-wrap focus.
    ///
    /// Pointer drags use this to expand a selected diagram immediately while
    /// still deferring active-row marker wrap until the button is released.
    pub fn set_diagram_focus(
        &mut self,
        caret: Option<(usize, usize)>,
        selection: Range<usize>,
    ) -> Vec<(usize, usize)> {
        self.set_diagram_focus_inner(caret, selection, false)
    }

    /// Apply the diagram state while a pointer drag is active.
    pub fn set_diagram_focus_while_dragging(
        &mut self,
        caret: Option<(usize, usize)>,
        selection: Range<usize>,
    ) -> Vec<(usize, usize)> {
        self.set_diagram_focus_inner(caret, selection, true)
    }

    fn set_diagram_focus_inner(
        &mut self,
        caret: Option<(usize, usize)>,
        selection: Range<usize>,
        keep_expanded_while_selected: bool,
    ) -> Vec<(usize, usize)> {
        let active = self.active_caret_for(caret);
        let normalized = self.normalized_selection(selection);
        let (changed, diagram_toggled) =
            self.apply_desired_diagram_states(active, &normalized, keep_expanded_while_selected);
        if changed.is_empty() {
            return changed;
        }
        let mut changed = changed;
        changed.sort_unstable_by_key(|(row, _)| *row);
        changed.dedup_by_key(|(row, _)| *row);
        let rows: Vec<usize> = changed.iter().map(|(row, _)| *row).collect();
        self.rows.touch_row_indices(&rows);
        self.total_height = self.rows.total_height();
        if diagram_toggled {
            self.content_width = content_width_with_diagrams(
                &self.rows,
                &self.diagrams,
                self.block_left / PADDING_X,
                self.wrap_width,
                self.right_padding,
            );
        }
        changed
    }

    fn apply_desired_diagram_states(
        &mut self,
        active: Option<ActiveCaret>,
        selection: &Range<usize>,
        keep_expanded_while_selected: bool,
    ) -> (Vec<(usize, usize)>, bool) {
        let mut changed = Vec::new();
        let mut diagram_toggled = false;
        if self.diagrams.is_empty() {
            return (changed, diagram_toggled);
        }
        let desired = if keep_expanded_while_selected {
            self.desired_diagram_states_while_dragging(active, selection)
        } else {
            self.desired_diagram_states(active, selection)
        };
        for (index, want) in desired.into_iter().enumerate() {
            if self.diagrams[index].displayed == want {
                continue;
            }
            diagram_toggled = true;
            let placement = self.diagrams[index].clone();
            for row_index in placement.rows.clone() {
                let old_count = self.rows.view_at(row_index).line_count();
                changed.push((row_index, old_count));
            }
            apply_diagram_state(
                &mut self.rows,
                &placement,
                want,
                self.wrap_width,
                self.right_padding,
            );
            self.diagrams[index].displayed = want;
        }
        (changed, diagram_toggled)
    }

    pub(crate) fn selection_row_bounds(&self, selection: &Range<usize>) -> Option<(usize, usize)> {
        if self.rows.is_empty() || selection.start >= selection.end {
            return None;
        }
        let start = selection.start.min(self.source_len);
        let end = selection.end.min(self.source_len);
        if start >= end {
            return None;
        }
        let first = self.rows.row_for_offset(start);
        let last = self.rows.row_for_offset(end - 1);
        Some((first, last.max(first)))
    }

    /// Shrink `content_width` after the edited row stopped being a maximum.
    ///
    /// Scans from the end first: documents with many equal-width rows (the
    /// common large-file case) find another row at the old maximum immediately
    /// instead of measuring every row on each shrinking edit.
    pub(crate) fn shrink_content_width(&mut self, _previous_width: f32) {
        self.content_width = if self.diagrams.is_empty() {
            self.rows.max_width(self.right_padding * 2.0)
        } else {
            content_width_with_diagrams(
                &self.rows,
                &self.diagrams,
                self.block_left / PADDING_X,
                self.wrap_width,
                self.right_padding,
            )
        };
    }

    /// Left edge of the visual writing column (body/heading text edge).
    ///
    /// The UI starts code/quote/read-only block backgrounds here so block left
    /// edges line up with body and heading text.
    pub fn block_left(&self) -> f32 {
        self.block_left
    }

    /// Content width the Slint viewport should expose.
    ///
    /// With word wrap enabled the editor never scrolls horizontally as a whole;
    /// each table keeps its own horizontal offset and scrollbar instead. When
    /// wrap is off the natural content width (including wide tables) is still
    /// exposed so the W1 single-line horizontal scroll works.
    pub fn ui_content_width(&self) -> f32 {
        self.wrap_width.unwrap_or(self.content_width)
    }

    /// Number of GFM tables in this snapshot.
    pub fn table_count(&self) -> usize {
        self.table_count
    }

    /// Visible slice width of one table row when word wrap is enabled.
    ///
    /// The writing column ends at the wrap width; a table wider than the
    /// remaining space is clipped there and scrolled by its own bar. Without
    /// wrapping the full table is exposed to the W1 horizontal scroll, so the
    /// visible width equals the table width.
    pub fn table_visible_width(&self, row: &Row) -> f32 {
        let Some(info) = row.table.as_ref() else {
            return 0.0;
        };
        match self.wrap_width {
            Some(width) => (width - row.content_x)
                .max(1.0)
                .min(info.total_width.max(1.0)),
            None => info.total_width,
        }
    }

    /// Maximum horizontal offset for one table row.
    ///
    /// Zero when wrapping is off (the document scroll owns the axis) or when
    /// the table already fits inside the writing column.
    pub fn table_scroll_limit(&self, row: &Row) -> f32 {
        let Some(info) = row.table.as_ref() else {
            return 0.0;
        };
        (info.total_width - self.table_visible_width(row)).max(0.0)
    }

    /// Recompute soft wrapping for a new viewport width without re-parsing the
    /// Markdown document. Returns `true` when geometry changed.
    pub fn rewrap(&mut self, wrap_width: Option<f32>) -> bool {
        let wrap_width = wrap_width.filter(|width| width.is_finite() && *width > 1.0);
        let changed = match (self.wrap_width, wrap_width) {
            (None, None) => false,
            (Some(a), Some(b)) => (a - b).abs() > 0.5,
            _ => true,
        };
        if !changed {
            return false;
        }
        self.wrap_width = wrap_width;
        let active = self.active;
        let selection = self.marker_selection.clone();
        let read_only = self.read_only;
        let right_padding = self.right_padding;
        let code_fences = self.code_fence_rows_for_active(active);
        let diagrams = &self.diagrams;
        let mut diagram_index = 0usize;
        let mut index = 0usize;
        let mut source_start = 0usize;
        for block in &mut self.rows.blocks {
            for row in &mut block.rows {
                let visible = marker_ranges_for_row_state(
                    row,
                    source_start,
                    index,
                    active,
                    &selection,
                    read_only,
                    code_fences,
                );
                row.apply_wrap(wrap_width, right_padding, &visible);
                while diagram_index < diagrams.len() && diagrams[diagram_index].rows.end <= index {
                    diagram_index += 1;
                }
                if let Some(diagram) = diagrams.get(diagram_index)
                    && diagram.displayed
                    && diagram.rows.contains(&index)
                {
                    row.visual_lines = VisualLines::One(VisualLine {
                        start: 0,
                        end: row.text.len(),
                    });
                    if index == diagram.opening_row {
                        let geometry =
                            diagram_geometry(row, &diagram.scene, wrap_width, right_padding);
                        row.line_height = geometry.card_height;
                        row.height = geometry.card_height;
                    } else {
                        row.hidden = true;
                        row.height = 0.0;
                    }
                }
                source_start += row.text.len() + 1;
                index += 1;
            }
            block.recompute_totals();
        }
        self.rows.rebuild_trees();
        if !self.diagrams.is_empty() {
            self.content_width = content_width_with_diagrams(
                &self.rows,
                &self.diagrams,
                self.block_left / PADDING_X,
                wrap_width,
                right_padding,
            );
        }
        self.total_height = self.rows.total_height();
        true
    }

    /// Whether a temporary IME preview may replace `range` in place.
    ///
    /// The preview edit is reversed before the composition commits, so the
    /// selected text must stay inside one visual line. Rich rows additionally
    /// require only plain insert characters; Source rows accept any source
    /// text on that line because their local edit path is already unparsed.
    /// Markers or multi-line selections need a full rebuild when they end;
    /// both keep the overlay fallback instead.
    pub fn supports_preview_replacement(&self, range: &Range<usize>) -> bool {
        if range.is_empty() {
            return true;
        }
        if range.start > range.end || range.end > self.source_len || self.rows.is_empty() {
            return false;
        }
        let row = self.rows.view_at(self.row_for_offset(range.start));
        if range.start < row.source_start() || range.end > row.source_end() || row.table.is_some() {
            return false;
        }
        let local = range.start - row.source_start()..range.end - row.source_start();
        if row.line_for_local(local.start) != row.line_for_local(local.end.saturating_sub(1)) {
            return false;
        }
        row.text
            .get(local)
            .is_some_and(|text| row.plain || text.chars().all(is_plain_insert_char))
    }

    /// Whether an edit range is allowed in WYSIWYG mode.
    pub fn is_editable_range(&self, range: &Range<usize>) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        if range.is_empty() {
            let row = self.rows.view_at(self.row_for_offset(range.start));
            if let Some(info) = row.table.as_ref() {
                let Some(table_row) = info.grid.rows.get(info.row) else {
                    return false;
                };
                if table_row.kind == TableRowKind::Delimiter {
                    return false;
                }
                // The padded range keeps a caret that follows a typed
                // trailing space editable.
                return table_row
                    .cells
                    .iter()
                    .any(|cell| cell.range.start <= range.start && range.start <= cell.range.end);
            }
            return !row.readonly;
        }
        let first = self.row_for_offset(range.start);
        let last = self.row_for_offset(range.end.saturating_sub(1));
        if first == last
            && let Some(info) = self.rows.view_at(first).table.as_ref()
        {
            let Some(table_row) = info.grid.rows.get(info.row) else {
                return false;
            };
            if table_row.kind == TableRowKind::Delimiter {
                return false;
            }
            return table_row
                .cells
                .iter()
                .any(|cell| cell.range.start <= range.start && range.end <= cell.range.end);
        }
        !self
            .rows
            .iter_range(first..last + 1)
            .any(|row| row.readonly)
    }

    /// Whether the row at a source offset is read-only.
    pub fn is_readonly_at(&self, offset: usize) -> bool {
        let Some(row) = self.rows.get(self.row_for_offset(offset)) else {
            return false;
        };
        if let Some(info) = row.table.as_ref() {
            let Some(table_row) = info.grid.rows.get(info.row) else {
                return true;
            };
            if table_row.kind == TableRowKind::Delimiter {
                return true;
            }
            return !table_row
                .cells
                .iter()
                .any(|cell| cell.range.start <= offset && offset <= cell.range.end);
        }
        row.readonly
    }

    /// Classified link target at a source offset, if that offset is inside a
    /// link run. Local targets are resolved by the app layer.
    pub fn link_at(&self, offset: usize) -> Option<&LinkTarget> {
        let row = self.rows.get(self.row_for_offset(offset))?;
        let local = offset.clamp(row.source_start(), row.source_end()) - row.source_start();
        let row = self.rows.raw_row(self.row_for_offset(offset));
        row.spans
            .iter()
            .find(|span| span.range.contains(&local))
            .and_then(|span| span.url.as_deref())
    }

    /// Footnote label when `offset` is inside a `[^label]` reference.
    ///
    /// Footnote references are ordinary runs whose marker bytes stay in the
    /// row text, so pointer navigation can recover the label from the source
    /// without storing it per span. An escaped `\[^label]` is not a reference.
    pub fn footnote_label_at(&self, offset: usize) -> Option<&str> {
        let index = self.row_for_offset(offset);
        let view = self.rows.get(index)?;
        let local = offset
            .saturating_sub(view.source_start())
            .min(view.text.len());
        // Include the caret byte and the next one so a reference starting at
        // the click offset (`[^a]`, caret on `[` or `^`) still resolves.
        let probe_end = (local + 2).min(view.text.len());
        let row = self.rows.raw_row(index);
        let before = row.text.get(..probe_end)?;
        let open = before.rfind("[^")?;
        if open > local || before.get(..open).is_some_and(|text| text.ends_with('\\')) {
            return None;
        }
        let close = open + 2 + row.text.get(open + 2..)?.find(']')?;
        (local <= close)
            .then(|| row.text.get(open + 2..close))
            .flatten()
            .filter(|label| !label.is_empty())
    }

    /// Footnote label when `offset` is inside a rendered `[^label]` citation.
    ///
    /// Unlike [`Self::footnote_label_at`], the definition prefix `[^label]:`
    /// is not a citation. Pointer navigation uses this so clicking the
    /// definition marker cannot be mistaken for a forward reference.
    pub fn footnote_reference_label_at(&self, offset: usize) -> Option<&str> {
        let row = self.rows.get(self.row_for_offset(offset))?;
        let local = offset
            .saturating_sub(row.source_start())
            .min(row.text.len());
        if !row
            .spans
            .iter()
            .any(|span| span.footnote && span.range.contains(&local))
        {
            return None;
        }
        self.footnote_label_at(offset)
    }

    /// Source offset of the first line of `label`'s in-place definition.
    pub fn footnote_definition_offset(&self, label: &str) -> Option<usize> {
        self.rows.iter().find_map(|row| {
            let info = row.footnote.as_ref()?;
            (info.label == label || info.label.eq_ignore_ascii_case(label))
                .then_some(row.source_start() + info.prefix.end)
        })
    }

    /// Source offset of the first `[^label]` citation, if any.
    ///
    /// The definition's own `[^label]:` marker is not a citation. A reference
    /// inside another definition's body is, so scanning resumes after the
    /// protected prefix on definition rows.
    pub fn footnote_reference_offset(&self, label: &str) -> Option<usize> {
        self.rows.iter().find_map(|row| {
            let mut from = row.footnote.as_ref().map_or(0, |info| info.prefix.end);
            while let Some(relative) = row.text.get(from..)?.find("[^") {
                let at = from + relative;
                if let Some(found) = self.footnote_label_at(row.source_start() + at)
                    && found.eq_ignore_ascii_case(label)
                {
                    return Some(row.source_start() + at);
                }
                from = at + 2;
            }
            None
        })
    }
}
