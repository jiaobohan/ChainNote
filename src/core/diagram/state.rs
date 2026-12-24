//! Mermaid `stateDiagram-v2` subset: states and labelled transitions.
//!
//! State graphs use the same bounded layered layout as flowcharts: a state is
//! an ordinary node, transitions are directed edges, and `[*]` maps to circle
//! (start) / double-circle (end) markers.

use std::collections::HashMap;

use super::layout::layout;
use super::parse::{Direction, EdgeStyle, FlowEdge, FlowNode, Flowchart, NodeShape};
use super::{
    DiagramError, FontMetrics, MAX_EDGE_LABEL_CHARS, MAX_EDGES, MAX_LABEL_CHARS, MAX_NODES, syntax,
    unsupported, validate_chars,
};

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut direction = Direction::Down;
    let mut nodes: Vec<FlowNode> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<FlowEdge> = Vec::new();
    for (line_index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") || line.starts_with("stateDiagram") {
            continue;
        }
        let statement = line_index + 1;
        if let Some(rest) = line.strip_prefix("direction")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            direction = parse_direction(rest.trim()).ok_or_else(|| syntax(statement))?;
            continue;
        }
        let Some((left, right)) = line.split_once("-->") else {
            return Err(unsupported(statement));
        };
        let left = left.trim();
        let right = right.trim();
        if left.is_empty() || right.is_empty() {
            return Err(syntax(statement));
        }
        let (target, label) = match right.split_once(':') {
            Some((target, label)) => (target.trim(), Some(normalize_label(label, statement)?)),
            None => (right, None),
        };
        if target.is_empty() {
            return Err(syntax(statement));
        }
        let from = state_node(&mut nodes, &mut index, left, true, statement)?;
        let to = state_node(&mut nodes, &mut index, target, false, statement)?;
        if edges.len() >= MAX_EDGES {
            return Err(DiagramError::Limit("600 edges"));
        }
        edges.push(FlowEdge {
            from,
            to,
            label,
            style: EdgeStyle::Solid,
            arrow: true,
        });
    }
    if nodes.is_empty() {
        return Err(DiagramError::Empty);
    }
    let chart = Flowchart {
        direction,
        nodes,
        edges,
    };
    layout(&chart, font_scale, metrics)
}

fn parse_direction(value: &str) -> Option<Direction> {
    match value {
        "TD" | "TB" | "td" | "tb" => Some(Direction::Down),
        "BT" | "bt" => Some(Direction::Up),
        "LR" | "lr" => Some(Direction::Right),
        "RL" | "rl" => Some(Direction::Left),
        _ => None,
    }
}

fn normalize_label(raw: &str, statement: usize) -> Result<String, DiagramError> {
    let label = raw.trim();
    if label.chars().any(char::is_control) {
        return Err(syntax(statement));
    }
    validate_chars(label, MAX_EDGE_LABEL_CHARS, "128-character edge label")?;
    Ok(label.to_owned())
}

fn state_node(
    nodes: &mut Vec<FlowNode>,
    index: &mut HashMap<String, usize>,
    raw: &str,
    source_side: bool,
    statement: usize,
) -> Result<usize, DiagramError> {
    let (key, label, shape) = if raw == "[*]" {
        if source_side {
            ("\0start", "", NodeShape::Circle)
        } else {
            ("\0end", "", NodeShape::DoubleCircle)
        }
    } else {
        if raw.chars().any(char::is_control) {
            return Err(syntax(statement));
        }
        validate_chars(raw, MAX_LABEL_CHARS, "256-character label")?;
        (raw, raw, NodeShape::Rounded)
    };
    if let Some(&existing) = index.get(key) {
        return Ok(existing);
    }
    if nodes.len() >= MAX_NODES {
        return Err(DiagramError::Limit("300 nodes"));
    }
    let node_index = nodes.len();
    nodes.push(FlowNode {
        id: key.to_owned(),
        label: label.to_owned(),
        shape,
    });
    index.insert(key.to_owned(), node_index);
    Ok(node_index)
}
