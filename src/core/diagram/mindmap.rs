//! Mermaid `mindmap` subset: indentation tree with tidy left-to-right layout.

use super::draw::{
    Point, Rect, SceneParts, emit_polygon, emit_polyline, measure_text, rounded_rect_points,
};
use super::{DiagramError, FontMetrics, MAX_LABEL_CHARS, MAX_NODES, syntax, validate_chars};

struct MindNode {
    label: String,
    children: Vec<usize>,
    depth: usize,
}

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut nodes: Vec<MindNode> = Vec::new();
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for (line_index, raw) in source.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") || trimmed == "mindmap" {
            continue;
        }
        let statement = line_index + 1;
        let indent = raw
            .chars()
            .take_while(|character| matches!(character, ' ' | '\t'))
            .map(|character| if character == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let label = parse_node_label(trimmed).ok_or_else(|| syntax(statement))?;
        if label.is_empty() {
            return Err(syntax(statement));
        }
        validate_chars(&label, MAX_LABEL_CHARS, "256-character label")?;
        if nodes.len() >= MAX_NODES {
            return Err(DiagramError::Limit("300 nodes"));
        }
        let node_index = nodes.len();
        let depth = if nodes.is_empty() {
            0
        } else {
            while let Some(&(indent_on_stack, _)) = stack.last() {
                if stack.len() > 1 && indent_on_stack >= indent {
                    stack.pop();
                } else {
                    break;
                }
            }
            let Some(&(parent_indent, parent)) = stack.last() else {
                return Err(syntax(statement));
            };
            if parent_indent >= indent {
                return Err(syntax(statement));
            }
            let depth = nodes[parent].depth + 1;
            nodes[parent].children.push(node_index);
            depth
        };
        nodes.push(MindNode {
            label,
            children: Vec::new(),
            depth,
        });
        stack.push((indent, node_index));
    }
    if nodes.is_empty() {
        return Err(DiagramError::Empty);
    }
    layout(&nodes, font_scale, metrics)
}

fn parse_node_label(text: &str) -> Option<String> {
    let text = text.trim();
    // Mermaid mindmaps write `id((label))`, `id[label]`, `id(label)` or
    // `id{label}`; a bare label has no shape pair.
    const PAIRS: &[(&str, &str)] = &[
        ("((", "))"),
        ("[", "]"),
        ("(", ")"),
        ("{", "}"),
        ("))", "(("),
        (")", "("),
    ];
    for &(open, close) in PAIRS {
        if let Some(start) = text.find(open)
            && text.ends_with(close)
            && start + open.len() + close.len() <= text.len()
        {
            let inner = &text[start + open.len()..text.len() - close.len()];
            if !inner.trim().is_empty() {
                return Some(inner.trim().to_owned());
            }
        }
    }
    Some(text.to_owned())
}

fn layout(
    nodes: &[MindNode],
    scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let margin = 16.0 * scale;
    let font_size = 13.0 * scale;
    let pad_x = 12.0 * scale;
    let pad_y = 8.0 * scale;
    let h_gap = 44.0 * scale;
    let v_gap = 14.0 * scale;
    let mut widths = Vec::with_capacity(nodes.len());
    let mut heights = Vec::with_capacity(nodes.len());
    for node in nodes {
        let (text_width, text_height) = measure_text(&node.label, font_size, &metrics);
        widths.push((text_width + 2.0 * pad_x).max(42.0 * scale));
        heights.push((text_height + 2.0 * pad_y).max(30.0 * scale));
    }
    let max_depth = nodes.iter().map(|node| node.depth).max().unwrap_or(0);
    let mut level_widths = vec![0.0f32; max_depth + 1];
    for (index, node) in nodes.iter().enumerate() {
        level_widths[node.depth] = level_widths[node.depth].max(widths[index]);
    }
    let mut level_x = vec![margin; max_depth + 1];
    for depth in 1..=max_depth {
        level_x[depth] = level_x[depth - 1] + level_widths[depth - 1] + h_gap;
    }
    let mut y_centers = vec![0.0f32; nodes.len()];
    let mut cursor = margin;
    assign_y(0, nodes, &heights, &v_gap, &mut cursor, &mut y_centers);
    let mut rects: Vec<Option<Rect>> = vec![None; nodes.len()];
    let mut parents = vec![None; nodes.len()];
    let mut stack = vec![0usize];
    while let Some(index) = stack.pop() {
        let depth = nodes[index].depth;
        let rect = Rect::new(
            level_x[depth],
            y_centers[index] - heights[index] * 0.5,
            widths[index],
            heights[index],
        );
        rects[index] = Some(rect);
        for &child in nodes[index].children.iter().rev() {
            parents[child] = Some(index);
            stack.push(child);
        }
    }
    let width = level_x[max_depth] + level_widths[max_depth] + margin;
    let height = (cursor - v_gap + margin).max(margin * 2.0);
    let mut parts = SceneParts::default();
    for (index, node) in nodes.iter().enumerate() {
        let Some(rect) = rects[index] else {
            return Err(DiagramError::Layout);
        };
        let radius = if node.depth == 0 {
            rect.h * 0.5
        } else {
            8.0 * scale
        };
        emit_polygon(&mut parts.node_commands, &rounded_rect_points(rect, radius));
        parts.add_label(super::draw::label_box(
            &node.label,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            font_size,
            false,
        ));
        if let Some(parent) = parents[index] {
            let parent_rect = rects[parent].ok_or(DiagramError::Layout)?;
            let from = Point {
                x: parent_rect.right(),
                y: parent_rect.center().y,
            };
            let to = Point {
                x: rect.x,
                y: rect.center().y,
            };
            let mid_x = (from.x + to.x) * 0.5;
            let points = vec![
                from,
                Point {
                    x: mid_x,
                    y: from.y,
                },
                Point { x: mid_x, y: to.y },
                to,
            ];
            emit_polyline(&mut parts.edge_commands, &points);
        }
    }
    parts.finish(width, height, font_size)
}

fn assign_y(
    index: usize,
    nodes: &[MindNode],
    heights: &[f32],
    v_gap: &f32,
    cursor: &mut f32,
    centers: &mut [f32],
) {
    if nodes[index].children.is_empty() {
        centers[index] = *cursor + heights[index] * 0.5;
        *cursor += heights[index] + *v_gap;
        return;
    }
    for &child in &nodes[index].children {
        assign_y(child, nodes, heights, v_gap, cursor, centers);
    }
    let first = nodes[index].children[0];
    let last = nodes[index].children[nodes[index].children.len() - 1];
    centers[index] = (centers[first] + centers[last]) * 0.5;
}
