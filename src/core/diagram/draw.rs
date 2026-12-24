//! Shared geometry, text measurement and path emission for diagram layouts.
//!
//! Every diagram type builds the same neutral scene representation consumed by
//! `ui_bridge`; keeping the path emitters here prevents each layout from
//! inventing its own numeric formatting or arrow geometry.

use std::fmt::Write as _;

use crate::core::wysiwyg::{FontMetrics, columns_of};

use super::{DiagramError, DiagramLabel, DiagramPaletteFill, DiagramScene, MAX_SCENE_DIMENSION};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub(crate) fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub(crate) fn center(&self) -> Point {
        Point {
            x: self.x + self.w * 0.5,
            y: self.y + self.h * 0.5,
        }
    }

    pub(crate) fn right(&self) -> f32 {
        self.x + self.w
    }

    pub(crate) fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

pub(crate) fn distance(left: Point, right: Point) -> f32 {
    let dx = right.x - left.x;
    let dy = right.y - left.y;
    (dx * dx + dy * dy).sqrt()
}

pub(crate) fn polyline_midpoint(points: &[Point]) -> Point {
    polyline_point_at(points, 0.5)
}

/// Point at `fraction` of the polyline's arc length.
pub(crate) fn polyline_point_at(points: &[Point], fraction: f32) -> Point {
    if points.is_empty() {
        return Point { x: 0.0, y: 0.0 };
    }
    if points.len() == 1 {
        return points[0];
    }
    let mut total = 0.0f32;
    for pair in points.windows(2) {
        total += distance(pair[0], pair[1]);
    }
    let mut remaining = total * fraction.clamp(0.0, 1.0);
    for pair in points.windows(2) {
        let segment = distance(pair[0], pair[1]);
        if segment <= f32::EPSILON {
            continue;
        }
        if remaining <= segment {
            let t = (remaining / segment).clamp(0.0, 1.0);
            return Point {
                x: pair[0].x + (pair[1].x - pair[0].x) * t,
                y: pair[0].y + (pair[1].y - pair[0].y) * t,
            };
        }
        remaining -= segment;
    }
    *points.last().unwrap_or(&points[0])
}

/// Intersection of the ray from `rect`'s center toward `target` with its edge.
pub(crate) fn rect_boundary(rect: &Rect, target: Point) -> Point {
    let center = rect.center();
    let dx = target.x - center.x;
    let dy = target.y - center.y;
    if dx.abs() < f32::EPSILON && dy.abs() < f32::EPSILON {
        return Point {
            x: center.x + rect.w * 0.5,
            y: center.y,
        };
    }
    let half_w = (rect.w * 0.5).max(0.01);
    let half_h = (rect.h * 0.5).max(0.01);
    let tx = if dx.abs() > f32::EPSILON {
        half_w / dx.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dy.abs() > f32::EPSILON {
        half_h / dy.abs()
    } else {
        f32::INFINITY
    };
    let scale = tx.min(ty).min(1.0);
    Point {
        x: center.x + dx * scale,
        y: center.y + dy * scale,
    }
}

pub(crate) fn arrow_triangle(tip: Point, previous: Point, scale: f32) -> [Point; 3] {
    let dx = tip.x - previous.x;
    let dy = tip.y - previous.y;
    let length = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if length > f32::EPSILON {
        (dx / length, dy / length)
    } else {
        (1.0, 0.0)
    };
    let arrow_length = 9.0 * scale;
    let half_width = 4.5 * scale;
    let base_x = tip.x - ux * arrow_length;
    let base_y = tip.y - uy * arrow_length;
    let perp_x = -uy * half_width;
    let perp_y = ux * half_width;
    [
        tip,
        Point {
            x: base_x + perp_x,
            y: base_y + perp_y,
        },
        Point {
            x: base_x - perp_x,
            y: base_y - perp_y,
        },
    ]
}

pub(crate) fn emit_polyline(output: &mut String, points: &[Point]) {
    let Some(first) = points.first() else {
        return;
    };
    let _ = write!(output, "M{:.2} {:.2}", first.x, first.y);
    for point in points.iter().skip(1) {
        let _ = write!(output, " L{:.2} {:.2}", point.x, point.y);
    }
    output.push(' ');
}

pub(crate) fn emit_dashed_polyline(output: &mut String, points: &[Point], scale: f32) {
    const DASH_LENGTH: f32 = 6.0;
    const DASH_GAP: f32 = 4.0;
    let dash = DASH_LENGTH * scale;
    let gap = DASH_GAP * scale;
    let stride = dash + gap;
    if stride <= f32::EPSILON {
        emit_polyline(output, points);
        return;
    }
    for pair in points.windows(2) {
        let segment = distance(pair[0], pair[1]);
        if segment <= f32::EPSILON {
            continue;
        }
        let (ux, uy) = (
            (pair[1].x - pair[0].x) / segment,
            (pair[1].y - pair[0].y) / segment,
        );
        let mut offset = 0.0f32;
        while offset < segment {
            let end = (offset + dash).min(segment);
            let start_point = Point {
                x: pair[0].x + ux * offset,
                y: pair[0].y + uy * offset,
            };
            let end_point = Point {
                x: pair[0].x + ux * end,
                y: pair[0].y + uy * end,
            };
            let _ = write!(
                output,
                "M{:.2} {:.2} L{:.2} {:.2} ",
                start_point.x, start_point.y, end_point.x, end_point.y
            );
            offset += stride;
        }
    }
}

pub(crate) fn emit_polygon(output: &mut String, points: &[Point]) {
    let Some(first) = points.first() else {
        return;
    };
    let _ = write!(output, "M{:.2} {:.2}", first.x, first.y);
    for point in points.iter().skip(1) {
        let _ = write!(output, " L{:.2} {:.2}", point.x, point.y);
    }
    output.push_str(" Z ");
}

pub(crate) fn emit_line(output: &mut String, from: Point, to: Point) {
    let _ = write!(
        output,
        "M{:.2} {:.2} L{:.2} {:.2} ",
        from.x, from.y, to.x, to.y
    );
}

pub(crate) fn rect_points(rect: Rect) -> Vec<Point> {
    vec![
        Point {
            x: rect.x,
            y: rect.y,
        },
        Point {
            x: rect.x + rect.w,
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
    ]
}

pub(crate) fn ellipse_points(center: Point, rx: f32, ry: f32, segments: usize) -> Vec<Point> {
    let segments = segments.max(8);
    (0..segments)
        .map(|index| {
            let angle = index as f32 / segments as f32 * std::f32::consts::TAU;
            Point {
                x: center.x + rx * angle.cos(),
                y: center.y + ry * angle.sin(),
            }
        })
        .collect()
}

pub(crate) fn rounded_rect_points(rect: Rect, radius: f32) -> Vec<Point> {
    let radius = radius.max(0.0).min(rect.w * 0.5).min(rect.h * 0.5);
    if radius <= 0.01 {
        return rect_points(rect);
    }
    let corners = [
        (rect.x + radius, rect.y + radius, 180.0f32),
        (rect.x + rect.w - radius, rect.y + radius, 270.0f32),
        (rect.x + rect.w - radius, rect.y + rect.h - radius, 0.0f32),
        (rect.x + radius, rect.y + rect.h - radius, 90.0f32),
    ];
    let mut points = Vec::new();
    for (cx, cy, start) in corners {
        for step in 0..=4 {
            let angle = (start + 90.0 * step as f32 / 4.0).to_radians();
            points.push(Point {
                x: cx + radius * angle.cos(),
                y: cy + radius * angle.sin(),
            });
        }
    }
    points
}

/// Measured box of one or more label lines at `size`, in logical pixels.
pub(crate) fn measure_lines(lines: &[String], size: f32, metrics: &FontMetrics) -> (f32, f32) {
    let width = lines
        .iter()
        .map(|line| columns_of(line, metrics) * size * metrics.cell)
        .fold(0.0f32, f32::max);
    let height = lines.len().max(1) as f32 * (size * 1.3).max(1.0);
    (width.max(0.0), height.max(0.0))
}

pub(crate) fn measure_text(text: &str, size: f32, metrics: &FontMetrics) -> (f32, f32) {
    let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    measure_lines(&lines, size, metrics)
}

/// Center a pre-measured text block in a label box with optional padding.
pub(crate) fn label_box(
    text: &str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    font_size: f32,
    edge_label: bool,
) -> Option<DiagramLabel> {
    if text.is_empty() {
        return None;
    }
    Some(DiagramLabel {
        x,
        y,
        width,
        height,
        text: text.to_owned(),
        font_size,
        edge_label,
    })
}

/// Center a label on a point and size it from `metrics`.
pub(crate) fn centered_label(
    text: &str,
    center: Point,
    font_size: f32,
    metrics: &FontMetrics,
    pad_x: f32,
    pad_y: f32,
    edge_label: bool,
) -> Option<DiagramLabel> {
    if text.is_empty() {
        return None;
    }
    let (text_width, text_height) = measure_text(text, font_size, metrics);
    let width = text_width + 2.0 * pad_x;
    let height = text_height + 2.0 * pad_y;
    label_box(
        text,
        center.x - width * 0.5,
        center.y - height * 0.5,
        width,
        height,
        font_size,
        edge_label,
    )
}

/// Collect the command strings and labels for one scene.
#[derive(Default)]
pub(crate) struct SceneParts {
    pub node_commands: String,
    pub node_detail_commands: String,
    pub edge_commands: String,
    pub edge_thick_commands: String,
    pub edge_fill_commands: String,
    pub palette_fills: Vec<DiagramPaletteFill>,
    pub labels: Vec<DiagramLabel>,
}

impl SceneParts {
    pub(crate) fn add_label(&mut self, label: Option<DiagramLabel>) {
        if let Some(label) = label {
            self.labels.push(label);
        }
    }

    pub(crate) fn finish(
        self,
        width: f32,
        height: f32,
        font_size: f32,
    ) -> Result<DiagramScene, DiagramError> {
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
            || !font_size.is_finite()
            || font_size <= 0.0
        {
            return Err(DiagramError::Layout);
        }
        if width > MAX_SCENE_DIMENSION || height > MAX_SCENE_DIMENSION {
            return Err(DiagramError::Limit("16384 px scene size"));
        }
        for label in &self.labels {
            for value in [label.x, label.y, label.width, label.height, label.font_size] {
                if !value.is_finite() {
                    return Err(DiagramError::Layout);
                }
            }
            if label.width <= 0.0 || label.height <= 0.0 {
                return Err(DiagramError::Layout);
            }
        }
        Ok(DiagramScene {
            width,
            height,
            font_size,
            node_commands: self.node_commands,
            node_detail_commands: self.node_detail_commands,
            edge_commands: self.edge_commands,
            edge_thick_commands: self.edge_thick_commands,
            edge_fill_commands: self.edge_fill_commands,
            palette_fills: self.palette_fills,
            labels: self.labels,
        })
    }
}

pub(crate) fn sanitize_font_scale(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        1.0
    }
}
