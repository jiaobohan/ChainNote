//! Mermaid `journey` subset: titled sections with scored user tasks.

use super::draw::{
    Point, Rect, SceneParts, emit_polygon, emit_polyline, label_box, measure_text, rect_points,
};
use super::{
    DiagramError, FontMetrics, MAX_LABEL_CHARS, MAX_NODES, syntax, unsupported, validate_chars,
};

struct Task {
    text: String,
}

struct Section {
    title: String,
    tasks: Vec<Task>,
}

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut title = String::new();
    let mut sections: Vec<Section> = Vec::new();
    let mut task_count = 0usize;
    for (line_index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") || line == "journey" {
            continue;
        }
        let statement = line_index + 1;
        if let Some(rest) = line.strip_prefix("title")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            title = rest.trim().to_owned();
            validate_chars(&title, MAX_LABEL_CHARS, "256-character label")?;
            continue;
        }
        if let Some(rest) = line.strip_prefix("section")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let name = rest.trim().to_owned();
            validate_chars(&name, MAX_LABEL_CHARS, "256-character label")?;
            if sections.len() >= MAX_NODES {
                return Err(DiagramError::Limit("300 nodes"));
            }
            sections.push(Section {
                title: name,
                tasks: Vec::new(),
            });
            continue;
        }
        let parts: Vec<&str> = line.splitn(3, ':').map(str::trim).collect();
        if parts.len() != 3 || parts[0].is_empty() {
            return Err(unsupported(statement));
        }
        let score: f32 = parts[1].parse().map_err(|_| syntax(statement))?;
        if !score.is_finite() || !(1.0..=5.0).contains(&score) || parts[2].is_empty() {
            return Err(syntax(statement));
        }
        validate_chars(parts[0], MAX_LABEL_CHARS, "256-character label")?;
        validate_chars(parts[2], MAX_LABEL_CHARS, "256-character label")?;
        if task_count >= MAX_NODES {
            return Err(DiagramError::Limit("300 nodes"));
        }
        task_count += 1;
        if sections.is_empty() {
            sections.push(Section {
                title: String::new(),
                tasks: Vec::new(),
            });
        }
        let score = if (score - score.round()).abs() < 0.05 {
            format!("{score:.0}")
        } else {
            format!("{score:.1}")
        };
        let task = format!("{} · {} · {}", parts[0], score, parts[2]);
        validate_chars(&task, MAX_LABEL_CHARS, "256-character label")?;
        if let Some(section) = sections.last_mut() {
            section.tasks.push(Task { text: task });
        } else {
            return Err(DiagramError::Layout);
        }
    }
    if sections.is_empty() || task_count == 0 {
        return Err(DiagramError::Empty);
    }
    layout(&title, &sections, font_scale, metrics)
}

struct ColumnLayout {
    section_rect: Option<Rect>,
    task_rects: Vec<Rect>,
}

fn layout(
    title: &str,
    sections: &[Section],
    scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let margin = 16.0 * scale;
    let title_font = 15.0 * scale;
    let section_font = 13.0 * scale;
    let task_font = 12.0 * scale;
    let pad_x = 12.0 * scale;
    let pad_y = 7.0 * scale;
    let column_gap = 18.0 * scale;
    let task_gap = 10.0 * scale;
    let header_height = 30.0 * scale;
    let title_height = if title.is_empty() {
        0.0
    } else {
        measure_text(title, title_font, &metrics).1 + 10.0 * scale
    };
    let task_heights: Vec<Vec<f32>> = sections
        .iter()
        .map(|section| {
            section
                .tasks
                .iter()
                .map(|task| {
                    (measure_text(&task.text, task_font, &metrics).1 + 2.0 * pad_y)
                        .max(26.0 * scale)
                })
                .collect()
        })
        .collect();
    let column_widths: Vec<f32> = sections
        .iter()
        .map(|section| {
            let title_width = if section.title.is_empty() {
                0.0
            } else {
                measure_text(&section.title, section_font, &metrics).0 + 2.0 * pad_x
            };
            let task_width = section
                .tasks
                .iter()
                .map(|task| measure_text(&task.text, task_font, &metrics).0 + 2.0 * pad_x)
                .fold(0.0f32, f32::max);
            title_width.max(task_width).max(120.0 * scale)
        })
        .collect();
    let column_heights: Vec<f32> = sections
        .iter()
        .enumerate()
        .map(|(index, section)| {
            let header = if section.title.is_empty() {
                0.0
            } else {
                header_height
            };
            header + section.tasks.len() as f32 * task_gap + task_heights[index].iter().sum::<f32>()
        })
        .collect();
    let content_height = column_heights.iter().copied().fold(0.0f32, f32::max);
    let mut total_width = margin;
    for (index, width) in column_widths.iter().enumerate() {
        if index + 1 < column_widths.len() {
            total_width += width + column_gap;
        } else {
            total_width += width;
        }
    }
    let title_width = if title.is_empty() {
        0.0
    } else {
        measure_text(title, title_font, &metrics).0 + 2.0 * margin
    };
    let width = (total_width + margin).max(title_width);
    let content_top = margin + title_height;
    let height = content_top + content_height + margin;
    let title_text_width = measure_text(title, title_font, &metrics).0;
    let mut parts = SceneParts::default();
    if !title.is_empty() {
        let (text_width, text_height) = measure_text(title, title_font, &metrics);
        parts.add_label(label_box(
            title,
            (width - text_width) * 0.5,
            margin,
            text_width.max(title_text_width),
            text_height,
            title_font,
            false,
        ));
    }
    let mut columns = Vec::new();
    let mut cursor_x = margin;
    for (section_index, section) in sections.iter().enumerate() {
        let column_width = column_widths[section_index];
        let mut cursor_y = content_top;
        let header = if section.title.is_empty() {
            None
        } else {
            let rect = Rect::new(cursor_x, cursor_y, column_width, header_height);
            cursor_y += header_height + task_gap * 0.5;
            Some(rect)
        };
        let mut task_rects = Vec::new();
        for height in &task_heights[section_index] {
            task_rects.push(Rect::new(cursor_x, cursor_y, column_width, *height));
            cursor_y += *height + task_gap;
        }
        columns.push(ColumnLayout {
            section_rect: header,
            task_rects,
        });
        cursor_x += column_width + column_gap;
    }
    for (section_index, section) in sections.iter().enumerate() {
        let column = &columns[section_index];
        if let Some(rect) = column.section_rect {
            emit_polygon(&mut parts.node_commands, &rect_points(rect));
            parts.add_label(label_box(
                &section.title,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                section_font,
                false,
            ));
        }
        for (task_index, task) in section.tasks.iter().enumerate() {
            let rect = column.task_rects[task_index];
            emit_polygon(&mut parts.node_commands, &rect_points(rect));
            parts.add_label(label_box(
                &task.text, rect.x, rect.y, rect.w, rect.h, task_font, false,
            ));
            if task_index == 0 {
                if let Some(header) = column.section_rect {
                    emit_polyline(
                        &mut parts.edge_commands,
                        &[
                            Point {
                                x: rect.center().x,
                                y: header.bottom(),
                            },
                            Point {
                                x: rect.center().x,
                                y: rect.y,
                            },
                        ],
                    );
                }
            } else {
                let previous = column.task_rects[task_index - 1];
                emit_polyline(
                    &mut parts.edge_commands,
                    &[
                        Point {
                            x: rect.center().x,
                            y: previous.bottom(),
                        },
                        Point {
                            x: rect.center().x,
                            y: rect.y,
                        },
                    ],
                );
            }
        }
    }
    parts.finish(width, height, title_font.max(section_font))
}
