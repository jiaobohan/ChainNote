//! Diagram placement, geometry and display metadata.

use super::*;
/// Padding inside a rendered Mermaid diagram card, in design pixels.
pub const DIAGRAM_CARD_PADDING: f32 = 12.0;
/// Natural width cap of a diagram card when the viewport is wider.
pub const DIAGRAM_MAX_WIDTH: f32 = 720.0;
/// Natural height cap of a diagram card; taller scenes are scaled down.
pub const DIAGRAM_MAX_HEIGHT: f32 = 1200.0;
/// One rendered Mermaid diagram block inside the row store.
///
/// The block keeps every source row (byte-exact mapping stays intact). While
/// displayed, the opening fence row carries the diagram card height and the
/// remaining rows are zero-height hidden rows; entering the block or selecting
/// it reveals the ordinary fenced code rows.
#[derive(Debug, Clone)]
pub(crate) struct DiagramPlacement {
    /// Row indices owned by the fenced block (opening through closing fence).
    pub(crate) rows: Range<usize>,
    /// Source byte range of the whole block, inclusive of closing fence text.
    pub(crate) source: Range<usize>,
    pub(crate) scene: Arc<DiagramScene>,
    pub(crate) displayed: bool,
    pub(crate) opening_row: usize,
}
/// Display geometry of one diagram card, relative to its row origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiagramGeometry {
    pub card_x: f32,
    pub card_y: f32,
    pub card_width: f32,
    pub card_height: f32,
    pub diagram_x: f32,
    pub diagram_y: f32,
    pub diagram_width: f32,
    pub diagram_height: f32,
    pub scale: f32,
}
/// Borrowed diagram scene plus its display geometry for the UI bridge.
pub struct DiagramDisplay<'a> {
    pub scene: &'a DiagramScene,
    pub geometry: DiagramGeometry,
}
/// Source range and scene gathered before rows exist.
pub(crate) struct DiagramSpec {
    pub(crate) source: Range<usize>,
    pub(crate) scene: Arc<DiagramScene>,
}
/// Gather every top-level Mermaid fenced block that parses and lays out.
///
/// Only closed fences outside quote/list containers qualify. Parse failures
/// are intentionally silent: the rows stay ordinary code block rows.
pub(crate) fn collect_diagram_specs(
    source: &str,
    block_spans: &[BlockSpan],
    font_scale: f32,
    metrics: FontMetrics,
) -> Vec<DiagramSpec> {
    let mut specs = Vec::new();
    for span in block_spans {
        if span.kind != RowKind::CodeBlock
            || span.quote != 0
            || span.list != 0
            || span.indented_code
        {
            continue;
        }
        let Some(code) = span.code.as_ref() else {
            continue;
        };
        if !code.mermaid {
            continue;
        }
        let block_start = span.range.start.min(source.len());
        let block_end = span.range.end.min(source.len());
        if block_start >= block_end {
            continue;
        }
        let opening_line_start = source[..block_start]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let mut trimmed_end = block_end;
        while trimmed_end > opening_line_start
            && source.as_bytes().get(trimmed_end - 1) == Some(&b'\n')
        {
            trimmed_end -= 1;
        }
        let closing_line_start = source[..trimmed_end]
            .rfind('\n')
            .map_or(opening_line_start, |index| index + 1);
        if code.content.end > closing_line_start || closing_line_start >= trimmed_end {
            continue;
        }
        let content_text = source
            .get(code.content.clone())
            .unwrap_or_default()
            .trim_end_matches('\n');
        let Ok(scene) = diagram::parse_and_layout(content_text, font_scale, metrics) else {
            continue;
        };
        specs.push(DiagramSpec {
            source: opening_line_start..trimmed_end,
            scene: Arc::new(scene),
        });
    }
    specs
}
/// Ordinary line height of a code block row at its current scale.
pub(crate) fn base_code_line_height(row: &Row) -> f32 {
    let (design_font_size, design_line_height) = row_metrics(RowKind::CodeBlock);
    let font_size = design_font_size * row.font_scale;
    (design_line_height * row.font_scale).max(row.metrics.caret_box() * font_size)
}
/// Fit a diagram scene into the writing column card for one row.
pub(crate) fn diagram_geometry(
    row: &Row,
    scene: &DiagramScene,
    wrap_width: Option<f32>,
    right_padding: f32,
) -> DiagramGeometry {
    let font_scale = row.font_scale.max(0.01);
    let padding = DIAGRAM_CARD_PADDING * font_scale;
    let block_left = PADDING_X * font_scale;
    let max_width = DIAGRAM_MAX_WIDTH * font_scale;
    let max_height = DIAGRAM_MAX_HEIGHT * font_scale;
    let min_width = 80.0 * font_scale;
    let card_width = match wrap_width {
        Some(width) => (width - block_left - right_padding)
            .max(min_width)
            .min(max_width),
        None => (scene.width + 2.0 * padding).clamp(min_width, max_width),
    };
    let inner_width = (card_width - 2.0 * padding).max(1.0);
    let inner_max_height = (max_height - 2.0 * padding).max(1.0);
    let scene_width = scene.width.max(1.0);
    let scene_height = scene.height.max(1.0);
    let scale = (inner_width / scene_width)
        .min(inner_max_height / scene_height)
        .min(1.0);
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let diagram_width = scene_width * scale;
    let diagram_height = scene_height * scale;
    let card_height = (diagram_height + 2.0 * padding).max(row.font_size * 2.0);
    let diagram_x = padding + (inner_width - diagram_width) * 0.5;
    let diagram_y = (card_height - diagram_height) * 0.5;
    DiagramGeometry {
        card_x: block_left,
        card_y: 0.0,
        card_width,
        card_height,
        diagram_x,
        diagram_y,
        diagram_width,
        diagram_height,
        scale,
    }
}
/// Show or hide one Mermaid block without changing tuple source mapping.
pub(crate) fn apply_diagram_state(
    rows: &mut RowStore,
    placement: &DiagramPlacement,
    displayed: bool,
    wrap_width: Option<f32>,
    right_padding: f32,
) {
    for index in placement.rows.clone() {
        let scene = if displayed && index == placement.opening_row {
            Some(placement.scene.as_ref())
        } else {
            None
        };
        let row = rows.row_mut(index);
        row.hidden = false;
        row.line_height = base_code_line_height(row);
        row.visual_lines = VisualLines::One(VisualLine {
            start: 0,
            end: row.text.len(),
        });
        row.height = row.line_height;
        row.apply_wrap(wrap_width, right_padding, &[]);
        if let Some(scene) = scene {
            let geometry = diagram_geometry(row, scene, wrap_width, right_padding);
            row.visual_lines = VisualLines::One(VisualLine {
                start: 0,
                end: row.text.len(),
            });
            row.line_height = geometry.card_height;
            row.height = geometry.card_height;
        } else if displayed {
            row.hidden = true;
            row.visual_lines = VisualLines::One(VisualLine {
                start: 0,
                end: row.text.len(),
            });
            row.height = 0.0;
        }
    }
}
/// Widest visible row, using the diagram card width for displayed blocks.
pub(crate) fn content_width_with_diagrams(
    rows: &RowStore,
    diagrams: &[DiagramPlacement],
    font_scale: f32,
    wrap_width: Option<f32>,
    right_padding: f32,
) -> f32 {
    let mut width = PADDING_X * 2.0 * font_scale;
    let mut next_diagram = diagrams.iter().peekable();
    for (index, row) in rows.iter().enumerate() {
        while next_diagram
            .peek()
            .is_some_and(|diagram| diagram.rows.end <= index)
        {
            next_diagram.next();
        }
        if row.hidden {
            continue;
        }
        let opening = next_diagram
            .peek()
            .filter(|diagram| diagram.displayed && diagram.opening_row == index);
        if let Some(diagram) = opening {
            let geometry = diagram_geometry(&row, &diagram.scene, wrap_width, right_padding);
            width = width.max(geometry.card_x + geometry.card_width + right_padding);
        } else {
            width = width.max(row_right_edge(&row, right_padding));
        }
    }
    width
}
