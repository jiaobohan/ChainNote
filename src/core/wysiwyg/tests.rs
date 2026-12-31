use super::*;
use crate::core::markdown;

const SAMPLE: &str = "# 标题\n\n段落 **粗体** 与 `code`。\n\n- 项目\n  - 嵌套\n\n> 引用\n\n```rust\nfn main() {}\n```\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n![图](x.png)\n";

fn layout(source: &str) -> WysiwygLayout {
    WysiwygLayout::build(source, &markdown::parse(source))
}

#[test]
fn rows_cover_every_source_line_and_keep_markers() {
    let source = SAMPLE;
    let layout = layout(source);
    assert_eq!(layout.row_count(), source.lines().count() + 1);
    assert_eq!(layout.row(0).text, "# 标题");
    assert_eq!(layout.row(0).kind, RowKind::Heading(1));
    assert!(layout.row(0).spans.iter().any(|span| span.marker));
    assert!(!layout.row(0).spans.iter().any(|span| span.bold));
    assert!(
        layout
            .rows
            .iter()
            .any(|row| row.kind == RowKind::CodeBlock && row.spans[0].code)
    );
    let paragraph = layout
        .rows
        .iter()
        .find(|row| row.text.contains("行内代码") || row.text.contains("`code`"))
        .expect("inline code row");
    assert!(
        paragraph
            .spans
            .iter()
            .any(|span| span.marker && paragraph.text[span.range.clone()].contains('`'))
    );
    assert!(
        layout
            .rows
            .iter()
            .any(|row| row.kind == RowKind::Table && row.readonly)
    );
    assert!(layout.rows.last().unwrap().text.is_empty());
}

#[test]
fn fenced_code_rows_carry_language_and_content_start() {
    let top = layout("```rust\nfn main() {}\n```\n");
    assert_eq!(top.row(0).code_highlight(), None);
    assert!(top.row(0).is_code_fence());
    assert_eq!(top.row(1).code_highlight(), Some((Language::Rust, true)));
    assert_eq!(top.row(1).code_content_start(), 0);
    assert_eq!(top.row(2).code_highlight(), None);
    assert!(top.row(2).is_code_fence());
    assert_eq!(top.row(3).code_highlight(), None);

    let multiline = layout("```py\nx = 1\ny = 2\n```\n");
    assert_eq!(
        multiline.row(1).code_highlight(),
        Some((Language::Python, true))
    );
    assert_eq!(
        multiline.row(2).code_highlight(),
        Some((Language::Python, false))
    );

    let quoted = layout("> ```rust\n> fn main() {}\n> ```\n");
    assert_eq!(quoted.row(1).code_highlight(), Some((Language::Rust, true)));
    assert_eq!(quoted.row(1).code_content_start(), 2);
    assert_eq!(&quoted.row(1).text[2..], "fn main() {}");

    let listed = layout("-   ```rust\n    fn main() {}\n    ```\n");
    assert_eq!(listed.row(1).code_highlight(), Some((Language::Rust, true)));
    let start = listed.row(1).code_content_start();
    assert_eq!(start, 2);
    assert_eq!(&listed.row(1).text[start..], "  fn main() {}");

    // Unknown/missing info strings still mark fence rows but never content.
    for source in ["```\nx\n```\n", "```unknown\nx\n```\n"] {
        let layout = layout(source);
        assert!(layout.row(0).is_code_fence());
        assert_eq!(layout.row(1).code_highlight(), None);
        assert!(layout.row(2).is_code_fence());
    }
    // Indented code blocks have no fenced language or fence sentinel.
    let indented = layout("    code\n");
    assert_eq!(indented.row(0).code_highlight(), None);
    assert!(!indented.row(0).is_code_fence());
    // Blank content lines still carry the language and block-start flag.
    let blank = layout("```rust\n\nlet x = 1;\n```\n");
    assert_eq!(blank.row(1).code_highlight(), Some((Language::Rust, true)));
    assert_eq!(blank.row(2).code_highlight(), Some((Language::Rust, false)));

    // Editing the opening fence info string reparses the block and updates
    // the content-row language instead of leaving stale metadata.
    let edited_source = "```py\nfn main() {}\n```\n";
    let mut editing = layout("```rust\nfn main() {}\n```\n");
    assert!(editing.apply_local_edit(3..7, "py").is_some());
    assert_eq!(
        editing.row(1).code_highlight(),
        Some((Language::Python, true))
    );
    assert_layout_matches(&editing, &layout(edited_source));

    // Adding an info string to a bare opening fence follows the same path.
    let inserted_source = "```rust\nfn main() {}\n```\n";
    let mut inserted = layout("```\nfn main() {}\n```\n");
    assert!(inserted.apply_local_edit(3..3, "rust").is_some());
    assert_eq!(
        inserted.row(1).code_highlight(),
        Some((Language::Rust, true))
    );
    assert_layout_matches(&inserted, &layout(inserted_source));
}

#[test]
fn fenced_code_fences_reveal_while_caret_is_inside_the_block() {
    let info = format!("```{}", "r".repeat(30));
    let source = format!("before\n\n{info}\nlet x = 1;\n```\n\nafter\n");
    let mut layout = wrapped(&source, width_for_columns(16.0));
    assert_eq!(layout.row(2).line_count(), 1);
    let code = source.find("let x").unwrap();
    let position = layout.caret_position(code).unwrap();
    assert_eq!(
        layout.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((2, Some(4)))
    );
    assert_eq!(layout.code_fence_rows_for_caret(None), None);

    let changed = layout.set_marker_focus(Some((position.row, position.local)), 0..0);
    assert!(changed.iter().any(|(row, _)| *row == 2), "{changed:?}");
    assert!(changed.iter().any(|(row, _)| *row == 4), "{changed:?}");
    assert!(
        layout.row(2).line_count() > 1,
        "revealed fence source wraps: {:?}",
        visual_texts(&layout.row(2))
    );

    let after = source.find("after").unwrap();
    let position = layout.caret_position(after).unwrap();
    let changed = layout.set_marker_focus(Some((position.row, position.local)), 0..0);
    assert!(changed.iter().any(|(row, _)| *row == 2), "{changed:?}");
    assert!(changed.iter().any(|(row, _)| *row == 4), "{changed:?}");
    assert_eq!(layout.row(2).line_count(), 1);
    assert_eq!(layout.code_fence_rows_for_caret(None), None);
    let after_position = layout.caret_position(after).unwrap();
    assert_eq!(
        layout.code_fence_rows_for_caret(Some((after_position.row, after_position.local))),
        None
    );
}

#[test]
fn code_fence_rows_cover_empty_unclosed_and_container_blocks() {
    let empty = "```\n```\nafter\n";
    let built = layout(empty);
    assert_eq!(
        built.code_fence_rows_for_caret(Some((0, 0))),
        Some((0, Some(1)))
    );
    let after = built.caret_position(empty.find("after").unwrap()).unwrap();
    assert_eq!(
        built.code_fence_rows_for_caret(Some((after.row, after.local))),
        None
    );

    let unclosed = "```rust\nlet x = 1;\n";
    let built = layout(unclosed);
    let position = built
        .caret_position(unclosed.find("let x").unwrap())
        .unwrap();
    assert_eq!(
        built.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((0, None))
    );

    let quoted = "> ```rust\n> let x = 1;\n> ```\n";
    let built = layout(quoted);
    let position = built.caret_position(quoted.find("let x").unwrap()).unwrap();
    assert_eq!(
        built.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((0, Some(2)))
    );

    let listed = "-   ```rust\n    let x = 1;\n    ```\n";
    let built = layout(listed);
    let position = built.caret_position(listed.find("let x").unwrap()).unwrap();
    assert_eq!(
        built.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((0, Some(2)))
    );

    let indented = "    let x = 1;\n";
    let built = layout(indented);
    assert_eq!(built.code_fence_rows_for_caret(Some((0, 0))), None);

    let adjacent = "```a\nx\n```\n```b\ny\n```\n";
    let built = layout(adjacent);
    let position = built.caret_position(adjacent.find('y').unwrap()).unwrap();
    assert_eq!(
        built.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((3, Some(5)))
    );
}

#[test]
fn fenced_code_block_ranges_follow_local_edits() {
    let source = "before\n\n```rust\nlet x = 1;\n```\n\nafter\n";
    let code = source.find("let x").unwrap();
    let mut edited = wrapped(source, width_for_columns(40.0));
    assert!(edited.apply_local_edit(code..code, "let ").is_some());
    let inserted = code + "let ".len();
    let position = edited.caret_position(inserted).unwrap();
    assert_eq!(
        edited.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((2, Some(4)))
    );

    let before_end = "before".len();
    let mut stacked = wrapped(source, width_for_columns(40.0));
    assert!(
        stacked
            .apply_local_edit(before_end..before_end, "\n")
            .is_some()
    );
    let shifted_source = "before\n\n\n```rust\nlet x = 1;\n```\n\nafter\n";
    let position = stacked
        .caret_position(shifted_source.find("let x").unwrap())
        .unwrap();
    assert_eq!(
        stacked.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((3, Some(5)))
    );

    let split_at = source.find('x').unwrap();
    let mut split = wrapped(source, width_for_columns(40.0));
    assert!(split.apply_local_edit(split_at..split_at, "\n").is_some());
    let split_source = "before\n\n```rust\nlet \nx = 1;\n```\n\nafter\n";
    let position = split
        .caret_position(split_source.find('x').unwrap())
        .unwrap();
    assert_eq!(
        split.code_fence_rows_for_caret(Some((position.row, position.local))),
        Some((2, Some(5)))
    );
}

#[test]
fn trailing_space_at_heading_end_moves_the_caret() {
    let plain = layout("# 标题\n");
    let spaced = layout("# 标题 \n");
    let plain_row = plain.row(0);
    let spaced_row = spaced.row(0);
    assert_eq!(spaced_row.text, "# 标题 ");
    assert!(
        spaced_row.spans.last().is_some_and(|span| !span.marker),
        "trailing space must not be a hidden marker: {:?}",
        spaced_row.spans
    );

    let plain_visible = visible_markers_for_caret(&plain_row, plain_row.text.len());
    let spaced_visible = visible_markers_for_caret(&spaced_row, spaced_row.text.len());
    let plain_x = plain_row.x_at_local_visible(plain_row.text.len(), &plain_visible);
    let spaced_x = spaced_row.x_at_local_visible(spaced_row.text.len(), &spaced_visible);
    assert!(
        spaced_x > plain_x,
        "caret after a trailing space must advance: plain={plain_x} spaced={spaced_x}"
    );
}

#[test]
fn closing_heading_markers_stay_hidden_when_trailing_space_follows() {
    let layout = layout("## 标题 ## \n");
    let row = layout.row(0);
    let last = row.spans.last().expect("trailing space span");
    assert!(!last.marker);
    assert_eq!(&row.text[last.range.clone()], " ");
    assert!(
        row.spans
            .iter()
            .any(|span| span.marker && row.text[span.range.clone()].contains("##")),
        "closing ## must remain a hidden marker: {:?}",
        row.spans
    );
}

#[test]
fn empty_atx_heading_keeps_its_marker_visible() {
    for source in ["#\n", "# \n", "  ##\n", "# #\n", "# ###\t\n"] {
        let layout = layout(source);
        let row = layout.row(0);
        assert!(matches!(row.kind, RowKind::Heading(_)), "source {source:?}");
        assert!(
            !row.spans.iter().any(|span| span.marker),
            "an empty heading must not hide its only content: {:?} from {source:?}",
            row.spans
        );
        let visible: String = row
            .spans
            .iter()
            .map(|span| &row.text[span.range.clone()])
            .collect();
        assert_eq!(visible, row.text, "source {source:?}");
    }
}

#[test]
fn empty_heading_content_transitions_match_full_rebuild() {
    let mut empty = layout("#");
    assert!(
        empty.apply_local_edit(1..1, " ").is_some(),
        "adding the separating space keeps the heading empty"
    );
    assert_layout_matches(&empty, &layout("# "));
    let mut filled_empty = layout("# ");
    assert!(
        filled_empty.apply_local_edit(2..2, "标题").is_some(),
        "block reparse must hide the source marker again"
    );
    assert_layout_matches(&filled_empty, &layout("# 标题"));
    let mut spaced = layout("# ");
    assert!(
        spaced.apply_local_edit(2..2, "\t").is_some(),
        "whitespace keeps the heading empty"
    );
    assert_layout_matches(&spaced, &layout("# \t"));

    let mut filled = layout("# title");
    assert!(
        filled.apply_local_edit(3..3, "x").is_some(),
        "edits inside existing heading text stay local"
    );
    assert_layout_matches(&filled, &layout("# txitle"));

    let mut deleted = layout("# title");
    assert!(
        deleted.apply_local_edit(2..7, "").is_some(),
        "deleting all heading text reveals the marker again"
    );
    assert_layout_matches(&deleted, &layout("# "));
}

#[test]
fn setext_underline_markers_stay_hidden() {
    let layout = layout("Title\n===\n");
    let underline = layout.row(1);
    assert!(underline.setext_underline);
    assert!(
        underline.spans.iter().all(|span| span.marker),
        "setext underline markers must not be revealed: {:?}",
        underline.spans
    );
}

#[test]
fn anchor_row_keeps_requested_context_from_real_heights() {
    let layout = layout(SAMPLE);
    assert_eq!(layout.anchor_row_for_context(0, 120.0), 0);
    assert_eq!(layout.anchor_row_for_context(5, 0.0), 5);

    let target = layout.rows.len() - 1;
    let context = 48.0;
    let anchor = layout.anchor_row_for_context(target, context);
    let above: f32 = layout
        .rows
        .iter_range(anchor..target)
        .map(|row| row.height)
        .sum();
    assert!(above <= context, "context {above} exceeds {context}");
    if anchor > 0 {
        assert!(
            above + layout.row(anchor - 1).height > context,
            "anchor could have included one more row"
        );
    }
}

#[test]
fn anchor_row_uses_all_available_rows_when_context_is_large() {
    let layout = layout(SAMPLE);
    assert_eq!(layout.anchor_row_for_context(4, 10_000.0), 0);
}

#[test]
fn caret_and_hit_test_round_trip_for_ascii_and_cjk() {
    let source = "abc 中文😀 end\nsecond";
    let layout = layout(source);
    for (offset, _) in source
        .char_indices()
        .chain(std::iter::once((source.len(), ' ')))
    {
        let caret = layout.caret(offset);
        let result = layout.offset_for_row_col(caret.row, caret.column);
        assert_eq!(result, offset, "offset {offset} via {caret:?}");
    }
    let caret = layout.caret(source.find('中').unwrap());
    let hit = layout.hit_test(caret.x + 1.0, caret.y + 1.0);
    assert_eq!(hit, source.find('中').unwrap());
}

#[test]
fn click_rounds_to_the_nearest_grapheme_boundary() {
    let source = "a b 中😀👨‍👩‍👧‍👦e\u{0301}x";
    let layout = layout(source);
    let row = layout.row(0);
    let cell = row.char_width();
    let click = |offset: usize, fraction: f32| {
        let grapheme_len = source[offset..].graphemes(true).next().map_or(0, str::len);
        let start = row.column_at_local(offset);
        let end = row.column_at_local(offset + grapheme_len);
        assert!(end > start, "grapheme at {offset} has no width");
        let column = start + (end - start) * fraction;
        layout.offset_for_row_x(0, row.content_x + column * cell)
    };
    for (offset, grapheme) in source.grapheme_indices(true) {
        assert_eq!(click(offset, 0.25), offset, "left half of {grapheme:?}");
        assert_eq!(
            click(offset, 0.75),
            offset + grapheme.len(),
            "right half of {grapheme:?}"
        );
    }
}

#[test]
fn table_cell_click_rounds_to_the_nearest_character_boundary() {
    let source = "| ab | c |\n| - | - |\n| 1 | 2 |\n";
    let layout = layout(source);
    let row = layout.row(0);
    let text_x = row.table_cell_x(0).unwrap() + TABLE_CELL_PADDING_X;
    let cell = row.char_width();
    assert_eq!(row.table_cell_at_x(text_x + cell * 0.25), Some((0, 0)));
    assert_eq!(row.table_cell_at_x(text_x + cell * 0.75), Some((0, 1)));
    assert_eq!(row.table_cell_at_x(text_x + cell * 1.25), Some((0, 1)));
    assert_eq!(row.table_cell_at_x(text_x + cell * 1.75), Some((0, 2)));
}

#[test]
fn hidden_marker_click_rounds_to_the_nearest_visible_boundary() {
    let source = "a **b** c";
    let layout = layout(source);
    let row = layout.row(0);
    let b = source.find('b').unwrap();
    assert_eq!(row.local_at_display_column(2.25, true), b);
    assert_eq!(
        row.local_at_display_column(2.75, true),
        source.find(" c").unwrap()
    );
}

#[test]
fn monospace_metrics_match_the_ui_font_assumptions() {
    let layout = layout("a中😀");
    let row = layout.row(0);
    let cell = row.char_width();
    assert!((row.x_at_source(1) - (row.content_x + cell)).abs() < 0.01);
    let cjk = 12.0 / 7.0;
    assert!((row.x_at_source(4) - (row.content_x + (1.0 + cjk) * cell)).abs() < 0.01);
    assert!((row.x_at_source(8) - (row.content_x + (1.0 + 2.0 * cjk) * cell)).abs() < 0.01);
}

#[test]
fn measured_emoji_cluster_advances_drive_columns() {
    let metrics = FontMetrics {
        cell: 0.5,
        wide: 1.0,
        emoji: 1.4,
        zwj: 1.5,
        flag: 0.9,
        vs16: 1.4,
        ..FontMetrics::default()
    };
    let source = "a😀👨‍👩‍👧‍👦🇨🇳❤️b";
    let doc = markdown::parse(source);
    let layout = WysiwygLayout::build_with_font(source, &doc, 1.0, metrics);
    let row = layout.row(0);
    let cell = 14.0 * metrics.cell;
    // a + emoji + ZWJ family + flag pair + VS16 heart + b.
    assert!((row.columns() - 12.4).abs() < 0.01);
    let x = |offset: usize| row.x_at_source(offset) - row.content_x;
    assert!((x(1) - cell).abs() < 0.01);
    assert!((x(5) - (1.0 + 1.4 / 0.5) * cell).abs() < 0.01);
    assert!((x(30) - (1.0 + 1.4 / 0.5 + 1.5 / 0.5) * cell).abs() < 0.01);
    assert!((x(38) - (1.0 + 2.8 + 3.0 + 0.9 / 0.5) * cell).abs() < 0.01);
    assert!((x(44) - (1.0 + 2.8 + 3.0 + 1.8 + 1.4 / 0.5) * cell).abs() < 0.01);
    assert!((x(45) - 12.4 * cell).abs() < 0.01);
}

#[test]
fn text_presentation_symbols_keep_one_cell() {
    let metrics = FontMetrics {
        cell: 0.5,
        emoji: 1.4,
        ..FontMetrics::default()
    };
    let doc = markdown::parse("✓☀");
    let layout = WysiwygLayout::build_with_font("✓☀", &doc, 1.0, metrics);
    assert!((layout.row(0).columns() - 2.0).abs() < 0.01);
}

#[test]
fn measured_space_advance_is_used_in_partial_and_whole_spans() {
    let metrics = FontMetrics {
        cell: 0.5,
        space: 0.75,
        ..FontMetrics::default()
    };
    let source = "a b";
    let doc = markdown::parse(source);
    let layout = WysiwygLayout::build_with_font(source, &doc, 1.0, metrics);
    let row = layout.row(0);
    let cell = 14.0 * metrics.cell;
    assert!((row.x_at_source(1) - row.content_x - cell).abs() < 0.01);
    assert!((row.x_at_source(2) - row.content_x - (0.5 + 0.75) * 14.0).abs() < 0.01);
    assert!((row.x_at_source(3) - row.content_x - (0.5 + 0.75 + 0.5) * 14.0).abs() < 0.01);

    // A whole span is ceiled like Slint's `preferred-width`; the prefix
    // inside it stays continuous, so only the sub-pixel remainder jumps.
    let end = row.x_at_local_in_line_visible(3, 0, &[]);
    assert!((end - row.content_x - 25.0).abs() < 0.01);
}

#[test]
fn span_width_uses_slint_ceiling_instead_of_rounding() {
    let metrics = FontMetrics {
        cell: 0.501,
        ..FontMetrics::default()
    };
    let source = "ab";
    let doc = markdown::parse(source);
    let layout = WysiwygLayout::build_with_font(source, &doc, 1.0, metrics);
    let row = layout.row(0);
    // 2 * 14 * 0.501 = 14.028: ceil is 15, round would be 14.
    let end = row.x_at_local_in_line_visible(2, 0, &[]);
    assert!((end - row.content_x - 15.0).abs() < 0.01);
    let prefix = row.x_at_local_in_line_visible(1, 0, &[]);
    assert!((prefix - row.content_x - 7.014).abs() < 0.01);
}

#[test]
fn font_metrics_sanitize_invalid_advances() {
    let defaults = FontMetrics::default();
    let invalid = FontMetrics {
        cell: f32::NAN,
        space: -1.0,
        wide: f32::INFINITY,
        ascent: f32::NAN,
        descent: f32::NAN,
        line_box: f32::NAN,
        x_height: f32::NAN,
        cap_height: -1.0,
        ..FontMetrics::default()
    };
    assert_eq!(invalid.sanitized(), defaults);

    let measured = FontMetrics::from_advances(
        14.0,
        [f32::NAN, -1.0, -1.0, 14.0, 14.0, 19.2, 19.2, 12.9, 19.2],
    );
    assert!((measured.cell - defaults.cell).abs() < 0.001);
    assert!((measured.space - defaults.cell).abs() < 0.001);
    assert!((measured.narrow - defaults.cell).abs() < 0.001);
    assert!((measured.wide - 1.0).abs() < 0.001);
    assert!((measured.enclosed - 1.0).abs() < 0.001);
    assert!((measured.emoji - 19.2 / 14.0).abs() < 0.001);
    assert!((measured.ascent - defaults.ascent).abs() < 0.001);
    assert!((measured.descent - defaults.descent).abs() < 0.001);
    assert!((measured.line_box - defaults.line_box).abs() < 0.001);
    assert!((measured.x_height - defaults.x_height).abs() < 0.001);
    assert!(!measured.differs(&measured));
    assert!(measured.differs(&defaults));

    let taller = FontMetrics {
        ascent: 1.0,
        ..defaults
    };
    assert!(taller.differs(&defaults));
    let deeper = FontMetrics {
        descent: 0.32,
        ..defaults
    };
    assert!(deeper.differs(&defaults));
    let taller_line = FontMetrics {
        line_box: 1.448,
        ..defaults
    };
    assert!(taller_line.differs(&defaults));
}

#[test]
fn caret_box_tracks_the_measured_vertical_metrics() {
    // Cascadia/Maple-like design defaults keep the historical 1.2 em caret.
    assert!((FontMetrics::default().caret_box() - 1.2).abs() < 1e-4);

    // Noto Sans CJK SC (ascent 1.16, descent 0.288) must grow the caret to
    // the real font box instead of staying at the design fraction.
    let noto = FontMetrics {
        ascent: 1.16,
        descent: 0.288,
        ..FontMetrics::default()
    };
    assert!((noto.caret_box() - 1.448).abs() < 1e-4);

    // A taller measured line box (a renderer that keeps the CJK fallback's
    // metrics) must win over a Latin-only primary face (DejaVu, 1.164 em).
    let taller_line = FontMetrics {
        ascent: 0.928,
        descent: 0.236,
        line_box: 1.448,
        ..FontMetrics::default()
    };
    assert!((taller_line.caret_box() - 1.448).abs() < 1e-4);

    // A smaller measured line box must not shrink the primary face box.
    let smaller_line = FontMetrics {
        ascent: 1.16,
        descent: 0.288,
        line_box: 1.1,
        ..FontMetrics::default()
    };
    assert!((smaller_line.caret_box() - 1.448).abs() < 1e-4);

    // Compact faces keep the design floor; pathological metrics are capped.
    let compact = FontMetrics {
        ascent: 0.80,
        descent: 0.20,
        ..FontMetrics::default()
    };
    assert!((compact.caret_box() - 1.2).abs() < 1e-4);
    let huge = FontMetrics {
        ascent: 1.80,
        descent: 0.60,
        ..FontMetrics::default()
    };
    assert!((huge.caret_box() - 2.0).abs() < 1e-4);
    let huge_line = FontMetrics {
        line_box: 2.6,
        ..FontMetrics::default()
    };
    assert!((huge_line.caret_box() - 2.0).abs() < 1e-4);
}

#[test]
fn rows_grow_to_the_measured_font_box() {
    let noto = FontMetrics {
        ascent: 1.16,
        descent: 0.288,
        ..FontMetrics::default()
    };
    let font_box = noto.caret_box();
    let font_size = 14.0;

    // Source rows keep the 1.25 em design pitch only while it fits; Noto's
    // 1.448 em box must raise the row so the caret and descenders do not
    // overflow into the next line.
    let source = WysiwygLayout::build_source("text", 1.0, noto, None);
    let source_row = source.row(0);
    assert!((source_row.font_size - font_size).abs() < 1e-4);
    assert!((source_row.line_height - font_box * font_size).abs() < 1e-4);

    // Rich text keeps its 1.5 em pitch because that already fits the box.
    let doc = markdown::parse("text");
    let rich = WysiwygLayout::build_with_font("text", &doc, 1.0, noto);
    let rich_row = rich.row(0);
    assert!((rich_row.line_height - rich_row.font_size * 1.5).abs() < 1e-4);

    // Fixed-height chrome rows are not forced to the font box.
    let doc = markdown::parse("---\ntitle: x\n---\n");
    let metadata = WysiwygLayout::build_with_font("---\ntitle: x\n---\n", &doc, 1.0, noto);
    let header = metadata
        .rows
        .iter()
        .find(|row| row.kind == RowKind::FrontMatter && row.source_start() == 0)
        .expect("front matter header row");
    assert!((header.line_height - 30.0).abs() < 1e-4);

    // A taller measured line box must also grow Source rows.
    let latin = FontMetrics {
        ascent: 0.928,
        descent: 0.236,
        line_box: 1.448,
        ..FontMetrics::default()
    };
    let tall_source = WysiwygLayout::build_source("text", 1.0, latin, None);
    let tall_row = tall_source.row(0);
    assert!((tall_row.line_height - 1.448 * tall_row.font_size).abs() < 1e-4);
}

#[test]
fn non_monospace_metrics_are_flagged() {
    let mono = FontMetrics::default();
    assert!(mono.looks_monospace());
    assert!(
        !FontMetrics {
            cell: 0.9,
            space: 0.27,
            narrow: 0.3,
            ..mono
        }
        .looks_monospace()
    );
    // A wide space alone is enough to flag a proportional font.
    assert!(
        !FontMetrics {
            cell: 0.9,
            space: 0.9,
            narrow: 0.3,
            ..mono
        }
        .looks_monospace()
    );
}

#[test]
fn columns_agree_between_full_and_prefix_scans() {
    let metrics = FontMetrics {
        cell: 0.5,
        space: 0.6,
        narrow: 0.5,
        wide: 1.0,
        emoji: 1.4,
        zwj: 1.6,
        flag: 0.9,
        vs16: 1.4,
        ..FontMetrics::default()
    };
    let text = "a😀中 b👨‍👩‍👧‍👦\t🇨🇳❤️z";
    let total = columns_of(text, &metrics);
    assert!((columns_up_to(text, text.len(), &metrics) - total).abs() < 0.01);
    let mut previous = 0.0;
    for (offset, _) in text.grapheme_indices(true) {
        let value = columns_up_to(text, offset, &metrics);
        assert!(value >= previous - 0.01);
        assert!(value <= total + 0.01);
        previous = value;
    }
    assert!((columns_up_to(text, text.len(), &metrics) - total).abs() < 0.01);
}

#[test]
fn font_scale_and_measured_advance_drive_geometry() {
    let source = "# 标题\n\n段落\n";
    let doc = markdown::parse(source);
    let baseline = WysiwygLayout::build(source, &doc);
    let scaled = WysiwygLayout::build_with_font(
        source,
        &doc,
        2.0,
        FontMetrics {
            cell: 0.5,
            space: 0.5,
            ..FontMetrics::default()
        },
    );

    assert!((scaled.row(0).font_size - baseline.row(0).font_size * 2.0).abs() < 0.01);
    assert!((scaled.row(0).height - baseline.row(0).height * 2.0).abs() < 0.01);
    assert!((scaled.row(2).char_width() - scaled.row(2).font_size * 0.5).abs() < 0.01);
    assert!((scaled.total_height - baseline.total_height * 2.0).abs() < 0.01);
    assert!(scaled.content_width > baseline.content_width);

    // Invalid metrics fall back to the calibrated design values.
    let fallback = WysiwygLayout::build_with_font(
        source,
        &doc,
        f32::NAN,
        FontMetrics {
            cell: f32::NAN,
            ..FontMetrics::default()
        },
    );
    assert_eq!(fallback.row(0).font_size, baseline.row(0).font_size);
    assert_eq!(fallback.row(0).char_width(), baseline.row(0).char_width());
}

#[test]
fn selection_geometry_spans_lines_and_skips_empty_selection() {
    let layout = layout("one\ntwo\nthree");
    assert!(layout.selection_for_row(0, &(0..0)).is_none());
    let (x1, x2) = layout.selection_for_row(0, &(1..7)).unwrap();
    assert!(x2 > x1);
    let rows = layout.selection_row_range(&(1..7)).unwrap();
    assert_eq!(rows, 0..=1);
}

#[test]
fn selection_segments_cover_every_source_row() {
    let source = "alpha beta\nsecond line here\nthird line";
    let layout = layout(source);
    let start = 2;
    let end = source.find("third").unwrap() + 5;
    for row in 0..3 {
        let segments = layout.selection_segments_for_row_visible(row, &(start..end), &[]);
        assert_eq!(segments.len(), 1, "row {row} has no selection segment");
        assert!(segments[0].x2 > segments[0].x1, "row {row}");
    }
}

#[test]
fn single_line_selection_segment_matches_full_row_segments() {
    let source = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() > 3);
    let start = source.find("three").unwrap() + 1;
    let end = source.find("twelve").unwrap() + 2;
    let selection = start..end;
    let segments = layout.selection_segments_for_row_visible_with_syntax(0, &selection, &[], &[]);
    for line in 0..row.line_count() {
        let expected = segments
            .iter()
            .find(|segment| segment.line == line)
            .copied();
        assert_eq!(
            layout.selection_segment_for_line_visible_with_syntax(0, line, &selection, &[], &[],),
            expected,
            "line {line}"
        );
    }
}

#[test]
fn selection_segments_are_row_local_for_later_rows_and_wrapped_lines() {
    let source = "first\none two three four five six seven eight\nlast";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(1);
    assert!(row.line_count() > 1);
    let selection = row.source_start()..row.source_end();
    let segments = layout.selection_segments_for_row_visible(1, &selection, &[]);
    assert_eq!(segments.len(), row.line_count());
    let local_start = 2;
    let local_end = row.text.len() - 1;
    let partial = layout.selection_segments_for_row_visible(
        1,
        &(row.source_start() + local_start..row.source_start() + local_end),
        &[],
    );
    assert!(!partial.is_empty());
    let expected_start = row.x_at_local_in_line_visible(local_start, 0, &[]);
    assert!((partial[0].x1 - expected_start).abs() < 0.01);
    let last = partial.last().unwrap();
    let expected_end = row.x_at_local_in_line_visible(local_end, last.line, &[]);
    assert!((last.x2 - expected_end).abs() < 0.01);
}

#[test]
fn caret_movement_uses_graphemes_and_visual_columns() {
    let source = "a😀e\n第二行";
    let layout = layout(source);
    assert_eq!(layout.move_caret(source, 1, CaretMotion::Right), 5);
    assert_eq!(layout.move_caret(source, 5, CaretMotion::Left), 1);
    assert_eq!(layout.move_caret(source, 0, CaretMotion::Down), 7);
    assert_eq!(layout.move_caret(source, 7, CaretMotion::LineStart), 7);
    assert_eq!(
        layout.move_caret(source, 7, CaretMotion::LineEnd),
        source.len()
    );
}

#[test]
fn link_offsets_expose_the_classified_destination() {
    let source = "前 [示例](https://example.com/a) 后";
    let layout = layout(source);
    let link_start = source.find("示例").unwrap();
    assert_eq!(
        layout
            .link_at(link_start)
            .map(|link| link.destination.as_ref()),
        Some("https://example.com/a")
    );
    assert_eq!(layout.link_at(0), None);
}

#[test]
fn link_offsets_expose_local_targets_too() {
    let source = "前 [本地](notes/a.md) 后";
    let layout = layout(source);
    let link_start = source.find("本地").unwrap();
    let target = layout.link_at(link_start).expect("local target");
    assert_eq!(target.destination.as_ref(), "notes/a.md");
    assert_eq!(target.kind, crate::core::markdown::LinkKind::Local);
}

#[test]
fn readonly_blocks_reject_edits() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\ntext";
    let layout = layout(source);
    let table_start = 0;
    let table_end = source.find("\n\ntext").unwrap();
    assert!(!layout.is_editable_range(&(table_start..table_start)));
    assert!(!layout.is_editable_range(&(table_start..table_end)));
    let text_start = source.find("text").unwrap();
    assert!(layout.is_editable_range(&(text_start..text_start)));
}

#[test]
fn reference_definition_lines_render_like_links_and_stay_editable() {
    let source = "[ref]: https://example.com/ref \"标题\"\n\nbody\n";
    let layout = layout(source);
    let row = layout.row(0);
    assert_eq!(row.kind, RowKind::ReferenceDefinition);
    assert!(!row.readonly);
    let label = row
        .spans
        .iter()
        .find(|span| !span.marker)
        .expect("label span");
    assert!(label.link);
    assert_eq!(row.text.get(label.range.clone()), Some("ref"));
    let target = label.url.as_ref().expect("classified target");
    assert_eq!(target.destination.as_ref(), "https://example.com/ref");
    let hidden: String = row
        .spans
        .iter()
        .filter(|span| span.marker)
        .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
        .collect();
    assert_eq!(hidden, "[]: https://example.com/ref \"标题\"");
    assert!(layout.is_editable_range(&(0..1)));
}

#[test]
fn reference_definition_collapses_to_its_label() {
    let source = "[青子链接]: ./picture.jpg\n\nbody\n";
    let layout = layout(source);
    let row = layout.row(0);
    assert!(!row.readonly);
    let visible: String = row
        .spans
        .iter()
        .filter(|span| !span.marker)
        .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
        .collect();
    assert_eq!(visible, "青子链接");
    let hidden: String = row
        .spans
        .iter()
        .filter(|span| span.marker)
        .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
        .collect();
    assert_eq!(hidden, "[]: ./picture.jpg");
    let label = row.spans.iter().find(|span| !span.marker).unwrap();
    assert!(label.link);
    let target = label.url.as_ref().expect("local target");
    assert_eq!(target.kind, markdown::LinkKind::Local);
    assert_eq!(target.destination.as_ref(), "./picture.jpg");
}

#[test]
fn reference_definition_reveals_its_target_on_the_caret_row() {
    let source = "[ref]: ./a.md\n\nbody\n";
    let layout = layout(source);
    let row = layout.row(0);
    let suffix = row.spans.last().expect("suffix marker");
    assert!(suffix.marker);
    assert!(
        visible_markers_for_caret(&row, 1).contains(&suffix.range),
        "the hidden destination must reveal while the caret edits the row"
    );
}

#[test]
fn reference_definition_takes_the_incremental_edit_path() {
    let source = "[ref]: https://example.com\n\nbody\n";
    let mut layout = layout(source);
    let at = source.find("example").unwrap();
    let edit = layout
        .apply_local_edit(at..at, "www.")
        .expect("the definition must stay on the incremental path");
    assert_eq!(edit.byte_delta, 4);
    assert_eq!(layout.row(0).kind, RowKind::ReferenceDefinition);
    assert_eq!(layout.row(0).text, "[ref]: https://www.example.com");
    assert!(
        layout
            .row(0)
            .spans
            .iter()
            .any(|span| span.link && !span.marker)
    );
    assert!(layout.is_editable_range(&(0..1)));
}

#[test]
fn reference_definition_suffix_edits_stay_incremental() {
    let source = "[ref]: https://example.com/a\n\nbody\n";
    let mut layout = layout(source);
    let at = source.find("example").unwrap();
    let edit = layout
        .apply_local_edit(at..at + 7, "")
        .expect("delete inside the destination");
    assert_eq!(edit.byte_delta, -7);
    assert_eq!(layout.row(0).text, "[ref]: https://.com/a");

    let end = layout.row(0).source_end();
    let edit = layout
        .apply_local_edit(end..end, "b")
        .expect("append to the destination");
    assert_eq!(edit.byte_delta, 1);
    assert_eq!(layout.row(0).text, "[ref]: https://.com/ab");

    // Inserting at the closing bracket extends the visible label.
    let label_end = layout.row(0).source_start() + layout.row(0).spans.last().unwrap().range.start;
    let edit = layout
        .apply_local_edit(label_end..label_end, "x")
        .expect("insert before the closing bracket");
    assert_eq!(edit.byte_delta, 1);
    assert_eq!(layout.row(0).text, "[refx]: https://.com/ab");
}

#[test]
fn quoted_reference_definition_hides_its_container_prefix() {
    let source = "> [ref]: ./a.md\n\nbody\n";
    let layout = layout(source);
    let row = layout.row(0);
    assert!(!row.readonly);
    assert_eq!(row.quote_depth, 1);
    assert!(
        row.spans.iter().any(|span| {
            span.marker
                && row
                    .text
                    .get(span.range.clone())
                    .is_some_and(|text| text.starts_with("> "))
        }),
        "the quote marker must stay a hidden marker: {:?}",
        row.spans
    );
}

#[test]
fn definition_like_paragraph_continuation_stays_editable() {
    // A link reference definition cannot interrupt a paragraph, so this
    // second line is prose. The old line-based heuristic made it a
    // read-only placeholder.
    let source = "foo\n[bar]: baz\n";
    let layout = layout(source);
    assert_eq!(layout.row(0).kind, RowKind::Paragraph);
    assert_eq!(layout.row(1).kind, RowKind::Paragraph);
    assert!(!layout.row(1).readonly);
    assert!(layout.is_editable_range(&(4..5)));
}

#[test]
fn reference_definition_title_on_the_next_line_renders_as_a_link() {
    let source = "[ref]: https://example.com\n  \"标题\"\n\nbody\n";
    let doc = markdown::parse(source);
    assert_eq!(doc.reference_definitions().len(), 1);
    assert_eq!(
        doc.reference_definitions()[0].title.as_deref(),
        Some("标题")
    );
    let layout = WysiwygLayout::build(source, &doc);
    assert_eq!(layout.row(0).kind, RowKind::ReferenceDefinition);
    assert_eq!(layout.row(1).kind, RowKind::ReferenceDefinition);
    assert!(!layout.row(1).readonly);
    assert!(layout.row(1).spans.iter().all(|span| span.link));
}

#[test]
fn reference_definition_inside_quote_keeps_the_quote_depth() {
    let source = "> [ref]: https://example.com\n\nbody\n";
    let layout = layout(source);
    assert_eq!(layout.row(0).kind, RowKind::ReferenceDefinition);
    assert!(!layout.row(0).readonly);
    assert_eq!(layout.row(0).quote_depth, 1);
}

#[test]
fn definition_syntax_inside_a_code_fence_is_not_metadata() {
    let source = "```\n[ref]: https://example.com\n```\n";
    let layout = layout(source);
    assert_eq!(layout.row(1).kind, RowKind::CodeBlock);
    assert!(!layout.row(1).readonly);
}

#[test]
fn footnote_definition_renders_in_place_with_an_editable_body() {
    let source = "[^a]: note body\n\nref[^a]\n";
    let layout = layout(source);
    let row = layout.row(0);
    assert_eq!(row.kind, RowKind::FootnoteDefinition);
    assert!(!row.readonly);
    let info = row.footnote.as_ref().expect("footnote info");
    assert_eq!(info.number, Some(1));
    assert_eq!(
        source.get(row.source_start() + info.prefix.start..row.source_start() + info.prefix.end),
        Some("[^a]:")
    );

    // The whole definition line is ordinary editable source now, including
    // the `[^label]:` prefix. The prefix only hides on inactive rows.
    assert!(layout.is_editable_range(&(0..1)));
    assert!(!layout.is_readonly_at(2));
    assert!(!layout.is_readonly_at(source.find("note").unwrap()));
    let body = source.find("note").unwrap();
    assert!(layout.is_editable_range(&(body..body)));
    assert!(layout.is_editable_range(&(body..body + 1)));

    // The prefix is source on the caret row. The reveal covers the whole
    // row, not just the prefix bytes under the caret.
    for caret in [body, info.prefix.end] {
        let markers = visible_markers_for_caret(&row, caret);
        assert!(
            markers
                .iter()
                .any(|range| range.start <= info.prefix.start && range.end >= info.prefix.end),
            "the caret row must reveal the definition source: {markers:?}"
        );
    }
    assert!(layout.is_editable_range(
        &(row.source_start() + info.prefix.start..row.source_start() + info.prefix.end)
    ));
}

#[test]
fn empty_footnote_label_stays_in_the_footnote_card() {
    // pulldown-cmark parses an empty footnote label as a link reference
    // definition named `^`. While the user clears/types a label the row
    // must keep its footnote identity instead of flipping to a link.
    for (source, expected_prefix) in [("[^]: note\n", "[^]:"), ("[^  ]: note\n", "[^  ]:")] {
        let built = layout(source);
        let row = built.row(0);
        assert_eq!(row.kind, RowKind::FootnoteDefinition);
        assert!(row.footnote_body);
        assert!(!row.readonly);
        let info = row.footnote.as_ref().expect("synthetic footnote info");
        assert_eq!(info.label, "");
        assert_eq!(info.number, None);
        assert_eq!(source.get(info.prefix.clone()), Some(expected_prefix));
        assert!(built.is_editable_range(&(0..info.prefix.end)));
        assert!(!built.is_readonly_at(info.prefix.start));
        assert!(
            visible_markers_for_caret(&row, info.prefix.start + 1)
                .iter()
                .any(|range| range.start <= info.prefix.start && range.end >= info.prefix.end)
        );
        // Editing the label must reparse: only a full parse can turn the
        // temporary link-definition shape back into a GFM footnote.
        assert!(built.clone().apply_local_edit(2..2, "b").is_none());
    }

    let quoted = "> [^]: note\n";
    let quoted_layout = layout(quoted);
    let row = quoted_layout.row(0);
    assert_eq!(row.kind, RowKind::FootnoteDefinition);
    assert_eq!(
        quoted.get(row.footnote.as_ref().unwrap().prefix.clone()),
        Some("> [^]:")
    );

    // A normal link definition keeps its link row.
    let normal = layout("[ref]: note\n");
    assert_eq!(normal.row(0).kind, RowKind::ReferenceDefinition);
    // Filling the label reparses as a real footnote.
    let filled = layout("[^b]: note\n");
    assert_eq!(filled.row(0).kind, RowKind::FootnoteDefinition);
    assert_eq!(filled.row(0).footnote.as_ref().unwrap().label, "b");
}

#[test]
fn footnote_definition_continuation_lines_stay_editable_prose() {
    let source = "[^a]: first\n  second\n\nref[^a]\n";
    let layout = layout(source);
    assert_eq!(layout.row(0).kind, RowKind::FootnoteDefinition);
    assert_eq!(layout.row(1).kind, RowKind::Paragraph);
    assert!(
        !layout.row(1).footnote_body,
        "two spaces are not a footnote continuation"
    );
    let second = source.find("second").unwrap();
    assert!(layout.is_editable_range(&(second..second + 1)));
}

#[test]
fn enter_in_footnote_body_inserts_four_space_continuation() {
    let source = "[^a]: first\n\nref[^a]\n";
    let caret = "[^a]: first".len();
    for document in ["[^a]: note\n", "[^a]: note"] {
        let line_end = document.find('\n').unwrap_or(document.len());
        assert_eq!(
            enter_edit(document, line_end)
                .expect("single-line footnote edit")
                .replacement,
            "\n    "
        );
    }
    let edit = enter_edit(source, caret).expect("footnote continuation edit");
    assert_eq!(edit.range, caret..caret);
    assert_eq!(edit.replacement, "\n    ");
    assert_eq!(edit.cursor_after, caret + 5);
    assert_eq!(edit.anchor_after, caret + 5);
    assert_eq!(block_continuation(source, caret).as_deref(), Some("\n    "));

    let mut edited = source.to_owned();
    edited.replace_range(edit.range, &edit.replacement);
    edited.insert_str(edit.cursor_after, "second");
    assert_eq!(edited, "[^a]: first\n    second\n\nref[^a]\n");
    let built = layout(&edited);
    assert_eq!(built.row(0).kind, RowKind::FootnoteDefinition);
    assert!(built.row(0).footnote_body);
    assert_eq!(built.row(1).kind, RowKind::Paragraph);
    assert!(built.row(1).footnote_body);
    assert_eq!(built.row(1).text, "    second");
}

#[test]
fn enter_in_footnote_continuation_and_containers_keeps_the_prefix() {
    let continued = "[^a]: first\n    second\n\nref[^a]\n";
    let caret = continued.find("second").unwrap() + "second".len();
    assert_eq!(
        enter_edit(continued, caret)
            .expect("continuation edit")
            .replacement,
        "\n    "
    );

    for (source, expected) in [
        ("> [^a]: first\n\nref[^a]\n", "\n>     "),
        ("- [^a]: first\n\nref[^a]\n", "\n      "),
        ("  > [^a]: first\n\nref[^a]\n", "\n  >     "),
    ] {
        let caret = source.find("first").unwrap() + "first".len();
        let edit = enter_edit(source, caret).expect("container footnote edit");
        assert_eq!(edit.replacement, expected);
        let mut edited = source.to_owned();
        edited.replace_range(edit.range, &edit.replacement);
        edited.insert_str(edit.cursor_after, "second");
        let built = layout(&edited);
        let body = built
            .rows
            .iter()
            .find(|row| row.text.ends_with("second"))
            .expect("indented footnote continuation row");
        assert!(body.footnote_body, "{source:?} -> {edited:?}");
    }

    let quoted = "> [^a]: first\n>     second\n\nref[^a]\n";
    let caret = quoted.find("second").unwrap() + "second".len();
    assert_eq!(
        enter_edit(quoted, caret)
            .expect("quoted continuation edit")
            .replacement,
        "\n>     "
    );
}

#[test]
fn enter_on_unclosed_fence_opening_line_inserts_matching_closing_fence() {
    for (source, expected, cursor_after) in [
        ("```rust", "```rust\n\n```", 8),
        ("```", "```\n\n```", 4),
        ("~~~py", "~~~py\n\n~~~", 6),
        ("  ```rust", "  ```rust\n  \n  ```", 12),
        ("> ```rust", "> ```rust\n> \n> ```", 12),
        ("- ```rust", "- ```rust\n  \n  ```", 12),
        ("> - ```rust", "> - ```rust\n>   \n>   ```", 16),
    ] {
        let caret = source.len();
        let edit = fence_enter(source, caret).unwrap_or_else(|| panic!("{source:?}"));
        assert_eq!(edit.range, caret..caret);
        assert_eq!(edit.cursor_after, cursor_after, "{source:?}");
        assert_eq!(edit.anchor_after, cursor_after, "{source:?}");
        let mut edited = source.to_owned();
        edited.replace_range(edit.range, &edit.replacement);
        assert_eq!(edited, expected, "{source:?}");
        assert_eq!(
            edited
                .get(cursor_after..)
                .and_then(|rest| rest.chars().next()),
            Some('\n'),
            "the caret sits at the end of the inserted body line"
        );
    }

    let longer = "````rust";
    assert_eq!(
        fence_enter(longer, longer.len())
            .expect("four-backtick fence")
            .replacement,
        "\n\n````"
    );

    // An unclosed block with existing following lines closes at the caret;
    // the display text below the caret returns outside the code block.
    let unclosed = "> ```rust\n> code\n";
    let caret = "> ```rust".len();
    let edit = fence_enter(unclosed, caret).expect("unclosed quoted fence");
    assert_eq!(edit.replacement, "\n> \n> ```");
    let mut edited = unclosed.to_owned();
    edited.replace_range(edit.range, &edit.replacement);
    assert_eq!(edited, "> ```rust\n> \n> ```\n> code\n");
}

#[test]
fn fence_enter_skips_closed_blocks_non_opening_lines_and_invalid_fences() {
    for source in [
        "```rust\ncode\n```\n",
        "> ```rust\n> code\n> ```\n",
        "-   ```rust\n    code\n    ```\n",
        "~~~\ncode\n~~~\n",
    ] {
        let caret = source.find('\n').expect("opening line");
        assert!(fence_enter(source, caret).is_none(), "{source:?}");
    }

    let closed = "```\ncode\n```";
    let code_end = closed.find("code").unwrap() + "code".len();
    assert!(fence_enter(closed, code_end).is_none());
    let closing_end = closed.rfind("```").unwrap() + 3;
    assert!(fence_enter(closed, closing_end).is_none());

    assert!(fence_enter("```rust", 3).is_none(), "caret is mid-line");
    assert!(
        fence_enter("``` a ` b", "``` a ` b".len()).is_none(),
        "a backtick in the info string is not an opening fence"
    );
    assert!(
        fence_enter("    ```", 7).is_none(),
        "four-space indentation is indented code, not a fence"
    );
    assert!(fence_enter("a ```", 5).is_none());
    assert!(fence_enter("plain", 5).is_none());
}

#[test]
fn footnote_enter_keeps_empty_continuation_in_card_until_next_enter() {
    let source = "[^a]: 第一段";
    let first = enter_edit(source, source.len()).expect("first footnote Enter");
    assert_eq!(first.replacement, "\n    ");
    let continued = format!("{source}{}", first.replacement);
    let built = layout(&continued);
    let empty_line = built.row(1);
    assert_eq!(empty_line.text, "    ");
    assert_eq!(empty_line.kind, RowKind::Blank);
    assert!(
        empty_line.footnote_body,
        "the automatic continuation line keeps the footnote background"
    );

    let exit = empty_footnote_exit(&continued, continued.len())
        .expect("second Enter removes the continuation spaces");
    assert_eq!(exit.range, source.len() + 1..continued.len());
    assert_eq!(exit.replacement, "");
    assert_eq!(exit.cursor_after, source.len() + 1);
    let mut after = continued;
    after.replace_range(exit.range, &exit.replacement);
    assert_eq!(after, "[^a]: 第一段\n");
    let built = layout(&after);
    assert!(!built.row(1).footnote_body);
    assert!(!built.row(1).is_marker_at(0));
}

#[test]
fn footnote_enter_keeps_nested_blocks_and_exits_without_body() {
    let nested_list = "[^a]: first\n    - item\n\nref[^a]\n";
    let caret = nested_list.find("item").unwrap() + "item".len();
    let edit = enter_edit(nested_list, caret).expect("nested list continuation");
    assert_eq!(edit.replacement, "\n    - ");

    assert!(enter_edit("[^a]:", "[^a]:".len()).is_none());
    assert!(
        enter_edit("[^a]: first\n    ", "[^a]: first\n    ".len()).is_none(),
        "an empty continuation line exits the footnote without adding spaces"
    );
    assert!(
        enter_edit("[^a]: first", 2).is_none(),
        "Enter inside the definition prefix stays a plain newline"
    );

    let fenced = "```\n[^a]: first\n```\n";
    let caret = fenced.find("first").unwrap() + "first".len();
    assert!(enter_edit(fenced, caret).is_none());
}

#[test]
fn footnote_card_uses_prefixed_blank_separators() {
    // A blank separator keeps the card only when every intermediate blank
    // line carries the expected continuation indentation.
    let prefixed = "[^a]: first\n    \n    second\n";
    let built = layout(prefixed);
    assert!(built.row(1).footnote_body);
    assert!(built.row(2).footnote_body);

    let prefixed_multi = "[^a]: first\n    \n    \n    second\n";
    let built = layout(prefixed_multi);
    assert!(built.row(1).footnote_body);
    assert!(built.row(2).footnote_body);
    assert!(built.row(3).footnote_body);

    let empty = "[^a]: first\n\n    second\n";
    let built = layout(empty);
    assert!(!built.row(1).footnote_body);
    assert!(!built.row(2).footnote_body);

    let mixed = "[^a]: first\n    \n\n    second\n";
    let built = layout(mixed);
    assert!(built.row(1).footnote_body);
    assert!(!built.row(2).footnote_body);
    assert!(!built.row(3).footnote_body);

    let multiple = "[^a]: first\n\n\n    new\n    next\n\n[^b]: other\n";
    let built = layout(multiple);
    assert!(built.row(0).footnote_body);
    assert!(!built.row(1).footnote_body);
    assert!(!built.row(2).footnote_body);
    assert!(!built.row(3).footnote_body);
    assert!(!built.row(4).footnote_body);
    assert!(built.row(6).footnote_body);

    let spaces = "[^a]: first\n\n\n    ";
    let built = layout(spaces);
    assert!(!built.row(2).footnote_body);
    assert!(!built.row(3).footnote_body);
    assert!(empty_footnote_exit(spaces, spaces.len()).is_none());
}

#[test]
fn unindented_footnote_lazy_line_is_an_ordinary_paragraph() {
    let source = "[^a]: first\nsecond\n\nref[^a]\n";
    let built = layout(source);
    assert_eq!(built.row(0).kind, RowKind::FootnoteDefinition);
    assert!(built.row(0).footnote_body);
    assert_eq!(built.row(1).kind, RowKind::Paragraph);
    assert!(!built.row(1).footnote_body);

    // An indented line in the same lazy paragraph stays outside the card
    // too, and an unprefixed blank separator closes the card.
    let mixed = "[^a]: first\nsecond\n    third\n\n    fourth\n\nref[^a]\n";
    let built = layout(mixed);
    assert!(!built.row(1).footnote_body);
    assert!(!built.row(2).footnote_body);
    assert!(!built.row(4).footnote_body);

    let caret = source.find("second").unwrap() + "second".len();
    assert!(
        enter_edit(source, caret).is_none(),
        "an unindented continuation is ordinary prose on Enter"
    );
}

#[test]
fn footnote_definition_in_a_quote_reveals_the_source_on_the_caret_row() {
    let source = "> [^a]: note\n\nref[^a]\n";
    let layout = layout(source);
    let row = layout.row(0);
    assert_eq!(row.kind, RowKind::FootnoteDefinition);
    assert_eq!(row.quote_depth, 1);
    let info = row.footnote.as_ref().expect("footnote info");
    let markers = visible_markers_for_caret(&row, info.prefix.end);
    assert!(
        markers
            .iter()
            .any(|range| { range.start <= info.prefix.start && range.end >= info.prefix.end }),
        "the caret row must reveal the definition source: {markers:?}"
    );
}

#[test]
fn raw_html_rows_use_the_normal_text_metrics() {
    assert_eq!(
        row_metrics(RowKind::RawHtml),
        row_metrics(RowKind::Paragraph),
        "literal HTML must not read as a code card"
    );
}

#[test]
fn footnote_body_takes_the_incremental_edit_path() {
    let source = "[^a]: note\n\nref[^a]\n";
    let mut layout = layout(source);
    let body = source.find("note").unwrap();
    let edit = layout
        .apply_local_edit(body..body, "x")
        .expect("the body must stay on the incremental path");
    assert_eq!(edit.byte_delta, 1);
    assert_eq!(layout.row(0).text, "[^a]: xnote");
    assert_eq!(layout.row(0).kind, RowKind::FootnoteDefinition);
    assert!(layout.is_editable_range(&(0..1)));
}

#[test]
fn footnote_prefix_offsets_follow_incremental_edits() {
    let source = "ref[^a]\n\n[^a]: note body\n";
    let mut layout = layout(source);
    let prefix = source.find("[^a]:").unwrap();
    let body = source.find("note").unwrap();

    // Inserting above the definition must move the prefix and the jump
    // target with the row; the row-local relative prefix carries the
    // reveal and badge geometry.
    layout
        .apply_local_edit(0..0, "X")
        .expect("incremental insert");
    let shifted_prefix = prefix + 1;
    assert!(layout.readonly_ranges().is_empty());
    assert!(!layout.is_readonly_at(shifted_prefix));
    assert!(layout.is_editable_range(&(shifted_prefix..shifted_prefix + 5)));
    assert!(layout.is_editable_range(&(body + 1..body + 2)));
    assert_eq!(
        layout.footnote_definition_offset("a"),
        Some(shifted_prefix + 5)
    );
    assert_eq!(
        layout.footnote_reference_offset("a"),
        Some(source.find("[^a]").unwrap() + 1)
    );

    // Deleting above the definition shrinks the offsets again.
    layout
        .apply_local_edit(0..1, "")
        .expect("incremental delete");
    assert!(layout.readonly_ranges().is_empty());
    assert!(!layout.is_readonly_at(prefix + 4));
    assert!(layout.is_editable_range(&(prefix..prefix + 5)));
    assert!(layout.is_editable_range(&(body - 1..body)));
    assert!(layout.is_editable_range(&(body..body + 1)));
    assert_eq!(layout.footnote_definition_offset("a"), Some(prefix + 5));
    assert_eq!(
        layout.footnote_reference_offset("a"),
        Some(source.find("[^a]").unwrap())
    );
}

#[test]
fn footnote_empty_body_stays_editable_after_an_edit_above() {
    let source = "ref[^a]\n\n[^a]:\n";
    let mut layout = layout(source);
    let prefix = source.find("[^a]:").unwrap();
    layout
        .apply_local_edit(0..1, "")
        .expect("incremental delete");
    let body = prefix + 5 - 1;
    assert!(layout.is_editable_range(&(body..body)));
    layout
        .apply_local_edit(body..body, "x")
        .expect("the empty body must accept its first character");
    let row = layout
        .rows
        .iter()
        .find(|row| row.footnote.is_some())
        .expect("definition row");
    assert_eq!(row.kind, RowKind::FootnoteDefinition);
    assert_eq!(row.text, "[^a]:x");
    assert!(!layout.is_readonly_at(prefix - 1));
    assert_eq!(layout.footnote_definition_offset("a"), Some(body));
}

#[test]
fn footnote_prefix_shifts_after_a_table_cell_edit_above() {
    let source = "| A | B |\n| - | - |\n| a | b |\n\n[^a]: note\n\nref[^a]\n";
    let mut layout = layout(source);
    let prefix = source.find("[^a]:").unwrap();
    let cell = source.find("| a |").unwrap() + 2;
    layout
        .apply_local_edit(cell..cell, "X")
        .expect("table cell edit");
    assert!(
        layout
            .readonly_ranges()
            .iter()
            .all(|range| !range.contains(&(prefix + 1)))
    );
    assert!(!layout.is_readonly_at(prefix + 1));
    assert!(layout.is_editable_range(&(prefix + 1..prefix + 6)));
    assert!(layout.is_editable_range(&(prefix + 6..prefix + 7)));
    assert_eq!(layout.footnote_definition_offset("a"), Some(prefix + 6));
}

#[test]
fn footnote_prefix_shifts_when_a_newline_is_inserted_above() {
    let source = "intro\n\n[^a]: note\n";
    let mut layout = layout(source);
    let prefix = source.find("[^a]:").unwrap();
    layout
        .apply_local_edit(5..5, "\n")
        .expect("incremental newline");
    assert!(layout.readonly_ranges().is_empty());
    assert!(!layout.is_readonly_at(prefix + 1));
    assert!(layout.is_editable_range(&(prefix + 1..prefix + 6)));
    assert!(layout.is_editable_range(&(prefix + 6..prefix + 7)));
    assert_eq!(layout.footnote_definition_offset("a"), Some(prefix + 6));
}

#[test]
fn footnote_definition_label_edit_keeps_citations_literal() {
    // Renaming a definition label does not rewrite citations in this
    // phase; references to the old label fall back to plain text after the
    // full reparse, while the renamed definition keeps parsing as a card.
    let source = "ref[^a]\n\n[^b]: note\n";
    let layout = layout(source);
    let row = layout
        .rows
        .iter()
        .find(|row| row.text == "[^b]: note")
        .expect("definition row");
    let info = row.footnote.as_ref().expect("footnote info");
    assert_eq!(info.label, "b");
    assert_eq!(layout.footnote_reference_offset("a"), Some(3));
    assert_eq!(layout.footnote_reference_offset("b"), None);
    let body = source.find("note").unwrap();
    assert_eq!(
        layout.footnote_definition_offset("b"),
        Some(source.find("[^b]:").unwrap() + 5)
    );
    assert!(layout.is_editable_range(&(body..body + 4)));
    assert!(
        layout.row(0).spans.iter().all(|span| !span.footnote),
        "an undefined citation stays literal text"
    );
}

#[test]
fn footnote_body_rows_share_the_definition_card() {
    let source = "[^a]: first\n    second\n    \n    third\n\n[^b]: other\n";
    let layout = layout(source);
    let flags: Vec<(&str, bool)> = (0..layout.rows.len())
        .map(|index| {
            let row = layout.rows.raw_row(index);
            (row.text.as_str(), row.footnote_body)
        })
        .collect();
    assert_eq!(
        flags,
        vec![
            ("[^a]: first", true),
            ("    second", true),
            // Blank separators prefixed with the continuation indent stay
            // in the same card; unprefixed trailing separators do not.
            ("    ", true),
            ("    third", true),
            ("", false),
            ("[^b]: other", true),
            ("", false),
        ]
    );
    assert!(layout.row(0).footnote.is_some());
    assert!(layout.row(5).footnote.is_some());
}

#[test]
fn footnote_multiline_body_keeps_one_card_and_hides_continuation_indent() {
    let source = "   [^a]: 第一段\n    \n       第二段\n";
    let built = layout(source);
    assert!(built.row(0).footnote_body);
    assert!(
        built.row(1).footnote_body,
        "a prefixed blank separator stays inside the footnote card"
    );
    let second = built.row(2);
    assert!(second.footnote_body);
    assert!(
        second.is_marker_at(0),
        "the four-space container indent is hidden"
    );
    assert!(
        !second.is_marker_at(4),
        "extra paragraph indentation stays visible"
    );
    assert!(
        visible_markers_for_caret(&second, 8)
            .iter()
            .any(|range| range == &(0..4)),
        "the caret row reveals the hidden continuation indent"
    );

    // Top-level leading spaces before the definition marker are not a
    // container, so Enter still adds only the four-space continuation.
    assert_eq!(
        enter_edit("   [^a]: first", "   [^a]: first".len())
            .expect("indented definition enter")
            .replacement,
        "\n    "
    );
}

#[test]
fn footnote_definition_rows_shift_right_by_the_badge_width() {
    let source = "[^a]: first line\n    second line\n\nref[^a]\n";
    let layout = layout(source);
    let block_left = layout.block_left();
    let first = layout.row(0);
    let second = layout.row(1);
    assert_eq!(first.kind, RowKind::FootnoteDefinition);
    assert!(first.footnote_body);
    assert!(second.footnote_body);
    assert!(
        (first.content_x - (block_left + FOOTNOTE_BADGE_WIDTH)).abs() < 0.01,
        "the whole definition shifts right by the hanging badge width"
    );
    assert!(
        (second.content_x - first.content_x).abs() < 0.01,
        "continuation rows share the definition text column"
    );
    let visible = visible_markers_for_caret(&first, 0);
    assert!(
        (first.visible_text_start(&visible, 0) - block_left).abs() < 0.01,
        "the revealed definition prefix starts on the plain-text column"
    );
    let paragraph = layout
        .rows
        .iter()
        .find(|row| row.text == "ref[^a]")
        .expect("ordinary paragraph");
    assert!((paragraph.content_x - block_left).abs() < 0.01);
}

#[test]
fn footnote_reference_offset_points_at_the_first_citation() {
    let source = "intro\n\n[^a]: note\n\ntext[^a] and [^a] again\n";
    let first_layout = layout(source);
    let first = source.find("text[^a]").unwrap() + "text".len();
    assert_eq!(first_layout.footnote_reference_offset("a"), Some(first));
    assert_eq!(first_layout.footnote_reference_offset("missing"), None);

    // A reference in another definition's body is a real citation; the
    // definition marker itself is not.
    let nested_source = "[^a]: see [^b]\n\nref[^a]\n\n[^b]: b\n";
    let nested_layout = layout(nested_source);
    assert_eq!(
        nested_layout.footnote_reference_offset("b"),
        Some(nested_source.find("see [^b]").unwrap() + "see ".len())
    );

    // Escaped syntax stays literal text.
    let escaped_source = "literal \\[^a] text\n\n[^a]: note\n";
    let escaped_layout = layout(escaped_source);
    assert_eq!(escaped_layout.footnote_reference_offset("a"), None);
}

#[test]
fn footnote_citations_use_an_atomic_superscript_chip() {
    let source = "text[^1] after\n\n[^1]: note\n";
    let layout = layout(source);
    let row = layout.row(0);
    let span = row
        .spans
        .iter()
        .find(|span| span.footnote)
        .expect("footnote span");
    assert!(span.marker);
    assert_eq!(span.footnote_number, Some(1));
    let chip = row
        .footnote_chip_width(span)
        .expect("resolved citations reserve a chip");
    assert!(chip > 0.0 && chip < row.char_width * 4.0);

    // Inactive rows reserve only the superscript width; offsets inside
    // the citation snap to its source start.
    let start = row.x_at_local_in_line_visible(span.range.start, 0, &[]);
    let end = row.x_at_local_in_line_visible(span.range.end, 0, &[]);
    assert!((end - start - chip).abs() < 0.01);
    assert_eq!(
        row.local_at_x_in_line_visible(start + chip / 2.0, 0, &[]),
        span.range.start
    );

    // A caret elsewhere on the line keeps the superscript chip; moving
    // onto the citation reveals the full source width.
    let far = visible_markers_for_caret(&row, 0);
    assert!(
        !far.iter()
            .any(|range| { range.start <= span.range.start && range.end >= span.range.end })
    );
    let visible = visible_markers_for_caret(&row, span.range.start);
    let source_end = row.x_at_local_in_line_visible(span.range.end, 0, &visible);
    assert!(source_end > end + chip);

    // Wrapping treats the citation as one atomic chip: no visual line
    // boundary falls inside its source range.
    let wrapped = "aaaaaaaaaa[^1]bbbbbbbbbb\n\n[^1]: note\n";
    let wrapped = WysiwygLayout::build_with_font_wrap(
        wrapped,
        &markdown::parse(wrapped),
        1.0,
        FontMetrics::default(),
        Some(80.0),
    );
    let row = wrapped.row(0);
    let span = row
        .spans
        .iter()
        .find(|span| span.footnote)
        .expect("footnote span");
    for line in 0..row.line_count() {
        let visual = row.visual_line(line);
        assert!(
            !(span.range.start < visual.start && visual.start < span.range.end)
                && !(span.range.start < visual.end && visual.end < span.range.end),
            "citation split across visual lines: {visual:?}"
        );
    }
}

#[test]
fn footnote_references_in_table_cells_stay_source_text() {
    let source = "| a |\n| - |\n| x[^1] |\n\n[^1]: note\n";
    let layout = layout(source);
    let span = (0..layout.rows.len())
        .flat_map(|index| layout.rows[index].spans.iter())
        .find(|span| span.footnote)
        .expect("footnote span");
    // Table cells are painted from parser runs, so the source stays
    // visible there; only body rows become superscript chips.
    assert!(!span.marker);
    assert_eq!(span.footnote_number, Some(1));
}

#[test]
fn footnote_label_and_definition_offsets_resolve() {
    let source = "ref[^a]\n\n[^a]: note\n";
    let first = layout(source);
    let at = source.find("[^a]").unwrap() + 2;
    assert_eq!(first.footnote_label_at(at), Some("a"));
    assert_eq!(first.footnote_label_at(at + 1), Some("a"));
    assert_eq!(first.footnote_label_at(at - 1), Some("a"));
    assert_eq!(first.footnote_label_at(0), None);
    assert_eq!(
        first.footnote_definition_offset("a"),
        Some(source.rfind("[^a]").unwrap() + "[^a]:".len())
    );
    assert_eq!(first.footnote_definition_offset("missing"), None);

    // A reference at the very start of the line still resolves.
    let leading = "[^a] start\n\n[^a]: note\n";
    let leading = layout(leading);
    assert_eq!(leading.footnote_label_at(0), Some("a"));
    assert_eq!(leading.footnote_label_at(1), Some("a"));
}

#[test]
fn footnote_reference_lookup_skips_the_definition_prefix() {
    let source = "ref[^a]\n\n[^a]: see [^b]\n\n[^b]: note\n";
    let layout = layout(source);
    let reference = source.find("ref[^a]").unwrap() + 3;
    let prefix = source.find("[^a]:").unwrap();
    let nested = source.find("see [^b]").unwrap() + "see ".len();
    let plain = source.find("ref").unwrap();

    assert_eq!(layout.footnote_reference_label_at(reference), Some("a"));
    assert_eq!(layout.footnote_reference_label_at(nested), Some("b"));
    assert_eq!(layout.footnote_reference_label_at(prefix), None);
    assert_eq!(layout.footnote_reference_label_at(plain), None);
}

#[test]
fn escaped_footnote_syntax_is_not_a_reference() {
    let source = "literal \\[^a] text\n";
    let layout = layout(source);
    let at = source.find("[^a]").unwrap() + 2;
    assert_eq!(layout.footnote_label_at(at), None);
}

#[test]
fn unreferenced_footnote_definition_keeps_no_number() {
    let source = "[^a]: orphan note\n";
    let layout = layout(source);
    let info = layout.rows[0].footnote.as_ref().expect("footnote info");
    assert_eq!(info.number, None);
}

#[test]
fn footnote_definition_inside_a_code_fence_is_not_metadata() {
    let source = "```\n[^a]: note\n```\n";
    let layout = layout(source);
    assert_eq!(layout.row(1).kind, RowKind::CodeBlock);
    assert!(layout.row(1).footnote.is_none());
}

#[test]
fn raw_html_rows_are_visible_editable_text() {
    let source = "<div>raw</div>\n\n<span>inline</span>\n\n<script>alert(1)</script>\n";
    let layout = layout(source);
    let html = layout
        .rows
        .iter()
        .find(|row| row.text == "<div>raw</div>")
        .unwrap();
    assert_eq!(html.kind, RowKind::RawHtml);
    assert!(!html.readonly);
    assert!(html.spans.iter().all(|span| !span.marker));
    assert!(layout.is_editable_range(&(html.source_start()..html.source_start() + 1)));

    // Inline HTML at the start of a paragraph must not turn the line into
    // a literal HTML row.
    let inline = layout
        .rows
        .iter()
        .find(|row| row.text == "<span>inline</span>")
        .unwrap();
    assert_eq!(inline.kind, RowKind::Paragraph);
    assert!(layout.is_editable_range(&(inline.source_start()..inline.source_start() + 1)));

    // Script content stays visible source text and is never executed.
    assert!(
        layout
            .rows
            .iter()
            .any(|row| row.text == "<script>alert(1)</script>" && !row.readonly)
    );
}

#[test]
fn raw_html_inside_a_quote_keeps_the_quote_depth() {
    let source = "> <div>x</div>\n\nafter\n";
    let layout = layout(source);
    let row = layout
        .rows
        .iter()
        .find(|row| row.text == "> <div>x</div>")
        .unwrap();
    assert_eq!(row.kind, RowKind::RawHtml);
    assert_eq!(row.quote_depth, 1);
    assert!(!row.readonly);
}

#[test]
fn front_matter_rows_stay_literal_without_indent_or_tables() {
    let source = "---\ntags:\n  - a\n  > quoted\nnote: |\n  | x | y |\n  | - | - |\n---\n\nbody\n";
    let layout = layout(source);
    let front: Vec<RowView<'_>> = layout.rows.iter().take_while(|row| row.readonly).collect();
    assert_eq!(
        front.len(),
        8,
        "every line up to the closing fence is literal"
    );
    let base_x = front[0].content_x;
    for row in front {
        assert_eq!(row.kind, RowKind::FrontMatter, "{:?}", row.text);
        assert_eq!(
            row.content_x, base_x,
            "{:?} must stay in column 0",
            row.text
        );
        assert_eq!(row.quote_depth, 0, "{:?}", row.text);
        assert_eq!(row.list_depth, 0, "{:?}", row.text);
        assert!(
            row.table.is_none(),
            "{:?} must not become a table",
            row.text
        );
        assert!(
            row.spans.iter().all(|span| !span.marker),
            "{:?} must keep its raw text",
            row.text
        );
    }
    let body = layout
        .rows
        .iter()
        .find(|row| row.text == "body")
        .expect("body row");
    assert_eq!(body.kind, RowKind::Paragraph);
    assert!(!body.readonly);
    assert!(layout.is_editable_range(&(body.source_start()..body.source_end())));
}

#[test]
fn block_scalar_dashes_keep_the_whole_front_matter_readonly() {
    let source = "---\ndesc: |\n  line1\n  ---\n  line2\n---\n\nbody\n";
    let layout = layout(source);
    let front: Vec<RowView<'_>> = layout.rows.iter().take_while(|row| row.readonly).collect();
    assert_eq!(front.len(), 6);
    assert!(
        front.iter().all(|row| row.kind == RowKind::FrontMatter),
        "an indented block-scalar fence must not create headings"
    );
    assert!(
        !layout
            .rows
            .iter()
            .any(|row| matches!(row.kind, RowKind::Heading(_)))
    );
    let body = layout
        .rows
        .iter()
        .find(|row| row.text == "body")
        .expect("body row");
    assert!(!body.readonly);
    assert!(layout.is_editable_range(&(body.source_start()..body.source_end())));
}

#[test]
fn unterminated_or_indented_fences_are_not_front_matter() {
    for source in [
        "---\ntitle: Demo\n\nbody\n",
        "  ---\ntitle: Demo\n---\nbody\n",
    ] {
        let layout = layout(source);
        assert!(
            layout.rows.iter().all(|row| !row.readonly),
            "{source:?} must stay normal Markdown"
        );
        assert!(layout.readonly_ranges().is_empty());
    }
    let unterminated = layout("---\ntitle: Demo\n\nbody\n");
    assert_eq!(unterminated.row(0).kind, RowKind::Rule);
}

#[test]
fn metadata_card_collapse_hides_only_painted_height() {
    let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---
body
";
    let mut layout = layout(source);
    let metadata = layout.metadata().expect("front matter");
    assert_eq!(metadata.lines, 9);
    assert!(metadata.collapsible());
    assert!(!metadata.collapsed);
    assert_eq!(metadata.visible_lines(), 9);
    assert_eq!(layout.rows.len(), 11, "trailing blank line row");
    assert_eq!(layout.row(9).text, "body");
    let expanded_body_top = layout.row(9).top();
    assert_eq!(
        layout.metadata_visible_end(),
        Some(layout.row(8).source_end()),
        "expanded metadata shows the closing fence"
    );
    assert_eq!(
        layout.metadata_collapse_end(),
        Some(layout.row(0).source_end()),
        "collapsing keeps only the opening fence row"
    );

    assert!(layout.set_metadata_collapsed(true));
    let metadata = layout.metadata().expect("front matter");
    assert!(metadata.collapsed);
    assert_eq!(metadata.visible_lines(), 1);
    assert!(!layout.row(0).hidden);
    assert!(layout.row(0).height > 0.0);
    for row in layout.rows.iter_range(1..9) {
        assert!(row.hidden, "{:?}", row.text);
        assert_eq!(row.height, 0.0, "{:?}", row.text);
    }
    assert_eq!(
        layout.metadata_visible_end(),
        Some(layout.row(0).source_end()),
        "the collapsed card is one header row"
    );
    // Hidden rows keep their source range and text so mapping/copy stays
    // byte-exact; only the painted height disappears.
    assert_eq!(layout.row(8).text, "---");
    assert_eq!(
        layout.row(9).top(),
        layout.row(0).top() + layout.row(0).height
    );
    assert!(layout.row(9).top() < expanded_body_top);
    assert!(
        layout
            .readonly_ranges()
            .iter()
            .any(|range| range.contains(&source.find("g: 7").unwrap())),
        "hidden metadata stays read-only"
    );

    // Width changes re-wrap every row; hidden rows must stay hidden.
    layout.rewrap(Some(240.0));
    assert!(layout.rows.iter_range(1..9).all(|row| row.hidden));
    assert_eq!(
        layout.row(9).top(),
        layout.row(0).top() + layout.row(0).height
    );

    assert!(layout.set_metadata_collapsed(false));
    assert!(
        layout
            .rows
            .iter()
            .all(|row| !row.hidden && row.height > 0.0)
    );
    assert_eq!(layout.row(9).top(), expanded_body_top);
}

#[test]
fn collapsing_metadata_drops_hidden_lines_from_the_content_width() {
    let long = "x".repeat(200);
    let source = format!(
        "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: {long}
---
body
"
    );
    let mut layout = layout(&source);
    let expanded_width = layout.content_width;
    assert!(!layout.row(7).hidden);
    assert!(layout.set_metadata_collapsed(true));
    assert!(layout.row(7).hidden, "the long YAML line is hidden");
    assert!(
        layout.content_width < expanded_width,
        "hidden lines must not create horizontal scroll"
    );
}

#[test]
fn metadata_cards_collapse_by_default_even_when_short() {
    let source = "---
a: 1
---
body
";
    let mut layout = layout(source);
    let metadata = layout.metadata().expect("front matter");
    assert_eq!(metadata.lines, 3);
    assert!(metadata.collapsible());
    assert!(!metadata.collapsed);
    assert!(layout.set_metadata_collapsed(true));
    assert_eq!(layout.metadata().expect("front matter").visible_lines(), 1);
    assert!(!layout.row(0).hidden);
    assert!(layout.row(1).hidden && layout.row(2).hidden);
    assert_eq!(
        layout.metadata_visible_end(),
        Some(layout.row(0).source_end())
    );
    assert!(layout.set_metadata_collapsed(false));
    assert!(layout.rows.iter().all(|row| !row.hidden));
}

#[test]
fn caret_motion_skips_collapsed_metadata_rows() {
    let source = "---
a: 1
b: 2
c: 3
d: 4
e: 5
f: 6
g: 7
---
body
";
    let mut layout = layout(source);
    layout.set_metadata_collapsed(true);
    let header_end = layout.row(0).source_end();
    let body = source.find("body").unwrap();

    // Leaving the card horizontally must not land in a zero-height row.
    assert_eq!(layout.move_caret(source, body, CaretMotion::Left), body);
    assert_eq!(
        layout.move_caret(source, header_end, CaretMotion::Right),
        header_end
    );
    assert_eq!(layout.move_caret(source, body, CaretMotion::WordLeft), body);

    // Vertical motion treats the collapsed block as one visual stop.
    assert_eq!(
        layout.row_for_offset(layout.move_caret(source, body, CaretMotion::Up)),
        0
    );
    assert_eq!(
        layout.row_for_offset(layout.move_caret(source, header_end, CaretMotion::Down)),
        9
    );
    assert_eq!(
        layout.row_for_offset(layout.move_caret(source, 0, CaretMotion::Down)),
        9,
        "the collapsed card is a single visual stop"
    );
    assert!(layout.row(8).hidden);
}

#[test]
fn incomplete_table_prefix_is_an_editable_paragraph() {
    let source = "|";
    let layout = layout(source);
    assert_eq!(layout.row(0).kind, RowKind::Paragraph);
    assert!(!layout.row(0).readonly);
    assert!(layout.readonly_ranges().is_empty());
    assert!(layout.is_editable_range(&(0..1)));
    assert!(layout.is_editable_range(&(1..1)));
}

#[test]
fn incomplete_table_prefix_after_a_table_is_not_readonly() {
    let source = "| a |\n| - |\n\n|\n";
    let layout = layout(source);
    let pipe = source.rfind('|').unwrap();
    let row = layout.row(layout.row_for_offset(pipe));
    assert_eq!(row.kind, RowKind::Paragraph);
    assert!(!row.readonly);
    assert!(layout.is_editable_range(&(pipe..pipe)));
    assert!(
        !layout
            .readonly_ranges()
            .iter()
            .any(|range| range.contains(&pipe))
    );
}

#[test]
fn table_cell_editing_geometry_and_navigation() {
    let source = "| a | b |
| - | - |
| 1 | 2 |
";
    let layout = layout(source);
    let header = layout.row(0);
    let a = source.find('a').unwrap();
    let b = source.find('b').unwrap();
    let one = source.find('1').unwrap();
    let two = source.find('2').unwrap();

    assert_eq!(header.table_cell_at_offset(a), Some((0, 0)));
    assert_eq!(header.table_cell_at_offset(b), Some((1, 0)));
    assert_eq!(header.table_cell_at_x(header.content_x + 8.0).unwrap().0, 0);
    assert_eq!(
        header.table_cell_caret_x(0, 0),
        Some(header.content_x + 8.0)
    );
    assert_eq!(header.table_cell_raw_text(0), Some("a"));
    assert_eq!(
        header.table_cell_relative_x_padded(0, 1),
        header.table_cell_relative_x(0, 1),
        "leading cell padding must not shift the caret"
    );

    assert_eq!(layout.move_caret(source, a, CaretMotion::Right), a + 1);
    assert_eq!(
        layout.move_caret(source, a + 1, CaretMotion::Right),
        b,
        "Right at the cell end enters the next cell"
    );
    assert_eq!(
        layout.move_caret(source, b, CaretMotion::Left),
        a + 1,
        "Left at the cell start enters the previous cell end"
    );
    assert_eq!(layout.move_caret(source, a, CaretMotion::Left), a);
    assert_eq!(layout.move_caret(source, a, CaretMotion::LineStart), a);
    assert_eq!(layout.move_caret(source, a, CaretMotion::LineEnd), a + 1);
    assert_eq!(
        layout.move_caret(source, b + 1, CaretMotion::Right),
        one,
        "the header's last cell crosses into the first body cell"
    );
    assert_eq!(
        layout.move_caret(source, one, CaretMotion::Left),
        b + 1,
        "the first body cell crosses back to the header's last cell"
    );
    assert_eq!(
        layout.move_caret(source, a, CaretMotion::Left),
        a,
        "the first cell of the table keeps the caret"
    );
    assert_eq!(
        layout.move_caret(source, two + 1, CaretMotion::Right),
        two + 1,
        "the last cell of the table keeps the caret"
    );

    assert_eq!(layout.move_caret(source, one, CaretMotion::Up), a);
    assert_eq!(layout.move_caret(source, a, CaretMotion::Down), one);
    assert_eq!(layout.move_caret(source, b, CaretMotion::Down), two);

    assert_eq!(header.table_next_cell(a, true), Some(b));
    assert_eq!(header.table_next_cell(b, true), Some(one));
    assert_eq!(layout.row(2).table_next_cell(one, true), Some(two));
    assert_eq!(layout.row(2).table_next_cell(two, true), None);
    assert_eq!(layout.row(2).table_next_cell(one, false), Some(b));

    assert!(layout.is_editable_range(&(a..a + 1)));
    assert!(!layout.is_editable_range(&(0..1)));
    assert!(
        !layout
            .is_editable_range(&(source.find("| - |").unwrap()..source.find("| - |").unwrap() + 1))
    );
    assert!(!layout.is_readonly_at(a));
    assert!(layout.is_readonly_at(0));
}

#[test]
fn enter_on_the_last_table_row_appends_a_line_after_the_table() {
    // A table that ends the document without a trailing newline has no
    // row below its last body row, and the row's own newline is table
    // chrome, so Down cannot leave the table.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |";
    let layout = layout(source);
    let two = source.rfind('2').unwrap();
    assert_eq!(layout.move_caret(source, two, CaretMotion::Down), two);

    let edit = layout
        .table_exit_edit(source, two)
        .expect("table exit edit");
    assert_eq!(edit.range, source.len()..source.len());
    assert_eq!(edit.replacement, "\n");
    let cursor_after = source.len() + 1;
    assert_eq!(edit.cursor_after, cursor_after);
    assert_eq!(edit.anchor_after, cursor_after);

    let updated = format!("{source}{}", edit.replacement);
    assert!(matches!(
        markdown::parse(&updated).blocks.last(),
        Some(markdown::Block::Table { .. })
    ));
    let updated_layout = self::layout(&updated);
    let row = updated_layout.row(updated_layout.row_for_offset(cursor_after));
    assert_eq!(row.kind, RowKind::Blank);
    assert_eq!(row.text, "");
    assert!(updated_layout.is_editable_range(&(cursor_after..cursor_after)));
}

#[test]
fn table_exit_edit_only_applies_to_a_table_ending_the_document() {
    // A trailing newline already creates the empty line below the table,
    // so Down moves there and Enter keeps its normal behaviour.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let layout = layout(source);
    let two = source.rfind('2').unwrap();
    assert!(layout.table_exit_edit(source, two).is_none());
    assert_eq!(
        layout.move_caret(source, two, CaretMotion::Down),
        source.len()
    );

    // A table followed by a prose line has a real target below it.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\ntail";
    let layout = self::layout(source);
    let two = source.rfind('2').unwrap();
    assert!(layout.table_exit_edit(source, two).is_none());
    assert_ne!(layout.move_caret(source, two, CaretMotion::Down), two);

    // Only the final editable row may leave the table, and only from
    // inside a cell (never from table chrome or the delimiter row).
    let source = "| a | b |\n| - | - |\n| 1 | 2 |";
    let layout = self::layout(source);
    let a = source.find('a').unwrap();
    assert!(layout.table_exit_edit(source, a).is_none());
    assert!(layout.table_exit_edit(source, 0).is_none());
}

#[test]
fn table_exit_edit_handles_a_header_only_table() {
    let source = "| a | b |\n| - | - |";
    let layout = layout(source);
    let b = source.find('b').unwrap();
    assert_eq!(layout.move_caret(source, b, CaretMotion::Down), b);
    let edit = layout
        .table_exit_edit(source, b)
        .expect("header-only table exit edit");
    assert_eq!(edit.range, source.len()..source.len());
    assert_eq!(edit.replacement, "\n");
}

#[test]
fn table_exit_edit_keeps_quote_and_list_prefixes() {
    let source = "> | a | b |\n> | - | - |\n> | 1 | 2 |";
    let layout = layout(source);
    let two = source.rfind('2').unwrap();
    let edit = layout
        .table_exit_edit(source, two)
        .expect("quoted table exit edit");
    assert_eq!(edit.replacement, "\n> ");
    let updated = format!("{source}{}", edit.replacement);
    let updated_layout = self::layout(&updated);
    let row = updated_layout.row(updated_layout.row_for_offset(edit.cursor_after));
    assert_eq!(row.text, "> ");

    // A list item's continuation lines use the same indent as generated
    // table rows, so the new line stays inside the item.
    let source = "- | a | b |\n  | - | - |\n  | 1 | 2 |";
    let layout = self::layout(source);
    let two = source.rfind('2').unwrap();
    let edit = layout
        .table_exit_edit(source, two)
        .expect("listed table exit edit");
    assert_eq!(edit.replacement, "\n  ");
    let updated = format!("{source}{}", edit.replacement);
    let updated_layout = self::layout(&updated);
    let row = updated_layout.row(updated_layout.row_for_offset(edit.cursor_after));
    assert_eq!(row.kind, RowKind::Blank);
    assert!(updated_layout.is_editable_range(&(edit.cursor_after..edit.cursor_after)));
}

#[test]
fn vertical_motion_into_a_table_lands_inside_a_cell() {
    let source = "before\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nafter\n";
    let layout = layout(source);
    // One row above the header: a blanket column-to-offset mapping used to
    // land on the leading pipe or cell padding, where the caret is not
    // painted and typing is rejected.
    let above = layout.row(1).source_start();
    let down = layout.move_caret(source, above, CaretMotion::Down);
    let header = layout.row(layout.row_for_offset(down));
    assert!(header.table.is_some(), "Down enters the table header");
    assert_eq!(header.table_cell_at_offset(down), Some((0, 0)));
    assert!(layout.is_editable_range(&(down..down)));

    // One row below the table: the last body row keeps the caret inside a
    // cell instead of on its trailing pipe.
    let body_row = layout.row_for_offset(source.find('1').unwrap());
    let below = layout.row(body_row + 1).source_start();
    let up = layout.move_caret(source, below, CaretMotion::Up);
    let body = layout.row(layout.row_for_offset(up));
    assert!(body.table.is_some(), "Up enters the last table row");
    assert!(body.table_cell_at_offset(up).is_some());
    assert!(layout.is_editable_range(&(up..up)));
}

#[test]
fn table_chrome_carets_snap_to_the_nearest_cell_content() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |";
    let layout = layout(source);
    let a = source.find('a').unwrap();
    let two = source.rfind('2').unwrap();
    // The line-start byte before the leading pipe and the document end
    // after the trailing pipe have no editable cell; both used to hide
    // the caret.
    assert_eq!(layout.snap_table_caret(0), a);
    assert_eq!(layout.snap_table_caret(source.len()), two + 1);

    // Content and padding inside a cell keep their exact position.
    for offset in [a, a + 1, two, two + 1, source.len() - 1] {
        assert_eq!(layout.snap_table_caret(offset), offset);
    }

    // The newline terminating the table line is chrome too, while a
    // trailing newline after the table leaves an editable blank line.
    let with_newline = format!("{source}\n");
    let layout = self::layout(&with_newline);
    assert_eq!(layout.snap_table_caret(source.len()), two + 1);
    assert_eq!(
        layout.snap_table_caret(with_newline.len()),
        with_newline.len()
    );

    // A top-level offset outside any table is untouched.
    let prose = format!("before\n\n{source}");
    let layout = self::layout(&prose);
    let before = prose.find("before").unwrap();
    assert_eq!(layout.snap_table_caret(before), before);
}

#[test]
fn table_chrome_snapping_handles_headers_and_quotes() {
    // A header-only table ends on its delimiter line; the header directly
    // above provides the nearest editable cell boundary.
    let source = "| a | b |\n| - | - |";
    let layout = layout(source);
    let b = source.find('b').unwrap();
    assert_eq!(layout.snap_table_caret(source.len()), b + 1);

    // A quoted table's block prefix is chrome as well.
    let source = "> | a | b |\n> | - | - |\n> | 1 | 2 |";
    let layout = self::layout(source);
    let a = source.find('a').unwrap();
    let two = source.rfind('2').unwrap();
    assert_eq!(layout.snap_table_caret(0), a);
    assert_eq!(layout.snap_table_caret(source.len()), two + 1);
}

#[test]
fn horizontal_motion_across_a_table_line_stays_inside_a_cell() {
    let source = "before\n\n| a | b |\n| - | - |\n| 1 | 2 |\nafter";
    let layout = layout(source);
    let table_start = source.find('|').unwrap();
    let a = source.find('a').unwrap();
    let two = source.rfind('2').unwrap();
    let after = source.find("after").unwrap();

    // Right from the newline directly above the table used to enter the
    // leading pipe; Left from the first byte below the table used to
    // enter the trailing newline. Both left the caret invisible.
    assert_eq!(
        layout.move_caret(source, table_start - 1, CaretMotion::Right),
        a
    );
    assert_eq!(layout.move_caret(source, after, CaretMotion::Left), two + 1);
}

#[test]
fn document_jumps_do_not_leave_the_caret_on_table_chrome() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |";
    let layout = layout(source);
    let a = source.find('a').unwrap();
    let two = source.rfind('2').unwrap();
    assert_eq!(layout.move_caret(source, two, CaretMotion::DocStart), a);
    assert_eq!(layout.move_caret(source, a, CaretMotion::DocEnd), two + 1);

    // A table followed by a trailing newline ends on the virtual blank
    // line, which stays a valid editable caret position.
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let layout = self::layout(source);
    let two = source.rfind('2').unwrap();
    assert_eq!(
        layout.move_caret(source, two, CaretMotion::DocEnd),
        source.len()
    );
}

#[test]
fn trailing_space_in_a_table_cell_stays_editable() {
    // The parser trims cell padding, so the caret after a space typed at
    // the end of "a" sits between the content and the closing pipe. It
    // must stay in cell 0: the caret has to remain visible and the next
    // keystroke must land after the typed space instead of being
    // swallowed as padding.
    let source = "| a  | b |
| - | - |
| 1 | 2 |
";
    let layout = layout(source);
    let header = layout.row(0);
    let a = source.find('a').unwrap();
    let typed_space = a + 1;
    let caret = typed_space + 1;

    assert_eq!(header.table_cell_at_offset_for_caret(caret), Some((0, 3)));
    assert_eq!(header.table_cell_at_offset(caret), Some((0, 1)));
    assert_eq!(header.table_cell_padded_text(0), Some(" a  "));
    let input = header.table_cell_input_local(0, caret).expect("cell input");
    assert_eq!(&header.text[input.clone()], "a ");
    assert_eq!(
        header.source_start() + input.start,
        a,
        "hidden input starts at the trimmed content"
    );

    assert!(
        header.table_cell_relative_x_padded(0, 2) > header.table_cell_relative_x_padded(0, 1),
        "the caret must advance over the typed space"
    );
    assert!(layout.is_editable_range(&(caret..caret)));
    assert!(layout.is_editable_range(&(typed_space..caret)));
    assert_eq!(
        layout.move_caret(source, caret, CaretMotion::Left),
        typed_space
    );
    assert_eq!(
        layout.move_caret(source, caret, CaretMotion::Right),
        source.find('b').unwrap(),
        "Right after the typed trailing space enters the next cell"
    );
    assert_eq!(layout.table_snap_editable_offset(caret), caret);
    assert_eq!(
        header.table_next_cell(caret, true),
        Some(source.find('b').unwrap())
    );

    // Typing the next character after the space keeps it as cell content
    // and leaves the table's original padding untouched.
    let (range, replacement) = line_diff("a ", "a b").expect("insert b");
    assert_eq!(range, 2..2);
    assert_eq!(replacement, "b");
    let mut typed = source.to_owned();
    let at = header.source_start() + input.start + range.start;
    typed.replace_range(at..at, &replacement);
    assert!(typed.starts_with("| a b | b |"), "{typed:?}");
    let reparsed = WysiwygLayout::build(&typed, &markdown::parse(&typed));
    assert_eq!(
        reparsed.row(0).table.as_ref().unwrap().cells()[0].text,
        "a b"
    );
}

#[test]
fn table_cell_visible_click_skips_markers() {
    let source = "| **a** | b |
| - | - |
| 1 | 2 |
";
    let layout = layout(source);
    let row = layout.row(0);
    let raw = row.table_cell_raw_text(0).unwrap();
    let start = row.content_x + 8.0;
    let (cell, local) = row.table_cell_at_x_visible(0, start).unwrap();
    assert_eq!(cell, 0);
    assert_eq!(&raw[local..], "a**");
    let end = start + row.char_width();
    let (_, local) = row.table_cell_at_x_visible(0, end).unwrap();
    assert_eq!(&raw[local..], "**");
    assert_eq!(
        row.table_cell_editable_start(0),
        Some(row.source_start() + 4)
    );
    assert_eq!(row.table_cell_editable_end(0), Some(row.source_start() + 5));
    let start = row.source_start() + 4;
    let end = row.source_start() + 5;
    let content_start = row.source_start() + 2;
    let content_end = row.source_start() + 7;
    // Plain arrows move over whole marker runs so the caret can reach the
    // cell content edges (before/after the `**` pair).
    assert_eq!(
        layout.move_caret(source, start, CaretMotion::LineStart),
        content_start
    );
    assert_eq!(
        layout.move_caret(source, start, CaretMotion::Left),
        content_start,
        "Left steps over the whole opening marker run"
    );
    assert_eq!(
        layout.move_caret(source, content_start, CaretMotion::Left),
        content_start
    );
    assert_eq!(
        layout.move_caret(source, end, CaretMotion::LineEnd),
        content_end
    );
    assert_eq!(
        layout.move_caret(source, end, CaretMotion::Right),
        content_end,
        "Right steps over the whole closing marker run"
    );
    assert_eq!(
        layout.move_caret(source, content_end, CaretMotion::Right),
        source.find('b').unwrap(),
        "Right at the cell end enters the next cell"
    );
}

#[test]
fn table_cell_click_in_padding_reaches_content_edges() {
    let source = "| **a** | b |\n| - | - |\n| 1 | 2 |\n";
    let layout = layout(source);
    let row = layout.row(0);
    let cell_x = row.table_cell_x(0).unwrap();
    let width = row.table.as_ref().unwrap().widths[0];
    let (_, local) = row.table_cell_at_x_visible(0, cell_x + 1.0).unwrap();
    assert_eq!(local, 0, "left padding reaches the content start");
    let (_, local) = row
        .table_cell_at_x_visible(0, cell_x + width - 1.0)
        .unwrap();
    assert_eq!(
        local,
        "**a**".len(),
        "right padding reaches the content end"
    );
}

#[test]
fn table_cell_arrows_reach_the_edges_around_markers() {
    let source = "| **test** |\n| - |\n| a |\n";
    let layout = layout(source);
    let row = layout.row(0);
    let content = row.table_cell_content_local(0).expect("cell content");
    let content_start = row.source_start() + content.start;
    let content_end = row.source_start() + content.end;
    let inside = source.find("test").unwrap() + 2;

    let mut left = inside;
    for _ in 0.."**test**".len() {
        left = layout.move_caret(source, left, CaretMotion::Left);
    }
    assert_eq!(left, content_start, "Left reaches before the opening **");

    let mut right = inside;
    while right < content_end {
        let next = layout.move_caret(source, right, CaretMotion::Right);
        assert!(next > right, "Right must advance toward the cell end");
        right = next;
    }
    assert_eq!(right, content_end, "Right reaches after the closing **");
    let body = layout.row(2);
    let body_start = body.source_start() + body.table_cell_content_local(0).unwrap().start;
    assert_eq!(
        layout.move_caret(source, content_end, CaretMotion::Right),
        body_start,
        "one more Right crosses into the next table row"
    );

    assert_eq!(
        layout.move_caret(source, inside, CaretMotion::LineStart),
        content_start
    );
    assert_eq!(
        layout.move_caret(source, inside, CaretMotion::LineEnd),
        content_end
    );
    assert_eq!(
        layout.move_caret(source, inside, CaretMotion::WordLeft),
        content_start + 2,
        "word motion still skips the leading marker run"
    );
    assert_eq!(
        layout.move_caret(source, inside, CaretMotion::WordRight),
        content_end - 2,
        "word motion still skips the trailing marker run"
    );
    assert_eq!(
        layout.move_caret(source, content_start, CaretMotion::WordLeft),
        content_start
    );
    assert_eq!(
        layout.move_caret(source, content_end, CaretMotion::WordRight),
        content_end
    );
}

#[test]
fn table_cell_marker_snap_is_scoped_to_the_cell() {
    let source = "| a | **b** |
| - | - |
| 1 | 2 |
";
    let layout = layout(source);
    let row = layout.row(0);
    let content_start = row.table_cell_content_local(1).unwrap().start;
    let start = row.table_cell_editable_start(1).unwrap() - row.source_start() - content_start;
    let end = row.table_cell_editable_end(1).unwrap() - row.source_start() - content_start;
    assert_eq!(start, 2);
    assert_eq!(end, 3);
    assert_eq!(row.table_cell_snap_editable_local(1, 1), Some(start));
    assert_eq!(row.table_cell_snap_editable_local(1, 4), Some(end));
}

#[test]
fn markdown_text_for_range_keeps_markers_and_completes_whole_runs() {
    let source = "# **bold** and [link](https://example.com)\n\nplain **a**b\n";
    let layout = layout(source);

    let bold = source.find("bold").unwrap();
    assert_eq!(
        layout.markdown_text_for_range(source, &(bold..bold + "bold".len())),
        "**bold**"
    );

    let link = source.find("link").unwrap();
    assert_eq!(
        layout.markdown_text_for_range(source, &(link..link + "link".len())),
        "[link](https://example.com)"
    );

    // Plain text after a styled run must not absorb its closing `**`.
    let plain_run = source.find("plain **a**b").unwrap();
    let b = plain_run + "plain **a**b".len() - 1;
    assert_eq!(layout.markdown_text_for_range(source, &(b..b + 1)), "b");

    // A partial selection inside a styled run keeps exactly its bytes.
    assert_eq!(
        layout.markdown_text_for_range(source, &(bold + 1..bold + 3)),
        "ol"
    );

    // Mouse hit testing puts the start after the opening marker and the end
    // at the row end, so the clipboard path must complete the opening pair.
    let rendered = WysiwygLayout::build("**bold**", &markdown::parse("**bold**"));
    let row = rendered.row(0);
    let start = rendered.offset_for_line_visible_x(0, 0, row.content_x, &[]);
    let end =
        rendered.offset_for_line_visible_x(0, 0, row.x_at_local_visible(row.text.len(), &[]), &[]);
    assert_eq!(
        rendered.markdown_text_for_range("**bold**", &(start..end)),
        "**bold**"
    );
}

#[test]
fn markdown_text_for_range_omits_block_prefixes_from_partial_blocks() {
    // The prefix and a trailing ATX closing run stay out of inline runs.
    let heading = "# **bold** ##\n";
    let heading_layout = layout(heading);

    let source = "# title\n\n- item\n\n> quote\n";
    let body = layout(source);

    let title = source.find("title").unwrap();
    assert_eq!(
        body.markdown_text_for_range(source, &(title..title + "title".len())),
        "title"
    );
    let item = source.find("item").unwrap();
    assert_eq!(
        body.markdown_text_for_range(source, &(item..item + "item".len())),
        "item"
    );
    let quote = source.find("quote").unwrap();
    assert_eq!(
        body.markdown_text_for_range(source, &(quote..quote + "quote".len())),
        "quote"
    );

    // Selecting the whole source line still keeps every block marker.
    assert_eq!(
        body.markdown_text_for_range(source, &(0.."# title".len())),
        "# title"
    );

    let bold = heading.find("bold").unwrap();
    assert_eq!(
        heading_layout.markdown_text_for_range(heading, &(bold..bold + "bold".len())),
        "**bold**"
    );
}

#[test]
fn markdown_text_for_range_does_not_borrow_adjacent_inline_markers() {
    let source =
        "[a](https://a.example)[b](https://b.example) **bold**`code` ~~strike~~**bold2**\n";
    let layout = layout(source);
    let copy = |range: Range<usize>| layout.markdown_text_for_range(source, &range);

    let a = source.find("[a]").unwrap() + 1;
    assert_eq!(copy(a..a + 1), "[a](https://a.example)");
    let b = source.find("[b]").unwrap() + 1;
    assert_eq!(copy(b..b + 1), "[b](https://b.example)");

    let bold = source.find("**bold**").unwrap() + 2;
    assert_eq!(copy(bold..bold + "bold".len()), "**bold**");
    let code = source.find("`code`").unwrap() + 1;
    assert_eq!(copy(code..code + "code".len()), "`code`");
    let strike = source.find("~~strike~~").unwrap() + 2;
    assert_eq!(copy(strike..strike + "strike".len()), "~~strike~~");
    let bold2 = source.rfind("**bold2**").unwrap() + 2;
    assert_eq!(copy(bold2..bold2 + "bold2".len()), "**bold2**");
}

#[test]
fn markdown_text_for_range_completes_nested_and_multiline_runs() {
    let source = "**hello *world***\n";
    let hello_layout = layout(source);
    let world = source.find("world").unwrap();
    assert_eq!(
        hello_layout.markdown_text_for_range(source, &(world..world + "world".len())),
        "*world*"
    );
    let content_start = source.find("hello").unwrap();
    let content_end = world + "world".len();
    assert_eq!(
        hello_layout.markdown_text_for_range(source, &(content_start..content_end)),
        "**hello *world***"
    );

    let adjacent = "*a***b**\n";
    let adjacent_layout = layout(adjacent);
    assert_eq!(
        adjacent_layout.markdown_text_for_range(adjacent, &(1..2)),
        "*a*"
    );
    let b = adjacent.find('b').unwrap();
    assert_eq!(
        adjacent_layout.markdown_text_for_range(adjacent, &(b..b + 1)),
        "**b**"
    );

    let source = "**第一行\n第二行**\n";
    let multiline_layout = layout(source);
    let start = source.find("第一行").unwrap();
    let end = source.find("第二行").unwrap() + "第二行".len();
    assert_eq!(
        multiline_layout.markdown_text_for_range(source, &(start..end)),
        "**第一行\n第二行**"
    );
    let line_end = source.find('\n').unwrap();
    assert_eq!(
        multiline_layout.markdown_text_for_range(source, &(start..line_end)),
        "第一行"
    );
}

#[test]
fn markdown_text_for_range_resolves_references_and_escaped_punctuation() {
    let source = "[引用][ref]\n\n[ref]: https://example.com/ref\n";
    let reference_layout = layout(source);
    let label = source.find("引用").unwrap();
    assert_eq!(
        reference_layout.markdown_text_for_range(source, &(label..label + "引用".len())),
        "[引用][ref]"
    );

    let source = "\\*literal\\* and **bold**\n";
    let escape_layout = layout(source);
    let start = source.find("\\*").unwrap() + 1;
    let end = source.rfind("\\*").unwrap() + 2;
    assert_eq!(
        escape_layout.markdown_text_for_range(source, &(start..end)),
        "\\*literal\\*"
    );
    let bold = source.find("bold").unwrap();
    assert_eq!(
        escape_layout.markdown_text_for_range(source, &(bold..bold + "bold".len())),
        "**bold**"
    );

    // A hit-tested end can sit after the hidden backslash but before the
    // punctuation; the lone backslash must not be copied.
    let source = "abc\\*def\n";
    let escape_layout = layout(source);
    let star = source.find('*').unwrap();
    assert_eq!(
        escape_layout.markdown_text_for_range(source, &(0..star)),
        "abc"
    );
    assert_eq!(
        escape_layout.markdown_text_for_range(source, &(star..star + 1)),
        "\\*"
    );

    let source = "see <https://example.com/auto> end\n";
    let autolink_layout = layout(source);
    let url = source.find("https://example.com/auto").unwrap();
    assert_eq!(
        autolink_layout
            .markdown_text_for_range(source, &(url..url + "https://example.com/auto".len())),
        "<https://example.com/auto>"
    );
}

#[test]
fn cut_range_removes_the_hidden_escape_backslash() {
    let source = "\\*literal\\* and **bold**\n";
    let literal_layout = layout(source);
    let start = source.find("\\*").unwrap() + 1;
    let end = source.rfind("\\*").unwrap() + 2;
    assert_eq!(literal_layout.cut_range(&(start..end)), start - 1..end);

    let bold = source.find("bold").unwrap();
    assert_eq!(
        literal_layout.cut_range(&(bold..bold + "bold".len())),
        bold..bold + "bold".len()
    );

    let source = "abc\\*def\n";
    let escape_layout = layout(source);
    let star = source.find('*').unwrap();
    assert_eq!(escape_layout.cut_range(&(0..star)), 0..star - 1);
}

#[test]
fn markdown_text_for_range_spans_rows_and_keeps_intermediate_markers() {
    let source = "# Title\n\n**bold** text\n- item\n";
    let layout = layout(source);
    let start = source.find("Title").unwrap();
    let end = source.find("item").unwrap() + "item".len();
    assert_eq!(
        layout.markdown_text_for_range(source, &(start..end)),
        "Title\n\n**bold** text\n- item"
    );
}

#[test]
fn table_cell_raw_text_and_links_are_available_for_editing() {
    let source = "| **a** | `b` |
| - | - |
| [link](https://example.com) | 2 |
";
    let layout = layout(source);
    let header = layout.row(0);
    assert_eq!(header.table_cell_raw_text(0), Some("**a**"));
    assert_eq!(header.table_cell_raw_text(1), Some("`b`"));
    assert!(
        header
            .spans
            .iter()
            .any(|span| { span.marker && header.text[span.range.clone()].contains("**") })
    );
    assert_eq!(
        layout.visible_text_for_range(source, &(0..header.source_end())),
        "a\tb"
    );
    assert_eq!(
        layout.markdown_text_for_range(source, &(0..header.source_end())),
        "| **a** | `b` |"
    );
    let link = source.find("link").unwrap();
    assert_eq!(
        layout
            .link_at(link)
            .map(|target| target.destination.as_ref()),
        Some("https://example.com")
    );
    assert!(layout.is_editable_range(&(link..link + "link".len())));
}

#[test]
fn table_visible_relative_x_skips_hidden_markers() {
    let source = "| **ab** | c |\n| - | - |\n| 1 | 2 |\n";
    let layout = layout(source);
    let row = layout.row(0);
    let unit = row.char_width();
    let pad = TABLE_CELL_PADDING_X;
    assert_eq!(row.table_cell_raw_text(0), Some("**ab**"));
    assert!((row.table_cell_relative_x_visible(0, 0).unwrap() - pad).abs() < 0.01);
    assert!(
        (row.table_cell_relative_x_visible(0, 2).unwrap() - pad).abs() < 0.01,
        "the opening markers stay zero-width"
    );
    assert!((row.table_cell_relative_x_visible(0, 3).unwrap() - (pad + unit)).abs() < 0.01);
    assert!(
        (row.table_cell_relative_x_visible(0, 6).unwrap() - (pad + 2.0 * unit)).abs() < 0.01,
        "only the painted `ab` counts, not all six raw bytes"
    );
    assert!(
        (row.table_cell_relative_x_padded(0, 6).unwrap() - (pad + 6.0 * unit)).abs() < 0.01,
        "raw geometry still counts the markers for the active cell"
    );
}

#[test]
fn visible_text_renders_table_cells_as_tab_separated_rows() {
    let source =
        "before\n\n| **a** | `b` |\n| - | - |\n| [x](https://example.com) | 2 |\n\nafter\n";
    let layout = layout(source);
    let first = source.find("**a**").unwrap();
    let last = source.find('2').unwrap() + 1;
    assert_eq!(
        layout.visible_text_for_range(source, &(first..last)),
        "a\tb\nx\t2"
    );

    // A full-document selection keeps the surrounding rows but replaces
    // the Markdown table with its painted cells and drops the delimiter.
    assert_eq!(
        layout.visible_text_for_range(source, &(0..source.len())),
        "before\n\na\tb\nx\t2\n\nafter\n"
    );
}

#[test]
fn bold_toggle_wraps_selection_and_removes_existing_markers() {
    let source = "hello world";
    let edit = toggle_inline_style(source, 6..11, InlineStyle::Bold).unwrap();
    assert_eq!(edit.range, 6..11);
    assert_eq!(edit.replacement, "**world**");

    let formatted = "hello **world**";
    let edit = toggle_inline_style(formatted, 8..13, InlineStyle::Bold).unwrap();
    assert_eq!(edit.range, 6..15);
    assert_eq!(edit.replacement, "world");
    assert_eq!(&formatted[edit.range.clone()], "**world**");
}

#[test]
fn italic_toggle_on_bold_text_keeps_bold_markers() {
    let source = "**bold**";
    let edit = toggle_inline_style(source, 2..6, InlineStyle::Italic).unwrap();
    assert_eq!(edit.replacement, "*bold*");
    assert_eq!(
        format!(
            "{}{}{}",
            &source[..edit.range.start],
            edit.replacement,
            &source[edit.range.end..]
        ),
        "***bold***"
    );

    let combined = "***text***";
    let edit = toggle_inline_style(combined, 3..7, InlineStyle::Italic).unwrap();
    assert_eq!(edit.range, 2..8);
    assert_eq!(edit.replacement, "text");
    assert_eq!(
        format!(
            "{}{}{}",
            &combined[..edit.range.start],
            edit.replacement,
            &combined[edit.range.end..]
        ),
        "**text**"
    );
}

#[test]
fn emphasis_style_wraps_a_selection_that_includes_markers() {
    fn apply(source: &str, edit: FormatEdit) -> String {
        let mut text = source.to_owned();
        text.replace_range(edit.range, &edit.replacement);
        text
    }

    let source = "**bold** and *italic*";
    let selection = source.find("bold").unwrap()..source.len();
    let edit = toggle_inline_style(source, selection, InlineStyle::Strikethrough).unwrap();
    assert_eq!(apply(source, edit), "~~**bold** and *italic*~~");

    // Selecting text plus only the closing marker expands to the complete
    // strike run before italic wraps it.
    let source = "~~strike~~ text";
    let selection = 0..source.find(" text").unwrap();
    let edit = toggle_inline_style(source, selection, InlineStyle::Italic).unwrap();
    assert_eq!(apply(source, edit), "*~~strike~~* text");
}

#[test]
fn emphasis_style_normalizes_existing_markers_when_wrapping() {
    fn apply(source: &str, edit: FormatEdit) -> String {
        let mut text = source.to_owned();
        text.replace_range(edit.range, &edit.replacement);
        text
    }

    let source = "~~a~~ ~~b~~";
    let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Strikethrough).unwrap();
    assert_eq!(apply(source, edit), "~~a b~~");

    let source = "**a** and **b**";
    let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Bold).unwrap();
    assert_eq!(apply(source, edit), "**a and b**");
}

#[test]
fn emphasis_style_keeps_nested_formatting_inside_a_long_run() {
    fn apply(source: &str, edit: FormatEdit) -> String {
        let mut text = source.to_owned();
        text.replace_range(edit.range, &edit.replacement);
        text
    }

    let source = "**hello world**";
    let start = source.find("world").unwrap();
    let edit =
        toggle_inline_style(source, start..start + "world".len(), InlineStyle::Italic).unwrap();
    assert_eq!(apply(source, edit), "**hello *world***");
}

#[test]
fn inline_code_and_strike_toggle() {
    let edit = toggle_inline_style("a b c", 2..3, InlineStyle::Code).unwrap();
    assert_eq!(edit.replacement, "`b`");
    let edit = toggle_inline_style("a `b` c", 2..5, InlineStyle::Code).unwrap();
    assert_eq!(edit.range, 2..5);
    assert_eq!(edit.replacement, "b");
    let strike = toggle_inline_style("done", 0..4, InlineStyle::Strikethrough).unwrap();
    assert_eq!(strike.replacement, "~~done~~");
}

#[test]
fn link_edit_wraps_selection_and_replaces_existing_link() {
    let source = "see text here";
    let edit = link_edit(source, 4..8, "text", "https://example.com").unwrap();
    assert_eq!(edit.replacement, "[text](https://example.com)");

    let linked = "see [text](https://old.example) here";
    let caret = linked.find("text").unwrap();
    let edit = link_edit(linked, caret..caret, "new", "https://new.example").unwrap();
    assert_eq!(&linked[edit.range.clone()], "[text](https://old.example)");
    assert_eq!(edit.replacement, "[new](https://new.example)");
}

#[test]
fn remove_link_keeps_link_text_and_ignores_rejected_destinations() {
    let source = "see [**text**](https://example.com) here";
    let offset = source.find("text").unwrap();
    let edit = remove_link(source, offset).unwrap();
    assert_eq!(
        source.get(edit.range.clone()),
        Some("[**text**](https://example.com)")
    );
    assert_eq!(edit.replacement, "**text**");
    assert_eq!(edit.cursor_after, edit.range.start + edit.replacement.len());
    assert_eq!(edit.anchor_after, edit.cursor_after);

    let local = "see [text](notes/a.md) here";
    let edit = remove_link(local, local.find("text").unwrap()).unwrap();
    assert_eq!(edit.replacement, "text");

    let rejected = "see [text](javascript:alert(1)) here";
    let offset = rejected.find("text").unwrap();
    assert!(remove_link(rejected, offset).is_none());
}

#[test]
fn reference_block_left_edges_share_one_text_column() {
    let source = "# 标题

正文

> 引用

- 列表

```
code
```
";
    let layout = layout(source);
    let block_left = layout.block_left();
    assert!((block_left - PADDING_X).abs() < 0.01);
    let row = |text: &str| {
        layout
            .rows
            .iter()
            .find(|row| row.text == text)
            .unwrap_or_else(|| panic!("missing row {text:?}"))
    };
    assert!((row("# 标题").content_x - block_left).abs() < 0.01);
    assert!((row("正文").content_x - block_left).abs() < 0.01);
    assert!((row("> 引用").content_x - (block_left + QUOTE_INDENT)).abs() < 0.01);
    assert!((row("> 引用").quote_bar_positions()[0] - block_left).abs() < 0.01);
    assert!((row("- 列表").content_x - (block_left + LIST_INDENT)).abs() < 0.01);
    let code = row("code");
    assert!((code.content_x - (block_left + CODE_INDENT)).abs() < 0.01);
    assert!((row("```").content_x - (block_left + CODE_INDENT)).abs() < 0.01);
}

#[test]
fn lazy_continuations_without_list_markers_use_the_text_column() {
    // CommonMark folds a column-zero line after an item into that item, but
    // it has neither a marker nor source indentation. It must render at the
    // plain paragraph column instead of the list item's text column.
    let source = "- 列表项\n没有标记的文本\n";
    let lazy = layout(source);
    assert_eq!(lazy.row(0).list_depth, 1);
    assert_eq!(lazy.row(0).content_x, PADDING_X + LIST_INDENT);
    assert_eq!(lazy.row(1).list_depth, 0);
    assert_eq!(lazy.row(1).content_x, PADDING_X);

    // An explicitly indented continuation line still aligns with the item
    // text, so the fix does not flatten real continuation lines.
    let source = "- 列表项\n  续行\n";
    let indented = layout(source);
    assert_eq!(indented.row(1).list_depth, 1);
    assert_eq!(indented.row(1).content_x, PADDING_X + LIST_INDENT);

    // A lazy line after a nested list drops every inherited list level.
    let source = "- 列表项\n  - 嵌套\n没有标记的文本\n";
    let nested = layout(source);
    assert_eq!(nested.row(2).list_depth, 0);
    assert_eq!(nested.row(2).content_x, PADDING_X);

    // A quote that lazily continues a list keeps the quote indent only.
    let source = "> - 列表项\n> 没有标记的文本\n";
    let quoted = layout(source);
    assert_eq!(quoted.row(1).quote_depth, 1);
    assert_eq!(quoted.row(1).list_depth, 0);
    assert_eq!(quoted.row(1).content_x, PADDING_X + QUOTE_INDENT);

    // A blank-separated paragraph outside the list is unchanged.
    let source = "- 列表项\n\n普通段落\n";
    let separated = layout(source);
    assert_eq!(separated.row(2).list_depth, 0);
    assert_eq!(separated.row(2).content_x, PADDING_X);
}

#[test]
fn lazy_quote_continuations_without_markers_use_the_text_column() {
    // CommonMark folds a column-zero line after a quote into that quote as
    // a lazy continuation. It has no `>` marker, so it must not render
    // with quote bars, tint or indentation.
    let source = "> 引用\n普通文本\n";
    let lazy = layout(source);
    assert_eq!(lazy.row(0).kind, RowKind::BlockQuote);
    assert_eq!(lazy.row(0).quote_depth, 1);
    assert_eq!(lazy.row(1).quote_depth, 0);
    assert_eq!(lazy.row(1).content_x, PADDING_X);
    assert!(lazy.row(1).quote_bar_positions().is_empty());

    // The marker does not need a following space.
    let tight = layout(">引用\n普通文本\n");
    assert_eq!(tight.row(0).quote_depth, 1);
    assert_eq!(tight.row(1).quote_depth, 0);
    assert_eq!(tight.row(1).content_x, PADDING_X);

    // A nested quote continuation with one explicit marker renders one
    // level instead of inheriting the parser's nested depth.
    let source = "> > 嵌套\n> 引用\n";
    let nested = layout(source);
    assert_eq!(nested.row(0).quote_depth, 2);
    assert_eq!(nested.row(1).quote_depth, 1);
    assert_eq!(nested.row(1).content_x, PADDING_X + QUOTE_INDENT);

    // Marked continuation lines and code blocks inside a quote keep their
    // full depth.
    let source = "> 引用\n> 续行\n>\n> ```\n> code\n> ```\n";
    let continued = layout(source);
    for row in continued.rows.iter_range(0..6) {
        assert_eq!(row.quote_depth, 1, "{:?}", row.text);
    }

    // A quote nested in a list still drops the quote indent for a lazy
    // plain line while keeping the item's explicit list indent.
    let source = "- 列表项\n  > 引用\n  普通文本\n";
    let listed = layout(source);
    assert_eq!(listed.row(2).quote_depth, 0);
    assert_eq!(listed.row(2).list_depth, 1);
    assert_eq!(listed.row(2).content_x, PADDING_X + LIST_INDENT);
}

#[test]
fn nested_lists_and_indented_child_blocks_keep_their_list_depth() {
    let source = "- 列表项\n  - 嵌套\n    - 更深\n";
    let nested = layout(source);
    assert_eq!(nested.row(0).list_depth, 1);
    assert_eq!(nested.row(1).list_depth, 2);
    assert_eq!(nested.row(1).content_x, PADDING_X + 2.0 * LIST_INDENT);
    assert_eq!(nested.row(2).list_depth, 3);
    assert_eq!(nested.row(2).content_x, PADDING_X + 3.0 * LIST_INDENT);

    // A quote/code block indented under the item keeps the item indent.
    let source = "- 列表项\n  > 引用\n  ```\n  code\n  ```\n";
    let with_children = layout(source);
    assert_eq!(with_children.row(1).kind, RowKind::BlockQuote);
    assert_eq!(with_children.row(1).list_depth, 1);
    assert_eq!(with_children.row(1).quote_depth, 1);
    assert_eq!(
        with_children.row(1).content_x,
        PADDING_X + QUOTE_INDENT + LIST_INDENT
    );
    for row in with_children.rows.iter_range(2..5) {
        assert_eq!(row.kind, RowKind::CodeBlock);
        assert_eq!(row.list_depth, 1);
        assert_eq!(row.content_x, PADDING_X + CODE_INDENT + LIST_INDENT);
    }

    // Whitespace after the quote marker still counts as item indentation.
    let source = "> - 列表项\n>   续行\n";
    let continued = layout(source);
    assert_eq!(continued.row(1).list_depth, 1);
    assert_eq!(continued.row(1).quote_depth, 1);
    assert_eq!(
        continued.row(1).content_x,
        PADDING_X + QUOTE_INDENT + LIST_INDENT
    );
}

#[test]
fn active_block_prefix_is_inline_and_shifts_only_the_active_line() {
    let source = "# 标题

- 列表项

> 引用

> ## 引用标题
";
    let layout = layout(source);
    for text in ["# 标题", "- 列表项", "> 引用", "> ## 引用标题"] {
        let row = layout
            .rows
            .iter()
            .find(|row| row.text == text)
            .unwrap_or_else(|| panic!("missing row {text:?}"));
        let visible = visible_markers_for_caret(&row, 0);
        let content_start = row
            .spans
            .iter()
            .find(|span| !span.marker)
            .map_or(0, |span| span.range.start);
        // The revealed prefix starts on the plain-text column (PADDING_X),
        // matching Source mode; the following text keeps the source
        // indentation. Hiding the prefix restores the rich-text indent.
        let text_start = row.visible_text_start(&visible, 0);
        assert!(
            (text_start - PADDING_X).abs() < 0.01,
            "{text:?} prefix must start on the plain-text column"
        );
        assert!(
            (row.x_at_local_visible(0, &visible) - text_start).abs() < 0.01,
            "{text:?} first visible span must start at the plain-text column"
        );
        let with_prefix = row.x_at_local_visible(content_start, &visible);
        let without_prefix = row.x_at_local_visible(content_start, &[]);
        assert!(
            with_prefix > text_start + 0.01,
            "{text:?} text after the prefix must move right from the plain-text column"
        );
        assert!(
            (without_prefix - row.content_x).abs() < 0.01,
            "{text:?} hidden prefix must keep the rich text at content_x"
        );
        assert_eq!(
            row.local_at_visible_x(text_start, &visible),
            0,
            "{text:?} click on the prefix start maps to local 0"
        );
        if !matches!(row.kind, RowKind::Heading(_)) {
            assert!(
                text_start < row.content_x - 0.01,
                "{text:?} list/quote source start is left of the rich indent"
            );
        }

        // Any caret position on the active row keeps the block prefix
        // visible; the text follows the same source column.
        let content_visible = visible_markers_for_caret(&row, content_start);
        assert!(
            content_visible
                .iter()
                .any(|range| range.start == 0 && range.end >= content_start),
            "{text:?} must keep its prefix visible from the content caret"
        );
        assert!(
            row.x_at_local_visible(content_start, &content_visible) > text_start + 0.01,
            "{text:?} content caret keeps the source prefix inline"
        );
    }
}

#[test]
fn block_prefixes_stay_on_the_active_row_and_inline_styles_follow_the_caret() {
    let source = "# 标题 **粗体** 文本";
    let layout = layout(source);
    let row = layout.row(0);
    assert!(
        visible_markers_for_caret(&row, 0)
            .iter()
            .any(|range| range.start == 0)
    );
    let middle = source.find('题').unwrap();
    let visible = visible_markers_for_caret(&row, middle);
    assert!(visible.iter().any(|range| range.start == 0));
    assert_eq!(visible.len(), 1);

    let bold = source.find('粗').unwrap();
    let visible = visible_markers_for_caret(&row, bold);
    assert!(visible.iter().any(|range| range.end == bold));
    assert!(
        visible
            .iter()
            .any(|range| range.start == bold + "粗体".len())
    );
    assert!(visible.iter().any(|range| range.start == 0));

    let task = "- [ ] todo";
    let task_layout = WysiwygLayout::build(task, &markdown::parse(task));
    let task_row = task_layout.row(0);
    assert!(
        visible_markers_for_caret(&task_row, 0)
            .iter()
            .any(|range| range.start == 0)
    );
    let task_content = task.find("todo").unwrap();
    assert!(
        visible_markers_for_caret(&task_row, task_content).is_empty(),
        "task rows keep the checkbox; the raw `- [ ] ` stays near the marker"
    );
    assert!(
        visible_markers_for_caret(&task_row, 0)
            .iter()
            .any(|range| range.start == 0),
        "the task prefix is visible when the caret reaches the marker"
    );

    let strike = "~~删除线~~、后续";
    let strike_layout = WysiwygLayout::build(strike, &markdown::parse(strike));
    let strike_row = strike_layout.row(0);
    let strike_end = strike.find('、').unwrap();
    for caret in [0, 1, 2, 5, strike_end - 1, strike_end] {
        let visible = visible_markers_for_caret(&strike_row, caret);
        assert!(
            visible.iter().any(|range| range.start == 0),
            "opening marker for caret {caret}: {visible:?}"
        );
        assert!(
            visible.iter().any(|range| range.end == strike_end),
            "closing marker for caret {caret}: {visible:?}"
        );
    }
}

#[test]
fn nested_inline_styles_reveal_balanced_marker_pairs() {
    // The outer strikethrough wraps an inline code span plus trailing prose.
    // A caret in the outer prose must reveal both `~~` without exposing the
    // inner backticks; a caret inside the code span reveals both pairs.
    let source = "~~`#` 删除线~~";
    let built = layout(source);
    let row = built.row(0);
    let outer = source.find("删除线").unwrap() + "删除线".len();
    let outer_visible = visible_markers_for_caret(&row, outer);
    assert_eq!(
        visible_selection_marker_text(&row, &outer_visible),
        "~~~~",
        "outer strike caret shows both ~~ only: {outer_visible:?}"
    );
    assert!(outer_visible.contains(&(0..2)));
    assert!(outer_visible.contains(&(15..17)));
    assert!(!outer_visible.iter().any(|range| {
        row.text
            .get(range.clone())
            .is_some_and(|text| text.contains('`'))
    }));

    let inner = source.find('#').unwrap();
    let inner_visible = visible_markers_for_caret(&row, inner);
    assert_eq!(
        visible_selection_marker_text(&row, &inner_visible),
        "~~``~~",
        "inner code caret shows both ~~ and both backticks: {inner_visible:?}"
    );
    assert!(inner_visible.contains(&(0..2)));
    assert!(inner_visible.contains(&(2..3)));
    assert!(inner_visible.contains(&(4..5)));
    assert!(inner_visible.contains(&(15..17)));

    let selected = source.find("删除线").unwrap()..source.len() - 2;
    let selected_visible = visible_markers_for_selection(&row, selected);
    assert_eq!(
        visible_selection_marker_text(&row, &selected_visible),
        "~~~~",
        "selecting outer prose keeps both ~~ balanced: {selected_visible:?}"
    );

    // Nested bold inside strikethrough: adjacent marker runs split so the
    // outer-only run does not expose an unmatched `**` opener.
    let nested = "~~**粗体** 后续~~";
    let nested_layout = layout(nested);
    let nested_row = nested_layout.row(0);
    let tail = nested.find("后续").unwrap() + "后续".len();
    let tail_visible = visible_markers_for_caret(&nested_row, tail);
    assert_eq!(
        visible_selection_marker_text(&nested_row, &tail_visible),
        "~~~~",
        "outer strike tail keeps bold markers hidden: {tail_visible:?}"
    );
    assert!(tail_visible.contains(&(0..2)));
    assert!(tail_visible.contains(&(19..21)));
    let bold = nested.find("粗体").unwrap();
    let bold_visible = visible_markers_for_caret(&nested_row, bold);
    assert_eq!(
        visible_selection_marker_text(&nested_row, &bold_visible),
        "~~****~~",
        "bold inside strike reveals both complete pairs: {bold_visible:?}"
    );

    // A link inside strikethrough keeps the outer pair balanced when the
    // caret is in the trailing strikethrough text.
    let linked = "~~[链接](https://example.com) 后续~~";
    let linked_layout = layout(linked);
    let linked_row = linked_layout.row(0);
    let linked_tail = linked.find("后续").unwrap();
    let linked_visible = visible_markers_for_caret(&linked_row, linked_tail);
    assert_eq!(
        visible_selection_marker_text(&linked_row, &linked_visible),
        "~~~~",
        "outer strike caret shows both ~~ without link brackets: {linked_visible:?}"
    );
    assert!(linked_visible.contains(&(0..2)));
    assert!(linked_visible.contains(&(linked.len() - 2..linked.len())));
}

#[test]
fn other_nested_inline_constructs_keep_marker_pairs_balanced() {
    // Single-tilde GFM strikethrough is a valid pair too.
    let single_tilde = "~strike~";
    let single_layout = layout(single_tilde);
    let single_row = single_layout.row(0);
    let single_visible = visible_markers_for_caret(&single_row, single_tilde.find("ik").unwrap());
    assert_eq!(
        visible_selection_marker_text(&single_row, &single_visible),
        "~~",
        "single-tilde strike reveals both delimiters: {single_visible:?}"
    );
    assert!(single_visible.contains(&(0..1)));
    assert!(single_visible.contains(&(7..8)));

    // Adjacent emphasis runs share a same-character delimiter gap
    // (`**bold***italic*`): each run must reveal only its own pair.
    let adjacent = "**bold***italic*";
    let adjacent_layout = layout(adjacent);
    let adjacent_row = adjacent_layout.row(0);
    let bold_visible = visible_markers_for_caret(&adjacent_row, adjacent.find("ol").unwrap());
    assert_eq!(
        visible_selection_marker_text(&adjacent_row, &bold_visible),
        "****",
        "bold run shows its own pair only: {bold_visible:?}"
    );
    assert!(bold_visible.contains(&(0..2)));
    assert!(bold_visible.contains(&(6..8)));
    let italic_visible = visible_markers_for_caret(&adjacent_row, adjacent.find("ta").unwrap());
    assert_eq!(
        visible_selection_marker_text(&adjacent_row, &italic_visible),
        "**",
        "italic run shows its own pair only: {italic_visible:?}"
    );
    assert!(italic_visible.contains(&(8..9)));
    assert!(italic_visible.contains(&(15..16)));

    let reverse = "*italic***bold**";
    let reverse_layout = layout(reverse);
    let reverse_row = reverse_layout.row(0);
    let reverse_bold_visible = visible_markers_for_caret(&reverse_row, reverse.find("ol").unwrap());
    assert_eq!(
        visible_selection_marker_text(&reverse_row, &reverse_bold_visible),
        "****",
        "bold after italic shows its own pair: {reverse_bold_visible:?}"
    );
    assert!(reverse_bold_visible.contains(&(8..10)));
    assert!(reverse_bold_visible.contains(&(14..16)));

    // A combined opening run whose inner/outer styles end at different
    // positions splits so the trailing style keeps both outer delimiters.
    for (source, single_expected) in [("***a** b*", "**"), ("***a* b**", "****")] {
        let combined_layout = layout(source);
        let row = combined_layout.row(0);
        let single_visible = visible_markers_for_caret(&row, source.find('b').unwrap());
        let markers = visible_selection_marker_text(&row, &single_visible);
        assert_eq!(
            markers, single_expected,
            "combined opener keeps the remaining style pair balanced for {source:?}: {single_visible:?}"
        );
        let all = visible_markers_for_caret(&row, source.find('a').unwrap());
        assert_eq!(
            visible_selection_marker_text(&row, &all),
            "******",
            "both styles reveal all markers when both are active: {all:?}"
        );
    }

    // Same-style nesting (different or repeated delimiters) reveals the whole
    // enclosing marker set instead of pairing an inner opener with an outer
    // closer and leaving an unmatched delimiter.
    for (source, expected) in [
        ("**a __b__ c**", "**____**"),
        ("*a _b_ c*", "*__*"),
        ("~~a ~b~ c~~", "~~~~~~"),
        ("~a ~~b~~ c~", "~~~~~~"),
    ] {
        let nested_layout = layout(source);
        let row = nested_layout.row(0);
        for needle in ["a", "b", "c"] {
            let caret = source.find(needle).unwrap();
            let visible = visible_markers_for_caret(&row, caret);
            assert_eq!(
                visible_selection_marker_text(&row, &visible),
                expected,
                "nested same-style markers stay balanced for {source:?} at {needle:?}: {visible:?}"
            );
        }
    }

    // Inline images and footnote citations are marker-rendered content that
    // still carries the enclosing style flags.
    let image = "**![alt](pic.png)**";
    let image_layout = layout(image);
    let image_row = image_layout.row(0);
    let image_active = visible_markers_for_caret(&image_row, image.find("alt").unwrap());
    assert_eq!(
        visible_selection_marker_text(&image_row, &image_active),
        image,
        "caret in styled image source reveals the complete line: {image_active:?}"
    );
    let image_marker = visible_markers_for_caret(&image_row, 0);
    assert_eq!(
        visible_selection_marker_text(&image_row, &image_marker),
        "****",
        "caret on an outer marker shows both outer delimiters: {image_marker:?}"
    );
    let image_selection = visible_markers_for_selection(&image_row, 3..6);
    assert_eq!(
        visible_selection_marker_text(&image_row, &image_selection),
        image,
        "selecting the image source keeps the outer pair: {image_selection:?}"
    );

    let footnote = "**[^1]**\n\n[^1]: note";
    let footnote_layout = layout(footnote);
    let footnote_row = footnote_layout.row(0);
    let citation = visible_markers_for_caret(&footnote_row, footnote.find("[^1]").unwrap());
    assert_eq!(
        visible_selection_marker_text(&footnote_row, &citation),
        "**[^1]**",
        "caret in a styled citation reveals its outer pair: {citation:?}"
    );
    let marker = visible_markers_for_caret(&footnote_row, 0);
    assert_eq!(
        visible_selection_marker_text(&footnote_row, &marker),
        "****",
        "caret on the outer marker of a styled citation shows both delimiters: {marker:?}"
    );
}

#[test]
fn block_prefix_split_keeps_inline_markers_local_to_their_run() {
    assert_eq!(block_prefix_end("- - *foo*"), 4);
    assert_eq!(block_prefix_end("- [ ] *foo*"), 6);
    assert_eq!(block_prefix_end("- ## *foo*"), 5);

    let source = "- *foo* bar";
    let list_layout = layout(source);
    let row = list_layout.row(0);
    assert_eq!(
        row.spans[0].range,
        0..2,
        "the list prefix must not absorb the following emphasis marker"
    );
    assert_eq!(row.spans[1].range, 2..3);
    let plain = source.find("bar").unwrap();
    assert_eq!(
        visible_markers_for_caret(&row, plain),
        vec![0..2],
        "plain text after the emphasis keeps only the list prefix"
    );
    let italic = source.find('f').unwrap();
    let visible = visible_markers_for_caret(&row, italic);
    assert!(visible.contains(&(0..2)));
    assert!(visible.contains(&(2..3)));
    assert!(visible.contains(&(6..7)));

    let bold = "- **foo** bar";
    let bold_layout = layout(bold);
    let bold_row = bold_layout.row(0);
    assert_eq!(bold_row.spans[0].range, 0..2);
    assert_eq!(
        visible_markers_for_caret(&bold_row, bold.find("bar").unwrap()),
        vec![0..2]
    );

    let nested = "- - *foo* bar";
    let nested_layout = layout(nested);
    let nested_row = nested_layout.row(0);
    assert_eq!(nested_row.spans[0].range, 0..4);
    assert_eq!(
        visible_markers_for_caret(&nested_row, nested.find("bar").unwrap()),
        vec![0..4],
        "nested list markers stay structural while the emphasis marker stays inline"
    );

    let task = "- [ ] *foo* bar";
    let task_layout = layout(task);
    let task_row = task_layout.row(0);
    assert_eq!(task_row.spans[0].range, 0..6);
    let task_italic = task.find('f').unwrap();
    let visible = visible_markers_for_caret(&task_row, task_italic);
    assert!(
        !visible.iter().any(|range| range.start == 0),
        "the raw task prefix stays hidden while the checkbox is shown: {visible:?}"
    );
    assert!(visible.contains(&(6..7)));
    assert!(visible.contains(&(10..11)));
    assert!(
        visible_markers_for_caret(&task_row, task.find("bar").unwrap()).is_empty(),
        "plain task text keeps the checkbox and hides the raw prefix"
    );
}

#[test]
fn leading_indentation_is_visible_content_not_a_marker() {
    // A paragraph line's leading indentation is ordinary text, not hidden
    // Markdown syntax: it occupies its source cells on every row state.
    let paragraph = "one\n    two\n";
    let paragraph_layout = layout(paragraph);
    let second = paragraph_layout.row(1);
    assert!(
        second.spans.iter().all(|span| !span.marker),
        "leading indentation must stay visible: {:?}",
        second.spans
    );
    assert_eq!(
        second.spans.len(),
        1,
        "indentation merges into the prose run"
    );
    assert_eq!(second.spans[0].range, 0..second.text.len());
    assert!(!second.is_marker_at(0));
    assert_eq!(second.display_columns_up_to(4, true), 4.0);
    assert!(second.x_at_local_visible(4, &[]) > second.content_x);

    // Container prefixes stay hidden markers; only the indentation after
    // the structural prefix (or the heading marker) becomes content.
    let quote_layout = layout("> one\n>     two\n");
    let quote = quote_layout.row(1);
    assert!(quote.is_marker_at(0), "the `> ` prefix stays a marker");
    assert!(!quote.is_marker_at(2), "indentation after `> ` is visible");
    assert!(
        quote
            .spans
            .iter()
            .any(|span| { span.marker && span.range == (0..2) })
    );
    assert!(
        quote
            .spans
            .iter()
            .any(|span| { !span.marker && span.range == (2..quote.text.len()) })
    );

    let heading_layout = layout("#     title\n");
    let heading = heading_layout.row(0);
    assert!(heading.is_marker_at(0));
    assert!(!heading.is_marker_at(2));
    assert!(
        heading
            .spans
            .iter()
            .any(|span| span.marker && span.range == (0..2))
    );
    assert!(
        heading
            .spans
            .iter()
            .any(|span| !span.marker && span.range == (2..heading.text.len()))
    );

    let task_layout = layout("- [ ]     task\n");
    let task = task_layout.row(0);
    assert!(task.is_marker_at(0));
    assert!(task.is_marker_at(5), "the task separator stays structural");
    assert!(
        !task.is_marker_at(6),
        "indentation after the task prefix is visible"
    );
    assert!(
        task.spans
            .iter()
            .any(|span| !span.marker && span.range == (6..task.text.len()))
    );

    let emphasis_layout = layout("one\n  *two*\n");
    let emphasis = emphasis_layout.row(1);
    assert!(!emphasis.is_marker_at(0));
    assert!(!emphasis.is_marker_at(1));
    assert!(emphasis.is_marker_at(2), "the emphasis marker stays hidden");

    // Adjacent nested prefixes keep their required space; only the
    // whitespace after the innermost prefix is content indentation.
    let nested_layout = layout("> -   item\n");
    let nested = nested_layout.row(0);
    assert!(nested.is_marker_at(0));
    assert!(nested.is_marker_at(3), "the list marker stays structural");
    assert!(
        !nested.is_marker_at(4),
        "indentation after `> - ` is visible"
    );

    // Spaces before a block quote are part of the quote's block prefix.
    let quoted_layout = layout("  > quote\n");
    let quoted = quoted_layout.row(0);
    assert!(quoted.is_marker_at(0));
    assert!(quoted.is_marker_at(1));
    assert!(!quoted.is_marker_at(4));
}

#[test]
fn leading_spaces_stay_ordinary_text_at_block_start_and_after_blank() {
    // Up to three leading spaces stay ordinary paragraph text.
    for (source, target) in [("   first\n", "first"), ("first\n\n   second\n", "second")] {
        let built = layout(source);
        let row = built
            .rows
            .iter()
            .find(|row| row.text.trim_start() == target)
            .expect("ordinary text row");
        assert_eq!(row.kind, RowKind::Paragraph, "{}", row.text);
        assert!(
            row.spans.iter().all(|span| !span.marker),
            "leading indentation and text must stay visible: {:?}",
            row.spans
        );
        assert_eq!(row.display_columns_up_to(3, true), 3.0);
        assert!(row.x_at_local_visible(3, &[]) > row.content_x + 2.0);
    }

    // Four or more leading spaces at a block start follow CommonMark and
    // render as an indented code block card. The four-space syntax indent
    // is hidden while extra content indentation stays visible.
    for (source, target) in [
        ("    first\n", "first"),
        ("first\n\n    second\n", "second"),
    ] {
        let built = layout(source);
        let row = built
            .rows
            .iter()
            .find(|row| row.text.trim_start() == target)
            .expect("indented code row");
        assert_eq!(row.kind, RowKind::CodeBlock, "{}", row.text);
        assert!(row.is_marker_at(0));
        assert!(!row.is_marker_at(4));
        assert!(
            row.spans
                .iter()
                .any(|span| !span.marker && span.code && span.range.start == 4),
            "the code content starts after the hidden four-space indent: {:?}",
            row.spans
        );
        assert!(
            (row.x_at_local_visible(4, &[]) - row.content_x).abs() < 0.01,
            "hidden syntax indentation must not shift the code content"
        );
    }

    // Seven spaces hide only the four-space syntax indent; the remaining
    // three spaces are code content, so `# 1` stays literal code.
    let indented = layout("       # 1\n       ABC\n");
    for (index, expected) in ["   # 1", "   ABC"].into_iter().enumerate() {
        let row = indented.row(index);
        assert_eq!(row.kind, RowKind::CodeBlock);
        assert!(row.is_marker_at(0));
        assert!(!row.is_marker_at(4));
        let code = row
            .spans
            .iter()
            .find(|span| !span.marker && span.code)
            .expect("code content span");
        assert_eq!(code.range, 4..row.text.len());
        assert_eq!(&row.text[code.range.clone()], expected);
        let active = visible_markers_for_caret(&row, row.text.len());
        assert!(
            active.iter().any(|range| range == &(0..4)),
            "the caret anywhere on the code row reveals the four-space syntax indent: {active:?}"
        );
    }

    // Fenced code blocks still render as code cards with their own kind,
    // including up to three leading spaces allowed before the fence. A
    // four-space indented line that happens to start with ``` is an
    // indented code block whose literal ``` stays visible as code content.
    let fenced = layout("```\n    code\n```\n");
    assert_eq!(fenced.row(0).kind, RowKind::CodeBlock);
    assert_eq!(fenced.row(1).kind, RowKind::CodeBlock);
    assert_eq!(fenced.row(2).kind, RowKind::CodeBlock);
    let spaced_fence = layout("   ```\ncode\n   ```\n");
    assert_eq!(spaced_fence.row(0).kind, RowKind::CodeBlock);
    let indented_fence = layout("    ```\n    code\n");
    assert_eq!(indented_fence.row(0).kind, RowKind::CodeBlock);
    assert!(indented_fence.row(0).is_marker_at(0));
    assert!(!indented_fence.row(0).is_marker_at(4));
    assert!(
        indented_fence
            .row(0)
            .spans
            .iter()
            .any(|span| !span.marker && span.code && span.range == (4..7)),
        "the backticks are literal indented-code content: {:?}",
        indented_fence.row(0).spans
    );
}

#[test]
fn list_continuation_indent_hides_and_heading_prefix_reveals() {
    let source = "- 123\n    # 1\n    ABC\n";
    let built = layout(source);
    let item = built.row(0);
    assert_eq!(item.kind, RowKind::List);
    assert_eq!(item.list_depth, 1);

    // The four spaces before `#` are the list container continuation
    // indent plus the heading's own indentation. Inactive rows hide all of
    // them together with `# ` so the heading text aligns with `123`.
    let heading = built.row(1);
    assert_eq!(heading.kind, RowKind::Heading(1));
    assert_eq!(heading.text, "    # 1");
    assert!(heading.is_marker_at(0));
    assert!(heading.is_marker_at(4));
    assert!(!heading.is_marker_at(6));
    assert!(
        (heading.x_at_local_visible(6, &[]) - item.x_at_local_visible(2, &[])).abs() < 0.01,
        "inactive heading text aligns with the list item text"
    );
    let heading_markers = visible_markers_for_caret(&heading, 7);
    assert!(
        heading_markers.iter().any(|range| range == &(0..4))
            && heading_markers.iter().any(|range| range == &(4..6)),
        "the caret anywhere on the heading row reveals its indent and `# `: {heading_markers:?}"
    );
    assert!(
        (heading.x_at_local_visible(0, &heading_markers) - heading.content_x).abs() < 0.01,
        "the revealed heading prefix starts at the continuation content column"
    );

    // All four continuation indentation spaces stay hidden on every row,
    // so `ABC` keeps the same left edge whether it is active or inactive.
    let body = built.row(2);
    assert_eq!(body.kind, RowKind::Paragraph);
    assert_eq!(body.text, "    ABC");
    assert!(body.is_marker_at(0));
    assert!(body.is_marker_at(2));
    assert!(!body.is_marker_at(4));
    let body_markers = visible_markers_for_caret(&body, 7);
    assert!(
        body_markers.iter().any(|range| range == &(0..4)),
        "the caret anywhere on the paragraph row reveals its indent: {body_markers:?}"
    );
    let boundary_markers = visible_markers_for_caret(&body, 4);
    assert!(
        boundary_markers.iter().any(|range| range == &(0..4)),
        "caret at the content boundary reveals the hidden indent for editing: {boundary_markers:?}"
    );
    let inactive_text = body.x_at_local_visible(4, &[]);
    assert!(
        (inactive_text - body.content_x).abs() < 0.01,
        "inactive paragraph text aligns with the list item text"
    );
    assert!(
        (inactive_text - heading.x_at_local_visible(6, &[])).abs() < 0.01,
        "heading and paragraph continuation text share the same left edge"
    );
    let active_text = body.x_at_local_visible(4, &body_markers);
    assert!(
        (active_text - (inactive_text + 4.0 * body.char_width())).abs() < 1.0,
        "the active row shows its four-space continuation indent: {active_text}"
    );
}

#[test]
fn list_continuation_heading_and_paragraph_share_line_start_x() {
    let source = "- 123\n    # 1\n    ABC\n";
    let built = layout(source);
    let heading = built.row(1);
    let body = built.row(2);
    let heading_markers = visible_markers_for_caret(&heading, 0);
    let body_markers = visible_markers_for_caret(&body, 0);
    assert!(
        heading_markers.iter().any(|range| range == &(0..4))
            && heading_markers.iter().any(|range| range == &(4..6)),
        "line start reveals the heading indent and marker: {heading_markers:?}"
    );
    assert!(
        body_markers.iter().any(|range| range == &(0..4)),
        "line start reveals the paragraph continuation indent: {body_markers:?}"
    );
    let heading_x = heading.x_at_local_visible(0, &heading_markers);
    let body_x = body.x_at_local_visible(0, &body_markers);
    assert!(
        (heading_x - body_x).abs() < 0.01,
        "heading line start {heading_x} and paragraph line start {body_x} must match"
    );
    assert!(
        (heading_x - heading.content_x).abs() < 0.01,
        "line start stays on the list content column"
    );
}

#[test]
fn list_continuation_prefix_applies_to_nested_lists_quotes_and_code() {
    let nested = layout("- a\n    - b\n");
    let nested_item = nested.row(1);
    assert_eq!(nested_item.kind, RowKind::List);
    assert_eq!(nested_item.list_depth, 2);
    assert!(nested_item.is_marker_at(0));
    assert!(!nested_item.is_marker_at(6));
    assert!(
        (nested_item.x_at_local_visible(6, &[]) - nested_item.content_x).abs() < 0.01,
        "the nested bullet row aligns with its own list level"
    );
    let nested_markers = visible_markers_for_caret(&nested_item, nested_item.text.len());
    assert!(
        nested_markers.iter().any(|range| range == &(0..6)),
        "caret row reveals the indented list marker: {nested_markers:?}"
    );

    let quoted = layout("> - 列表项\n>   续行\n");
    let quote_body = quoted.row(1);
    assert!(quote_body.is_marker_at(0));
    assert!(!quote_body.is_marker_at(4));
    assert!(
        visible_markers_for_caret(&quote_body, quote_body.text.len())
            .iter()
            .any(|range| range == &(0..4)),
        "the quote marker and list continuation indent hide/reveal together"
    );

    let code = layout("- 123\n    ```\n    code\n    ```\n");
    let code_body = code.row(2);
    assert_eq!(code_body.kind, RowKind::CodeBlock);
    assert!(code_body.is_marker_at(0));
    assert!(!code_body.is_marker_at(2));
    assert!(
        code_body
            .spans
            .iter()
            .any(|span| !span.marker && span.code && span.range == (2..8)),
        "code content keeps its extra indentation: {:?}",
        code_body.spans
    );
    assert!(
        (code_body.x_at_local_visible(2, &[]) - code_body.content_x).abs() < 0.01,
        "the required list indent no longer double-indents code"
    );
    let code_markers = visible_markers_for_caret(&code_body, code_body.text.len());
    assert!(
        code_markers.iter().any(|range| range == &(0..2)),
        "the caret row reveals the code row's leading marker: {code_markers:?}"
    );
    let active_code = code_body.x_at_local_visible(2, &code_markers);
    assert!(
        active_code > code_body.content_x + code_body.char_width(),
        "the revealed marker shifts the active code line right"
    );
}

#[test]
fn removing_list_marker_keeps_four_space_hash_line_as_paragraph() {
    let source = "123\n    # 1\n    ABC\n";
    let built = layout(source);
    let line = built.row(1);
    assert_eq!(line.kind, RowKind::Paragraph);
    assert_eq!(line.text, "    # 1");
    assert!(
        line.spans.iter().all(|span| !span.marker),
        "the indented `# 1` stays ordinary paragraph text: {:?}",
        line.spans
    );

    let mut incremental = layout("- 123\n    # 1\n    ABC\n");
    let edit = incremental
        .apply_local_edit(0..2, "")
        .expect("removing the list marker stays editable");
    assert_eq!(edit.byte_delta, -2);
    let line = incremental.row(1);
    assert_eq!(line.kind, RowKind::Paragraph);
    assert_eq!(line.text, "    # 1");
    assert!(line.spans.iter().all(|span| !span.marker));
}

#[test]
fn caret_touching_hidden_list_continuation_indent_reveals_it_for_backspace() {
    let source = "1. item\n   123\n       # 1\n       ABC\n";
    let mut built = layout(source);
    let hash = source.find('#').unwrap();
    let row_index = built.row_for_offset(hash);
    let row = built.row(row_index);
    let local = hash - row.source_start();
    assert_eq!(local, 7);
    let visible = visible_markers_for_caret(&row, local);
    assert!(
        visible.iter().any(|range| range == &(0..7)),
        "caret before `#` reveals the hidden indentation: {visible:?}"
    );
    assert!(
        visible_markers_for_caret(&row, row.text.len())
            .iter()
            .any(|range| range == &(0..7)),
        "caret anywhere on the row reveals the hidden indentation"
    );

    // The same applies before `A` on the following continuation line.
    let a = source.find('A').unwrap();
    let row_index = built.row_for_offset(a);
    let row = built.row(row_index);
    let local = a - row.source_start();
    assert_eq!(local, 7);
    assert!(
        visible_markers_for_caret(&row, local)
            .iter()
            .any(|range| range == &(0..7)),
        "caret before `A` reveals the hidden indentation"
    );

    let edit = built
        .apply_local_edit(hash - 1..hash, "")
        .expect("Backspace removes the last indentation space");
    assert_eq!(edit.byte_delta, -1);
    let row_index = built.row_for_offset(hash - 1);
    let row = built.row(row_index);
    assert_eq!(row.text, "      # 1");
    let visible = visible_markers_for_caret(&row, local - 1);
    assert!(
        visible.iter().any(|range| range == &(0..6)),
        "the revealed indentation follows the caret after Backspace: {visible:?}"
    );
}

#[test]
fn marker_reveal_follows_the_caret_across_adjacent_marker_groups() {
    // Leading indentation is normal content now, so a caret inside it does
    // not borrow the emphasis markers. At the left text boundary the caret
    // still reveals the emphasis marker group that touches it.
    let indented = "  *foo*";
    let indented_layout = layout(indented);
    let indented_row = indented_layout.row(0);
    assert!(!indented_row.is_marker_at(0));
    assert!(indented_row.is_marker_at(2));
    assert!(
        visible_markers_for_caret(&indented_row, 0).is_empty(),
        "indentation is plain content, not an inline marker"
    );
    let boundary = visible_markers_for_caret(&indented_row, 2);
    assert!(
        boundary.contains(&(2..3)) && boundary.contains(&(6..7)),
        "italic markers at the text boundary: {boundary:?}"
    );

    // The heading prefix owns the first span at the content boundary; the
    // inline marker immediately after it must still be revealed.
    let heading = "# *foo*";
    let heading_layout = layout(heading);
    let heading_row = heading_layout.row(0);
    let visible = visible_markers_for_caret(&heading_row, 2);
    assert!(visible.contains(&(0..2)), "heading prefix: {visible:?}");
    assert!(
        visible.contains(&(2..3)) && visible.contains(&(6..7)),
        "heading emphasis markers: {visible:?}"
    );

    // List content starts after `- `; the italic marker at that boundary
    // is local to the styled run, while the plain marker further left
    // stays structural.
    let list = "- *foo*";
    let list_layout = layout(list);
    let list_row = list_layout.row(0);
    let visible = visible_markers_for_caret(&list_row, 2);
    assert!(visible.contains(&(0..2)), "list prefix: {visible:?}");
    assert!(
        visible.contains(&(2..3)) && visible.contains(&(6..7)),
        "list emphasis markers: {visible:?}"
    );

    // Task content keeps the checkbox and hides `- [ ] `, but the inline
    // marker at the start of the task text is selected by the caret and
    // must be shown.
    let task = "- [ ] *foo*";
    let task_layout = layout(task);
    let task_row = task_layout.row(0);
    let visible = visible_markers_for_caret(&task_row, 6);
    assert!(
        !visible.iter().any(|range| range.start == 0),
        "raw task prefix stays hidden: {visible:?}"
    );
    assert!(
        visible.contains(&(6..7)) && visible.contains(&(10..11)),
        "task emphasis markers: {visible:?}"
    );
}

#[test]
fn hidden_markers_map_display_columns_back_to_source() {
    let source = "a **b** c";
    let layout = layout(source);
    let row = layout.row(0);
    let b = source.find('b').unwrap();
    assert!(row.is_marker_at(source.find('*').unwrap()));
    assert_eq!(row.display_columns_up_to(b, true), 2.0);
    assert_eq!(row.local_at_display_column(2.0, true), b);
    assert!(row.display_x_at_source(b, true) < row.x_at_source(b));
    let (x1, x2) = layout
        .selection_for_row_with_markers(0, &(b..b + 1), true)
        .unwrap();
    assert!((x2 - x1 - row.char_width()).abs() < 0.01);
}

#[test]
fn list_continuation_preserves_marker_indent_and_numbering() {
    assert_eq!(
        list_continuation("- item", "- item".len()).as_deref(),
        Some("\u{a}- ")
    );
    assert_eq!(
        list_continuation("  * item", "  * item".len()).as_deref(),
        Some("\u{a}  * ")
    );
    assert_eq!(
        list_continuation("1. item", "1. item".len()).as_deref(),
        Some("\u{a}2. ")
    );
    assert_eq!(
        list_continuation("1) item", "1) item".len()).as_deref(),
        Some("\u{a}2) ")
    );
    assert_eq!(
        list_continuation("- [x] done", "- [x] done".len()).as_deref(),
        Some("\u{a}- [ ] ")
    );
    assert_eq!(
        list_continuation("> - item", "> - item".len()).as_deref(),
        Some("\u{a}> - ")
    );
    assert_eq!(list_continuation("- abc", 4).as_deref(), Some("\u{a}- "));
    assert!(list_continuation("plain", 5).is_none());
    assert!(list_continuation("- ", 2).is_none());

    assert_eq!(list_prefix_removal("- item", 2), Some(0..2));
    assert_eq!(list_prefix_removal("- [ ] ", 6), Some(0..6));
    assert_eq!(list_prefix_removal("> - item", 4), Some(2..4));
    assert!(list_prefix_removal("- item", 0).is_none());
    assert!(list_prefix_removal("plain", 1).is_none());
}

#[test]
fn enter_on_a_completed_header_starts_a_table() {
    let source = "| a | b |";
    let edit = enter_edit(source, source.len()).expect("table header enter edit");
    assert_eq!(edit.range, source.len()..source.len());
    assert_eq!(edit.replacement, "\n| --- | --- |\n|  |  |");
    let edited = format!("{source}{}", edit.replacement);
    assert_eq!(edited, "| a | b |\n| --- | --- |\n|  |  |");
    assert_eq!(
        edit.cursor_after,
        edited.rfind("|  |  |").unwrap() + 2,
        "caret starts inside the first body cell"
    );
    let layout = layout(&edited);
    let header = layout.rows[0].table.as_ref().expect("parsed header grid");
    assert_eq!(header.cells().len(), 2);
    assert!(layout.row(2).table.is_some());

    let no_trailing_pipe = "| a | b";
    let edit = enter_edit(no_trailing_pipe, no_trailing_pipe.len()).expect("header edit");
    assert_eq!(edit.replacement, "\n| --- | --- |\n|  |  |");

    let escaped = r"| a \| b | c |";
    let edit = enter_edit(escaped, escaped.len()).expect("escaped pipe header edit");
    assert_eq!(edit.replacement, "\n| --- | --- |\n|  |  |");
}

#[test]
fn table_header_enter_keeps_quote_and_list_continuation_prefixes() {
    let quoted = "> | a | b";
    let edit = enter_edit(quoted, quoted.len()).expect("quoted header edit");
    assert_eq!(edit.replacement, "\n> | --- | --- |\n> |  |  |");
    let edited = format!("{quoted}{}", edit.replacement);
    let quoted_layout = layout(&edited);
    assert!(
        quoted_layout
            .rows
            .iter()
            .any(|row| row.table.is_some() && row.quote_depth == 1)
    );

    let listed = "- | a | b |";
    let edit = enter_edit(listed, listed.len()).expect("list header edit");
    assert_eq!(edit.replacement, "\n  | --- | --- |\n  |  |  |");
    let edited = format!("{listed}{}", edit.replacement);
    assert!(layout(&edited).rows.iter().any(|row| row.table.is_some()));

    let nested = "> - | a | b |";
    let edit = enter_edit(nested, nested.len()).expect("nested header edit");
    assert_eq!(edit.replacement, "\n>   | --- | --- |\n>   |  |  |");
    let edited = format!("{nested}{}", edit.replacement);
    assert!(layout(&edited).rows.iter().any(|row| row.table.is_some()));
}

#[test]
fn table_header_enter_requires_complete_header_text() {
    assert!(enter_edit("|", 1).is_none());
    assert!(enter_edit("| |", 3).is_none());
    assert!(enter_edit("plain | a |", "plain | a |".len()).is_none());
    assert!(
        enter_edit("| a |", 2).is_none(),
        "only the end of the header row starts a table"
    );
    assert!(
        enter_edit("    | a | b |", "    | a | b |".len()).is_none(),
        "four-space indentation remains a code block"
    );
}

#[test]
fn line_diff_is_minimal_and_grapheme_safe() {
    let (range, replacement) = line_diff("abc", "abXc").unwrap();
    assert_eq!(range, 2..2);
    assert_eq!(replacement, "X");

    let (range, replacement) = line_diff("abc", "ac").unwrap();
    assert_eq!(range, 1..2);
    assert_eq!(replacement, "");

    let (range, replacement) = line_diff("你好", "你😀好").unwrap();
    assert_eq!(range, 3..3);
    assert_eq!(replacement, "😀");
    assert!(line_diff("same", "same").is_none());
}

#[test]
fn visible_rows_are_bounded() {
    let source = (0..200)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    let layout = layout(&source);
    let visible = layout.visible_rows(100.0, 200.0);
    assert!(!visible.is_empty());
    assert!(visible.end - visible.start < 30);
}

#[test]
fn multiline_inline_formatting_wraps_each_non_empty_line() {
    let source = "first\n\n第二行\n";
    let selection = 0..source.trim_end().len();
    let edit = toggle_inline_style(source, selection, InlineStyle::Bold).unwrap();
    assert_eq!(edit.replacement, "**first**\n\n**第二行**");
    assert_eq!(edit.range, 0..source.trim_end().len());
}

#[test]
fn multiline_inline_formatting_preserves_leading_and_trailing_space() {
    let source = "  alpha  \n  beta\n";
    let selection = 0..source.trim_end().len();
    let edit = toggle_inline_style(source, selection, InlineStyle::Italic).unwrap();
    assert_eq!(edit.replacement, "  *alpha*  \n  *beta*");
}

#[test]
fn setext_underline_rows_are_tagged() {
    let layout = layout(
        "Title
=====

Sub
---
",
    );
    assert_eq!(layout.row(0).kind, RowKind::Heading(1));
    assert!(!layout.row(0).setext_underline);
    assert_eq!(layout.row(1).text, "=====");
    assert!(layout.row(1).setext_underline);
    assert_eq!(layout.row(3).kind, RowKind::Heading(2));
    assert!(layout.row(4).setext_underline);
}

#[test]
fn mixed_heading_selection_end_uses_rendered_span_widths() {
    let source = "## 带 **强调** 和 `代码` 的标题
";
    let layout = layout(source);
    let row = layout.row(0);
    let local = row.source_end() - row.source_start();
    let visible = visible_markers_for_caret(&row, local);
    // Each visible Slint Text span rounds up to whole pixels; the final
    // span contains a leading space and three CJK characters. The heading
    // prefix is inline and part of the visible x geometry.
    assert!((row.x_at_local_visible(3, &visible) - row.content_x).abs() > 0.01);
    assert!((row.x_at_local_visible(local, &visible) - 333.0).abs() < 0.01);
    assert_eq!(
        row.local_at_visible_x(row.x_at_local_visible(local, &visible), &visible),
        local
    );
}

#[test]
fn inline_formatting_includes_selected_block_prefixes() {
    fn apply(source: &str, edit: FormatEdit) -> String {
        let mut text = source.to_owned();
        text.replace_range(edit.range, &edit.replacement);
        text
    }

    let source = "## Title";
    let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Bold).unwrap();
    let formatted = apply(source, edit);
    assert_eq!(formatted, "**## Title**");
    let edit = toggle_inline_style(&formatted, 0..formatted.len(), InlineStyle::Bold).unwrap();
    assert_eq!(apply(&formatted, edit), source);

    // Content-only selections keep the structural prefix outside.
    let edit = toggle_inline_style(source, 3..source.len(), InlineStyle::Italic).unwrap();
    assert_eq!(apply(source, edit), "## *Title*");

    let source = "# Heading";
    let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Strikethrough).unwrap();
    assert_eq!(apply(source, edit), "~~# Heading~~");

    let source = "## Title\n- item";
    let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Italic).unwrap();
    assert_eq!(apply(source, edit), "*## Title*\n*- item*");
}

#[test]
fn inline_code_uses_a_longer_backtick_fence() {
    let source = "a `` b";
    let edit = toggle_inline_style(source, 2..6, InlineStyle::Code).unwrap();
    assert_eq!(edit.replacement, "``` `` b ```");

    let wrapped = "```a `` b```";
    assert_eq!(
        toggle_inline_style(wrapped, 0..wrapped.len(), InlineStyle::Code)
            .unwrap()
            .replacement,
        "a `` b"
    );
}

#[test]
fn inline_code_round_trips_content_that_starts_with_a_backtick() {
    let source = "`x";
    let edit = toggle_inline_style(source, 0..source.len(), InlineStyle::Code).unwrap();
    let mut formatted = source.to_owned();
    formatted.replace_range(edit.range.clone(), &edit.replacement);
    assert_eq!(formatted, "`` `x ``");
    let edit = toggle_inline_style(&formatted, 0..formatted.len(), InlineStyle::Code).unwrap();
    let mut restored = formatted.clone();
    restored.replace_range(edit.range, &edit.replacement);
    assert_eq!(restored, source);
}

#[test]
fn block_styles_toggle_lists_tasks_quotes_and_headings() {
    let source = "one\ntwo\n";
    let bullets = toggle_block_style(
        source,
        0..source.trim_end().len(),
        BlockStyle::UnorderedList,
    )
    .unwrap();
    assert_eq!(bullets.replacement, "- one\n- two");
    let numbered = toggle_block_style(
        &bullets.replacement,
        0..bullets.replacement.trim_end().len(),
        BlockStyle::OrderedList,
    )
    .unwrap();
    assert_eq!(numbered.replacement, "1. one\n2. two");
    let tasks = toggle_block_style(
        &numbered.replacement,
        0..numbered.replacement.trim_end().len(),
        BlockStyle::TaskList,
    )
    .unwrap();
    assert_eq!(tasks.replacement, "- [ ] one\n- [ ] two");
    let checked = toggle_block_style(
        &tasks.replacement,
        0..tasks.replacement.trim_end().len(),
        BlockStyle::TaskList,
    )
    .unwrap();
    assert_eq!(checked.replacement, "- [x] one\n- [x] two");
    let quoted = toggle_block_style(
        &checked.replacement,
        0..checked.replacement.trim_end().len(),
        BlockStyle::Quote,
    )
    .unwrap();
    assert_eq!(quoted.replacement, "> - [x] one\n> - [x] two");

    let heading = toggle_block_style("title\nnext", 0..10, BlockStyle::Heading(2)).unwrap();
    assert_eq!(heading.replacement, "## title\n## next");
    let unheading = toggle_block_style(
        &heading.replacement,
        0..heading.replacement.trim_end().len(),
        BlockStyle::Heading(2),
    )
    .unwrap();
    assert_eq!(unheading.replacement, "title\nnext");
}

#[test]
fn block_toggle_removes_existing_list_markers_and_preserves_indent() {
    let source = "  - one\n  - two\n";
    let edit = toggle_block_style(
        source,
        0..source.trim_end().len(),
        BlockStyle::UnorderedList,
    )
    .unwrap();
    assert_eq!(edit.replacement, "  one\n  two");
}

#[test]
fn block_commands_do_not_split_multibyte_characters() {
    let source = "普通中文，结束。";
    let edit = toggle_block_style(source, 0..source.len(), BlockStyle::UnorderedList).unwrap();
    assert_eq!(edit.replacement, "- 普通中文，结束。");
}

#[test]
fn code_fence_uses_a_fence_longer_than_content_and_toggles_off() {
    let source = "a ``` b\nc";
    let edit = toggle_block_style(source, 0..source.len(), BlockStyle::CodeFence).unwrap();
    assert!(edit.replacement.starts_with("````\n"));
    assert_eq!(
        toggle_block_style(
            &edit.replacement,
            0..edit.replacement.trim_end().len(),
            BlockStyle::CodeFence
        )
        .unwrap()
        .replacement,
        source
    );
}

#[test]
fn indentation_uses_four_spaces_and_outdents_up_to_four() {
    let source = "one\n  two\n";
    let edit = indent_selection(source, 0..source.trim_end().len(), false, 4).unwrap();
    assert_eq!(edit.replacement, "    one\n      two");
    let out = indent_selection(
        &edit.replacement,
        0..edit.replacement.trim_end().len(),
        true,
        4,
    )
    .unwrap();
    assert_eq!(out.replacement, source.trim_end());

    let inserted = indent_selection("abc", 1..1, false, 4).unwrap();
    assert_eq!(inserted.replacement, "    ");
    assert_eq!(inserted.cursor_after, 5);

    // A 2-space unit inserts/removes two spaces and remains reversible.
    let two = indent_selection("abc", 0..0, false, 2).unwrap();
    assert_eq!(two.replacement, "  ");
    assert_eq!(two.cursor_after, 2);
    let out_two = indent_selection("  abc", 0..0, true, 2).unwrap();
    assert_eq!(out_two.replacement, "abc");
}

fn wrapped(source: &str, width: f32) -> WysiwygLayout {
    WysiwygLayout::build_with_font_wrap(
        source,
        &markdown::parse(source),
        1.0,
        FontMetrics::default(),
        Some(width),
    )
}

fn source_layout(source: &str, width: Option<f32>) -> WysiwygLayout {
    WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), width)
}

/// Width in pixels that fits `columns` raw character cells after padding.
fn width_for_columns(columns: f32) -> f32 {
    PADDING_X * 2.0 + columns * 14.0 * FontMetrics::default().cell
}

fn visual_texts(row: &Row) -> Vec<&str> {
    row.visual_lines
        .iter()
        .map(|line| &row.text[line.start..line.end])
        .collect()
}

#[test]
fn soft_wrap_covers_every_byte_without_empty_lines() {
    let source = "one two three four five six seven eight nine";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(
        row.line_count() > 1,
        "expected wrapping: {:?}",
        row.visual_lines
    );
    assert_eq!(row.visual_lines[0].start, 0);
    assert_eq!(row.visual_lines.last().unwrap().end, source.len());
    for pair in row.visual_lines.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
        assert!(pair[0].start < pair[0].end);
    }
    assert!(row.visual_lines.iter().all(|line| line.start < line.end));
    assert!((row.height - row.line_height * row.line_count() as f32).abs() < 0.01);
}

#[test]
fn soft_wrap_prefers_word_boundaries_and_breaks_long_words() {
    let source = "alpha beta gamma delta";
    let layout = wrapped(source, width_for_columns(12.0));
    let row = layout.row(0);
    assert!(row.line_count() > 1);
    for line in row.visual_lines.iter().skip(1) {
        assert!(
            !row.text[line.start..].starts_with(' '),
            "line starts with space"
        );
    }

    let long = "abcdefghijklmnopqrstuvwxyz";
    let layout = wrapped(long, width_for_columns(5.0));
    let row = layout.row(0);
    assert!(row.line_count() >= 5);
    assert_eq!(row.visual_lines.last().unwrap().end, long.len());
}

#[test]
fn soft_wrap_breaks_cjk_without_splitting_graphemes() {
    let source = "中文换行测试内容继续延伸";
    let layout = wrapped(source, width_for_columns(6.0));
    let row = layout.row(0);
    assert!(row.line_count() > 1);
    for line in row.visual_lines.iter() {
        assert!(source.is_char_boundary(line.start));
        assert!(source.is_char_boundary(line.end));
    }
}

#[test]
fn soft_wrap_keeps_cjk_closing_punctuation_off_line_start() {
    let source = "测试。后续内容继续延伸";
    let layout = wrapped(source, width_for_columns(6.0));
    let row = layout.row(0);
    assert_eq!(
        visual_texts(&row),
        vec!["测试。", "后续内", "容继续", "延伸"]
    );
    for text in visual_texts(&row).into_iter().skip(1) {
        assert!(
            !text.chars().next().is_some_and(is_cjk_line_start_forbidden),
            "visual line starts with closing punctuation: {text:?}"
        );
    }

    let source = "中。」后续";
    let layout = wrapped(source, width_for_columns(4.0));
    let row = layout.row(0);
    assert_eq!(visual_texts(&row), vec!["中。」", "后续"]);
}

#[test]
fn soft_wrap_keeps_cjk_opening_punctuation_off_line_end() {
    let source = "中文（引用内容）后续";
    let layout = wrapped(source, width_for_columns(6.0));
    let row = layout.row(0);
    assert_eq!(visual_texts(&row), vec!["中文", "（引用", "内容）", "后续"]);
    for text in visual_texts(&row) {
        assert!(
            !text
                .chars()
                .next_back()
                .is_some_and(is_cjk_line_end_forbidden),
            "visual line ends with opening punctuation: {text:?}"
        );
    }
}

#[test]
fn soft_wrap_uses_rendered_width_and_reveals_the_link_on_the_active_row() {
    let source = "普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.com/docs)。";
    let mut layout = wrapped(source, width_for_columns(62.0));
    assert_eq!(visual_texts(&layout.row(0)), vec![source]);

    let caret = source.find("示例链接").unwrap() + 2;
    assert!(layout.set_active_caret(0, caret));
    assert_eq!(
        visual_texts(&layout.row(0)),
        vec![
            "普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.c",
            "om/docs)。",
        ]
    );

    assert!(layout.set_active_caret(0, source.len()));
    assert_eq!(visual_texts(&layout.row(0)), vec![source]);
}

fn visible_selection_marker_text(row: &Row, visible: &[Range<usize>]) -> String {
    row.spans
        .iter()
        .filter(|span| {
            span.marker
                && visible
                    .iter()
                    .any(|range| range.start <= span.range.start && range.end >= span.range.end)
        })
        .map(|span| row.text.get(span.range.clone()).unwrap_or_default())
        .collect()
}

#[test]
fn selection_reveals_markers_of_touched_constructs_only() {
    let source = "# 标题 **粗体** [链接](https://example.com) 结尾";
    let layout = layout(source);
    let row = layout.row(0);
    let reveal = |needle: &str| {
        let start = source.find(needle).unwrap();
        let visible = visible_markers_for_selection(&row, start..start + needle.len());
        visible_selection_marker_text(&row, &visible)
    };

    let heading = reveal("标题");
    assert!(
        heading.contains('#'),
        "heading prefix must show: {heading:?}"
    );
    assert!(
        !heading.contains("**"),
        "untouched bold must stay hidden: {heading:?}"
    );
    assert!(
        !heading.contains('['),
        "untouched link must stay hidden: {heading:?}"
    );

    let bold = reveal("粗体");
    assert!(bold.contains('#'), "row prefix must show: {bold:?}");
    assert_eq!(
        bold.matches("**").count(),
        2,
        "touched bold pair must show: {bold:?}"
    );
    assert!(
        !bold.contains('['),
        "untouched link must stay hidden: {bold:?}"
    );

    let link = reveal("链接");
    assert!(link.contains('#'), "row prefix must show: {link:?}");
    assert!(
        link.contains('[') && link.contains("](https://example.com)"),
        "full link source must show: {link:?}"
    );
    assert!(
        !link.contains("**"),
        "untouched bold must stay hidden: {link:?}"
    );

    let tail = reveal("结尾");
    assert!(tail.contains('#'), "row prefix must show: {tail:?}");
    assert!(
        !tail.contains("**") && !tail.contains('['),
        "tail must reveal no inline marker: {tail:?}"
    );

    assert!(visible_markers_for_selection(&row, 2..2).is_empty());
    assert!(visible_markers_for_selection(&row, 0..0).is_empty());
}

#[test]
fn selection_reveals_footnote_and_reference_definition_prefixes() {
    let source = "[ref]: https://example.com\n\n[^a]: note\n\nsee[^a]\n";
    let layout = layout(source);
    let reference = layout.row(0);
    let visible = visible_markers_for_selection(&reference, 1..4);
    let markers = visible_selection_marker_text(&reference, &visible);
    assert!(
        markers.contains("]: https://example.com"),
        "reference definition source must show: {markers:?}"
    );

    let definition = layout.row(2);
    let visible = visible_markers_for_selection(&definition, 8..12);
    let markers = visible_selection_marker_text(&definition, &visible);
    assert!(
        markers.contains("[^a]:"),
        "footnote definition prefix must show: {markers:?}"
    );

    let citation_row = layout.row(4);
    let citation = source.find("see[^a]").unwrap() + 3;
    let local = citation - citation_row.source_start();
    let visible = visible_markers_for_selection(&citation_row, local..local + 5);
    assert!(
        visible.iter().any(|range| citation_row
            .text
            .get(range.clone())
            .is_some_and(|text| text == "[^a]")),
        "selected footnote citation must reveal its source: {visible:?}"
    );
}

#[test]
fn selection_markers_rewrap_selected_rows_and_clear_when_collapsed() {
    let source =
        "plain\n\n[长链接文字](https://example.com/very/long/path/without/spaces)\n\n# 标题\n";
    let mut layout = wrapped(source, width_for_columns(20.0));
    assert_eq!(layout.row(2).line_count(), 1, "hidden link fits one line");
    let before_heading: String = {
        let row = layout.row(4);
        visual_texts(&row).concat()
    };
    let link_label = source.find("长链接文字").unwrap();

    assert!(layout.set_marker_selection(link_label..link_label + "长链接文字".len()));
    assert!(
        layout.row(2).line_count() > 1,
        "revealed link source must wrap"
    );
    let after_heading: String = {
        let row = layout.row(4);
        visual_texts(&row).concat()
    };
    assert_eq!(after_heading, before_heading);

    assert!(layout.rewrap(Some(width_for_columns(15.0))));
    let wrapped_with_selection: Vec<String> = {
        let row = layout.row(2);
        visual_texts(&row).into_iter().map(str::to_owned).collect()
    };
    assert!(
        wrapped_with_selection.concat() == source.lines().nth(2).expect("selected link row"),
        "rewrap must keep the selected row's revealed markers: {wrapped_with_selection:?}"
    );
    assert!(
        wrapped_with_selection
            .iter()
            .any(|line| line.contains("](htt")),
        "the URL source must stay visible and wrapped: {wrapped_with_selection:?}"
    );

    assert!(layout.set_marker_selection(0..0));
    assert_eq!(
        layout.row(2).line_count(),
        1,
        "collapsing the selection restores hidden-marker wrapping"
    );
}

#[test]
fn rewrap_preserves_the_active_rows_revealed_markers() {
    let source = "普通段落：**粗体**、*斜体*、~~删除线~~、`行内代码`、[示例链接](https://example.com/docs)。";
    let mut layout = wrapped(source, width_for_columns(62.0));
    let caret = source.find("示例链接").unwrap() + 2;
    assert!(layout.set_active_caret(0, caret));
    assert!(layout.rewrap(Some(width_for_columns(50.0))));
    let texts = visual_texts(&layout.rows[0]);
    assert!(texts.iter().any(|line| line.contains("[示例链接](https")));
    assert_eq!(texts.concat(), source);
    assert!(
        texts
            .iter()
            .all(|line| !line.contains("https://example.com/docs")),
        "the visible URL should wrap inside the active row: {texts:?}"
    );

    assert!(layout.rewrap(None));
    assert_eq!(visual_texts(&layout.row(0)), vec![source]);
}

#[test]
fn inactive_rows_ignore_hidden_inline_marker_widths() {
    let source = "前缀 **粗体** 后缀";
    let mut layout = wrapped(source, width_for_columns(15.0));
    assert_eq!(visual_texts(&layout.row(0)), vec![source]);

    let caret = source.find("粗体").unwrap() + 1;
    assert!(layout.set_active_caret(0, caret));
    assert!(
        layout.row(0).line_count() > 1,
        "revealed markers should reflow the active row: {:?}",
        visual_texts(&layout.row(0))
    );
}

#[test]
fn read_only_layout_keeps_active_markers_hidden() {
    let source = "# 标题 **粗体** 后续文本继续延伸\n\nplain";
    let mut layout = wrapped(source, width_for_columns(12.0));
    let hidden = layout.row(0).visual_lines.to_vec();
    let caret = source.find('标').unwrap();
    assert!(layout.set_active_caret(0, caret));
    assert_ne!(layout.row(0).visual_lines.to_vec(), hidden);

    assert!(layout.set_read_only(true));
    assert!(layout.is_read_only());
    assert_eq!(layout.active_caret(), None);
    assert_eq!(layout.row(0).visual_lines.to_vec(), hidden);

    // Clicking/caret moves in read-only mode never reveal markers again.
    assert!(!layout.set_active_caret(0, caret));
    assert_eq!(layout.active_caret(), None);
    assert_eq!(layout.row(0).visual_lines.to_vec(), hidden);

    // Leaving read-only restores the normal caret-driven reveal.
    assert!(!layout.set_read_only(false));
    assert!(!layout.is_read_only());
    assert!(layout.set_active_caret(0, caret));
    assert_ne!(layout.row(0).visual_lines.to_vec(), hidden);
}

#[test]
fn soft_wrap_breaks_an_overlong_link_without_losing_bytes() {
    let source = "[这是一个非常长的链接标签文本](https://example.com/a/very/long/path)";
    let layout = wrapped(source, width_for_columns(8.0));
    let row = layout.row(0);
    assert!(row.line_count() > 2);
    assert_eq!(row.visual_lines[0].start, 0);
    assert_eq!(row.visual_lines.last().unwrap().end, source.len());
    for pair in row.visual_lines.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
        assert!(pair[0].start < pair[0].end);
    }
}

#[test]
fn soft_wrap_keeps_ascii_words_and_hangs_an_unplaceable_closing_mark() {
    let source = "alpha beta.";
    let layout = wrapped(source, width_for_columns(6.0));
    let row = layout.row(0);
    assert_eq!(visual_texts(&row), vec!["alpha ", "beta."]);

    let source = "test 。next";
    let layout = wrapped(source, width_for_columns(6.0));
    let row = layout.row(0);
    assert_eq!(visual_texts(&row), vec!["test 。", "next"]);

    let source = "test 。 next";
    let layout = wrapped(source, width_for_columns(6.0));
    let row = layout.row(0);
    assert_eq!(visual_texts(&row), vec!["test 。 ", "next"]);
}

#[test]
fn source_soft_wrap_applies_the_same_cjk_prohibitions() {
    let source = "测试。后续";
    let layout = source_layout(source, Some(width_for_columns(6.0)));
    let row = layout.row(0);
    assert_eq!(visual_texts(&row), vec!["测试。", "后续"]);
}

#[test]
fn soft_wrap_code_breaks_anywhere_but_tables_do_not_wrap() {
    let code = "```\nlet value = some_really_long_identifier_name;\n```";
    let layout = wrapped(code, width_for_columns(8.0));
    let code_row = layout
        .rows
        .iter()
        .find(|row| row.text.contains("some_really"))
        .expect("code row");
    assert!(code_row.line_count() > 1);

    let table = "| a | b |\n| - | - |\n| 1 | 2 |";
    let layout = wrapped(table, width_for_columns(4.0));
    assert!(
        layout
            .rows
            .iter()
            .filter(|row| row.kind == RowKind::Table)
            .all(|row| row.line_count() == 1)
    );
}

#[test]
fn wrapped_caret_and_hit_test_round_trip() {
    let source = "one two three four five six";
    let layout = wrapped(source, width_for_columns(10.0));
    for (offset, _) in source.char_indices() {
        let position = layout.caret_position(offset).unwrap();
        let info = layout.row(position.row);
        let visual = info.visual_line(position.line);
        let local = offset - info.source_start();
        assert!(local >= visual.start && local <= visual.end);
        let visible: Vec<Range<usize>> = Vec::new();
        let x = info.x_at_local_in_line_visible(local, position.line, &visible);
        let hit = layout.offset_for_line_visible_x(position.row, position.line, x, &visible);
        assert_eq!(hit, offset, "offset {offset}");
    }
}

#[test]
fn up_and_down_cross_visual_lines_and_home_end_stay_logical() {
    let source = "one two three four five six seven eight";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() > 2);
    let first = 0;
    let second = row.visual_lines[1].start;
    let third = row.visual_lines[2].start;
    assert_eq!(layout.move_caret(source, first, CaretMotion::Down), second);
    assert_eq!(layout.move_caret(source, second, CaretMotion::Down), third);
    assert_eq!(layout.move_caret(source, third, CaretMotion::Up), second);
    assert_eq!(layout.move_caret(source, third, CaretMotion::LineStart), 0);
    assert_eq!(
        layout.move_caret(source, first, CaretMotion::LineEnd),
        source.len()
    );
}

#[test]
fn active_wrapped_list_continuation_aligns_with_the_text_after_its_prefix() {
    let source = "- one two three four five six seven eight nine ten";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() > 1, "expected a wrapped list item");
    // The prefix is revealed for the whole active list item.
    let visible = visible_markers_for_caret(&row, 0);
    let prefix = row.spans.first().expect("list prefix");
    assert!(prefix.marker && prefix.range.start == 0);
    let text_start = row
        .spans
        .iter()
        .find(|span| !span.marker)
        .expect("list text")
        .range
        .start;

    // The first line starts at the plain-text column with the prefix in
    // front of the text; continuation lines start where that text starts.
    let first_text_x = row.x_at_local_in_line_visible(text_start, 0, &visible);
    let second = row.visual_line(1);
    let second_text_x = row.x_at_local_in_line_visible(second.start, 1, &visible);
    assert!(
        (first_text_x - second_text_x).abs() < 0.01,
        "wrapped continuation {second_text_x} must align with the first text {first_text_x}"
    );
    assert!(second_text_x > row.visible_text_start(&visible, 0));

    // Without the revealed prefix both visual lines keep the rich indent.
    for line in 0..row.line_count() {
        assert!((row.visible_text_start(&[], line) - row.content_x).abs() < 0.01);
    }
}

#[test]
fn up_down_across_wrapped_list_lines_preserves_horizontal_position() {
    let source = "- one two three four five six seven eight nine ten";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() > 1, "expected a wrapped list item");
    let offset = row.source_start() + row.visual_line(1).start;

    let up = layout.move_caret(source, offset, CaretMotion::Up);
    assert!(up < offset);
    let up_line = row.line_for_local(up - row.source_start());
    assert_eq!(up_line, 0);
    let down_markers = visible_markers_for_caret(&row, offset - row.source_start());
    let up_markers = visible_markers_for_caret(&row, up - row.source_start());
    let x_down = row.x_at_local_in_line_visible(offset - row.source_start(), 1, &down_markers);
    let x_up = row.x_at_local_in_line_visible(up - row.source_start(), 0, &up_markers);
    assert!(
        (x_up - x_down).abs() < row.char_width(),
        "vertical movement must not jump by the whole prefix: {x_up} vs {x_down}"
    );
    assert_eq!(layout.move_caret(source, up, CaretMotion::Down), offset);
}

#[test]
fn selection_geometry_is_split_per_visual_line() {
    let source = "one two three four five six seven";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() > 2);
    let segments = layout.selection_segments_for_row_visible(0, &(0..source.len()), &[]);
    assert_eq!(segments.len(), row.line_count());
    for segment in &segments {
        assert!(segment.x2 > segment.x1);
        assert!(segment.line < row.line_count());
    }
    assert_eq!(
        layout.selection_visual_range(&(0..source.len())),
        Some(0..=row.line_count() - 1)
    );
}

#[test]
fn content_y_anchor_maps_to_visual_lines_and_survives_rewrap() {
    let source =
        "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen";
    let mut layout = wrapped(source, width_for_columns(10.0));
    let count = layout.visual_line_count();
    assert!(count >= 3);
    for (row, info) in layout.rows.iter().enumerate() {
        for line in 0..info.line_count() {
            let visual = info.visual_start() + line;
            let top = layout.visual_top(row, line);
            let y = top + info.line_height * 0.5;
            assert_eq!(
                layout.visual_at_content_y(y),
                Some((row, line)),
                "visual {visual}"
            );
        }
    }

    // Capture the source line at a mid-document viewport top, rewrap, and
    // map the same source offset back to a new visual line.
    let top = layout.total_height * 0.5;
    let (row, line) = layout.visual_at_content_y(top).unwrap();
    let info = layout.row(row);
    let visual_line = info.visual_line(line);
    let within = top - layout.visual_top(row, line);
    assert!(within >= 0.0 && within <= info.line_height);

    assert!(layout.rewrap(Some(width_for_columns(7.0))));
    let info = layout.row(row);
    let new_line = info.line_for_local(visual_line.start.min(info.text.len()));
    let target = layout.visual_top(row, new_line) + within.min(info.line_height);
    assert!(target.is_finite() && target >= 0.0);
    let (hit_row, _) = layout.visual_at_content_y(target + 0.1).unwrap();
    assert_eq!(hit_row, row);
}

#[test]
fn viewport_offsets_map_to_visual_lines_after_the_pressed_row_is_gone() {
    let source = "one two three four five six seven eight nine ten eleven twelve\n\nsecond paragraph continues after the first visual block\n";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() >= 3);
    let line_height = row.line_height;

    // The first visual line is partly scrolled above the viewport: a
    // pointer at the very top still belongs to that line.
    assert_eq!(
        layout.visual_at_viewport_y(1, line_height * 0.5, 0.0),
        Some(1)
    );
    // Half a line below the viewport top selects the next visual line.
    assert_eq!(
        layout.visual_at_viewport_y(1, line_height * 0.5, line_height),
        Some(2)
    );
    // A pointer above the viewport or a tail-row viewport top clamps into
    // the document instead of inventing a row.
    assert_eq!(layout.visual_at_viewport_y(1, 0.0, -line_height), Some(1));
    assert_eq!(
        layout.visual_at_viewport_y(layout.visual_line_count() + 4, 0.0, line_height),
        Some(layout.visual_line_count())
    );
    assert_eq!(
        layout.visual_at_viewport_y(0, 0.0, layout.total_height + 100.0),
        Some(layout.visual_line_count())
    );
}

#[test]
fn drag_offsets_cross_visual_lines_in_both_directions() {
    let source = "one two three four five six seven eight nine ten eleven twelve\n\nsecond paragraph continues after the first visual block\n";
    let layout = wrapped(source, width_for_columns(10.0));
    let row = layout.row(0);
    assert!(row.line_count() >= 3);
    assert_eq!(layout.visual_for_drag(0, 0.0), 0);
    assert_eq!(layout.visual_for_drag(0, row.line_height * 1.5), 1);
    assert_eq!(layout.visual_for_drag(0, row.line_height * 2.5), 2);
    assert_eq!(layout.visual_for_drag(2, -1.0), 1);
    // A press on a later source row still maps to the real visual-line
    // sequence instead of the ListView's average-height virtual space.
    let later = layout.rows.len() - 1;
    let later_visual = layout.row(later).visual_start();
    assert_eq!(layout.visual_for_drag(later_visual, 0.0), later_visual);
    assert_eq!(
        layout.visual_for_drag(0, layout.total_height + 100.0),
        layout.visual_line_count() - 1
    );
}

#[test]
fn drag_offsets_use_real_visual_heights_for_mixed_rows() {
    let source = "# Heading\n\nbody one two three four five six seven eight\n\n```\ncode\n```\n";
    let layout = wrapped(source, width_for_columns(10.0));
    // Press on any visual line: half a line height stays on it, and the
    // line's bottom belongs to the next visual line, regardless of the
    // heading/body/code row heights mixed around it.
    for (row, info) in layout.rows.iter().enumerate() {
        for line in 0..info.line_count() {
            let visual = info.visual_start() + line;
            assert_eq!(
                layout.visual_for_drag(visual, info.line_height * 0.5),
                visual,
                "row {row} line {line}"
            );
            if visual + 1 < layout.visual_line_count() {
                assert_eq!(
                    layout.visual_for_drag(visual, info.line_height),
                    visual + 1,
                    "row {row} line {line} bottom"
                );
            }
        }
    }
}

#[test]
fn active_row_rewraps_when_markers_are_revealed_and_restores_when_inactive() {
    let source = "# 标题 **粗体** 后续文本继续延伸

plain";
    let mut layout = wrapped(source, width_for_columns(12.0));
    let before = layout.row(0).visual_lines.to_vec();
    let caret = source.find('标').unwrap();
    assert!(layout.set_active_caret(0, caret));
    assert_ne!(layout.row(0).visual_lines.to_vec(), before);
    let visible = visible_markers_for_caret(&layout.row(0), caret);
    assert!(!visible.is_empty());
    for line in 0..layout.row(0).line_count() {
        let _ = layout
            .row(0)
            .x_at_local_in_line_visible(caret, line, &visible);
    }

    assert!(layout.set_active_caret(2, 0));
    assert_eq!(layout.row(0).visual_lines.to_vec(), before);
}

#[test]
fn rewrap_updates_geometry_without_reparsing_and_is_reversible() {
    let source = "one two three four five six seven eight nine ten";
    let mut layout = layout(source);
    let unwrapped_height = layout.total_height;
    assert_eq!(layout.row(0).line_count(), 1);
    assert!(layout.rewrap(Some(width_for_columns(10.0))));
    assert!(layout.row(0).line_count() > 1);
    assert!(layout.total_height > unwrapped_height);
    assert_eq!(layout.visual_line_count(), layout.row(0).line_count());
    assert!(!layout.rewrap(Some(width_for_columns(10.0))));
    assert!(layout.rewrap(None));
    assert_eq!(layout.row(0).line_count(), 1);
    assert!((layout.total_height - unwrapped_height).abs() < 0.01);
    assert_eq!(layout.visual_line_count(), layout.row_count());
}

fn normalized_spans(spans: &[StyleSpan]) -> Vec<StyleSpan> {
    let mut out: Vec<StyleSpan> = Vec::new();
    for span in spans {
        if let Some(last) = out.last_mut()
            && last.range.end == span.range.start
            && last.same_style(span)
        {
            last.range.end = span.range.end;
        } else {
            out.push(span.clone());
        }
    }
    out
}

fn assert_layout_matches(left: &WysiwygLayout, right: &WysiwygLayout) {
    assert_eq!(left.rows.len(), right.rows.len());
    assert_eq!(left.source_len, right.source_len);
    assert!(
        (left.total_height - right.total_height).abs() < 0.01,
        "total height: {} vs {}",
        left.total_height,
        right.total_height
    );
    assert!(
        (left.content_width - right.content_width).abs() < 0.01,
        "content width: {} vs {}",
        left.content_width,
        right.content_width
    );
    for (index, (left, right)) in left.rows.iter().zip(&right.rows).enumerate() {
        assert_eq!(left.text, right.text, "row {index} text");
        assert_eq!(
            left.source_start(),
            right.source_start(),
            "row {index} start"
        );
        assert_eq!(left.source_end(), right.source_end(), "row {index} end");
        assert_eq!(left.kind, right.kind, "row {index} kind");
        assert_eq!(left.level, right.level, "row {index} level");
        assert_eq!(
            left.code_highlight(),
            right.code_highlight(),
            "row {index} code highlight"
        );
        assert_eq!(
            left.code_content_start(),
            right.code_content_start(),
            "row {index} code content start"
        );
        assert_eq!(left.quote_depth, right.quote_depth, "row {index} quote");
        assert_eq!(left.list_depth, right.list_depth, "row {index} list");
        assert_eq!(left.readonly, right.readonly, "row {index} readonly");
        match (&left.table, &right.table) {
            (None, None) => {}
            (Some(left), Some(right)) => {
                assert_eq!(left.row, right.row, "row {index} table row");
                assert_eq!(
                    left.table_index, right.table_index,
                    "row {index} table index"
                );
                assert_eq!(left.grid, right.grid, "row {index} table grid");
                assert_eq!(left.widths, right.widths, "row {index} table widths");
                assert!(
                    (left.total_width - right.total_width).abs() < 0.01,
                    "row {index} table total width"
                );
            }
            _ => panic!("row {index} table metadata differs"),
        }
        assert_eq!(
            left.table_after, right.table_after,
            "row {index} table after"
        );
        assert_eq!(
            left.table_add_row, right.table_add_row,
            "row {index} table add row"
        );
        assert_eq!(left.raw_columns, right.raw_columns, "row {index} columns");
        assert_eq!(
            left.visual_start(),
            right.visual_start(),
            "row {index} visual"
        );
        assert_eq!(left.visual_lines, right.visual_lines, "row {index} lines");
        assert_eq!(
            normalized_spans(&left.spans),
            normalized_spans(&right.spans),
            "row {index} spans"
        );
        assert!((left.top() - right.top()).abs() < 0.01, "row {index} top");
        assert!(
            (left.height - right.height).abs() < 0.01,
            "row {index} height"
        );
        match (&left.footnote, &right.footnote) {
            (None, None) => {}
            (Some(left), Some(right)) => {
                assert_eq!(left.label, right.label, "row {index} footnote label");
                assert_eq!(left.number, right.number, "row {index} footnote number");
                assert_eq!(left.prefix, right.prefix, "row {index} footnote prefix");
            }
            _ => panic!("row {index} footnote metadata differs"),
        }
    }
    assert_eq!(
        left.readonly_ranges(),
        right.readonly_ranges(),
        "readonly ranges"
    );
}

fn apply_local(source: &str, range: Range<usize>, replacement: &str) -> WysiwygLayout {
    let mut edited = source.to_owned();
    edited.replace_range(range.clone(), replacement);
    let mut local = layout(source);
    local
        .apply_local_edit(range.clone(), replacement)
        .unwrap_or_else(|| {
            panic!(
                "local edit should be supported: source={source:?} range={range:?} replacement={replacement:?}"
            )
        });
    let rebuilt = layout(&edited);
    assert_layout_matches(&local, &rebuilt);
    local
}

/// Apply an edit that may be either incremental or a full-rebuild
/// fallback; when the local path accepts it, the result must match a full
/// rebuild exactly. Returns `true` when the local path handled the edit.
fn apply_local_or_compare(source: &str, range: Range<usize>, replacement: &str) -> bool {
    let mut edited = source.to_owned();
    edited.replace_range(range.clone(), replacement);
    let mut local = layout(source);
    let applied = local.apply_local_edit(range, replacement).is_some();
    if applied {
        assert_layout_matches(&local, &layout(&edited));
    }
    applied
}

#[test]
fn local_insert_updates_text_offsets_and_matches_full_rebuild() {
    let source = "alpha\nbeta\n# heading\n\n- item\n";
    let layout = apply_local(source, 2..2, "X");
    assert_eq!(layout.row(0).text, "alXpha");
    assert_eq!(layout.row(1).source_start(), 7);
    assert_eq!(layout.row(1).visual_start(), 1);
    assert_eq!(layout.source_len, source.len() + 1);
    assert!(spans_cover_text(
        &layout.row(0).spans,
        layout.row(0).text.len()
    ));
}

#[test]
fn local_insert_inside_bold_link_and_code_matches_full_rebuild() {
    let source = "intro **bold** and [link](https://example.com) `code` tail\n";
    let bold = source.find("bold").unwrap();
    apply_local(source, bold + 1..bold + 1, "X");

    let link = source.find("link").unwrap();
    apply_local(source, link + 2..link + 2, "X");

    let code = source.find("code").unwrap();
    apply_local(source, code + 1..code + 1, "X");
}

#[test]
fn local_delete_inside_styled_span_matches_full_rebuild() {
    let source = "intro **bold** tail\n";
    let bold = source.find("bold").unwrap();
    apply_local(source, bold + 1..bold + 2, "");
}

#[test]
fn local_insert_and_delete_cjk_match_full_rebuild() {
    let source = "你好世界\n第二行\n";
    apply_local(source, 3..3, "测试");
    apply_local(source, 3..6, "");
    apply_local(source, 3..3, "😀");
}

#[test]
fn local_edit_on_incomplete_table_prefix_matches_full_rebuild() {
    apply_local("|\n", 1..1, "a");
}

#[test]
fn local_edit_with_wrapping_matches_full_rebuild() {
    let source = "one two three four five six seven eight nine ten\ntail\n";
    let width = width_for_columns(10.0);
    let at = source.find("five").unwrap() + 2;
    let mut edited = source.to_owned();
    edited.replace_range(at..at, " extra words");
    let mut layout = wrapped(source, width);
    let old_visual = layout.row(0).line_count();
    let edit = layout
        .apply_local_edit(at..at, " extra words")
        .expect("wrapped local edit");
    assert!(edit.new_visual_count > old_visual);
    assert_eq!(
        layout.row(1).visual_start(),
        layout.row(0).visual_start() + layout.row(0).line_count()
    );
    assert_layout_matches(&layout, &wrapped(&edited, width));
}

#[test]
fn preview_replacement_supports_single_visual_line_selections() {
    let source = "say hello world\nnext\n";
    let plain = layout(source);
    let hello = source.find("hello").unwrap();
    assert!(plain.supports_preview_replacement(&(hello..hello + "hello".len())));
    assert!(plain.supports_preview_replacement(&(hello..hello)));
    // Cross-row selections cannot be reversed with one local edit.
    assert!(!plain.supports_preview_replacement(&(2..source.find("next").unwrap())));
    // Selections spanning wrapped visual lines use the overlay fallback
    // because the hidden IME input only owns the caret's visual line.
    let wrapped = wrapped("one two three four five six seven\n", 120.0);
    assert!(wrapped.row(0).line_count() > 1);
    assert!(!wrapped.supports_preview_replacement(&(2..30)));
    // Markdown markers need the full parser when the preview ends.
    let markers = layout("**bold** tail\n");
    assert!(!markers.supports_preview_replacement(&(0..8)));
    assert!(markers.supports_preview_replacement(&(2..6)));
    // Table cells keep the overlay path.
    let table = layout("| a | b |\n| - | - |\n| one | two |\n");
    let one = table.row(2).text.find("one").unwrap();
    let start = table.row(2).source_start() + one;
    assert!(!table.supports_preview_replacement(&(start..start + 3)));
    // Source rows are unparsed and accept Markdown marker text in place.
    let source = WysiwygLayout::build_source("# heading\n", 1.0, FontMetrics::default(), None);
    assert!(source.supports_preview_replacement(&(0..9)));
}

#[test]
fn local_edit_incremental_leaves_and_fallback_boundaries() {
    let source = "alpha\nbeta\n";
    let mut alpha = layout(source);
    assert!(alpha.apply_local_edit(2..2, "\n").is_some());
    // Inline Markdown markers inside a leaf paragraph are re-parsed
    // through the bounded block window and match a full rebuild.
    assert!(apply_local_or_compare(source, 2..2, "*"));
    assert!(apply_local_or_compare(source, 2..2, "["));
    assert!(apply_local_or_compare(source, 2..2, "`"));
    assert!(apply_local_or_compare(source, 0..0, " "));
    let mut alpha = layout(source);
    assert!(alpha.apply_local_edit(5..5, "x").is_some());

    // Editing an empty line inside a leaf window is handled by the block
    // re-parse; the committed row still gets the image metadata.
    assert!(apply_local_or_compare("\n", 0..0, "![a](assets/a.png)"));
    let image_layout = layout("![a](assets/a.png)\n");
    assert_eq!(image_layout.row(0).kind, RowKind::Image);
    assert!(image_layout.row(0).image.is_some());
    assert!(apply_local_or_compare("text\n", 4..4, "![a](assets/a.png)"));

    assert!(apply_local_or_compare("1\n", 1..1, "."));

    assert!(apply_local_or_compare("**bold**\n", 0..2, ""));
    assert!(apply_local_or_compare("**bold**\n", 1..1, "x"));
    let mut markers = layout("**bold**\n");
    assert!(markers.apply_local_edit(2..2, "x").is_some());

    let mut heading = layout("# heading\n");
    assert!(heading.apply_local_edit(2..2, "x").is_some());
    assert!(apply_local_or_compare("# heading\n", 0..0, "x"));
}

#[test]
fn random_structural_edits_match_full_rebuild() {
    fn next(seed: &mut u64) -> u64 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *seed >> 33
    }
    let sources = [
        "alpha beta\n\ngamma delta\n",
        "# heading\n\nparagraph **bold** text\n\n- list item\n- second\n\ntail\n",
        "- item\n\n  indented\n\npara\n",
        "> quote\n\npara with *em* and _under_\n\n```\ncode\n```\n",
        "| a | b |\n| - | - |\n| 1 | 2 |\n\ntext\n\n---\n\nafter\n",
        "---\ntitle: meta\n---\n\nbody **x**\n",
        "[ref]: https://example.com\n\nsee [ref] and [link](https://a)\n",
        "a\n\nb\n\nc\n",
    ];
    let replacements = [
        "*", "**", "[", "]", "`", "~", "_", "#", "\\", "|", "=", "!", "<", "![i](p)", "[a](b)",
        "\n", "\n\n", "**x**", "`c`", "***", "~~",
    ];
    let marker_chars = [
        '*', '[', ']', '`', '~', '_', '#', '\\', '|', '=', '!', '<', '>', '\n',
    ];
    let mut seed = 0x5eed_beef_u64;
    for source in sources {
        let mut source = source.to_owned();
        let mut current = layout(&source);
        for _ in 0..160 {
            let boundaries: Vec<usize> = source
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(source.len()))
                .collect();
            let a_index = (next(&mut seed) as usize) % boundaries.len();
            let a = boundaries[a_index];
            let replacement = replacements[(next(&mut seed) as usize) % replacements.len()];
            let (b, replacement) = if next(&mut seed).is_multiple_of(3) {
                let b_index =
                    (a_index + 1 + (next(&mut seed) as usize % 3)).min(boundaries.len() - 1);
                let b = boundaries[b_index];
                if source[a..b].chars().any(|c| marker_chars.contains(&c)) {
                    (b, "")
                } else {
                    (a, replacement)
                }
            } else {
                (a, replacement)
            };
            let mut edited = source.clone();
            edited.replace_range(a..b, replacement);
            if current.apply_local_edit(a..b, replacement).is_some() {
                let rebuilt = layout(&edited);
                assert_eq!(current.metadata(), rebuilt.metadata());
                assert_eq!(current.table_count(), rebuilt.table_count());
                assert_layout_matches(&current, &rebuilt);
            } else {
                current = layout(&edited);
            }
            source = edited;
        }
    }
}

#[test]
fn block_reparse_preserves_active_caret_wrapping() {
    let source = "alpha **bold** tail\n\nnext\n";
    let width = width_for_columns(10.0);
    let mut local = wrapped(source, width);
    let active_offset = source.find("tail").unwrap();
    let position = local.caret_position(active_offset).expect("caret");
    local.set_active_caret(position.row, position.local);
    let at = source.find("**").unwrap();
    let mut edited = source.to_owned();
    edited.insert(at, '*');
    let mut expected = wrapped(&edited, width);
    let expected_position = expected
        .caret_position(active_offset + 1)
        .expect("mapped caret");
    expected.set_active_caret(expected_position.row, expected_position.local);
    local
        .apply_local_edit(at..at, "*")
        .expect("structural edit with active caret");
    assert_layout_matches(&local, &expected);
}

#[test]
fn emptying_an_interrupting_ordered_list_item_reparses() {
    let source = "para\n1. r\n";
    let body = source.rfind('r').unwrap();
    // The fast path rejects the change and the block window re-parse
    // produces the exact full-rebuild layout.
    assert!(apply_local_or_compare(source, body..body + 1, " "));
}

#[test]
fn repeated_marker_insertion_in_a_paragraph_matches_full_rebuild() {
    let mut source = "前言，包含 **粗体** 与更多文本。\n第二行。\n尾段。\n".to_owned();
    let mut local = layout(&source);
    let at = source.find("包含").unwrap();
    for i in 0..24 {
        let mut edited = source.clone();
        edited.insert(at, '*');
        let result = local.apply_local_edit(at..at, "*");
        assert!(result.is_some(), "iteration {i} source={source:?}");
        assert_layout_matches(&local, &layout(&edited));
        source = edited;
    }
}

#[test]
fn block_reparse_falls_back_for_definitions_raw_html_and_boundaries() {
    let cases: &[(&str, Range<usize>, &str)] = &[
        // Raw HTML blocks stay on the full rebuild path.
        ("<div>html</div>\n\nnext\n", 5..5, "*"),
        // Front matter rows stay read-only metadata.
        ("---\ntitle: x\n---\n\nbody\n", 6..6, "x"),
        // Global definitions resolve spans across blocks.
        ("[ref]: https://example.com\n\ntail\n", 30..30, "*"),
        ("[^a]: note\n\ntail\n", 15..15, "*"),
        // Creating definitions or raw HTML from a paragraph.
        ("text\n", 4..4, "\n[^a]: note\n"),
        ("text\n", 4..4, "\n<div>x</div>\n"),
        // A list can absorb or release indented blocks across blank lines.
        ("- item\n\n  indented\n\npara\n", 0..0, "_"),
        // Editing the closing fence can leave an unclosed code block that
        // would swallow the following rows in the full document.
        ("```\ncode\n```\n\nnext\n", 10..13, "x"),
    ];
    for (source, range, replacement) in cases {
        let mut local = layout(source);
        assert!(
            local.apply_local_edit(range.clone(), replacement).is_none(),
            "edit must fall back to a full rebuild: source={source:?} range={range:?} replacement={replacement:?}"
        );
    }
    // Creating a list/quote/table/code block from a paragraph takes the
    // incremental window path when the result matches a full rebuild.
    for (source, range, replacement) in [
        ("text\n", 4..4, "\n- item"),
        ("text\n", 4..4, "\n> quote"),
        ("text\n", 4..4, "\n```\nx\n```"),
        ("text\n", 4..4, "\n# heading\n\n"),
    ] {
        assert!(apply_local_or_compare(source, range, replacement));
    }
}

#[test]
fn block_reparse_containers_and_tables_match_full_rebuild() {
    // List items, block quotes, fenced code and tables are rebuilt from
    // their bounded window and match a full rebuild exactly.
    assert!(apply_local_or_compare("- item\n- second\n", 2..2, "*"));
    assert!(apply_local_or_compare("- item\n", 6..6, "\n- "));
    assert!(apply_local_or_compare("> quote\n", 2..2, "*"));
    assert!(apply_local_or_compare(
        "```\ncode\n```\n\nnext\n",
        4..4,
        "*"
    ));

    let table = "| a | b |\n| - | - |\n| 1 | 2 |\n\ntail\n";
    let header = table.find('a').unwrap();
    assert!(apply_local_or_compare(
        table,
        header..header + 1,
        "long **bold** cell"
    ));
    let body = table.find('1').unwrap();
    assert!(apply_local_or_compare(table, body..body, "| 3 | 4 |\n"));
    assert!(apply_local_or_compare(table, header..header + 1, "*"));

    // Table geometry at the window boundary: the blank row after a table
    // keeps its add-row width, and later tables keep their indices/grids.
    let two_tables = "| a | b |\n| - | - |\n| 1 | 2 |\n\n| c | d |\n| - | - |\n| 3 | 4 |\n\ntail\n";
    let first = two_tables.find('a').unwrap();
    assert!(apply_local_or_compare(
        two_tables,
        first..first + 1,
        "long **bold** header"
    ));
}

#[test]
fn local_edits_reparse_when_inline_delimiter_flanking_can_change() {
    for (source, range, replacement, expected_local) in [
        // Removing the space that made the opener invalid must turn the
        // run into real emphasis, not keep the old plain spans.
        ("*foo *", 4..5, "", true),
        ("_ foo_", 1..2, "", true),
        ("~~ foo~~", 2..3, "", true),
        // Adding whitespace on an emphasis inner edge disables it.
        ("**foo**", 2..2, " ", true),
        ("***foo***", 3..3, " ", true),
        // Replacing the first/last word character with whitespace does
        // the same without touching a marker byte.
        // `* oo*` becomes a bullet list, which the window re-parse covers.
        ("*foo*", 1..2, " ", true),
        ("**foo**", 4..5, " ", true),
    ] {
        assert_eq!(
            apply_local_or_compare(source, range, replacement),
            expected_local,
            "flanking leaf edit: source={source:?} replacement={replacement:?}"
        );
    }

    // Ordinary edits inside a styled run stay on the local path and keep
    // the same emphasis metadata as a full rebuild.
    let mut bold = layout("**foo bar**");
    let edit = bold
        .apply_local_edit(4..5, "")
        .expect("delete inside bold run");
    assert!(edit.byte_delta == -1);
    assert!(
        bold.row(0)
            .spans
            .iter()
            .any(|span| span.bold && span.range == (2..8))
    );

    let mut plain = layout("*foo* bar");
    assert!(plain.apply_local_edit(7..7, "X").is_some());
}

#[test]
fn typing_into_a_toolbar_italic_placeholder_builds_the_styled_run() {
    // `Primary+I` with no selection inserts `**` and puts the caret between
    // the markers. The preview edit must split the literal pair into an
    // italic run immediately, so IME preedit stays inline and the closing
    // markers move with the composition instead of being covered.
    let mut placeholder = layout("**");
    assert!(placeholder.apply_local_preedit(1..1, "中").is_some());
    let run = placeholder.rows[0]
        .spans
        .iter()
        .find(|span| &placeholder.row(0).text[span.range.clone()] == "中")
        .expect("typed run");
    assert!(run.italic && !run.marker);
    assert_eq!(placeholder.row(0).text, "*中*");
}

#[test]
fn empty_toolbar_placeholders_preview_inline_and_reverse() {
    for (source, at, expected) in [
        ("~~~~", 2, "~~中~~"),
        ("****", 2, "**中**"),
        ("**", 1, "*中*"),
        ("``", 1, "`中`"),
    ] {
        let mut preview = layout(source);
        assert!(
            preview.apply_local_preedit(at..at, "中").is_some(),
            "placeholder preview must stay inline: {source:?}"
        );
        assert_eq!(preview.row(0).text, expected);
        let run = preview.rows[0]
            .spans
            .iter()
            .find(|span| &preview.row(0).text[span.range.clone()] == "中")
            .expect("typed run");
        assert!(!run.marker);
        assert!(
            run.bold || run.italic || run.strikethrough || run.code,
            "typed run must carry the placeholder style: {source:?}"
        );

        assert!(
            preview
                .apply_local_preedit(at..at + "中".len(), "")
                .is_some(),
            "placeholder preview must reverse locally: {source:?}"
        );
        assert_eq!(preview.row(0).text, source);
        assert_eq!(
            preview
                .row(0)
                .spans
                .iter()
                .filter(|span| !span.marker)
                .count(),
            0,
            "the reversed placeholder is marker-only again: {source:?}"
        );

        // Real edits re-parse the bounded leaf window and match a full
        // rebuild, so the committed row keeps the parser's final style.
        // `~~~~` is an unclosed fenced code block, which stays on the
        // container fallback path.
        assert!(
            apply_local_or_compare(source, at..at, "中"),
            "placeholder edit: {source:?}"
        );
    }
}

fn assert_row_store_matches_flat(store: &RowStore, expected: &[Row], right_padding: f32) {
    assert_eq!(store.len(), expected.len());
    let mut source = 0usize;
    let mut top = 0.0f64;
    let mut visual = 0usize;
    for (index, row) in expected.iter().enumerate() {
        let view = store.view_at(index);
        assert_eq!(view.source_start(), source, "row {index} source_start");
        assert_eq!(
            view.source_end(),
            source + row.text.len(),
            "row {index} source_end"
        );
        assert_eq!(view.visual_start(), visual, "row {index} visual_start");
        assert!(
            (view.top() - top as f32).abs() < 0.05,
            "row {index} top: {} vs {}",
            view.top(),
            top
        );
        assert_eq!(view.text, row.text, "row {index} text");
        assert_eq!(view.line_count(), row.line_count(), "row {index} lines");
        assert!(
            (store.width_at(index) - row_right_edge(row, right_padding)).abs() < 0.01,
            "row {index} width"
        );
        source += row.text.len() + 1;
        top += row.height as f64;
        visual += row.line_count();
    }
    assert!((store.total_height() - top as f32).abs() < 0.05);
    assert_eq!(store.total_visual(), visual);
}

#[test]
fn chunked_row_store_splits_merges_and_replaces_with_exact_coordinates() {
    let mut source = String::new();
    for index in 0..320 {
        let width = (index % 11) + 3;
        source.push_str(&"x".repeat(width));
        source.push('\n');
    }
    let layout = WysiwygLayout::build_source(&source, 1.0, FontMetrics::default(), Some(180.0));
    let right_padding = layout.right_padding;
    let wrap_width = layout.wrap_width();
    let mut store = layout.rows.clone();
    let mut expected: Vec<Row> = layout.rows.iter().map(|row| row.row().clone()).collect();
    let initial_blocks = store.blocks.len();
    assert!(initial_blocks >= 3);
    assert_row_store_matches_flat(&store, &expected, right_padding);

    let mut previous_blocks = initial_blocks;
    let mut saw_split = false;
    let mut saw_merge = false;
    let template = expected[0].clone();
    for step in 0..180 {
        let index = 20 + (step * 13) % (expected.len().min(200));
        let mut row = template.clone();
        row.text = format!("inserted {step}");
        row.spans = plain_spans(&row.text);
        row.raw_columns = columns_of(&row.text, &row.metrics);
        row.apply_wrap(wrap_width, right_padding, &[]);
        let width = row_right_edge(&row, right_padding);
        expected.insert(index, row.clone());
        store.insert_rows_at(index, vec![row], vec![width]);
        assert_row_store_matches_flat(&store, &expected, right_padding);
        let blocks = store.blocks.len();
        saw_split |= blocks > previous_blocks;
        previous_blocks = blocks;
    }

    // A single large insertion must split every oversized block.
    let mut bulk_rows = Vec::new();
    let mut bulk_widths = Vec::new();
    for index in 0..700 {
        let mut row = template.clone();
        row.text = format!("bulk {index}");
        row.spans = plain_spans(&row.text);
        row.raw_columns = columns_of(&row.text, &row.metrics);
        row.apply_wrap(wrap_width, right_padding, &[]);
        bulk_widths.push(row_right_edge(&row, right_padding));
        bulk_rows.push(row);
    }
    let bulk_at = 17;
    expected.splice(bulk_at..bulk_at, bulk_rows.clone());
    store.insert_rows_at(bulk_at, bulk_rows, bulk_widths);
    assert_row_store_matches_flat(&store, &expected, right_padding);
    assert!(
        store
            .blocks
            .iter()
            .all(|block| !block.rows.is_empty() && block.rows.len() <= ROW_BLOCK_MAX)
    );
    saw_split |= store.blocks.len() > previous_blocks;
    previous_blocks = store.blocks.len();

    // Removing across several blocks shrinks and merges small neighbours.
    let start = 40;
    let end = 260;
    expected.drain(start..end);
    store.remove_range(start..end);
    assert_row_store_matches_flat(&store, &expected, right_padding);
    let blocks = store.blocks.len();
    saw_merge |= blocks < previous_blocks;
    previous_blocks = blocks;
    assert!(
        store
            .blocks
            .iter()
            .all(|block| !block.rows.is_empty() && block.rows.len() <= ROW_BLOCK_MAX)
    );

    // Replace a multi-block range with a different number of rows and
    // fewer rows again to exercise both grow and shrink paths.
    let replacement_count = 190;
    let mut rows = Vec::with_capacity(replacement_count);
    let mut widths = Vec::with_capacity(replacement_count);
    for index in 0..replacement_count {
        let mut row = template.clone();
        row.text = format!("replacement {index}");
        row.spans = plain_spans(&row.text);
        row.raw_columns = columns_of(&row.text, &row.metrics);
        row.apply_wrap(wrap_width, right_padding, &[]);
        widths.push(row_right_edge(&row, right_padding));
        rows.push(row);
    }
    expected.splice(10..120, rows.clone());
    store.replace_range(10..120, rows, widths);
    assert_row_store_matches_flat(&store, &expected, right_padding);
    let blocks = store.blocks.len();
    saw_split |= blocks > previous_blocks;
    saw_merge |= blocks < previous_blocks;
    previous_blocks = blocks;

    let mut shortened = template.clone();
    shortened.text = "short".to_owned();
    shortened.spans = plain_spans(&shortened.text);
    shortened.raw_columns = columns_of(&shortened.text, &shortened.metrics);
    shortened.apply_wrap(wrap_width, right_padding, &[]);
    expected[5] = shortened.clone();
    expected.drain(6..175);
    let width = row_right_edge(&shortened, right_padding);
    store.replace_range(5..175, vec![shortened], vec![width]);
    let blocks = store.blocks.len();
    saw_split |= blocks > previous_blocks;
    saw_merge |= blocks < previous_blocks;
    assert_row_store_matches_flat(&store, &expected, right_padding);

    assert!(saw_split, "direct insert/replace must split a block");
    assert!(saw_merge, "removal must merge or drop blocks");
}

#[test]
fn multi_block_incremental_edits_match_full_rebuild() {
    fn build(source: &str, wrap_width: f32) -> WysiwygLayout {
        WysiwygLayout::build_with_font_wrap(
            source,
            &markdown::parse(source),
            1.0,
            FontMetrics::default(),
            Some(wrap_width),
        )
    }

    let mut source: String = (0..400)
        .map(|index| format!("paragraph {index} with some tail text\n\n"))
        .collect();
    let mut current = build(&source, 120.0);
    assert!(current.rows.blocks.len() >= 3);
    let mut applied = 0usize;
    for step in 0..120 {
        let row_count = current.row_count();
        let mut target = None;
        for probe in 0..row_count {
            let index = (step * 29 + probe) % row_count;
            let row = current.row(index);
            if row.kind == RowKind::Paragraph
                && row.quote_depth == 0
                && row.list_depth == 0
                && !row.readonly
                && row.table.is_none()
                && row.spans.len() == 1
                && !row.spans[0].marker
                && row.text.chars().count() >= 4
            {
                target = Some((index, row.text.len()));
                break;
            }
        }
        let Some((index, len)) = target else {
            continue;
        };
        let row = current.row(index);
        let insert = step % 2 == 0;
        let local = if insert {
            row.text
                .char_indices()
                .nth(row.text.chars().count() / 2)
                .map_or(0, |(offset, _)| offset)
        } else {
            row.text
                .char_indices()
                .nth((row.text.chars().count() / 2).max(1))
                .map_or(len - 1, |(offset, _)| offset)
                .min(len - 1)
        };
        let end = if insert { local } else { (local + 1).min(len) };
        let global = row.source_start() + local;
        let global_end = row.source_start() + end;
        let replacement = if insert { "x" } else { "" };
        let mut source_after = source.clone();
        source_after.replace_range(global..global_end, replacement);
        assert!(
            current
                .apply_local_edit(global..global_end, replacement)
                .is_some(),
            "plain multi-block edit must stay incremental"
        );
        source = source_after;
        assert_layout_matches(&current, &build(&source, 120.0));
        applied += 1;
    }
    assert!(applied >= 80, "edit sequence must exercise the layout");

    // Rewrap and block-window structural edits stay exact across blocks.
    assert!(current.rewrap(Some(90.0)));
    assert_layout_matches(&current, &build(&source, 90.0));
    let row_count = current.row_count();
    let index = (0..row_count)
        .find(|&index| {
            let row = current.row(index);
            row.kind == RowKind::Paragraph
                && row.quote_depth == 0
                && row.list_depth == 0
                && !row.readonly
                && row.spans.len() == 1
                && !row.spans[0].marker
                && row.text.chars().count() >= 4
        })
        .expect("multi-block fixture has a plain paragraph");
    let row = current.row(index);
    let position = row.source_start() + row.text.len() / 2;
    let position = source
        .get(position..)
        .and_then(|rest| rest.chars().next())
        .map(|character| position + character.len_utf8())
        .unwrap_or(position)
        .min(row.source_end());
    let mut source_after = source.clone();
    source_after.insert(position, '*');
    assert!(
        current.apply_local_edit(position..position, "*").is_some(),
        "structural edit must stay on the block-window path"
    );
    assert_layout_matches(&current, &build(&source_after, 90.0));
}

#[test]
fn random_plain_edit_sequences_match_full_rebuild() {
    fn next(seed: &mut u64) -> u64 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *seed >> 33
    }

    let sources = [
        "alpha beta gamma delta\nsecond line\n",
        "intro **bold text** and [link](https://example.com) tail\n\nnext\n",
        "# heading with text\n\n- list item with text\n  - nested item\n",
        "你好世界，这是普通段落。\n第二行中文内容。\n",
        "```rust\nfn main() { println!(\"ok\"); }\n```\n",
    ];
    let alphabet = [
        'a', 'Z', '中', '文', ' ', '.', ',', '，', '。', '-', '+', '>', '(', ')', '😀', '#', '*',
    ];
    let mut seed = 0x5eed_u64;

    for source in sources {
        let mut source = source.to_owned();
        let mut current = layout(&source);
        for _ in 0..160 {
            let row_index = (next(&mut seed) as usize) % current.rows.len();
            let row = current.row(row_index);
            let Some(span) = row
                .spans
                .iter()
                .filter(|span| !span.marker)
                .find(|span| span.range.end > span.range.start)
            else {
                continue;
            };
            let span_text = row.text.get(span.range.clone()).unwrap_or_default();
            let boundaries = span_text
                .char_indices()
                .map(|(offset, _)| offset)
                .collect::<Vec<_>>();
            if boundaries.is_empty() {
                continue;
            }
            let pick = |seed: &mut u64| boundaries[(next(seed) as usize) % boundaries.len()];
            let insert = next(&mut seed).is_multiple_of(2);
            let (local, replacement) = if insert {
                let local = pick(&mut seed);
                let character = alphabet[(next(&mut seed) as usize) % alphabet.len()];
                (local..local, character.to_string())
            } else {
                let start = pick(&mut seed);
                let mut end = start;
                let mut chars = span_text[start..].chars();
                if let Some(character) = chars.next() {
                    end = start + character.len_utf8();
                }
                if start == end {
                    continue;
                }
                (start..end, String::new())
            };
            let global = row.source_start() + span.range.start + local.start;
            let global_end = row.source_start() + span.range.start + local.end;
            let mut source_after = source.clone();
            source_after.replace_range(global..global_end, &replacement);
            if let Some(_edit) = current.apply_local_edit(global..global_end, &replacement) {
                source = source_after;
                assert_layout_matches(&current, &layout(&source));
            } else {
                source = source_after;
                current = layout(&source);
            }
            if current.rows.is_empty() {
                break;
            }
        }
    }
}

#[test]
fn local_table_cell_edits_match_full_rebuild() {
    let source = "| A | B |\n| - | - |\n| a | b |\n\n| C | D |\n| - | - |\n| c | d |\n\ntail\n";
    let a = source.find("| a |").unwrap() + 2;
    apply_local(source, a..a, "X");
    apply_local(source, a..a + 1, "alpha");
    apply_local(source, a..a + 1, "");

    let header = source.find("| A |").unwrap() + 2;
    apply_local(source, header..header + 1, "Name");

    let c = source.find("| c |").unwrap() + 2;
    apply_local(source, c..c, "YZ");

    let styled = "| A | B |\n| - | - |\n| **bold** | b |\n";
    let bold = styled.find("bold").unwrap();
    apply_local(styled, bold + 1..bold + 1, "X");
    apply_local(styled, bold..bold + 4, "xy");

    let quoted = "> | A | B |\n> | - | - |\n> | a | b |\n";
    let quoted_a = quoted.find("| a |").unwrap() + 2;
    apply_local(quoted, quoted_a..quoted_a, "Q");

    let list_table = "- | A | B |\n  | - | - |\n  | a | b |\n";
    let list_a = list_table.find("| a |").unwrap() + 2;
    apply_local(list_table, list_a..list_a, "L");

    let aligned = "| A | B |\n| :--- | ---: |\n| a | b |\n";
    let aligned_a = aligned.find("| a |").unwrap() + 2;
    apply_local(aligned, aligned_a..aligned_a, "aligned");

    let no_trailing_pipe = "| A | B\n| - | -\n| a | b\n";
    let plain_a = no_trailing_pipe.find("| a |").unwrap() + 2;
    apply_local(no_trailing_pipe, plain_a..plain_a, "no-pipe");

    // A typed trailing space stays outside the trimmed content but must
    // still match the full rebuild's padding geometry.
    let spaced = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let after_a = spaced.find("a").unwrap() + 1;
    apply_local(spaced, after_a..after_a, " ");

    // A blank line after the table owns the add-row geometry; update its
    // width when a cell edit changes the table width.
    let with_blank = "| a | b |\n| - | - |\n| 1 | 2 |\n\nnext\n";
    let one = with_blank.find("1").unwrap();
    apply_local(with_blank, one..one + 1, "long-cell");

    // A local edit before a table shifts later table grids and rows.
    let before_table = "text\n\n| a | b |\n| - | - |\n| 1 | 2 |\n";
    apply_local(before_table, 1..1, "X");
    apply_local(before_table, 2..2, "\n");
}

#[test]
fn local_table_chrome_edits_match_full_rebuild() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n";
    let pipe = source.find("| a").unwrap();
    assert!(apply_local_or_compare(source, pipe..pipe, "X"));
    let padding = source.find("| a").unwrap() + 1;
    assert!(apply_local_or_compare(source, padding..padding, "X"));
    let delimiter = source.find("| - |").unwrap();
    assert!(apply_local_or_compare(source, delimiter..delimiter, "X"));
}

#[test]
fn local_blank_line_first_character_matches_full_rebuild() {
    let source = "alpha\n\nbeta\n";
    let blank = source.find("\n\n").unwrap() + 1;
    apply_local(source, blank..blank, "x");
    apply_local(source, blank..blank, "中");
    apply_local("", 0..0, "a");

    assert!(apply_local_or_compare(source, blank..blank, " "));
    let mut blank_layout = layout(source);
    // A lone `-` is plain paragraph text, while a real list marker in the
    // blank separator still needs the full parser.
    assert!(blank_layout.apply_local_edit(blank..blank, "-").is_some());
    // `- ` is a Setext heading underline (a leaf block), while a real
    // list item still needs the full parser.
    assert!(apply_local_or_compare(source, blank..blank, "- "));
    assert!(apply_local_or_compare(source, blank..blank, "- item"));

    // Typing into the blank separator after a table can turn the line into
    // another table row; leave that structural change to the full parser.
    let table = "| a | b |\n| - | - |\n| 1 | 2 |\n\n";
    let after_table = table.len() - 1;
    assert!(apply_local_or_compare(table, after_table..after_table, "x"));
}

#[test]
fn local_selection_replacement_matches_full_rebuild() {
    apply_local("alpha beta\n", 0..5, "A");
    apply_local("alpha beta\n", 6..10, "XY");
    apply_local("alpha\n", 0..5, "");

    let styled = "intro **bold** tail\n";
    let bold = styled.find("bold").unwrap();
    apply_local(styled, bold..bold + 4, "XY");
    apply_local(styled, bold + 1..bold + 3, "XY");

    let link = "a [link](https://example.com) b\n";
    let label = link.find("link").unwrap();
    apply_local(link, label..label + 4, "XY");

    let code = "a `code` b\n";
    let code_start = code.find("code").unwrap();
    apply_local(code, code_start..code_start + 4, "XY");

    let heading = "# heading text\n";
    apply_local(heading, 3..10, "XY");

    apply_local("- item text\n", 4..8, "XY");
    apply_local("> quote text\n", 4..9, "XY");

    let crossed_source = "a **bold** b\n";
    let crossed = layout(crossed_source);
    let bold = crossed.row(0).text.find("bold").unwrap();
    assert!(apply_local_or_compare(
        crossed_source,
        bold - 1..bold + 5,
        "X"
    ));
}

#[test]
fn local_enter_splits_plain_paragraphs() {
    for source in ["alpha beta\n", "alpha beta", "alpha\nbeta\n", ""] {
        for at in [0, source.len() / 2, source.len()] {
            if source.is_char_boundary(at) {
                apply_local(source, at..at, "\n");
            }
        }
    }

    let source = "one two three four five six\n";
    let width = width_for_columns(12.0);
    let at = source.find("four").unwrap() + 2;
    let mut edited = source.to_owned();
    edited.insert(at, '\n');
    let mut local = wrapped(source, width);
    local
        .apply_local_edit(at..at, "\n")
        .expect("wrapped paragraph Enter");
    assert_layout_matches(&local, &wrapped(&edited, width));

    for source in ["a **bold** b\n", "# heading\n", "- item\n", "> quote\n"] {
        assert!(apply_local_or_compare(source, 2..2, "\n"), "{source:?}");
    }
    let source = "plain\n";
    assert!(apply_local_or_compare(source, 3..3, "\n> "));
}

#[test]
fn local_enter_in_source_layout_matches_full_rebuild() {
    let source = "alpha\nbeta\n";
    let edited = "al\npha\nbeta\n";
    let mut local = source_layout(source, None);
    local.apply_local_edit(2..2, "\n").expect("source Enter");
    assert_layout_matches(&local, &source_layout(edited, None));
}

#[test]
fn image_rows_are_editable_wysiwyg_lines() {
    let source = "before\n![alt](pic.png)\nafter\n";
    let layout = layout(source);
    let row = layout.row(1);
    assert_eq!(row.kind, RowKind::Image);
    assert!(row.image.is_some());
    assert!(!row.readonly);
    assert_eq!(row.line_height, IMAGE_ROW_HEIGHT);
    assert!(layout.is_editable_range(&(row.source_start()..row.source_end())));
    assert!(layout.is_editable_range(&(row.source_end()..row.source_end())));

    // Backspace from the next line deletes the newline that touches the
    // image row; it must stay editable now that image source is a normal
    // Wysiwyg line.
    assert!(layout.is_editable_range(&(row.source_end()..row.source_end() + 1)));
    assert!(
        layout
            .readonly_ranges()
            .iter()
            .all(|range| !range.contains(&row.source_start())),
        "image source must not be in the readonly ranges"
    );
}

#[test]
fn inline_images_use_atomic_slots_and_reveal_source_at_the_caret() {
    let source = "say ![alt](pic.png) now\n";
    let layout = layout(source);
    let row = layout.row(0);
    let image = row
        .spans
        .iter()
        .find(|span| span.image.is_some())
        .expect("inline image span");
    assert!(image.marker);
    assert_eq!(&row.text[image.range.clone()], "![alt](pic.png)");
    assert_eq!(image.image.as_ref().expect("info").destination, "pic.png");

    let width = row.inline_image_width();
    assert!(width > 0.0);
    let start_x = row.x_at_local_in_line_visible(image.range.start, 0, &[]);
    let end_x = row.x_at_local_in_line_visible(image.range.end, 0, &[]);
    assert!((end_x - start_x - width).abs() < 0.01);
    assert!((start_x - row.content_x - row.char_width() * 4.0).abs() <= 1.0);

    // Hit-testing inside the bounded slot lands on the syntax start so a
    // click activates the editable Markdown; the end still maps past it.
    assert_eq!(
        row.local_at_x_in_line_visible(start_x + width * 0.25, 0, &[]),
        image.range.start
    );
    let after = row.local_at_x_in_line_visible(end_x + 1.0, 0, &[]);
    assert!(after >= image.range.end);

    // The caret touching the syntax reveals the raw Markdown and restores
    // the source width; positions outside keep the bounded image slot.
    assert!(
        visible_markers_for_caret(&row, image.range.start)
            .iter()
            .any(|range| range == &image.range)
    );
    assert!(
        !visible_markers_for_caret(&row, image.range.start.saturating_sub(1))
            .iter()
            .any(|range| range == &image.range)
    );
    let visible = visible_markers_for_caret(&row, image.range.start);
    let source_start = row.x_at_local_in_line_visible(image.range.start, 0, &visible);
    let source_end = row.x_at_local_in_line_visible(image.range.end, 0, &visible);
    assert!(source_end - source_start > width);
}

#[test]
fn inline_image_at_a_lazy_quote_continuation_start_is_not_a_block_prefix() {
    let source = "> quote\n![alt](pic.png) text\n";
    let layout = layout(source);
    let row = layout.row(1);
    let image = row
        .spans
        .iter()
        .find(|span| span.image.is_some())
        .expect("inline image span");
    let caret = row.text.find("text").expect("text");
    let visible = visible_markers_for_caret(&row, caret);
    assert!(
        !visible.iter().any(|range| range == &image.range),
        "a caret in the continuation text must not reveal the leading image"
    );
    assert!(!row.has_inline_block_prefix());
}

#[test]
fn inline_images_stay_atomic_when_soft_wrapping() {
    let source = "one two three four ![alt](pic.png) five six";
    let layout = wrapped(source, width_for_columns(14.0));
    let row = layout.row(0);
    let image = row
        .spans
        .iter()
        .find(|span| span.image.is_some())
        .expect("inline image span");
    assert!(row.line_count() > 1);
    for line in row.visual_lines.iter() {
        let intersects = line.start < image.range.end && line.end > image.range.start;
        assert!(
            !intersects || (line.start <= image.range.start && line.end >= image.range.end),
            "visual line {:?} split inline image {:?}",
            line,
            image.range
        );
    }
    assert!(
        row.visual_lines
            .iter()
            .any(|line| line.start <= image.range.start && line.end >= image.range.end)
    );
}

#[test]
fn table_and_nested_link_images_stay_source_text() {
    let table = "| a | b |\n| - | - |\n| ![x](pic.png) | y |\n";
    let table_layout = layout(table);
    assert_eq!(table_layout.row(2).kind, RowKind::Table);
    assert!(
        table_layout
            .row(2)
            .spans
            .iter()
            .all(|span| span.image.is_none())
    );

    let nested = "[![alt](pic.png)](https://example.com)\n";
    let nested_layout = layout(nested);
    assert!(
        nested_layout
            .row(0)
            .spans
            .iter()
            .all(|span| span.image.is_none()),
        "images nested in links keep the ordinary link source rendering"
    );
}

#[test]
fn readonly_ranges_exclude_table_cell_content() {
    let source = "| a | b |\n| - | - |\n| 1 | 2 |\n\ntext\n\n![x](y.png)\n";
    let layout = layout(source);
    let ranges = layout.readonly_ranges();
    let covered = |offset: usize| ranges.iter().any(|range| range.contains(&offset));
    let a = source.find('a').unwrap();
    assert!(covered(0));
    assert!(!covered(a));
    assert!(!covered(a - 1), "leading cell padding stays editable");
    assert!(!covered(a + 1), "trailing cell padding stays editable");
    assert!(covered(a + 2), "the cell pipe stays read-only");
    assert!(!covered(source.find('b').unwrap()));
    assert!(covered(source.find("| - |").unwrap()));
    assert!(!covered(source.find("text").unwrap()));
    assert!(
        !covered(source.find("![x]").unwrap()),
        "image rows are editable Wysiwyg lines now"
    );
}

#[test]
fn blank_lines_after_a_code_block_are_blank() {
    let source = "```rust\nfn main() {}\n```\n\n\n文本\n";
    let layout = layout(source);
    assert_eq!(layout.row(0).kind, RowKind::CodeBlock);
    assert_eq!(layout.row(2).kind, RowKind::CodeBlock);
    assert_eq!(layout.row(3).kind, RowKind::Blank);
    assert_eq!(layout.row(4).kind, RowKind::Blank);
    assert_eq!(layout.row(5).kind, RowKind::Paragraph);
}

#[test]
fn blank_lines_inside_a_code_block_stay_code() {
    let source = "```\na\n\nb\n```\n";
    let layout = layout(source);
    assert_eq!(layout.row(2).kind, RowKind::CodeBlock);
    assert!(layout.row(2).text.is_empty());
}

#[test]
fn visual_index_maps_back_to_source_rows() {
    let source = "one two three four five\n\nshort\n";
    let layout = wrapped(source, width_for_columns(9.0));
    for (row, info) in layout.rows.iter().enumerate() {
        for line in 0..info.line_count() {
            let visual = info.visual_start() + line;
            assert_eq!(layout.row_for_visual(visual), Some((row, line)));
            assert_eq!(layout.visual_for_row(row), info.visual_start());
        }
    }
}

#[test]
fn source_layout_keeps_markdown_markers_and_source_offsets() {
    let source = "# 标题\n\n- [ ] task **bold**\n| a | b |\n";
    let layout = source_layout(source, None);
    assert_eq!(layout.rows.len(), 5);
    assert_eq!(layout.row(0).text, "# 标题");
    assert_eq!(layout.row(0).kind, RowKind::Paragraph);
    assert!(!layout.row(0).readonly);
    assert_eq!(layout.row(0).spans.len(), 1);
    assert_eq!(layout.row(0).spans[0].range, 0.."# 标题".len());
    assert!(!layout.row(0).spans[0].marker);
    assert_eq!(layout.row(1).source_start(), "# 标题\n".len());
    assert_eq!(layout.row(2).source_start(), "# 标题\n\n".len());
    assert!(layout.readonly_ranges().is_empty());
    assert_eq!(layout.table_count(), 0);
    assert!(layout.rows.iter().all(|row| row.table.is_none()));
}

#[test]
fn source_layout_uses_the_enclosed_advance_for_circled_numbers() {
    let metrics = FontMetrics {
        cell: 0.5,
        space: 0.5,
        wide: 1.0,
        enclosed: 1.0,
        ..FontMetrics::default()
    };
    let layout = WysiwygLayout::build_source("①a", 1.0, metrics, None);
    let row = layout.row(0);
    assert!((row.column_at_local("①".len()) - 2.0).abs() < 1e-4);
    assert!((row.column_at_local(row.text.len()) - 3.0).abs() < 1e-4);
}

#[test]
fn source_layout_wraps_and_round_trips_caret_offsets() {
    let source = "one two three four five six seven\nsecond line";
    let layout = source_layout(source, Some(width_for_columns(10.0)));
    assert!(layout.row(0).line_count() > 1);
    for (offset, _) in source
        .char_indices()
        .chain(std::iter::once((source.len(), ' ')))
    {
        let position = layout.caret_position(offset).unwrap();
        let round_trip = layout.offset_for_line_col(position.row, position.line, position.column);
        assert_eq!(round_trip, offset, "offset {offset} via {position:?}");
    }
    assert_eq!(
        layout.visual_line_count(),
        layout
            .rows
            .iter()
            .map(|row| row.line_count())
            .sum::<usize>()
    );
}

#[test]
fn source_layout_local_edit_keeps_later_rows_in_sync() {
    let mut layout = source_layout("abc\ndef\n", None);
    let edit = layout.apply_local_edit(1..1, "X").unwrap();
    assert_eq!(layout.row(0).text, "aXbc");
    assert_eq!(layout.row(1).source_start(), 5);
    assert_eq!(layout.row(1).source_end(), 8);
    assert_eq!(edit.visual, 0);
    assert_eq!(edit.byte_delta, 1);
}

#[test]
fn source_layout_local_edit_allows_markers_and_empty_lines() {
    let mut layout = source_layout(
        "## heading

",
        None,
    );
    assert!(layout.row(0).plain);
    let marker = layout.apply_local_edit(0..0, "#").unwrap();
    assert_eq!(marker.byte_delta, 1);
    assert_eq!(layout.row(0).text, "### heading");

    let empty = layout.row(1).source_start();
    let first = layout.apply_local_edit(empty..empty, "x").unwrap();
    assert_eq!(first.byte_delta, 1);
    assert_eq!(layout.row(1).text, "x");
    assert_eq!(layout.row(1).spans.len(), 1);
    assert_eq!(layout.row(1).spans[0].range, 0..1);
    assert!(!layout.row(1).spans[0].marker);
}

#[test]
fn source_layout_selection_segments_cover_each_visual_line() {
    let source = "first line\nsecond line with more words\nthird";
    let layout = source_layout(source, Some(width_for_columns(12.0)));
    let selection = 2..source.len() - 2;
    for (row, info) in layout.rows.iter().enumerate() {
        let segments = layout.selection_segments_for_row_visible(row, &selection, &[]);
        let expected = if selection.start < info.source_end() && selection.end > info.source_start()
        {
            info.line_count()
        } else {
            0
        };
        assert_eq!(segments.len(), expected, "row {row}");
        for segment in segments {
            assert!(segment.x2 >= segment.x1);
        }
    }
}

// Test-only reference implementation: the retired per-character
// `style_line` loop. Keep it small and use it only to prove the
// range-based production path produces identical spans.
fn reference_style_line(
    text: &str,
    kind: RowKind,
    readonly: bool,
    line_start: usize,
    runs: &[LayoutInline],
) -> Box<[StyleSpan]> {
    if text.is_empty() {
        return Box::new([]);
    }
    if readonly {
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: false,

            image: None,
        }]
        .into_boxed_slice();
    }
    if kind == RowKind::CodeBlock {
        let marker = text.trim_start().starts_with("```") || text.trim_start().starts_with("~~~");
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: true,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker,

            image: None,
        }]
        .into_boxed_slice();
    }
    if kind == RowKind::Rule {
        return vec![StyleSpan {
            range: 0..text.len(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: false,
            footnote: false,
            footnote_number: None,
            url: None,
            marker: true,

            image: None,
        }]
        .into_boxed_slice();
    }

    let prefix_end = block_prefix_end(text);
    let mut run_index = runs.partition_point(|run| run.range.end <= line_start);
    let mut spans: Vec<StyleSpan> = Vec::new();
    for (local, character) in text.char_indices() {
        let offset = line_start + local;
        while run_index < runs.len() && runs[run_index].range.end <= offset {
            run_index += 1;
        }
        let run = runs
            .get(run_index)
            .filter(|run| run.range.start <= offset && offset < run.range.end);
        let mut style = run.map_or(
            StyleSpan {
                range: 0..0,
                bold: false,
                italic: false,
                strikethrough: false,
                code: false,
                link: false,
                footnote: false,
                footnote_number: None,
                url: None,
                marker: true,

                image: None,
            },
            |run| StyleSpan {
                range: 0..0,
                bold: run.bold,
                italic: run.italic,
                strikethrough: run.strikethrough,
                code: run.code,
                link: run.link_syntax,
                footnote: run.footnote.is_some(),
                footnote_number: run.footnote.as_ref().map(|footnote| footnote.number),
                url: run.link.clone(),
                marker: run.footnote.is_some() && kind != RowKind::Table,

                image: None,
            },
        );
        if style.marker {
            style.bold = false;
            style.italic = false;
            style.strikethrough = false;
            style.code = false;
            style.link = false;
            style.footnote = false;
            style.url = None;
        }
        let start = local;
        let end = local + character.len_utf8();
        style.range = start..end;
        if let Some(last) = spans.last_mut()
            && last.range.end == style.range.start
            && !(style.marker && style.range.start == prefix_end)
            && last.same_style(&style)
        {
            last.range.end = style.range.end;
        } else {
            spans.push(style);
        }
    }
    let mut spans = split_inline_code_markers(spans, text, kind);
    unmark_trailing_whitespace_markers(&mut spans, text);
    unmark_empty_heading_markers(&mut spans, text, kind);
    unmark_leading_indentation_markers(&mut spans, text, kind, 0);
    spans.into_boxed_slice()
}

#[test]
fn style_line_matches_the_per_character_reference() {
    let sources = [
        SAMPLE,
        "# *foo* bar\n- [ ] *foo* bar\n  *foo*\n> **bold** quote\nplain text\n`code` and [link](https://example.com)\n[^1] footnote\n![alt](x.png)\n- - *foo* bar\n",
        "**bold** and *italic* and ~~strike~~ and `code`\n",
        "a [link](relative.md) b [unsafe](file:///x) c\n",
        "   leading indent *foo* trailing  \n\n#\n- [ ]\n",
    ];
    for source in sources {
        let doc = markdown::parse(source);
        let block_spans = layout_parts(source, &doc);
        let layout = WysiwygLayout::build(source, &doc);
        for row in &layout.rows {
            let line_runs = block_spans
                .block_spans
                .iter()
                .filter(|span| {
                    span.range.start <= row.source_end() && span.range.end > row.source_start()
                })
                .filter_map(|span| {
                    span.runs
                        .as_ref()
                        .map(|runs| (span.range.end - span.range.start, runs.clone()))
                })
                .min_by_key(|(len, _)| *len)
                .map(|(_, runs)| runs);
            let runs = line_runs.as_deref().unwrap_or(&[]);
            let expected =
                reference_style_line(&row.text, row.kind, row.readonly, row.source_start(), runs);
            let actual = style_line(
                &row.text,
                row.kind,
                row.readonly,
                row.source_start(),
                runs,
                0,
                false,
            );
            assert_eq!(
                actual.as_ref(),
                expected.as_ref(),
                "style mismatch for line {:?} ({:?})",
                row.text,
                row.kind
            );
        }
    }

    let inline = |range: std::ops::Range<usize>,
                  bold: bool,
                  italic: bool,
                  code: bool,
                  link_syntax: bool,
                  url: Option<&str>| LayoutInline {
        range,
        bold,
        italic,
        strikethrough: false,
        code,
        link: url.map(|url| Arc::new(LinkTarget::external(url))),
        link_syntax,
        footnote: None,
        image: None,
    };
    let cases: Vec<(&str, usize, Vec<LayoutInline>)> = vec![
        (
            "abcdef",
            10,
            vec![inline(8..14, false, false, false, false, None)],
        ),
        (
            "abcdef",
            10,
            vec![inline(8..11, true, false, false, false, None)],
        ),
        (
            "**bold**",
            0,
            vec![inline(2..6, true, false, false, false, None)],
        ),
        (
            "a`code`b",
            0,
            vec![inline(1..7, false, false, true, false, None)],
        ),
        (
            "x [^1] y",
            0,
            vec![inline(0..7, false, false, false, false, None)],
        ),
        (
            "overlap text",
            0,
            vec![
                inline(0..7, true, false, false, false, None),
                inline(3..11, false, true, false, false, None),
            ],
        ),
        (
            "a [link](https://example.com) b",
            0,
            vec![
                inline(2..7, false, false, false, true, Some("https://example.com")),
                inline(
                    8..27,
                    false,
                    false,
                    false,
                    true,
                    Some("https://example.com"),
                ),
            ],
        ),
    ];
    for (text, line_start, mut runs) in cases {
        runs.sort_by_key(|run| run.range.start);
        let expected = reference_style_line(text, RowKind::Paragraph, false, line_start, &runs);
        let actual = style_line(text, RowKind::Paragraph, false, line_start, &runs, 0, false);
        assert_eq!(
            actual.as_ref(),
            expected.as_ref(),
            "style mismatch for {text:?}"
        );
    }
}

// Test-only reference implementation: the retired grapheme-based wrap
// loop. It is the cross-check for the tokenized production path.
fn reference_can_break_between(previous: &str, current: &str, current_width: f32) -> bool {
    let previous_is_space = previous.chars().all(char::is_whitespace);
    let current_is_space = current.chars().all(char::is_whitespace);
    let current_is_wide = current_width > 1.0 + 0.001;
    let current_is_closing = current
        .chars()
        .next()
        .is_some_and(is_cjk_line_start_forbidden);
    let previous_is_closing = previous
        .chars()
        .next()
        .is_some_and(is_cjk_line_start_forbidden);
    let previous_is_opening = previous
        .chars()
        .next()
        .is_some_and(is_cjk_line_end_forbidden);
    !current_is_space
        && !current_is_closing
        && !previous_is_opening
        && (previous_is_space || current_is_wide || previous_is_closing)
}

// Intentional `Vec<Range>` payloads; the lint targets accidental whole-range inits.
#[allow(clippy::single_range_in_vec_init)]
fn reference_wrap_ranges(
    text: &str,
    columns: f32,
    max_columns: f32,
    break_words: bool,
    mask: &WrapMask,
    metrics: &FontMetrics,
) -> Vec<std::ops::Range<usize>> {
    let max_columns = max_columns.max(1.0);
    if text.is_empty() {
        return vec![0..0];
    }
    let hidden_columns: f32 = mask
        .hidden
        .iter()
        .map(|range| {
            let start = range.start.min(text.len());
            let end = range.end.min(text.len()).max(start);
            columns_of(&text[start..end], metrics)
        })
        .sum();
    if (columns - hidden_columns).max(0.0) <= max_columns + 0.01 {
        return vec![0..text.len()];
    }

    let mut ranges = Vec::new();
    let mut line_start = 0usize;
    let mut line_columns = 0.0f32;
    let mut last_break: Option<(usize, f32)> = None;
    let mut previous: Option<&str> = None;
    let mut hidden_index = 0usize;
    let mut atomic_index = 0usize;
    let mut anywhere_index = 0usize;
    for (start, grapheme) in text.grapheme_indices(true) {
        let end = start + grapheme.len();
        hidden_index = advance_range_index(&mask.hidden, hidden_index, start);
        let hidden_here = mask
            .hidden
            .get(hidden_index)
            .is_some_and(|range| range.start <= start && end <= range.end);
        if hidden_here {
            continue;
        }
        let width = grapheme_columns(grapheme, metrics);
        atomic_index = advance_range_index(&mask.atomic, atomic_index, start);
        let inside_atomic = mask
            .atomic
            .get(atomic_index)
            .is_some_and(|range| range.start < start && start < range.end);
        anywhere_index = advance_range_index(&mask.break_anywhere, anywhere_index, start);
        let inside_anywhere = mask
            .break_anywhere
            .get(anywhere_index)
            .is_some_and(|range| range.start < start && start < range.end);
        let boundary_here = (break_words && start > line_start && !inside_atomic)
            .then(|| {
                if inside_anywhere {
                    Some((start, line_columns))
                } else {
                    previous
                        .filter(|previous| reference_can_break_between(previous, grapheme, width))
                        .map(|_| (start, line_columns))
                }
            })
            .flatten();
        if boundary_here.is_some() {
            last_break = boundary_here;
        }
        if start > line_start && line_columns + width > max_columns + 0.01 {
            let candidate = last_break.filter(|(position, _)| *position > line_start);
            if let Some((break_at, break_columns)) = candidate {
                ranges.push(line_start..break_at);
                line_start = break_at;
                line_columns = (line_columns - break_columns).max(0.0);
                last_break = boundary_here
                    .filter(|(position, _)| *position > line_start)
                    .map(|(position, _)| (position, line_columns));
            } else if grapheme
                .chars()
                .next()
                .is_some_and(is_cjk_line_start_forbidden)
                || (grapheme.chars().all(char::is_whitespace) && line_columns > max_columns + 0.01)
            {
                last_break = None;
            } else {
                ranges.push(line_start..start);
                line_start = start;
                line_columns = 0.0;
                last_break = None;
            }
        }
        line_columns += width;
        previous = Some(grapheme);
    }
    ranges.push(line_start..text.len());
    ranges
}

#[test]
fn word_selection_skips_markdown_markers() {
    let source = "**粗体** plain [链接](https://example.com) `代码`\n";
    let rich = layout(source);
    let row = rich.row(0);
    let cjk = row.text.find("粗体").unwrap();
    assert_eq!(word_range_excluding_markers(&row, cjk + 1), 2..8);
    // Selecting from either end of the word never absorbs the markers.
    assert_eq!(word_range_excluding_markers(&row, 0), 2..8);
    assert_eq!(word_range_excluding_markers(&row, 8), 2..8);
    let plain = row.text.find("plain").unwrap();
    assert_eq!(
        word_range_excluding_markers(&row, plain + 1),
        plain..plain + "plain".len()
    );
    let link = row.text.find("链接").unwrap();
    assert_eq!(
        word_range_excluding_markers(&row, link + 1),
        link..link + "链接".len()
    );
    let code = row.text.find("代码").unwrap();
    assert_eq!(
        word_range_excluding_markers(&row, code + 1),
        code..code + "代码".len()
    );

    // Table chrome and inline syntax are markers too, so a double-click in
    // a cell stays inside that cell and inside the clicked run.
    let table = "| **a** | b |\n| - | - |\n| one | two |\n";
    let table = layout(table);
    let header = table.row(0);
    let a = header.text.find('a').unwrap();
    assert_eq!(word_range_excluding_markers(&header, a), a..a + 1);
    let b = header.text.find('b').unwrap();
    assert_eq!(word_range_excluding_markers(&header, b), b..b + 1);
    let body = table.row(2);
    let two = body.text.find("two").unwrap();
    assert_eq!(
        word_range_excluding_markers(&body, two + 1),
        two..two + "two".len()
    );

    // Plain prose keeps the old whitespace-delimited range (including
    // adjacent punctuation) and Source rows keep their raw source bytes.
    let prose = layout("hello, world\n");
    let row = prose.row(0);
    assert_eq!(word_range_excluding_markers(&row, 1), 0..6);
    let source = WysiwygLayout::build_source("**bold**\n", 1.0, FontMetrics::default(), None);
    assert_eq!(word_range_excluding_markers(&source.row(0), 3), 0..8);
}

#[test]
fn word_motion_skips_markdown_markers() {
    let source = "**bold** tail";
    let bold = layout(source);
    assert_eq!(bold.move_caret(source, 2, CaretMotion::WordRight), 6);
    assert_eq!(bold.move_caret(source, 6, CaretMotion::WordRight), 13);
    assert_eq!(bold.move_caret(source, 13, CaretMotion::WordLeft), 9);
    assert_eq!(bold.move_caret(source, 9, CaretMotion::WordLeft), 2);
    assert_eq!(bold.move_caret(source, 2, CaretMotion::WordLeft), 2);

    let source = "[text](url) after";
    let link = layout(source);
    assert_eq!(link.move_caret(source, 1, CaretMotion::WordRight), 5);
    assert_eq!(link.move_caret(source, 5, CaretMotion::WordRight), 17);
    assert_eq!(link.move_caret(source, 17, CaretMotion::WordLeft), 12);
    assert_eq!(link.move_caret(source, 12, CaretMotion::WordLeft), 1);
}

#[test]
fn selection_preedit_over_styled_text_keeps_the_closing_marker() {
    let mut layout = layout("~~文本~~");
    assert!(
        layout.apply_local_preedit(2..8, "nihao").is_some(),
        "selection preview must replace the visible run"
    );
    assert_eq!(layout.row(0).text, "~~nihao~~");
    assert_eq!(
        layout.row(0).spans.last().map(|span| span.range.clone()),
        Some(7..9),
        "the closing marker must stay after the replacement run"
    );

    // Replacing the preview run with the original selection text reverses
    // the preview without collapsing the row to marker-only.
    assert!(
        layout.apply_local_preedit(2..7, "文本").is_some(),
        "selection preview must reverse locally"
    );
    assert_eq!(layout.row(0).text, "~~文本~~");
    assert_eq!(
        layout.row(0).spans.last().map(|span| span.range.clone()),
        Some(8..10)
    );
}

#[test]
fn selection_preedit_over_other_inline_styles_keeps_markers() {
    for (source, selection, expected) in [
        ("**abc**", 2..5, "**nihao**"),
        ("*abc*", 1..4, "*nihao*"),
        ("***abc***", 3..6, "***nihao***"),
        ("`abc`", 1..4, "`nihao`"),
        ("[abc](url)", 1..4, "[nihao](url)"),
        ("# abc #", 2..5, "# nihao #"),
        ("- **abc**", 4..7, "- **nihao**"),
        ("> ~~abc~~", 4..7, "> ~~nihao~~"),
    ] {
        let mut layout = layout(source);
        assert!(
            layout.apply_local_preedit(selection, "nihao").is_some(),
            "selection preview must stay local: {source:?}"
        );
        assert_eq!(layout.row(0).text, expected);
        assert!(
            spans_cover_text(&layout.row(0).spans, layout.row(0).text.len()),
            "preview spans must cover the row: {source:?}"
        );
        let marker_end = layout
            .row(0)
            .spans
            .iter()
            .rposition(|span| span.marker)
            .map(|index| layout.row(0).spans[index].range.end);
        assert_eq!(
            marker_end,
            Some(layout.row(0).text.len()),
            "closing marker must stay after the run: {source:?}"
        );
    }
}

#[test]
fn preedit_near_inline_markers_stays_inline_and_reverses() {
    // A collapsed composition near `[`, `]`, `*`, backticks or link
    // destinations must stay in the temporary layout so the following
    // text moves instead of being covered by the overlay fallback.
    let cases: &[(&str, usize)] = &[
        ("[abc](url) after", 0),
        ("[abc](url) after", 5),
        ("[abc](url) after", 6),
        ("[abc](url) after", 10),
        ("before [abc](url) after", 7),
        ("before [abc](url) after", 12),
        ("before [abc](url) after", 17),
        ("**bold** after", 0),
        ("**bold** after", 1),
        ("**bold** after", 7),
        ("**bold** after", 8),
        ("**bold**", 0),
        ("**bold**", 8),
        ("before **bold** after", 7),
        ("before **bold** after", 14),
        ("before **bold** after", 15),
        ("`code` after", 0),
        ("`code` after", 6),
        ("[ref]: destination", 0),
        ("[ref]: destination", 5),
        ("见 [链接](https://example.com) 后续文字", 4),
        ("见 [链接](https://example.com) 后续文字", 12),
        ("见 [链接](https://example.com) 后续文字", 33),
        ("a[^note] b **bold**", 2),
        ("a[^note] b **bold**", 7),
        ("前![alt](pic.png)后 after", 4),
        ("前![alt](pic.png)后 after", 17),
    ];
    for &(source, local) in cases {
        let original = layout(source);
        let row_index = 0;
        let row = original.row(row_index);
        let at = row.source_start() + local;
        let mut expected: String = row.text[..local].to_owned();
        expected.push('n');
        expected.push_str(&row.text[local..]);

        // Real edits re-parse the bounded leaf window; only the temporary
        // preview takes the marker-placeholder shortcut.
        let expected_incremental = source != "[ref]: destination";
        assert_eq!(
            apply_local_or_compare(source, at..at, "n"),
            expected_incremental,
            "real edit near a marker: {source:?} @ {local}"
        );

        let mut preview = layout(source);
        assert!(
            preview.apply_local_preedit(at..at, "n").is_some(),
            "preedit must stay inline: {source:?} @ {local}"
        );
        assert_eq!(
            preview.row(row_index).text,
            expected,
            "{source:?} @ {local}"
        );
        assert!(
            spans_cover_text(&preview.row(row_index).spans, expected.len()),
            "preview spans must cover the row: {source:?} @ {local}"
        );

        assert!(
            preview.apply_local_preedit(at..at + 1, "").is_some(),
            "preedit reversal must stay local: {source:?} @ {local}"
        );
        assert_eq!(
            preview.row(row_index).text,
            row.text,
            "{source:?} @ {local}"
        );
        assert!(
            spans_cover_text(&preview.row(row_index).spans, row.text.len()),
            "reversed spans must cover the row: {source:?} @ {local}"
        );
        assert_eq!(
            preview.row(row_index).spans,
            row.spans,
            "reversal must restore the original spans: {source:?} @ {local}"
        );
    }
}

#[test]
fn preedit_updates_inside_a_link_marker_stay_inline() {
    let source = "[abc](url) after";
    let original = layout(source);
    let mut preview = layout(source);
    let at = source.find("(").expect("link destination");

    assert!(preview.apply_local_preedit(at..at, "ni").is_some());
    assert_eq!(preview.row(0).text, "[abc]ni(url) after");
    let marker = preview.rows[0]
        .spans
        .iter()
        .find(|span| span.marker && span.range.start <= at && at + 2 <= span.range.end)
        .expect("composition stays inside the extended marker span");
    assert_eq!(&preview.row(0).text[marker.range.clone()], "]ni(url)");

    // Appending and replacing the candidate keep the composition folded into
    // the same marker span instead of falling back mid-composition.
    assert!(preview.apply_local_preedit(at + 2..at + 2, "h").is_some());
    assert_eq!(preview.row(0).text, "[abc]nih(url) after");
    assert!(preview.apply_local_preedit(at..at + 3, "你好").is_some());
    assert_eq!(preview.row(0).text, "[abc]你好(url) after");
    assert!(spans_cover_text(
        &preview.row(0).spans,
        preview.row(0).text.len()
    ));

    let replaced_len = "你好".len();
    assert!(
        preview
            .apply_local_preedit(at..at + replaced_len, "")
            .is_some()
    );
    assert_eq!(preview.row(0).text, source);
    assert_eq!(preview.row(0).spans, original.row(0).spans);
}

#[test]
fn preedit_keeps_inline_layout_after_revealed_inline_markers() {
    for (source, local) in [
        ("# **bold** after", 2),
        ("- **bold** after", 2),
        ("> **bold** after", 2),
        ("> **bold** after", 1),
    ] {
        let original = layout(source);
        let at = original.row(0).source_start() + local;
        let mut expected = original.row(0).text.clone();
        expected.insert(local, 'n');
        let mut preview = layout(source);
        assert!(
            preview.apply_local_preedit(at..at, "n").is_some(),
            "preedit must stay inline after a block prefix: {source:?} @ {local}"
        );
        assert_eq!(preview.row(0).text, expected, "{source:?} @ {local}");
        assert!(preview.apply_local_preedit(at..at + 1, "").is_some());
        assert_eq!(preview.row(0).text, source, "{source:?} @ {local}");
        assert!(
            spans_cover_text(&preview.row(0).spans, source.len()),
            "reversed spans must cover the row: {source:?} @ {local}"
        );
    }
}

#[test]
fn empty_marker_preview_works_inside_lines_and_block_prefixes() {
    for (source, at, expected) in [
        ("a~~~~b", 3, "a~~中~~b"),
        ("a****b", 3, "a**中**b"),
        ("a**b", 2, "a*中*b"),
        ("a``b", 2, "a`中`b"),
        ("# ~~~~", 4, "# ~~中~~"),
        ("- ~~~~", 4, "- ~~中~~"),
        ("> ~~~~", 4, "> ~~中~~"),
    ] {
        let mut preview = layout(source);
        assert!(
            preview.apply_local_preedit(at..at, "中").is_some(),
            "inline placeholder preview must stay local: {source:?}"
        );
        assert_eq!(preview.row(0).text, expected);
        assert!(
            spans_cover_text(&preview.row(0).spans, preview.row(0).text.len()),
            "preview spans must cover the row: {source:?}"
        );
        let run = preview.rows[0]
            .spans
            .iter()
            .find(|span| &preview.row(0).text[span.range.clone()] == "中")
            .expect("typed run");
        assert!(
            run.bold || run.italic || run.strikethrough || run.code,
            "typed run keeps the placeholder style: {source:?}"
        );

        assert!(
            apply_local_or_compare(source, at..at, "中"),
            "real edit must keep the placeholder style: {source:?}"
        );
    }
}

#[test]
fn spaced_empty_marker_pair_previews_inline() {
    for (source, at, expected) in [
        ("~~ ~~", 2, "~~中 ~~"),
        ("~~ ~~", 3, "~~ 中~~"),
        ("** **", 2, "**中 **"),
    ] {
        let mut preview = layout(source);
        assert!(
            preview.apply_local_preedit(at..at, "中").is_some(),
            "spaced placeholder preview must stay inline: {source:?}"
        );
        assert_eq!(preview.row(0).text, expected);
        let run = preview.rows[0]
            .spans
            .iter()
            .find(|span| &preview.row(0).text[span.range.clone()] == "中")
            .expect("typed run");
        assert!(!run.marker);
        assert!(
            run.bold || run.strikethrough,
            "typed run keeps the placeholder style: {source:?}"
        );

        // The controller path re-parses the bounded leaf window, so a
        // spaced pair that GFM does not recognize stays literal plain
        // text after commit and matches a full rebuild.
        assert!(
            apply_local_or_compare(source, at..at, "中"),
            "spaced placeholder edit should stay incremental: {source:?}"
        );
    }
}

#[test]
fn edit_at_the_end_of_an_inline_run_keeps_the_closing_marker() {
    // The caret can sit at the end of the styled run, directly before
    // `~~`, `**`, a closing backtick or `](...)`. The local edit must
    // extend that run instead of falling back to the overlay and covering
    // the marker.
    for (source, at, expected) in [
        ("~~abc~~", 5, "~~abcnihao~~"),
        ("**abc**", 5, "**abcnihao**"),
        ("*abc*", 4, "*abcnihao*"),
        ("***abc***", 6, "***abcnihao***"),
        ("`abc`", 4, "`abcnihao`"),
        ("[abc](url)", 4, "[abcnihao](url)"),
        ("# abc #", 5, "# abcnihao #"),
        ("- **abc**", 7, "- **abcnihao**"),
        ("> ~~abc~~", 7, "> ~~abcnihao~~"),
    ] {
        let mut layout = layout(source);
        let edit = layout
            .apply_local_edit(at..at, "nihao")
            .unwrap_or_else(|| panic!("run-end edit must stay local: {source:?}"));
        assert_eq!(layout.row(0).text, expected);
        assert!(edit.byte_delta == "nihao".len() as isize);
        assert!(
            layout
                .row(0)
                .spans
                .iter()
                .any(|span| span.marker && span.range.end == expected.len()),
            "closing marker must remain the final span: {source:?}"
        );
    }
}

#[test]
// The mask vectors intentionally hold concrete source ranges.
#[allow(clippy::single_range_in_vec_init)]
fn wrap_ranges_match_the_grapheme_reference() {
    let metrics = FontMetrics::default();
    let texts = [
        "",
        "hello world this is a long line with spaces",
        "https://example.com/a/very/long/path?with=query",
        "这是第 1 段，包含 **粗体**、*斜体*、`代码` 与 [链接](https://example.com/1)。",
        "。。。。。，。，。",
        "（开头）结尾。",
        "e\u{301}e\u{301}e\u{301}e\u{301}",
        "🙂🙂🙂🙂🙂🙂🙂🙂",
        "👨‍👩‍👧‍👦👨‍👩‍👧‍👦",
        "🇨🇳🇺🇸🇯🇵",
        "❤️❤️❤️",
        "한글 자모 각각",
        "a\tb\tc\td\te",
        "  leading and trailing  ",
        "supercalifragilisticexpialidocious",
        "中文English混合 long words 和 URLs https://example.com/abc/def",
    ];
    for text in texts {
        let columns = columns_of(text, &metrics);
        let boundaries: Vec<usize> = text
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(text.len()))
            .collect();
        let boundary = |index: usize| boundaries[index.min(boundaries.len() - 1)];
        let masks = if text.is_empty() {
            vec![WrapMask::default()]
        } else {
            let second = boundary(1);
            let third = boundary(2.min(boundaries.len() - 1));
            let fourth = boundary(3.min(boundaries.len() - 1));
            vec![
                WrapMask::default(),
                WrapMask {
                    hidden: vec![boundary(0)..second],
                    ..WrapMask::default()
                },
                WrapMask {
                    atomic: vec![boundary(0)..third],
                    ..WrapMask::default()
                },
                WrapMask {
                    break_anywhere: vec![boundary(0)..fourth],
                    ..WrapMask::default()
                },
                WrapMask {
                    hidden: vec![boundary(0)..second],
                    atomic: vec![second..third],
                    break_anywhere: vec![third..fourth],
                    ..WrapMask::default()
                },
            ]
        };
        for max_columns in [1.0, 2.5, 5.0, 11.0, 30.0, 80.0] {
            for break_words in [true, false] {
                for mask in &masks {
                    let expected = reference_wrap_ranges(
                        text,
                        columns,
                        max_columns,
                        break_words,
                        mask,
                        &metrics,
                    );
                    let actual =
                        wrap_ranges(text, columns, max_columns, break_words, mask, &metrics);
                    let actual: Vec<std::ops::Range<usize>> =
                        actual.iter().map(|line| line.start..line.end).collect();
                    assert_eq!(
                        actual, expected,
                        "wrap mismatch for {text:?} width={max_columns} break_words={break_words} mask={mask:?}"
                    );
                }
            }
        }
    }
}
