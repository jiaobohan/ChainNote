//! Per-language declarative grammar definitions.
//!
//! Every language is described with the same rule/state builder; there is no
//! per-language scanner. Rules are ordered by priority at a given input
//! position, and shared rule lists are reused with `include` instead of being
//! duplicated. Scope kinds are lexical categories (comments, string families,
//! keywords, declarations, types, functions/methods/properties/fields,
//! variables/parameters, decorators/attributes/annotations, operators,
//! punctuation and SQL/CSS specific categories).

use super::SyntaxKind;
use super::grammar::{GrammarBuilder, RuleDef, StateSpec};

fn escape_rule() -> RuleDef {
    RuleDef::token(r"\\[^\n]", SyntaxKind::StringEscape)
}

/// Shared numeric literal rules reused by all grammars through `include`.
fn number_rules() -> Vec<RuleDef> {
    vec![
        RuleDef::token(
            r"(?i:\b(?:0x[0-9a-f_]+|0b[01_]+|0o[0-7_]+|(?:[0-9][0-9_]*(?:\.[0-9][0-9_]*)?|\.[0-9][0-9_]*)(?:e[+-]?[0-9][0-9_]*)?)(?:[uif](?:8|16|32|64|128|size)?)?\b)",
            SyntaxKind::Number,
        ),
        RuleDef::token(r"\.\d[\d_]*(?:e[+-]?[\d_]+)?", SyntaxKind::Number),
    ]
}

fn add_numbers(b: &mut GrammarBuilder) {
    b.include(&number_rules());
}

fn quoted(
    b: &mut GrammarBuilder,
    begin: &str,
    end: &str,
    scope: SyntaxKind,
    multiline: bool,
    escape: bool,
) {
    let mut spec = StateSpec::new(begin, end, scope).content_scope(scope);
    if multiline {
        spec = spec.multiline();
    }
    if escape {
        spec = spec.include(&[escape_rule()]);
    }
    let id = b.state(spec);
    b.begin(id);
}

fn doc_block_comment(b: &mut GrammarBuilder, begin: &str) {
    let spec = StateSpec::new(begin, r"\*/", SyntaxKind::CommentDoc)
        .content_scope(SyntaxKind::CommentDoc)
        .multiline();
    let id = b.state(spec);
    b.begin(id);
}

fn block_comment(b: &mut GrammarBuilder, begin: &str, nested: bool) {
    let mut spec = StateSpec::new(begin, r"\*/", SyntaxKind::CommentBlock)
        .content_scope(SyntaxKind::CommentBlock)
        .multiline();
    if nested {
        spec = spec.nested();
    }
    let id = b.state(spec);
    b.begin(id);
}

fn line_comment_rules(b: &mut GrammarBuilder, doc: bool, line_rule: &str) {
    if doc {
        b.match_rule(r"//[/!][^\n]*", SyntaxKind::CommentDoc);
    }
    b.match_rule(line_rule, SyntaxKind::CommentLine);
}

fn common_punctuation(b: &mut GrammarBuilder) {
    b.match_rule(r"[{}\[\]();,.:]", SyntaxKind::Punctuation);
}

fn generic_identifier(b: &mut GrammarBuilder, scope: SyntaxKind) {
    b.match_rule(r"[A-Za-z_$][A-Za-z0-9_$]*", scope);
}

fn function_call_rules(b: &mut GrammarBuilder, dollar: bool) {
    let ident = if dollar {
        r"[A-Za-z_$][A-Za-z0-9_$]*"
    } else {
        r"[A-Za-z_][A-Za-z0-9_]*"
    };
    b.capture_rule(
        r"(\b[A-Z][A-Za-z0-9_$]*)([ \t]*)(\()",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Constructor), (3, SyntaxKind::Punctuation)],
    );
    let call = format!(r"(\b{ident})([ \t]*)(\()");
    b.capture_rule(
        &call,
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Function), (3, SyntaxKind::Punctuation)],
    );
    let method = format!(r"(\.)({ident})([ \t]*)(\()");
    b.capture_rule(
        &method,
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::Punctuation),
            (2, SyntaxKind::Method),
            (4, SyntaxKind::Punctuation),
        ],
    );
    let field = format!(r"(\.)({ident})");
    b.capture_rule(
        &field,
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Punctuation), (2, SyntaxKind::Field)],
    );
}

fn type_parameter_rule(b: &mut GrammarBuilder) {
    b.capture_rule(
        r"<([A-Z][A-Za-z0-9_$]*(?:[ \t]*,[ \t]*[A-Z][A-Za-z0-9_$]*)*)>",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::TypeParameter)],
    );
}

/// Build a function-parameter state: the declaration keyword/name/opener are
/// painted by captures, identifiers in the parameter list default to
/// `Parameter`, while whitespace/operators/numbers/strings and known type
/// names keep their own scopes until the closing `)`.
fn parameter_state(
    b: &mut GrammarBuilder,
    begin: &str,
    begin_captures: &[(u8, SyntaxKind)],
    builtin_types: Option<&str>,
    constants: Option<&str>,
) {
    let mut spec = StateSpec::new(begin, r"\)", SyntaxKind::Plain)
        .end_scope(SyntaxKind::Punctuation)
        .content_scope(SyntaxKind::Parameter)
        .begin_captures(begin_captures)
        .child(RuleDef::token(r"[ \t]+", SyntaxKind::Plain))
        .child(RuleDef::token(r"[,:]", SyntaxKind::Punctuation))
        .child(RuleDef::token(
            r"(?:->|=>|\.{3}|[=&*<>|+/-])",
            SyntaxKind::Operator,
        ))
        .child(RuleDef::token(r#""(?:\\.|[^"\\\n])*""#, SyntaxKind::String))
        .child(RuleDef::token(r"'(?:\\.|[^'\\\n])*'", SyntaxKind::String));
    if let Some(pattern) = builtin_types {
        spec = spec.child(RuleDef::token(pattern, SyntaxKind::BuiltinType));
    }
    if let Some(pattern) = constants {
        spec = spec.child(RuleDef::token(pattern, SyntaxKind::Constant));
    }
    spec = spec
        .child(RuleDef::token(r"\b[A-Z][A-Za-z0-9_$]*\b", SyntaxKind::Type))
        .include(&number_rules());
    let id = b.state(spec);
    b.begin(id);
}

fn capitalized_types(b: &mut GrammarBuilder) {
    b.match_rule(r"\b[A-Z][A-Za-z0-9_$]*\b", SyntaxKind::Type);
}

pub(super) fn build(language: super::Language) -> GrammarBuilder {
    match language {
        super::Language::Rust => rust(),
        super::Language::Python => python(),
        super::Language::JavaScript => javascript(false),
        super::Language::TypeScript => javascript(true),
        super::Language::Json => json(false),
        super::Language::Jsonc => json(true),
        super::Language::Toml => toml(),
        super::Language::Yaml => yaml(),
        super::Language::Shell => shell(),
        super::Language::C => c_family(false),
        super::Language::Cpp => c_family(true),
        super::Language::Go => go(),
        super::Language::Java => java(),
        super::Language::Sql => sql(),
        super::Language::Css => css(),
    }
}

fn rust() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    line_comment_rules(&mut b, true, r"//[^\n]*");
    doc_block_comment(&mut b, r"/\*\*|/\*!");
    block_comment(&mut b, r"/\*", true);

    // Raw strings with 0..=3 hashes (longest opener first), including byte/C
    // raw prefixes, persist across lines.
    for hashes in [3usize, 2, 1, 0] {
        let marker = "#".repeat(hashes);
        let begin = format!(r#"(?:b|c)?r{marker}""#);
        let end = format!(r#""{marker}"#);
        quoted(&mut b, &begin, &end, SyntaxKind::StringRaw, true, false);
    }
    // Normal (including byte/C) strings may span lines in Rust.
    quoted(
        &mut b,
        r#"(?:b|c)?""#,
        r#"""#,
        SyntaxKind::String,
        true,
        true,
    );
    // Character literals are validated locally so lifetimes stay recognizable.
    b.match_rule(
        r"'(?:\\(?:x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f_]{1,6}\}|[^\n])|[^'\\\n])'",
        SyntaxKind::String,
    );
    b.match_rule(r"'[A-Za-z_][A-Za-z0-9_]*", SyntaxKind::TypeParameter);

    add_numbers(&mut b);

    // Attributes: `#[...]`/`#![...]`.
    b.match_rule(r"#!?\[[^\]\n]*\]", SyntaxKind::Attribute);

    // Declarations.
    parameter_state(
        &mut b,
        r"(\bfn\b)([ \t]+)([A-Za-z_][A-Za-z0-9_]*)([ \t]*)(\()",
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
            (5, SyntaxKind::Punctuation),
        ],
        Some(
            r"\b(?:bool|char|str|isize|usize|i8|i16|i32|i64|i128|u8|u16|u32|u64|u128|f32|f64|String|Option|Result|Vec|Box)\b",
        ),
        Some(r"\b(?:true|false|None)\b"),
    );
    b.capture_rule(
        r"\b(fn)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
        ],
    );
    for (keyword, scope) in [
        ("struct", SyntaxKind::Type),
        ("union", SyntaxKind::Type),
        ("enum", SyntaxKind::Enum),
        ("trait", SyntaxKind::Interface),
        ("type", SyntaxKind::Type),
        ("mod", SyntaxKind::Type),
    ] {
        b.capture_rule(
            &format!(r"\b({keyword})\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)"),
            SyntaxKind::Plain,
            &[(1, SyntaxKind::KeywordDeclaration), (3, scope)],
        );
    }
    b.capture_rule(
        r"\b(const)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::Constant),
        ],
    );

    b.keywords(
        &[
            "as", "async", "await", "break", "continue", "else", "for", "if", "in", "loop",
            "match", "return", "while",
        ],
        SyntaxKind::KeywordControl,
        false,
    );
    b.keywords(
        &[
            "const", "dyn", "enum", "extern", "fn", "impl", "let", "mod", "move", "mut", "pub",
            "ref", "self", "Self", "static", "struct", "super", "trait", "type", "union", "unsafe",
            "where", "crate",
        ],
        SyntaxKind::KeywordDeclaration,
        false,
    );
    b.keywords(&["use"], SyntaxKind::KeywordImport, false);
    b.keywords(
        &[
            "bool", "char", "str", "isize", "usize", "i8", "i16", "i32", "i64", "i128", "u8",
            "u16", "u32", "u64", "u128", "f32", "f64", "String", "Option", "Result", "Vec", "Box",
        ],
        SyntaxKind::BuiltinType,
        false,
    );
    b.keywords(&["true", "false", "None"], SyntaxKind::Constant, false);

    type_parameter_rule(&mut b);
    b.capture_rule(
        r"\b([A-Za-z_][A-Za-z0-9_]*)!",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Function), (2, SyntaxKind::Operator)],
    );
    function_call_rules(&mut b, false);
    capitalized_types(&mut b);
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:>>=|<<=|\.\.=|->|=>|::|\.\.|&&|\|\||==|!=|<=|>=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|<<|>>|[+\-*/%=!<>&|^~?@#:])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn python() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    b.match_rule(r"#[^\n]*", SyntaxKind::CommentLine);

    // Raw triple strings first, then normal triple strings (both multiline).
    for (begin, end) in [
        (r#"(?i:(?:r[bf]?|[bf]r))""""#, r#"""""#),
        (r#"(?i:(?:r[bf]?|[bf]r))'''"#, r"'''"),
    ] {
        let id = b.state(
            StateSpec::new(begin, end, SyntaxKind::StringRaw)
                .content_scope(SyntaxKind::StringRaw)
                .multiline(),
        );
        b.begin(id);
    }
    for (begin, end) in [
        (r#"(?i:(?:u|b|f|ub|uf|bu|fu|bf|fb)?""")"#, r#"""""#),
        (r#"(?i:(?:u|b|f|ub|uf|bu|fu|bf|fb)?''')"#, r"'''"),
    ] {
        let id = b.state(
            StateSpec::new(begin, end, SyntaxKind::String)
                .content_scope(SyntaxKind::String)
                .multiline()
                .child(escape_rule()),
        );
        b.begin(id);
    }
    // Regular raw and normal strings; single/double quotes end at line end.
    quoted(
        &mut b,
        r#"(?i:r)""#,
        r#"""#,
        SyntaxKind::StringRaw,
        false,
        false,
    );
    quoted(
        &mut b,
        r"(?i:r)'",
        r"'",
        SyntaxKind::StringRaw,
        false,
        false,
    );
    quoted(
        &mut b,
        r#"(?i:(?:u|b|f|ub|uf|bu|fu|bf|fb)?)""#,
        r#"""#,
        SyntaxKind::String,
        false,
        true,
    );
    quoted(
        &mut b,
        r"(?i:(?:u|b|f|ub|uf|bu|fu|bf|fb)?)'",
        r"'",
        SyntaxKind::String,
        false,
        true,
    );

    add_numbers(&mut b);
    b.match_rule(r"@[A-Za-z_][A-Za-z0-9_.]*", SyntaxKind::Decorator);
    parameter_state(
        &mut b,
        r"(\bdef\b)([ \t]+)([A-Za-z_][A-Za-z0-9_]*)([ \t]*)(\()",
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
            (5, SyntaxKind::Punctuation),
        ],
        Some(
            r"\b(?:bool|int|float|str|list|dict|set|tuple|bytes|bytearray|complex|memoryview|frozenset|object|type)\b",
        ),
        Some(r"\b(?:True|False|None|NotImplemented|Ellipsis)\b"),
    );
    b.capture_rule(
        r"\b(def)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
        ],
    );
    b.capture_rule(
        r"\b(class)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordDeclaration), (3, SyntaxKind::Class)],
    );
    b.keywords(
        &[
            "if", "elif", "else", "for", "while", "break", "continue", "return", "yield", "try",
            "except", "finally", "raise", "with", "as", "pass", "assert", "match", "case", "await",
            "in",
        ],
        SyntaxKind::KeywordControl,
        false,
    );
    b.keywords(
        &[
            "def", "class", "lambda", "global", "nonlocal", "del", "async",
        ],
        SyntaxKind::KeywordDeclaration,
        false,
    );
    b.keywords(&["import", "from"], SyntaxKind::KeywordImport, false);
    b.keywords(
        &[
            "bool",
            "int",
            "float",
            "str",
            "list",
            "dict",
            "set",
            "tuple",
            "bytes",
            "bytearray",
            "complex",
            "memoryview",
            "frozenset",
            "object",
            "type",
        ],
        SyntaxKind::BuiltinType,
        false,
    );
    b.keywords(
        &["True", "False", "None", "NotImplemented", "Ellipsis"],
        SyntaxKind::Constant,
        false,
    );
    b.match_rule(r"\b(?:self|cls)\b", SyntaxKind::Variable);
    b.match_rule(r"\b(?:and|or|not|is)\b", SyntaxKind::Operator);
    function_call_rules(&mut b, false);
    capitalized_types(&mut b);
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:\*\*|//|:=|->|==|!=|<=|>=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|<<|>>|[+\-*/%=<>!&|^~@])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn javascript(typescript: bool) -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    b.match_rule(r"//[^\n]*", SyntaxKind::CommentLine);
    doc_block_comment(&mut b, r"/\*\*");
    block_comment(&mut b, r"/\*", false);

    // Template literals persist across lines; escapes are highlighted inside.
    let template = StateSpec::new("`", "`", SyntaxKind::StringTemplate)
        .content_scope(SyntaxKind::StringTemplate)
        .multiline()
        .child(escape_rule());
    let template_id = b.state(template);
    b.begin(template_id);
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    quoted(&mut b, "'", "'", SyntaxKind::String, false, true);

    add_numbers(&mut b);
    b.match_rule(r"@[A-Za-z_$][A-Za-z0-9_$.]*", SyntaxKind::Decorator);

    // Declarations.
    let builtin_types = if typescript {
        Some(r"\b(?:any|unknown|never|object|string|number|boolean|bigint|symbol|void)\b")
    } else {
        None
    };
    parameter_state(
        &mut b,
        r"(\bfunction\b)([ \t]*)(\*?)([ \t]*)([A-Za-z_$][A-Za-z0-9_$]*)([ \t]*)(\()",
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::Operator),
            (5, SyntaxKind::FunctionDeclaration),
            (7, SyntaxKind::Punctuation),
        ],
        builtin_types,
        Some(r"\b(?:true|false|null|undefined|NaN|Infinity)\b"),
    );
    b.capture_rule(
        r"\b(function)\b([ \t]*)(\*?)([ \t]*)([A-Za-z_$][A-Za-z0-9_$]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::Operator),
            (5, SyntaxKind::FunctionDeclaration),
        ],
    );
    b.capture_rule(
        r"\b(class)\b([ \t]+)([A-Za-z_$][A-Za-z0-9_$]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordDeclaration), (3, SyntaxKind::Class)],
    );
    b.capture_rule(
        r"\b(const|let|var)\b([ \t]+)([A-Za-z_$][A-Za-z0-9_$]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::Variable),
        ],
    );
    if typescript {
        for (keyword, scope) in [
            ("interface", SyntaxKind::Interface),
            ("enum", SyntaxKind::Enum),
            ("type", SyntaxKind::Type),
            ("namespace", SyntaxKind::Type),
            ("module", SyntaxKind::Type),
        ] {
            b.capture_rule(
                &format!(r"\b({keyword})\b([ \t]+)([A-Za-z_$][A-Za-z0-9_$]*)"),
                SyntaxKind::Plain,
                &[(1, SyntaxKind::KeywordDeclaration), (3, scope)],
            );
        }
    }
    b.capture_rule(
        r"\b(constructor)\b([ \t]*)(\()",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Constructor), (3, SyntaxKind::Punctuation)],
    );
    if typescript {
        b.capture_rule(
            r"^[ \t]+(?:(?:public|private|protected|static|async|readonly|abstract|override|get|set)[ \t]+)*([A-Za-z_$][A-Za-z0-9_$]*)([ \t]*)(\([^)\n]*\))([ \t]*)([:{])",
            SyntaxKind::Plain,
            &[(1, SyntaxKind::MethodDeclaration)],
        );
    }

    b.keywords(
        &[
            "break",
            "case",
            "catch",
            "continue",
            "debugger",
            "default",
            "do",
            "else",
            "finally",
            "for",
            "if",
            "return",
            "switch",
            "throw",
            "try",
            "while",
            "with",
            "yield",
            "await",
            "in",
            "instanceof",
            "typeof",
            "delete",
            "new",
        ],
        SyntaxKind::KeywordControl,
        false,
    );
    if !typescript {
        b.keywords(&["void"], SyntaxKind::KeywordControl, false);
    }
    b.keywords(
        &[
            "async",
            "class",
            "const",
            "extends",
            "function",
            "get",
            "let",
            "of",
            "set",
            "static",
            "super",
            "this",
            "var",
            "as",
            "declare",
            "abstract",
            "implements",
        ],
        SyntaxKind::KeywordDeclaration,
        false,
    );
    b.keywords(
        &["import", "from", "export"],
        SyntaxKind::KeywordImport,
        false,
    );
    if typescript {
        b.keywords(
            &[
                "any", "unknown", "never", "object", "string", "number", "boolean", "bigint",
                "symbol", "void",
            ],
            SyntaxKind::BuiltinType,
            false,
        );
        b.keywords(
            &[
                "interface",
                "enum",
                "type",
                "namespace",
                "module",
                "keyof",
                "infer",
                "is",
                "asserts",
                "satisfies",
                "readonly",
                "override",
                "private",
                "protected",
                "public",
            ],
            SyntaxKind::KeywordDeclaration,
            false,
        );
        type_parameter_rule(&mut b);
    }
    b.keywords(
        &["true", "false", "null", "undefined", "NaN", "Infinity"],
        SyntaxKind::Constant,
        false,
    );
    function_call_rules(&mut b, true);
    capitalized_types(&mut b);
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:>>>=|===|!==|>>>|<<=|>>=|=>|==|!=|<=|>=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|<<|>>|&&|\|\||\*\*|\?\?|\?\.|[+\-*/%=!<>&|^~?])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn json(with_comments: bool) -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    if with_comments {
        b.match_rule(r"//[^\n]*", SyntaxKind::CommentLine);
        block_comment(&mut b, r"/\*", false);
    }
    b.capture_rule(
        r#"("(?:\\.|[^"\\\n])*")([ \t]*)(:)"#,
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Property), (3, SyntaxKind::Punctuation)],
    );
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    add_numbers(&mut b);
    b.keywords(&["true", "false", "null"], SyntaxKind::Constant, false);
    b.match_rule(r"-", SyntaxKind::Operator);
    common_punctuation(&mut b);
    b
}

fn toml() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    b.match_rule(r"#[^\n]*", SyntaxKind::CommentLine);
    // Multiline triple-quoted strings.
    for (begin, end, scope, escape) in [
        (r#"""""#, r#"""""#, SyntaxKind::String, true),
        (r"'''", r"'''", SyntaxKind::StringRaw, false),
    ] {
        let mut spec = StateSpec::new(begin, end, scope)
            .content_scope(scope)
            .multiline();
        if escape {
            spec = spec.child(escape_rule());
        }
        let id = b.state(spec);
        b.begin(id);
    }
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    quoted(&mut b, "'", "'", SyntaxKind::String, false, false);
    add_numbers(&mut b);
    b.capture_rule(
        r"^[ \t]*([A-Za-z0-9_.-]+)([ \t]*)(=)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Property), (3, SyntaxKind::Operator)],
    );
    b.capture_rule(
        r"^[ \t]*(\[{1,2})([^\]\n]+)(\]{1,2})",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::Punctuation),
            (2, SyntaxKind::Type),
            (3, SyntaxKind::Punctuation),
        ],
    );
    b.keywords(
        &["true", "false", "inf", "nan"],
        SyntaxKind::Constant,
        false,
    );
    b.match_rule(r"=", SyntaxKind::Operator);
    b.match_rule(r"\[|\]|\{|\}", SyntaxKind::Punctuation);
    common_punctuation(&mut b);
    b
}

fn yaml() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    // Comment at line start or after whitespace; the whitespace stays plain.
    b.capture_rule(
        r"^[ \t]*(#[^\n]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::CommentLine)],
    );
    b.capture_rule(
        r"([ \t])(#[^\n]*)",
        SyntaxKind::Plain,
        &[(2, SyntaxKind::CommentLine)],
    );
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    quoted(&mut b, "'", "'", SyntaxKind::String, false, false);
    // Block scalars: keep the state only while following lines are indented.
    let block_scalar = StateSpec::new(r"[|>][+-]?[0-9]?", r"[^\s\S]", SyntaxKind::Operator)
        .content_scope(SyntaxKind::String)
        .multiline()
        .while_line(r"^[ \t]+");
    let block_id = b.state(block_scalar);
    b.begin(block_id);

    add_numbers(&mut b);
    b.capture_rule(
        r"^[ \t]*(?:-[ \t]+)?([A-Za-z0-9_.-]+)([ \t]*)(:)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Property), (3, SyntaxKind::Punctuation)],
    );
    b.match_rule(r"&[A-Za-z0-9_-]+", SyntaxKind::Type);
    b.match_rule(r"\*[A-Za-z0-9_-]+", SyntaxKind::Variable);
    b.match_rule(r"![A-Za-z0-9_!./-]*", SyntaxKind::Type);
    b.keywords(
        &[
            "true", "false", "null", "yes", "no", "on", "off", "True", "False", "Null", "Yes",
            "No", "On", "Off",
        ],
        SyntaxKind::Constant,
        false,
    );
    b.match_rule(r"[?:,\[\]{}|>&*!%-]", SyntaxKind::Punctuation);
    b
}

fn shell() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    b.capture_rule(
        r"^[ \t]*(#[^\n]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::CommentLine)],
    );
    b.capture_rule(
        r"([ \t])(#[^\n]*)",
        SyntaxKind::Plain,
        &[(2, SyntaxKind::CommentLine)],
    );

    // Shell single/double/backtick quotes may continue on following lines.
    let sq = StateSpec::new("'", "'", SyntaxKind::String)
        .content_scope(SyntaxKind::String)
        .multiline();
    let sq_id = b.state(sq);
    b.begin(sq_id);
    let dq = StateSpec::new(r#"""#, r#"""#, SyntaxKind::String)
        .content_scope(SyntaxKind::String)
        .multiline()
        .child(escape_rule())
        .child(RuleDef::token(
            r"\$\{[^}\n]+\}|\$[A-Za-z_][A-Za-z0-9_]*|\$[0-9?@#*$!-]",
            SyntaxKind::Variable,
        ));
    let dq_id = b.state(dq);
    b.begin(dq_id);
    let bq = StateSpec::new("`", "`", SyntaxKind::String)
        .content_scope(SyntaxKind::String)
        .multiline()
        .child(escape_rule());
    let bq_id = b.state(bq);
    b.begin(bq_id);

    add_numbers(&mut b);
    // Variables and assignments.
    b.match_rule(r"\$\{[^}\n]+\}", SyntaxKind::Variable);
    b.match_rule(r"\$[A-Za-z_][A-Za-z0-9_]*", SyntaxKind::Variable);
    b.match_rule(r"\$[0-9?@#*$!-]", SyntaxKind::Parameter);
    b.capture_rule(
        r"\b([A-Za-z_][A-Za-z0-9_]*)([ \t]*)(=)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Variable), (3, SyntaxKind::Operator)],
    );

    // Heredoc: begin line stays normal shell, body/delimiter continue until a
    // line equal to the captured delimiter (tabs stripped for `<<-`).
    let heredoc = StateSpec::new(
        r#"<<(-?)[ \t]*(?:'([A-Za-z0-9_-]+)'|"([A-Za-z0-9_-]+)"|([A-Za-z0-9_-]+))"#,
        r"[^\s\S]",
        SyntaxKind::Operator,
    )
    .content_scope(SyntaxKind::Heredoc)
    .end_scope(SyntaxKind::Heredoc)
    .begin_captures(&[
        (2, SyntaxKind::String),
        (3, SyntaxKind::String),
        (4, SyntaxKind::String),
    ])
    .heredoc(&[2, 3, 4]);
    let heredoc_id = b.state(heredoc);
    b.begin(heredoc_id);

    // Functions and declarations.
    b.capture_rule(
        r"\b(function)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
        ],
    );
    b.capture_rule(
        r"^[ \t]*([A-Za-z_][A-Za-z0-9_]*)([ \t]*)(\(\s*\))",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::FunctionDeclaration),
            (3, SyntaxKind::Punctuation),
        ],
    );
    b.keywords(
        &[
            "if", "then", "elif", "else", "fi", "for", "while", "until", "do", "done", "case",
            "esac", "in", "select", "time", "coproc", "break", "continue", "return", "exit",
        ],
        SyntaxKind::KeywordControl,
        false,
    );
    b.keywords(
        &[
            "function", "local", "export", "readonly", "declare", "typeset", "unset", "shift",
            "alias", "unalias", "trap", "set", "eval", "exec",
        ],
        SyntaxKind::KeywordDeclaration,
        false,
    );
    b.keywords(&["source"], SyntaxKind::KeywordImport, false);
    b.keywords(&["true", "false"], SyntaxKind::Constant, false);
    b.keywords(
        &[
            "echo", "printf", "cd", "pwd", "read", "test", "mkdir", "rmdir", "rm", "cp", "mv",
            "cat", "grep", "sed", "awk", "find", "xargs", "touch", "chmod", "chown", "ls", "head",
            "tail", "sort", "uniq", "cut", "tr", "wc", "sleep", "kill", "wait",
        ],
        SyntaxKind::Function,
        false,
    );
    function_call_rules(&mut b, false);
    b.match_rule(
        r"&&|\|\||;;|\|&|<<<|>>|<<|>|<|&|\||;|=|!",
        SyntaxKind::Operator,
    );
    b.match_rule(r"[{}\[\]()]", SyntaxKind::Punctuation);
    b
}

fn c_family(cpp: bool) -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    line_comment_rules(&mut b, true, r"//[^\n]*");
    doc_block_comment(&mut b, r"/\*\*|/\*!");
    block_comment(&mut b, r"/\*", false);

    if cpp {
        // C++ raw string with empty delimiter; common R"(...)" form.
        let raw = StateSpec::new(r#"R"\("#, r#"\)""#, SyntaxKind::StringRaw)
            .content_scope(SyntaxKind::StringRaw)
            .multiline();
        let raw_id = b.state(raw);
        b.begin(raw_id);
    }
    quoted(
        &mut b,
        r#"(?:u8|u|U|L)?""#,
        r#"""#,
        SyntaxKind::String,
        false,
        true,
    );
    quoted(
        &mut b,
        r"(?:u8|u|U|L)?'",
        r"'",
        SyntaxKind::String,
        false,
        true,
    );

    add_numbers(&mut b);

    // Preprocessor directives; include paths are strings.
    b.capture_rule(
        r"^[ \t]*(#[ \t]*include)([ \t]*)(<[^>\n]+>)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordImport), (3, SyntaxKind::String)],
    );
    b.capture_rule(
        r"^[ \t]*(#[ \t]*define)([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordImport), (3, SyntaxKind::Constant)],
    );
    b.capture_rule(
        r"^[ \t]*(#[ \t]*[A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordImport)],
    );

    // Declarations.
    if cpp {
        for (keyword, scope) in [
            ("class", SyntaxKind::Class),
            ("namespace", SyntaxKind::Type),
        ] {
            b.capture_rule(
                &format!(r"\b({keyword})\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)"),
                SyntaxKind::Plain,
                &[(1, SyntaxKind::KeywordDeclaration), (3, scope)],
            );
        }
        b.capture_rule(
            r"\benum\s+(?:class|struct)?\s*([A-Za-z_][A-Za-z0-9_]*)",
            SyntaxKind::Plain,
            &[(1, SyntaxKind::Enum)],
        );
        b.capture_rule(
            r"\b(template)\b[ \t]*([<])",
            SyntaxKind::Plain,
            &[
                (1, SyntaxKind::KeywordDeclaration),
                (2, SyntaxKind::Punctuation),
            ],
        );
    } else {
        b.capture_rule(
            r"\b(struct|union)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
            SyntaxKind::Plain,
            &[(1, SyntaxKind::KeywordDeclaration), (3, SyntaxKind::Type)],
        );
        b.capture_rule(
            r"\b(enum)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
            SyntaxKind::Plain,
            &[(1, SyntaxKind::KeywordDeclaration), (3, SyntaxKind::Enum)],
        );
    }

    if cpp {
        b.keywords(
            &[
                "try",
                "catch",
                "throw",
                "co_await",
                "co_return",
                "co_yield",
                "goto",
                "break",
                "case",
                "continue",
                "default",
                "do",
                "else",
                "for",
                "if",
                "return",
                "switch",
                "while",
            ],
            SyntaxKind::KeywordControl,
            false,
        );
        b.keywords(
            &[
                "alignas",
                "alignof",
                "auto",
                "class",
                "concept",
                "const",
                "consteval",
                "constexpr",
                "constinit",
                "decltype",
                "enum",
                "explicit",
                "extern",
                "final",
                "friend",
                "inline",
                "mutable",
                "namespace",
                "operator",
                "override",
                "private",
                "protected",
                "public",
                "register",
                "requires",
                "restrict",
                "static",
                "struct",
                "template",
                "thread_local",
                "typedef",
                "typename",
                "union",
                "virtual",
                "volatile",
                "noexcept",
            ],
            SyntaxKind::KeywordDeclaration,
            false,
        );
        b.keywords(&["using", "import"], SyntaxKind::KeywordImport, false);
        b.keywords(
            &[
                "bool",
                "char",
                "char8_t",
                "char16_t",
                "char32_t",
                "double",
                "float",
                "int",
                "long",
                "short",
                "signed",
                "unsigned",
                "void",
                "wchar_t",
                "size_t",
                "ssize_t",
                "ptrdiff_t",
                "int8_t",
                "int16_t",
                "int32_t",
                "int64_t",
                "uint8_t",
                "uint16_t",
                "uint32_t",
                "uint64_t",
                "intptr_t",
                "uintptr_t",
            ],
            SyntaxKind::BuiltinType,
            false,
        );
        b.keywords(&["true", "false", "nullptr"], SyntaxKind::Constant, false);
        type_parameter_rule(&mut b);
    } else {
        b.keywords(
            &[
                "break", "case", "continue", "default", "do", "else", "for", "goto", "if",
                "return", "switch", "while",
            ],
            SyntaxKind::KeywordControl,
            false,
        );
        b.keywords(
            &[
                "auto",
                "const",
                "enum",
                "extern",
                "inline",
                "register",
                "restrict",
                "static",
                "struct",
                "typedef",
                "union",
                "volatile",
                "_Alignas",
                "_Alignof",
                "_Atomic",
                "_Bool",
                "_Complex",
                "_Generic",
                "_Imaginary",
                "_Noreturn",
                "_Static_assert",
                "_Thread_local",
            ],
            SyntaxKind::KeywordDeclaration,
            false,
        );
        b.keywords(
            &[
                "bool",
                "char",
                "double",
                "float",
                "int",
                "long",
                "short",
                "signed",
                "unsigned",
                "void",
                "size_t",
                "ssize_t",
                "ptrdiff_t",
                "int8_t",
                "int16_t",
                "int32_t",
                "int64_t",
                "uint8_t",
                "uint16_t",
                "uint32_t",
                "uint64_t",
                "intptr_t",
                "uintptr_t",
                "wchar_t",
            ],
            SyntaxKind::BuiltinType,
            false,
        );
        b.keywords(&["true", "false"], SyntaxKind::Constant, false);
    }
    b.keywords(&["NULL", "EOF"], SyntaxKind::Constant, false);

    b.capture_rule(
        r"(\.|->)([A-Za-z_][A-Za-z0-9_]*)([ \t]*)(\()",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::Operator),
            (2, SyntaxKind::Method),
            (4, SyntaxKind::Punctuation),
        ],
    );
    b.capture_rule(
        r"(\.|->)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::Operator), (2, SyntaxKind::Field)],
    );
    b.match_rule(r"\b[A-Z][A-Z0-9_]{2,}\b", SyntaxKind::Constant);
    function_call_rules(&mut b, false);
    capitalized_types(&mut b);
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:>>=|<<=|->\*|->|::|\.\.\.|&&|\|\||==|!=|<=|>=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|<<|>>|\+\+|--|[+\-*/%=!<>&|^~?:])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn go() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    b.match_rule(r"//[^\n]*", SyntaxKind::CommentLine);
    block_comment(&mut b, r"/\*", false);
    quoted(&mut b, "`", "`", SyntaxKind::StringRaw, true, false);
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    quoted(&mut b, "'", "'", SyntaxKind::String, false, true);

    add_numbers(&mut b);
    parameter_state(
        &mut b,
        r"(\bfunc\b)([ \t]+)([A-Za-z_][A-Za-z0-9_]*)([ \t]*)(\()",
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
            (5, SyntaxKind::Punctuation),
        ],
        Some(
            r"\b(?:any|bool|byte|comparable|complex64|complex128|error|float32|float64|int|int8|int16|int32|int64|rune|string|uint|uint8|uint16|uint32|uint64|uintptr)\b",
        ),
        Some(r"\b(?:true|false|nil|iota)\b"),
    );
    b.capture_rule(
        r"\b(func)\b([ \t]*)(\([^)\n]*\))([ \t]*)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (5, SyntaxKind::MethodDeclaration),
        ],
    );
    b.capture_rule(
        r"\b(func)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[
            (1, SyntaxKind::KeywordDeclaration),
            (3, SyntaxKind::FunctionDeclaration),
        ],
    );
    b.capture_rule(
        r"\b(type)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordDeclaration), (3, SyntaxKind::Type)],
    );
    b.capture_rule(
        r"\b(package)\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::KeywordImport), (3, SyntaxKind::Variable)],
    );
    b.keywords(
        &[
            "break",
            "case",
            "continue",
            "default",
            "defer",
            "else",
            "fallthrough",
            "for",
            "go",
            "goto",
            "if",
            "range",
            "return",
            "select",
            "switch",
        ],
        SyntaxKind::KeywordControl,
        false,
    );
    b.keywords(
        &[
            "chan",
            "const",
            "func",
            "interface",
            "map",
            "struct",
            "type",
            "var",
        ],
        SyntaxKind::KeywordDeclaration,
        false,
    );
    b.keywords(&["import", "package"], SyntaxKind::KeywordImport, false);
    b.keywords(
        &[
            "any",
            "bool",
            "byte",
            "comparable",
            "complex64",
            "complex128",
            "error",
            "float32",
            "float64",
            "int",
            "int8",
            "int16",
            "int32",
            "int64",
            "rune",
            "string",
            "uint",
            "uint8",
            "uint16",
            "uint32",
            "uint64",
            "uintptr",
        ],
        SyntaxKind::BuiltinType,
        false,
    );
    b.keywords(
        &["true", "false", "nil", "iota"],
        SyntaxKind::Constant,
        false,
    );
    b.keywords(
        &[
            "append", "cap", "clear", "close", "complex", "copy", "delete", "imag", "len", "make",
            "max", "min", "new", "panic", "print", "println", "real", "recover",
        ],
        SyntaxKind::Function,
        false,
    );
    function_call_rules(&mut b, false);
    capitalized_types(&mut b);
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:<<=|>>=|&\^=|:=|<-|\+\+|--|&&|\|\||==|!=|<=|>=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|<<|>>|[+\-*/%=!<>&|^~])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn java() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    line_comment_rules(&mut b, true, r"//[^\n]*");
    doc_block_comment(&mut b, r"/\*\*");
    block_comment(&mut b, r"/\*", false);
    quoted(&mut b, r#"""""#, r#"""""#, SyntaxKind::String, true, true);
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    quoted(&mut b, "'", "'", SyntaxKind::String, false, true);

    add_numbers(&mut b);
    b.match_rule(r"@[A-Za-z_][A-Za-z0-9_.]*", SyntaxKind::Annotation);
    for (keyword, scope) in [
        ("class", SyntaxKind::Class),
        ("interface", SyntaxKind::Interface),
        ("enum", SyntaxKind::Enum),
        ("record", SyntaxKind::Class),
    ] {
        b.capture_rule(
            &format!(r"\b({keyword})\b([ \t]+)([A-Za-z_][A-Za-z0-9_]*)"),
            SyntaxKind::Plain,
            &[(1, SyntaxKind::KeywordDeclaration), (3, scope)],
        );
    }
    b.keywords(
        &[
            "break",
            "case",
            "catch",
            "continue",
            "default",
            "do",
            "else",
            "finally",
            "for",
            "if",
            "instanceof",
            "new",
            "return",
            "switch",
            "throw",
            "throws",
            "try",
            "while",
            "yield",
            "assert",
            "synchronized",
        ],
        SyntaxKind::KeywordControl,
        false,
    );
    b.keywords(
        &[
            "abstract",
            "class",
            "const",
            "enum",
            "extends",
            "final",
            "implements",
            "interface",
            "native",
            "private",
            "protected",
            "public",
            "record",
            "sealed",
            "static",
            "strictfp",
            "super",
            "this",
            "transient",
            "var",
            "volatile",
            "permits",
            "when",
        ],
        SyntaxKind::KeywordDeclaration,
        false,
    );
    b.keywords(
        &[
            "import", "package", "module", "requires", "exports", "opens", "uses", "provides",
            "to", "with",
        ],
        SyntaxKind::KeywordImport,
        false,
    );
    b.keywords(
        &[
            "boolean", "byte", "char", "double", "float", "int", "long", "short", "void",
        ],
        SyntaxKind::BuiltinType,
        false,
    );
    b.keywords(&["true", "false", "null"], SyntaxKind::Constant, false);
    type_parameter_rule(&mut b);
    function_call_rules(&mut b, false);
    capitalized_types(&mut b);
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:>>>=|>>>|<<=|>>=|->|::|&&|\|\||==|!=|<=|>=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|<<|>>|\+\+|--|[+\-*/%=!<>&|^~?:])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn sql() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    b.match_rule(r"--[^\n]*", SyntaxKind::CommentLine);
    block_comment(&mut b, r"/\*", false);

    // SQL single-quoted strings use doubled quotes as escapes.
    let sq = StateSpec::new("'", "'", SyntaxKind::String)
        .content_scope(SyntaxKind::String)
        .multiline()
        .child(RuleDef::token("''", SyntaxKind::StringEscape));
    let sq_id = b.state(sq);
    b.begin(sq_id);
    let dq = StateSpec::new(r#"""#, r#"""#, SyntaxKind::Property)
        .content_scope(SyntaxKind::Property)
        .child(RuleDef::token(r#"\"\""#, SyntaxKind::Property));
    let dq_id = b.state(dq);
    b.begin(dq_id);
    quoted(&mut b, "`", "`", SyntaxKind::Property, false, false);

    add_numbers(&mut b);
    b.keywords(&["null", "true", "false"], SyntaxKind::Constant, true);
    b.keywords(
        &[
            "select",
            "from",
            "where",
            "insert",
            "into",
            "values",
            "update",
            "set",
            "delete",
            "create",
            "table",
            "drop",
            "alter",
            "index",
            "view",
            "join",
            "inner",
            "left",
            "right",
            "outer",
            "full",
            "cross",
            "on",
            "group",
            "by",
            "order",
            "having",
            "limit",
            "offset",
            "union",
            "all",
            "distinct",
            "as",
            "and",
            "or",
            "not",
            "is",
            "in",
            "between",
            "like",
            "exists",
            "primary",
            "key",
            "foreign",
            "references",
            "unique",
            "default",
            "constraint",
            "check",
            "begin",
            "commit",
            "rollback",
            "transaction",
            "if",
            "then",
            "else",
            "end",
            "when",
            "case",
            "desc",
            "asc",
            "with",
            "returning",
            "over",
            "partition",
            "window",
            "using",
            "natural",
            "except",
            "intersect",
            "replace",
            "trigger",
            "procedure",
            "function",
            "declare",
            "cursor",
            "fetch",
            "loop",
            "while",
            "grant",
            "revoke",
            "schema",
            "database",
        ],
        SyntaxKind::SqlKeyword,
        true,
    );
    b.keywords(
        &[
            "count",
            "sum",
            "avg",
            "min",
            "max",
            "coalesce",
            "nullif",
            "now",
            "current_date",
            "current_time",
            "current_timestamp",
            "length",
            "lower",
            "upper",
            "trim",
            "substr",
            "substring",
            "round",
            "abs",
            "cast",
            "convert",
            "concat",
            "replace",
            "position",
            "extract",
            "date_trunc",
            "row_number",
            "rank",
            "dense_rank",
            "lead",
            "lag",
            "first_value",
            "last_value",
        ],
        SyntaxKind::SqlFunction,
        true,
    );
    b.keywords(
        &[
            "int",
            "integer",
            "bigint",
            "smallint",
            "tinyint",
            "decimal",
            "numeric",
            "float",
            "real",
            "double",
            "precision",
            "char",
            "varchar",
            "nvarchar",
            "text",
            "date",
            "time",
            "timestamp",
            "datetime",
            "boolean",
            "bool",
            "blob",
            "clob",
            "uuid",
            "json",
            "jsonb",
            "serial",
            "bigserial",
            "bytea",
        ],
        SyntaxKind::BuiltinType,
        true,
    );
    b.capture_rule(
        r"(?i:\b([a-z_][a-z0-9_]*))([ \t]*)(\()",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::SqlFunction), (3, SyntaxKind::Punctuation)],
    );
    generic_identifier(&mut b, SyntaxKind::Variable);
    b.match_rule(
        r"(?:<>|!=|<=|>=|\|\||::|->>|->|[+\-*/%=<>!~&|^])",
        SyntaxKind::Operator,
    );
    common_punctuation(&mut b);
    b
}

fn css() -> GrammarBuilder {
    let mut b = GrammarBuilder::new();
    block_comment(&mut b, r"/\*", false);
    quoted(&mut b, r#"""#, r#"""#, SyntaxKind::String, false, true);
    quoted(&mut b, "'", "'", SyntaxKind::String, false, true);
    add_numbers_css(&mut b);

    b.match_rule(r"@[A-Za-z-]+", SyntaxKind::CssAtRule);
    b.capture_rule(
        r"^[ \t]*([^@{};/\n][^{};/\n]*?)([ \t]*)(\{)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::CssSelector), (3, SyntaxKind::Punctuation)],
    );
    b.match_rule(r"#[0-9A-Fa-f]{3,8}\b", SyntaxKind::CssValue);
    b.match_rule(r"#[A-Za-z_-][A-Za-z0-9_-]*", SyntaxKind::CssSelector);
    b.match_rule(r"\.[A-Za-z_-][A-Za-z0-9_-]*", SyntaxKind::CssSelector);
    b.match_rule(r"--[A-Za-z0-9_-]+", SyntaxKind::CssProperty);
    b.capture_rule(
        r"([A-Za-z-][A-Za-z0-9-]*)([ \t]*)(:)",
        SyntaxKind::Plain,
        &[(1, SyntaxKind::CssProperty), (3, SyntaxKind::Punctuation)],
    );
    b.keywords(
        &[
            "none",
            "auto",
            "inherit",
            "initial",
            "unset",
            "revert",
            "block",
            "flex",
            "grid",
            "inline",
            "inline-block",
            "contents",
            "table",
            "relative",
            "absolute",
            "fixed",
            "sticky",
            "static",
            "center",
            "left",
            "right",
            "top",
            "bottom",
            "bold",
            "italic",
            "normal",
            "transparent",
            "currentColor",
            "solid",
            "dashed",
            "dotted",
            "double",
            "hidden",
            "visible",
            "scroll",
            "nowrap",
            "wrap",
            "pointer",
            "default",
            "uppercase",
            "lowercase",
            "capitalize",
            "sans-serif",
            "serif",
            "monospace",
            "cover",
            "contain",
            "repeat",
            "no-repeat",
            "border-box",
            "content-box",
            "row",
            "column",
            "start",
            "end",
            "space-between",
            "space-around",
            "space-evenly",
            "stretch",
            "baseline",
        ],
        SyntaxKind::CssValue,
        false,
    );
    function_call_rules(&mut b, false);
    b.match_rule(r"[A-Za-z_-][A-Za-z0-9_-]*", SyntaxKind::CssValue);
    b.match_rule(r"[>+~=*]", SyntaxKind::Operator);
    b.match_rule(r"[{}\[\]();,]", SyntaxKind::Punctuation);
    b
}

fn add_numbers_css(b: &mut GrammarBuilder) {
    b.capture_rule(
        r"(?i)(\b\d+(?:\.\d+)?)([a-z%]+)?\b",
        SyntaxKind::Number,
        &[(2, SyntaxKind::CssUnit)],
    );
    b.include(&number_rules());
}
