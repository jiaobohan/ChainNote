//! Markdown parsing and the stable UI-independent model (M5).
//!
//! `pulldown-cmark` is configured once in [`options`]; parsing is infallible and
//! never performs I/O. Raw HTML is kept as literal text, images never load
//! remote resources. Links are classified as external (`http`/`https`/`mailto`),
//! local paths, or in-document heading anchors; unsafe schemes are rejected and
//! stay plain source text.

mod front_matter;
mod model;
mod parse;
mod rewrite;
mod table;

pub use front_matter::front_matter_range;
pub use model::{
    Block, FootnoteRef, ImageInfo, InlineDestination, LinkKind, LinkTarget, ListItem, MarkdownDoc,
    ReferenceDefinition, StyledRun, TableAlignment, TableCell, classify_link, has_uri_scheme,
    inline_destination_at, is_allowed_link, link_destination_at, plain_text, split_fragment,
    styled_markdown,
};
pub use parse::parse;
pub use rewrite::{
    DestinationEdit, DestinationToken, apply_destination_edits, rewrite_destinations,
};
pub use table::{
    TableCellInfo, TableCellSelection, TableEdit, TableGrid, TableRow, TableRowKind, clear_cells,
    escape_cell_text, insert_column, insert_row, insert_table, remove_column, remove_columns,
    remove_full_rows, remove_row, remove_rows, remove_table,
};

use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

/// The v0.1 CommonMark + GFM subset.
///
/// Smart punctuation, math, metadata blocks and GFM alerts stay disabled.
/// Tables, strikethrough, task lists and GFM footnotes are enabled. Footnote
/// references to undefined labels are lowered back to literal text by the
/// parser, so enabling the option does not hide hand-written `[^x]` in older
/// documents.
pub fn options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_FOOTNOTES);
    options
}

/// Full source ranges of inline constructs that cross a clipboard selection.
///
/// Clipboard copy keeps `**bold**`, `` `code` `` and `[link](url)` balanced by
/// completing the constructs the user selected. Returning only constructs that
/// extend beyond the selection lets `core::wysiwyg` expand the selection
/// without a full parsed model or per-row delimiter metadata; fully selected
/// constructs are already copied verbatim. Parsing uses [`options`], so the
/// ranges match the Wysiwyg layout's Markdown model, including nested emphasis
/// and reference links resolved from the document.
pub(crate) fn inline_construct_ranges(source: &str, selection: &Range<usize>) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        if range.start >= selection.end {
            break;
        }
        if range.end <= selection.start {
            continue;
        }
        // Fully selected constructs already contribute their delimiters.
        if range.start >= selection.start && range.end <= selection.end {
            continue;
        }
        let is_construct = matches!(
            event,
            Event::Start(
                Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Link { .. }
                    | Tag::Image { .. }
            ) | Event::Code(_)
        );
        if is_construct {
            ranges.push(range);
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_block(doc: &MarkdownDoc) -> &Block {
        doc.blocks.first().expect("expected at least one block")
    }

    #[test]
    fn empty_document_has_no_blocks() {
        let doc = parse("");
        assert!(doc.blocks.is_empty());
        assert_eq!(doc.source_len, 0);
        assert_eq!(doc.block_count(), 0);
    }

    #[test]
    fn reference_definitions_are_recorded_with_source_ranges() {
        let source = "[引用][ref] 与 [ref]\n\n[ref]: https://example.com/ref \"标题\"\n";
        let doc = parse(source);
        let definition = doc.reference_definitions().first().expect("definition");
        assert_eq!(definition.label, "ref");
        assert_eq!(definition.destination, "https://example.com/ref");
        assert_eq!(definition.title.as_deref(), Some("标题"));
        assert_eq!(
            source.get(definition.range.clone()),
            Some("[ref]: https://example.com/ref \"标题\"")
        );
        assert_eq!(
            doc.reference_definition_at(definition.range.start + 1),
            Some(definition)
        );
        assert!(doc.reference_definition_at(0).is_none());
    }

    #[test]
    fn definition_syntax_in_a_paragraph_continuation_is_not_a_definition() {
        let source = "foo\n[bar]: https://example.com\n";
        let doc = parse(source);
        assert!(doc.reference_definitions().is_empty());
        assert_eq!(doc.blocks.len(), 1);
        assert!(matches!(doc.blocks[0], Block::Paragraph { .. }));
    }

    #[test]
    fn footnote_references_are_numbered_in_first_reference_order() {
        let source = "alpha[^b] beta[^a] gamma[^b]\n\n[^a]: note a\n[^b]: note b\n";
        let doc = parse(source);
        let Block::Paragraph { runs, .. } = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        let refs: Vec<_> = runs
            .iter()
            .filter_map(|run| run.footnote.as_deref())
            .collect();
        assert_eq!(refs.len(), 3);
        assert_eq!((refs[0].label.as_str(), refs[0].number), ("b", 1));
        assert_eq!((refs[1].label.as_str(), refs[1].number), ("a", 2));
        assert_eq!((refs[2].label.as_str(), refs[2].number), ("b", 1));

        let definitions: Vec<_> = doc
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::FootnoteDefinition { label, number, .. } => Some((label.as_str(), *number)),
                _ => None,
            })
            .collect();
        assert_eq!(definitions, vec![("a", Some(2)), ("b", Some(1))]);
    }

    #[test]
    fn undefined_footnote_reference_stays_literal_text() {
        let source = "text[^missing] and [^used]\n\n[^used]: body\n";
        let doc = parse(source);
        let Block::Paragraph { runs, .. } = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(plain_text(runs), "text[^missing] and [^used]");
        let footnote_runs: Vec<_> = runs.iter().filter(|run| run.footnote.is_some()).collect();
        assert_eq!(footnote_runs.len(), 1);
        assert_eq!(footnote_runs[0].footnote.as_ref().unwrap().label, "used");
    }

    #[test]
    fn footnote_definition_prefix_excludes_the_body_and_whitespace() {
        let source = "[^a]: note\n";
        let doc = parse(source);
        let Block::FootnoteDefinition {
            label,
            number,
            prefix,
            blocks,
            ..
        } = &doc.blocks[0]
        else {
            panic!("expected footnote definition");
        };
        assert_eq!(label, "a");
        assert_eq!(*number, None);
        assert_eq!(source.get(prefix.clone()), Some("[^a]:"));
        assert_eq!(
            source.get(blocks[0].range()).map(str::trim_end),
            Some("note")
        );
    }

    #[test]
    fn reference_style_image_resolves_to_an_image_block() {
        let source = "![青子][青子链接]\n\n[青子链接]: ./picture.jpg\n";
        let doc = parse(source);
        let Block::Image {
            alt,
            destination,
            range,
            ..
        } = &doc.blocks[0]
        else {
            panic!("expected a resolved image block");
        };
        assert_eq!(alt, "青子");
        assert_eq!(destination, "./picture.jpg");
        assert_eq!(source.get(range.clone()), Some("![青子][青子链接]"));
        assert_eq!(doc.reference_definitions().len(), 1);
    }

    #[test]
    fn styled_markdown_keeps_resolved_footnote_references() {
        let source = "see[^a]\n\n[^a]: note\n";
        let doc = parse(source);
        let Block::Paragraph { runs, .. } = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(styled_markdown(runs), "see[^a]");
    }

    #[test]
    fn footnote_body_text_counts_as_document_text() {
        let source = "[^a]: note body\n";
        let doc = parse(source);
        let analysis = crate::core::analysis::analyze(&doc);
        assert!(analysis.stats.words > 0);
    }

    #[test]
    fn inline_construct_ranges_only_return_selected_or_crossing_constructs() {
        let source = "**a**`b` [c][ref]\n\n[ref]: https://example.com\n";
        let a = source.find('a').unwrap();
        assert_eq!(inline_construct_ranges(source, &(a..a + 1)), vec![0..5]);

        let b = source.find('b').unwrap();
        assert_eq!(inline_construct_ranges(source, &(b..b + 1)), vec![5..8]);

        let label = source.find('c').unwrap();
        let link = inline_construct_ranges(source, &(label..label + 1));
        assert_eq!(link.len(), 1);
        assert_eq!(source.get(link[0].clone()), Some("[c][ref]"));
    }

    #[test]
    fn heading_levels_and_ranges() {
        let source = "# one\n\n### three\n";
        let doc = parse(source);
        assert_eq!(doc.blocks.len(), 2);
        match &doc.blocks[0] {
            Block::Heading { level, runs, range } => {
                assert_eq!(*level, 1);
                assert_eq!(plain_text(runs), "one");
                assert_eq!(source[range.clone()].trim_end(), "# one");
            }
            other => panic!("unexpected block: {other:?}"),
        }
        match &doc.blocks[1] {
            Block::Heading { level, .. } => assert_eq!(*level, 3),
            other => panic!("unexpected block: {other:?}"),
        }
    }

    #[test]
    fn setext_headings_are_h1_and_h2() {
        let doc = parse("one\n===\n\ntwo\n---\n");
        assert!(matches!(doc.blocks[0], Block::Heading { level: 1, .. }));
        assert!(matches!(doc.blocks[1], Block::Heading { level: 2, .. }));
    }

    #[test]
    fn inline_styles_nest_and_runs_keep_source_ranges() {
        let source = "plain **bold *both*** and `code`\n";
        let doc = parse(source);
        let Block::Paragraph { runs, .. } = first_block(&doc) else {
            panic!("expected paragraph");
        };
        assert_eq!(plain_text(runs), "plain bold both and code");
        let both = runs
            .iter()
            .find(|run| run.text == "both")
            .expect("bold+italic run");
        assert!(both.bold && both.italic && !both.code);
        assert!(source[both.range.clone()].contains("both"));
        let code = runs.iter().find(|run| run.code).expect("code run");
        assert_eq!(code.text, "code");
    }

    #[test]
    fn links_are_classified_and_invalid_links_are_plain_text() {
        let doc = parse("[ok](https://example.com) [bad](javascript:alert(1)) [rel](docs/a.md)\n");
        let Block::Paragraph { runs, .. } = first_block(&doc) else {
            panic!("expected paragraph");
        };
        let ok = runs.iter().find(|run| run.text == "ok").expect("ok run");
        let ok = ok.link.as_ref().expect("external link");
        assert_eq!(ok.kind, LinkKind::External);
        assert_eq!(ok.destination.as_ref(), "https://example.com");
        assert!(
            runs.iter()
                .find(|run| run.text == "ok")
                .unwrap()
                .link_syntax
        );
        let bad = runs.iter().find(|run| run.text == "bad").expect("bad run");
        assert!(bad.link.is_none());
        assert!(bad.link_syntax, "rejected link syntax stays identifiable");
        let rel = runs.iter().find(|run| run.text == "rel").expect("rel run");
        let rel = rel.link.as_ref().expect("relative link is local");
        assert_eq!(rel.kind, LinkKind::Local);
        assert_eq!(rel.destination.as_ref(), "docs/a.md");
        assert!(
            runs.iter()
                .find(|run| run.text == "rel")
                .unwrap()
                .link_syntax
        );
    }

    #[test]
    fn standalone_image_keeps_alt_destination_and_title() {
        let doc = parse("![架构图](images/a.png \"图一\")\n");
        let Block::Image {
            alt,
            destination,
            title,
            raw_destination,
            ..
        } = first_block(&doc)
        else {
            panic!("expected image block: {:#?}", doc.blocks);
        };
        assert_eq!(alt, "架构图");
        assert_eq!(destination, "images/a.png");
        assert_eq!(title.as_deref(), Some("图一"));
        assert!(raw_destination.is_none());
    }

    #[test]
    fn styled_standalone_image_stays_a_styled_paragraph_run() {
        for (source, bold, strikethrough) in [
            ("**![alt](x.png)**", true, false),
            ("~~![alt](x.png)~~", false, true),
        ] {
            let doc = parse(source);
            let Block::Paragraph { runs, .. } = first_block(&doc) else {
                panic!(
                    "styled image must keep its inline style run: {:#?}",
                    doc.blocks
                );
            };
            assert_eq!(runs.len(), 1);
            let image = runs[0].image.as_ref().expect("image metadata");
            assert_eq!(image.alt, "alt");
            assert_eq!(runs[0].bold, bold);
            assert_eq!(runs[0].strikethrough, strikethrough);
        }
        let doc = parse("![alt](x.png)");
        assert!(matches!(first_block(&doc), Block::Image { .. }));
    }

    #[test]
    fn windows_drive_image_keeps_the_raw_backslash_destination() {
        let doc = parse(r"![a](C:\tmp\.hidden\a.png)");
        let Block::Image {
            destination,
            raw_destination,
            ..
        } = first_block(&doc)
        else {
            panic!("expected image block: {:#?}", doc.blocks);
        };
        // CommonMark consumes the backslash before `.` as an escape.
        assert_eq!(destination, r"C:\tmp.hidden\a.png");
        assert_eq!(raw_destination.as_deref(), Some(r"C:\tmp\.hidden\a.png"));

        let doc = parse(r#"![a](<C:\My Files\.hidden\a.png> "标题")"#);
        let Block::Image {
            destination,
            raw_destination,
            title,
            ..
        } = first_block(&doc)
        else {
            panic!("expected image block: {:#?}", doc.blocks);
        };
        assert_eq!(destination, r"C:\My Files.hidden\a.png");
        assert_eq!(
            raw_destination.as_deref(),
            Some(r"C:\My Files\.hidden\a.png")
        );
        assert_eq!(title.as_deref(), Some("标题"));
    }

    #[test]
    fn inline_image_becomes_literal_placeholder() {
        let doc = parse("before ![alt](x.png) after\n");
        let Block::Paragraph { runs, .. } = first_block(&doc) else {
            panic!("expected paragraph");
        };
        assert_eq!(plain_text(runs), "before [图片: alt] after");
    }

    #[test]
    fn code_blocks_keep_language_and_text() {
        let doc = parse("```rust\nfn main() {\n    run();\n}\n```\n");
        let Block::CodeBlock {
            language,
            text,
            range,
        } = first_block(&doc)
        else {
            panic!("expected code block");
        };
        assert_eq!(language.as_deref(), Some("rust"));
        assert_eq!(text, "fn main() {\n    run();\n}");
        assert!(range.end > range.start);
    }

    #[test]
    fn block_quote_and_nested_list_keep_children() {
        let doc = parse("> quote\n>\n> > nested\n\n- a\n  - b\n");
        assert!(matches!(&doc.blocks[0], Block::BlockQuote { blocks, .. } if blocks.len() == 2));
        let Block::List { items, tight, .. } = &doc.blocks[1] else {
            panic!("expected list");
        };
        assert!(*tight);
        assert_eq!(items.len(), 1);
        assert!(matches!(items[0].blocks.get(1), Some(Block::List { .. })));
    }

    #[test]
    fn loose_list_is_not_tight() {
        let doc = parse("- a\n\n- b\n");
        let Block::List { tight, .. } = first_block(&doc) else {
            panic!("expected list");
        };
        assert!(!tight);
    }

    #[test]
    fn task_items_capture_checked_state() {
        let doc = parse("- [ ] todo\n- [x] done\n");
        let Block::List { items, .. } = first_block(&doc) else {
            panic!("expected list");
        };
        assert_eq!(items[0].task, Some(false));
        assert_eq!(items[1].task, Some(true));
    }

    #[test]
    fn table_alignment_header_and_rows() {
        let doc = parse("| a | b |\n| :- | -: |\n| 1 | 2 |\n");
        let Block::Table {
            alignments,
            header,
            rows,
            ..
        } = first_block(&doc)
        else {
            panic!("expected table");
        };
        assert_eq!(alignments, &[TableAlignment::Left, TableAlignment::Right]);
        assert_eq!(header.len(), 2);
        assert_eq!(plain_text(&header[0].runs), "a");
        assert_eq!(rows.len(), 1);
        assert_eq!(plain_text(&rows[0][1].runs), "2");
    }

    #[test]
    fn prose_directly_under_a_table_is_a_paragraph() {
        let source = "| a | b |\n|---|---|\n| A | B |\n**test**：内容。\nsecond line\n";
        let doc = parse(source);
        let Block::Table { rows, range, .. } = first_block(&doc) else {
            panic!("expected table");
        };
        assert_eq!(*range, 0..30);
        assert_eq!(rows.len(), 1);
        let Block::Paragraph { runs, range } = &doc.blocks[1] else {
            panic!("expected paragraph: {:#?}", doc.blocks);
        };
        assert_eq!(*range, 30..63);
        assert_eq!(plain_text(runs), "test：内容。\nsecond line");
        assert!(runs[0].bold);
        assert_eq!(doc.blocks.len(), 2);
    }

    #[test]
    fn body_rows_with_pipes_stay_in_the_table() {
        let doc = parse("a | b\n--- | ---\n1 | 2\n3 | 4\n");
        let Block::Table { rows, range, .. } = first_block(&doc) else {
            panic!("expected table");
        };
        assert_eq!(*range, 0..28);
        assert_eq!(rows.len(), 2);
        assert_eq!(doc.blocks.len(), 1);
    }

    #[test]
    fn raw_html_is_literal_text() {
        let doc = parse("<script>alert(1)</script>\n\ntext <b>inline</b>\n");
        let Block::RawHtml { text, .. } = first_block(&doc) else {
            panic!("expected raw html: {:#?}", doc.blocks);
        };
        assert!(text.contains("<script>"));
        let Block::Paragraph { runs, .. } = &doc.blocks[1] else {
            panic!("expected paragraph");
        };
        assert!(plain_text(runs).contains("<b>inline</b>"));
    }

    #[test]
    fn malformed_markdown_does_not_panic() {
        for source in [
            "**unclosed",
            "`unclosed",
            "[text](https://example.com",
            "![alt](x.png",
            "| a | b |\n| --- |\n| 1 | 2 | 3 |",
            "```rust\nfn main() {}\n",
            "> ",
            "",
        ] {
            let doc = parse(source);
            assert_eq!(doc.source_len, source.len());
        }
    }

    #[test]
    fn all_ranges_are_char_boundaries() {
        let source = "# 中文 😀 **粗体**\n\n> 引用\n\n- [x] 任务\n";
        let doc = parse(source);
        fn check(source: &str, range: &std::ops::Range<usize>) {
            assert!(range.start <= range.end);
            assert!(range.end <= source.len());
            assert!(source.is_char_boundary(range.start));
            assert!(source.is_char_boundary(range.end));
        }
        fn walk(source: &str, blocks: &[Block]) {
            for block in blocks {
                check(source, &block.range());
                match block {
                    Block::BlockQuote { blocks, .. } => walk(source, blocks),
                    Block::List { items, .. } => {
                        for item in items {
                            check(source, &item.range);
                            walk(source, &item.blocks);
                        }
                    }
                    Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
                        for run in runs {
                            check(source, &run.range);
                        }
                    }
                    Block::Table { header, rows, .. } => {
                        for cell in header {
                            check(source, &cell.range);
                            for run in &cell.runs {
                                check(source, &run.range);
                            }
                        }
                        for row in rows {
                            for cell in row {
                                check(source, &cell.range);
                                for run in &cell.runs {
                                    check(source, &run.range);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        walk(source, &doc.blocks);
    }

    #[test]
    fn soft_break_is_a_visible_newline() {
        let doc = parse(
            "first
second
",
        );
        let Block::Paragraph { runs, .. } = first_block(&doc) else {
            panic!("expected paragraph");
        };
        assert_eq!(
            plain_text(runs),
            "first
second"
        );
    }

    #[test]
    fn smart_punctuation_stays_disabled() {
        let doc = parse("\"quotes\" -- dash ...\n");
        let Block::Paragraph { runs, .. } = first_block(&doc) else {
            panic!("expected paragraph");
        };
        assert_eq!(plain_text(runs), "\"quotes\" -- dash ...");
    }

    #[test]
    fn reconstruction_escapes_literal_markup() {
        let doc = parse("**bold** and <script>alert(1)</script>\n");
        let Block::Paragraph { runs, .. } = first_block(&doc) else {
            panic!("expected paragraph");
        };
        let markdown = styled_markdown(runs);
        assert!(markdown.contains("\\<script\\>"));
        assert!(markdown.contains("**bold**"));
    }
}
