//! Stable, UI-independent Markdown model.
//!
//! The model is produced by [`super::parse`] and consumed by WYSIWYG layout and
//! document statistics.
//! Every block and inline run keeps its UTF-8 byte range in the source text so
//! later milestones (outline navigation, scroll sync) can reuse it. Ranges are
//! always on character boundaries.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

/// A parsed Markdown document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownDoc {
    pub blocks: Vec<Block>,
    pub source_len: usize,
    /// Leading YAML front-matter byte range, computed once by [`super::parse`].
    ///
    /// The parser keeps metadata blocks disabled, so this range is only a
    /// scan result that lets the outline, word statistics and Wysiwyg layout
    /// agree on which bytes are document metadata. It is never a block.
    pub(crate) front_matter: Option<Range<usize>>,
}

/// Block-level rendering model. Nested containers keep their children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<StyledRun>,
        range: Range<usize>,
    },
    Paragraph {
        runs: Vec<StyledRun>,
        range: Range<usize>,
    },
    CodeBlock {
        language: Option<String>,
        text: String,
        range: Range<usize>,
    },
    BlockQuote {
        blocks: Vec<Block>,
        range: Range<usize>,
    },
    List {
        ordered: bool,
        start: u64,
        tight: bool,
        items: Vec<ListItem>,
        range: Range<usize>,
    },
    Table {
        alignments: Vec<TableAlignment>,
        header: Vec<TableCell>,
        rows: Vec<Vec<TableCell>>,
        range: Range<usize>,
    },
    Rule {
        range: Range<usize>,
    },
    RawHtml {
        text: String,
        range: Range<usize>,
    },
    /// Stand-alone image paragraph.
    ///
    /// `destination` is the CommonMark-decoded destination and `title` the
    /// decoded title. `raw_destination` keeps the original source spelling
    /// when it differs (notably Windows backslash paths such as
    /// `C:\tmp\.hidden\a.png`, where CommonMark would otherwise eat the
    /// backslash before `.`). The model never touches the filesystem; the app
    /// layer decides whether a destination is a safe local image.
    Image {
        alt: String,
        destination: String,
        title: Option<String>,
        raw_destination: Option<String>,
        range: Range<usize>,
    },
}

/// One table cell with its padded source range.
///
/// `range` spans the cell content between the surrounding pipes, including the
/// GFM padding spaces. The WYSIWYG table renderer trims those spaces for
/// display; table editing uses the padded range to insert cells without
/// reformatting untouched columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCell {
    pub runs: Vec<StyledRun>,
    pub range: Range<usize>,
}

/// One list item. `task` is `Some` only for task-list items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
    pub range: Range<usize>,
}

/// Table column alignment from the delimiter row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAlignment {
    None,
    Left,
    Center,
    Right,
}

/// Pure metadata for one Markdown image (`![alt](destination "title")`).
///
/// The model never resolves or loads the destination. `raw_destination` keeps
/// the original source spelling when CommonMark decoding changed it, so the
/// app layer can retry Windows backslash drive paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub alt: String,
    pub destination: String,
    pub title: Option<String>,
    pub raw_destination: Option<String>,
}

/// Where a Markdown link destination can be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// `http`, `https` and `mailto`; handed to the system opener after
    /// confirmation.
    External,
    /// Local path; resolved by the app layer against the document directory.
    Local,
}

/// A classified Markdown link destination.
///
/// The core model never resolves local paths or touches the filesystem. It only
/// records enough information for the app layer to choose between the external
/// opener and an in-app Markdown tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    /// Destination exactly as the parser decoded it.
    pub destination: Arc<str>,
    pub kind: LinkKind,
}

impl LinkTarget {
    pub fn external(destination: &str) -> Self {
        Self {
            destination: Arc::from(destination),
            kind: LinkKind::External,
        }
    }

    pub fn local(destination: &str) -> Self {
        Self {
            destination: Arc::from(destination),
            kind: LinkKind::Local,
        }
    }
}

/// A flattened inline run with the styles that apply to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    /// Classified destination of an openable link.
    ///
    /// Local targets are resolved by the app layer; rejected destinations keep
    /// `None` while [`Self::link_syntax`] stays true.
    pub link: Option<Arc<LinkTarget>>,
    /// Whether this run belongs to Markdown link syntax, even when [`Self::link`]
    /// is `None` because the destination was rejected (unsafe scheme or
    /// anchor-only link).
    ///
    /// Wysiwyg uses this to show the complete `[text](url)` source without
    /// treating an unsafe destination as a clickable link.
    pub link_syntax: bool,
    /// Image metadata when this run is an inline `![alt](url)` placeholder.
    /// Standalone image blocks are stored as [`Block::Image`]; inline images
    /// keep one run whose range covers the whole image syntax.
    pub image: Option<Arc<ImageInfo>>,
    pub range: Range<usize>,
}

impl Block {
    /// Source byte range of this block.
    pub fn range(&self) -> Range<usize> {
        match self {
            Block::Heading { range, .. }
            | Block::Paragraph { range, .. }
            | Block::CodeBlock { range, .. }
            | Block::BlockQuote { range, .. }
            | Block::List { range, .. }
            | Block::Table { range, .. }
            | Block::Rule { range }
            | Block::RawHtml { range, .. }
            | Block::Image { range, .. } => range.clone(),
        }
    }

    /// Short kind label used by snapshots and diagnostics.
    pub fn kind(&self) -> &'static str {
        match self {
            Block::Heading { .. } => "heading",
            Block::Paragraph { .. } => "paragraph",
            Block::CodeBlock { .. } => "code-block",
            Block::BlockQuote { .. } => "block-quote",
            Block::List { .. } => "list",
            Block::Table { .. } => "table",
            Block::Rule { .. } => "rule",
            Block::RawHtml { .. } => "raw-html",
            Block::Image { .. } => "image",
        }
    }
}

impl MarkdownDoc {
    /// Leading YAML front-matter byte range.
    ///
    /// `Some` only when the source starts with a complete, column-zero
    /// `---` … `---`/`...` block. See [`super::front_matter_range`].
    pub fn front_matter(&self) -> Option<Range<usize>> {
        self.front_matter.clone()
    }

    /// First byte that is not part of leading front matter.
    ///
    /// Blocks that start before this offset are metadata; the outline and word
    /// statistics skip them even though the Markdown parser sees ordinary
    /// paragraphs and headings inside the block.
    pub fn body_start(&self) -> usize {
        self.front_matter.as_ref().map_or(0, |range| range.end)
    }

    /// Number of blocks including nested blocks.
    pub fn block_count(&self) -> usize {
        fn count(blocks: &[Block]) -> usize {
            blocks
                .iter()
                .map(|block| {
                    1 + match block {
                        Block::BlockQuote { blocks, .. } => count(blocks),
                        Block::List { items, .. } => {
                            items.iter().map(|item| count(&item.blocks)).sum::<usize>()
                        }
                        _ => 0,
                    }
                })
                .sum()
        }
        count(&self.blocks)
    }

    /// Deterministic, human-readable debug output used by snapshot tests.
    pub fn debug_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "source_len={}", self.source_len);
        for block in &self.blocks {
            write_block(&mut out, block, 0);
        }
        out
    }
}

fn write_block(out: &mut String, block: &Block, depth: usize) {
    let indent = "  ".repeat(depth);
    let _ = writeln!(
        out,
        "{indent}{} range={}..{}",
        block.kind(),
        block.range().start,
        block.range().end
    );
    match block {
        Block::Heading { level, runs, .. } => {
            let _ = writeln!(out, "{indent}  level={level}");
            write_runs(out, runs, depth + 1);
        }
        Block::Paragraph { runs, .. } => write_runs(out, runs, depth + 1),
        Block::CodeBlock { language, text, .. } => {
            let _ = writeln!(
                out,
                "{indent}  language={}",
                language.as_deref().unwrap_or("-")
            );
            let _ = writeln!(out, "{indent}  text={text:?}");
        }
        Block::BlockQuote { blocks, .. } => {
            for child in blocks {
                write_block(out, child, depth + 1);
            }
        }
        Block::List {
            ordered,
            start,
            tight,
            items,
            ..
        } => {
            let _ = writeln!(
                out,
                "{indent}  ordered={ordered} start={start} tight={tight}"
            );
            for (index, item) in items.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "{indent}  item[{index}] task={:?} range={}..{}",
                    item.task, item.range.start, item.range.end
                );
                for child in &item.blocks {
                    write_block(out, child, depth + 2);
                }
            }
        }
        Block::Table {
            alignments,
            header,
            rows,
            ..
        } => {
            let _ = writeln!(out, "{indent}  alignments={alignments:?}");
            let _ = writeln!(out, "{indent}  header:");
            write_cells(out, header, depth + 2);
            let _ = writeln!(out, "{indent}  rows:");
            for (index, row) in rows.iter().enumerate() {
                let _ = writeln!(out, "{indent}    row[{index}]:");
                write_cells(out, row, depth + 3);
            }
        }
        Block::Rule { .. } => {}
        Block::RawHtml { text, .. } => {
            let _ = writeln!(out, "{indent}  text={text:?}");
        }
        Block::Image {
            alt,
            destination,
            title,
            raw_destination,
            ..
        } => {
            let _ = writeln!(out, "{indent}  alt={alt:?}");
            let _ = writeln!(out, "{indent}  destination={destination:?}");
            let _ = writeln!(out, "{indent}  title={}", title.as_deref().unwrap_or("-"));
            if let Some(raw) = raw_destination {
                let _ = writeln!(out, "{indent}  raw_destination={raw:?}");
            }
        }
    }
}

fn write_cells(out: &mut String, cells: &[TableCell], depth: usize) {
    let indent = "  ".repeat(depth);
    for (index, cell) in cells.iter().enumerate() {
        let _ = writeln!(out, "{indent}cell[{index}]");
        write_runs(out, &cell.runs, depth + 1);
    }
}

fn write_runs(out: &mut String, runs: &[StyledRun], depth: usize) {
    let indent = "  ".repeat(depth);
    for run in runs {
        let _ = writeln!(
            out,
            "{indent}run text={:?} bold={} italic={} strike={} code={} link={} range={}..{}",
            run.text,
            run.bold,
            run.italic,
            run.strikethrough,
            run.code,
            run.link
                .as_ref()
                .map(|link| link.destination.as_ref())
                .unwrap_or("-"),
            run.range.start,
            run.range.end
        );
    }
}

/// Concatenate the plain text of inline runs.
pub fn plain_text(runs: &[StyledRun]) -> String {
    let mut text = String::new();
    for run in runs {
        text.push_str(&run.text);
    }
    text
}

/// Convert runs to the CommonMark subset accepted by Slint's `StyledText`.
///
/// This is the single reconstruction implementation used by WYSIWYG/statistics.
/// Literal text is escaped so user content can never inject markup or HTML.
pub fn styled_markdown(runs: &[StyledRun]) -> String {
    let mut out = String::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let link_open = run.link.as_ref().map(|_| '[');
        if let Some(ch) = link_open {
            out.push(ch);
        }
        if run.strikethrough {
            out.push_str("~~");
        }
        if run.bold && run.italic {
            out.push_str("***");
        } else if run.bold {
            out.push_str("**");
        } else if run.italic {
            out.push('*');
        }

        if run.code {
            out.push_str(&code_span(&run.text));
        } else {
            out.push_str(&escape_markdown_text(&run.text));
        }

        if run.bold && run.italic {
            out.push_str("***");
        } else if run.bold {
            out.push_str("**");
        } else if run.italic {
            out.push('*');
        }
        if run.strikethrough {
            out.push_str("~~");
        }
        if let Some(link) = &run.link {
            out.push_str("](");
            out.push_str(&escape_link_destination(link.destination.as_ref()));
            out.push(')');
        }
    }
    out
}

const ASCII_PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

fn escape_markdown_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii() && ASCII_PUNCTUATION.contains(ch) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn escape_link_destination(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len());
    for (index, ch) in url.char_indices() {
        match ch {
            // Keep already percent-encoded bytes (`%20`, `%23`, ...) intact;
            // only a bare or invalid `%` needs escaping. Otherwise copying an
            // encoded local path would turn `%20` into `%2520`.
            '%' if url
                .get(index + 1..index + 3)
                .is_some_and(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit())) =>
            {
                escaped.push('%');
            }
            '%' => escaped.push_str("%25"),
            ' ' => escaped.push_str("%20"),
            '(' => escaped.push_str("%28"),
            ')' => escaped.push_str("%29"),
            '<' => escaped.push_str("%3C"),
            '>' => escaped.push_str("%3E"),
            '"' => escaped.push_str("%22"),
            '\'' => escaped.push_str("%27"),
            '\\' => escaped.push_str("%5C"),
            ch if ch.is_control() => escaped.push_str("%00"),
            ch => escaped.push(ch),
        }
    }
    escaped
}

fn code_span(text: &str) -> String {
    let longest = text.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty());
    if pad {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

/// Split a URI scheme from its remainder, treating Windows drive paths as
/// local paths instead of one-letter schemes.
fn uri_scheme(value: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = value.split_once(':')?;
    if scheme.is_empty() {
        return None;
    }
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic()
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }
    if scheme.len() == 1 && (rest.starts_with('/') || rest.starts_with('\\')) {
        return None;
    }
    Some((scheme, rest))
}

/// Whether `value` starts with a URI scheme.
///
/// Windows drive paths such as `C:/notes/a.md` return `false`; the shared
/// path-safety checks use this to reject `file:`/`data:` after percent decoding.
pub fn has_uri_scheme(value: &str) -> bool {
    uri_scheme(value).is_some()
}

/// Classify a Markdown link destination without touching the filesystem.
///
/// * `http`/`https`/`mailto` become [`LinkKind::External`].
/// * Other destinations without a URI scheme become [`LinkKind::Local`]. The app
///   layer still validates the path and only opens Markdown files.
/// * Anchor-only links (`#heading`, P2), protocol-relative/UNC paths, unsafe
///   schemes and empty destinations are rejected with `None`.
///
/// A single drive letter followed by a separator (`C:/notes/a.md`) is a local
/// path, not a scheme.
pub fn classify_link(url: &str) -> Option<LinkTarget> {
    let url = url.trim();
    if url.is_empty() || url.chars().any(char::is_control) {
        return None;
    }
    if url.starts_with('#') || url.starts_with("//") || url.starts_with(r"\\") {
        return None;
    }
    let Some((scheme, rest)) = uri_scheme(url) else {
        return Some(LinkTarget::local(url));
    };
    let allowed = if matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        let rest = rest.trim();
        let host = rest.strip_prefix("//")?.trim();
        !host.is_empty() && !host.starts_with('/')
    } else if scheme.eq_ignore_ascii_case("mailto") {
        !rest.trim().is_empty()
    } else {
        false
    };
    allowed.then(|| LinkTarget::external(url))
}

/// Whether a link may be opened by the system opener.
///
/// Only `http`, `https` and `mailto` are allowed. Local paths are classified by
/// [`classify_link`] and resolved by `app::link_service` instead.
pub fn is_allowed_link(url: &str) -> bool {
    classify_link(url).is_some_and(|target| target.kind == LinkKind::External)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, link: Option<&str>) -> StyledRun {
        StyledRun {
            text: text.to_owned(),
            bold: false,
            italic: false,
            strikethrough: false,
            code: false,
            link: link.map(|url| Arc::new(LinkTarget::external(url))),
            link_syntax: link.is_some(),
            image: None,
            range: 0..text.len(),
        }
    }

    #[test]
    fn plain_text_concatenates_runs() {
        assert_eq!(plain_text(&[run("a", None), run("中", None)]), "a中");
    }

    #[test]
    fn styled_markdown_escapes_literal_markup() {
        let text = run("**not bold** <script> & [x](javascript:1)", None);
        let markdown = styled_markdown(&[text]);
        assert!(!markdown.contains("<script>"));
        assert!(!markdown.contains("**not bold**"));
        assert!(markdown.contains("\\*\\*not bold\\*\\*"));
    }

    #[test]
    fn styled_markdown_wraps_styles_and_links() {
        let mut bold = run("bold", Some("https://example.com/a(b)"));
        bold.bold = true;
        let markdown = styled_markdown(&[bold]);
        assert_eq!(markdown, "[**bold**](https://example.com/a%28b%29)");
    }

    #[test]
    fn styled_markdown_preserves_existing_percent_escapes() {
        let local = run("本地", Some("notes/a%20b.md"));
        assert_eq!(styled_markdown(&[local]), "[本地](notes/a%20b.md)");
        let literal = run("percent", Some("notes/100%.md"));
        assert_eq!(styled_markdown(&[literal]), "[percent](notes/100%25.md)");
    }

    #[test]
    fn code_span_picks_a_longer_fence() {
        let mut code = run("a ` b `` c", None);
        code.code = true;
        let markdown = styled_markdown(&[code]);
        assert!(markdown.starts_with("```"));
        assert!(markdown.ends_with("```"));
    }

    #[test]
    fn link_whitelist_accepts_only_safe_schemes() {
        assert!(is_allowed_link("https://example.com"));
        assert!(is_allowed_link("HTTP://example.com"));
        assert!(is_allowed_link("mailto:a@example.com"));
        assert!(!is_allowed_link("javascript:alert(1)"));
        assert!(!is_allowed_link("file:///C:/x"));
        assert!(!is_allowed_link("data:text/html,x"));
        assert!(!is_allowed_link("docs/local.md"));
        assert!(!is_allowed_link("https://"));
        assert!(!is_allowed_link(""));
        assert!(!is_allowed_link("https://example.com/\u{0}"));
    }

    #[test]
    fn link_classification_separates_external_local_and_unsafe() {
        for url in [
            "https://example.com/a",
            "HTTP://example.com",
            "mailto:a@example.com",
        ] {
            let target = classify_link(url).expect(url);
            assert_eq!(target.kind, LinkKind::External, "{url}");
            assert_eq!(target.destination.as_ref(), url);
        }
        for url in [
            "docs/a.md",
            "./a.md",
            "../notes/a.md",
            "/abs/a.md",
            "C:/notes/a.md",
            r"C:\notes\a.md",
            "a.md#heading",
        ] {
            let target = classify_link(url).expect(url);
            assert_eq!(target.kind, LinkKind::Local, "{url}");
            assert_eq!(target.destination.as_ref(), url);
        }
        for url in [
            "javascript:alert(1)",
            "file:///C:/x",
            "data:text/html,x",
            "#heading",
            "//server/share",
            r"\\server\share",
            "https://",
            "mailto:",
            "",
            "\u{0}",
        ] {
            assert!(classify_link(url).is_none(), "{url}");
        }
    }
}
