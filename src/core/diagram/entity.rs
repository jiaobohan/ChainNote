//! Shared boxed-entity layout used by class and ER diagrams.
//!
//! Entities are arranged in a bounded three-column grid; relationships are
//! straight lines between box boundaries with an optional centred label.

use super::draw::{
    Point, Rect, SceneParts, arrow_triangle, emit_line, emit_polygon, emit_polyline, label_box,
    measure_lines, measure_text, polyline_midpoint, rect_boundary, rect_points,
};
use super::{DiagramError, DiagramScene, FontMetrics};

pub(crate) struct EntityBox {
    pub title: String,
    pub body: Vec<String>,
}

pub(crate) struct EntityEdge {
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
    pub arrow: bool,
    pub start_marker: Option<String>,
    pub end_marker: Option<String>,
}

struct BoxLayout {
    rect: Rect,
    title_height: f32,
}

pub(crate) fn layout(
    entities: &[EntityBox],
    edges: &[EntityEdge],
    scale: f32,
    metrics: FontMetrics,
) -> Result<DiagramScene, DiagramError> {
    if entities.is_empty() {
        return Err(DiagramError::Empty);
    }
    let margin = 16.0 * scale;
    let font_size = 13.0 * scale;
    let body_font = 12.0 * scale;
    let pad_x = 12.0 * scale;
    let pad_y = 8.0 * scale;
    let max_label_width = edges
        .iter()
        .filter_map(|edge| edge.label.as_deref())
        .map(|label| measure_text(label, body_font, &metrics).0)
        .fold(0.0f32, f32::max);
    let gap = (max_label_width + 48.0 * scale).max(72.0 * scale);
    let row_gap = (measure_lines(&["x".to_owned()], body_font, &metrics).1 * 2.0).max(70.0 * scale);
    let columns = entities.len().min(3);
    let mut box_layouts: Vec<BoxLayout> = Vec::with_capacity(entities.len());
    let mut sizes = Vec::with_capacity(entities.len());
    for entity in entities {
        let title_size = measure_text(&entity.title, font_size, &metrics);
        let body_lines: Vec<String> = entity.body.clone();
        let body_size = if body_lines.is_empty() {
            (0.0, 0.0)
        } else {
            measure_lines(&body_lines, body_font, &metrics)
        };
        let width = title_size.0.max(body_size.0) + 2.0 * pad_x;
        let width = width.max(96.0 * scale);
        let title_height = title_size.1 + 2.0 * pad_y;
        let height = title_height
            + if body_lines.is_empty() {
                0.0
            } else {
                body_size.1 + 2.0 * pad_y
            };
        sizes.push((width, height, title_height));
    }
    let mut cursor_y = margin;
    let mut max_right = 0.0f32;
    for row_start in (0..entities.len()).step_by(columns) {
        let row_end = (row_start + columns).min(entities.len());
        let row_height = sizes[row_start..row_end]
            .iter()
            .map(|(_, height, _)| *height)
            .fold(0.0f32, f32::max);
        let mut cursor_x = margin;
        for &(width, _height, title_height) in &sizes[row_start..row_end] {
            box_layouts.push(BoxLayout {
                rect: Rect::new(cursor_x, cursor_y, width, row_height),
                title_height,
            });
            cursor_x += width + gap;
        }
        max_right = max_right.max(cursor_x - gap);
        cursor_y += row_height + row_gap;
    }
    let width = max_right + margin;
    let height = cursor_y - row_gap + margin;
    let mut parts = SceneParts::default();
    for (index, entity) in entities.iter().enumerate() {
        let layout = &box_layouts[index];
        let rect = layout.rect;
        emit_polygon(&mut parts.node_commands, &rect_points(rect));
        emit_line(
            &mut parts.node_detail_commands,
            Point {
                x: rect.x,
                y: rect.y + layout.title_height,
            },
            Point {
                x: rect.right(),
                y: rect.y + layout.title_height,
            },
        );
        parts.add_label(label_box(
            &entity.title,
            rect.x,
            rect.y,
            rect.w,
            layout.title_height,
            font_size,
            false,
        ));
        if !entity.body.is_empty() {
            let body_text = entity.body.join("\n");
            parts.add_label(label_box(
                &body_text,
                rect.x,
                rect.y + layout.title_height,
                rect.w,
                rect.h - layout.title_height,
                body_font,
                false,
            ));
        }
    }
    for edge in edges {
        let from = &box_layouts[edge.from].rect;
        let to = &box_layouts[edge.to].rect;
        if edge.from == edge.to {
            continue;
        }
        let from_center = from.center();
        let to_center = to.center();
        let start = rect_boundary(from, to_center);
        let end = rect_boundary(to, from_center);
        let points = [start, end];
        emit_polyline(&mut parts.edge_commands, &points);
        if edge.arrow {
            let head = arrow_triangle(end, start, scale);
            emit_polygon(&mut parts.edge_fill_commands, &head);
        }
        if let Some(label) = edge.label.as_deref() {
            let mid = polyline_midpoint(&points);
            let (text_width, text_height) = measure_text(label, body_font, &metrics);
            let width = text_width + 10.0 * scale;
            let height = text_height + 6.0 * scale;
            parts.add_label(label_box(
                label,
                mid.x - width * 0.5,
                mid.y - height * 0.5,
                width,
                height,
                body_font,
                true,
            ));
        }
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let length = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
        let ux = dx / length;
        let uy = dy / length;
        for (marker, at, direction) in [
            (edge.start_marker.as_deref(), start, 1.0f32),
            (edge.end_marker.as_deref(), end, -1.0f32),
        ] {
            if let Some(marker) = marker.filter(|marker| !marker.is_empty()) {
                let center = Point {
                    x: at.x + ux * direction * 13.0 * scale,
                    y: at.y + uy * direction * 13.0 * scale,
                };
                let (text_width, text_height) = measure_text(marker, body_font, &metrics);
                parts.add_label(label_box(
                    marker,
                    center.x - text_width * 0.5,
                    center.y - text_height * 0.5,
                    text_width.max(1.0),
                    text_height,
                    body_font,
                    false,
                ));
            }
        }
    }
    parts.finish(width, height, font_size)
}
