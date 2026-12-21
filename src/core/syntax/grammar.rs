//! Declarative rule compilation and the cross-line scope/state machine.
//!
//! Grammars are described as ordered rules built from regular expressions and
//! scope kinds. A rule either paints one token or begins a persistent state
//! (`begin`/`end`) with nesting, child patterns, an optional per-line
//! `while` guard and capture groups. State rules can be included in several
//! languages without copying scanner logic: the compiler expands
//! [`RuleDef`] lists through [`GrammarBuilder::include`] and compiles each
//! state into one alternation regex, so priority is declaration order.

use std::fmt::Write as _;
use std::sync::OnceLock;

use regex::{Captures, Regex};

use super::{SyntaxKind, SyntaxSegment, push_segment};

/// Maximum persistent states kept on the syntax stack. Deeper nesting keeps
/// the capped stack instead of allocating or growing without bound.
pub(super) const MAX_FRAMES: usize = 8;

/// One persistent grammar state frame.
///
/// `depth` tracks nested `begin` occurrences inside the same state (nested
/// comments); `aux` stores an FNV-1a delimiter hash for heredoc states with
/// the top bit reserved for `<<-` tab stripping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Frame {
    pub(super) state: u16,
    pub(super) depth: u16,
    pub(super) aux: u64,
}

/// Cross-line syntax state between source lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntaxState {
    pub(super) frames: [Frame; MAX_FRAMES],
    pub(super) len: u8,
}

impl Default for SyntaxState {
    fn default() -> Self {
        Self {
            frames: [Frame::default(); MAX_FRAMES],
            len: 0,
        }
    }
}

impl SyntaxState {
    pub(super) fn top(&self) -> Option<&Frame> {
        let len = self.len as usize;
        (len > 0 && len <= MAX_FRAMES).then(|| &self.frames[len - 1])
    }

    pub(super) fn top_mut(&mut self) -> Option<&mut Frame> {
        let len = self.len as usize;
        (len > 0 && len <= MAX_FRAMES).then(|| &mut self.frames[len - 1])
    }

    pub(super) fn push(&mut self, frame: Frame) {
        let len = self.len as usize;
        if len < MAX_FRAMES {
            self.frames[len] = frame;
            self.len += 1;
        }
    }

    pub(super) fn pop(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            self.frames[self.len as usize] = Frame::default();
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum RuleAction {
    Token,
    Begin(usize),
    Increment,
    End,
}

#[derive(Clone, Debug)]
pub(super) struct RuleDef {
    pub(super) pattern: String,
    pub(super) scope: SyntaxKind,
    pub(super) captures: Vec<(u8, SyntaxKind)>,
    pub(super) action: RuleAction,
}

impl RuleDef {
    pub(super) fn token(pattern: impl Into<String>, scope: SyntaxKind) -> Self {
        Self {
            pattern: pattern.into(),
            scope,
            captures: Vec::new(),
            action: RuleAction::Token,
        }
    }

    pub(super) fn token_captures(
        pattern: impl Into<String>,
        scope: SyntaxKind,
        captures: &[(u8, SyntaxKind)],
    ) -> Self {
        Self {
            pattern: pattern.into(),
            scope,
            captures: captures.to_vec(),
            action: RuleAction::Token,
        }
    }

    pub(super) fn begin(state: usize) -> Self {
        Self {
            pattern: String::new(),
            scope: SyntaxKind::Plain,
            captures: Vec::new(),
            action: RuleAction::Begin(state),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct StateSpec {
    pub(super) begin: String,
    pub(super) end: String,
    pub(super) begin_scope: SyntaxKind,
    pub(super) end_scope: SyntaxKind,
    pub(super) content_scope: SyntaxKind,
    pub(super) begin_captures: Vec<(u8, SyntaxKind)>,
    pub(super) end_captures: Vec<(u8, SyntaxKind)>,
    pub(super) patterns: Vec<RuleDef>,
    pub(super) nested: bool,
    pub(super) multiline: bool,
    pub(super) while_line: Option<String>,
    pub(super) heredoc_markers: Vec<u8>,
    pub(super) defer_line: bool,
}

impl StateSpec {
    pub(super) fn new(begin: &str, end: &str, scope: SyntaxKind) -> Self {
        Self {
            begin: begin.to_owned(),
            end: end.to_owned(),
            begin_scope: scope,
            end_scope: scope,
            content_scope: scope,
            begin_captures: Vec::new(),
            end_captures: Vec::new(),
            patterns: Vec::new(),
            nested: false,
            multiline: false,
            while_line: None,
            heredoc_markers: Vec::new(),
            defer_line: false,
        }
    }

    pub(super) fn content_scope(mut self, scope: SyntaxKind) -> Self {
        self.content_scope = scope;
        self
    }

    pub(super) fn end_scope(mut self, scope: SyntaxKind) -> Self {
        self.end_scope = scope;
        self
    }

    pub(super) fn begin_captures(mut self, captures: &[(u8, SyntaxKind)]) -> Self {
        self.begin_captures = captures.to_vec();
        self
    }

    pub(super) fn child(mut self, rule: RuleDef) -> Self {
        self.patterns.push(rule);
        self
    }

    pub(super) fn include(mut self, rules: &[RuleDef]) -> Self {
        self.patterns.extend_from_slice(rules);
        self
    }

    pub(super) fn nested(mut self) -> Self {
        self.nested = true;
        self
    }

    pub(super) fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    pub(super) fn while_line(mut self, pattern: &str) -> Self {
        self.while_line = Some(pattern.to_owned());
        self
    }

    pub(super) fn heredoc(mut self, marker_captures: &[u8]) -> Self {
        self.heredoc_markers = marker_captures.to_vec();
        self.multiline = true;
        self.defer_line = true;
        self
    }
}

#[derive(Default)]
pub(super) struct GrammarBuilder {
    pub(super) root: Vec<RuleDef>,
    pub(super) states: Vec<StateSpec>,
}

impl GrammarBuilder {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn rule(&mut self, rule: RuleDef) -> &mut Self {
        self.root.push(rule);
        self
    }

    pub(super) fn match_rule(&mut self, pattern: &str, scope: SyntaxKind) -> &mut Self {
        self.rule(RuleDef::token(pattern, scope))
    }

    pub(super) fn capture_rule(
        &mut self,
        pattern: &str,
        scope: SyntaxKind,
        captures: &[(u8, SyntaxKind)],
    ) -> &mut Self {
        self.rule(RuleDef::token_captures(pattern, scope, captures))
    }

    /// Add one keyword alternative group in a single declarative rule.
    pub(super) fn keywords(
        &mut self,
        words: &[&str],
        scope: SyntaxKind,
        case_insensitive: bool,
    ) -> &mut Self {
        if words.is_empty() {
            return self;
        }
        let mut alternatives = String::new();
        for (index, word) in words.iter().enumerate() {
            if index > 0 {
                alternatives.push('|');
            }
            alternatives.push_str(&regex::escape(word));
        }
        let pattern = if case_insensitive {
            format!("(?i:\\b(?:{alternatives})\\b)")
        } else {
            format!("\\b(?:{alternatives})\\b")
        };
        self.match_rule(&pattern, scope)
    }

    /// Reuse a rule list in the current grammar root or state.
    pub(super) fn include(&mut self, rules: &[RuleDef]) -> &mut Self {
        self.root.extend_from_slice(rules);
        self
    }

    pub(super) fn state(&mut self, spec: StateSpec) -> usize {
        let id = self.states.len();
        self.states.push(spec);
        id
    }

    /// Add a root `begin` rule that enters `state`.
    pub(super) fn begin(&mut self, state: usize) -> &mut Self {
        self.root.push(RuleDef::begin(state));
        self
    }
}

#[derive(Clone, Debug)]
pub(super) struct CompiledEntry {
    pub(super) wrapper_group: usize,
    pub(super) scope: SyntaxKind,
    pub(super) captures: Vec<(usize, SyntaxKind)>,
    pub(super) action: RuleAction,
}

#[derive(Debug)]
pub(super) struct CompiledRules {
    pub(super) regex: Regex,
    pub(super) entries: Vec<CompiledEntry>,
}

#[derive(Debug)]
pub(super) struct CompiledState {
    pub(super) rules: CompiledRules,
    pub(super) content_scope: SyntaxKind,
    pub(super) end_scope: SyntaxKind,
    pub(super) multiline: bool,
    pub(super) nested: bool,
    pub(super) while_line: Option<Regex>,
    pub(super) heredoc_markers: Vec<u8>,
    pub(super) defer_line: bool,
}

#[derive(Debug)]
pub(super) struct Grammar {
    pub(super) root: CompiledRules,
    pub(super) states: Vec<CompiledState>,
}

fn compile_rules(rules: &[RuleDef], states: &[StateSpec]) -> Result<CompiledRules, regex::Error> {
    let mut combined = String::new();
    let mut entries = Vec::with_capacity(rules.len());
    let mut total_groups = 0usize;
    for (index, rule) in rules.iter().enumerate() {
        let (pattern, scope, captures, action) = match rule.action {
            RuleAction::Begin(state) => {
                let target = &states[state];
                (
                    target.begin.as_str(),
                    target.begin_scope,
                    target.begin_captures.as_slice(),
                    RuleAction::Begin(state),
                )
            }
            _ => (
                rule.pattern.as_str(),
                rule.scope,
                rule.captures.as_slice(),
                rule.action.clone(),
            ),
        };
        let inner_regex = Regex::new(pattern)?;
        let inner_groups = inner_regex.captures_len().saturating_sub(1);
        let wrapper_group = total_groups + 1;
        total_groups = wrapper_group + inner_groups;
        if index > 0 {
            combined.push('|');
        }
        write!(&mut combined, "(?P<__r{index}>{pattern})").expect("writing to String");
        let mapped_captures = captures
            .iter()
            .filter_map(|(local, kind)| {
                let global = if *local == 0 {
                    wrapper_group
                } else {
                    wrapper_group + *local as usize
                };
                (global <= total_groups).then_some((global, *kind))
            })
            .collect();
        entries.push(CompiledEntry {
            wrapper_group,
            scope,
            captures: mapped_captures,
            action,
        });
    }
    let regex = if combined.is_empty() {
        Regex::new(r"[^\s\S]")?
    } else {
        Regex::new(&combined)?
    };
    Ok(CompiledRules { regex, entries })
}

/// Compile a declarative builder into the shared per-language engine data.
pub(super) fn compile(builder: GrammarBuilder) -> Result<Grammar, regex::Error> {
    let GrammarBuilder { root, states } = builder;
    let root = compile_rules(&root, &states)?;
    let mut compiled_states = Vec::with_capacity(states.len());
    for spec in &states {
        let mut entries = spec.patterns.clone();
        if spec.nested {
            entries.push(RuleDef {
                pattern: spec.begin.clone(),
                scope: spec.begin_scope,
                captures: spec.begin_captures.clone(),
                action: RuleAction::Increment,
            });
        }
        entries.push(RuleDef {
            pattern: spec.end.clone(),
            scope: spec.end_scope,
            captures: spec.end_captures.clone(),
            action: RuleAction::End,
        });
        let rules = compile_rules(&entries, &states)?;
        let while_line = match &spec.while_line {
            Some(pattern) => Some(Regex::new(&format!("^(?:{pattern})"))?),
            None => None,
        };
        compiled_states.push(CompiledState {
            rules,
            content_scope: spec.content_scope,
            end_scope: spec.end_scope,
            multiline: spec.multiline,
            nested: spec.nested,
            while_line,
            heredoc_markers: spec.heredoc_markers.clone(),
            defer_line: spec.defer_line,
        });
    }
    Ok(Grammar {
        root,
        states: compiled_states,
    })
}

/// FNV-1a hash of one heredoc delimiter, stored with the `<<-` flag in bit 63.
pub(super) fn delimiter_hash(delimiter: &str, strip_tabs: bool) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in delimiter.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let hash = hash & !(1u64 << 63);
    if strip_tabs {
        hash | (1u64 << 63)
    } else {
        hash
    }
}

pub(super) fn heredoc_terminator(line: &str, aux: u64) -> bool {
    let strip_tabs = aux & (1u64 << 63) != 0;
    let candidate = if strip_tabs {
        line.trim_start_matches('\t')
    } else {
        line
    };
    let candidate = candidate.strip_suffix('\r').unwrap_or(candidate);
    delimiter_hash(candidate, true) & !(1u64 << 63) == aux & !(1u64 << 63)
}

/// Sanitize a copied state against the grammar it is used with.
pub(super) fn sanitize(state: &mut SyntaxState, grammar: &Grammar) {
    let len = state.len as usize;
    let valid = len <= MAX_FRAMES
        && state.frames[..len]
            .iter()
            .all(|frame| (frame.state as usize) < grammar.states.len() && frame.depth > 0);
    if !valid {
        *state = SyntaxState::default();
    }
}

fn paint_captures(
    line: &str,
    caps: &Captures<'_>,
    entry: &CompiledEntry,
    out: &mut Vec<SyntaxSegment>,
) {
    let Some(whole) = caps.get(entry.wrapper_group) else {
        return;
    };
    let match_range = whole.range();
    if match_range.start >= match_range.end {
        return;
    }
    if entry.captures.is_empty() {
        push_segment(out, match_range, entry.scope);
        return;
    }
    let mut overlays: Vec<(std::ops::Range<usize>, SyntaxKind)> = Vec::new();
    for (global, kind) in &entry.captures {
        if let Some(found) = caps.get(*global) {
            let range = found.range();
            let start = range.start.max(match_range.start);
            let end = range.end.min(match_range.end);
            if start < end {
                overlays.push((start..end, *kind));
            }
        }
    }
    let mut boundaries = Vec::with_capacity(2 + overlays.len() * 2);
    boundaries.push(match_range.start);
    boundaries.push(match_range.end);
    for (range, _) in &overlays {
        boundaries.push(range.start);
        boundaries.push(range.end);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end || !line.is_char_boundary(start) || !line.is_char_boundary(end) {
            continue;
        }
        let mut best: Option<(usize, SyntaxKind)> = None;
        for (range, kind) in &overlays {
            if range.start <= start && range.end >= end {
                let len = range.end - range.start;
                if best.is_none_or(|(current, _)| len < current) {
                    best = Some((len, *kind));
                }
            }
        }
        let kind = best.map_or(entry.scope, |(_, kind)| kind);
        push_segment(out, start..end, kind);
    }
}

fn marker_capture(caps: &Captures<'_>, entry: &CompiledEntry, captures: &[u8]) -> Option<String> {
    captures.iter().find_map(|local| {
        let global = entry.wrapper_group + *local as usize;
        caps.get(global).map(|found| found.as_str().to_owned())
    })
}

/// Scan one source line from the given cross-line state, appending segments
/// that partition `line` and updating `state` for the next line.
pub(super) fn scan_line(
    grammar: &Grammar,
    line: &str,
    state: &mut SyntaxState,
    out: &mut Vec<SyntaxSegment>,
) {
    sanitize(state, grammar);
    while let Some(top) = state.top().copied() {
        let Some(compiled) = grammar.states.get(top.state as usize) else {
            *state = SyntaxState::default();
            break;
        };
        if let Some(while_line) = compiled.while_line.as_ref()
            && !while_line.is_match(line)
        {
            state.pop();
            continue;
        }
        break;
    }
    if let Some(top) = state.top().copied()
        && let Some(compiled) = grammar.states.get(top.state as usize)
        && !compiled.heredoc_markers.is_empty()
    {
        if heredoc_terminator(line, top.aux) {
            push_segment(out, 0..line.len(), compiled.end_scope);
            state.pop();
        } else {
            push_segment(out, 0..line.len(), compiled.content_scope);
        }
        return;
    }

    let mut position = 0usize;
    let mut pending: Vec<Frame> = Vec::new();
    while position < line.len() {
        let active = state.top().copied();
        let (rules, default_scope) = match active {
            Some(frame) => match grammar.states.get(frame.state as usize) {
                Some(compiled) => (&compiled.rules, compiled.content_scope),
                None => {
                    *state = SyntaxState::default();
                    continue;
                }
            },
            None => (&grammar.root, SyntaxKind::Plain),
        };
        let Some(caps) = rules.regex.captures_at(line, position) else {
            push_segment(out, position..line.len(), default_scope);
            break;
        };
        let Some(entry) = rules
            .entries
            .iter()
            .find(|entry| caps.get(entry.wrapper_group).is_some())
        else {
            push_segment(out, position..line.len(), default_scope);
            break;
        };
        let Some(whole) = caps.get(entry.wrapper_group) else {
            push_segment(out, position..line.len(), default_scope);
            break;
        };
        let match_range = whole.range();
        if match_range.start > position {
            push_segment(out, position..match_range.start, default_scope);
        }
        let match_start = match_range.start;
        let match_end_pos = match_range.end;
        paint_captures(line, &caps, entry, out);
        match &entry.action {
            RuleAction::Token => {}
            RuleAction::Begin(target) => {
                let target_state = &grammar.states[*target];
                let mut frame = Frame {
                    state: *target as u16,
                    depth: 1,
                    aux: 0,
                };
                if !target_state.heredoc_markers.is_empty() {
                    if let Some(delimiter) =
                        marker_capture(&caps, entry, &target_state.heredoc_markers)
                    {
                        let strip_tabs = line[match_range.clone()]
                            .trim_start_matches('<')
                            .starts_with('-');
                        frame.aux = delimiter_hash(delimiter.as_str(), strip_tabs);
                    } else {
                        frame.aux = delimiter_hash("", false);
                    }
                }
                if target_state.defer_line {
                    pending.push(frame);
                } else {
                    state.push(frame);
                }
            }
            RuleAction::Increment => {
                if let Some(top) = state.top_mut() {
                    top.depth = top.depth.saturating_add(1);
                }
            }
            RuleAction::End => {
                let nested_depth = state
                    .top()
                    .and_then(|frame| {
                        grammar
                            .states
                            .get(frame.state as usize)
                            .map(|s| s.nested && frame.depth > 1)
                    })
                    .unwrap_or(false);
                if nested_depth {
                    if let Some(top) = state.top_mut() {
                        top.depth -= 1;
                    }
                } else {
                    state.pop();
                }
            }
        }
        if match_end_pos <= match_start {
            let Some(character) = line[position..].chars().next() else {
                break;
            };
            let end = position + character.len_utf8();
            push_segment(out, position..end, default_scope);
            position = end;
        } else {
            position = match_end_pos;
        }
    }
    for frame in pending {
        state.push(frame);
    }
    while let Some(top) = state.top().copied() {
        let Some(compiled) = grammar.states.get(top.state as usize) else {
            break;
        };
        if compiled.multiline {
            break;
        }
        state.pop();
    }
}

static COMPILED: OnceLock<Vec<OnceLock<Result<Grammar, String>>>> = OnceLock::new();

pub(super) fn grammar(language: super::Language) -> Option<&'static Grammar> {
    let slots = COMPILED.get_or_init(|| {
        (0..super::LANGUAGES.len())
            .map(|_| OnceLock::new())
            .collect()
    });
    let slot = &slots[language.index()];
    let compiled = slot.get_or_init(|| {
        let builder = super::rules::build(language);
        compile(builder).map_err(|error| error.to_string())
    });
    compiled.as_ref().ok()
}
