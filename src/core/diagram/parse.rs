//! Mermaid flowchart subset parser.
//!
//! The accepted grammar is intentionally small and strict. Anything outside
//! the documented subset returns a typed error so the caller can fall back to
//! the plain fenced code block; the parser never guesses a diagram from
//! partial input.

use std::collections::HashMap;

use super::{
    DiagramError, MAX_EDGE_LABEL_CHARS, MAX_EDGES, MAX_LABEL_CHARS, MAX_LABEL_LINES, MAX_NODES,
    MAX_SOURCE_BYTES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Down,
    Up,
    Right,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeShape {
    Rect,
    Rounded,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    DoubleCircle,
    Asymmetric,
    Rhombus,
    Hexagon,
    Parallelogram,
    ParallelogramAlt,
    Trapezoid,
    TrapezoidAlt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EdgeStyle {
    Solid,
    Dotted,
    Thick,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlowNode {
    pub id: String,
    pub label: String,
    pub shape: NodeShape,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlowEdge {
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
    pub style: EdgeStyle,
    pub arrow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Flowchart {
    pub direction: Direction,
    pub nodes: Vec<FlowNode>,
    pub edges: Vec<FlowEdge>,
}

/// Internal parse failure before it is attributed to a statement index.
enum ParseFail {
    Syntax,
    Limit(&'static str),
}

impl ParseFail {
    fn into_error(self, index: usize) -> DiagramError {
        match self {
            Self::Syntax => DiagramError::Syntax { index },
            Self::Limit(limit) => DiagramError::Limit(limit),
        }
    }
}

pub(crate) fn parse(source: &str) -> Result<Flowchart, DiagramError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(DiagramError::Limit("64 KiB source"));
    }
    let statements = split_statements(source);
    let mut iter = statements.into_iter();
    let Some(header) = iter.next() else {
        return Err(DiagramError::Empty);
    };
    let direction = parse_header(&header)?;
    let mut builder = Builder::default();
    for (index, statement) in iter.enumerate() {
        if is_ignored_directive(&statement) {
            continue;
        }
        let first = statement.split_whitespace().next().unwrap_or_default();
        if matches!(first, "subgraph" | "end" | "direction") {
            return Err(DiagramError::Unsupported { index: index + 1 });
        }
        builder
            .parse_statement(&statement)
            .map_err(|fail| fail.into_error(index + 1))?;
    }
    if builder.nodes.is_empty() {
        return Err(DiagramError::Empty);
    }
    Ok(Flowchart {
        direction,
        nodes: builder.nodes,
        edges: builder.edges,
    })
}

/// Split lines and `;` into statements, dropping `%%` comments.
///
/// Semicolons, newlines and `%%` inside double-quoted labels are literal so a
/// quoted label can keep punctuation. Unquoted labels stay line-oriented.
fn split_statements(source: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let bytes = source.as_bytes();
    let mut index = 0usize;
    let mut in_quotes = false;
    while index < bytes.len() {
        let Some(character) = source[index..].chars().next() else {
            break;
        };
        let len = character.len_utf8();
        if in_quotes {
            current.push(character);
            if character == '"' {
                in_quotes = false;
            }
            index += len;
            continue;
        }
        if character == '"' {
            in_quotes = true;
            current.push(character);
            index += len;
            continue;
        }
        if character == '%' && bytes.get(index + 1) == Some(&b'%') {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if character == '\n' || character == ';' {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                statements.push(trimmed.to_owned());
            }
            current.clear();
            index += len;
            continue;
        }
        current.push(character);
        index += len;
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        statements.push(trimmed.to_owned());
    }
    statements
}

fn parse_header(header: &str) -> Result<Direction, DiagramError> {
    let mut parts = header.split_whitespace();
    let keyword = parts.next().ok_or(DiagramError::Empty)?;
    if !matches!(keyword, "flowchart" | "graph") {
        return Err(DiagramError::Header);
    }
    let direction = match parts.next() {
        None => Direction::Down,
        Some("TD") | Some("TB") | Some("td") | Some("tb") => Direction::Down,
        Some("BT") | Some("bt") => Direction::Up,
        Some("LR") | Some("lr") => Direction::Right,
        Some("RL") | Some("rl") => Direction::Left,
        Some(_) => return Err(DiagramError::Header),
    };
    if parts.next().is_some() {
        return Err(DiagramError::Header);
    }
    Ok(direction)
}

/// Whether a statement is one of the ignored styling/interaction directives.
fn is_ignored_directive(statement: &str) -> bool {
    const DIRECTIVES: &[&str] = &[
        "style",
        "classDef",
        "class",
        "cssClass",
        "linkStyle",
        "click",
        "accTitle",
        "accDescr",
    ];
    DIRECTIVES.iter().any(|directive| {
        statement.strip_prefix(directive).is_some_and(|rest| {
            rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with(':')
        })
    })
}

#[derive(Default)]
struct Builder {
    nodes: Vec<FlowNode>,
    index: HashMap<String, usize>,
    edges: Vec<FlowEdge>,
}

impl Builder {
    fn node(&mut self, id: &str) -> Result<usize, ParseFail> {
        if let Some(&index) = self.index.get(id) {
            return Ok(index);
        }
        if self.nodes.len() >= MAX_NODES {
            return Err(ParseFail::Limit("300 nodes"));
        }
        let index = self.nodes.len();
        self.nodes.push(FlowNode {
            id: id.to_owned(),
            label: id.to_owned(),
            shape: NodeShape::Rect,
        });
        self.index.insert(id.to_owned(), index);
        Ok(index)
    }

    fn parse_statement(&mut self, statement: &str) -> Result<(), ParseFail> {
        let mut cursor = Cursor {
            text: statement,
            pos: 0,
        };
        cursor.skip_ws();
        let mut left = cursor.parse_node_group(self)?;
        loop {
            cursor.skip_ws();
            if cursor.at_end() {
                break;
            }
            let edge = cursor.parse_edge()?;
            cursor.skip_ws();
            let right = cursor.parse_node_group(self)?;
            for &from in &left {
                for &to in &right {
                    if self.edges.len() >= MAX_EDGES {
                        return Err(ParseFail::Limit("600 edges"));
                    }
                    self.edges.push(FlowEdge {
                        from,
                        to,
                        label: edge.label.clone(),
                        style: edge.style,
                        arrow: edge.arrow,
                    });
                }
            }
            left = right;
        }
        Ok(())
    }
}

struct Cursor<'a> {
    text: &'a str,
    pos: usize,
}

#[derive(Clone, Copy)]
struct RawLabel<'a> {
    text: &'a str,
    quoted: bool,
}

#[derive(Clone)]
struct ParsedEdge {
    style: EdgeStyle,
    arrow: bool,
    label: Option<String>,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn skip_ws(&mut self) {
        while let Some(character) = self.peek() {
            if matches!(character, ' ' | '\t') {
                self.pos += character.len_utf8();
            } else {
                break;
            }
        }
    }

    fn advance(&mut self, len: usize) {
        self.pos = (self.pos + len).min(self.text.len());
    }

    fn parse_id(&mut self) -> Result<&'a str, ParseFail> {
        let rest = self.rest();
        let bytes = rest.as_bytes();
        let Some(&first) = bytes.first() else {
            return Err(ParseFail::Syntax);
        };
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return Err(ParseFail::Syntax);
        }
        let mut end = 1usize;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        let id = &rest[..end];
        self.advance(end);
        Ok(id)
    }

    fn parse_node_group(&mut self, builder: &mut Builder) -> Result<Vec<usize>, ParseFail> {
        let mut nodes = Vec::new();
        loop {
            nodes.push(self.parse_node_ref(builder)?);
            self.skip_ws();
            if self.peek() == Some('&') {
                self.advance(1);
                self.skip_ws();
                continue;
            }
            break;
        }
        Ok(nodes)
    }

    fn parse_node_ref(&mut self, builder: &mut Builder) -> Result<usize, ParseFail> {
        let id = self.parse_id()?;
        let index = builder.node(id)?;
        if let Some((shape, raw)) = self.parse_shape()? {
            let label = normalize_node_label(raw)?;
            builder.nodes[index].label = label;
            builder.nodes[index].shape = shape;
        }
        Ok(index)
    }

    fn parse_shape(&mut self) -> Result<Option<(NodeShape, RawLabel<'a>)>, ParseFail> {
        let rest = self.rest();
        const SHAPES: &[(&str, &str, NodeShape)] = &[
            ("(((", ")))", NodeShape::DoubleCircle),
            ("((", "))", NodeShape::Circle),
            ("([", "])", NodeShape::Stadium),
            ("[(", ")]", NodeShape::Cylinder),
            ("[[", "]]", NodeShape::Subroutine),
            ("{{", "}}", NodeShape::Hexagon),
            ("[", "]", NodeShape::Rect),
            ("(", ")", NodeShape::Rounded),
            ("{", "}", NodeShape::Rhombus),
            (">", "]", NodeShape::Asymmetric),
        ];
        if rest.starts_with("[/") {
            self.advance(2);
            return self.parse_slanted('/').map(Some);
        }
        if rest.starts_with("[\\") {
            self.advance(2);
            return self.parse_slanted('\\').map(Some);
        }
        for &(open, close, shape) in SHAPES {
            if rest.starts_with(open) {
                self.advance(open.len());
                let raw = self.parse_label_until(close)?;
                return Ok(Some((shape, raw)));
            }
        }
        Ok(None)
    }

    /// Parse `[/.../]`, `[\...\]`, `[/...\]` and `[\.../]`.
    fn parse_slanted(&mut self, open: char) -> Result<(NodeShape, RawLabel<'a>), ParseFail> {
        let (raw, close) = if self.quoted_label_ahead() {
            let raw = self.parse_quoted_label()?;
            self.skip_ws();
            let close = self.peek().ok_or(ParseFail::Syntax)?;
            if !matches!(close, '/' | '\\') {
                return Err(ParseFail::Syntax);
            }
            self.advance(close.len_utf8());
            if self.peek() != Some(']') {
                return Err(ParseFail::Syntax);
            }
            self.advance(1);
            (raw, close)
        } else {
            let rest = self.rest();
            let bytes = rest.as_bytes();
            let mut found = None;
            let mut index = 0usize;
            while index + 1 < bytes.len() {
                if matches!(bytes[index], b'/' | b'\\') && bytes[index + 1] == b']' {
                    found = Some(index);
                    break;
                }
                index += 1;
            }
            let Some(index) = found else {
                return Err(ParseFail::Syntax);
            };
            let close = bytes[index] as char;
            let label = &rest[..index];
            self.advance(index + 2);
            (
                RawLabel {
                    text: label,
                    quoted: false,
                },
                close,
            )
        };
        let shape = match (open, close) {
            ('/', '/') => NodeShape::Parallelogram,
            ('\\', '\\') => NodeShape::ParallelogramAlt,
            ('/', '\\') => NodeShape::Trapezoid,
            ('\\', '/') => NodeShape::TrapezoidAlt,
            _ => return Err(ParseFail::Syntax),
        };
        Ok((shape, raw))
    }

    fn quoted_label_ahead(&mut self) -> bool {
        let mut probe = self.pos;
        while let Some(character) = self.text.get(probe..).and_then(|rest| rest.chars().next()) {
            if matches!(character, ' ' | '\t') {
                probe += character.len_utf8();
            } else {
                return character == '"';
            }
        }
        false
    }

    fn parse_label_until(&mut self, close: &str) -> Result<RawLabel<'a>, ParseFail> {
        if self.quoted_label_ahead() {
            let raw = self.parse_quoted_label()?;
            self.skip_ws();
            if !self.rest().starts_with(close) {
                return Err(ParseFail::Syntax);
            }
            self.advance(close.len());
            return Ok(raw);
        }
        let rest = self.rest();
        let Some(index) = rest.find(close) else {
            return Err(ParseFail::Syntax);
        };
        let label = &rest[..index];
        self.advance(index + close.len());
        Ok(RawLabel {
            text: label,
            quoted: false,
        })
    }

    fn parse_quoted_label(&mut self) -> Result<RawLabel<'a>, ParseFail> {
        self.skip_ws();
        if self.peek() != Some('"') {
            return Err(ParseFail::Syntax);
        }
        self.advance(1);
        let rest = self.rest();
        let Some(index) = rest.find('"') else {
            return Err(ParseFail::Syntax);
        };
        let label = &rest[..index];
        self.advance(index + 1);
        Ok(RawLabel {
            text: label,
            quoted: true,
        })
    }

    fn parse_edge(&mut self) -> Result<ParsedEdge, ParseFail> {
        let rest = self.rest();
        let (style, arrow, inline_label, consumed) = if rest.starts_with("-.") {
            parse_dotted_edge(rest)?
        } else if rest.starts_with("--") {
            parse_dashed_edge(rest, EdgeStyle::Solid)?
        } else if rest.starts_with("==") {
            parse_dashed_edge(rest, EdgeStyle::Thick)?
        } else {
            return Err(ParseFail::Syntax);
        };
        self.advance(consumed);
        let mut label = inline_label;
        self.skip_ws();
        if self.peek() == Some('|') {
            if label.is_some() {
                return Err(ParseFail::Syntax);
            }
            self.advance(1);
            let rest = self.rest();
            let Some(index) = rest.find('|') else {
                return Err(ParseFail::Syntax);
            };
            let raw = &rest[..index];
            self.advance(index + 1);
            label = Some(normalize_edge_label(parse_pipe_label(raw))?);
        }
        Ok(ParsedEdge {
            style,
            arrow,
            label,
        })
    }
}

fn parse_pipe_label(raw: &str) -> RawLabel<'_> {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        RawLabel {
            text: &trimmed[1..trimmed.len() - 1],
            quoted: true,
        }
    } else {
        RawLabel {
            text: trimmed,
            quoted: false,
        }
    }
}

/// Parse a `--` / `==` edge token with an optional inline label.
///
/// Returns `(style, arrow, label, consumed_bytes)`.
fn parse_dashed_edge(
    rest: &str,
    style: EdgeStyle,
) -> Result<(EdgeStyle, bool, Option<String>, usize), ParseFail> {
    let marker = if style == EdgeStyle::Thick {
        b'='
    } else {
        b'-'
    };
    let bytes = rest.as_bytes();
    let mut index = 0usize;
    while bytes.get(index) == Some(&marker) {
        index += 1;
    }
    if index < 2 {
        return Err(ParseFail::Syntax);
    }
    match bytes.get(index).copied() {
        Some(b'>') => Ok((style, true, None, index + 1)),
        Some(b'|') => Ok((style, false, None, index)),
        Some(b' ' | b'\t') => {
            // Try the labelled form first; when no terminator follows this is
            // an ordinary `---` link with spaces around it.
            if let Some((raw, consumed, arrow)) = scan_labelled(&rest[index..], marker) {
                let label = normalize_edge_label(raw)?;
                return Ok((style, arrow, Some(label), index + consumed));
            }
            Ok((style, false, None, index))
        }
        None => Ok((style, false, None, index)),
        Some(_) => Err(ParseFail::Syntax),
    }
}

/// Scan a labelled solid/thick edge: `-- text -->`, `--- text ---`,
/// `== text ==>` and `=== text ===` (extra marker characters accepted).
fn scan_labelled(rest: &str, marker: u8) -> Option<(RawLabel<'_>, usize, bool)> {
    let bytes = rest.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] != marker {
            index += 1;
            continue;
        }
        let start = index;
        while bytes.get(index) == Some(&marker) {
            index += 1;
        }
        let run = index - start;
        if bytes.get(index) == Some(&b'>') && run >= 2 {
            let raw = &rest[..start];
            return Some((
                RawLabel {
                    text: raw,
                    quoted: false,
                },
                index + 1,
                true,
            ));
        }
        if run >= 3 {
            let raw = &rest[..start];
            return Some((
                RawLabel {
                    text: raw,
                    quoted: false,
                },
                index,
                false,
            ));
        }
    }
    None
}

/// Parse `-.->`, `-.-`, `-. text .->` and `-. text .-`.
fn parse_dotted_edge(rest: &str) -> Result<(EdgeStyle, bool, Option<String>, usize), ParseFail> {
    let after = rest.strip_prefix("-.").ok_or(ParseFail::Syntax)?;
    if after.starts_with("->") {
        return Ok((EdgeStyle::Dotted, true, None, 4));
    }
    if after.starts_with('-') {
        let mut run = 0usize;
        let bytes = after.as_bytes();
        while bytes.get(run) == Some(&b'-') {
            run += 1;
        }
        return Ok((EdgeStyle::Dotted, false, None, 2 + run));
    }
    if after.starts_with([' ', '\t']) {
        let bytes = rest.as_bytes();
        let mut index = 2usize;
        while index < bytes.len() {
            if bytes[index] != b'.' {
                index += 1;
                continue;
            }
            let mut cursor = index + 1;
            if bytes.get(cursor) != Some(&b'-') {
                index += 1;
                continue;
            }
            let run_start = cursor;
            while bytes.get(cursor) == Some(&b'-') {
                cursor += 1;
            }
            let arrow = bytes.get(cursor) == Some(&b'>');
            let consumed = if arrow { cursor + 1 } else { cursor };
            if arrow || cursor - run_start >= 1 {
                let raw = &rest[2..index];
                let label = normalize_edge_label(RawLabel {
                    text: raw,
                    quoted: false,
                })?;
                return Ok((EdgeStyle::Dotted, arrow, Some(label), consumed));
            }
            index = cursor;
        }
    }
    Err(ParseFail::Syntax)
}

fn normalize_node_label(raw: RawLabel<'_>) -> Result<String, ParseFail> {
    normalize_label(raw, MAX_LABEL_CHARS, MAX_LABEL_LINES, "256-character label")
}

fn normalize_edge_label(raw: RawLabel<'_>) -> Result<String, ParseFail> {
    normalize_label(
        raw,
        MAX_EDGE_LABEL_CHARS,
        MAX_LABEL_LINES,
        "128-character edge label",
    )
}

fn normalize_label(
    raw: RawLabel<'_>,
    max_chars: usize,
    max_lines: usize,
    limit_name: &'static str,
) -> Result<String, ParseFail> {
    let text = if raw.quoted {
        raw.text.to_owned()
    } else {
        raw.text.trim().to_owned()
    };
    let mut normalized = String::with_capacity(text.len());
    let mut remaining = text.as_str();
    while !remaining.is_empty() {
        if let Some(rest) = strip_br_tag(remaining) {
            normalized.push('\n');
            remaining = rest;
            continue;
        }
        let character = remaining.chars().next().ok_or(ParseFail::Syntax)?;
        let len = character.len_utf8();
        match character {
            '\t' => normalized.push(' '),
            '\n' => normalized.push('\n'),
            character if character.is_control() => return Err(ParseFail::Syntax),
            character => normalized.push(character),
        }
        remaining = &remaining[len..];
    }
    if normalized.chars().count() > max_chars {
        return Err(ParseFail::Limit(limit_name));
    }
    if normalized.split('\n').count() > max_lines {
        return Err(ParseFail::Limit("label lines"));
    }
    Ok(normalized)
}

/// Strip a case-insensitive `<br>`, `<br/>` or `<br />` tag prefix.
fn strip_br_tag(text: &str) -> Option<&str> {
    let lower = text.get(..4).map(str::to_ascii_lowercase);
    if lower.as_deref() == Some("<br>") {
        return text.get(4..);
    }
    let lower6 = text.get(..5).map(str::to_ascii_lowercase);
    if lower6.as_deref() == Some("<br/>") {
        return text.get(5..);
    }
    let lower7 = text.get(..6).map(str::to_ascii_lowercase);
    if lower7.as_deref() == Some("<br />") {
        return text.get(6..);
    }
    None
}
