//! M2 spike: Markdown preview candidate B (custom block layout + inline `StyledText`).
//!
//! Slint 1.18.1's built-in `StyledText` handles CommonMark *inline* styles and
//! lists, but reports headings, tables, block quotes, code blocks, rules and
//! images as unsupported. This spike therefore parses Markdown with
//! `pulldown-cmark` into a flat block model and renders:
//!
//! - headings, rules, code blocks, tables, quotes and image placeholders with
//!   native Slint elements;
//! - paragraphs, list items and quotes with `StyledText` for bold / italic /
//!   strikethrough / inline code / links.
//!
//! It does not open links, execute raw HTML or load remote images.

use std::path::{Path, PathBuf};
use std::time::Instant;

use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

slint::slint! {
    import { Button, ScrollView } from "std-widgets.slint";

    export struct PreviewCell {
        text: string,
        align: string,
    }

    export struct PreviewBlock {
        kind: string,
        level: int,
        indent: length,
        size: length,
        marker: string,
        text: string,
        styled: styled-text,
        cells: [PreviewCell],
    }

    export component MarkdownPreviewSpike inherits Window {
        title: "ChainNote M2 spike: Markdown preview";
        preferred-width: 1000px;
        preferred-height: root.window-height;
        in-out property <length> window-height: 820px;
        in-out property <[PreviewBlock]> blocks;
        in-out property <string> status-line;
        in property <string> security-note: "raw HTML shown as text · no remote images · links are not opened";
        callback load-fixture();
        callback load-large();
        callback open-link(string);

        VerticalLayout {
            padding: 12px;
            spacing: 8px;

            HorizontalLayout {
                spacing: 8px;
                alignment: start;
                Button {
                    text: "kitchen-sink.md";
                    clicked => { root.load-fixture(); }
                }
                Button {
                    text: "1 MB stress";
                    clicked => { root.load-large(); }
                }
                Text {
                    text: root.status-line;
                    vertical-alignment: center;
                    font-size: 12px;
                    color: #24292f;
                    horizontal-stretch: 1;
                }
            }

            Text {
                text: root.security-note;
                font-size: 11px;
                color: #57606a;
            }

            Rectangle {
                background: #ffffff;
                border-radius: 4px;
                border-width: 1px;
                border-color: #d0d7de;
                vertical-stretch: 1;

                ScrollView {
                    content-width: self.visible-width;
                    VerticalLayout {
                        padding: 18px;
                        spacing: 12px;

                        for block in root.blocks: VerticalLayout {
                            spacing: 0;
                            if (block.kind == "heading"): Text {
                                text: block.text;
                                font-size: block.size;
                                font-weight: 700;
                                color: #24292f;
                                wrap: TextWrap.word-wrap;
                            }
                            if (block.kind == "paragraph"): StyledText {
                                text: block.styled;
                                default-font-size: 15px;
                                default-color: #24292f;
                                link-color: #0969da;
                                link-clicked(link) => { root.open-link(link); }
                            }
                            if (block.kind == "list-item" || block.kind == "quote-list"): HorizontalLayout {
                                padding-left: block.indent;
                                spacing: 6px;
                                Text {
                                    text: block.marker;
                                    min-width: 26px;
                                    font-size: 15px;
                                    color: #57606a;
                                }
                                StyledText {
                                    text: block.styled;
                                    horizontal-stretch: 1;
                                    default-font-size: 15px;
                                    default-color: #24292f;
                                    link-color: #0969da;
                                    link-clicked(link) => { root.open-link(link); }
                                }
                            }
                            if (block.kind == "quote"): HorizontalLayout {
                                spacing: 8px;
                                Rectangle {
                                    width: 3px;
                                    background: #d0d7de;
                                }
                                StyledText {
                                    text: block.styled;
                                    horizontal-stretch: 1;
                                    default-font-size: 15px;
                                    default-color: #57606a;
                                    link-color: #0969da;
                                    link-clicked(link) => { root.open-link(link); }
                                }
                            }
                            if (block.kind == "code"): Rectangle {
                                background: #f6f8fa;
                                border-radius: 4px;
                                VerticalLayout {
                                    padding: 10px;
                                    Text {
                                        text: block.text;
                                        font-family: "Cascadia Mono";
                                        font-size: 13px;
                                        color: #24292f;
                                        wrap: TextWrap.word-wrap;
                                    }
                                }
                            }
                            if (block.kind == "rule"): Rectangle {
                                height: 1px;
                                background: #d0d7de;
                            }
                            if (block.kind == "html"): Rectangle {
                                background: #fff8c5;
                                border-radius: 4px;
                                VerticalLayout {
                                    padding: 8px;
                                    Text {
                                        text: "原始 HTML（仅文本）: " + block.text;
                                        font-family: "Cascadia Mono";
                                        font-size: 12px;
                                        color: #24292f;
                                        wrap: TextWrap.word-wrap;
                                    }
                                }
                            }
                            if (block.kind == "image"): Rectangle {
                                height: 72px;
                                background: #f6f8fa;
                                border-radius: 4px;
                                Text {
                                    text: "图片占位（不加载远程资源）: " + block.text;
                                    font-size: 13px;
                                    color: #57606a;
                                    horizontal-alignment: center;
                                    vertical-alignment: center;
                                }
                            }
                            if (block.kind == "table-header" || block.kind == "table-row"): Rectangle {
                                background: block.kind == "table-header" ? #f6f8fa : transparent;
                                HorizontalLayout {
                                    for cell in block.cells: Text {
                                        text: cell.text;
                                        min-width: 100px;
                                        horizontal-stretch: 1;
                                        font-size: 14px;
                                        font-weight: block.kind == "table-header" ? 700 : 400;
                                        color: #24292f;
                                        horizontal-alignment: cell.align == "center" ? center : (cell.align == "right" ? right : left);
                                        wrap: TextWrap.word-wrap;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

const LARGE_TARGET_BYTES: usize = 1_048_576;

struct CellData {
    text: String,
    align: &'static str,
}

struct BlockData {
    kind: &'static str,
    level: i32,
    marker: String,
    text: String,
    styled_source: String,
    cells: Vec<CellData>,
}

struct CellBuild {
    inline: String,
    plain: String,
    column: usize,
}

struct Builder {
    blocks: Vec<BlockData>,
    inline: String,
    plain: String,
    heading: Option<i32>,
    quote_depth: usize,
    list_stack: Vec<Option<u64>>,
    in_item: bool,
    item_marker: String,
    item_level: usize,
    task: Option<bool>,
    in_code: bool,
    code: String,
    in_table: bool,
    header_row: bool,
    table_aligns: Vec<Alignment>,
    cells: Vec<CellData>,
    cell: Option<CellBuild>,
    column: usize,
    link_stack: Vec<String>,
    warnings: usize,
}

impl Builder {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            inline: String::new(),
            plain: String::new(),
            heading: None,
            quote_depth: 0,
            list_stack: Vec::new(),
            in_item: false,
            item_marker: String::new(),
            item_level: 0,
            task: None,
            in_code: false,
            code: String::new(),
            in_table: false,
            header_row: false,
            table_aligns: Vec::new(),
            cells: Vec::new(),
            cell: None,
            column: 0,
            link_stack: Vec::new(),
            warnings: 0,
        }
    }

    fn inline_buffer(&mut self) -> &mut String {
        match self.cell.as_mut() {
            Some(cell) => &mut cell.inline,
            None => &mut self.inline,
        }
    }

    fn plain_buffer(&mut self) -> &mut String {
        match self.cell.as_mut() {
            Some(cell) => &mut cell.plain,
            None => &mut self.plain,
        }
    }

    fn push_marker(&mut self, marker: &str) {
        self.inline_buffer().push_str(marker);
    }

    fn push_text(&mut self, text: &str) {
        let escaped = escape_inline(text);
        self.inline_buffer().push_str(&escaped);
        self.plain_buffer().push_str(text);
    }

    fn push_code(&mut self, text: &str) {
        self.push_marker("`");
        self.inline_buffer().push_str(text);
        self.push_marker("`");
        self.plain_buffer().push_str(text);
    }

    fn push_break(&mut self, hard: bool) {
        if hard {
            self.push_marker("  \n");
            self.plain_buffer().push('\n');
        } else {
            self.push_marker(" ");
            self.plain_buffer().push(' ');
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {
                if !self.in_table && !self.in_item && !self.in_code && self.heading.is_none() {
                    self.inline.clear();
                    self.plain.clear();
                }
            }
            Tag::Heading { level, .. } => {
                self.heading = Some(heading_level(level));
                self.inline.clear();
                self.plain.clear();
            }
            Tag::BlockQuote(_) => self.quote_depth += 1,
            Tag::CodeBlock(_) => {
                self.in_code = true;
                self.code.clear();
            }
            Tag::List(start) => {
                // A nested list starts while the parent item text is still buffered.
                // Flush the parent text before entering the nested list.
                if self.in_item && !self.inline.trim().is_empty() {
                    let marker = std::mem::take(&mut self.item_marker);
                    self.flush_inline("list-item", marker);
                }
                self.list_stack.push(start);
            }
            Tag::Item => {
                self.in_item = true;
                self.inline.clear();
                self.plain.clear();
                self.task = None;
                self.item_level = self.list_stack.len().saturating_sub(1);
                self.item_marker = next_list_marker(self.list_stack.last_mut());
            }
            Tag::Table(aligns) => {
                self.in_table = true;
                self.table_aligns = aligns;
            }
            Tag::TableHead => {
                self.header_row = true;
                self.cells.clear();
                self.column = 0;
            }
            Tag::TableRow => {
                if !self.header_row {
                    self.cells.clear();
                    self.column = 0;
                }
            }
            Tag::TableCell => {
                self.cell = Some(CellBuild {
                    inline: String::new(),
                    plain: String::new(),
                    column: self.column,
                });
                self.column += 1;
            }
            Tag::Emphasis => self.push_marker("*"),
            Tag::Strong => self.push_marker("**"),
            Tag::Strikethrough => self.push_marker("~~"),
            Tag::Link { dest_url, .. } => {
                self.link_stack.push(dest_url.to_string());
                self.push_marker("[");
            }
            Tag::Image { .. } => {
                self.push_marker("[图片: ");
                self.plain_buffer().push_str("[图片: ");
            }
            Tag::HtmlBlock => {}
            _ => {}
        }
    }

    fn end(&mut self, end: TagEnd) {
        match end {
            TagEnd::Paragraph => {
                if self.in_code {
                    return;
                }
                if self.in_item || self.in_table || self.heading.is_some() {
                    if !self.in_table {
                        self.push_marker(" ");
                        self.plain_buffer().push(' ');
                    }
                } else {
                    self.flush_inline("paragraph", String::new());
                }
            }
            TagEnd::Heading(_) => {
                if let Some(level) = self.heading.take() {
                    self.flush_heading(level);
                }
            }
            TagEnd::BlockQuote(_) => {
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                self.in_code = false;
                let text = std::mem::take(&mut self.code);
                self.blocks.push(BlockData {
                    kind: "code",
                    level: 0,
                    marker: String::new(),
                    text: text.trim_end_matches('\n').to_string(),
                    styled_source: String::new(),
                    cells: Vec::new(),
                });
            }
            TagEnd::List(_) => {
                self.list_stack.pop();
            }
            TagEnd::Item => {
                self.in_item = false;
                let marker = if let Some(checked) = self.task.take() {
                    format!("{} ", if checked { "☑" } else { "☐" })
                } else {
                    std::mem::take(&mut self.item_marker)
                };
                if !self.inline.trim().is_empty() {
                    self.flush_inline("list-item", marker);
                } else {
                    self.inline.clear();
                    self.plain.clear();
                }
            }
            TagEnd::TableHead => {
                self.header_row = false;
                self.push_table_row("table-header");
            }
            TagEnd::TableRow => self.push_table_row("table-row"),
            TagEnd::TableCell => {
                if let Some(cell) = self.cell.take() {
                    let align = self.align_for(cell.column);
                    self.cells.push(CellData {
                        text: cell.plain,
                        align,
                    });
                }
            }
            TagEnd::Table => self.in_table = false,
            TagEnd::Link => {
                let url = self.link_stack.pop().unwrap_or_default();
                self.push_marker(&format!("]({url})"));
            }
            TagEnd::Image => {
                self.push_marker("]");
                self.plain_buffer().push(']');
            }
            TagEnd::Emphasis => self.push_marker("*"),
            TagEnd::Strong => self.push_marker("**"),
            TagEnd::Strikethrough => self.push_marker("~~"),
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        if self.in_code {
            self.code.push_str(text);
        } else {
            self.push_text(text);
        }
    }

    fn code(&mut self, text: &str) {
        if self.in_code {
            self.code.push_str(text);
        } else {
            self.push_code(text);
        }
    }

    fn task_marker(&mut self, checked: bool) {
        self.task = Some(checked);
    }

    fn rule(&mut self) {
        self.blocks.push(BlockData {
            kind: "rule",
            level: 0,
            marker: String::new(),
            text: String::new(),
            styled_source: String::new(),
            cells: Vec::new(),
        });
    }

    fn html_block(&mut self, text: &str) {
        self.blocks.push(BlockData {
            kind: "html",
            level: 0,
            marker: String::new(),
            text: text.trim().to_string(),
            styled_source: String::new(),
            cells: Vec::new(),
        });
    }

    fn align_for(&self, column: usize) -> &'static str {
        match self.table_aligns.get(column) {
            Some(Alignment::Center) => "center",
            Some(Alignment::Right) => "right",
            _ => "left",
        }
    }

    fn push_table_row(&mut self, kind: &'static str) {
        if self.cells.is_empty() {
            return;
        }
        self.blocks.push(BlockData {
            kind,
            level: 0,
            marker: String::new(),
            text: String::new(),
            styled_source: String::new(),
            cells: std::mem::take(&mut self.cells),
        });
        self.column = 0;
    }

    fn flush_heading(&mut self, level: i32) {
        let styled_source = std::mem::take(&mut self.inline).trim_end().to_string();
        let text = std::mem::take(&mut self.plain).trim_end().to_string();
        if text.is_empty() {
            return;
        }
        self.blocks.push(BlockData {
            kind: "heading",
            level,
            marker: String::new(),
            text,
            styled_source,
            cells: Vec::new(),
        });
    }

    fn flush_inline(&mut self, kind: &'static str, marker: String) {
        let styled_source = std::mem::take(&mut self.inline).trim_end().to_string();
        let text = std::mem::take(&mut self.plain).trim_end().to_string();
        if styled_source.is_empty() && text.is_empty() {
            return;
        }
        let image_alt = if kind == "paragraph" {
            text.strip_prefix("[图片: ")
                .and_then(|rest| rest.strip_suffix(']'))
        } else {
            None
        };
        if let Some(alt) = image_alt {
            self.blocks.push(BlockData {
                kind: "image",
                level: 0,
                marker: String::new(),
                text: alt.to_string(),
                styled_source: String::new(),
                cells: Vec::new(),
            });
            return;
        }
        let kind = if self.quote_depth > 0 { "quote" } else { kind };
        let level = if kind == "list-item" {
            self.item_level as i32
        } else {
            0
        };
        self.blocks.push(BlockData {
            kind,
            level,
            marker,
            text,
            styled_source,
            cells: Vec::new(),
        });
    }

    fn finish(&mut self) {
        if !self.inline.trim().is_empty() {
            self.flush_inline("paragraph", String::new());
        }
    }
}

/// Escapes literal text so that it survives a round-trip through the
/// `StyledText` Markdown parser.
fn escape_inline(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\\' | '*' | '_' | '[' | ']' | '`' | '~' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn heading_level(level: HeadingLevel) -> i32 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn heading_size(level: i32) -> f32 {
    match level {
        1 => 30.0,
        2 => 24.0,
        3 => 20.0,
        4 => 17.0,
        _ => 15.0,
    }
}

fn next_list_marker(stack: Option<&mut Option<u64>>) -> String {
    match stack {
        Some(Some(counter)) => {
            let number = *counter;
            *counter += 1;
            format!("{number}. ")
        }
        _ => "• ".to_string(),
    }
}

impl BlockData {
    fn into_ui(self, warnings: &mut usize) -> PreviewBlock {
        let level = self.level;
        let size = if self.kind == "heading" {
            heading_size(level)
        } else {
            15.0
        };
        let indent = if self.kind == "list-item" {
            level as f32 * 18.0
        } else {
            0.0
        };
        let styled = if self.kind == "paragraph" || self.kind == "list-item" || self.kind == "quote"
        {
            match slint::StyledText::from_markdown(&self.styled_source) {
                Ok(styled) => styled,
                Err(_) => {
                    *warnings += 1;
                    slint::StyledText::from_plain_text(&self.text)
                }
            }
        } else {
            slint::StyledText::from_plain_text("")
        };
        let cells: Vec<PreviewCell> = self
            .cells
            .into_iter()
            .map(|cell| PreviewCell {
                text: cell.text.into(),
                align: cell.align.into(),
            })
            .collect();
        PreviewBlock {
            kind: self.kind.into(),
            level,
            indent,
            size,
            marker: self.marker.into(),
            text: self.text.into(),
            styled,
            cells: slint::ModelRc::new(slint::VecModel::from(cells)),
        }
    }
}

struct BuildResult {
    blocks: Vec<PreviewBlock>,
    warnings: usize,
    chars: usize,
    parse_ms: f64,
    build_ms: f64,
}

fn build_preview(source: &str) -> BuildResult {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let mut builder = Builder::new();
    let parse_start = Instant::now();
    for (event, _range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => builder.start(tag),
            Event::End(tag) => builder.end(tag),
            Event::Text(text) => builder.text(&text),
            Event::Code(text) => builder.code(&text),
            Event::SoftBreak => builder.push_break(false),
            Event::HardBreak => builder.push_break(true),
            Event::Rule => builder.rule(),
            Event::TaskListMarker(checked) => builder.task_marker(checked),
            Event::Html(html) => builder.html_block(&html),
            Event::InlineHtml(html) => builder.text(&html),
            _ => {}
        }
    }
    builder.finish();
    let parse_ms = parse_start.elapsed().as_secs_f64() * 1000.0;

    let mut warnings = builder.warnings;
    let build_start = Instant::now();
    let blocks: Vec<PreviewBlock> = builder
        .blocks
        .into_iter()
        .map(|block| block.into_ui(&mut warnings))
        .collect();
    let build_ms = build_start.elapsed().as_secs_f64() * 1000.0;

    BuildResult {
        blocks,
        warnings,
        chars: source.chars().count(),
        parse_ms,
        build_ms,
    }
}

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("spikes")
        .join("fixtures")
        .join(name)
}

fn generate_markdown(target_bytes: usize) -> String {
    let mut text = String::with_capacity(target_bytes + 2048);
    let mut section = 0;
    while text.len() < target_bytes {
        text.push_str(&format!("## 第 {section} 节\n\n"));
        for paragraph in 0..6 {
            text.push_str(&format!(
                "这是第 {section} 节第 {paragraph} 段，包含 **粗体**、*斜体*、`行内代码`、\
                 [链接](https://example.com/{section}/{paragraph})，以及中文、emoji 😀 与 \
                 English words for wrapping.\n\n"
            ));
        }
        section += 1;
    }
    text
}

fn load_source(ui: &MarkdownPreviewSpike, label: &str, source: &str) {
    let result = build_preview(source);
    let block_count = result.blocks.len();
    let warnings = result.warnings;
    let chars = result.chars;
    let parse_ms = result.parse_ms;
    let build_ms = result.build_ms;

    let set_start = Instant::now();
    ui.set_blocks(slint::ModelRc::new(slint::VecModel::from(result.blocks)));
    let set_ms = set_start.elapsed().as_secs_f64() * 1000.0;

    ui.set_status_line(
        format!(
            "{label}: {chars} chars · {block_count} blocks · {warnings} warnings · \
             parse {parse_ms:.1} ms · build {build_ms:.1} ms · set {set_ms:.1} ms"
        )
        .into(),
    );
    println!(
        "[preview-spike] {label}: chars={chars} blocks={block_count} warnings={warnings} \
         parse_ms={parse_ms:.2} build_ms={build_ms:.2} set_blocks_ms={set_ms:.2}"
    );
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MarkdownPreviewSpike::new()?;
    let weak = ui.as_weak();

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|argument| argument == "--tall") {
        ui.set_window_height(1500.0);
    }
    let kb = arguments
        .windows(2)
        .find(|pair| pair[0] == "--kb")
        .and_then(|pair| pair[1].parse::<usize>().ok());
    let large_at_startup = arguments.iter().any(|argument| argument == "--large") || kb.is_some();
    if large_at_startup {
        let target_bytes = kb.map(|value| value * 1024).unwrap_or(LARGE_TARGET_BYTES);
        let label = kb
            .map(|value| format!("{value} KB stress (startup)"))
            .unwrap_or_else(|| "1 MB stress (startup)".to_string());
        let source = generate_markdown(target_bytes);
        println!(
            "[preview-spike] generated {label} source at startup ({} bytes)",
            source.len()
        );
        load_source(&ui, &label, &source);
    } else {
        let fixture = fixture_path("kitchen-sink.md");
        match std::fs::read_to_string(&fixture) {
            Ok(source) => load_source(&ui, "kitchen-sink.md", &source),
            Err(error) => {
                ui.set_status_line(format!("failed to read {}: {error}", fixture.display()).into());
                println!("[preview-spike] fixture error: {error}");
            }
        }
    }

    ui.on_load_fixture({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let path = fixture_path("kitchen-sink.md");
                match std::fs::read_to_string(&path) {
                    Ok(source) => load_source(&ui, "kitchen-sink.md", &source),
                    Err(error) => {
                        ui.set_status_line(
                            format!("failed to read {}: {error}", path.display()).into(),
                        );
                        println!("[preview-spike] fixture error: {error}");
                    }
                }
            }
        }
    });

    ui.on_load_large({
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let start = Instant::now();
                let source = generate_markdown(LARGE_TARGET_BYTES);
                let generated_ms = start.elapsed().as_secs_f64() * 1000.0;
                println!(
                    "[preview-spike] generated 1 MB source in {generated_ms:.2} ms ({} bytes)",
                    source.len()
                );
                load_source(&ui, "1 MB stress", &source);
            }
        }
    });

    ui.on_open_link({
        let weak = weak.clone();
        move |url| {
            let message = format!("link clicked (not opened): {url}");
            println!("[preview-spike] {message}");
            if let Some(ui) = weak.upgrade() {
                ui.set_status_line(message.into());
            }
        }
    });

    ui.run()
}
