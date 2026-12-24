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
fn edits_in_a_diagram_document_fall_back_to_a_full_rebuild() {
    let mut layout = layout(DIAGRAM);
    assert!(layout.apply_local_edit(0..0, "x").is_none());
    assert!(layout.apply_local_preedit(0..0, "x").is_none());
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
