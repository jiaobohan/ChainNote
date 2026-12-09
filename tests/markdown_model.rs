//! M5 Markdown model integration tests: fixture snapshots and safety rules.

use std::fs;

use chainnote::core::markdown::{
    Block, LinkKind, MarkdownDoc, is_allowed_link, parse, plain_text, styled_markdown,
};

const FIXTURES: &[&str] = &[
    "kitchen-sink",
    "headings",
    "emphasis",
    "lists",
    "tables",
    "code",
    "links-images",
    "html-raw",
    "cjk-emoji",
    "malformed",
];

fn fixture(name: &str) -> String {
    fs::read_to_string(format!("fixtures/markdown/{name}.md"))
        .unwrap_or_else(|error| panic!("missing fixture {name}: {error}"))
}

fn walk_inline_blocks(
    doc: &MarkdownDoc,
    mut f: impl FnMut(&[chainnote::core::markdown::StyledRun]),
) {
    fn walk(blocks: &[Block], f: &mut impl FnMut(&[chainnote::core::markdown::StyledRun])) {
        for block in blocks {
            match block {
                Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => f(runs),
                Block::BlockQuote { blocks, .. } => walk(blocks, f),
                Block::List { items, .. } => {
                    for item in items {
                        walk(&item.blocks, f);
                    }
                }
                Block::Table { header, rows, .. } => {
                    for cell in header {
                        f(&cell.runs);
                    }
                    for row in rows {
                        for cell in row {
                            f(&cell.runs);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    walk(&doc.blocks, &mut f);
}

#[test]
fn fixtures_snapshot() {
    for name in FIXTURES {
        let source = fixture(name);
        let doc = parse(&source);
        insta::assert_snapshot!(*name, doc.debug_text());
    }
}

#[test]
fn fixture_ranges_are_valid() {
    for name in FIXTURES {
        let source = fixture(name);
        let doc = parse(&source);
        assert_eq!(doc.source_len, source.len(), "{name}");
        fn check(source: &str, range: &std::ops::Range<usize>, name: &str) {
            assert!(range.start <= range.end, "{name}: {range:?}");
            assert!(range.end <= source.len(), "{name}: {range:?}");
            assert!(source.is_char_boundary(range.start), "{name}: {range:?}");
            assert!(source.is_char_boundary(range.end), "{name}: {range:?}");
        }
        walk_inline_blocks(&doc, |runs| {
            for run in runs {
                check(&source, &run.range, name);
            }
        });
        for definition in doc.reference_definitions() {
            check(&source, &definition.range, name);
            assert!(
                source
                    .get(definition.range.clone())
                    .is_some_and(|text| text.starts_with('[') && text.contains("]:")),
                "{name}: definition range must cover `[label]:`"
            );
        }
    }
}

#[test]
fn fixtures_never_emit_unsafe_links() {
    for name in FIXTURES {
        let doc = parse(&fixture(name));
        walk_inline_blocks(&doc, |runs| {
            for run in runs {
                if let Some(link) = &run.link {
                    match link.kind {
                        LinkKind::External => assert!(
                            is_allowed_link(link.destination.as_ref()),
                            "{name}: unsafe external link {link:?}"
                        ),
                        LinkKind::Local => assert!(
                            !link.destination.starts_with('#')
                                && !link.destination.starts_with("//")
                                && !link.destination.starts_with(r"\\")
                                && !link.destination.contains('\0'),
                            "{name}: unsafe local link {link:?}"
                        ),
                        LinkKind::Anchor => assert!(
                            link.fragment.is_some()
                                && !link.destination.contains('\0')
                                && !link.destination.chars().any(char::is_control),
                            "{name}: unsafe anchor link {link:?}"
                        ),
                    }
                }
            }
        });
    }
}

#[test]
fn raw_html_fixture_is_text_only() {
    let source = fixture("html-raw");
    let doc = parse(&source);
    let debug = doc.debug_text();
    assert!(debug.contains("<script>"));
    assert!(debug.contains("onerror"));
    assert!(
        doc.blocks
            .iter()
            .any(|block| matches!(block, Block::RawHtml { .. }))
    );
}

#[test]
fn styled_runs_reconstruct_into_slint_styled_text() {
    for name in FIXTURES {
        let doc = parse(&fixture(name));
        walk_inline_blocks(&doc, |runs| {
            let markdown = styled_markdown(runs);
            if markdown.is_empty() {
                return;
            }
            if let Err(error) = slint::StyledText::from_markdown(&markdown) {
                panic!("{name}: invalid reconstructed markdown {markdown:?}: {error}");
            }
        });
    }
}

#[test]
fn heading_plain_text_matches_source_without_markers() {
    let doc = parse(&fixture("headings"));
    let headings: Vec<_> = doc
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading { level, runs, .. } => Some((*level, plain_text(runs))),
            _ => None,
        })
        .collect();
    assert_eq!(headings[0], (1, "ATX 一级标题".to_owned()));
    assert_eq!(headings[6], (1, "Setext 一级标题".to_owned()));
    assert_eq!(headings[7], (2, "Setext 二级标题".to_owned()));
    assert!(
        headings
            .iter()
            .any(|(_, text)| text.contains("强调") && text.contains("代码"))
    );
}

#[test]
fn empty_fixture_document_is_stable() {
    let doc = parse("");
    assert!(doc.blocks.is_empty());
    assert_eq!(doc.debug_text(), "source_len=0\n");
}
