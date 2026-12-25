//! Markdown parser: `pulldown-cmark` events into the stable Markdown model.

use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};

use super::model::{
    Block, FootnoteRef, ImageInfo, LinkTarget, ListItem, MarkdownDoc, ReferenceDefinition,
    StyledRun, TableAlignment, TableCell, classify_link,
};

/// Parse Markdown with the v0.1 CommonMark + GFM subset.
///
/// The parser is infallible: malformed input yields the best-effort model and
/// never panics.
pub fn parse(source: &str) -> MarkdownDoc {
    let parser = Parser::new_ext(source, super::options());
    // Link reference definitions are consumed without events. Record their
    // resolved label/destination and source span before the event iterator
    // takes ownership of the parser; the layout uses the span to classify
    // those lines as editable definition rows.
    let mut reference_definitions: Vec<ReferenceDefinition> = parser
        .reference_definitions()
        .iter()
        .map(|(label, definition)| ReferenceDefinition {
            label: label.to_owned(),
            destination: definition.dest.to_string(),
            title: definition.title.as_ref().map(|title| title.to_string()),
            range: definition.span.clone(),
        })
        .collect();
    reference_definitions.sort_by_key(|definition| definition.range.start);

    let mut builder = Builder::new(source);
    for (event, range) in parser.into_offset_iter() {
        builder.handle(event, range);
    }
    builder.finish(reference_definitions)
}

struct Builder<'a> {
    source: &'a str,
    containers: Vec<Container>,
    inline: Option<Inline>,
    heading_level: Option<u8>,
    code: Option<CodeBuild>,
    raw_html: Option<RawBuild>,
    table: Option<TableBuild>,
    /// `pulldown-cmark` keeps a table open until a blank line, so a paragraph
    /// typed directly under a table (`**test**：内容。`) arrives as a one-cell
    /// row. Once such a pipe-less row ends the table early, the remaining row
    /// events are folded back into one paragraph here; `inline` holds its runs.
    table_tail: bool,
}

enum Container {
    Root {
        blocks: Vec<Block>,
    },
    Quote {
        start: usize,
        blocks: Vec<Block>,
    },
    List {
        start: usize,
        ordered: bool,
        start_number: u64,
        items: Vec<ListItem>,
        loose: bool,
    },
    Item {
        start: usize,
        blocks: Vec<Block>,
        task: Option<bool>,
        explicit_paragraphs: bool,
    },
    /// Footnote definition body; `prefix` is filled in when the container
    /// closes because the first child block reveals where the body starts.
    Footnote {
        start: usize,
        label: String,
        blocks: Vec<Block>,
    },
}

struct CodeBuild {
    start: usize,
    language: Option<String>,
    text: String,
}

struct RawBuild {
    start: usize,
    text: String,
}

struct TableBuild {
    start: usize,
    alignments: Vec<TableAlignment>,
    header: Vec<TableCell>,
    rows: Vec<Vec<TableCell>>,
    current_row: Vec<TableCell>,
    in_head: bool,
}

struct Inline {
    start: usize,
    end: usize,
    runs: Vec<StyledRun>,
    bold: usize,
    italic: usize,
    strikethrough: usize,
    links: Vec<Option<Arc<LinkTarget>>>,
    image_alt: Option<String>,
    image_destination: Option<String>,
    image_title: Option<String>,
    image_start: usize,
    image_range: Option<Range<usize>>,
    image_only_alt: Option<Arc<ImageInfo>>,
    explicit_paragraph: bool,
}

impl Inline {
    fn new(start: usize) -> Self {
        Self {
            start,
            end: start,
            runs: Vec::new(),
            bold: 0,
            italic: 0,
            strikethrough: 0,
            links: Vec::new(),
            image_alt: None,
            image_destination: None,
            image_title: None,
            image_start: start,
            image_range: None,
            image_only_alt: None,
            explicit_paragraph: false,
        }
    }

    fn current_link(&self) -> Option<Arc<LinkTarget>> {
        self.links.last().and_then(Clone::clone)
    }

    /// Whether the current run is inside link syntax, including destinations
    /// that were rejected (unsafe scheme or anchor-only link).
    fn in_link(&self) -> bool {
        !self.links.is_empty()
    }

    fn push_text(&mut self, text: &str, range: Range<usize>, code: bool) {
        if text.is_empty() {
            return;
        }
        self.image_only_alt = None;
        self.push_run(
            StyledRun {
                text: text.to_owned(),
                bold: self.bold > 0,
                italic: self.italic > 0,
                strikethrough: self.strikethrough > 0,
                code,
                link: self.current_link(),
                link_syntax: self.in_link(),
                image: None,
                footnote: None,
                range,
            },
            true,
        );
    }

    /// Push one `[^label]` reference as an unmerged run.
    ///
    /// The run is kept separate so the post-parse pass can clear the reference
    /// (undefined label) or assign its number without splitting text runs.
    fn push_footnote(&mut self, label: &str, text: String, range: Range<usize>) {
        self.image_only_alt = None;
        let (bold, italic, strikethrough, link, link_syntax) = (
            self.bold > 0,
            self.italic > 0,
            self.strikethrough > 0,
            self.current_link(),
            self.in_link(),
        );
        self.push_run(
            StyledRun {
                text,
                bold,
                italic,
                strikethrough,
                code: false,
                link,
                link_syntax,
                image: None,
                footnote: Some(Arc::new(FootnoteRef {
                    label: label.to_owned(),
                    number: 1,
                })),
                range,
            },
            false,
        );
    }

    fn push_run(&mut self, run: StyledRun, merge: bool) {
        if merge
            && let Some(last) = self.runs.last_mut()
            && last.bold == run.bold
            && last.italic == run.italic
            && last.strikethrough == run.strikethrough
            && last.code == run.code
            && last.link == run.link
            && last.link_syntax == run.link_syntax
            && last.image == run.image
            && last.footnote == run.footnote
            && last.range.end == run.range.start
        {
            last.text.push_str(&run.text);
            last.range.end = run.range.end;
            self.end = self.end.max(run.range.end);
            return;
        }
        self.end = self.end.max(run.range.end);
        self.runs.push(run);
    }

    fn begin_image(&mut self, start: usize, destination: String, title: String) {
        self.image_start = start;
        self.image_alt = Some(String::new());
        self.image_destination = Some(destination);
        self.image_title = (!title.is_empty()).then_some(title);
    }

    fn image_text(&mut self, text: &str) {
        if let Some(alt) = self.image_alt.as_mut() {
            alt.push_str(text);
        }
    }

    fn finish_image(&mut self, end: usize, source: &str) {
        let Some(alt) = self.image_alt.take() else {
            return;
        };
        let only = self.runs.is_empty();
        let range = self.image_start..end.max(self.image_start);
        let destination = self.image_destination.take().unwrap_or_default();
        let title = self.image_title.take();
        let raw_destination = raw_image_destination(source, &range, &destination);
        let info = Arc::new(ImageInfo {
            alt: alt.clone(),
            destination,
            title,
            raw_destination,
        });
        self.push_run(
            StyledRun {
                text: format!("[图片: {alt}]"),
                bold: self.bold > 0,
                italic: self.italic > 0,
                strikethrough: self.strikethrough > 0,
                code: false,
                link: self.current_link(),
                link_syntax: self.in_link(),
                image: Some(info.clone()),
                footnote: None,
                range: range.clone(),
            },
            false,
        );
        self.image_range = Some(range);
        if only && self.runs.len() == 1 {
            self.image_only_alt = Some(info);
        }
    }
}

impl<'a> Builder<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            containers: vec![Container::Root { blocks: Vec::new() }],
            inline: None,
            heading_level: None,
            code: None,
            raw_html: None,
            table: None,
            table_tail: false,
        }
    }

    fn handle(&mut self, event: Event<'_>, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, range),
            Event::Text(text) => self.text(&text, range),
            Event::Code(text) => self.code_text(&text, range),
            Event::Html(text) => self.html(&text, range),
            Event::InlineHtml(text) => self.inline_html(&text, range),
            Event::SoftBreak => self.text("\n", range),
            Event::HardBreak => self.text("\n", range),
            Event::Rule => {
                self.flush_inline(None);
                self.push_block(Block::Rule { range });
            }
            Event::TaskListMarker(checked) => self.task_marker(checked),
            Event::FootnoteReference(label) => self.footnote_reference(&label, range),
            Event::InlineMath(_) | Event::DisplayMath(_) => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => {
                self.flush_inline(None);
                let mut inline = Inline::new(range.start);
                inline.explicit_paragraph = true;
                self.inline = Some(inline);
            }
            Tag::Heading { level, .. } => {
                self.flush_inline(None);
                self.heading_level = Some(heading_level(level));
                let mut inline = Inline::new(range.start);
                inline.explicit_paragraph = true;
                self.inline = Some(inline);
            }
            Tag::BlockQuote(_) => {
                self.flush_inline(None);
                self.containers.push(Container::Quote {
                    start: range.start,
                    blocks: Vec::new(),
                });
            }
            Tag::CodeBlock(kind) => {
                self.flush_inline(None);
                self.code = Some(CodeBuild {
                    start: range.start,
                    language: code_language(kind),
                    text: String::new(),
                });
            }
            Tag::HtmlBlock => {
                self.flush_inline(None);
                self.raw_html = Some(RawBuild {
                    start: range.start,
                    text: String::new(),
                });
            }
            Tag::List(start) => {
                self.flush_inline(None);
                self.containers.push(Container::List {
                    start: range.start,
                    ordered: start.is_some(),
                    start_number: start.unwrap_or(1),
                    items: Vec::new(),
                    loose: false,
                });
            }
            Tag::Item => {
                self.flush_inline(None);
                self.containers.push(Container::Item {
                    start: range.start,
                    blocks: Vec::new(),
                    task: None,
                    explicit_paragraphs: false,
                });
            }
            Tag::Table(alignments) => {
                self.flush_inline(None);
                self.table = Some(TableBuild {
                    start: range.start,
                    alignments: alignments.into_iter().map(table_alignment).collect(),
                    header: Vec::new(),
                    rows: Vec::new(),
                    current_row: Vec::new(),
                    in_head: false,
                });
            }
            Tag::TableHead => {
                if let Some(table) = self.table.as_mut() {
                    table.in_head = true;
                }
            }
            Tag::TableRow => {
                let ends_table = self.table.as_ref().is_some_and(|table| {
                    !table.in_head && !line_contains_table_pipe(self.source, range.start)
                });
                if self.table_tail {
                    self.start_table_tail_line(range.start);
                } else if ends_table {
                    self.end_table_before(range.start);
                    self.table_tail = true;
                } else if let Some(table) = self.table.as_mut() {
                    table.current_row.clear();
                }
            }
            Tag::TableCell => {
                // The tail paragraph keeps one inline across all remaining
                // rows so the text after the table stays a single paragraph.
                if !self.table_tail {
                    self.inline = Some(Inline::new(range.start));
                }
            }
            Tag::Emphasis => {
                self.ensure_inline(range.start);
                if let Some(inline) = self.inline.as_mut() {
                    inline.italic += 1;
                }
            }
            Tag::Strong => {
                self.ensure_inline(range.start);
                if let Some(inline) = self.inline.as_mut() {
                    inline.bold += 1;
                }
            }
            Tag::Strikethrough => {
                self.ensure_inline(range.start);
                if let Some(inline) = self.inline.as_mut() {
                    inline.strikethrough += 1;
                }
            }
            Tag::Link { dest_url, .. } => {
                self.ensure_inline(range.start);
                if let Some(inline) = self.inline.as_mut() {
                    inline.links.push(classify_link(&dest_url).map(Arc::new));
                }
            }
            Tag::Image {
                dest_url, title, ..
            } => {
                self.ensure_inline(range.start);
                if let Some(inline) = self.inline.as_mut() {
                    inline.begin_image(range.start, dest_url.to_string(), title.to_string());
                }
            }
            Tag::FootnoteDefinition(label) => {
                self.flush_inline(None);
                self.containers.push(Container::Footnote {
                    start: range.start,
                    label: label.to_string(),
                    blocks: Vec::new(),
                });
            }
            Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_)
            | Tag::Superscript
            | Tag::Subscript => {}
        }
    }

    fn end(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Paragraph => self.flush_inline(Some(range)),
            TagEnd::Heading(_) => {
                if let Some(level) = self.heading_level.take() {
                    self.flush_heading(level, Some(range));
                }
            }
            TagEnd::BlockQuote(_) => {
                self.flush_inline(None);
                self.end_quote(range);
            }
            TagEnd::CodeBlock => self.end_code(range),
            TagEnd::HtmlBlock => self.end_raw_html(range),
            TagEnd::List(_) => self.end_list(range),
            TagEnd::Item => {
                self.flush_inline(None);
                self.end_item(range);
            }
            TagEnd::Table => {
                if self.table_tail {
                    self.table_tail = false;
                    self.flush_inline(Some(range));
                } else {
                    self.end_table(range);
                }
            }
            TagEnd::TableHead => {
                if let Some(table) = self.table.as_mut() {
                    table.header = std::mem::take(&mut table.current_row);
                    table.in_head = false;
                }
            }
            TagEnd::TableRow => {
                if let Some(table) = self.table.as_mut()
                    && !table.in_head
                {
                    let row = std::mem::take(&mut table.current_row);
                    table.rows.push(row);
                }
            }
            TagEnd::TableCell => {
                if let Some(table) = self.table.as_mut()
                    && let Some(inline) = self.inline.take()
                {
                    table.current_row.push(TableCell {
                        runs: inline.runs,
                        range: inline.start..range.end.max(inline.start),
                    });
                }
            }
            TagEnd::Emphasis => {
                if let Some(inline) = self.inline.as_mut() {
                    inline.italic = inline.italic.saturating_sub(1);
                }
            }
            TagEnd::Strong => {
                if let Some(inline) = self.inline.as_mut() {
                    inline.bold = inline.bold.saturating_sub(1);
                }
            }
            TagEnd::Strikethrough => {
                if let Some(inline) = self.inline.as_mut() {
                    inline.strikethrough = inline.strikethrough.saturating_sub(1);
                }
            }
            TagEnd::Link => {
                if let Some(inline) = self.inline.as_mut() {
                    inline.links.pop();
                }
            }
            TagEnd::Image => {
                let source = self.source;
                if let Some(inline) = self.inline.as_mut() {
                    inline.finish_image(range.end, source);
                }
            }
            TagEnd::FootnoteDefinition => self.end_footnote(range),
            TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::MetadataBlock(_)
            | TagEnd::Superscript
            | TagEnd::Subscript => {}
        }
    }

    fn text(&mut self, text: &str, range: Range<usize>) {
        if let Some(code) = self.code.as_mut() {
            code.text.push_str(text);
            return;
        }
        if let Some(raw) = self.raw_html.as_mut() {
            raw.text.push_str(text);
            return;
        }
        self.ensure_inline(range.start);
        if let Some(inline) = self.inline.as_mut() {
            if inline.image_alt.is_some() {
                inline.image_text(text);
            } else {
                inline.push_text(text, range, false);
            }
        }
    }

    fn code_text(&mut self, text: &str, range: Range<usize>) {
        if let Some(code) = self.code.as_mut() {
            code.text.push_str(text);
        } else {
            self.ensure_inline(range.start);
            if let Some(inline) = self.inline.as_mut() {
                if inline.image_alt.is_some() {
                    inline.image_text(text);
                } else {
                    inline.push_text(text, range, true);
                }
            }
        }
    }

    fn html(&mut self, text: &str, range: Range<usize>) {
        if let Some(raw) = self.raw_html.as_mut() {
            raw.text.push_str(text);
        } else {
            self.inline_html(text, range);
        }
    }

    fn inline_html(&mut self, text: &str, range: Range<usize>) {
        self.ensure_inline(range.start);
        if let Some(inline) = self.inline.as_mut() {
            if inline.image_alt.is_some() {
                inline.image_text(text);
            } else {
                inline.push_text(text, range, false);
            }
        }
    }

    fn task_marker(&mut self, checked: bool) {
        if let Some(Container::Item { task, .. }) = self.containers.last_mut() {
            *task = Some(checked);
        }
    }

    fn footnote_reference(&mut self, label: &str, range: Range<usize>) {
        let text = self
            .source
            .get(range.clone())
            .map_or_else(|| format!("[^{label}]"), str::to_owned);
        self.ensure_inline(range.start);
        if let Some(inline) = self.inline.as_mut() {
            inline.push_footnote(label, text, range);
        }
    }

    fn ensure_inline(&mut self, start: usize) {
        if self.inline.is_none() {
            self.inline = Some(Inline::new(start));
        }
    }

    fn flush_inline(&mut self, range: Option<Range<usize>>) {
        let Some(inline) = self.inline.take() else {
            return;
        };
        if inline.runs.is_empty() {
            return;
        }
        let start = inline.start;
        let end = range
            .map(|range| range.end)
            .unwrap_or(inline.end)
            .max(inline.end)
            .max(start);
        if let Some(info) = inline.image_only_alt
            && inline.runs.len() == 1
            && inline.runs.first().is_some_and(|run| {
                !run.bold
                    && !run.italic
                    && !run.strikethrough
                    && !run.code
                    && run.link.is_none()
                    && !run.link_syntax
            })
        {
            self.push_block(Block::Image {
                alt: info.alt.clone(),
                destination: info.destination.clone(),
                title: info.title.clone(),
                raw_destination: info.raw_destination.clone(),
                range: inline.image_range.unwrap_or(start..end),
            });
            return;
        }
        if inline.explicit_paragraph
            && let Some(Container::Item {
                explicit_paragraphs,
                ..
            }) = self.containers.last_mut()
        {
            *explicit_paragraphs = true;
        }
        self.push_block(Block::Paragraph {
            runs: inline.runs,
            range: start..end,
        });
    }

    fn flush_heading(&mut self, level: u8, range: Option<Range<usize>>) {
        let Some(inline) = self.inline.take() else {
            return;
        };
        // An empty ATX heading (for example `#`) is still a heading. The
        // outline shows it as `(无标题)` so it must stay in the model.
        let start = inline.start;
        let end = range
            .map(|range| range.end)
            .unwrap_or(inline.end)
            .max(inline.end)
            .max(start);
        if inline.explicit_paragraph
            && let Some(Container::Item {
                explicit_paragraphs,
                ..
            }) = self.containers.last_mut()
        {
            *explicit_paragraphs = true;
        }
        self.push_block(Block::Heading {
            level,
            runs: inline.runs,
            range: start..end,
        });
    }

    fn end_quote(&mut self, range: Range<usize>) {
        let Some(Container::Quote { start, blocks }) = self.containers.pop() else {
            return;
        };
        self.push_block(Block::BlockQuote {
            blocks,
            range: start..range.end.max(start),
        });
    }

    fn end_code(&mut self, range: Range<usize>) {
        let Some(code) = self.code.take() else {
            return;
        };
        let mut text = code.text;
        while text.ends_with('\n') {
            text.pop();
        }
        self.push_block(Block::CodeBlock {
            language: code.language,
            text,
            range: code.start..range.end.max(code.start),
        });
    }

    fn end_raw_html(&mut self, range: Range<usize>) {
        let Some(raw) = self.raw_html.take() else {
            return;
        };
        let mut text = raw.text;
        while text.ends_with('\n') {
            text.pop();
        }
        if text.is_empty() {
            return;
        }
        self.push_block(Block::RawHtml {
            text,
            range: raw.start..range.end.max(raw.start),
        });
    }

    fn end_item(&mut self, range: Range<usize>) {
        let Some(Container::Item {
            start,
            blocks,
            task,
            explicit_paragraphs,
        }) = self.containers.pop()
        else {
            return;
        };
        let item = ListItem {
            task,
            blocks,
            range: start..range.end.max(start),
        };
        if let Some(Container::List { items, loose, .. }) = self.containers.last_mut() {
            *loose |= explicit_paragraphs;
            items.push(item);
        } else {
            for block in item.blocks {
                self.push_block(block);
            }
        }
    }

    fn end_list(&mut self, range: Range<usize>) {
        let Some(Container::List {
            start,
            ordered,
            start_number,
            items,
            loose,
        }) = self.containers.pop()
        else {
            return;
        };
        self.push_block(Block::List {
            ordered,
            start: start_number,
            tight: !loose,
            items,
            range: start..range.end.max(start),
        });
    }

    fn end_table(&mut self, range: Range<usize>) {
        let Some(table) = self.table.take() else {
            return;
        };
        self.push_block(Block::Table {
            alignments: table.alignments,
            header: table.header,
            rows: table.rows,
            range: table.start..range.end.max(table.start),
        });
    }

    /// Close the current table just before the body line starting at `offset`.
    ///
    /// `offset` is the row's range start, which excludes a quote/list prefix,
    /// so the previous physical line is found from the line start. The table
    /// range keeps the `pulldown-cmark` convention and includes the newline
    /// that ends its last row.
    fn end_table_before(&mut self, offset: usize) {
        let Some(table) = self.table.take() else {
            return;
        };
        let end = line_start(self.source, offset);
        self.push_block(Block::Table {
            alignments: table.alignments,
            header: table.header,
            rows: table.rows,
            range: table.start..end.max(table.start),
        });
    }

    /// Append the soft break that joins the previous tail row to this one.
    fn start_table_tail_line(&mut self, offset: usize) {
        let newline = line_start(self.source, offset).saturating_sub(1);
        if self.source.as_bytes().get(newline) != Some(&b'\n') {
            return;
        }
        let Some(inline) = self.inline.as_mut() else {
            return;
        };
        if !inline.runs.is_empty() {
            inline.push_text("\n", newline..newline + 1, false);
        }
    }

    fn push_block(&mut self, block: Block) {
        for container in self.containers.iter_mut().rev() {
            match container {
                Container::Root { blocks } | Container::Quote { blocks, .. } => {
                    blocks.push(block);
                    return;
                }
                Container::Item { blocks, .. } => {
                    blocks.push(block);
                    return;
                }
                Container::Footnote { blocks, .. } => {
                    blocks.push(block);
                    return;
                }
                Container::List { .. } => {}
            }
        }
    }

    fn finish(mut self, reference_definitions: Vec<ReferenceDefinition>) -> MarkdownDoc {
        self.flush_inline(None);
        if self.code.is_some() {
            self.end_code(0..self.source.len());
        }
        if self.raw_html.is_some() {
            self.end_raw_html(0..self.source.len());
        }
        if self.table.is_some() {
            self.end_table(0..self.source.len());
        }
        while self.containers.len() > 1 {
            match self.containers.pop() {
                Some(Container::Item {
                    start,
                    blocks,
                    task,
                    explicit_paragraphs,
                }) => {
                    let item = ListItem {
                        task,
                        blocks,
                        range: start..self.source.len(),
                    };
                    if let Some(Container::List { items, loose, .. }) = self.containers.last_mut() {
                        *loose |= explicit_paragraphs;
                        items.push(item);
                    } else {
                        for block in item.blocks {
                            self.push_block(block);
                        }
                    }
                }
                Some(Container::List {
                    start,
                    ordered,
                    start_number,
                    items,
                    loose,
                }) => {
                    self.push_block(Block::List {
                        ordered,
                        start: start_number,
                        tight: !loose,
                        items,
                        range: start..self.source.len(),
                    });
                }
                Some(Container::Quote { start, blocks }) => {
                    self.push_block(Block::BlockQuote {
                        blocks,
                        range: start..self.source.len(),
                    });
                }
                Some(Container::Footnote {
                    start,
                    label,
                    blocks,
                }) => {
                    let block = self.footnote_definition(label, start, blocks, self.source.len());
                    self.push_block(block);
                }
                _ => {}
            }
        }
        let mut blocks = match self.containers.pop() {
            Some(Container::Root { blocks }) => blocks,
            _ => Vec::new(),
        };
        assign_footnote_numbers(&mut blocks);
        MarkdownDoc {
            blocks,
            source_len: self.source.len(),
            front_matter: super::front_matter_range(self.source),
            reference_definitions,
        }
    }

    /// Close one footnote definition.
    fn end_footnote(&mut self, range: Range<usize>) {
        let Some(Container::Footnote {
            start,
            label,
            blocks,
        }) = self.containers.pop()
        else {
            return;
        };
        let block = self.footnote_definition(label, start, blocks, range.end);
        self.push_block(block);
    }

    /// Build the definition block and derive the protected prefix.
    ///
    /// The first child block starts after `[^label]: `, so its range is the
    /// body start. Trailing whitespace is trimmed so an empty definition leaves
    /// the caret position after the colon editable.
    fn footnote_definition(
        &self,
        label: String,
        start: usize,
        blocks: Vec<Block>,
        end: usize,
    ) -> Block {
        let end = end.max(start).min(self.source.len());
        let mut prefix_end = blocks
            .first()
            .map_or(end, |block| block.range().start)
            .min(end);
        while prefix_end > start
            && self
                .source
                .as_bytes()
                .get(prefix_end - 1)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
        {
            prefix_end -= 1;
        }
        Block::FootnoteDefinition {
            label,
            number: None,
            prefix: start..prefix_end,
            blocks,
            range: start..self.source.len().min(end).max(start),
        }
    }
}

/// Footnote labels match case-insensitively and ignore surrounding/inner
/// whitespace runs, mirroring the parser's own label identity.
fn normalize_footnote_label(label: &str) -> String {
    let mut out = String::new();
    for word in label.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word.to_lowercase());
    }
    out
}

/// Assign footnote numbers in first-reference order and drop references to
/// undefined labels back to ordinary text.
///
/// Definitions may appear before or after their references, so this runs once
/// after the whole document is built. Unreferenced definitions keep `None`.
fn assign_footnote_numbers(blocks: &mut [Block]) {
    use std::collections::{HashMap, HashSet};

    fn collect_definitions(blocks: &[Block], defined: &mut HashSet<String>) {
        for block in blocks {
            match block {
                Block::FootnoteDefinition { label, blocks, .. } => {
                    defined.insert(normalize_footnote_label(label));
                    collect_definitions(blocks, defined);
                }
                Block::BlockQuote { blocks, .. } => collect_definitions(blocks, defined),
                Block::List { items, .. } => {
                    for item in items {
                        collect_definitions(&item.blocks, defined);
                    }
                }
                _ => {}
            }
        }
    }

    fn number_runs(
        runs: &mut [StyledRun],
        defined: &HashSet<String>,
        numbering: &mut HashMap<String, usize>,
    ) {
        for run in runs {
            let Some(footnote) = run.footnote.as_mut() else {
                continue;
            };
            let key = normalize_footnote_label(&footnote.label);
            if !defined.contains(&key) {
                run.footnote = None;
                continue;
            }
            let next = numbering.len() + 1;
            let number = *numbering.entry(key).or_insert(next);
            Arc::make_mut(footnote).number = number;
        }
    }

    fn number_blocks(
        blocks: &mut [Block],
        defined: &HashSet<String>,
        numbering: &mut HashMap<String, usize>,
    ) {
        for block in blocks {
            match block {
                Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
                    number_runs(runs, defined, numbering);
                }
                Block::BlockQuote { blocks, .. } => number_blocks(blocks, defined, numbering),
                Block::List { items, .. } => {
                    for item in items {
                        number_blocks(&mut item.blocks, defined, numbering);
                    }
                }
                Block::Table { header, rows, .. } => {
                    for cell in header.iter_mut() {
                        number_runs(&mut cell.runs, defined, numbering);
                    }
                    for row in rows.iter_mut() {
                        for cell in row.iter_mut() {
                            number_runs(&mut cell.runs, defined, numbering);
                        }
                    }
                }
                Block::FootnoteDefinition { blocks, .. } => {
                    number_blocks(blocks, defined, numbering);
                }
                Block::CodeBlock { .. }
                | Block::Rule { .. }
                | Block::RawHtml { .. }
                | Block::Image { .. } => {}
            }
        }
    }

    fn set_definition_numbers(blocks: &mut [Block], numbering: &HashMap<String, usize>) {
        for block in blocks {
            match block {
                Block::FootnoteDefinition {
                    label,
                    number,
                    blocks,
                    ..
                } => {
                    *number = numbering.get(&normalize_footnote_label(label)).copied();
                    set_definition_numbers(blocks, numbering);
                }
                Block::BlockQuote { blocks, .. } => set_definition_numbers(blocks, numbering),
                Block::List { items, .. } => {
                    for item in items {
                        set_definition_numbers(&mut item.blocks, numbering);
                    }
                }
                _ => {}
            }
        }
    }

    let mut defined = HashSet::new();
    collect_definitions(blocks, &mut defined);
    let mut numbering = HashMap::new();
    number_blocks(blocks, &defined, &mut numbering);
    set_definition_numbers(blocks, &numbering);
}

/// Keep the original source spelling of an inline image destination when
/// CommonMark decoding changes it.///
/// Windows users commonly write `C:\tmp\.hidden\a.png`; CommonMark treats
/// `\.` as an escaped period and the decoded destination loses the path
/// separator. The app layer can retry this raw spelling when the decoded local
/// path does not exist. Reference-style images have no inline destination and
/// return `None`.
fn raw_image_destination(source: &str, range: &Range<usize>, decoded: &str) -> Option<String> {
    let token = source.get(range.clone())?;
    let separator = token.rfind("](")?;
    let content = token.get(separator + 2..)?.strip_suffix(')')?;
    let raw = if let Some(inner) = content.strip_prefix('<') {
        let end = inner.find('>')?;
        inner.get(..end)?
    } else {
        let end = content.find(char::is_whitespace).unwrap_or(content.len());
        content.get(..end)?
    };
    (!raw.is_empty() && raw != decoded).then(|| raw.to_owned())
}

/// Start offset of the physical source line that contains `offset`.
fn line_start(source: &str, offset: usize) -> usize {
    source
        .get(..offset.min(source.len()))
        .and_then(|prefix| prefix.rfind('\n'))
        .map_or(0, |index| index + 1)
}

/// Whether the physical line at `offset` still looks like a table row.
///
/// GFM only ends a table at a blank line or another block-level construct, so
/// prose typed directly under a table is swallowed as a one-cell row. ChainNote
/// requires a `|` on the line instead: without one the line (and everything
/// below it that the parser still treats as table rows) becomes a paragraph.
fn line_contains_table_pipe(source: &str, offset: usize) -> bool {
    let start = line_start(source, offset);
    let end = source[start..]
        .find('\n')
        .map_or(source.len(), |index| start + index);
    source[start..end].contains('|')
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn code_language(kind: CodeBlockKind<'_>) -> Option<String> {
    match kind {
        CodeBlockKind::Fenced(info) => {
            let language = info.split_whitespace().next().unwrap_or("");
            (!language.is_empty()).then(|| language.to_owned())
        }
        CodeBlockKind::Indented => None,
    }
}

fn table_alignment(alignment: pulldown_cmark::Alignment) -> TableAlignment {
    match alignment {
        pulldown_cmark::Alignment::None => TableAlignment::None,
        pulldown_cmark::Alignment::Left => TableAlignment::Left,
        pulldown_cmark::Alignment::Center => TableAlignment::Center,
        pulldown_cmark::Alignment::Right => TableAlignment::Right,
    }
}
