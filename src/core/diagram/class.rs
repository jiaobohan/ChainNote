//! Mermaid `classDiagram` subset: class boxes, members and relationships.

use std::collections::HashMap;

use super::entity::{self, EntityBox, EntityEdge};
use super::{
    DiagramError, FontMetrics, MAX_EDGE_LABEL_CHARS, MAX_EDGES, MAX_LABEL_CHARS, MAX_LABEL_LINES,
    MAX_NODES, syntax, unsupported, validate_chars,
};

pub(crate) fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<super::DiagramScene, DiagramError> {
    let mut entities: Vec<EntityBox> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<EntityEdge> = Vec::new();
    let mut block: Option<usize> = None;
    for (line_index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        let statement = line_index + 1;
        if let Some(entity_index) = block {
            if line == "}" {
                block = None;
                continue;
            }
            if line.is_empty() || line.starts_with("%%") {
                continue;
            }
            validate_chars(line, MAX_LABEL_CHARS, "256-character label")?;
            entities[entity_index].body.push(line.to_owned());
            if entities[entity_index].body.len() > MAX_LABEL_LINES {
                return Err(DiagramError::Limit("label lines"));
            }
            continue;
        }
        if line.is_empty() || line.starts_with("%%") || line == "classDiagram" {
            continue;
        }
        if let Some(rest) = line.strip_prefix("class")
            && rest.starts_with(char::is_whitespace)
        {
            let rest = rest.trim();
            let (name, opens_block) = match rest.strip_suffix('{') {
                Some(name) => (name.trim(), true),
                None => (rest.trim(), false),
            };
            if name.is_empty() || name.contains(char::is_whitespace) || name.contains(':') {
                return Err(syntax(statement));
            }
            validate_chars(name, MAX_LABEL_CHARS, "256-character label")?;
            let entity = ensure_entity(&mut entities, &mut index, name, statement)?;
            if opens_block {
                block = Some(entity);
            }
            continue;
        }
        if let Some((left, label)) = split_relation_line(line) {
            let label = label.trim();
            if label.is_empty() {
                return Err(syntax(statement));
            }
            validate_chars(label, MAX_EDGE_LABEL_CHARS, "128-character edge label")?;
            let Some((from, to, arrow)) = parse_relation(left) else {
                return Err(syntax(statement));
            };
            if from.is_empty()
                || to.is_empty()
                || from.contains(char::is_whitespace)
                || to.contains(char::is_whitespace)
            {
                return Err(syntax(statement));
            }
            let from_index = ensure_entity(&mut entities, &mut index, from, statement)?;
            let to_index = ensure_entity(&mut entities, &mut index, to, statement)?;
            if edges.len() >= MAX_EDGES {
                return Err(DiagramError::Limit("600 edges"));
            }
            edges.push(EntityEdge {
                from: from_index,
                to: to_index,
                label: Some(label.to_owned()),
                arrow,
                start_marker: None,
                end_marker: None,
            });
            continue;
        }
        if let Some((name, member)) = line.split_once(':') {
            let name = name.trim();
            let member = member.trim();
            if name.is_empty() || name.contains(char::is_whitespace) || member.is_empty() {
                return Err(syntax(statement));
            }
            validate_chars(member, MAX_LABEL_CHARS, "256-character label")?;
            let entity = ensure_entity(&mut entities, &mut index, name, statement)?;
            entities[entity].body.push(member.to_owned());
            if entities[entity].body.len() > MAX_LABEL_LINES {
                return Err(DiagramError::Limit("label lines"));
            }
            continue;
        }
        return Err(unsupported(statement));
    }
    if block.is_some() {
        return Err(syntax(source.lines().count()));
    }
    if entities.is_empty() {
        return Err(DiagramError::Empty);
    }
    entity::layout(&entities, &edges, font_scale, metrics)
}

fn split_relation_line(line: &str) -> Option<(&str, &str)> {
    let (left, label) = line.split_once(':')?;
    let left = left.trim();
    if left.is_empty() || label.trim().is_empty() {
        return None;
    }
    Some((left, label))
}

fn parse_relation(left: &str) -> Option<(&str, &str, bool)> {
    let bytes = left.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if !is_relation_char(bytes[index]) {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && is_relation_char(bytes[index]) {
            index += 1;
        }
        let token = &left[start..index];
        let has_link = token.contains('-') || token.contains('.');
        if token.len() >= 2 && has_link {
            let from = left[..start].trim();
            let to = left[index..].trim();
            if from.is_empty() || to.is_empty() {
                return None;
            }
            return Some((from, to, token.contains('>')));
        }
    }
    None
}

fn is_relation_char(byte: u8) -> bool {
    matches!(byte, b'-' | b'.' | b'<' | b'>' | b'|' | b'*' | b'o')
}

fn ensure_entity(
    entities: &mut Vec<EntityBox>,
    index: &mut HashMap<String, usize>,
    name: &str,
    statement: usize,
) -> Result<usize, DiagramError> {
    if name.is_empty() {
        return Err(syntax(statement));
    }
    validate_chars(name, MAX_LABEL_CHARS, "256-character label")?;
    if let Some(&existing) = index.get(name) {
        return Ok(existing);
    }
    if entities.len() >= MAX_NODES {
        return Err(DiagramError::Limit("300 nodes"));
    }
    let position = entities.len();
    entities.push(EntityBox {
        title: name.to_owned(),
        body: Vec::new(),
    });
    index.insert(name.to_owned(), position);
    Ok(position)
}
