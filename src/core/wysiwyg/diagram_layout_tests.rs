use super::*;
use crate::core::markdown;

const DIAGRAM: &str = "```mermaid\nflowchart LR\n    A[开始] --> B{判断}\n    B --> C[结束]\n```\n";

fn layout(source: &str) -> WysiwygLayout {
    WysiwygLayout::build(source, &markdown::parse(source))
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

#[test]
fn mermaid_block_collapses_into_a_diagram_card_when_inactive() {
    let layout = layout(DIAGRAM);
    assert!(layout.has_diagrams());
    let opening = layout.row(0);
    assert!(opening.line_height > 40.0);
    assert_eq!(opening.height, opening.line_height);
    assert!(layout.diagram_display(0).is_some());
    for index in 1..=3 {
        assert!(layout.diagram_hidden_member(index), "row {index} hidden");
        assert!(layout.row(index).hidden);
        assert_eq!(layout.row(index).height, 0.0);
        assert!(layout.diagram_display(index).is_none());
    }
    assert_eq!(
        layout.row(0).height,
        layout.diagram_display(0).unwrap().geometry.card_height
    );
    assert!(
        layout
            .diagram_display(0)
            .unwrap()
            .scene
            .labels
            .iter()
            .any(|label| label.text == "开始")
    );
}

#[test]
fn caret_inside_diagram_expands_source_and_leaving_collapses() {
    let source = DIAGRAM;
    let mut layout = layout(source);
    let inside = source.find("A[").unwrap();
    let position = layout.caret_position(inside).unwrap();
    assert!(
        layout.diagram_focus_would_change(Some((position.row, position.local)), &(inside..inside))
    );
    assert!(layout.set_active_caret(position.row, position.local));
    assert!(layout.diagram_display(0).is_none());
    for index in 0..=3 {
        let row = layout.row(index);
        assert!(!row.hidden, "row {index} visible while editing");
        assert!(row.line_height < 40.0);
        assert_eq!(row.height, row.line_height * row.line_count() as f32);
    }

    let eof = source.len();
    let position = layout.caret_position(eof).unwrap();
    assert!(layout.diagram_focus_would_change(Some((position.row, position.local)), &(eof..eof)));
    layout.set_active_caret(position.row, position.local);
    assert!(layout.diagram_display(0).is_some());
    for index in 1..=3 {
        assert!(layout.row(index).hidden);
    }
}

#[test]
fn selection_spanning_diagram_expands_it_without_a_caret_inside() {
    let mut layout = layout(DIAGRAM);
    let eof = DIAGRAM.len();
    let position = layout.caret_position(eof).unwrap();
    let affected = layout.set_marker_focus(Some((position.row, position.local)), 0..eof);
    assert!(!affected.is_empty());
    assert!(layout.diagram_display(0).is_none());
    assert!(!layout.row(1).hidden);

    layout.set_marker_focus(None, 0..0);
    assert!(layout.diagram_display(0).is_some());
    assert!(layout.row(1).hidden);
}

#[test]
fn read_only_preview_keeps_the_diagram_rendered() {
    let source = DIAGRAM;
    let mut layout = layout(source);
    let inside = source.find("A[").unwrap();
    let position = layout.caret_position(inside).unwrap();
    layout.set_active_caret(position.row, position.local);
    assert!(layout.diagram_display(0).is_none());
    layout.set_read_only(true);
    assert!(layout.diagram_display(0).is_some());
    assert!(layout.row(1).hidden);
}

#[test]
fn invalid_or_unsupported_mermaid_falls_back_to_plain_code_rows() {
    for source in [
        "```mermaid\nxychart-beta\ntitle demo\n```\n",
        "```mermaid\nflowchart TD\nsubgraph x\nA-->B\nend\n```\n",
        "```mermaid\nA -x-> B\n```\n",
        "```mermaid\n\n```\n",
    ] {
        let layout = layout(source);
        assert!(!layout.has_diagrams(), "must fall back: {source:?}");
        assert!(layout.diagram_display(0).is_none());
        assert!(!layout.row(1).hidden);
        assert_eq!(layout.row(0).kind, RowKind::CodeBlock);
    }
}

#[test]
fn other_mermaid_diagram_types_collapse_into_cards() {
    let source = "```mermaid\nsequenceDiagram\n    participant U as 用户\n    U->>U: 记录\n```\n";
    let layout = layout(source);
    assert!(layout.has_diagrams());
    assert!(layout.diagram_display(0).is_some());
    assert!(
        layout
            .diagram_display(0)
            .unwrap()
            .scene
            .labels
            .iter()
            .any(|label| label.text.contains("用户"))
    );
    assert!(layout.row(1).hidden);
}

#[test]
fn containers_indented_and_empty_fences_stay_code_blocks() {
    for source in [
        "> ```mermaid\n> flowchart TD\n> A-->B\n> ```\n",
        "-   ```mermaid\n    flowchart TD\n    A-->B\n    ```\n",
        "    ```mermaid\n    flowchart TD\n    A-->B\n    ```\n",
        "```rust\nflowchart TD\nA-->B\n```\n",
    ] {
        let layout = layout(source);
        assert!(!layout.has_diagrams(), "must stay code: {source:?}");
    }
    let mixed_case = layout("```Mermaid\nflowchart TD\nA-->B\n```\n");
    assert!(mixed_case.has_diagrams());
}

#[test]
fn rewrap_recomputes_the_card_height_without_changing_source_mapping() {
    let mut layout = wrapped(DIAGRAM, 900.0);
    let narrow = layout.diagram_display(0).unwrap().geometry;
    assert!(layout.rewrap(Some(260.0)));
    let wide = layout.diagram_display(0).unwrap().geometry;
    assert!(wide.card_width < narrow.card_width);
    assert!(wide.scale <= narrow.scale);
    assert!(wide.card_height.is_finite() && wide.card_height > 0.0);
    assert_eq!(layout.row(0).line_height, wide.card_height);
    assert_eq!(layout.row(0).text, "```mermaid");
    assert!(layout.row(1).hidden);
    assert!(layout.rewrap(None));
    let natural = layout.diagram_display(0).unwrap().geometry;
    assert!(natural.card_width <= DIAGRAM_MAX_WIDTH + 0.01);
    assert!(layout.row(0).height.is_finite());
}

#[test]
fn real_edits_in_a_diagram_document_fall_back_to_a_full_rebuild() {
    let mut layout = layout(DIAGRAM);
    assert!(layout.apply_local_edit(0..0, "x").is_none());
    let body = DIAGRAM.find("A[").unwrap();
    assert!(layout.apply_local_edit(body..body, "x").is_none());
    // Fence delimiter rows keep the overlay fallback for previews too.
    assert!(layout.apply_local_preedit(0..0, "x").is_none());
    // A preview newline can change row indices, so it also falls back.
    assert!(layout.apply_local_preedit(body..body, "x\n").is_none());
}

#[test]
fn preedit_in_prose_around_a_diagram_stays_local_and_reverses() {
    let source = "前置中文后面的文字\n\n```mermaid\nflowchart LR\n    A[开始] --> B{判断}\n    B --> C[结束]\n```\n\n后续中文后面的文字\n";
    let mut layout = layout(source);
    let opening = layout.diagrams[0].opening_row;
    let diagram_source = layout.diagrams[0].source.clone();
    assert!(layout.diagram_display(opening).is_some());

    let at = source.find("后面的文字").expect("first prose caret");
    let position = layout.caret_position(at).expect("prose caret");
    layout.set_marker_focus(Some((position.row, position.local)), at..at);
    let original_row = layout.row(position.row).text.clone();
    let local = at - layout.row(position.row).source_start();
    let mut with_preedit = original_row.clone();
    with_preedit.insert_str(local, "zhongwen");

    layout
        .apply_local_preedit(at..at, "zhongwen")
        .expect("prose preview before a diagram stays local");
    assert_eq!(layout.row(position.row).text, with_preedit);
    assert_eq!(
        layout.diagrams[0].source.start,
        diagram_source.start + "zhongwen".len()
    );
    assert_eq!(
        layout.diagrams[0].source.end,
        diagram_source.end + "zhongwen".len()
    );
    assert!(layout.diagram_display(opening).is_some());

    layout
        .apply_local_preedit(at..at + "zhongwen".len(), "")
        .expect("reverse preview before a diagram");
    assert_eq!(layout.row(position.row).text, original_row);
    assert_eq!(layout.diagrams[0].source, diagram_source);

    let after = source.rfind("后面的文字").expect("second prose caret");
    let position = layout.caret_position(after).expect("after caret");
    layout.set_marker_focus(Some((position.row, position.local)), after..after);
    let after_row = layout.row(position.row).text.clone();
    layout
        .apply_local_preedit(after..after, "zhongwen")
        .expect("prose preview after a diagram stays local");
    assert_eq!(layout.diagrams[0].source, diagram_source);
    layout
        .apply_local_preedit(after..after + "zhongwen".len(), "")
        .expect("reverse preview after a diagram");
    assert_eq!(layout.diagrams[0].source, diagram_source);
    assert_eq!(layout.row(position.row).text, after_row);
}

#[test]
fn preedit_inside_an_expanded_diagram_shifts_its_source_range_and_reverses() {
    let mut layout = layout(DIAGRAM);
    let diagram_source = layout.diagrams[0].source.clone();
    let at = DIAGRAM.find("A[").expect("diagram body");
    let position = layout.caret_position(at).expect("diagram caret");
    layout.set_marker_focus(Some((position.row, position.local)), at..at);
    assert!(layout.diagram_display(0).is_none());
    let original_row = layout.row(position.row).text.clone();
    let local = at - layout.row(position.row).source_start();
    let mut with_preedit = original_row.clone();
    with_preedit.insert(local, 'x');

    layout
        .apply_local_preedit(at..at, "x")
        .expect("preview inside an expanded diagram stays local");
    assert_eq!(layout.row(position.row).text, with_preedit);
    assert_eq!(layout.diagrams[0].source.start, diagram_source.start);
    assert_eq!(layout.diagrams[0].source.end, diagram_source.end + 1);
    assert!(layout.diagram_display(0).is_none());

    layout
        .apply_local_preedit(at..at + 1, "")
        .expect("reverse preview inside an expanded diagram");
    assert_eq!(layout.row(position.row).text, original_row);
    assert_eq!(layout.diagrams[0].source, diagram_source);
}

#[test]
fn source_mode_layout_never_renders_diagrams() {
    let source = DIAGRAM;
    let source_layout = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
    assert!(!source_layout.has_diagrams());
    for index in 0..4 {
        assert!(!source_layout.row(index).hidden);
        assert!(source_layout.diagram_display(index).is_none());
    }
}
