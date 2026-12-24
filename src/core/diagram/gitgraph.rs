//! Mermaid `gitGraph` subset: commits on lanes with branch/checkout/merge.

use std::collections::HashMap;

use super::draw::{
    Point, SceneParts, centered_label, ellipse_points, emit_polygon, emit_polyline, label_box,
    measure_text,
};
use super::{
    DiagramError, FontMetrics, MAX_EDGE_LABEL_CHARS, MAX_LABEL_CHARS, MAX_NODES, syntax,
    unsupported, validate_chars,
};

struct Branch {
    name: String,
    lane: usize,
    head: Option<usize>,
    fork_from: Option<usize>,
}

struct Commit {
    lane: usize,
    step: usize,
    parents: Vec<usize>,
    label: Option<String>,
}

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut branches: Vec<Branch> = vec![Branch {
        name: "main".to_owned(),
        lane: 0,
        head: None,
        fork_from: None,
    }];
    let mut branch_index: HashMap<String, usize> = HashMap::new();
    branch_index.insert("main".to_owned(), 0);
    let mut current = 0usize;
    let mut commits: Vec<Commit> = Vec::new();
    for (line_index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") || line == "gitGraph" {
            continue;
        }
        let statement = line_index + 1;
        if line == "commit" || line.starts_with("commit ") {
            let mut label = line.strip_prefix("commit").unwrap_or("").trim();
            if let Some(rest) = label.strip_prefix(':') {
                label = rest.trim();
            }
            let label = if label.len() >= 2 && label.starts_with('"') && label.ends_with('"') {
                &label[1..label.len() - 1]
            } else {
                label
            };
            let label = label.trim();
            if !label.is_empty() {
                validate_chars(label, MAX_EDGE_LABEL_CHARS, "128-character edge label")?;
            }
            if commits.len() >= MAX_NODES {
                return Err(DiagramError::Limit("300 nodes"));
            }
            let branch = &mut branches[current];
            let parent = branch.head.or_else(|| branch.fork_from.take());
            let lane = branch.lane;
            let step = commits.len();
            let index = commits.len();
            commits.push(Commit {
                lane,
                step,
                parents: parent.into_iter().collect(),
                label: (!label.is_empty()).then(|| label.to_owned()),
            });
            branches[current].head = Some(index);
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("branch")
            .or_else(|| line.strip_prefix("checkout"))
            .or_else(|| line.strip_prefix("switch"))
            .or_else(|| line.strip_prefix("merge"))
        {
            if !rest.starts_with(char::is_whitespace) {
                return Err(unsupported(statement));
            }
            let name = rest.trim();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(syntax(statement));
            }
            validate_chars(name, MAX_LABEL_CHARS, "256-character label")?;
            if line.strip_prefix("branch").is_some() {
                if branch_index.contains_key(name) {
                    return Err(syntax(statement));
                }
                if branches.len() >= MAX_NODES {
                    return Err(DiagramError::Limit("300 nodes"));
                }
                let lane = branches.len();
                let fork_from = branches[current].head;
                branches.push(Branch {
                    name: name.to_owned(),
                    lane,
                    head: None,
                    fork_from,
                });
                branch_index.insert(name.to_owned(), lane);
                continue;
            }
            if line.starts_with("checkout") || line.starts_with("switch") {
                let Some(&index) = branch_index.get(name) else {
                    return Err(syntax(statement));
                };
                current = index;
                continue;
            }
            // merge
            let Some(&target) = branch_index.get(name) else {
                return Err(syntax(statement));
            };
            let target_head = branches[target].head;
            if commits.len() >= MAX_NODES {
                return Err(DiagramError::Limit("300 nodes"));
            }
            let mut parents = Vec::new();
            if let Some(head) = branches[current].head {
                parents.push(head);
            }
            if let Some(head) = target_head
                && !parents.contains(&head)
            {
                parents.push(head);
            }
            let lane = branches[current].lane;
            let step = commits.len();
            let index = commits.len();
            branches[current].head = Some(index);
            commits.push(Commit {
                lane,
                step,
                parents,
                label: None,
            });
            continue;
        }
        return Err(unsupported(statement));
    }
    if commits.is_empty() {
        return Err(DiagramError::Empty);
    }
    layout(&branches, &commits, font_scale, metrics)
}

fn layout(
    branches: &[Branch],
    commits: &[Commit],
    scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let margin = 16.0 * scale;
    let font_size = 12.0 * scale;
    let label_font = 11.0 * scale;
    let lane_gap = 44.0 * scale;
    let commit_gap = 64.0 * scale;
    let lane_label_width = branches
        .iter()
        .map(|branch| measure_text(&branch.name, font_size, &metrics).0)
        .fold(0.0f32, f32::max);
    let commit_label_width = commits
        .iter()
        .filter_map(|commit| commit.label.as_deref())
        .map(|label| measure_text(label, label_font, &metrics).0)
        .fold(0.0f32, f32::max);
    let left = margin + lane_label_width + 16.0 * scale + commit_label_width * 0.5;
    let first_commit_x = left;
    let lane_origin_y = margin + 24.0 * scale + 10.0 * scale;
    let max_step = commits.iter().map(|commit| commit.step).max().unwrap_or(0);
    let width = first_commit_x + max_step as f32 * commit_gap + margin + commit_label_width * 0.5;
    let max_lane = branches.iter().map(|branch| branch.lane).max().unwrap_or(0);
    let height = lane_origin_y + max_lane as f32 * lane_gap + margin + 16.0 * scale;
    let commit_point = |commit: &Commit| Point {
        x: first_commit_x + commit.step as f32 * commit_gap,
        y: lane_origin_y + commit.lane as f32 * lane_gap,
    };
    let mut parts = SceneParts::default();
    for branch in branches {
        let y = lane_origin_y + branch.lane as f32 * lane_gap;
        let (text_width, text_height) = measure_text(&branch.name, font_size, &metrics);
        parts.add_label(label_box(
            &branch.name,
            margin,
            y - text_height * 0.5,
            text_width.max(1.0),
            text_height,
            font_size,
            false,
        ));
    }
    for commit in commits {
        let point = commit_point(commit);
        for &parent in &commit.parents {
            let parent_point = commit_point(&commits[parent]);
            emit_polyline(&mut parts.edge_commands, &[parent_point, point]);
        }
        emit_polygon(
            &mut parts.node_commands,
            &ellipse_points(point, 6.0 * scale, 6.0 * scale, 20),
        );
        if let Some(label) = commit.label.as_deref() {
            parts.add_label(centered_label(
                label,
                Point {
                    x: point.x,
                    y: point.y - 18.0 * scale,
                },
                label_font,
                &metrics,
                0.0,
                0.0,
                false,
            ));
        }
    }
    parts.finish(width, height, font_size)
}
