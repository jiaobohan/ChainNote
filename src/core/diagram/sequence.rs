//! Mermaid `sequenceDiagram` subset: participants, lifelines and messages.

use std::collections::HashMap;

use super::draw::{
    Point, Rect, SceneParts, arrow_triangle, centered_label, emit_dashed_polyline, emit_polygon,
    emit_polyline, label_box, measure_text, rect_points,
};
use super::{
    DiagramError, FontMetrics, MAX_EDGE_LABEL_CHARS, MAX_LABEL_CHARS, MAX_NODES, syntax,
    unsupported, validate_chars,
};

struct Participant {
    label: String,
}

struct Message {
    from: usize,
    to: usize,
    label: Option<String>,
    dashed: bool,
}

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut participants: Vec<Participant> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut messages: Vec<Message> = Vec::new();
    for (line_index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") || line == "sequenceDiagram" {
            continue;
        }
        let statement = line_index + 1;
        if let Some(rest) = line
            .strip_prefix("participant")
            .or_else(|| line.strip_prefix("actor"))
            && rest.starts_with(char::is_whitespace)
        {
            let (id, label) = parse_participant(rest.trim(), statement)?;
            validate_chars(&label, MAX_LABEL_CHARS, "256-character label")?;
            ensure_participant(&mut participants, &mut index, &id, Some(label), statement)?;
            continue;
        }
        if line == "activate"
            || line.starts_with("activate ")
            || line == "deactivate"
            || line.starts_with("deactivate ")
        {
            continue;
        }
        if line.starts_with("Note ")
            || line.starts_with("note ")
            || line == "loop"
            || line.starts_with("loop ")
            || line == "alt"
            || line.starts_with("alt ")
            || line == "opt"
            || line.starts_with("opt ")
            || line == "end"
        {
            return Err(unsupported(statement));
        }
        let message = parse_message(line, statement)?;
        let from = ensure_participant(&mut participants, &mut index, &message.0, None, statement)?;
        let to = ensure_participant(&mut participants, &mut index, &message.1, None, statement)?;
        if messages.len() >= MAX_NODES * 2 {
            return Err(DiagramError::Limit("600 edges"));
        }
        if let Some(label) = message.2.as_deref() {
            validate_chars(label, MAX_EDGE_LABEL_CHARS, "128-character edge label")?;
        }
        messages.push(Message {
            from,
            to,
            label: message.2,
            dashed: message.3,
        });
    }
    if participants.is_empty() {
        return Err(DiagramError::Empty);
    }
    layout(&participants, &messages, font_scale, metrics)
}

fn parse_participant(rest: &str, statement: usize) -> Result<(String, String), DiagramError> {
    let mut parts = rest.splitn(2, char::is_whitespace);
    let id = parts.next().unwrap_or_default().trim();
    if id.is_empty() || id.contains(':') {
        return Err(syntax(statement));
    }
    let tail = parts.next().unwrap_or_default().trim();
    let label = if tail.is_empty() {
        id.to_owned()
    } else if let Some(rest) = tail.strip_prefix("as") {
        let rest = rest.trim();
        if rest.is_empty() {
            return Err(syntax(statement));
        }
        rest.to_owned()
    } else {
        return Err(syntax(statement));
    };
    Ok((id.to_owned(), label))
}

fn ensure_participant(
    participants: &mut Vec<Participant>,
    index: &mut HashMap<String, usize>,
    id: &str,
    label: Option<String>,
    statement: usize,
) -> Result<usize, DiagramError> {
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return Err(syntax(statement));
    }
    if let Some(&existing) = index.get(id) {
        if let Some(label) = label {
            participants[existing].label = label;
        }
        return Ok(existing);
    }
    if participants.len() >= MAX_NODES {
        return Err(DiagramError::Limit("300 nodes"));
    }
    let position = participants.len();
    participants.push(Participant {
        label: label.unwrap_or_else(|| id.to_owned()),
    });
    index.insert(id.to_owned(), position);
    Ok(position)
}

fn parse_message(
    line: &str,
    statement: usize,
) -> Result<(String, String, Option<String>, bool), DiagramError> {
    const ARROWS: &[(&str, bool)] = &[
        ("-->>", true),
        ("->>", false),
        ("-->", true),
        ("->", false),
        ("--x", true),
        ("-x", false),
        ("--)", true),
        ("-)", false),
    ];
    let mut found: Option<(usize, &str, bool)> = None;
    for &(token, dashed) in ARROWS {
        if let Some(position) = line.find(token) {
            let replace = match found {
                None => true,
                Some((best, best_token, _)) => {
                    position < best || (position == best && token.len() > best_token.len())
                }
            };
            if replace {
                found = Some((position, token, dashed));
            }
        }
    }
    let Some((position, token, dashed)) = found else {
        return Err(syntax(statement));
    };
    let left = line[..position].trim();
    let right = line[position + token.len()..].trim();
    let (target, label) = match right.split_once(':') {
        Some((target, label)) => (target.trim(), Some(label.trim().to_owned())),
        None => (right, None),
    };
    if left.is_empty()
        || target.is_empty()
        || left.contains(char::is_whitespace)
        || target.contains(char::is_whitespace)
    {
        return Err(syntax(statement));
    }
    let label = label.filter(|text| !text.is_empty());
    if label
        .as_ref()
        .is_some_and(|text| text.chars().any(char::is_control))
    {
        return Err(syntax(statement));
    }
    Ok((left.to_owned(), target.to_owned(), label, dashed))
}

fn layout(
    participants: &[Participant],
    messages: &[Message],
    scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let margin = 16.0 * scale;
    let font_size = 13.0 * scale;
    let message_font = 12.0 * scale;
    let pad_x = 12.0 * scale;
    let header_h = 34.0 * scale;
    let message_gap = 36.0 * scale;
    let box_widths: Vec<f32> = participants
        .iter()
        .map(|participant| measure_text(&participant.label, font_size, &metrics).0 + 2.0 * pad_x)
        .map(|width| width.max(64.0 * scale))
        .collect();
    let max_message_width = messages
        .iter()
        .filter_map(|message| message.label.as_deref())
        .map(|label| measure_text(label, message_font, &metrics).0)
        .fold(0.0f32, f32::max);
    let gap = (max_message_width + 40.0 * scale).max(110.0 * scale);
    let mut centers = Vec::with_capacity(participants.len());
    let mut cursor = margin;
    for width in &box_widths {
        centers.push(cursor + width * 0.5);
        cursor += width + gap;
    }
    let width = (cursor - gap + margin).max(margin * 2.0);
    let lifeline_top = margin + header_h;
    let bottom = lifeline_top + 20.0 * scale + messages.len() as f32 * message_gap + margin;
    let mut parts = SceneParts::default();
    for (index, participant) in participants.iter().enumerate() {
        let rect = Rect::new(
            centers[index] - box_widths[index] * 0.5,
            margin,
            box_widths[index],
            header_h,
        );
        emit_polygon(&mut parts.node_commands, &rect_points(rect));
        parts.add_label(label_box(
            &participant.label,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            font_size,
            false,
        ));
        let lifeline = [
            Point {
                x: centers[index],
                y: lifeline_top,
            },
            Point {
                x: centers[index],
                y: bottom - margin,
            },
        ];
        emit_dashed_polyline(&mut parts.edge_commands, &lifeline, scale);
    }
    for (message_index, message) in messages.iter().enumerate() {
        let y = lifeline_top + 24.0 * scale + message_index as f32 * message_gap;
        let from_x = centers[message.from];
        let to_x = centers[message.to];
        if message.from == message.to {
            let loop_width = 34.0 * scale;
            let points = [
                Point {
                    x: from_x,
                    y: y - 6.0 * scale,
                },
                Point {
                    x: from_x + loop_width,
                    y: y - 6.0 * scale,
                },
                Point {
                    x: from_x + loop_width,
                    y: y + 7.0 * scale,
                },
                Point {
                    x: from_x,
                    y: y + 7.0 * scale,
                },
            ];
            if message.dashed {
                emit_dashed_polyline(&mut parts.edge_commands, &points, scale);
            } else {
                emit_polyline(&mut parts.edge_commands, &points);
            }
            let head = arrow_triangle(points[3], points[2], scale);
            emit_polygon(&mut parts.edge_fill_commands, &head);
            if let Some(label) = message.label.as_deref() {
                parts.add_label(centered_label(
                    label,
                    Point {
                        x: from_x + loop_width + 10.0 * scale,
                        y: y - 16.0 * scale,
                    },
                    message_font,
                    &metrics,
                    0.0,
                    0.0,
                    false,
                ));
            }
        } else {
            let points = [Point { x: from_x, y }, Point { x: to_x, y }];
            if message.dashed {
                emit_dashed_polyline(&mut parts.edge_commands, &points, scale);
            } else {
                emit_polyline(&mut parts.edge_commands, &points);
            }
            let head = arrow_triangle(Point { x: to_x, y }, Point { x: from_x, y }, scale);
            emit_polygon(&mut parts.edge_fill_commands, &head);
            if let Some(label) = message.label.as_deref() {
                let middle = (from_x + to_x) * 0.5;
                parts.add_label(centered_label(
                    label,
                    Point {
                        x: middle,
                        y: y - 11.0 * scale,
                    },
                    message_font,
                    &metrics,
                    0.0,
                    0.0,
                    false,
                ));
            }
        }
    }
    parts.finish(width, bottom, font_size)
}
