//! Mermaid `erDiagram` subset: entities, attributes and relationships.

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
        if line.is_empty() || line.starts_with("%%") || line == "erDiagram" {
            continue;
        }
        if let Some(rest) = line.strip_suffix('{') {
            let name = rest.trim();
            if name.is_empty() || name.contains(char::is_whitespace) || name.contains(':') {
                return Err(syntax(statement));
            }
            let entity = ensure_entity(&mut entities, &mut index, name, statement)?;
            block = Some(entity);
            continue;
        }
        if let Some(edge) = parse_relationship(line, &mut entities, &mut index, statement)? {
            if edges.len() >= MAX_EDGES {
                return Err(DiagramError::Limit("600 edges"));
            }
            edges.push(edge);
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

fn parse_relationship(
    line: &str,
    entities: &mut Vec<EntityBox>,
    index: &mut HashMap<String, usize>,
    statement: usize,
) -> Result<Option<EntityEdge>, DiagramError> {
    let (left, label) = match line.split_once(':') {
        Some((left, label)) => (left.trim(), Some(label.trim())),
        None => (line.trim(), None),
    };
    let Some((from, to, token)) = split_relationship(left) else {
        return Ok(None);
    };
    if from.is_empty()
        || to.is_empty()
        || from.contains(char::is_whitespace)
        || to.contains(char::is_whitespace)
    {
        return Err(syntax(statement));
    }
    if let Some(label) = label {
        if label.is_empty() {
            return Err(syntax(statement));
        }
        validate_chars(label, MAX_EDGE_LABEL_CHARS, "128-character edge label")?;
    }
    let (start_marker, end_marker) = split_cardinality(token).ok_or_else(|| syntax(statement))?;
    let from_index = ensure_entity(entities, index, from, statement)?;
    let to_index = ensure_entity(entities, index, to, statement)?;
    Ok(Some(EntityEdge {
        from: from_index,
        to: to_index,
        label: label.map(str::to_owned),
        arrow: false,
        start_marker: Some(start_marker.to_owned()),
        end_marker: Some(end_marker.to_owned()),
    }))
}

fn split_relationship(left: &str) -> Option<(&str, &str, &str)> {
    let bytes = left.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if !is_relationship_char(bytes[index]) {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && is_relationship_char(bytes[index]) {
            index += 1;
        }
        let token = &left[start..index];
        if token.contains("--") || token.contains("..") {
            let from = left[..start].trim();
            let to = left[index..].trim();
            if !from.is_empty() && !to.is_empty() {
                return Some((from, to, token));
            }
        }
    }
    None
}

fn split_cardinality(token: &str) -> Option<(&str, &str)> {
    if let Some(position) = token.find("--") {
        return Some((&token[..position], &token[position + 2..]));
    }
    if let Some(position) = token.find("..") {
        return Some((&token[..position], &token[position + 2..]));
    }
    None
}

fn is_relationship_char(byte: u8) -> bool {
    matches!(byte, b'-' | b'.' | b'|' | b'o' | b'{' | b'}' | b'<' | b'>')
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
