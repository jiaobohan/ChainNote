//! Mermaid `gantt` subset: title, ISO dates, sections, task bars and `after`
//! dependencies on a bounded timeline.

use std::collections::HashMap;

use super::draw::{
    Point, Rect, SceneParts, arrow_triangle, emit_line, emit_polygon, emit_polyline, label_box,
    measure_text, rect_points,
};
use super::{
    DiagramError, FontMetrics, MAX_EDGE_LABEL_CHARS, MAX_EDGES, MAX_LABEL_CHARS, MAX_NODES, syntax,
    unsupported, validate_chars,
};

struct RawTask {
    name: String,
    start: StartSpec,
    duration: f32,
}

enum StartSpec {
    Day(i64),
    After(String),
}

struct Section {
    name: String,
    tasks: Vec<usize>,
}

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut title = String::new();
    let mut section_list: Vec<Section> = Vec::new();
    let mut current_section: Option<usize> = None;
    let mut tasks: Vec<RawTask> = Vec::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    for (line_index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") || line == "gantt" {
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
        if let Some(rest) = line.strip_prefix("dateFormat")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            if rest.trim() != "YYYY-MM-DD" {
                return Err(unsupported(statement));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("section")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let name = rest.trim().to_owned();
            validate_chars(&name, MAX_LABEL_CHARS, "256-character label")?;
            if section_list.len() >= MAX_NODES {
                return Err(DiagramError::Limit("300 nodes"));
            }
            section_list.push(Section {
                name,
                tasks: Vec::new(),
            });
            current_section = Some(section_list.len() - 1);
            continue;
        }
        let (name, metadata) = line.split_once(':').ok_or_else(|| syntax(statement))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(syntax(statement));
        }
        validate_chars(name, MAX_LABEL_CHARS, "256-character label")?;
        let parts: Vec<&str> = metadata.split(',').map(str::trim).collect();
        if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
            return Err(syntax(statement));
        }
        let id = parts[0];
        if id.chars().any(char::is_whitespace) {
            return Err(syntax(statement));
        }
        validate_chars(id, MAX_EDGE_LABEL_CHARS, "128-character edge label")?;
        if ids.contains_key(id) {
            return Err(syntax(statement));
        }
        let start = if let Some(after) = parts[1].strip_prefix("after ") {
            let after = after.trim();
            if after.is_empty() {
                return Err(syntax(statement));
            }
            StartSpec::After(after.to_owned())
        } else {
            StartSpec::Day(parse_date(parts[1]).ok_or_else(|| syntax(statement))?)
        };
        let duration = parse_duration(parts[2]).ok_or_else(|| syntax(statement))?;
        if tasks.len() >= MAX_NODES {
            return Err(DiagramError::Limit("300 nodes"));
        }
        if current_section.is_none() {
            if section_list.len() >= MAX_NODES {
                return Err(DiagramError::Limit("300 nodes"));
            }
            section_list.push(Section {
                name: String::new(),
                tasks: Vec::new(),
            });
            current_section = Some(0);
        }
        let task_index = tasks.len();
        ids.insert(id.to_owned(), task_index);
        tasks.push(RawTask {
            name: name.to_owned(),
            start,
            duration,
        });
        if let Some(section) = current_section {
            section_list[section].tasks.push(task_index);
        }
    }
    if tasks.is_empty() {
        return Err(DiagramError::Empty);
    }
    let mut starts: Vec<Option<f32>> = vec![None; tasks.len()];
    let mut resolved_count = 0usize;
    for _ in 0..tasks.len() {
        let mut changed = false;
        for (index, task) in tasks.iter().enumerate() {
            if starts[index].is_some() {
                continue;
            }
            match &task.start {
                StartSpec::Day(day) => {
                    starts[index] = Some(*day as f32);
                    resolved_count += 1;
                    changed = true;
                }
                StartSpec::After(id) => {
                    if let Some(&dep) = ids.get(id)
                        && let Some(dep_start) = starts[dep]
                    {
                        starts[index] = Some(dep_start + tasks[dep].duration);
                        resolved_count += 1;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    if resolved_count != tasks.len() || starts.iter().any(Option::is_none) {
        return Err(syntax(0));
    }
    let mut dependencies = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        if let StartSpec::After(id) = &task.start
            && let Some(&dep) = ids.get(id)
        {
            if dependencies.len() >= MAX_EDGES {
                return Err(DiagramError::Limit("600 edges"));
            }
            dependencies.push((dep, index));
        }
    }
    let resolved: Vec<(f32, f32)> = starts
        .into_iter()
        .enumerate()
        .map(|(index, start)| (start.unwrap_or_default(), tasks[index].duration))
        .collect();
    layout(
        &title,
        &section_list,
        &tasks,
        &resolved,
        &dependencies,
        font_scale,
        metrics,
    )
}

fn parse_duration(text: &str) -> Option<f32> {
    let (number, unit) = if let Some(number) = text.strip_suffix('d') {
        (number, 1.0f32)
    } else {
        (text.strip_suffix('w')?, 7.0f32)
    };
    let value: f32 = number.trim().parse().ok()?;
    if !value.is_finite() || value <= 0.0 || value > 3650.0 {
        return None;
    }
    Some(value * unit)
}

fn parse_date(text: &str) -> Option<i64> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].is_empty() || parts[2].is_empty() {
        return None;
    }
    let year: i64 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let day: u32 = parts[2].parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    if day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month as i64 + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 }.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year as i32, month as u32, day as u32)
}

fn layout(
    title: &str,
    sections: &[Section],
    tasks: &[RawTask],
    resolved: &[(f32, f32)],
    dependencies: &[(usize, usize)],
    scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let margin = 16.0 * scale;
    let title_font = 15.0 * scale;
    let section_font = 12.0 * scale;
    let label_font = 12.0 * scale;
    let axis_font = 10.0 * scale;
    let row_height = 28.0 * scale;
    let section_height = 22.0 * scale;
    let axis_height = 22.0 * scale;
    let title_height = if title.is_empty() {
        0.0
    } else {
        measure_text(title, title_font, &metrics).1 + 10.0 * scale
    };
    let min_day = resolved
        .iter()
        .map(|(start, _)| *start)
        .fold(f32::INFINITY, f32::min);
    let max_day = resolved
        .iter()
        .map(|(start, duration)| *start + *duration)
        .fold(f32::NEG_INFINITY, f32::max);
    if !min_day.is_finite() || !max_day.is_finite() || max_day <= min_day {
        return Err(DiagramError::Layout);
    }
    let day_count = (max_day - min_day).ceil().max(1.0);
    let timeline_width = (day_count * 46.0 * scale).clamp(180.0 * scale, 900.0 * scale);
    let day_width = timeline_width / day_count;
    let left_width = tasks
        .iter()
        .map(|task| measure_text(&task.name, label_font, &metrics).0)
        .chain(
            sections
                .iter()
                .map(|section| measure_text(&section.name, section_font, &metrics).0),
        )
        .fold(0.0f32, f32::max)
        .max(100.0 * scale)
        + 18.0 * scale;
    let timeline_x = margin + left_width;
    let width = timeline_x + timeline_width + margin;
    let content_top = margin + title_height + axis_height;
    let mut cursor_y = content_top;
    let mut section_positions: Vec<f32> = Vec::new();
    let mut task_rows: Vec<f32> = vec![0.0; tasks.len()];
    for section in sections {
        section_positions.push(cursor_y);
        cursor_y += if section.name.is_empty() {
            0.0
        } else {
            section_height
        };
        for &task_index in &section.tasks {
            task_rows[task_index] = cursor_y;
            cursor_y += row_height;
        }
    }
    let height = cursor_y + margin;
    let mut parts = SceneParts::default();
    if !title.is_empty() {
        let (text_width, text_height) = measure_text(title, title_font, &metrics);
        parts.add_label(label_box(
            title,
            (width - text_width) * 0.5,
            margin,
            text_width,
            text_height,
            title_font,
            false,
        ));
    }
    let axis_y = margin + title_height;
    let step_days = ((day_count / 14.0).ceil() as usize).max(1);
    let mut day_offset = 0usize;
    while (day_offset as f32) < day_count {
        let x = timeline_x + day_offset as f32 * day_width;
        emit_line(
            &mut parts.node_detail_commands,
            Point {
                x,
                y: axis_y + axis_height * 0.7,
            },
            Point {
                x,
                y: height - margin,
            },
        );
        let date = civil_from_days(min_day.floor() as i64 + day_offset as i64);
        let label = format!("{:02}-{:02}", date.1, date.2);
        let (text_width, text_height) = measure_text(&label, axis_font, &metrics);
        parts.add_label(label_box(
            &label,
            x - text_width * 0.5,
            axis_y,
            text_width.max(1.0),
            text_height,
            axis_font,
            false,
        ));
        day_offset += step_days;
    }
    for (section_index, section) in sections.iter().enumerate() {
        let section_y = section_positions[section_index];
        if !section.name.is_empty() {
            let (_, text_height) = measure_text(&section.name, section_font, &metrics);
            parts.add_label(label_box(
                &section.name,
                margin,
                section_y + (section_height - text_height) * 0.5,
                left_width - 12.0 * scale,
                text_height.max(1.0),
                section_font,
                false,
            ));
        }
        for &task_index in &section.tasks {
            let task = &tasks[task_index];
            let (start, duration) = resolved[task_index];
            let row_y = task_rows[task_index];
            let (text_width, text_height) = measure_text(&task.name, label_font, &metrics);
            parts.add_label(label_box(
                &task.name,
                margin,
                row_y + (row_height - text_height) * 0.5,
                (left_width - 12.0 * scale).max(text_width),
                text_height.max(1.0),
                label_font,
                false,
            ));
            let bar = Rect::new(
                timeline_x + (start - min_day) * day_width,
                row_y + 6.0 * scale,
                (duration * day_width).max(4.0 * scale),
                row_height - 12.0 * scale,
            );
            emit_polygon(&mut parts.node_commands, &rect_points(bar));
        }
    }
    for &(from_index, to_index) in dependencies {
        let (from_start, from_duration) = resolved[from_index];
        let (to_start, _) = resolved[to_index];
        let from_y = task_rows[from_index] + row_height * 0.5;
        let to_y = task_rows[to_index] + row_height * 0.5;
        let start_x = timeline_x + (from_start - min_day + from_duration) * day_width;
        let end_x = timeline_x + (to_start - min_day) * day_width;
        let start = Point {
            x: start_x,
            y: from_y,
        };
        let end = Point { x: end_x, y: to_y };
        let mut points = vec![start];
        if (end_x - start_x).abs() > f32::EPSILON {
            let mid_x = (start_x + end_x) * 0.5;
            points.push(Point {
                x: mid_x,
                y: from_y,
            });
            points.push(Point { x: mid_x, y: to_y });
        }
        points.push(end);
        emit_polyline(&mut parts.edge_commands, &points);
        let previous = points.iter().rev().nth(1).copied().unwrap_or(start);
        let head = arrow_triangle(end, previous, scale);
        emit_polygon(&mut parts.edge_fill_commands, &head);
    }
    parts.finish(width, height, title_font.max(section_font))
}
