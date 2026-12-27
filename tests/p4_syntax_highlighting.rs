//! P4: declarative VS Code-default-basic syntax highlighting for non-Markdown
//! code files in Source mode.

mod ui_source;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use chainnote::app::editor_controller::{EditorController, ViewMode};
use chainnote::core::syntax::{self, Language, SyntaxKind, SyntaxSegment, SyntaxState};
use chainnote::core::wysiwyg::{FontMetrics, WysiwygLayout};
use proptest::prelude::*;

const LANGUAGES: [Language; 15] = [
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

const SYNTAX_TOKENS: [&str; 40] = [
    "syntax-comment",
    "syntax-comment-doc",
    "syntax-keyword",
    "syntax-keyword-control",
    "syntax-keyword-declaration",
    "syntax-keyword-import",
    "syntax-string",
    "syntax-string-escape",
    "syntax-string-template",
    "syntax-string-raw",
    "syntax-heredoc",
    "syntax-number",
    "syntax-constant",
    "syntax-type",
    "syntax-class",
    "syntax-interface",
    "syntax-enum",
    "syntax-type-parameter",
    "syntax-builtin-type",
    "syntax-function",
    "syntax-function-declaration",
    "syntax-method",
    "syntax-method-declaration",
    "syntax-constructor",
    "syntax-property",
    "syntax-field",
    "syntax-variable",
    "syntax-parameter",
    "syntax-decorator",
    "syntax-attribute",
    "syntax-annotation",
    "syntax-operator",
    "syntax-punctuation",
    "syntax-sql-keyword",
    "syntax-sql-function",
    "syntax-css-property",
    "syntax-css-selector",
    "syntax-css-value",
    "syntax-css-unit",
    "syntax-css-at-rule",
];

fn dump(line: &str, segments: &[SyntaxSegment]) -> String {
    segments
        .iter()
        .map(|segment| format!("{:?}={:?}", &line[segment.range.clone()], segment.kind))
        .collect::<Vec<_>>()
        .join(", ")
}

fn assert_token(language: Language, line: &str, token: &str, kind: SyntaxKind) {
    let segments = syntax::highlight_line(language, line);
    let found = segments
        .iter()
        .any(|segment| segment.kind == kind && line.get(segment.range.clone()) == Some(token));
    assert!(
        found,
        "{language:?} {line:?}: expected {token:?} as {kind:?}, got [{}]",
        dump(line, &segments)
    );
}

fn assert_plain_token(language: Language, line: &str, token: &str) {
    let segments = syntax::highlight_line(language, line);
    let start = line
        .find(token)
        .unwrap_or_else(|| panic!("{language:?} {line:?}: missing {token:?}"));
    let end = start + token.len();
    assert!(
        segments.iter().any(|segment| {
            segment.kind == SyntaxKind::Plain
                && segment.range.start <= start
                && segment.range.end >= end
        }),
        "{language:?} {line:?}: expected {token:?} to stay plain, got [{}]",
        dump(line, &segments)
    );
}

fn assert_source_token(
    language: Language,
    source: &str,
    line_index: usize,
    token: &str,
    kind: SyntaxKind,
) {
    let lines = syntax::highlight_source(language, source);
    let source_lines: Vec<&str> = source.split('\n').collect();
    let line = source_lines
        .get(line_index)
        .unwrap_or_else(|| panic!("missing source line {line_index} in {source:?}"));
    let segments = lines
        .get(line_index)
        .unwrap_or_else(|| panic!("missing highlighted line {line_index}"));
    let found = segments
        .iter()
        .any(|segment| segment.kind == kind && line.get(segment.range.clone()) == Some(token));
    assert!(
        found,
        "{language:?} line {line_index} {line:?}: expected {token:?} as {kind:?}, got [{}]",
        dump(line, segments)
    );
}

fn assert_source_line_all(
    language: Language,
    source: &str,
    line_index: usize,
    expected: SyntaxKind,
) {
    let lines = source.split('\n').collect::<Vec<_>>();
    let segments = &syntax::highlight_source(language, source)[line_index];
    let line = lines[line_index];
    assert!(!line.is_empty());
    assert!(
        segments.iter().all(|segment| segment.kind == expected),
        "{language:?} line {line_index} {line:?}: expected all {expected:?}, got [{}]",
        dump(line, segments)
    );
}

fn assert_partition(line: &str, segments: &[SyntaxSegment]) {
    if line.is_empty() {
        assert!(segments.is_empty(), "empty lines have no segments");
        return;
    }
    let mut expected = 0usize;
    let mut rebuilt = String::new();
    for segment in segments {
        assert_eq!(segment.range.start, expected, "segments must be contiguous");
        assert!(
            segment.range.start < segment.range.end,
            "segments must be non-empty"
        );
        assert!(
            line.is_char_boundary(segment.range.start) && line.is_char_boundary(segment.range.end),
            "segment boundary {segment:?} is not on a char boundary in {line:?}"
        );
        let Some(text) = line.get(segment.range.clone()) else {
            panic!("segment {:?} does not slice {line:?}", segment.range);
        };
        rebuilt.push_str(text);
        expected = segment.range.end;
    }
    assert_eq!(expected, line.len(), "segments must cover the whole line");
    assert_eq!(rebuilt, line, "segments must reproduce the exact source");
}

fn assert_source_partitions(language: Language, source: &str) {
    let mut state = SyntaxState::default();
    for line in source.split('\n') {
        let segments = syntax::highlight_line_with_state(language, line, &mut state);
        assert_partition(line, &segments);
    }
}

#[test]
fn language_detection_is_extension_driven_and_ignores_unknown_markdown_and_untitled() {
    let expected = [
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
    for (extension, language) in expected {
        assert_eq!(
            Language::from_extension(extension),
            Some(language),
            "{extension}"
        );
        assert_eq!(
            Language::from_extension(&extension.to_ascii_uppercase()),
            Some(language),
            "uppercase {extension}"
        );
    }

    for extension in [
        "md", "markdown", "mdown", "MD", "Markdown", "txt", "log", "",
    ] {
        assert_eq!(Language::from_extension(extension), None, "{extension}");
    }

    let directory = tempfile::tempdir().unwrap();
    let unknown = directory.path().join("notes.txt");
    fs::write(&unknown, "fn main() { let x = 1; }\n").unwrap();
    assert_eq!(syntax::language_for_path(Some(&unknown)), None);
    let markdown = directory.path().join("NOTE.MD");
    fs::write(&markdown, "fn main() { let x = 1; }\n").unwrap();
    assert_eq!(syntax::language_for_path(Some(&markdown)), None);

    let untitled = EditorController::new();
    assert_eq!(untitled.path(), None);
    assert_eq!(syntax::language_for_path(untitled.path()), None);

    let mut controller = EditorController::new();
    controller.open_path(&markdown).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Wysiwyg);
    controller.set_view_mode(ViewMode::Source);
    assert_eq!(syntax::language_for_path(controller.path()), None);

    let rust_path = directory.path().join("main.RS");
    fs::write(&rust_path, "fn main() {}\n").unwrap();
    controller.open_path(&rust_path).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
    assert_eq!(
        syntax::language_for_path(controller.path()),
        Some(Language::Rust)
    );

    controller.rename_path(directory.path().join("script.PY"));
    assert_eq!(
        syntax::language_for_path(controller.path()),
        Some(Language::Python)
    );
    controller
        .save_as(&directory.path().join("data.json"))
        .unwrap();
    assert_eq!(
        syntax::language_for_path(controller.path()),
        Some(Language::Json)
    );

    controller
        .save_as(&directory.path().join("note.md"))
        .unwrap();
    assert_eq!(syntax::language_for_path(controller.path()), None);
}

#[test]
fn scope_snapshots_cover_first_wave_languages() {
    // Rust: declarations, nested/raw strings, attributes, doc/block/line
    // comments, generics, types, fields/methods and variables.
    let rust = "/// doc\n// note\n/* block */\n#[derive(Debug)]\nfn compute<T>(x: u64) -> bool { let ok = true; let n = 42; let s = \"hi\\n\"; let raw = r#\"x\"#; obj.method().field; }";
    assert_source_token(Language::Rust, rust, 0, "/// doc", SyntaxKind::CommentDoc);
    assert_source_token(Language::Rust, rust, 1, "// note", SyntaxKind::CommentLine);
    assert_source_token(
        Language::Rust,
        rust,
        2,
        "/* block */",
        SyntaxKind::CommentBlock,
    );
    assert_source_token(
        Language::Rust,
        rust,
        3,
        "#[derive(Debug)]",
        SyntaxKind::Attribute,
    );
    assert_source_token(
        Language::Rust,
        rust,
        4,
        "fn",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Rust,
        rust,
        4,
        "compute",
        SyntaxKind::FunctionDeclaration,
    );
    assert_source_token(Language::Rust, rust, 4, "T", SyntaxKind::TypeParameter);
    assert_source_token(Language::Rust, rust, 4, "u64", SyntaxKind::BuiltinType);
    assert_source_token(
        Language::Rust,
        rust,
        4,
        "let",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Rust, rust, 4, "true", SyntaxKind::Constant);
    assert_source_token(Language::Rust, rust, 4, "42", SyntaxKind::Number);
    assert_source_token(Language::Rust, rust, 4, "\\n", SyntaxKind::StringEscape);
    assert_source_token(Language::Rust, rust, 4, "method", SyntaxKind::Method);
    assert_source_token(Language::Rust, rust, 4, "field", SyntaxKind::Field);
    assert_source_token(Language::Rust, rust, 4, "obj", SyntaxKind::Variable);
    assert_source_token(Language::Rust, rust, 4, "=", SyntaxKind::Operator);
    assert_source_token(Language::Rust, rust, 4, ";", SyntaxKind::Punctuation);
    assert_source_token(Language::Rust, rust, 4, "r#\"x\"#", SyntaxKind::StringRaw);
    assert_source_token(
        Language::Rust,
        "struct Foo; enum E { A } trait T {}",
        0,
        "Foo",
        SyntaxKind::Type,
    );
    assert_source_token(
        Language::Rust,
        "struct Foo; enum E { A } trait T {}",
        0,
        "E",
        SyntaxKind::Enum,
    );
    assert_source_token(
        Language::Rust,
        "struct Foo; enum E { A } trait T {}",
        0,
        "T",
        SyntaxKind::Interface,
    );

    // Python: decorators, function/class declarations, builtin types,
    // constants, strings, comments and calls.
    let py = "@decorator\ndef foo(x: int) -> str:\n    return print(\"hi\", True, 42) # note\nclass Bar(Base): pass";
    assert_source_token(Language::Python, py, 0, "@decorator", SyntaxKind::Decorator);
    assert_source_token(
        Language::Python,
        py,
        1,
        "def",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Python,
        py,
        1,
        "foo",
        SyntaxKind::FunctionDeclaration,
    );
    assert_source_token(Language::Python, py, 1, "x", SyntaxKind::Parameter);
    assert_source_token(Language::Python, py, 1, "int", SyntaxKind::BuiltinType);
    assert_source_token(
        Language::Python,
        py,
        2,
        "return",
        SyntaxKind::KeywordControl,
    );
    assert_source_token(Language::Python, py, 2, "print", SyntaxKind::Function);
    assert_source_token(Language::Python, py, 2, "True", SyntaxKind::Constant);
    assert_source_token(Language::Python, py, 2, "42", SyntaxKind::Number);
    assert_source_token(Language::Python, py, 2, "# note", SyntaxKind::CommentLine);
    assert_source_token(Language::Python, py, 3, "Bar", SyntaxKind::Class);

    // JavaScript: template strings, function/class/constructor, methods and
    // comments.
    let js = "// line\n/** doc */\nconst s = `template`;\nfunction foo(a) { return a.bar(); }\nclass Box { constructor(v) { this.v = v; } }";
    assert_source_token(
        Language::JavaScript,
        js,
        0,
        "// line",
        SyntaxKind::CommentLine,
    );
    assert_source_token(
        Language::JavaScript,
        js,
        1,
        "/** doc */",
        SyntaxKind::CommentDoc,
    );
    assert_source_token(
        Language::JavaScript,
        js,
        2,
        "const",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::JavaScript,
        js,
        2,
        "`template`",
        SyntaxKind::StringTemplate,
    );
    assert_source_token(
        Language::JavaScript,
        js,
        3,
        "foo",
        SyntaxKind::FunctionDeclaration,
    );
    assert_source_token(
        Language::JavaScript,
        js,
        3,
        "return",
        SyntaxKind::KeywordControl,
    );
    assert_source_token(Language::JavaScript, js, 3, "bar", SyntaxKind::Method);
    assert_source_token(Language::JavaScript, js, 4, "Box", SyntaxKind::Class);
    assert_source_token(
        Language::JavaScript,
        js,
        4,
        "constructor",
        SyntaxKind::Constructor,
    );
    assert_source_token(Language::JavaScript, js, 4, "v", SyntaxKind::Field);
    assert_token(
        Language::JavaScript,
        "const ok = true; let n = 42;",
        "true",
        SyntaxKind::Constant,
    );
    assert_token(
        Language::JavaScript,
        "const ok = true; let n = 42;",
        "42",
        SyntaxKind::Number,
    );
    assert_token(
        Language::JavaScript,
        "const ok = true; let n = 42;",
        "const",
        SyntaxKind::KeywordDeclaration,
    );

    // TypeScript: interfaces, type aliases, enums, decorators, builtin types
    // and type parameters.
    let ts = "@decorator\ninterface Foo<T> { value: string; }\ntype Bar = number;\nconst ok: boolean = true;\nclass Box {\n    method(a: string): void {}\n}\nenum Color { Red }";
    assert_source_token(
        Language::TypeScript,
        ts,
        0,
        "@decorator",
        SyntaxKind::Decorator,
    );
    assert_source_token(
        Language::TypeScript,
        ts,
        1,
        "interface",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::TypeScript, ts, 1, "Foo", SyntaxKind::Interface);
    assert_source_token(Language::TypeScript, ts, 1, "T", SyntaxKind::TypeParameter);
    assert_source_token(
        Language::TypeScript,
        ts,
        1,
        "string",
        SyntaxKind::BuiltinType,
    );
    assert_source_token(Language::TypeScript, ts, 2, "Bar", SyntaxKind::Type);
    assert_source_token(
        Language::TypeScript,
        ts,
        3,
        "boolean",
        SyntaxKind::BuiltinType,
    );
    assert_source_token(Language::TypeScript, ts, 3, "true", SyntaxKind::Constant);
    assert_source_token(Language::TypeScript, ts, 4, "Box", SyntaxKind::Class);
    assert_source_token(
        Language::TypeScript,
        ts,
        5,
        "method",
        SyntaxKind::MethodDeclaration,
    );
    assert_source_token(Language::TypeScript, ts, 7, "Color", SyntaxKind::Enum);

    // JSON / JSONC.
    let json = "{\"key\": true, \"n\": 42, \"s\": \"hi\"}";
    assert_token(Language::Json, json, "\"key\"", SyntaxKind::Property);
    assert_token(Language::Json, json, "\"hi\"", SyntaxKind::String);
    assert_token(Language::Json, json, "true", SyntaxKind::Constant);
    assert_token(Language::Json, json, "42", SyntaxKind::Number);
    assert_plain_token(
        Language::Json,
        "{\"key\": true} // not a comment",
        "// not a comment",
    );
    assert_token(
        Language::Jsonc,
        "{\"ok\": true} // note",
        "// note",
        SyntaxKind::CommentLine,
    );
    assert_token(
        Language::Jsonc,
        "{\"ok\": true} /* note */",
        "/* note */",
        SyntaxKind::CommentBlock,
    );

    // TOML / YAML.
    let toml = "# note\nname = \"hi\"\ncount = 42\nenabled = true";
    assert_source_token(Language::Toml, toml, 0, "# note", SyntaxKind::CommentLine);
    assert_source_token(Language::Toml, toml, 1, "name", SyntaxKind::Property);
    assert_source_token(Language::Toml, toml, 1, "\"hi\"", SyntaxKind::String);
    assert_source_token(Language::Toml, toml, 2, "42", SyntaxKind::Number);
    assert_source_token(Language::Toml, toml, 3, "true", SyntaxKind::Constant);
    let yaml = "# note\nenabled: true\nname: 'hi'\ncount: 42";
    assert_source_token(Language::Yaml, yaml, 0, "# note", SyntaxKind::CommentLine);
    assert_source_token(Language::Yaml, yaml, 1, "enabled", SyntaxKind::Property);
    assert_source_token(Language::Yaml, yaml, 1, "true", SyntaxKind::Constant);
    assert_source_token(Language::Yaml, yaml, 2, "'hi'", SyntaxKind::String);
    assert_source_token(Language::Yaml, yaml, 3, "42", SyntaxKind::Number);

    // Shell: functions, keywords, constants, strings, variables/parameters
    // and heredocs.
    let shell = "#!/bin/sh\n# note\nfunction run() { echo \"hi\" $1; }\nif true; then n=42; fi\ncat <<EOF\nbody\nEOF";
    assert_source_token(Language::Shell, shell, 1, "# note", SyntaxKind::CommentLine);
    assert_source_token(
        Language::Shell,
        shell,
        2,
        "function",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Shell,
        shell,
        2,
        "run",
        SyntaxKind::FunctionDeclaration,
    );
    assert_source_token(Language::Shell, shell, 2, "echo", SyntaxKind::Function);
    assert_source_token(Language::Shell, shell, 2, "\"hi\"", SyntaxKind::String);
    assert_source_token(Language::Shell, shell, 2, "$1", SyntaxKind::Parameter);
    assert_source_token(Language::Shell, shell, 3, "if", SyntaxKind::KeywordControl);
    assert_source_token(Language::Shell, shell, 3, "true", SyntaxKind::Constant);
    assert_source_token(Language::Shell, shell, 3, "42", SyntaxKind::Number);
    assert_source_token(Language::Shell, shell, 4, "cat", SyntaxKind::Function);
    assert_source_token(Language::Shell, shell, 4, "EOF", SyntaxKind::String);

    // C / C++.
    let c = "// note\n/** doc */\n#include <stdio.h>\n#define MAX 10\nstruct Foo { int x; };\nint main(void) { char c = 'x'; return 0; }";
    assert_source_token(Language::C, c, 0, "// note", SyntaxKind::CommentLine);
    assert_source_token(Language::C, c, 1, "/** doc */", SyntaxKind::CommentDoc);
    assert_source_token(Language::C, c, 2, "#include", SyntaxKind::KeywordImport);
    assert_source_token(Language::C, c, 2, "<stdio.h>", SyntaxKind::String);
    assert_source_token(Language::C, c, 3, "MAX", SyntaxKind::Constant);
    assert_source_token(Language::C, c, 4, "struct", SyntaxKind::KeywordDeclaration);
    assert_source_token(Language::C, c, 4, "Foo", SyntaxKind::Type);
    assert_source_token(Language::C, c, 4, "int", SyntaxKind::BuiltinType);
    assert_source_token(Language::C, c, 5, "main", SyntaxKind::Function);
    assert_source_token(Language::C, c, 5, "'x'", SyntaxKind::String);
    assert_source_token(Language::C, c, 5, "return", SyntaxKind::KeywordControl);
    let cpp = "class Box { public: int value; };\nnamespace ns {}\nBox b; b.value; b.run(args);\nauto raw = R\"(raw\nstring)\";";
    assert_source_token(
        Language::Cpp,
        cpp,
        0,
        "class",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Cpp, cpp, 0, "Box", SyntaxKind::Class);
    assert_source_token(
        Language::Cpp,
        cpp,
        0,
        "public",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Cpp,
        cpp,
        1,
        "namespace",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Cpp, cpp, 1, "ns", SyntaxKind::Type);
    assert_source_token(Language::Cpp, cpp, 2, "value", SyntaxKind::Field);
    assert_source_token(Language::Cpp, cpp, 2, "run", SyntaxKind::Method);
    assert_source_token(
        Language::Cpp,
        cpp,
        3,
        "auto",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Cpp, cpp, 3, "R\"(raw", SyntaxKind::StringRaw);

    // Go.
    let go = "// note\npackage main\nimport \"fmt\"\ntype Foo struct { X int }\nfunc main() { var n int = 42 }\nfunc (f *Foo) Bar() { fmt.Println(n) }";
    assert_source_token(Language::Go, go, 0, "// note", SyntaxKind::CommentLine);
    assert_source_token(Language::Go, go, 1, "package", SyntaxKind::KeywordImport);
    assert_source_token(Language::Go, go, 2, "import", SyntaxKind::KeywordImport);
    assert_source_token(Language::Go, go, 2, "\"fmt\"", SyntaxKind::String);
    assert_source_token(Language::Go, go, 3, "Foo", SyntaxKind::Type);
    assert_source_token(Language::Go, go, 3, "int", SyntaxKind::BuiltinType);
    assert_source_token(Language::Go, go, 4, "main", SyntaxKind::FunctionDeclaration);
    assert_source_token(Language::Go, go, 4, "var", SyntaxKind::KeywordDeclaration);
    assert_source_token(Language::Go, go, 4, "42", SyntaxKind::Number);
    assert_token(
        Language::Rust,
        "fn add(x: u64) {}",
        "x",
        SyntaxKind::Parameter,
    );
    assert_token(
        Language::Go,
        "func add(n int) {}",
        "n",
        SyntaxKind::Parameter,
    );
    assert_token(
        Language::Go,
        "func add(n int) {}",
        "int",
        SyntaxKind::BuiltinType,
    );
    assert_source_token(Language::Go, go, 5, "Bar", SyntaxKind::MethodDeclaration);
    assert_source_token(Language::Go, go, 5, "Println", SyntaxKind::Method);

    // Java.
    let java = "// note\n/** doc */\n@Annotation\npublic class Foo implements Bar {\n  private String name = \"hi\";\n  public Foo(String name) { this.name = name; }\n  void run() { int n = 42; System.out.println(n); }\n}";
    assert_source_token(Language::Java, java, 0, "// note", SyntaxKind::CommentLine);
    assert_source_token(
        Language::Java,
        java,
        1,
        "/** doc */",
        SyntaxKind::CommentDoc,
    );
    assert_source_token(
        Language::Java,
        java,
        2,
        "@Annotation",
        SyntaxKind::Annotation,
    );
    assert_source_token(
        Language::Java,
        java,
        3,
        "class",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Java, java, 3, "Foo", SyntaxKind::Class);
    assert_source_token(
        Language::Java,
        java,
        3,
        "implements",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Java,
        java,
        4,
        "private",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Java, java, 4, "String", SyntaxKind::Type);
    assert_source_token(Language::Java, java, 4, "\"hi\"", SyntaxKind::String);
    assert_source_token(Language::Java, java, 5, "Foo", SyntaxKind::Constructor);
    assert_source_token(Language::Java, java, 5, "name", SyntaxKind::Field);
    assert_source_token(Language::Java, java, 6, "int", SyntaxKind::BuiltinType);
    assert_source_token(Language::Java, java, 6, "42", SyntaxKind::Number);
    assert_source_token(Language::Java, java, 6, "println", SyntaxKind::Method);

    // SQL.
    let sql = "SELECT COUNT(*), TRUE, 42, 'hi' -- note\nFROM users /* block */ WHERE id = 1;\nCREATE TABLE t (id INTEGER, name VARCHAR(20));";
    assert_source_token(Language::Sql, sql, 0, "SELECT", SyntaxKind::SqlKeyword);
    assert_source_token(Language::Sql, sql, 0, "COUNT", SyntaxKind::SqlFunction);
    assert_source_token(Language::Sql, sql, 0, "TRUE", SyntaxKind::Constant);
    assert_source_token(Language::Sql, sql, 0, "42", SyntaxKind::Number);
    assert_source_token(Language::Sql, sql, 0, "'hi'", SyntaxKind::String);
    assert_source_token(Language::Sql, sql, 0, "-- note", SyntaxKind::CommentLine);
    assert_source_token(
        Language::Sql,
        sql,
        1,
        "/* block */",
        SyntaxKind::CommentBlock,
    );
    assert_source_token(Language::Sql, sql, 2, "INTEGER", SyntaxKind::BuiltinType);
    assert_source_token(Language::Sql, sql, 2, "VARCHAR", SyntaxKind::BuiltinType);

    // CSS.
    let css = "/* note */\n@media screen {\n  body { display: none; width: 42px; color: #fff; content: \"hi\"; }\n}";
    assert_source_token(
        Language::Css,
        css,
        0,
        "/* note */",
        SyntaxKind::CommentBlock,
    );
    assert_source_token(Language::Css, css, 1, "@media", SyntaxKind::CssAtRule);
    assert_source_token(Language::Css, css, 2, "body", SyntaxKind::CssSelector);
    assert_source_token(Language::Css, css, 2, "display", SyntaxKind::CssProperty);
    assert_source_token(Language::Css, css, 2, "none", SyntaxKind::CssValue);
    assert_source_token(Language::Css, css, 2, "42", SyntaxKind::Number);
    assert_source_token(Language::Css, css, 2, "px", SyntaxKind::CssUnit);
    assert_source_token(Language::Css, css, 2, "#fff", SyntaxKind::CssValue);
    assert_source_token(Language::Css, css, 2, "\"hi\"", SyntaxKind::String);

    // Families that need language-specific forms.
    assert_token(Language::Rust, "let c = 'x';", "'x'", SyntaxKind::String);
    assert_token(
        Language::Python,
        "text = \"\"\"one line\"\"\"",
        "\"\"\"one line\"\"\"",
        SyntaxKind::String,
    );
    assert_token(
        Language::JavaScript,
        "const s = `template`;",
        "`template`",
        SyntaxKind::StringTemplate,
    );
    assert_token(
        Language::Rust,
        "let s = r#\"raw\"#;",
        "r#\"raw\"#",
        SyntaxKind::StringRaw,
    );
    assert_token(Language::Sql, "SELECT 'it''s'", "'it", SyntaxKind::String);
    assert_token(Language::Sql, "SELECT 'it''s'", "s'", SyntaxKind::String);
    assert_token(
        Language::Sql,
        "SELECT 'it''s'",
        "''",
        SyntaxKind::StringEscape,
    );

    // Every first-wave language is represented above.
    let mut seen: Vec<Language> = vec![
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
    seen.sort_by_key(|language| format!("{language:?}"));
    seen.dedup();
    assert_eq!(seen.len(), LANGUAGES.len());
}

#[test]
fn cross_line_states_handle_multiline_comments_strings_and_heredocs() {
    // Rust nested block comments.
    let rust_comment = "/* outer /* inner\nstill comment\ntail */ inner */ let x = 1;";
    assert_source_line_all(Language::Rust, rust_comment, 0, SyntaxKind::CommentBlock);
    assert_source_line_all(Language::Rust, rust_comment, 1, SyntaxKind::CommentBlock);
    assert_source_token(
        Language::Rust,
        rust_comment,
        2,
        "tail */ inner */",
        SyntaxKind::CommentBlock,
    );
    assert_source_token(
        Language::Rust,
        rust_comment,
        2,
        "let",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(Language::Rust, rust_comment, 2, "x", SyntaxKind::Variable);
    // One close is not enough while the nested comment is open.
    let rust_nested = "/* outer /* inner */ still outer\n*/
let y = 2;";
    assert_source_token(
        Language::Rust,
        rust_nested,
        0,
        "/* outer /* inner */ still outer",
        SyntaxKind::CommentBlock,
    );
    assert_source_token(
        Language::Rust,
        rust_nested,
        1,
        "*/",
        SyntaxKind::CommentBlock,
    );
    assert_source_token(
        Language::Rust,
        rust_nested,
        2,
        "let",
        SyntaxKind::KeywordDeclaration,
    );

    // Rust raw and regular multiline strings.
    let rust_raw = "let s = r#\"start\nmiddle \"quoted\"\nend\"#; let x = 1;";
    assert_source_token(
        Language::Rust,
        rust_raw,
        0,
        "r#\"start",
        SyntaxKind::StringRaw,
    );
    assert_source_line_all(Language::Rust, rust_raw, 1, SyntaxKind::StringRaw);
    assert_source_token(Language::Rust, rust_raw, 2, "end\"#", SyntaxKind::StringRaw);
    assert_source_token(
        Language::Rust,
        rust_raw,
        2,
        "let",
        SyntaxKind::KeywordDeclaration,
    );
    let rust_string = "let s = \"start\nmiddle\nend\"; let x = 1;";
    assert_source_token(
        Language::Rust,
        rust_string,
        0,
        "\"start",
        SyntaxKind::String,
    );
    assert_source_line_all(Language::Rust, rust_string, 1, SyntaxKind::String);
    assert_source_token(Language::Rust, rust_string, 2, "end\"", SyntaxKind::String);
    assert_source_token(
        Language::Rust,
        rust_string,
        2,
        "let",
        SyntaxKind::KeywordDeclaration,
    );

    // Python triple-quoted multiline strings (normal and raw).
    let python = "text = \"\"\"first\nsecond \\n\n\"\"\"\nx = 1";
    assert_source_token(
        Language::Python,
        python,
        0,
        "\"\"\"first",
        SyntaxKind::String,
    );
    assert_source_token(Language::Python, python, 1, "second ", SyntaxKind::String);
    assert_source_token(Language::Python, python, 1, "\\n", SyntaxKind::StringEscape);
    assert_source_token(Language::Python, python, 2, "\"\"\"", SyntaxKind::String);
    assert_source_token(Language::Python, python, 3, "x", SyntaxKind::Variable);
    assert_source_token(Language::Python, python, 3, "1", SyntaxKind::Number);
    let python_raw = "text = r'''first\nsecond\n'''\n";
    assert_source_token(
        Language::Python,
        python_raw,
        0,
        "r'''first",
        SyntaxKind::StringRaw,
    );
    assert_source_line_all(Language::Python, python_raw, 1, SyntaxKind::StringRaw);
    assert_source_line_all(Language::Python, python_raw, 2, SyntaxKind::StringRaw);

    // JavaScript/TypeScript template literals.
    let javascript = "const s = `first\nsecond ${x}\n`;\nconst n = 1;";
    assert_source_token(
        Language::JavaScript,
        javascript,
        0,
        "`first",
        SyntaxKind::StringTemplate,
    );
    assert_source_line_all(
        Language::JavaScript,
        javascript,
        1,
        SyntaxKind::StringTemplate,
    );
    assert_source_token(
        Language::JavaScript,
        javascript,
        2,
        "`",
        SyntaxKind::StringTemplate,
    );
    assert_source_token(
        Language::JavaScript,
        javascript,
        3,
        "const",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::TypeScript,
        "const s = `a\nb`;\nconst n: number = 1;",
        1,
        "b`",
        SyntaxKind::StringTemplate,
    );
    assert_source_token(
        Language::TypeScript,
        "const s = `a\nb`;\nconst n: number = 1;",
        2,
        "number",
        SyntaxKind::BuiltinType,
    );

    // TOML triple strings.
    let toml = "name = \"\"\"first\nsecond\"\"\"\nnext = 1";
    assert_source_token(Language::Toml, toml, 0, "\"\"\"first", SyntaxKind::String);
    assert_source_token(Language::Toml, toml, 1, "second\"\"\"", SyntaxKind::String);
    assert_source_token(Language::Toml, toml, 2, "next", SyntaxKind::Property);

    // Go raw strings.
    let go = "s := `first\nsecond`\nn := 1";
    assert_source_token(Language::Go, go, 0, "`first", SyntaxKind::StringRaw);
    assert_source_token(Language::Go, go, 1, "second`", SyntaxKind::StringRaw);
    assert_source_token(Language::Go, go, 2, "n", SyntaxKind::Variable);

    // C++ raw strings.
    let cpp = "auto s = R\"(first\nsecond)\";\nint n = 1;";
    assert_source_token(Language::Cpp, cpp, 0, "R\"(first", SyntaxKind::StringRaw);
    assert_source_token(Language::Cpp, cpp, 1, "second)\"", SyntaxKind::StringRaw);
    assert_source_token(Language::Cpp, cpp, 2, "int", SyntaxKind::BuiltinType);
    assert_source_token(Language::Cpp, cpp, 2, "n", SyntaxKind::Variable);

    // Java text blocks.
    let java = "String s = \"\"\"\nfirst\nsecond\n\"\"\";\nint n = 1;";
    assert_source_line_all(Language::Java, java, 1, SyntaxKind::String);
    assert_source_line_all(Language::Java, java, 2, SyntaxKind::String);
    assert_source_token(Language::Java, java, 3, "\"\"\"", SyntaxKind::String);
    assert_source_token(Language::Java, java, 4, "int", SyntaxKind::BuiltinType);

    // Shell heredocs: the opener line remains shell code, the body and
    // delimiter stay heredoc scoped until the matching delimiter line.
    let shell = "cat <<EOF\n# not a comment\nlet x = 1\nEOF\necho done\n$1";
    assert_source_token(Language::Shell, shell, 0, "cat", SyntaxKind::Function);
    assert_source_line_all(Language::Shell, shell, 1, SyntaxKind::Heredoc);
    assert_source_line_all(Language::Shell, shell, 2, SyntaxKind::Heredoc);
    assert_source_line_all(Language::Shell, shell, 3, SyntaxKind::Heredoc);
    assert_source_token(Language::Shell, shell, 4, "echo", SyntaxKind::Function);
    assert_source_token(Language::Shell, shell, 5, "$1", SyntaxKind::Parameter);
    // `<<-` strips leading tabs on the delimiter line; plain `<<` does not.
    let shell_tabs = "cat <<-EOF\nbody\n\tEOF\necho done";
    assert_source_line_all(Language::Shell, shell_tabs, 1, SyntaxKind::Heredoc);
    assert_source_line_all(Language::Shell, shell_tabs, 2, SyntaxKind::Heredoc);
    assert_source_token(Language::Shell, shell_tabs, 3, "echo", SyntaxKind::Function);

    // JSONC block comments, SQL block comments/strings and CSS block comments.
    assert_source_line_all(
        Language::Jsonc,
        "/* first\nsecond */\n{\"n\": 1}",
        0,
        SyntaxKind::CommentBlock,
    );
    assert_source_line_all(
        Language::Jsonc,
        "/* first\nsecond */\n{\"n\": 1}",
        1,
        SyntaxKind::CommentBlock,
    );
    assert_source_token(
        Language::Jsonc,
        "/* first\nsecond */\n{\"n\": 1}",
        2,
        "\"n\"",
        SyntaxKind::Property,
    );
    let sql = "/* first\nsecond */\nSELECT 'line one\nline ''two''\nend';";
    assert_source_line_all(Language::Sql, sql, 0, SyntaxKind::CommentBlock);
    assert_source_line_all(Language::Sql, sql, 1, SyntaxKind::CommentBlock);
    assert_source_token(Language::Sql, sql, 2, "SELECT", SyntaxKind::SqlKeyword);
    assert_source_token(Language::Sql, sql, 2, "'line one", SyntaxKind::String);
    assert_source_token(Language::Sql, sql, 3, "''", SyntaxKind::StringEscape);
    assert_source_token(Language::Sql, sql, 4, "end'", SyntaxKind::String);
    assert_source_token(Language::Sql, sql, 4, ";", SyntaxKind::Punctuation);
    let css = "/* first\nsecond */\nbody { color: red; }";
    assert_source_line_all(Language::Css, css, 0, SyntaxKind::CommentBlock);
    assert_source_line_all(Language::Css, css, 1, SyntaxKind::CommentBlock);
    assert_source_token(Language::Css, css, 2, "body", SyntaxKind::CssSelector);

    // YAML block scalars use the engine `while` guard: only indented lines
    // stay in the string state, and a following non-indented line returns to
    // normal YAML structure.
    let yaml = "block: |\n  line one\n  line two\nnext: 1";
    assert_source_token(Language::Yaml, yaml, 0, "block", SyntaxKind::Property);
    assert_source_line_all(Language::Yaml, yaml, 1, SyntaxKind::String);
    assert_source_line_all(Language::Yaml, yaml, 2, SyntaxKind::String);
    assert_source_token(Language::Yaml, yaml, 3, "next", SyntaxKind::Property);
    assert_source_token(Language::Yaml, yaml, 3, "1", SyntaxKind::Number);

    // A block comment closed on its opening line must not leak into the next
    // line; single-line Python/JS/JSON strings end with their line.
    assert_source_token(
        Language::Rust,
        "/* closed */\nlet x = 1;",
        1,
        "let",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Python,
        "s = 'unterminated\nx = 1",
        1,
        "x",
        SyntaxKind::Variable,
    );
    assert_source_token(
        Language::JavaScript,
        "const s = 'unterminated\nconst n = 1",
        1,
        "const",
        SyntaxKind::KeywordDeclaration,
    );
    assert_source_token(
        Language::Json,
        "{\"key\": \"unterminated\n\"next\": 1",
        1,
        "\"next\"",
        SyntaxKind::Property,
    );
}

#[test]
fn highlight_segments_partition_each_line_on_char_boundaries() {
    let lines = [
        "",
        "let 变量: &str = \"你好😀\"; // 注释 🚀",
        "if True: s = '中文'; n = 1_000.5e-3  # 说明",
        "{\"键\": \"值😀\", \"n\": -1.5e10}",
        "@media screen { content: \"😀\"; width: 10px; } /* 注释 */",
        "SELECT '中文😀', 42 -- 注释",
        "\t\tindent = \"tab\\t\" // tail",
        "\"unterminated 😀",
        "日本語のコメント // 続き",
        "/* 多行",
        "中文 😀 */",
    ];
    for language in LANGUAGES {
        for line in lines {
            let segments = syntax::highlight_line(language, line);
            assert_partition(line, &segments);
        }
        assert_source_partitions(
            language,
            "/* 多行 😀\n中间 中文\n结束 */ let x = \"值😀\";\nfn f() {}\n",
        );
        assert_source_partitions(language, "cat <<EOF\nbody 😀\nEOF\necho \"中文\"\n");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        max_shrink_iters: 128,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn highlight_segments_match_source_for_arbitrary_text(
        chars in prop::collection::vec(any::<char>(), 0..80)
    ) {
        let line: String = chars.into_iter().collect();
        for language in LANGUAGES {
            let segments = syntax::highlight_line(language, &line);
            if line.is_empty() {
                prop_assert!(segments.is_empty());
                continue;
            }
            let mut expected = 0usize;
            let mut rebuilt = String::new();
            for segment in &segments {
                prop_assert_eq!(segment.range.start, expected);
                prop_assert!(segment.range.start < segment.range.end);
                prop_assert!(line.is_char_boundary(segment.range.start));
                prop_assert!(line.is_char_boundary(segment.range.end));
                let text = line.get(segment.range.clone()).expect("char boundaries");
                rebuilt.push_str(text);
                expected = segment.range.end;
            }
            prop_assert_eq!(expected, line.len());
            prop_assert_eq!(&rebuilt, &line);
        }
    }

    #[test]
    fn highlight_segments_match_source_across_arbitrary_lines(
        lines in prop::collection::vec(
            prop::collection::vec(any::<char>(), 0..40).prop_map(|chars| {
                chars
                    .into_iter()
                    .filter(|ch| *ch != '\n' && *ch != '\r')
                    .collect::<String>()
            }),
            0..8,
        )
    ) {
        for language in LANGUAGES {
            let mut state = SyntaxState::default();
            for line in &lines {
                let segments = syntax::highlight_line_with_state(language, line, &mut state);
                if line.is_empty() {
                    prop_assert!(segments.is_empty());
                    continue;
                }
                let mut expected = 0usize;
                let mut rebuilt = String::new();
                for segment in &segments {
                    prop_assert_eq!(segment.range.start, expected);
                    prop_assert!(segment.range.start < segment.range.end);
                    prop_assert!(line.is_char_boundary(segment.range.start));
                    prop_assert!(line.is_char_boundary(segment.range.end));
                    let text = line.get(segment.range.clone()).expect("char boundaries");
                    rebuilt.push_str(text);
                    expected = segment.range.end;
                }
                prop_assert_eq!(expected, line.len());
                prop_assert_eq!(&rebuilt, line.as_str());
            }
        }
    }
}

#[test]
fn syntax_aware_row_geometry_matches_painted_span_rounding() {
    let source = "System.out.println(cache.get(4)); // 4";
    let layout = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), None);
    let row = layout.row(0);
    let segments = syntax::highlight_line(Language::Java, source);
    let start = source.find("cache").unwrap();
    let end = start + "cache".len();
    let selected =
        layout.selection_segments_for_row_visible_with_syntax(0, &(start..end), &[], &segments);
    assert_eq!(selected.len(), 1);
    let metrics = FontMetrics::default();
    let char_width = row.char_width();
    let width_of = |range: std::ops::Range<usize>| {
        (chainnote::core::wysiwyg::columns_of(&source[range], &metrics) * char_width).ceil()
    };
    let prefix: f32 = segments
        .iter()
        .filter(|segment| segment.range.end <= start)
        .map(|segment| width_of(segment.range.clone()))
        .sum();
    let token = segments
        .iter()
        .find(|segment| segment.range.start <= start && segment.range.end >= end)
        .expect("cache syntax segment");
    let expected_x1 = row.visible_text_start(&[], 0) + prefix;
    let expected_x2 = expected_x1 + width_of(token.range.clone());
    assert!((selected[0].x1 - expected_x1).abs() < 0.01);
    assert!((selected[0].x2 - expected_x2).abs() < 0.01);
    // Hit-testing uses the same rounded syntax spans as painting/selection.
    let hit =
        layout.offset_for_line_visible_x_with_syntax(0, 0, selected[0].x1 + 2.0, &[], &segments);
    assert!(hit >= start && hit <= end);
    // The unsplit Source span uses fractional widths and would place the
    // highlight boundary at the wrong x once syntax splits are painted.
    let unsplit = layout.selection_segments_for_row_visible(0, &(start..end), &[]);
    assert!((unsplit[0].x1 - expected_x1).abs() > 0.01);
}

#[test]
fn highlighting_preserves_source_geometry_selection_and_ime_splits() {
    let source = "fn 名称(x: u64) -> bool {\n\tlet s = \"😀\"; // 注释 42\n    x > 0 && true\n}\n";
    let layout = WysiwygLayout::build_source(source, 1.0, FontMetrics::default(), Some(240.0));
    let lines: Vec<&str> = source.lines().collect();
    assert_eq!(layout.row_count(), lines.len() + 1);

    let mut source_start = 0usize;
    for (index, text) in lines.iter().enumerate() {
        let row = layout.row(index);
        assert_eq!(row.text, *text);
        assert_eq!(row.source_start(), source_start);
        assert_eq!(row.source_end(), source_start + text.len());
        // The Source layout keeps one unstyled span per line; highlighting is
        // computed later in the display layer and never alters the layout.
        if text.is_empty() {
            assert!(row.spans.is_empty());
        } else {
            assert_eq!(row.spans.len(), 1);
            assert_eq!(row.spans[0].range, 0..text.len());
            assert!(!row.spans[0].bold);
            assert!(!row.spans[0].italic);
            assert!(!row.spans[0].code);
            assert!(!row.spans[0].marker);
        }
        for visual_line in row.visual_lines.iter() {
            assert!(text.is_char_boundary(visual_line.start));
            assert!(text.is_char_boundary(visual_line.end));
            assert!(visual_line.start <= visual_line.end);
        }
        for local in 0..=text.len() {
            if !text.is_char_boundary(local) {
                continue;
            }
            let position = layout
                .caret_position(source_start + local)
                .expect("caret position on source line");
            assert_eq!(position.row, index);
            assert_eq!(position.local, local);
        }
        source_start += text.len() + 1;
    }

    let line = lines[1];
    let row_index = 1usize;
    let line_start = layout.row(row_index).source_start();
    let selection_start = line_start + line.find('s').unwrap();
    let selection_end = line_start + line.find("😀").unwrap() + "😀".len();
    let segments = layout.selection_segments_for_row_visible(
        row_index,
        &(selection_start..selection_end),
        &[],
    );
    assert!(!segments.is_empty());
    assert!(segments.iter().all(|segment| segment.x1.is_finite()
        && segment.x2.is_finite()
        && segment.x2 > segment.x1));

    let caret = line.find("😀").unwrap();
    let ime_end = caret + "😀".len();
    let mut state = SyntaxState::default();
    let segments = syntax::highlight_line_with_state(Language::Rust, line, &mut state);
    assert_partition(line, &segments);
    let mut prefix = String::new();
    let mut suffix = String::new();
    for segment in &segments {
        let start = segment.range.start;
        let end = segment.range.end.min(caret);
        if start < end {
            prefix.push_str(&line[start..end]);
        }
        let start = segment.range.start.max(ime_end);
        let end = segment.range.end.min(line.len());
        if start < end {
            suffix.push_str(&line[start..end]);
        }
    }
    assert_eq!(prefix, &line[..caret]);
    assert_eq!(suffix, &line[ime_end..]);
    assert!(!prefix.is_empty());
    assert!(!suffix.is_empty());

    let directory = tempfile::tempdir().unwrap();
    let path: PathBuf = directory.path().join("main.rs");
    fs::write(&path, "fn main() {\n    let 变量 = 1; // 注释\n}\n").unwrap();
    let mut controller = EditorController::new();
    controller.open_path(&path).unwrap();
    assert_eq!(controller.view_mode(), ViewMode::Source);
    let original = controller.document().text().to_owned();
    let offset = original.find('1').unwrap();
    controller.update_cursor(offset + 1, offset);
    assert_eq!(controller.selection(), offset..offset + 1);
    assert!(controller.replace_source_range(offset..offset + 1, "42", offset + 2, offset + 2));
    let edited = controller.document().text().to_owned();
    assert!(edited.contains("42"));
    assert!(controller.undo());
    assert_eq!(controller.document().text(), original);
    assert!(controller.redo());
    assert_eq!(controller.document().text(), edited);
    controller.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);

    let bridge = source_tree("src/ui_bridge/wysiwyg");
    let window = crate::ui_source::window();
    for needle in [
        "syntax::language_for_path(path)",
        "syntax::highlight_line_with_state(target.language, content, &mut state)",
        "struct SourceSyntaxScan",
        "const SYNTAX_CHECKPOINT_STRIDE: usize = 64;",
        "state_before_row",
        "update_layout_after_edit",
        "syntax_segments_for_row",
        "selection_segments_for_row_visible_with_syntax",
        "offset_for_line_visible_x_with_syntax",
        "x_at_local_in_line_visible_with_syntax",
        "ui_spans_for_range_with_syntax(\n                    &row,\n                    visual.start..local_cursor,",
        "syntax_segments: &[SyntaxSegment]",
        "ui_spans_for_range_with_syntax(",
        "syntax_code(segment.kind)",
        "SyntaxKind::CommentLine => 6",
        "SyntaxKind::FunctionDeclaration => 23",
        "row_view.code_highlight()",
        ".code_content_start()",
        "syntax_row_for(layout, scan_row, document_language)",
        "if target.first {",
    ] {
        assert!(
            bridge.contains(needle),
            "ui_bridge is missing syntax wiring: {needle}"
        );
    }
    assert!(
        bridge.matches("ui_spans_for_range_with_syntax(").count() >= 5,
        "prefix, suffix, IME and full-line spans must all receive syntax segments"
    );
    for needle in [
        "syntax: int,",
        "function syntax-color(code: int, base: color) -> color {",
        "Theme.color.syntax-comment",
    ] {
        assert!(
            window.contains(needle),
            "app-window.slint is missing syntax wiring: {needle}"
        );
    }
    for token in SYNTAX_TOKENS {
        assert!(
            window.contains(&format!("Theme.color.{token}")),
            "app-window.slint is missing token mapping for {token}"
        );
    }
}

fn palette(source: &str, start: &str, end: &str) -> BTreeMap<String, String> {
    let after_start = source
        .split_once(start)
        .unwrap_or_else(|| panic!("missing {start}"))
        .1;
    let section = after_start
        .split_once(end)
        .unwrap_or_else(|| panic!("missing {end}"))
        .0;
    let mut colors = BTreeMap::new();
    for line in section.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_end_matches(',');
        if value.starts_with('#') {
            colors.insert(key.trim().to_owned(), value.to_owned());
        }
    }
    colors
}

fn channel(value: &str) -> f32 {
    let value = u8::from_str_radix(value, 16).expect("hex channel") as f32 / 255.0;
    if value <= 0.039_28 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(color: &str) -> f32 {
    let hex = color.trim_start_matches('#');
    assert_eq!(hex.len(), 6, "expected opaque color: {color}");
    0.2126 * channel(&hex[0..2]) + 0.7152 * channel(&hex[2..4]) + 0.0722 * channel(&hex[4..6])
}

fn contrast(foreground: &str, background: &str) -> f32 {
    let first = luminance(foreground);
    let second = luminance(background);
    let (lighter, darker) = if first >= second {
        (first, second)
    } else {
        (second, first)
    };
    (lighter + 0.05) / (darker + 0.05)
}

#[test]
fn syntax_colors_meet_contrast_on_editor_background() {
    let theme = include_str!("../ui/theme.slint");
    for token in SYNTAX_TOKENS {
        assert!(
            theme.contains(&format!("{token}: color,")),
            "missing field {token}"
        );
        for (name, start, end) in [
            ("light", "global ThemeLight", "global ThemeDark"),
            ("dark", "global ThemeDark", "export global Theme"),
        ] {
            let colors = palette(theme, start, end);
            let foreground = colors
                .get(token)
                .unwrap_or_else(|| panic!("{name} palette is missing {token}"));
            let background = colors
                .get("editor-background")
                .unwrap_or_else(|| panic!("{name} palette is missing editor-background"));
            let ratio = contrast(foreground, background);
            assert!(
                ratio >= 4.5,
                "{name} {token} on editor-background contrast {ratio:.2} is below 4.5 ({foreground} on {background})"
            );
        }
    }
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn visible_row_highlight_cost_stays_bounded() {
    use std::fmt::Write as _;
    use std::time::Instant;

    const TARGET_BYTES: usize = 10 * 1024 * 1024;
    let mut source = String::with_capacity(TARGET_BYTES + 1024);
    let mut index = 0usize;
    while source.len() < TARGET_BYTES {
        writeln!(
            source,
            "fn compute_{index}(value: u64) -> bool {{ let label = \"示例 {index}\"; value > {index} && true }} // 注释 {index}"
        )
        .unwrap();
        index += 1;
    }
    assert!(source.len() >= TARGET_BYTES);

    let build_started = Instant::now();
    let layout = WysiwygLayout::build_source(&source, 1.0, FontMetrics::default(), None);
    let build_elapsed = build_started.elapsed();
    let visible = layout.visible_rows(0.0, 720.0);
    assert!(!visible.is_empty());
    assert!(
        visible.len() <= 120,
        "visible range must stay viewport-bounded"
    );

    let mut samples = Vec::new();
    for _ in 0..5 {
        let mut state = SyntaxState::default();
        for row in visible.clone() {
            let line = layout.row(row).text.clone();
            let started = Instant::now();
            let segments = syntax::highlight_line_with_state(Language::Rust, &line, &mut state);
            samples.push(started.elapsed().as_secs_f64() * 1000.0);
            assert!(!segments.is_empty());
            std::hint::black_box(&segments);
        }
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    let state_bytes = std::mem::size_of::<SyntaxState>();
    let checkpoint_stride = 64usize;
    let checkpoint_bytes = state_bytes * (layout.row_count().div_ceil(checkpoint_stride) + 1);
    println!(
        "visible_row_highlight: bytes={} rows={} visible={} build_ms={:.3} samples={} median_ms={median:.4} p95_ms={p95:.4} state_bytes={state_bytes} checkpoint_bytes_upper_bound={checkpoint_bytes}",
        source.len(),
        layout.row_count(),
        visible.len(),
        build_elapsed.as_secs_f64() * 1000.0,
        samples.len()
    );
    assert!(
        state_bytes <= 256,
        "cross-line syntax state must stay compact: {state_bytes} bytes"
    );
    assert!(
        checkpoint_bytes < 512 * 1024,
        "10 MB checkpoint states must stay below 512 KiB: {checkpoint_bytes} bytes"
    );
    assert!(
        build_elapsed.as_secs_f64() * 1000.0 < 3000.0,
        "10 MB Source layout build exceeded 3 s: {build_elapsed:?}"
    );
    assert!(
        p95 < 1.0,
        "visible row highlight p95 exceeded 1 ms: {p95:.4} ms"
    );
}

fn source_tree(relative: &str) -> String {
    fn visit(dir: &std::path::Path, out: &mut String) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("source directory")
            .map(|entry| entry.expect("source entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push_str(&std::fs::read_to_string(&path).expect("source file"));
                out.push('\n');
            }
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let mut out = String::new();
    visit(&dir, &mut out);
    out
}
