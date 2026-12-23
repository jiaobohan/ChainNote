//! Declarative syntax highlighting for non-Markdown code files.
//!
//! Pure core logic: language detection is extension-driven and the generic
//! rule engine in [`grammar`] interprets per-language declarative rule sets in
//! [`rules`]. The engine supports cross-line states (block comments, nested
//! comments, multiline/raw/template strings, heredocs), captures, reusable
//! `include` rule lists, a per-line `while` guard, scope priority and a
//! bounded state stack. It has no filesystem or UI dependencies.
//!
//! Every call returns a complete partition of the input line: contiguous,
//! non-overlapping segments covering all bytes on UTF-8 character boundaries.

mod grammar;
mod rules;

use std::ops::Range;
use std::path::Path;

pub use grammar::SyntaxState;

/// Supported code languages for Source-mode highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Json,
    Jsonc,
    Toml,
    Yaml,
    Shell,
    C,
    Cpp,
    Go,
    Java,
    Sql,
    Css,
}

pub(crate) const LANGUAGES: [Language; 15] = [
    Language::Rust,
    Language::Python,
    Language::JavaScript,
    Language::TypeScript,
    Language::Json,
    Language::Jsonc,
    Language::Toml,
    Language::Yaml,
    Language::Shell,
    Language::C,
    Language::Cpp,
    Language::Go,
    Language::Java,
    Language::Sql,
    Language::Css,
];

impl Language {
    pub(crate) fn index(self) -> usize {
        match self {
            Language::Rust => 0,
            Language::Python => 1,
            Language::JavaScript => 2,
            Language::TypeScript => 3,
            Language::Json => 4,
            Language::Jsonc => 5,
            Language::Toml => 6,
            Language::Yaml => 7,
            Language::Shell => 8,
            Language::C => 9,
            Language::Cpp => 10,
            Language::Go => 11,
            Language::Java => 12,
            Language::Sql => 13,
            Language::Css => 14,
        }
    }

    /// Look up a language by its dense index in [`LANGUAGES`].
    pub(crate) fn from_index(index: usize) -> Option<Self> {
        LANGUAGES.get(index).copied()
    }

    /// Detect a language from a fenced code block info string.
    ///
    /// Only the first whitespace-separated token is considered. Common full
    /// language names (for example `rust`, `python`, `javascript`, `bash` or
    /// `c++`) map to the same [`Language`] as their source-file extension; a
    /// token that is itself a supported extension also works. Unknown tags,
    /// empty strings and Markdown-only labels return `None`.
    pub fn from_fence_info(info: &str) -> Option<Self> {
        let tag = info.split_whitespace().next()?;
        let lower = tag.to_ascii_lowercase();
        let extension = match lower.as_str() {
            "rust" => "rs",
            "python" | "py3" => "py",
            "javascript" | "node" => "js",
            "typescript" => "ts",
            "shell" | "zsh" => "sh",
            "c++" | "cxx" => "cpp",
            "golang" => "go",
            _ => lower.as_str(),
        };
        Self::from_extension(extension)
    }

    /// Detect a language from a bare extension or dotted file extension.
    ///
    /// Markdown extensions and unknown extensions return `None`; detection
    /// never inspects file contents.
    pub fn from_extension(extension: &str) -> Option<Self> {
        let extension = extension.strip_prefix('.').unwrap_or(extension);
        const EXTENSIONS: &[(&str, Language)] = &[
            ("rs", Language::Rust),
            ("py", Language::Python),
            ("js", Language::JavaScript),
            ("jsx", Language::JavaScript),
            ("ts", Language::TypeScript),
            ("tsx", Language::TypeScript),
            ("json", Language::Json),
            ("jsonc", Language::Jsonc),
            ("toml", Language::Toml),
            ("yaml", Language::Yaml),
            ("yml", Language::Yaml),
            ("sh", Language::Shell),
            ("bash", Language::Shell),
            ("c", Language::C),
            ("h", Language::C),
            ("cc", Language::Cpp),
            ("cpp", Language::Cpp),
            ("hpp", Language::Cpp),
            ("go", Language::Go),
            ("java", Language::Java),
            ("sql", Language::Sql),
            ("css", Language::Css),
        ];
        EXTENSIONS.iter().find_map(|(candidate, language)| {
            extension
                .eq_ignore_ascii_case(candidate)
                .then_some(*language)
        })
    }
}

/// Detect the highlighting language for a document path.
///
/// `None` paths (unsaved `Untitled` documents), Markdown files and unknown
/// extensions return `None`.
pub fn language_for_path(path: Option<&Path>) -> Option<Language> {
    let path = path?;
    let extension = path.extension()?.to_str()?;
    Language::from_extension(extension)
}

/// Lexical scope category of one highlighted source segment.
///
/// These are lexical/grammar scopes, not type inference: a scope describes the
/// rule that matched (comment, string family, declaration, call, property,
/// operator, language-specific SQL/CSS category and so on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxKind {
    Plain,
    Comment,
    CommentLine,
    CommentBlock,
    CommentDoc,
    Keyword,
    KeywordControl,
    KeywordDeclaration,
    KeywordImport,
    String,
    StringEscape,
    StringTemplate,
    StringRaw,
    Heredoc,
    Number,
    Constant,
    Type,
    Class,
    Interface,
    Enum,
    TypeParameter,
    BuiltinType,
    Function,
    FunctionDeclaration,
    Method,
    MethodDeclaration,
    Constructor,
    Property,
    Field,
    Variable,
    Parameter,
    Decorator,
    Attribute,
    Annotation,
    Operator,
    Punctuation,
    SqlKeyword,
    SqlFunction,
    CssProperty,
    CssSelector,
    CssValue,
    CssUnit,
    CssAtRule,
}

/// One byte range of a source line with its syntax scope category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSegment {
    pub range: Range<usize>,
    pub kind: SyntaxKind,
}

pub(crate) fn push_segment(
    segments: &mut Vec<SyntaxSegment>,
    range: Range<usize>,
    kind: SyntaxKind,
) {
    if range.start >= range.end {
        return;
    }
    if let Some(last) = segments.last_mut()
        && last.kind == kind
        && last.range.end == range.start
    {
        last.range.end = range.end;
        return;
    }
    segments.push(SyntaxSegment { range, kind });
}

/// Highlight one source line according to `language`, starting from the root
/// state (no cross-line context).
///
/// The result partitions `line` from `0` to `line.len()` into contiguous,
/// non-overlapping segments on UTF-8 character boundaries. An empty line
/// produces no segments.
pub fn highlight_line(language: Language, line: &str) -> Vec<SyntaxSegment> {
    let mut state = SyntaxState::default();
    highlight_line_with_state(language, line, &mut state)
}

/// Highlight one source line continuing from `state`, updating `state` for the
/// next line. This is the single production entry point used for multiline
/// comments, multiline/raw/template strings and heredocs.
pub fn highlight_line_with_state(
    language: Language,
    line: &str,
    state: &mut SyntaxState,
) -> Vec<SyntaxSegment> {
    let mut segments = Vec::new();
    if line.is_empty() {
        // Empty lines still participate in `while` guard checks and in
        // opening/closing heredocs? An empty line cannot close a heredoc and
        // non-multiline states still end with the line, so run the engine to
        // keep state transitions exact without emitting segments.
        if let Some(grammar) = grammar::grammar(language) {
            grammar::scan_line(grammar, line, state, &mut segments);
        }
        return segments;
    }
    let Some(grammar) = grammar::grammar(language) else {
        segments.push(SyntaxSegment {
            range: 0..line.len(),
            kind: SyntaxKind::Plain,
        });
        return segments;
    };
    grammar::scan_line(grammar, line, state, &mut segments);
    segments
}

/// Highlight all lines of `source` while carrying cross-line state.
///
/// Lines are split on `\n`; a trailing newline yields a final empty line like
/// the Source layout does. Pure convenience API for tests and tooling.
pub fn highlight_source(language: Language, source: &str) -> Vec<Vec<SyntaxSegment>> {
    let mut state = SyntaxState::default();
    source
        .split('\n')
        .map(|line| highlight_line_with_state(language, line, &mut state))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(language: Language, line: &str) -> Vec<(String, SyntaxKind)> {
        highlight_line(language, line)
            .into_iter()
            .map(|segment| (line[segment.range].to_owned(), segment.kind))
            .collect()
    }

    #[test]
    fn cross_line_state_is_compact_and_copyable() {
        assert!(std::mem::size_of::<SyntaxState>() <= 256);
        let state = SyntaxState::default();
        let copied = state;
        assert_eq!(state, copied);
    }

    #[test]
    fn extension_detection_is_case_insensitive() {
        assert_eq!(Language::from_extension("RS"), Some(Language::Rust));
        assert_eq!(Language::from_extension(".Py"), Some(Language::Python));
        assert_eq!(Language::from_extension("TSX"), Some(Language::TypeScript));
        assert_eq!(Language::from_extension("md"), None);
        assert_eq!(Language::from_extension("txt"), None);
        assert_eq!(Language::from_extension(""), None);
        assert_eq!(language_for_path(None), None);
        assert_eq!(
            language_for_path(Some(Path::new("src/main.rs"))),
            Some(Language::Rust)
        );
        assert_eq!(language_for_path(Some(Path::new("NOTE.MD"))), None);
    }

    #[test]
    fn fence_info_detection_maps_names_and_aliases() {
        let expected = [
            ("rust", Language::Rust),
            ("Rust extra info", Language::Rust),
            ("rs", Language::Rust),
            ("python", Language::Python),
            ("py3", Language::Python),
            ("javascript", Language::JavaScript),
            ("jsx", Language::JavaScript),
            ("typescript", Language::TypeScript),
            ("tsx", Language::TypeScript),
            ("jsonc", Language::Jsonc),
            ("toml", Language::Toml),
            ("yaml", Language::Yaml),
            ("bash", Language::Shell),
            ("shell", Language::Shell),
            ("zsh", Language::Shell),
            ("c", Language::C),
            ("c++", Language::Cpp),
            ("cxx", Language::Cpp),
            ("golang", Language::Go),
            ("java", Language::Java),
            ("sql", Language::Sql),
            ("css", Language::Css),
        ];
        for (info, language) in expected {
            assert_eq!(Language::from_fence_info(info), Some(language), "{info}");
        }
        for info in ["", "   ", "unknown", "markdown", "md", "html", "text"] {
            assert_eq!(Language::from_fence_info(info), None, "{info}");
        }
    }

    #[test]
    fn every_grammar_compiles_and_partitions_lines() {
        for language in LANGUAGES {
            for line in [
                "",
                "let x = 42; // note",
                "\"quoted \\\" text\"",
                "/* block */",
                "中文 😀",
            ] {
                if let Some(grammar) = grammar::grammar(language) {
                    let mut state = SyntaxState::default();
                    let mut segments = Vec::new();
                    grammar::scan_line(grammar, line, &mut state, &mut segments);
                    if !line.is_empty() {
                        let mut expected = 0;
                        for segment in &segments {
                            assert_eq!(segment.range.start, expected);
                            assert!(segment.range.end > segment.range.start);
                            assert!(line.is_char_boundary(segment.range.start));
                            assert!(line.is_char_boundary(segment.range.end));
                            expected = segment.range.end;
                        }
                        assert_eq!(expected, line.len());
                    }
                }
            }
        }
    }

    #[test]
    fn multiline_state_carries_between_lines() {
        let mut state = SyntaxState::default();
        let first = highlight_line_with_state(Language::Rust, "/* open", &mut state);
        assert_eq!(first[0].kind, SyntaxKind::CommentBlock);
        let second = highlight_line_with_state(Language::Rust, "still comment", &mut state);
        assert_eq!(second[0].kind, SyntaxKind::CommentBlock);
        let third = highlight_line_with_state(Language::Rust, "close */ let x = 1;", &mut state);
        assert!(
            third
                .iter()
                .any(|seg| seg.kind == SyntaxKind::KeywordDeclaration)
        );
    }

    #[test]
    fn rust_nested_block_comments_stay_comments() {
        let segments =
            highlight_source(Language::Rust, "/* outer /* inner */ still */ let x = 1;\n");
        assert!(
            segments[0]
                .iter()
                .any(|seg| seg.kind == SyntaxKind::CommentBlock)
        );
        assert!(
            segments[0]
                .iter()
                .any(|seg| seg.kind == SyntaxKind::KeywordDeclaration)
        );
    }

    #[test]
    fn capture_rules_split_function_declarations() {
        let line = "fn main() {}";
        let found = kinds(Language::Rust, line);
        assert!(
            found
                .iter()
                .any(|(text, kind)| { text == "fn" && *kind == SyntaxKind::KeywordDeclaration })
        );
        assert!(
            found
                .iter()
                .any(|(text, kind)| { text == "main" && *kind == SyntaxKind::FunctionDeclaration })
        );
    }

    #[test]
    fn engine_supports_includes_while_guards_and_scope_priority() {
        use grammar::{GrammarBuilder, RuleDef, StateSpec};
        use regex::Regex;
        // A declarative synthetic grammar exercises the shared engine
        // capabilities without adding another language scanner.
        let shared = vec![RuleDef::token(r"\bword\b", SyntaxKind::Keyword)];
        let mut builder = GrammarBuilder::new();
        builder.include(&shared);
        let state = builder.state(
            StateSpec::new(r"^\{", r"^\}", SyntaxKind::StringRaw)
                .content_scope(SyntaxKind::StringRaw)
                .multiline()
                .while_line(r"^ ")
                .child(RuleDef::token_captures(
                    r"\bkey\b\s*(=)",
                    SyntaxKind::Plain,
                    &[(0, SyntaxKind::Property)],
                )),
        );
        builder.begin(state);
        let grammar = grammar::compile(builder).expect("synthetic grammar compiles");
        assert!(Regex::new(r"^\}").is_ok());
        let mut state = SyntaxState::default();
        let mut out = Vec::new();
        grammar::scan_line(&grammar, "{", &mut state, &mut out);
        assert_eq!(out[0].kind, SyntaxKind::StringRaw);
        out.clear();
        grammar::scan_line(&grammar, " key = word", &mut state, &mut out);
        assert!(
            out.iter().any(|seg| seg.kind == SyntaxKind::Property),
            "{out:?}"
        );
        // The `while` guard fails on an unindented line, popping the state
        // before the line is scanned by the root rules.
        out.clear();
        grammar::scan_line(&grammar, "word", &mut state, &mut out);
        assert!(out.iter().any(|seg| seg.kind == SyntaxKind::Keyword));
        assert!(state.top().is_none());
    }

    #[test]
    fn segments_cover_lines_and_keep_unclosed_single_line_strings() {
        let line = "let x = \"unterminated";
        let segments = highlight_line(Language::Rust, line);
        assert_eq!(segments.first().unwrap().range.start, 0);
        assert_eq!(segments.last().unwrap().range.end, line.len());
        assert!(
            segments
                .windows(2)
                .all(|pair| pair[0].range.end == pair[1].range.start)
        );
        assert!(segments.iter().all(|segment| {
            line.is_char_boundary(segment.range.start) && line.is_char_boundary(segment.range.end)
        }));
        assert!(
            segments
                .iter()
                .filter(|segment| segment.kind != SyntaxKind::Plain)
                .count()
                >= 1
        );
    }

    #[test]
    fn rust_lifetimes_stay_plain() {
        let pairs = kinds(Language::Rust, "fn f<'a>(x: &'a str) -> &'a str { x }");
        let text: String = pairs.iter().map(|(text, _)| text.as_str()).collect();
        assert!(text.contains("'a"));
        assert!(
            pairs.iter().all(|(_, kind)| *kind != SyntaxKind::String),
            "lifetimes and char-less quotes must stay plain: {pairs:?}"
        );
        assert!(
            pairs
                .iter()
                .any(|(text, kind)| text == "fn" && *kind == SyntaxKind::KeywordDeclaration),
            "keywords remain styled"
        );
        let char_literal = kinds(Language::Rust, "let c = 'x';");
        assert!(
            char_literal
                .iter()
                .any(|(text, kind)| { text == "let" && *kind == SyntaxKind::KeywordDeclaration })
        );
        assert!(
            char_literal
                .iter()
                .any(|(text, kind)| text == "'x'" && *kind == SyntaxKind::String)
        );
        assert!(
            char_literal
                .iter()
                .any(|(text, kind)| text == "c" && *kind == SyntaxKind::Variable)
        );
    }
}
