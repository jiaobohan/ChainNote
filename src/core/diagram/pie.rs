//! Mermaid `pie` subset layout: title, proportional wedges and a legend.

use super::draw::{
    Point, Rect, SceneParts, ellipse_points, emit_polygon, label_box, measure_text, rect_points,
};
use super::{
    DiagramError, DiagramPaletteFill, FontMetrics, MAX_LABEL_CHARS, MAX_NODES, syntax,
    validate_chars,
};

pub(crate) fn parse_and_layout(
    header: &str,
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let scale = font_scale;
    let mut title = header
        .strip_prefix("pie")
        .map(str::trim)
        .filter(|rest| rest.starts_with("title"))
        .map(|rest| rest.trim_start_matches("title").trim().to_owned())
        .unwrap_or_default();
    let mut slices: Vec<(String, f32)> = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("%%") || line == "pie" {
            continue;
        }
        if let Some(rest) = line.strip_prefix("title")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            title = rest.trim().to_owned();
            continue;
        }
        if line == "showData" || line.starts_with("showData ") {
            continue;
        }
        if line.starts_with("pie") {
            continue;
        }
        let slice = parse_slice(line).map_err(|_| syntax(index + 1))?;
        if slices.len() >= MAX_NODES {
            return Err(DiagramError::Limit("300 nodes"));
        }
        validate_chars(&slice.0, MAX_LABEL_CHARS, "256-character label")?;
        if !slice.1.is_finite() || slice.1 < 0.0 {
            return Err(syntax(index + 1));
        }
        slices.push(slice);
    }
    if slices.is_empty() {
        return Err(DiagramError::Empty);
    }
    validate_chars(&title, MAX_LABEL_CHARS, "256-character label")?;
    layout(title, slices, scale, metrics)
}

fn parse_slice(line: &str) -> Result<(String, f32), ()> {
    let line = line.trim();
    let (label, value) = if let Some(rest) = line.strip_prefix('"') {
        let close = rest.find('"').ok_or(())?;
        let label = rest[..close].to_owned();
        let after = rest[close + 1..].trim_start();
        let value = after.strip_prefix(':').ok_or(())?.trim();
        (label, value)
    } else {
        let (label, value) = line.rsplit_once(':').ok_or(())?;
        (label.trim().to_owned(), value.trim())
    };
    if label.is_empty() || value.is_empty() {
        return Err(());
    }
    let value: f32 = value.parse().map_err(|_| ())?;
    Ok((label, value))
}

fn layout(
    title: String,
    slices: Vec<(String, f32)>,
    scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let total: f32 = slices.iter().map(|(_, value)| *value).sum();
    if !total.is_finite() || total <= 0.0 {
        return Err(DiagramError::Layout);
    }
    let margin = 16.0 * scale;
    let font_size = 13.0 * scale;
    let title_font = 15.0 * scale;
    let legend_font = 12.0 * scale;
    let radius = 70.0 * scale;
    let diameter = radius * 2.0;
    let title_height = if title.is_empty() {
        0.0
    } else {
        measure_text(&title, title_font, &metrics).1 + 10.0 * scale
    };
    let percentages: Vec<f32> = slices.iter().map(|(_, value)| value / total).collect();
    let legend_texts: Vec<String> = slices
        .iter()
        .enumerate()
        .map(|(index, (label, _))| {
            format!("{} {}", label, format_percent(percentages[index] * 100.0))
        })
        .collect();
    let legend_row = 22.0 * scale;
    let legend_width = legend_texts
        .iter()
        .map(|text| measure_text(text, legend_font, &metrics).0)
        .fold(0.0f32, f32::max)
        + 22.0 * scale;
    let title_width = measure_text(&title, title_font, &metrics).0;
    let content_width = (diameter + 26.0 * scale + legend_width).max(title_width);
    let width = content_width + 2.0 * margin;
    let content_height = diameter.max(slices.len() as f32 * legend_row);
    let height = margin * 2.0 + title_height + content_height;
    let mut parts = SceneParts::default();
    let content_top = margin + title_height;
    if !title.is_empty() {
        let (text_width, text_height) = measure_text(&title, title_font, &metrics);
        parts.add_label(label_box(
            &title,
            (width - text_width) * 0.5,
            margin,
            text_width,
            text_height,
            title_font,
            false,
        ));
    }
    let center = Point {
        x: margin + radius,
        y: content_top + content_height * 0.5,
    };
    let mut start_angle = -std::f32::consts::FRAC_PI_2;
    for (index, percentage) in percentages.iter().enumerate() {
        let sweep = percentage * std::f32::consts::TAU;
        let points = if *percentage >= 0.9999 {
            ellipse_points(center, radius, radius, 48)
        } else {
            let steps = ((sweep / std::f32::consts::TAU) * 64.0).ceil().max(2.0) as usize;
            let mut points = Vec::with_capacity(steps + 2);
            points.push(center);
            for step in 0..=steps {
                let angle = start_angle + sweep * step as f32 / steps as f32;
                points.push(Point {
                    x: center.x + radius * angle.cos(),
                    y: center.y + radius * angle.sin(),
                });
            }
            points
        };
        push_palette_shape(&mut parts, &points, index);
        start_angle += sweep;
    }
    let legend_x = center.x + radius + 26.0 * scale;
    let legend_top = content_top + (content_height - slices.len() as f32 * legend_row) * 0.5;
    for (index, text) in legend_texts.iter().enumerate() {
        let y = legend_top + index as f32 * legend_row;
        let swatch = Rect::new(
            legend_x,
            y + (legend_row - 12.0 * scale) * 0.5,
            12.0 * scale,
            12.0 * scale,
        );
        push_palette_shape(&mut parts, &rect_points(swatch), index);
        let (text_width, text_height) = measure_text(text, legend_font, &metrics);
        parts.add_label(label_box(
            text,
            legend_x + 20.0 * scale,
            y + (legend_row - text_height) * 0.5,
            text_width.max(1.0),
            text_height,
            legend_font,
            false,
        ));
    }
    parts.finish(width, height, title_font.max(font_size))
}

fn push_palette_shape(parts: &mut SceneParts, points: &[Point], index: usize) {
    let mut commands = String::new();
    emit_polygon(&mut commands, points);
    parts.palette_fills.push(DiagramPaletteFill {
        commands,
        palette_index: index.min(u16::MAX as usize) as u16,
    });
}

fn format_percent(value: f32) -> String {
    let rounded = value.round();
    if (value - rounded).abs() < 0.05 {
        format!("{rounded:.0}%")
    } else {
        format!("{value:.1}%")
    }
}
