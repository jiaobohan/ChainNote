//! Slint row model implementation and source syntax checkpoints.

use super::*;
/// Resolve the syntax target for one row.
///
/// Plain Source rows use the document path language; Wysiwyg fenced code rows
/// use the fence language carried by the layout row. Markdown prose, fence
/// delimiter rows, indented code and unknown fence tags return `None`.
pub(crate) fn syntax_row_for(
    layout: &WysiwygLayout,
    row: usize,
    document_language: Option<Language>,
) -> Option<SyntaxRow> {
    let row_view = layout.row(row);
    if row_view.plain {
        return Some(SyntaxRow {
            language: document_language?,
            first: false,
            content_start: 0,
        });
    }
    let (language, first) = row_view.code_highlight()?;
    let content_start = row_view
        .code_content_start()
        .min(row_view.text.len())
        .min(row_view.source_end() - row_view.source_start());
    if !row_view.text.is_char_boundary(content_start) {
        return None;
    }
    Some(SyntaxRow {
        language,
        first,
        content_start,
    })
}
/// Ensure the single-row syntax cache holds the segments for one highlighted
/// row. Both the rendered row DTOs and caret-prefix measurement call this
/// helper so painted spans and measured prefix spans split at the same syntax
/// boundaries. Returns whether the cache holds segments for this row.
pub(crate) fn ensure_source_syntax(
    layout: &WysiwygLayout,
    row: usize,
    syntax_highlighting: bool,
    language: Option<Language>,
    syntax_cache: &mut Option<SourceSyntaxCache>,
    syntax_scan: &mut SourceSyntaxScan,
) -> bool {
    if !syntax_highlighting {
        *syntax_cache = None;
        return false;
    }
    let Some(target) = syntax_row_for(layout, row, language) else {
        *syntax_cache = None;
        return false;
    };
    let row_view = layout.row(row);
    let source_start = row_view.source_start();
    let text_len = row_view.text.len();
    let stale = syntax_cache.as_ref().is_none_or(|cache| {
        cache.row != row || cache.source_start != source_start || cache.text_len != text_len
    });
    if stale {
        let mut state = syntax_scan.state_before_row(layout, row, language);
        if target.first {
            state = SyntaxState::default();
        }
        let content = row_view
            .text
            .get(target.content_start..)
            .unwrap_or_default();
        let mut segments = syntax::highlight_line_with_state(target.language, content, &mut state);
        if target.content_start > 0 {
            for segment in &mut segments {
                segment.range.start += target.content_start;
                segment.range.end += target.content_start;
            }
        }
        syntax_scan.record_row(row, state);
        *syntax_cache = Some(SourceSyntaxCache {
            row,
            source_start,
            text_len,
            segments,
        });
    }
    true
}
impl WysiwygRowsModel {
    pub(crate) fn new(data: Rc<RefCell<RowModelData>>) -> Self {
        Self {
            data,
            notify: ModelNotify::default(),
            #[cfg(test)]
            resets: std::cell::Cell::new(0),
            #[cfg(test)]
            added: std::cell::Cell::new(0),
            #[cfg(test)]
            removed: std::cell::Cell::new(0),
            #[cfg(test)]
            changed: std::cell::Cell::new(0),
        }
    }

    /// Height of the complete row model, including the UI-only tail rows.
    ///
    /// `ListView` derives its `content-height` from the rows it currently has
    /// instantiated, so that estimate changes while scrolling across
    /// variable-height headings, images and the shorter tail rows. The overlay
    /// scrollbar sizes its thumb from this stable total instead.
    pub(crate) fn total_height(&self) -> f32 {
        let data = self.data.borrow();
        let Some(layout) = data.layout.as_ref() else {
            return 0.0;
        };
        layout.total_height + data.tail.rows as f32 * data.tail.height
    }

    /// Install the tail geometry before the next full model reset.
    ///
    /// `reset()` already notifies every row, so the caller must not send
    /// separate `row_added`/`row_removed` notifications for this change.
    pub(crate) fn set_tail_padding_silent(&self, padding: TailPadding) {
        self.data.borrow_mut().tail = padding;
    }

    /// Update the tail geometry in place and notify only the affected rows.
    ///
    /// Used when the viewport height changes without a document rebuild. The
    /// real rows keep their indices; the padding is always the final range of
    /// the model, so added/removed notifications can be sent at the current
    /// visual-line boundary.
    pub(crate) fn set_tail_padding(&self, padding: TailPadding) {
        let (real, old) = {
            let data = self.data.borrow();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            (layout.visual_line_count(), data.tail)
        };
        if old == padding {
            return;
        }
        self.data.borrow_mut().tail = padding;
        let height_changed = (old.height - padding.height).abs() > 0.01;
        let overlap = old.rows.min(padding.rows);
        if padding.rows > old.rows {
            #[cfg(test)]
            self.added.set(self.added.get() + padding.rows - old.rows);
            self.notify
                .row_added(real + old.rows, padding.rows - old.rows);
        } else if padding.rows < old.rows {
            #[cfg(test)]
            self.removed
                .set(self.removed.get() + old.rows - padding.rows);
            self.notify
                .row_removed(real + padding.rows, old.rows - padding.rows);
        }
        if height_changed {
            for index in real..real + overlap {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(index);
            }
        }
    }

    /// Syntax segments for one Source row, using the same cache/state scan as
    /// the rendered row DTO. Used by caret measurement so the hidden text
    /// layout mirrors the painted syntax-split spans.
    pub(crate) fn syntax_segments_for_row(
        &self,
        layout: &WysiwygLayout,
        row: usize,
    ) -> Vec<SyntaxSegment> {
        let mut data = self.data.borrow_mut();
        let RowModelData {
            language,
            syntax_highlighting,
            syntax_cache,
            syntax_scan,
            ..
        } = &mut *data;
        let highlighted = ensure_source_syntax(
            layout,
            row,
            *syntax_highlighting,
            *language,
            syntax_cache,
            syntax_scan,
        );
        if highlighted {
            syntax_cache
                .as_ref()
                .map_or_else(Vec::new, |cache| cache.segments.clone())
        } else {
            Vec::new()
        }
    }

    /// Update the Source-mode syntax highlighting switch without rebuilding
    /// the layout; callers reset or repaint after changing it.
    pub(crate) fn set_syntax_highlighting(&self, enabled: bool) {
        let mut data = self.data.borrow_mut();
        if data.syntax_highlighting == enabled {
            return;
        }
        data.syntax_highlighting = enabled;
        data.syntax_cache = None;
        data.syntax_scan.reset();
    }

    /// Update the indent unit used for ordinary text guides and Tab edits.
    pub(crate) fn set_indent_width(&self, width: u8) {
        let width = if matches!(width, 2 | 4) {
            width
        } else {
            app_settings::DEFAULT_INDENT_WIDTH
        };
        self.data.borrow_mut().indent_width = width;
    }

    /// Install the document context used to resolve relative image paths and
    /// syntax highlighting languages.
    ///
    /// Changing the path clears decoded images and the highlight language so
    /// switching tabs, Save As or rename cannot reuse the previous document's
    /// thumbnail or highlighting.
    pub(crate) fn set_document_path(&self, path: Option<&Path>) {
        let mut data = self.data.borrow_mut();
        data.images.set_document_path(path);
        data.language = syntax::language_for_path(path);
        data.syntax_cache = None;
        data.syntax_scan.reset();
    }

    /// Drop decoded images/failures after the paste copied new files.
    pub(crate) fn clear_images(&self) {
        self.data.borrow_mut().images.clear();
    }

    /// Update the document context and revalidate cached image metadata.
    ///
    /// Activation does not decode anything here: changed entries are removed
    /// and reload lazily when the next layout paints their rows. The caller
    /// resets the model afterwards, so no per-row notification is needed.
    pub(crate) fn revalidate_images_for_document(&self, path: Option<&Path>) -> Vec<String> {
        let mut data = self.data.borrow_mut();
        data.images.set_document_path(path);
        data.language = syntax::language_for_path(path);
        data.syntax_cache = None;
        data.syntax_scan.reset();
        data.images.revalidate()
    }

    /// Force reload one image and notify the rows showing its destination.
    pub(crate) fn refresh_image(&self, info: &wysiwyg::ImageInfo) -> Option<String> {
        let (destinations, error) = {
            let mut data = self.data.borrow_mut();
            data.images.force_reload(info)
        };
        self.notify_image_destinations(&destinations);
        error
    }

    /// Notify only the visual lines of rows whose image destination changed.
    pub(crate) fn notify_image_destinations(&self, destinations: &[String]) {
        if destinations.is_empty() {
            return;
        }
        let targets: HashSet<&str> = destinations.iter().map(String::as_str).collect();
        let mut rows = Vec::new();
        {
            let data = self.data.borrow();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            for row in &layout.rows {
                let standalone = row
                    .image
                    .as_ref()
                    .is_some_and(|image| targets.contains(image.destination.as_str()));
                let inline = row.spans.iter().any(|span| {
                    span.image
                        .as_ref()
                        .is_some_and(|image| targets.contains(image.destination.as_str()))
                });
                if standalone || inline {
                    rows.extend(row.visual_start()..row.visual_start() + row.line_count());
                }
            }
        }
        rows.sort_unstable();
        rows.dedup();
        for row in rows {
            #[cfg(test)]
            self.changed.set(self.changed.get() + 1);
            self.notify.row_changed(row);
        }
    }

    pub(crate) fn reset(
        &self,
        layout: Rc<WysiwygLayout>,
        selection: Range<usize>,
        caret: (usize, usize),
    ) {
        {
            let mut data = self.data.borrow_mut();
            data.layout = Some(layout);
            data.selection = selection;
            data.caret = caret;
            // A rebuild re-derives every row, so a pending IME replacement can
            // no longer match the new layout; the bridge clears its mirror too.
            data.ime_selection = None;
            data.preedit = None;
            data.syntax_cache = None;
            data.syntax_scan.reset();
        }
        #[cfg(test)]
        self.resets.set(self.resets.get() + 1);
        self.notify.reset();
    }

    /// Test-only reset counter used by viewport regression tests.
    #[cfg(test)]
    pub(crate) fn reset_count(&self) -> usize {
        self.resets.get()
    }

    /// Hide `selection` behind the active IME composition.
    ///
    /// Only rows covered by the previous/new range need repainting; the
    /// preedit itself is drawn by the view on the caret row.
    pub(crate) fn set_ime_selection(&self, selection: Option<Range<usize>>) {
        let mut changed = Vec::new();
        let row_count = {
            let mut data = self.data.borrow_mut();
            if data.ime_selection == selection {
                return;
            }
            let old = data.ime_selection.take();
            data.ime_selection = selection.clone();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            for range in [old, selection].into_iter().flatten() {
                if let Some(rows) = layout.selection_visual_range(&range) {
                    changed.extend(*rows.start()..=*rows.end());
                }
            }
            layout.visual_line_count()
        };
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Mark the inline composition range so every visual line it touches can
    /// paint its background. The range is in the preview layout's source
    /// coordinates; `None` clears it.
    pub(crate) fn set_preedit(&self, preedit: Option<Range<usize>>) {
        let mut changed = Vec::new();
        let row_count = {
            let mut data = self.data.borrow_mut();
            if data.preedit == preedit {
                return;
            }
            let old = data.preedit.take();
            data.preedit = preedit.clone();
            let Some(layout) = data.layout.as_ref() else {
                return;
            };
            for range in [old, preedit].into_iter().flatten() {
                if let Some(rows) = layout.selection_visual_range(&range) {
                    changed.extend(*rows.start()..=*rows.end());
                }
            }
            layout.visual_line_count()
        };
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Drop the model's layout reference so the shared `Rc` can be mutated in
    /// place for a resize rewrap. The caller must reset the model synchronously
    /// before the next UI pass.
    pub(crate) fn detach_layout(&self) {
        let mut data = self.data.borrow_mut();
        data.layout = None;
        data.syntax_cache = None;
    }

    /// Install a layout whose text may have changed; drop highlight state.
    #[cfg(test)]
    pub(crate) fn update_layout(&self, layout: Rc<WysiwygLayout>) {
        let mut data = self.data.borrow_mut();
        data.layout = Some(layout);
        data.syntax_cache = None;
        data.syntax_scan.reset();
    }

    /// Install a layout changed only by wrapping/marker visibility; row text
    /// and cross-line highlighter states stay valid.
    pub(crate) fn update_layout_keep_syntax(&self, layout: Rc<WysiwygLayout>) {
        let mut data = self.data.borrow_mut();
        data.layout = Some(layout);
    }

    /// Install a layout after one local edit and invalidate only checkpoints
    /// at or after the edited source row.
    pub(crate) fn update_layout_after_edit(&self, layout: Rc<WysiwygLayout>, edited_row: usize) {
        let mut data = self.data.borrow_mut();
        data.layout = Some(layout);
        data.syntax_cache = None;
        data.syntax_scan.truncate_from(edited_row);
    }

    /// Notify only the rows affected by an in-place local edit.
    ///
    /// The layout must already be installed in the model. Structural
    /// notifications happen first so Slint's repeater sees the new visual-line
    /// count before individual rows are refreshed.
    pub(crate) fn notify_local_edit(
        &self,
        edit: LayoutEdit,
        old_selection_rows: &[usize],
        old_caret_row: Option<usize>,
        selection: Range<usize>,
        caret: (usize, usize),
    ) {
        let edited_row = edit.row;
        {
            let mut data = self.data.borrow_mut();
            data.selection = selection.clone();
            data.caret = caret;
            data.syntax_cache = None;
            data.syntax_scan.truncate_from(edited_row);
        }

        let table_rows = edit.table_rows.clone();
        let inserted_visual = edit.inserted_visual;
        if let Some((index, second_count)) = inserted_visual {
            // A newline split replaces the old row's visual range with two
            // wrapped halves. The first half may wrap differently from the old
            // row, so adjust that range before inserting the second half.
            let first_count = index.saturating_sub(edit.visual);
            if edit.old_visual_count > first_count {
                let removed = edit.old_visual_count - first_count;
                #[cfg(test)]
                self.removed.set(self.removed.get() + removed);
                self.notify.row_removed(index, removed);
            } else if edit.old_visual_count < first_count {
                let added = first_count - edit.old_visual_count;
                #[cfg(test)]
                self.added.set(self.added.get() + added);
                self.notify
                    .row_added(edit.visual + edit.old_visual_count, added);
            }
            #[cfg(test)]
            self.added.set(self.added.get() + second_count);
            self.notify.row_added(index, second_count);
        } else if edit.new_visual_count > edit.old_visual_count {
            #[cfg(test)]
            self.added
                .set(self.added.get() + edit.new_visual_count - edit.old_visual_count);
            self.notify.row_added(
                edit.visual + edit.old_visual_count,
                edit.new_visual_count - edit.old_visual_count,
            );
        } else if edit.new_visual_count < edit.old_visual_count {
            #[cfg(test)]
            self.removed
                .set(self.removed.get() + edit.old_visual_count - edit.new_visual_count);
            self.notify.row_removed(
                edit.visual + edit.new_visual_count,
                edit.old_visual_count - edit.new_visual_count,
            );
        }

        let row_count = self.row_count();
        let visual_delta = edit.new_visual_count as isize - edit.old_visual_count as isize;
        let map_old_row = |old: usize| -> Option<usize> {
            if old < edit.visual {
                Some(old)
            } else if old < edit.visual + edit.old_visual_count {
                None
            } else {
                let mapped = old as isize + visual_delta;
                (mapped >= 0).then_some(mapped as usize)
            }
        };

        let mut changed: Vec<usize> = (edit.visual..edit.visual + edit.new_visual_count).collect();
        changed.extend(
            old_selection_rows
                .iter()
                .filter_map(|row| map_old_row(*row)),
        );
        changed.extend(old_caret_row.and_then(map_old_row));
        {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                if let Some(rows) = layout.selection_visual_range(&selection) {
                    changed.extend(*rows.start()..=*rows.end());
                }
                if let Some(info) = layout.rows.get(caret.0) {
                    changed.push(info.visual_start() + info.line_for_local(caret.1));
                }
            }
        }
        if let Some(rows) = table_rows {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                for index in rows {
                    if let Some(info) = layout.rows.get(index) {
                        changed.push(info.visual_start());
                    }
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Install an active-row wrap change without resetting the whole model.
    ///
    /// Moving the caret into or out of a link, footnote definition or other
    /// Markdown construct can change the visual line count of at most the old
    /// and new active source rows. Emitting row insert/remove notifications
    /// instead of `notify.reset()` lets `ListView` adjust its visible offset in
    /// place and recompute its average-height anchor once, so a plain click
    /// cannot leave a stale average-space scroll target behind.
    ///
    /// `affected` carries `(source_row, old_line_count)` from the outgoing
    /// layout, sorted by row order. The new layout must already be installed by
    /// this method.
    pub(crate) fn notify_active_wrap_change(
        &self,
        layout: Rc<WysiwygLayout>,
        selection: Range<usize>,
        caret: (usize, usize),
        affected: &[(usize, usize)],
        tail_padding: TailPadding,
    ) {
        {
            let mut data = self.data.borrow_mut();
            data.layout = Some(layout.clone());
            data.selection = selection;
            data.caret = caret;
        }

        let mut changed_lines = Vec::new();
        for &(source_row, old_count) in affected {
            let Some(info) = layout.rows.get(source_row) else {
                continue;
            };
            let new_start = info.visual_start();
            let new_count = info.line_count();
            if new_count > old_count {
                let added = new_count - old_count;
                #[cfg(test)]
                self.added.set(self.added.get() + added);
                self.notify.row_added(new_start + old_count, added);
            } else if new_count < old_count {
                let removed = old_count - new_count;
                #[cfg(test)]
                self.removed.set(self.removed.get() + removed);
                self.notify.row_removed(new_start + new_count, removed);
            }
            changed_lines.extend(new_start..new_start + new_count);
        }
        // The tail rows follow the (possibly changed) real visual-line count.
        // Their old rows already shifted with the structural notifications
        // above, so `set_tail_padding` can diff them at the new boundary.
        self.set_tail_padding(tail_padding);
        changed_lines.sort_unstable();
        changed_lines.dedup();
        let row_count = self.row_count();
        for row in changed_lines {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }

    /// Update selection/caret and notify the rows whose geometry changed.
    pub(crate) fn update(
        &self,
        selection: Range<usize>,
        caret: (usize, usize),
        extra_rows: &[usize],
    ) {
        let (old_selection, old_caret, row_count) = {
            let mut data = self.data.borrow_mut();
            let old = (data.selection.clone(), data.caret);
            data.selection = selection.clone();
            data.caret = caret;
            let row_count = data
                .layout
                .as_ref()
                .map_or(0, |layout| layout.visual_line_count());
            (old.0, old.1, row_count)
        };

        let mut changed = Vec::new();
        {
            let data = self.data.borrow();
            if let Some(layout) = data.layout.as_ref() {
                for (row, local) in [old_caret, caret] {
                    if let Some(info) = layout.rows.get(row) {
                        changed.push(info.visual_start() + info.line_for_local(local));
                    }
                }
                // Clicking any wrapped line activates the whole list item, so
                // entering or leaving a prefixed source row restyles all its
                // visual lines. Notify them together so the item indents as a
                // block and the previous active item cannot keep a stale
                // indent.
                if old_caret.0 != caret.0 {
                    for row in [old_caret.0, caret.0] {
                        if let Some(info) = layout.rows.get(row)
                            && info.has_inline_block_prefix()
                        {
                            changed.extend(
                                info.visual_start()..info.visual_start() + info.line_count(),
                            );
                        }
                    }
                }
                if old_selection != selection {
                    if let Some(lines) = layout.selection_visual_range(&old_selection) {
                        changed.extend(lines);
                    }
                    if let Some(lines) = layout.selection_visual_range(&selection) {
                        changed.extend(lines);
                    }
                }
            }
        }
        changed.extend_from_slice(extra_rows);
        changed.sort_unstable();
        changed.dedup();
        for row in changed {
            if row < row_count {
                #[cfg(test)]
                self.changed.set(self.changed.get() + 1);
                self.notify.row_changed(row);
            }
        }
    }
}
impl Model for WysiwygRowsModel {
    type Data = RichRow;

    fn row_count(&self) -> usize {
        let data = self.data.borrow();
        let Some(layout) = data.layout.as_ref() else {
            return 0;
        };
        layout.visual_line_count() + data.tail.rows
    }

    fn row_data(&self, visual: usize) -> Option<Self::Data> {
        let mut data = self.data.borrow_mut();
        let layout = data.layout.clone()?;
        let selection = data.selection.clone();
        let caret = data.caret;
        let ime_selection = data.ime_selection.clone();
        let preedit = data.preedit.clone();
        let real = layout.visual_line_count();
        if visual >= real {
            let index = visual - real;
            return (index < data.tail.rows).then(|| tail_row(index, data.tail));
        }
        let (row, line) = layout.row_for_visual(visual)?;
        let RowModelData {
            images,
            language,
            syntax_highlighting,
            indent_width,
            syntax_cache,
            syntax_scan,
            ..
        } = &mut *data;
        let highlighted = ensure_source_syntax(
            &layout,
            row,
            *syntax_highlighting,
            *language,
            syntax_cache,
            syntax_scan,
        );
        let segments = if highlighted {
            syntax_cache
                .as_ref()
                .map_or(&[][..], |cache| cache.segments.as_slice())
        } else {
            &[][..]
        };
        Some(build_row_with_preedit_with_syntax(
            &layout,
            row,
            line,
            &selection,
            caret.0,
            caret.1,
            ime_selection.as_ref(),
            preedit.as_ref(),
            images,
            segments,
            *indent_width,
        ))
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}
