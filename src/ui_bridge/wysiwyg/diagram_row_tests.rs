use super::*;

const DIAGRAM: &str = "```mermaid\nflowchart LR\n    A[开始] --> B{判断}\n    B --> C[结束]\n```\n";

fn layout(source: &str) -> WysiwygLayout {
    WysiwygLayout::build(source, &markdown::parse(source))
}

fn row_text(row: &RichRow) -> String {
    row.spans.iter().map(|span| span.text.to_string()).collect()
}

#[test]
fn inactive_mermaid_block_builds_a_diagram_card_and_zero_height_body_rows() {
    let source = DIAGRAM;
    let layout = layout(source);
    let mut cache = ImageCache::default();
    let card = build_row(&layout, 0, 0, &(0..0), 99, 0, None, &mut cache);
    assert!(card.diagram_card);
    assert!(!card.code_block);
    assert_eq!(row_text(&card), "");
    assert_eq!(card.height, layout.row(0).line_height);
    assert!(card.diagram_card_height > 40.0);
    assert!(!card.diagram_node_commands.is_empty());
    assert!(!card.diagram_edge_commands.is_empty());
    assert!(!card.diagram_edge_fill_commands.is_empty());
    assert!(card.diagram_labels.iter().count() >= 3);
    assert!(card.diagram_viewbox_width > 0.0);
    for index in 1..=3 {
        let hidden = build_row(&layout, index, 0, &(0..0), 99, 0, None, &mut cache);
        assert_eq!(hidden.height, 0.0, "row {index}");
        assert!(!hidden.diagram_card);
        assert_eq!(row_text(&hidden), "");
    }
}

#[test]
fn caret_inside_mermaid_block_reveals_the_fenced_source_rows() {
    let source = DIAGRAM;
    let mut layout = layout(source);
    let inside = source.find("A[").unwrap();
    let position = layout.caret_position(inside).unwrap();
    layout.set_active_caret(position.row, position.local);
    let mut cache = ImageCache::default();
    let opening = build_row(
        &layout,
        0,
        0,
        &(inside..inside),
        position.row,
        position.local,
        None,
        &mut cache,
    );
    assert!(!opening.diagram_card);
    assert!(opening.code_block);
    assert_eq!(opening.height, layout.row(0).line_height);
    assert!(opening.height < 40.0);
    let body = build_row(
        &layout,
        1,
        0,
        &(inside..inside),
        position.row,
        position.local,
        None,
        &mut cache,
    );
    assert!(!body.diagram_card);
    assert!(body.height > 0.0);
    assert!(row_text(&body).contains("flowchart LR"));
}

#[test]
fn non_flowchart_mermaid_diagrams_build_cards_with_labels() {
    let sources = [
        (
            "```mermaid\npie title 占比\n    \"A\" : 60\n    \"B\" : 40\n```\n",
            4usize,
        ),
        (
            "```mermaid\ngitGraph\n    commit\n    branch test\n    checkout test\n    commit\n    checkout main\n    merge test\n```\n",
            0,
        ),
    ];
    for (source, palette_fills) in sources {
        let layout = layout(source);
        let mut cache = ImageCache::default();
        let card = build_row(&layout, 0, 0, &(0..0), 99, 0, None, &mut cache);
        assert!(card.diagram_card, "must render card: {source:?}");
        assert_eq!(card.diagram_palette_fills.iter().count(), palette_fills);
        if palette_fills == 0 {
            assert!(!card.diagram_node_commands.is_empty());
        } else {
            assert!(card.diagram_node_commands.is_empty());
        }
        assert!(card.diagram_labels.iter().count() >= 2);
        let body = build_row(&layout, 1, 0, &(0..0), 99, 0, None, &mut cache);
        assert_eq!(body.height, 0.0);
    }
}

#[test]
fn read_only_preview_keeps_the_diagram_card_rendered() {
    let source = DIAGRAM;
    let mut layout = layout(source);
    let inside = source.find("A[").unwrap();
    let position = layout.caret_position(inside).unwrap();
    layout.set_active_caret(position.row, position.local);
    layout.set_read_only(true);
    let mut cache = ImageCache::default();
    let card = build_row(
        &layout,
        0,
        0,
        &(inside..inside),
        position.row,
        position.local,
        None,
        &mut cache,
    );
    assert!(card.diagram_card);
    assert_eq!(row_text(&card), "");
    let body = build_row(
        &layout,
        1,
        0,
        &(inside..inside),
        position.row,
        position.local,
        None,
        &mut cache,
    );
    assert_eq!(body.height, 0.0);
}

#[test]
fn invalid_mermaid_renders_as_an_ordinary_code_block() {
    for source in [
        "```mermaid\nxychart-beta\ntitle demo\n```\n",
        "```mermaid\nflowchart TD\nA -x-> B\n```\n",
    ] {
        let layout = layout(source);
        let mut cache = ImageCache::default();
        let opening = build_row(&layout, 0, 0, &(0..0), 99, 0, None, &mut cache);
        assert!(!opening.diagram_card, "must fall back: {source:?}");
        assert!(opening.code_block);
        assert!(opening.height > 0.0 && opening.height < 40.0);
        let body = build_row(&layout, 1, 0, &(0..0), 99, 0, None, &mut cache);
        assert!(body.height > 0.0);
        assert!(!row_text(&body).is_empty());
    }
}
