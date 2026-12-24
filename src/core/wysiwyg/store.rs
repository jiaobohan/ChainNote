//! Chunked row store, Fenwick prefix indexes and iterators.

use super::*;
/// Target row count per chunked row block.
///
/// Small enough that inserting into or rebuilding one block touches only a
/// bounded slice of rows, large enough to keep the block count (and the
/// Fenwick prefix index) tiny for 10 MB documents.
pub(crate) const ROW_BLOCK_TARGET: usize = 128;
/// Split a row block once it grows beyond this many rows.
pub(crate) const ROW_BLOCK_MAX: usize = 256;
/// Merge a small block into its neighbour when the combined size fits.
pub(crate) const ROW_BLOCK_MIN: usize = ROW_BLOCK_TARGET / 2;
/// Fenwick prefix-sum tree over unsigned block totals.
#[derive(Debug, Clone, Default)]
pub(crate) struct FenwickU64 {
    pub(crate) tree: Vec<u64>,
}
impl FenwickU64 {
    pub(crate) fn rebuild(&mut self, values: &[u64]) {
        let n = values.len();
        self.tree.clear();
        self.tree.resize(n + 1, 0);
        for (index, value) in values.iter().enumerate() {
            self.tree[index + 1] = *value;
        }
        for index in 1..=n {
            let parent = index + (index & index.wrapping_neg());
            if parent <= n {
                self.tree[parent] = self.tree[parent].wrapping_add(self.tree[index]);
            }
        }
    }

    pub(crate) fn prefix(&self, count: usize) -> u64 {
        let mut index = count.min(self.tree.len().saturating_sub(1));
        let mut sum = 0u64;
        while index > 0 {
            sum = sum.wrapping_add(self.tree[index]);
            index &= index - 1;
        }
        sum
    }

    pub(crate) fn total(&self) -> u64 {
        self.prefix(self.tree.len().saturating_sub(1))
    }

    pub(crate) fn add(&mut self, index: usize, delta: u64) {
        if delta == 0 {
            return;
        }
        let mut cursor = index + 1;
        while cursor < self.tree.len() {
            self.tree[cursor] = self.tree[cursor].wrapping_add(delta);
            cursor += cursor & cursor.wrapping_neg();
        }
    }

    pub(crate) fn sub(&mut self, index: usize, delta: u64) {
        if delta == 0 {
            return;
        }
        let mut cursor = index + 1;
        while cursor < self.tree.len() {
            self.tree[cursor] = self.tree[cursor].wrapping_sub(delta);
            cursor += cursor & cursor.wrapping_neg();
        }
    }

    pub(crate) fn update(&mut self, index: usize, old: u64, new: u64) {
        if new > old {
            self.add(index, new - old);
        } else if old > new {
            self.sub(index, old - new);
        }
    }

    /// Largest block prefix `k` whose cumulative sum is `<= target`.
    ///
    /// Returns `(k, prefix(k))`; callers guarantee `target` is inside the
    /// total sum so a block remains at index `k`.
    pub(crate) fn locate_prefix(&self, block_count: usize, target: u64) -> (usize, u64) {
        let mut index = 0usize;
        let mut accumulated = 0u64;
        if block_count == 0 {
            return (0, 0);
        }
        let mut step = 1usize << (usize::BITS - 1 - block_count.leading_zeros());
        while step > 0 {
            let next = index + step;
            if next <= block_count {
                let candidate = accumulated.wrapping_add(self.tree.get(next).copied().unwrap_or(0));
                if candidate <= target {
                    index = next;
                    accumulated = candidate;
                }
            }
            step >>= 1;
        }
        (index, accumulated)
    }
}
/// Fenwick prefix-sum tree over floating-point block heights.
#[derive(Debug, Clone, Default)]
pub(crate) struct FenwickF64 {
    pub(crate) tree: Vec<f64>,
}
impl FenwickF64 {
    pub(crate) fn rebuild(&mut self, values: &[f64]) {
        let n = values.len();
        self.tree.clear();
        self.tree.resize(n + 1, 0.0);
        for (index, value) in values.iter().enumerate() {
            self.tree[index + 1] = *value;
        }
        for index in 1..=n {
            let parent = index + (index & index.wrapping_neg());
            if parent <= n {
                self.tree[parent] += self.tree[index];
            }
        }
    }

    pub(crate) fn prefix(&self, count: usize) -> f64 {
        let mut index = count.min(self.tree.len().saturating_sub(1));
        let mut sum = 0.0f64;
        while index > 0 {
            sum += self.tree[index];
            index &= index - 1;
        }
        sum
    }

    pub(crate) fn total(&self) -> f64 {
        self.prefix(self.tree.len().saturating_sub(1))
    }

    pub(crate) fn add_delta(&mut self, index: usize, delta: f64) {
        if delta == 0.0 {
            return;
        }
        let mut cursor = index + 1;
        while cursor < self.tree.len() {
            self.tree[cursor] += delta;
            cursor += cursor & cursor.wrapping_neg();
        }
    }

    pub(crate) fn update(&mut self, index: usize, old: f64, new: f64) {
        self.add_delta(index, new - old);
    }
}
/// One chunk of rows, widths and their chunk-local totals.
#[derive(Debug, Clone, Default)]
pub(crate) struct RowBlock {
    pub(crate) rows: Vec<Row>,
    pub(crate) widths: Vec<f32>,
    /// Sum of `text.len() + 1` for every row in this block (source bytes plus
    /// the separator newline that precedes the next row).
    pub(crate) source_span: u64,
    pub(crate) height: f64,
    pub(crate) visual_count: u64,
}
impl RowBlock {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            rows: Vec::with_capacity(capacity),
            widths: Vec::with_capacity(capacity),
            source_span: 0,
            height: 0.0,
            visual_count: 0,
        }
    }

    pub(crate) fn from_parts(rows: Vec<Row>, widths: Vec<f32>) -> Self {
        debug_assert_eq!(rows.len(), widths.len());
        let mut block = Self {
            rows,
            widths,
            source_span: 0,
            height: 0.0,
            visual_count: 0,
        };
        block.recompute_totals();
        block
    }

    pub(crate) fn recompute_totals(&mut self) {
        let mut source_span = 0u64;
        let mut height = 0.0f64;
        let mut visual_count = 0u64;
        for row in &self.rows {
            source_span += row.text.len() as u64 + 1;
            height += row.height as f64;
            visual_count += row.line_count() as u64;
        }
        self.source_span = source_span;
        self.height = height;
        self.visual_count = visual_count;
    }

    /// Chunk-local source offset, top and visual start of a row.
    pub(crate) fn offsets_before(&self, local: usize) -> (usize, f32, usize) {
        let mut source = 0usize;
        let mut top = 0.0f64;
        let mut visual = 0usize;
        let end = local.min(self.rows.len());
        for row in &self.rows[..end] {
            source += row.text.len() + 1;
            top += row.height as f64;
            visual += row.line_count();
        }
        (source, top as f32, visual)
    }

    pub(crate) fn totals(&self) -> (u64, f64, u64, usize) {
        (
            self.source_span,
            self.height,
            self.visual_count,
            self.rows.len(),
        )
    }
}
/// Chunked row storage with block-relative coordinates and a Fenwick index.
///
/// Rows no longer carry document-global `source_start`/`top`/`visual_start`
/// fields. Each block stores only its own rows and totals; global coordinates
/// are recovered from the block prefix index, so inserting a row or changing
/// one row's height only touches the bounded block that owns it plus `O(log
/// blocks)` prefix updates.
#[derive(Debug, Clone)]
pub struct RowStore {
    pub(crate) blocks: Vec<RowBlock>,
    pub(crate) source_tree: FenwickU64,
    pub(crate) height_tree: FenwickF64,
    pub(crate) visual_tree: FenwickU64,
    pub(crate) row_tree: FenwickU64,
    pub(crate) len: usize,
}
impl RowStore {
    pub(crate) fn with_capacity(row_capacity: usize) -> Self {
        Self {
            blocks: Vec::with_capacity(row_capacity / ROW_BLOCK_TARGET + 1),
            source_tree: FenwickU64::default(),
            height_tree: FenwickF64::default(),
            visual_tree: FenwickU64::default(),
            row_tree: FenwickU64::default(),
            len: 0,
        }
    }

    /// Append one row while building a layout; call [`Self::finish_build`]
    /// once all rows are pushed.
    pub(crate) fn push_row(&mut self, row: Row, width: f32) {
        let needs_block = self
            .blocks
            .last()
            .is_none_or(|block| block.rows.len() >= ROW_BLOCK_TARGET);
        if needs_block {
            self.blocks.push(RowBlock::with_capacity(ROW_BLOCK_TARGET));
        }
        if let Some(block) = self.blocks.last_mut() {
            block.source_span += row.text.len() as u64 + 1;
            block.height += row.height as f64;
            block.visual_count += row.line_count() as u64;
            block.rows.push(row);
            block.widths.push(width);
        }
        self.len += 1;
    }

    pub(crate) fn finish_build(&mut self) {
        self.rebuild_trees();
    }

    pub(crate) fn rebuild_trees(&mut self) {
        let source: Vec<u64> = self.blocks.iter().map(|block| block.source_span).collect();
        let height: Vec<f64> = self.blocks.iter().map(|block| block.height).collect();
        let visual: Vec<u64> = self.blocks.iter().map(|block| block.visual_count).collect();
        let rows: Vec<u64> = self
            .blocks
            .iter()
            .map(|block| block.rows.len() as u64)
            .collect();
        self.source_tree.rebuild(&source);
        self.height_tree.rebuild(&height);
        self.visual_tree.rebuild(&visual);
        self.row_tree.rebuild(&rows);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn total_height(&self) -> f32 {
        self.height_tree.total() as f32
    }

    pub(crate) fn total_visual(&self) -> usize {
        self.visual_tree.total() as usize
    }

    pub(crate) fn locate_row(&self, index: usize) -> (usize, usize) {
        debug_assert!(index < self.len);
        let (block, base) = self.row_tree.locate_prefix(self.blocks.len(), index as u64);
        let block = block.min(self.blocks.len().saturating_sub(1));
        (block, index - base as usize)
    }

    pub(crate) fn view_at(&self, index: usize) -> RowView<'_> {
        let (block_index, local) = self.locate_row(index);
        let block = &self.blocks[block_index];
        let (local_source, local_top, local_visual) = block.offsets_before(local);
        let source_start = self.source_tree.prefix(block_index) as usize + local_source;
        let top = (self.height_tree.prefix(block_index) + local_top as f64) as f32;
        let visual_start = self.visual_tree.prefix(block_index) as usize + local_visual;
        RowView {
            row: &block.rows[local],
            source_start,
            top,
            visual_start,
        }
    }

    pub fn get(&self, index: usize) -> Option<RowView<'_>> {
        (index < self.len).then(|| self.view_at(index))
    }

    pub(crate) fn raw_row(&self, index: usize) -> &Row {
        let (block_index, local) = self.locate_row(index);
        &self.blocks[block_index].rows[local]
    }

    pub(crate) fn row_mut(&mut self, index: usize) -> &mut Row {
        let (block_index, local) = self.locate_row(index);
        &mut self.blocks[block_index].rows[local]
    }

    #[cfg(test)]
    pub(crate) fn width_at(&self, index: usize) -> f32 {
        let (block_index, local) = self.locate_row(index);
        self.blocks[block_index]
            .widths
            .get(local)
            .copied()
            .unwrap_or(0.0)
    }

    pub(crate) fn source_start_at(&self, index: usize) -> usize {
        let (block_index, local) = self.locate_row(index);
        let (local_source, _, _) = self.blocks[block_index].offsets_before(local);
        self.source_tree.prefix(block_index) as usize + local_source
    }

    pub(crate) fn source_end_at(&self, index: usize) -> usize {
        let (block_index, local) = self.locate_row(index);
        let row = &self.blocks[block_index].rows[local];
        self.source_start_at(index) + row.text.len()
    }

    pub(crate) fn visual_start_at(&self, index: usize) -> usize {
        let (block_index, local) = self.locate_row(index);
        let (_, _, local_visual) = self.blocks[block_index].offsets_before(local);
        self.visual_tree.prefix(block_index) as usize + local_visual
    }

    pub(crate) fn update_block_trees(&mut self, block_index: usize, old: (u64, f64, u64, usize)) {
        let new = self.blocks[block_index].totals();
        self.source_tree.update(block_index, old.0, new.0);
        self.height_tree.update(block_index, old.1, new.1);
        self.visual_tree.update(block_index, old.2, new.2);
        self.row_tree
            .update(block_index, old.3 as u64, new.3 as u64);
    }

    /// Recompute block totals and prefix index after mutating `row_mut` rows.
    pub(crate) fn touch_rows(&mut self, range: Range<usize>) {
        if self.len == 0 || range.start >= range.end {
            return;
        }
        let start = range.start.min(self.len - 1);
        let end = range.end.min(self.len);
        let mut cursor = start;
        while cursor < end {
            let (block_index, local) = self.locate_row(cursor);
            let old = self.blocks[block_index].totals();
            self.blocks[block_index].recompute_totals();
            self.update_block_trees(block_index, old);
            let block_len = self.blocks[block_index].rows.len();
            let next = cursor - local + block_len;
            if next <= cursor {
                break;
            }
            cursor = next;
        }
    }

    /// Recompute block totals and prefix indexes for the blocks owning sorted
    /// row indices.
    pub(crate) fn touch_row_indices(&mut self, rows: &[usize]) {
        if self.len == 0 || rows.is_empty() {
            return;
        }
        let mut previous_block = None;
        for &index in rows {
            if index >= self.len {
                continue;
            }
            let (block_index, _) = self.locate_row(index);
            if previous_block == Some(block_index) {
                continue;
            }
            previous_block = Some(block_index);
            let old = self.blocks[block_index].totals();
            self.blocks[block_index].recompute_totals();
            self.update_block_trees(block_index, old);
        }
    }

    /// Replace one row in place and refresh its block totals/index.
    pub(crate) fn set_row(&mut self, index: usize, row: Row, width: f32) {
        let (block_index, local) = self.locate_row(index);
        let old = self.blocks[block_index].totals();
        self.blocks[block_index].rows[local] = row;
        self.blocks[block_index].widths[local] = width;
        self.blocks[block_index].recompute_totals();
        self.update_block_trees(block_index, old);
    }

    /// Insert rows at `index`, splitting oversized blocks.
    pub(crate) fn insert_rows_at(&mut self, index: usize, rows: Vec<Row>, widths: Vec<f32>) {
        debug_assert_eq!(rows.len(), widths.len());
        if rows.is_empty() {
            return;
        }
        let old_len = self.len;
        let index = index.min(old_len);
        if self.blocks.is_empty() {
            let total = rows.len();
            let mut rows = rows.into_iter().zip(widths);
            let mut remaining = total;
            while remaining > 0 {
                let take = remaining.min(ROW_BLOCK_TARGET);
                let mut block_rows = Vec::with_capacity(take);
                let mut block_widths = Vec::with_capacity(take);
                for _ in 0..take {
                    if let Some((row, width)) = rows.next() {
                        block_rows.push(row);
                        block_widths.push(width);
                    }
                }
                self.blocks
                    .push(RowBlock::from_parts(block_rows, block_widths));
                remaining -= take;
            }
            self.len = total;
            self.rebuild_trees();
            return;
        }
        let (block_index, local) = if index == old_len {
            let last = self.blocks.len() - 1;
            (last, self.blocks[last].rows.len())
        } else {
            self.locate_row(index)
        };
        let old = self.blocks[block_index].totals();
        let added = rows.len();
        self.blocks[block_index].rows.splice(local..local, rows);
        self.blocks[block_index].widths.splice(local..local, widths);
        self.blocks[block_index].recompute_totals();
        self.len += added;

        let mut structure_changed = false;
        let mut affected_end = block_index;
        let mut scan = block_index;
        while scan <= affected_end {
            if self.blocks[scan].rows.len() > ROW_BLOCK_MAX {
                let split_at = self.blocks[scan].rows.len() / 2;
                let rows_tail = self.blocks[scan].rows.split_off(split_at);
                let widths_tail = self.blocks[scan].widths.split_off(split_at);
                self.blocks[scan].recompute_totals();
                let tail = RowBlock::from_parts(rows_tail, widths_tail);
                self.blocks.insert(scan + 1, tail);
                structure_changed = true;
                affected_end += 1;
                // Recheck the left half before moving on.
                continue;
            }
            scan += 1;
        }
        if structure_changed {
            self.rebuild_trees();
        } else {
            self.update_block_trees(block_index, old);
        }
    }

    /// Remove rows in `[range.start, range.end)`.
    pub(crate) fn remove_range(&mut self, range: Range<usize>) {
        let start = range.start.min(self.len);
        let end = range.end.min(self.len);
        if start >= end {
            return;
        }
        let removed = end - start;
        if start == 0 && end == self.len {
            self.blocks.clear();
            self.len = 0;
            self.rebuild_trees();
            return;
        }
        let (start_block, start_local) = self.locate_row(start);
        if end == self.len {
            let block = &mut self.blocks[start_block];
            block.rows.drain(start_local..);
            block.widths.drain(start_local..);
            block.recompute_totals();
            self.blocks.truncate(start_block + 1);
            if self.blocks[start_block].rows.is_empty() && start_block > 0 {
                self.blocks.remove(start_block);
            }
        } else {
            let (end_block, end_local) = self.locate_row(end);
            if start_block == end_block {
                let block = &mut self.blocks[start_block];
                block.rows.drain(start_local..end_local);
                block.widths.drain(start_local..end_local);
                if block.rows.is_empty() {
                    self.blocks.remove(start_block);
                } else {
                    block.recompute_totals();
                }
            } else {
                {
                    let start = &mut self.blocks[start_block];
                    start.rows.drain(start_local..);
                    start.widths.drain(start_local..);
                    if !start.rows.is_empty() {
                        start.recompute_totals();
                    }
                }
                {
                    let finish = &mut self.blocks[end_block];
                    finish.rows.drain(..end_local);
                    finish.widths.drain(..end_local);
                    finish.recompute_totals();
                }
                if self.blocks[start_block].rows.is_empty() {
                    // Remove the empty start block and the fully removed middle
                    // blocks, leaving the drained end block at `start_block`.
                    self.blocks.drain(start_block..end_block);
                } else {
                    self.blocks.drain(start_block + 1..end_block);
                }
            }
        }
        self.len -= removed;
        if self.blocks.is_empty() {
            self.len = 0;
            self.rebuild_trees();
            return;
        }
        // Merge small neighbours so repeated edits cannot leave many tiny
        // blocks; full-size neighbours stay split to avoid insert/delete
        // thrash around the split threshold.
        let mut cursor = 0usize;
        while cursor + 1 < self.blocks.len() {
            let left = self.blocks[cursor].rows.len();
            let right = self.blocks[cursor + 1].rows.len();
            if (left < ROW_BLOCK_MIN || right < ROW_BLOCK_MIN) && left + right <= ROW_BLOCK_MAX {
                let mut tail = self.blocks.remove(cursor + 1);
                let block = &mut self.blocks[cursor];
                block.rows.append(&mut tail.rows);
                block.widths.append(&mut tail.widths);
                block.recompute_totals();
                cursor = cursor.saturating_sub(1);
            } else {
                cursor += 1;
            }
        }
        self.rebuild_trees();
    }

    /// Replace `range` with `rows`, reusing blocks for equal-length rewrites.
    pub(crate) fn replace_range(&mut self, range: Range<usize>, rows: Vec<Row>, widths: Vec<f32>) {
        debug_assert_eq!(rows.len(), widths.len());
        let start = range.start.min(self.len);
        let end = range.end.min(self.len);
        let replaced = end.saturating_sub(start);
        if replaced == rows.len() && replaced > 0 {
            let mut rows = rows.into_iter();
            let mut widths = widths.into_iter();
            let mut cursor = start;
            while cursor < end {
                let (block_index, local) = self.locate_row(cursor);
                let available = self.blocks[block_index].rows.len() - local;
                let take = available.min(end - cursor);
                let old = self.blocks[block_index].totals();
                for offset in 0..take {
                    if let (Some(row), Some(width)) = (rows.next(), widths.next()) {
                        self.blocks[block_index].rows[local + offset] = row;
                        self.blocks[block_index].widths[local + offset] = width;
                    }
                }
                self.blocks[block_index].recompute_totals();
                self.update_block_trees(block_index, old);
                cursor += take;
            }
            return;
        }
        self.remove_range(start..end);
        self.insert_rows_at(start, rows, widths);
    }

    /// Move all rows and widths out of the store (used for small windows).
    pub(crate) fn into_rows_and_widths(self) -> (Vec<Row>, Vec<f32>) {
        let capacity = self.len;
        let mut rows = Vec::with_capacity(capacity);
        let mut widths = Vec::with_capacity(capacity);
        for block in self.blocks {
            rows.extend(block.rows);
            widths.extend(block.widths);
        }
        (rows, widths)
    }

    pub fn iter(&self) -> RowsIter<'_> {
        self.iter_range(0..self.len)
    }

    pub fn iter_range(&self, range: Range<usize>) -> RowsIter<'_> {
        let start = range.start.min(self.len);
        let end = range.end.min(self.len).max(start);
        if start >= end {
            return RowsIter {
                store: self,
                front: start,
                back: start,
                block: self.blocks.len(),
                local: 0,
                source_start: 0,
                top: 0.0,
                visual_start: 0,
            };
        }
        let (block, local) = self.locate_row(start);
        let (local_source, local_top, local_visual) = self.blocks[block].offsets_before(local);
        RowsIter {
            store: self,
            front: start,
            back: end,
            block,
            local,
            source_start: self.source_tree.prefix(block) as usize + local_source,
            top: self.height_tree.prefix(block) + local_top as f64,
            visual_start: self.visual_tree.prefix(block) as usize + local_visual,
        }
    }

    pub fn first(&self) -> Option<RowView<'_>> {
        self.get(0)
    }

    pub fn last(&self) -> Option<RowView<'_>> {
        self.len.checked_sub(1).and_then(|index| self.get(index))
    }

    pub(crate) fn partition_point<F>(&self, mut predicate: F) -> usize
    where
        F: FnMut(RowView<'_>) -> bool,
    {
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if predicate(self.view_at(mid)) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    pub(crate) fn row_for_offset(&self, offset: usize) -> usize {
        if self.len == 0 {
            return 0;
        }
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.source_start_at(mid) <= offset {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.saturating_sub(1).min(self.len - 1)
    }

    pub(crate) fn row_for_visual(&self, visual: usize) -> Option<(usize, usize)> {
        if self.len == 0 {
            return None;
        }
        let visual = visual.min(self.total_visual().saturating_sub(1));
        let mut lo = 0usize;
        let mut hi = self.len;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.visual_start_at(mid) <= visual {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let row = lo.saturating_sub(1).min(self.len - 1);
        Some((row, visual - self.visual_start_at(row)))
    }

    pub(crate) fn max_width(&self, minimum: f32) -> f32 {
        let mut width = minimum;
        for block in &self.blocks {
            for value in &block.widths {
                width = width.max(*value);
            }
        }
        width
    }

    pub(crate) fn for_each_row_mut_from<F>(&mut self, from: usize, mut apply: F)
    where
        F: FnMut(&mut Row),
    {
        if self.len == 0 || from >= self.len {
            return;
        }
        let (block_index, local) = self.locate_row(from);
        for (index, block) in self.blocks.iter_mut().enumerate().skip(block_index) {
            let start = if index == block_index { local } else { 0 };
            for row in &mut block.rows[start..] {
                apply(row);
            }
        }
    }
}
impl<'a> IntoIterator for &'a RowStore {
    type Item = RowView<'a>;
    type IntoIter = RowsIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl std::ops::Index<usize> for RowStore {
    type Output = Row;

    fn index(&self, index: usize) -> &Row {
        self.raw_row(index)
    }
}
/// Borrowed view of one row with its document-global coordinates resolved
/// from the owning [`RowStore`].
#[derive(Debug, Clone, Copy)]
pub struct RowView<'a> {
    pub(crate) row: &'a Row,
    pub(crate) source_start: usize,
    pub(crate) top: f32,
    pub(crate) visual_start: usize,
}
impl RowView<'_> {
    pub fn row(&self) -> &Row {
        self.row
    }

    /// Byte offset of the row start in the full document.
    pub fn source_start(&self) -> usize {
        self.source_start
    }

    /// Byte offset just past the row text (excluding the newline).
    pub fn source_end(&self) -> usize {
        self.source_start + self.row.text.len()
    }

    /// Visual top of the row in the full content coordinate space.
    pub fn top(&self) -> f32 {
        self.top
    }

    /// Index of the first visual line in the flat `ListView` model.
    pub fn visual_start(&self) -> usize {
        self.visual_start
    }

    /// Byte offset in the full document for a row-local byte offset.
    pub fn source_offset(&self, local: usize) -> usize {
        self.source_start + local.min(self.row.text.len())
    }

    /// Horizontal caret position for a global source offset.
    pub fn x_at_source(&self, offset: usize) -> f32 {
        self.row
            .x_at_local(offset.saturating_sub(self.source_start))
    }

    /// Horizontal display position for a global source offset.
    pub fn x_at_source_visible(&self, offset: usize, visible_markers: &[Range<usize>]) -> f32 {
        self.row
            .x_at_local_visible(offset.saturating_sub(self.source_start), visible_markers)
    }

    /// Horizontal display position for a global source offset.
    pub fn display_x_at_source(&self, offset: usize, hide_markers: bool) -> f32 {
        self.row
            .display_x_at_local(offset.saturating_sub(self.source_start), hide_markers)
    }
}
impl std::ops::Deref for RowView<'_> {
    type Target = Row;

    fn deref(&self) -> &Row {
        self.row
    }
}
pub struct RowsIter<'a> {
    pub(crate) store: &'a RowStore,
    pub(crate) front: usize,
    pub(crate) back: usize,
    pub(crate) block: usize,
    pub(crate) local: usize,
    pub(crate) source_start: usize,
    pub(crate) top: f64,
    pub(crate) visual_start: usize,
}
impl<'a> Iterator for RowsIter<'a> {
    type Item = RowView<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        while self.block < self.store.blocks.len()
            && self.local >= self.store.blocks[self.block].rows.len()
        {
            self.block += 1;
            self.local = 0;
        }
        let block = self.store.blocks.get(self.block)?;
        let row = block.rows.get(self.local)?;
        let view = RowView {
            row,
            source_start: self.source_start,
            top: self.top as f32,
            visual_start: self.visual_start,
        };
        self.local += 1;
        self.front += 1;
        self.source_start += row.text.len() + 1;
        self.top += row.height as f64;
        self.visual_start += row.line_count();
        Some(view)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.back.saturating_sub(self.front);
        (remaining, Some(remaining))
    }
}
impl DoubleEndedIterator for RowsIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        self.back -= 1;
        Some(self.store.view_at(self.back))
    }
}
impl ExactSizeIterator for RowsIter<'_> {}
