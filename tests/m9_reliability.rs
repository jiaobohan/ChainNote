//! M9 property/fuzz-style tests for core editing, search, Markdown parsing,
//! and persistence degradation. Deterministic seeds come from proptest.

use std::fs;

use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::app::settings::{self, MAX_FONT_SIZE, MAX_RECENT_MAX, MIN_FONT_SIZE};
use chainnote::core::document::Document;
use chainnote::core::markdown;
use chainnote::core::wysiwyg::{FontMetrics, WysiwygLayout};
use proptest::prelude::*;

fn plain_controller(text: &str) -> EditorController {
    // Build from a document so setup does not add history entries that would
    // be undone by the property's final undo loop.
    let mut controller = EditorController::from_document(Document::from_text(text.to_owned()));
    controller.set_view_mode(ViewMode::Source);
    controller
}

#[test]
fn every_generated_offset_is_a_char_boundary() {
    // Tiny sanity check for the property helper assumptions.
    let mut controller = plain_controller("abc");
    assert!(controller.replace_source_range(0..1, "é", 2, 2));
    assert!(
        controller
            .document()
            .text()
            .is_char_boundary(controller.cursor())
    );
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        max_shrink_iters: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn arbitrary_edit_sequences_undo_and_redo_without_panicking(
        original in "[a-z \n]{0,160}",
        operations in prop::collection::vec((0u8..4, 0u8..24, 0u8..8), 0..24),
    ) {
        let mut controller = plain_controller(&original);
        for (kind, offset_seed, length_seed) in operations {
            let text = controller.document().text().to_owned();
            let length = text.len();
            let offset = (offset_seed as usize) % (length + 1);
            let count = (length_seed as usize).min(length.saturating_sub(offset));
            match kind {
                0 => {
                    let inserted = "x";
                    let end = offset;
                    controller.replace_source_range(offset..end, inserted, offset + inserted.len(), offset + inserted.len());
                }
                1 if count > 0 => {
                    let end = offset + count;
                    controller.replace_source_range(offset..end, "", offset, offset);
                }
                2 if count > 0 => {
                    let end = offset + count;
                    controller.replace_source_range(offset..end, "yz", offset + 2, offset + 2);
                }
                _ => {}
            }
            let text = controller.document().text();
            prop_assert!(controller.cursor() <= text.len());
            prop_assert!(controller.anchor() <= text.len());
            prop_assert!(text.is_char_boundary(controller.cursor()));
            prop_assert!(text.is_char_boundary(controller.anchor()));
            prop_assert!(controller.selection().end <= text.len());
        }

        let final_text = controller.document().text().to_owned();
        while controller.undo() {}
        prop_assert_eq!(controller.document().text(), original.as_str());
        while controller.redo() {}
        prop_assert_eq!(controller.document().text(), final_text.as_str());
    }

    #[test]
    fn replace_all_is_one_undoable_transaction(
        text in "[ab ]{0,120}",
        replacement in "[XY]{0,6}",
    ) {
        let mut controller = plain_controller(&text);
        controller.set_search_query("ab".to_owned(), true, false);
        let expected = controller.search_status().total;
        let count = controller.replace_all(&replacement);
        prop_assert_eq!(count, expected);
        if count > 0 {
            prop_assert!(controller.document().text().contains(replacement.as_str()));
            prop_assert!(controller.undo());
            prop_assert_eq!(controller.document().text(), text.as_str());
        } else {
            prop_assert_eq!(controller.document().text(), text.as_str());
        }
    }

    #[test]
    fn markdown_and_wysiwyg_layout_keep_ranges_valid(source in ".{0,240}") {
        let doc = markdown::parse(&source);
        let layout = WysiwygLayout::build(&source, &doc);
        prop_assert_eq!(layout.row_count(), source.split('\n').count());
        for row in &layout.rows {
            prop_assert!(row.source_start() <= row.source_end());
            prop_assert!(row.source_end() <= source.len());
            prop_assert!(source.is_char_boundary(row.source_start()));
            prop_assert!(source.is_char_boundary(row.source_end()));
            prop_assert!(row.font_size.is_finite() && row.font_size > 0.0);
            prop_assert!(row.height.is_finite() && row.height > 0.0);
            prop_assert!(row.char_width().is_finite() && row.char_width() > 0.0);
        }
        if !source.is_empty() {
            let caret = layout.caret(source.len());
            prop_assert!(caret.x.is_finite() && caret.y.is_finite());
            let hit = layout.hit_test(caret.x, caret.y);
            prop_assert!(hit <= source.len());
            prop_assert!(source.is_char_boundary(hit));
        }
    }

    #[test]
    fn wrapped_layout_keeps_visual_lines_and_carets_valid(
        source in ".{0,240}",
        width in 60u16..1400,
    ) {
        let doc = markdown::parse(&source);
        let layout = WysiwygLayout::build_with_font_wrap(
            &source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(width as f32),
        );
        prop_assert_eq!(layout.row_count(), source.split('\n').count());
        prop_assert_eq!(
            layout.visual_line_count(),
            layout.rows.iter().map(|row| row.line_count()).sum::<usize>()
        );
        for row in &layout.rows {
            prop_assert!(!row.visual_lines.is_empty());
            prop_assert_eq!(row.visual_lines[0].start, 0);
            prop_assert_eq!(row.visual_lines.last().unwrap().end, row.text.len());
            prop_assert!((row.height - row.line_height * row.line_count() as f32).abs() < 0.01);
            for line in row.visual_lines.iter() {
                prop_assert!(line.start <= line.end);
                prop_assert!(source.is_char_boundary(row.source_start() + line.start));
                prop_assert!(source.is_char_boundary(row.source_start() + line.end));
                if !row.text.is_empty() {
                    prop_assert!(line.start < line.end);
                }
            }
            for pair in row.visual_lines.windows(2) {
                prop_assert_eq!(pair[0].end, pair[1].start);
            }
        }
        for (offset, _) in source.char_indices().chain(std::iter::once((source.len(), ' '))) {
            let position = layout.caret_position(offset).unwrap();
            let row = layout.row(position.row);
            let line = row.visual_line(position.line);
            let local = offset - row.source_start();
            prop_assert!(local >= line.start && local <= line.end);
            prop_assert!(position.column.is_finite() && position.column >= 0.0);
            let x = row.x_at_local_in_line_visible(local, position.line, &[]);
            prop_assert!(x.is_finite() && x >= 0.0);
            let hit = layout.offset_for_line_visible_x(position.row, position.line, x, &[]);
            // Zero-width graphemes (variation selectors, ZWJ) make the exact
            // offset ambiguous at the same x; require a valid boundary inside
            // the same visual line instead of byte equality.
            prop_assert!(source.is_char_boundary(hit));
            prop_assert!(hit >= row.source_start() + line.start);
            prop_assert!(hit <= row.source_start() + line.end);
        }
    }

    #[test]
    fn random_settings_json_never_panics_and_stays_in_range(raw in ".{0,300}") {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        fs::write(&path, raw.as_bytes()).unwrap();
        let loaded = settings::load_from(&path);
        // Err is the expected path for malformed JSON; the important invariant
        // is that valid-but-extreme values are sanitized.
        if let Ok(Some(loaded)) = loaded {
            prop_assert!((MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&loaded.settings.editor.font_size));
            prop_assert!(loaded.settings.recent.max >= 1);
            prop_assert!(loaded.settings.recent.max <= MAX_RECENT_MAX);
            prop_assert!(!loaded.settings.editor.font_family.is_empty());
        }
    }
}
