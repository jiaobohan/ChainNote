//! Layered flowchart layout (Sugiyama-lite) and scene emission.
//!
//! Input is a parsed [`Flowchart`]; output is a [`DiagramScene`] with polygons,
//! polyline paths and label boxes in scene coordinates. The algorithm is
//! deterministic (declaration order breaks ties) and bounded by parser limits.

use std::collections::VecDeque;

use super::draw::{
    Point, Rect, arrow_triangle, ellipse_points, emit_dashed_polyline, emit_polygon, emit_polyline,
    measure_lines, polyline_midpoint, polyline_point_at, rect_boundary, rect_points,
    rounded_rect_points,
};
use super::parse::{Direction, EdgeStyle, Flowchart, NodeShape};
use super::{DiagramError, DiagramLabel, DiagramScene, MAX_SCENE_DIMENSION};
use crate::core::wysiwyg::FontMetrics;

const NODE_GAP_CROSS: f32 = 36.0;
const LAYER_GAP: f32 = 44.0;
const MARGIN: f32 = 16.0;
/// Preferred fractions along an edge when the midpoint label collides.
const EDGE_LABEL_FRACTIONS: &[f32] = &[0.5, 0.35, 0.65, 0.2, 0.8, 0.1, 0.9];
/// Bounded search for a free edge-label position.
const EDGE_LABEL_MAX_ATTEMPTS: usize = 32;

struct NodeLayout {
    label_lines: Vec<String>,
    shape: NodeShape,
    width: f32,
    height: f32,
    rect: Rect,
    label_width: f32,
    label_height: f32,
}

struct EdgeGeometry {
    points: Vec<Point>,
    arrow_head: Option<[Point; 3]>,
}

struct PendingLabel {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    text: String,
    font_size: f32,
    edge_label: bool,
}

pub(crate) fn layout(
    chart: &Flowchart,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<DiagramScene, DiagramError> {
    let scale = font_scale;
    let font_size = 13.0 * scale;
    let pad_x = 12.0 * scale;
    let pad_y = 8.0 * scale;
    let min_width = 42.0 * scale;
    let min_height = 30.0 * scale;
    let measure = |lines: &[String], size: f32| measure_lines(lines, size, &metrics);

    let node_count = chart.nodes.len();
    if node_count == 0 {
        return Err(DiagramError::Empty);
    }

    // Node boxes are sized from their (wrapped) label before ranking so
    // spacing never depends on a later pass.
    let mut nodes: Vec<NodeLayout> = chart
        .nodes
        .iter()
        .map(|node| {
            let label_lines: Vec<String> = node
                .label
                .split('\n')
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let lines = if label_lines.is_empty() {
                vec![String::new()]
            } else {
                label_lines
            };
            let (text_width, text_height) = measure(&lines, font_size);
            let (width, height) = match node.shape {
                NodeShape::Rect
                | NodeShape::Rounded
                | NodeShape::Subroutine
                | NodeShape::Cylinder
                | NodeShape::Asymmetric
                | NodeShape::Parallelogram
                | NodeShape::ParallelogramAlt
                | NodeShape::Trapezoid
                | NodeShape::TrapezoidAlt
                | NodeShape::Hexagon => {
                    let extra_x = match node.shape {
                        NodeShape::Subroutine => 12.0 * scale,
                        NodeShape::Asymmetric => 10.0 * scale,
                        NodeShape::Parallelogram
                        | NodeShape::ParallelogramAlt
                        | NodeShape::Trapezoid
                        | NodeShape::TrapezoidAlt => 18.0 * scale,
                        NodeShape::Hexagon => 24.0 * scale,
                        NodeShape::Cylinder => 0.0,
                        _ => 0.0,
                    };
                    let extra_y = match node.shape {
                        NodeShape::Cylinder => 10.0 * scale,
                        _ => 0.0,
                    };
                    (
                        text_width + 2.0 * pad_x + extra_x,
                        text_height + 2.0 * pad_y + extra_y,
                    )
                }
                NodeShape::Stadium => (
                    text_width + 2.0 * pad_x + text_height.max(font_size),
                    text_height + 2.0 * pad_y,
                ),
                NodeShape::Circle | NodeShape::DoubleCircle => {
                    let factor = if node.shape == NodeShape::DoubleCircle {
                        1.25
                    } else {
                        1.1
                    };
                    let padding = if node.shape == NodeShape::DoubleCircle {
                        30.0
                    } else {
                        24.0
                    } * scale;
                    let diameter = ((text_width * text_width + text_height * text_height).sqrt()
                        * factor
                        + padding)
                        .max(min_width)
                        .max(min_height);
                    (diameter, diameter)
                }
                NodeShape::Rhombus => (
                    text_width * 1.8 + 2.0 * pad_x + 12.0 * scale,
                    text_height * 1.8 + 2.0 * pad_y + 12.0 * scale,
                ),
            };
            let width = width.max(min_width);
            let height = height.max(min_height);
            NodeLayout {
                label_lines: lines,
                shape: node.shape,
                width,
                height,
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: width,
                    h: height,
                },
                label_width: text_width,
                label_height: text_height,
            }
        })
        .collect();

    // 1. Break cycles by reversing DFS back edges for ranking.
    let edges = &chart.edges;
    let mut reversed = vec![false; edges.len()];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    for (index, edge) in edges.iter().enumerate() {
        if edge.from != edge.to {
            outgoing[edge.from].push(index);
        }
    }
    let mut colors = vec![0u8; node_count];
    for start in 0..node_count {
        if colors[start] == 0 {
            visit(start, &mut colors, &outgoing, edges, &mut reversed);
        }
    }

    // 2. Longest-path ranks on the resulting DAG.
    let mut dag_adjacency: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut indegree = vec![0usize; node_count];
    for (index, edge) in edges.iter().enumerate() {
        if edge.from == edge.to {
            continue;
        }
        let (source, target) = if reversed[index] {
            (edge.to, edge.from)
        } else {
            (edge.from, edge.to)
        };
        dag_adjacency[source].push(target);
        indegree[target] += 1;
    }
    let mut queue: VecDeque<usize> = (0..node_count)
        .filter(|&node| indegree[node] == 0)
        .collect();
    let mut rank = vec![0usize; node_count];
    let mut processed = 0usize;
    while let Some(node) = queue.pop_front() {
        processed += 1;
        for &target in &dag_adjacency[node] {
            rank[target] = rank[target].max(rank[node] + 1);
            indegree[target] -= 1;
            if indegree[target] == 0 {
                queue.push_back(target);
            }
        }
    }
    if processed != node_count {
        return Err(DiagramError::Layout);
    }
    let rank_count = rank.iter().copied().max().unwrap_or(0) + 1;

    // 3. Materialize dummy slots for long edges so crossing reduction and
    //    routing use one shared layer model.
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); rank_count];
    for node in 0..node_count {
        layers[rank[node]].push(node);
    }
    let mut neighbors: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut edge_chains: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    let mut dummy_count = 0usize;
    for (index, edge) in edges.iter().enumerate() {
        if edge.from == edge.to {
            edge_chains[index] = vec![edge.from, edge.from];
            continue;
        }
        let low = rank[edge.from].min(rank[edge.to]);
        let high = rank[edge.from].max(rank[edge.to]);
        let start = if rank[edge.from] <= rank[edge.to] {
            edge.from
        } else {
            edge.to
        };
        let end = if rank[edge.from] <= rank[edge.to] {
            edge.to
        } else {
            edge.from
        };
        let mut chain = vec![start];
        for layer in layers.iter_mut().take(high).skip(low + 1) {
            let slot = node_count + dummy_count;
            dummy_count += 1;
            neighbors.push(Vec::new());
            layer.push(slot);
            chain.push(slot);
        }
        chain.push(end);
        for pair in chain.windows(2) {
            neighbors[pair[0]].push(pair[1]);
            neighbors[pair[1]].push(pair[0]);
        }
        edge_chains[index] = chain;
    }
    let slot_count = node_count + dummy_count;

    // 4. Crossing reduction: bounded barycenter sweeps with stable ties.
    for sweep in 0..4usize {
        let down = sweep % 2 == 0;
        let layer_indices: Vec<usize> = if down {
            (1..layers.len()).collect()
        } else {
            (0..layers.len().saturating_sub(1)).rev().collect()
        };
        for layer_index in layer_indices {
            let neighbor_layer = if down {
                layer_index - 1
            } else {
                layer_index + 1
            };
            let mut positions = vec![f32::NAN; slot_count];
            for (position, &slot) in layers[neighbor_layer].iter().enumerate() {
                positions[slot] = position as f32;
            }
            let current = layers[layer_index].clone();
            let mut keyed: Vec<(f32, usize, usize)> = current
                .iter()
                .enumerate()
                .map(|(position, &slot)| {
                    let mut sum = 0.0f32;
                    let mut count = 0usize;
                    for &neighbor in &neighbors[slot] {
                        if let Some(&value) = positions.get(neighbor)
                            && value.is_finite()
                        {
                            sum += value;
                            count += 1;
                        }
                    }
                    let key = if count > 0 {
                        sum / count as f32
                    } else {
                        position as f32
                    };
                    (key, position, slot)
                })
                .collect();
            keyed.sort_by(|left, right| {
                left.0
                    .total_cmp(&right.0)
                    .then_with(|| left.1.cmp(&right.1))
            });
            layers[layer_index] = keyed.into_iter().map(|(_, _, slot)| slot).collect();
        }
    }

    // 5. Assign coordinates along the layer axis (main) and cross axis.
    let vertical = matches!(chart.direction, Direction::Down | Direction::Up);
    let main_size = |slot: usize| -> f32 {
        if slot < node_count {
            if vertical {
                nodes[slot].height
            } else {
                nodes[slot].width
            }
        } else {
            0.0
        }
    };
    let cross_size = |slot: usize| -> f32 {
        if slot < node_count {
            if vertical {
                nodes[slot].width
            } else {
                nodes[slot].height
            }
        } else {
            0.0
        }
    };
    let layer_thickness: Vec<f32> = layers
        .iter()
        .map(|layer| {
            layer
                .iter()
                .map(|&slot| main_size(slot))
                .fold(0.0f32, f32::max)
        })
        .collect();
    let mut layer_starts = vec![0.0f32; layers.len()];
    let mut main_cursor = 0.0f32;
    for (index, thickness) in layer_thickness.iter().enumerate() {
        layer_starts[index] = main_cursor;
        main_cursor += thickness + LAYER_GAP * scale;
    }
    let node_gap = NODE_GAP_CROSS * scale;
    let mut slot_centers = vec![(0.0f32, 0.0f32); slot_count]; // (x, y) before flip
    for (layer_index, layer) in layers.iter().enumerate() {
        let sizes: Vec<f32> = layer.iter().map(|&slot| cross_size(slot)).collect();
        let total_cross =
            sizes.iter().sum::<f32>() + node_gap * layer.len().saturating_sub(1) as f32;
        let mut cursor = -total_cross * 0.5;
        let main_center = layer_starts[layer_index] + layer_thickness[layer_index] * 0.5;
        for (position, &slot) in layer.iter().enumerate() {
            let size = sizes[position];
            let cross_center = cursor + size * 0.5;
            slot_centers[slot] = if vertical {
                (cross_center, main_center)
            } else {
                (main_center, cross_center)
            };
            cursor += size + node_gap;
        }
    }
    // Direction flips: Up mirrors the main axis (y), Left mirrors x.
    match chart.direction {
        Direction::Up => {
            for center in &mut slot_centers {
                center.1 = -center.1;
            }
        }
        Direction::Left => {
            for center in &mut slot_centers {
                center.0 = -center.0;
            }
        }
        Direction::Down | Direction::Right => {}
    }
    for (index, node) in nodes.iter_mut().enumerate() {
        let (cx, cy) = slot_centers[index];
        node.rect = Rect {
            x: cx - node.width * 0.5,
            y: cy - node.height * 0.5,
            w: node.width,
            h: node.height,
        };
    }

    // 6. Route edges through the placed slots and build labels.
    let mut edge_geometries: Vec<EdgeGeometry> = Vec::with_capacity(edges.len());
    let mut pending_labels: Vec<PendingLabel> = Vec::new();
    for (index, edge) in edges.iter().enumerate() {
        let (points, arrow_head) = if edge.from == edge.to {
            self_loop_route(&nodes[edge.from].rect, edge.arrow, scale)
        } else {
            let chain = &edge_chains[index];
            let mut path: Vec<Point> = chain
                .iter()
                .map(|&slot| {
                    let (x, y) = slot_centers[slot];
                    Point { x, y }
                })
                .collect();
            if rank[edge.from] > rank[edge.to] {
                path.reverse();
            }
            let source = path[0];
            let target = *path.last().unwrap_or(&source);
            let next_after_source = path.get(1).copied().unwrap_or(target);
            let before_target = if path.len() >= 2 {
                path[path.len() - 2]
            } else {
                source
            };
            let start = rect_boundary(&nodes[edge.from].rect, next_after_source);
            let end = rect_boundary(&nodes[edge.to].rect, before_target);
            let mut routed = Vec::with_capacity(path.len());
            routed.push(start);
            for point in path.iter().skip(1).take(path.len().saturating_sub(2)) {
                routed.push(*point);
            }
            routed.push(end);
            let head = if edge.arrow && routed.len() >= 2 {
                let tip = *routed.last().unwrap_or(&end);
                let previous = routed[routed.len() - 2];
                Some(arrow_triangle(tip, previous, scale))
            } else {
                None
            };
            (routed, head)
        };
        edge_geometries.push(EdgeGeometry { points, arrow_head });
    }
    // Node labels.
    for node in &nodes {
        let center = node.rect.center();
        let width = node.label_width + 8.0 * scale;
        let height = node.label_height;
        pending_labels.push(PendingLabel {
            x: center.x - width * 0.5,
            y: center.y - height * 0.5,
            width,
            height,
            text: node.label_lines.join("\n"),
            font_size,
            edge_label: false,
        });
    }
    // Edge labels are placed after nodes and earlier edge labels so they avoid
    // overlapping node boxes, node labels and other edge labels. Parallel or
    // branching edges often share the same midpoint; try positions along the
    // route and beside the colliding box instead of stacking text on top of it.
    for (index, edge) in edges.iter().enumerate() {
        let Some(text) = edge.label.as_ref() else {
            continue;
        };
        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let label_font = font_size * 0.85;
        let (text_width, text_height) = measure(&lines, label_font);
        let width = text_width + 10.0 * scale;
        let height = text_height + 6.0 * scale;
        let points = &edge_geometries[index].points;
        let (x, y) = place_edge_label(points, width, height, &nodes, &pending_labels, scale);
        pending_labels.push(PendingLabel {
            x,
            y,
            width,
            height,
            text: text.clone(),
            font_size: label_font,
            edge_label: true,
        });
    }

    // 7. Translate all geometry into a positive scene box with margins.
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut include = |x: f32, y: f32| -> Result<(), DiagramError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(DiagramError::Layout);
        }
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
        Ok(())
    };
    for node in &nodes {
        include(node.rect.x, node.rect.y)?;
        include(node.rect.x + node.rect.w, node.rect.y + node.rect.h)?;
    }
    for edge in &edge_geometries {
        for point in &edge.points {
            include(point.x, point.y)?;
        }
        if let Some(head) = &edge.arrow_head {
            for point in head {
                include(point.x, point.y)?;
            }
        }
    }
    for label in &pending_labels {
        include(label.x, label.y)?;
        include(label.x + label.width, label.y + label.height)?;
    }
    let margin = MARGIN * scale;
    let shift_x = margin - min_x;
    let shift_y = margin - min_y;
    let width = max_x - min_x + 2.0 * margin;
    let height = max_y - min_y + 2.0 * margin;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(DiagramError::Layout);
    }
    if width > MAX_SCENE_DIMENSION || height > MAX_SCENE_DIMENSION {
        return Err(DiagramError::Limit("16384 px scene size"));
    }

    // 8. Emit path commands in final scene coordinates.
    let mut node_commands = String::new();
    let mut node_detail_commands = String::new();
    let mut edge_commands = String::new();
    let mut edge_thick_commands = String::new();
    let mut edge_fill_commands = String::new();
    for node in &nodes {
        let rect = Rect {
            x: node.rect.x + shift_x,
            y: node.rect.y + shift_y,
            w: node.rect.w,
            h: node.rect.h,
        };
        emit_node_shape(
            node.shape,
            rect,
            scale,
            &mut node_commands,
            &mut node_detail_commands,
        );
    }
    for (index, edge) in edge_geometries.iter().enumerate() {
        let style = edges[index].style;
        let shifted: Vec<Point> = edge
            .points
            .iter()
            .map(|point| Point {
                x: point.x + shift_x,
                y: point.y + shift_y,
            })
            .collect();
        let target = match style {
            EdgeStyle::Thick => &mut edge_thick_commands,
            EdgeStyle::Solid | EdgeStyle::Dotted => &mut edge_commands,
        };
        if style == EdgeStyle::Dotted {
            emit_dashed_polyline(&mut *target, &shifted, scale);
        } else {
            emit_polyline(&mut *target, &shifted);
        }
        if let Some(head) = &edge.arrow_head {
            let triangle: Vec<Point> = head
                .iter()
                .map(|point| Point {
                    x: point.x + shift_x,
                    y: point.y + shift_y,
                })
                .collect();
            emit_polygon(&mut edge_fill_commands, &triangle);
        }
    }
    let labels: Vec<DiagramLabel> = pending_labels
        .into_iter()
        .filter(|label| !label.text.is_empty())
        .map(|label| DiagramLabel {
            x: label.x + shift_x,
            y: label.y + shift_y,
            width: label.width,
            height: label.height,
            text: label.text,
            font_size: label.font_size,
            edge_label: label.edge_label,
        })
        .collect();

    Ok(DiagramScene {
        width,
        height,
        font_size,
        node_commands,
        node_detail_commands,
        edge_commands,
        edge_thick_commands,
        edge_fill_commands,
        palette_fills: Vec::new(),
        labels,
    })
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn find_label_collision(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    nodes: &[NodeLayout],
    labels: &[PendingLabel],
    clear: f32,
) -> Option<Rect> {
    let candidate = Rect {
        x,
        y,
        w: width,
        h: height,
    };
    for node in nodes {
        let rect = Rect {
            x: node.rect.x - clear,
            y: node.rect.y - clear,
            w: node.rect.w + 2.0 * clear,
            h: node.rect.h + 2.0 * clear,
        };
        if rects_overlap(candidate, rect) {
            return Some(node.rect);
        }
    }
    for label in labels {
        // Node labels live inside their node rect and are already covered by
        // the node obstacle checks above.
        if !label.edge_label {
            continue;
        }
        let rect = Rect {
            x: label.x - clear,
            y: label.y - clear,
            w: label.width + 2.0 * clear,
            h: label.height + 2.0 * clear,
        };
        if rects_overlap(candidate, rect) {
            return Some(Rect {
                x: label.x,
                y: label.y,
                w: label.width,
                h: label.height,
            });
        }
    }
    None
}

fn place_edge_label(
    points: &[Point],
    width: f32,
    height: f32,
    nodes: &[NodeLayout],
    labels: &[PendingLabel],
    scale: f32,
) -> (f32, f32) {
    let clear = 3.0 * scale;
    let anchor = polyline_midpoint(points);
    let vertical = points
        .first()
        .zip(points.last())
        .is_none_or(|(first, last)| (last.y - first.y).abs() >= (last.x - first.x).abs());
    let mut queue: VecDeque<Point> = EDGE_LABEL_FRACTIONS
        .iter()
        .map(|fraction| polyline_point_at(points, *fraction))
        .collect();
    let mut visited: Vec<Point> = Vec::new();
    for _ in 0..EDGE_LABEL_MAX_ATTEMPTS {
        let Some(center) = queue.pop_front() else {
            break;
        };
        if !center.x.is_finite() || !center.y.is_finite() {
            continue;
        }
        if visited
            .iter()
            .any(|point| (point.x - center.x).abs() < 0.5 && (point.y - center.y).abs() < 0.5)
        {
            continue;
        }
        visited.push(center);
        let x = center.x - width * 0.5;
        let y = center.y - height * 0.5;
        let Some(obstacle) = find_label_collision(x, y, width, height, nodes, labels, clear) else {
            return (x, y);
        };
        let right = Point {
            x: obstacle.x + obstacle.w + clear + width * 0.5,
            y: center.y,
        };
        let left = Point {
            x: obstacle.x - clear - width * 0.5,
            y: center.y,
        };
        let below = Point {
            x: center.x,
            y: obstacle.y + obstacle.h + clear + height * 0.5,
        };
        let above = Point {
            x: center.x,
            y: obstacle.y - clear - height * 0.5,
        };
        if vertical {
            queue.extend([right, left, below, above]);
        } else {
            queue.extend([below, above, right, left]);
        }
    }
    let fallback_x = nodes
        .iter()
        .map(|node| node.rect.x + node.rect.w)
        .chain(labels.iter().map(|label| label.x + label.width))
        .fold(anchor.x, f32::max)
        + clear;
    (fallback_x, anchor.y - height * 0.5)
}

fn visit(
    node: usize,
    colors: &mut [u8],
    outgoing: &[Vec<usize>],
    edges: &[super::parse::FlowEdge],
    reversed: &mut [bool],
) {
    colors[node] = 1;
    for &edge_index in &outgoing[node] {
        let target = edges[edge_index].to;
        if target == node {
            continue;
        }
        match colors[target] {
            0 => visit(target, colors, outgoing, edges, reversed),
            1 => reversed[edge_index] = true,
            _ => {}
        }
    }
    colors[node] = 2;
}

/// Self-loop polyline on the right side of a node, plus its arrowhead.
fn self_loop_route(rect: &Rect, arrow: bool, scale: f32) -> (Vec<Point>, Option<[Point; 3]>) {
    let right = rect.x + rect.w;
    let top_y = rect.y + rect.h * 0.3;
    let bottom_y = rect.y + rect.h * 0.7;
    let out = 22.0 * scale;
    let points = vec![
        Point { x: right, y: top_y },
        Point {
            x: right + out,
            y: top_y,
        },
        Point {
            x: right + out,
            y: bottom_y,
        },
        Point {
            x: right,
            y: bottom_y,
        },
    ];
    let head = if arrow && points.len() >= 2 {
        let tip = points[points.len() - 1];
        let previous = points[points.len() - 2];
        Some(arrow_triangle(tip, previous, scale))
    } else {
        None
    };
    (points, head)
}

fn emit_node_shape(
    shape: NodeShape,
    rect: Rect,
    scale: f32,
    node_commands: &mut String,
    detail_commands: &mut String,
) {
    let center = rect.center();
    match shape {
        NodeShape::Rect => emit_polygon(node_commands, &rect_points(rect)),
        NodeShape::Rounded => {
            emit_polygon(node_commands, &rounded_rect_points(rect, 8.0 * scale));
        }
        NodeShape::Stadium => {
            emit_polygon(
                node_commands,
                &rounded_rect_points(rect, rect.w.min(rect.h) * 0.5),
            );
        }
        NodeShape::Subroutine => {
            emit_polygon(node_commands, &rect_points(rect));
            let inset = (8.0 * scale).min(rect.w * 0.25);
            let left = rect.x + inset;
            let right = rect.x + rect.w - inset;
            emit_polyline(
                detail_commands,
                &[
                    Point { x: left, y: rect.y },
                    Point {
                        x: left,
                        y: rect.y + rect.h,
                    },
                ],
            );
            emit_polyline(
                detail_commands,
                &[
                    Point {
                        x: right,
                        y: rect.y,
                    },
                    Point {
                        x: right,
                        y: rect.y + rect.h,
                    },
                ],
            );
        }
        NodeShape::Cylinder => {
            let rx = rect.w * 0.5;
            let ry = (6.0 * scale).min(rect.h * 0.25).max(1.0);
            let top_center_y = rect.y + ry;
            let bottom_center_y = rect.y + rect.h - ry;
            let mut points = Vec::new();
            let steps = 12usize;
            // Start at the left edge, arc over the top, down the right side.
            points.push(Point {
                x: rect.x,
                y: top_center_y,
            });
            for step in 1..=steps {
                let angle = std::f32::consts::PI * (1.0 - step as f32 / steps as f32);
                points.push(Point {
                    x: center.x + rx * angle.cos(),
                    y: top_center_y - ry * angle.sin(),
                });
            }
            points.push(Point {
                x: rect.x + rect.w,
                y: bottom_center_y,
            });
            for step in 1..=steps {
                let angle = std::f32::consts::PI * step as f32 / steps as f32;
                points.push(Point {
                    x: center.x + rx * angle.cos(),
                    y: bottom_center_y + ry * angle.sin(),
                });
            }
            emit_polygon(node_commands, &points);
            let top_ellipse = ellipse_points(
                Point {
                    x: center.x,
                    y: top_center_y,
                },
                rx,
                ry,
                steps * 2,
            );
            let mut closed = top_ellipse;
            closed.push(closed[0]);
            emit_polyline(detail_commands, &closed);
        }
        NodeShape::Circle => {
            emit_polygon(
                node_commands,
                &ellipse_points(center, rect.w * 0.5, rect.h * 0.5, 32),
            );
        }
        NodeShape::DoubleCircle => {
            emit_polygon(
                node_commands,
                &ellipse_points(center, rect.w * 0.5, rect.h * 0.5, 32),
            );
            emit_polygon(
                node_commands,
                &ellipse_points(center, rect.w * 0.41, rect.h * 0.41, 32),
            );
        }
        NodeShape::Asymmetric => {
            let notch = (10.0 * scale).min(rect.w * 0.25);
            emit_polygon(
                node_commands,
                &[
                    Point {
                        x: rect.x,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w - notch,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w,
                        y: center.y,
                    },
                    Point {
                        x: rect.x + rect.w - notch,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x,
                        y: rect.y + rect.h,
                    },
                ],
            );
        }
        NodeShape::Rhombus => emit_polygon(
            node_commands,
            &[
                Point {
                    x: center.x,
                    y: rect.y,
                },
                Point {
                    x: rect.x + rect.w,
                    y: center.y,
                },
                Point {
                    x: center.x,
                    y: rect.y + rect.h,
                },
                Point {
                    x: rect.x,
                    y: center.y,
                },
            ],
        ),
        NodeShape::Hexagon => {
            let inset = (12.0 * scale).min(rect.w * 0.25);
            emit_polygon(
                node_commands,
                &[
                    Point {
                        x: rect.x + inset,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w - inset,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w,
                        y: center.y,
                    },
                    Point {
                        x: rect.x + rect.w - inset,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x + inset,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x,
                        y: center.y,
                    },
                ],
            );
        }
        NodeShape::Parallelogram => {
            let slant = (10.0 * scale).min(rect.w * 0.25);
            emit_polygon(
                node_commands,
                &[
                    Point {
                        x: rect.x + slant,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w - slant,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x,
                        y: rect.y + rect.h,
                    },
                ],
            );
        }
        NodeShape::ParallelogramAlt => {
            let slant = (10.0 * scale).min(rect.w * 0.25);
            emit_polygon(
                node_commands,
                &[
                    Point {
                        x: rect.x,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w - slant,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x + slant,
                        y: rect.y + rect.h,
                    },
                ],
            );
        }
        NodeShape::Trapezoid => {
            let slant = (12.0 * scale).min(rect.w * 0.25);
            emit_polygon(
                node_commands,
                &[
                    Point {
                        x: rect.x + slant,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w - slant,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x,
                        y: rect.y + rect.h,
                    },
                ],
            );
        }
        NodeShape::TrapezoidAlt => {
            let slant = (12.0 * scale).min(rect.w * 0.25);
            emit_polygon(
                node_commands,
                &[
                    Point {
                        x: rect.x,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w,
                        y: rect.y,
                    },
                    Point {
                        x: rect.x + rect.w - slant,
                        y: rect.y + rect.h,
                    },
                    Point {
                        x: rect.x + slant,
                        y: rect.y + rect.h,
                    },
                ],
            );
        }
    }
}
