//! Document analysis for M7: outline extraction and writing statistics.
//!
//! Both algorithms operate on the stable Markdown model from
//! [`super::markdown`]. They never touch the filesystem or UI, and the outline
//! keeps source byte ranges so the editor can jump without rewriting text.

use std::collections::HashSet;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::markdown::{Block, MarkdownDoc, StyledRun, plain_text};

/// One generated heading anchor.
///
/// IDs follow the GitHub-style slug rule so links keep working when the same
/// Markdown is viewed in other tools. Duplicate headings get a `-1`, `-2`, …
/// suffix in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingAnchor {
    pub id: String,
    /// Heading text after inline Markdown is removed.
    pub text: String,
    /// Heading level 1..=6.
    pub level: u8,
    /// Source byte offset of the start of the heading block.
    pub source_start: usize,
}

/// One heading in the document outline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    /// Heading level 1..=6.
    pub level: u8,
    /// Heading text with inline Markdown removed; empty headings use an empty string
    /// and the UI supplies its localized placeholder.
    pub text: String,
    /// Source byte range of the complete heading block.
    pub source_range: Range<usize>,
}

/// Word/reading-time statistics for the Markdown plain text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextStats {
    /// Unicode words plus one per CJK character.
    pub words: usize,
    /// `ceil(words / 200)`, matching the M7 reading-time rule.
    pub reading_minutes: usize,
}

/// Complete M7 analysis result for one document revision.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentAnalysis {
    pub outline: Vec<OutlineItem>,
    pub stats: TextStats,
}

/// Analyze a parsed Markdown document once for the UI's debounced metadata.
pub fn analyze(doc: &MarkdownDoc) -> DocumentAnalysis {
    DocumentAnalysis {
        outline: outline(doc),
        stats: stats(doc),
    }
}

/// Parse and analyze Markdown source.
pub fn analyze_source(source: &str) -> DocumentAnalysis {
    analyze(&super::markdown::parse(source))
}

/// Incremental outline and word-count cache for one document revision.
///
/// The cache stores one entry per top-level parsed block in parallel arrays so
/// shifting block offsets after an edit only touches compact `usize` runs.
/// Local edits replace only the blocks covered by the edit window; documents
/// with global definitions (link references or footnotes) and windows that
/// cannot be repaired exactly return `false` so callers fall back to a full
/// analysis.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnalysisCache {
    starts: Vec<usize>,
    ends: Vec<usize>,
    words_per_block: Vec<usize>,
    /// Outline items whose `source_range` is relative to the block start.
    outlines: Vec<Vec<OutlineItem>>,
    words: usize,
    has_global_definitions: bool,
}

impl AnalysisCache {
    pub fn from_doc(doc: &MarkdownDoc) -> Self {
        let has_global_definitions =
            !doc.reference_definitions().is_empty() || blocks_have_footnotes(&doc.blocks);
        let body_start = doc.body_start();
        let mut starts = Vec::with_capacity(doc.blocks.len());
        let mut ends = Vec::with_capacity(doc.blocks.len());
        let mut words_per_block = Vec::with_capacity(doc.blocks.len());
        let mut outlines = Vec::with_capacity(doc.blocks.len());
        let mut words = 0usize;
        for block in &doc.blocks {
            if block.range().start < body_start {
                continue;
            }
            let block_words = block_words(block);
            let range = block.range();
            let mut outline = Vec::new();
            collect_block_outline(block, range.start, &mut outline);
            words += block_words;
            starts.push(range.start);
            ends.push(range.end);
            words_per_block.push(block_words);
            outlines.push(outline);
        }
        Self {
            starts,
            ends,
            words_per_block,
            outlines,
            words,
            has_global_definitions,
        }
    }

    /// Materialize the complete analysis for the cached revision.
    pub fn analysis(&self) -> DocumentAnalysis {
        let mut outline = Vec::new();
        for (index, start) in self.starts.iter().enumerate() {
            for item in &self.outlines[index] {
                outline.push(OutlineItem {
                    level: item.level,
                    text: item.text.clone(),
                    source_range: (start + item.source_range.start)
                        ..(start + item.source_range.end),
                });
            }
        }
        DocumentAnalysis {
            outline,
            stats: TextStats {
                words: self.words,
                reading_minutes: self.words.div_ceil(200),
            },
        }
    }

    /// Replace the cached blocks inside one source window.
    ///
    /// `old_start`/`old_len` describe the old window slice (including the
    /// trailing newline separator when one follows the window);
    /// `new_source` is that slice with the edit applied and `new_doc` is its
    /// standalone parse. Returns `false` when the cache must be discarded.
    pub fn apply_window(
        &mut self,
        old_start: usize,
        old_len: usize,
        new_source: &str,
        new_doc: &MarkdownDoc,
    ) -> bool {
        if self.has_global_definitions
            || new_doc.front_matter().is_some()
            || !new_doc.reference_definitions().is_empty()
            || blocks_have_footnotes(&new_doc.blocks)
        {
            return false;
        }
        if super::markdown::front_matter_range(new_source).is_some() {
            return false;
        }
        if !blocks_supported_for_window(&new_doc.blocks) {
            return false;
        }
        if new_doc
            .blocks
            .last()
            .is_some_and(|block| matches!(block, Block::CodeBlock { .. } | Block::RawHtml { .. }))
        {
            let probe = super::markdown::parse(&format!("{new_source}\n\nAnalysisProbe"));
            if probe.blocks.last().is_some_and(|block| {
                matches!(block, Block::CodeBlock { .. } | Block::RawHtml { .. })
            }) {
                return false;
            }
        }
        let old_end = old_start + old_len;
        let first = self.starts.partition_point(|&start| start < old_start);
        if first > 0 && self.ends[first - 1] > old_start {
            return false;
        }
        let mut end = first;
        while end < self.starts.len() && self.starts[end] < old_end {
            if self.ends[end] > old_end {
                return false;
            }
            end += 1;
        }
        let removed_words: usize = self.words_per_block[first..end].iter().sum();
        let body_start = new_doc.body_start();
        let mut new_starts = Vec::with_capacity(new_doc.blocks.len());
        let mut new_ends = Vec::with_capacity(new_doc.blocks.len());
        let mut new_words = Vec::with_capacity(new_doc.blocks.len());
        let mut new_outlines = Vec::with_capacity(new_doc.blocks.len());
        let mut added_words = 0usize;
        for block in &new_doc.blocks {
            if block.range().start < body_start {
                continue;
            }
            let relative = block.range();
            if relative.end > new_source.len() {
                return false;
            }
            let words = block_words(block);
            let mut outline = Vec::new();
            collect_block_outline(block, relative.start, &mut outline);
            added_words += words;
            new_starts.push(old_start + relative.start);
            new_ends.push(old_start + relative.end);
            new_words.push(words);
            new_outlines.push(outline);
        }
        let byte_delta = new_source.len() as isize - old_len as isize;
        if byte_delta != 0 {
            for start in &mut self.starts[end..] {
                *start = (*start as isize + byte_delta) as usize;
            }
            for end_offset in &mut self.ends[end..] {
                *end_offset = (*end_offset as isize + byte_delta) as usize;
            }
        }
        self.starts.splice(first..end, new_starts);
        self.ends.splice(first..end, new_ends);
        self.words_per_block.splice(first..end, new_words);
        self.outlines.splice(first..end, new_outlines);
        self.words = self.words - removed_words + added_words;
        true
    }
}

fn blocks_have_footnotes(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match block {
        Block::FootnoteDefinition { .. } => true,
        Block::BlockQuote { blocks, .. } => blocks_have_footnotes(blocks),
        Block::List { items, .. } => items.iter().any(|item| blocks_have_footnotes(&item.blocks)),
        _ => false,
    })
}

fn blocks_supported_for_window(blocks: &[Block]) -> bool {
    blocks.iter().all(|block| match block {
        Block::BlockQuote { blocks, .. } => blocks_supported_for_window(blocks),
        Block::List { items, .. } => items
            .iter()
            .all(|item| blocks_supported_for_window(&item.blocks)),
        Block::FootnoteDefinition { .. } => false,
        _ => true,
    })
}

/// Word contribution of one block, matching [`preview_text`] + [`count_words`].
///
/// Runs inside one block are concatenated without separators before counting,
/// so a word split across inline style runs stays one word.
fn block_words(block: &Block) -> usize {
    let mut text = String::new();
    push_blocks(std::slice::from_ref(block), 0, &mut text);
    count_words(&text)
}

/// Collect outline headings under one top-level block, keeping ranges relative
/// to `block_base` so shifting a top-level block needs only one range update.
///
/// Delegates to [`collect_headings`] so incremental caches always match the
/// full outline traversal.
fn collect_block_outline(block: &Block, block_base: usize, out: &mut Vec<OutlineItem>) {
    collect_headings(std::slice::from_ref(block), block_base, block_base, out);
}

/// Flatten heading runs into the single-line text used by outline rows and
/// link suggestions. A multi-line Setext heading keeps its soft/hard line
/// breaks in the parsed runs; turning each break into one space keeps the
/// label on one line and matches how Markdown renders soft breaks as spaces.
fn heading_text(runs: &[StyledRun]) -> String {
    plain_text(runs).replace('\n', " ")
}

/// Extract document outline headings in source order.
///
/// Headings inside block quotes and list items are included because the
/// Markdown model treats them as ordinary document-order headings. Leading
/// YAML front matter is not prose: the parser turns its `#` comments and
/// Setext-looking closing fence into headings, so everything inside the
/// metadata block is skipped.
pub fn outline(doc: &MarkdownDoc) -> Vec<OutlineItem> {
    let mut items = Vec::new();
    collect_headings(&doc.blocks, doc.body_start(), 0, &mut items);
    items
}

/// Generate GitHub-style heading anchors for the whole document.
///
/// Uses the same heading traversal as [`outline`] so quoted/nested headings
/// get stable IDs and the duplicate suffixes match the displayed outline.
pub fn heading_anchors(doc: &MarkdownDoc) -> Vec<HeadingAnchor> {
    let mut items = Vec::new();
    collect_headings(&doc.blocks, doc.body_start(), 0, &mut items);
    let mut used = HashSet::new();
    items
        .into_iter()
        .filter_map(|item| {
            let base = slugify_heading(&item.text);
            if base.is_empty() {
                return None;
            }
            let mut id = base.clone();
            let mut suffix = 1usize;
            while !used.insert(id.clone()) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            Some(HeadingAnchor {
                id,
                text: item.text,
                level: item.level,
                source_start: item.source_range.start,
            })
        })
        .collect()
}

/// Normalize heading text or a decoded fragment with the shared slug rule.
///
/// GitHub-style behavior: lowercase, trim surrounding whitespace, turn every
/// whitespace character into `-`, keep Unicode letters/numbers plus `_` and
/// `-`, and drop other punctuation. The result is idempotent, so applying it to
/// an already-generated ID leaves the ID unchanged.
pub fn slugify_heading(text: &str) -> String {
    let mut slug = String::with_capacity(text.len());
    for character in text.trim().chars() {
        if character.is_whitespace() {
            slug.push('-');
        } else if character == '-' || character == '_' || character.is_alphanumeric() {
            slug.extend(character.to_lowercase());
        }
    }
    slug
}

/// Resolve a percent-decoded fragment to a heading source offset.
///
/// An empty fragment means the top of the document. A non-empty fragment is
/// normalized through [`slugify_heading`] before lookup, so `#Hello%20World`
/// and `#hello-world` match the same heading.
pub fn resolve_anchor(anchors: &[HeadingAnchor], fragment: &str) -> Option<usize> {
    if fragment.is_empty() {
        return Some(0);
    }
    let slug = slugify_heading(fragment);
    if slug.is_empty() {
        return None;
    }
    anchors
        .iter()
        .find(|anchor| anchor.id == slug)
        .map(|anchor| anchor.source_start)
}

/// Whether a heading should appear in the link dialog's suggestion list.
///
/// `query` is already percent-decoded. An empty query matches every heading;
/// otherwise the heading text, generated ID, and normalized slug are all
/// considered so users can type either the visible title or the anchor.
pub fn heading_matches(heading: &HeadingAnchor, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let query = query.to_lowercase();
    let slug = slugify_heading(query.as_str());
    heading.text.to_lowercase().contains(&query)
        || heading.id.to_lowercase().contains(&query)
        || (!slug.is_empty() && heading.id.contains(&slug))
}

/// Parse source on demand and resolve a percent-decoded fragment.
///
/// Anchor generation is not part of the debounced outline/word-count pass: a
/// 10 MB document should not pay for slug generation on every typing pause.
/// The cost is paid only when the user follows an anchor link.
pub fn anchor_offset(source: &str, fragment: &str) -> Option<usize> {
    if fragment.is_empty() {
        return Some(0);
    }
    if slugify_heading(fragment).is_empty() {
        return None;
    }
    let doc = super::markdown::parse(source);
    resolve_anchor(&heading_anchors(&doc), fragment)
}

fn collect_headings(blocks: &[Block], body_start: usize, base: usize, out: &mut Vec<OutlineItem>) {
    for block in blocks {
        if block.range().start < body_start {
            continue;
        }
        match block {
            Block::Heading { level, runs, range } => {
                let text = heading_text(runs);
                out.push(OutlineItem {
                    level: *level,
                    text,
                    source_range: (range.start - base)..(range.end - base),
                });
            }
            Block::BlockQuote { blocks, .. } => {
                collect_headings(blocks, body_start, base, out);
            }
            Block::List { items, .. } => {
                for item in items {
                    collect_headings(&item.blocks, body_start, base, out);
                }
            }
            _ => {}
        }
    }
}

/// Last heading whose source range starts at or before `cursor`.
///
/// Returns `None` before the first heading. This is the single implementation
/// used by the UI's "current section" highlight.
pub fn active_outline_index(items: &[OutlineItem], cursor: usize) -> Option<usize> {
    items
        .iter()
        .rposition(|item| item.source_range.start <= cursor)
}

/// Whether an outline heading has any deeper headings immediately after it.
pub fn heading_has_children(items: &[OutlineItem], index: usize) -> bool {
    let Some(item) = items.get(index) else {
        return false;
    };
    items
        .get(index + 1)
        .is_some_and(|next| next.level > item.level)
}

/// Flatten the outline while hiding the children of collapsed headings.
///
/// `collapsed` is indexed by the original outline index. A collapsed heading
/// hides every following heading with a deeper level until the next heading at
/// the same or a shallower level; nested collapsed sections work naturally.
pub fn visible_outline_indices(items: &[OutlineItem], collapsed: &[bool]) -> Vec<usize> {
    let mut visible = Vec::new();
    let mut hidden_below: Option<u8> = None;
    for (index, item) in items.iter().enumerate() {
        if let Some(level) = hidden_below {
            if item.level > level {
                continue;
            }
            hidden_below = None;
        }
        visible.push(index);
        if collapsed.get(index).copied().unwrap_or(false) && heading_has_children(items, index) {
            hidden_below = Some(item.level);
        }
    }
    visible
}

/// Preview plain text: Markdown markers are excluded, code block content and
/// image alt text are included. Raw HTML blocks are excluded because Wysiwyg
/// renders them as read-only placeholders, not prose. Leading YAML front matter
/// is metadata and contributes no words to the preview or statistics.
pub fn preview_text(doc: &MarkdownDoc) -> String {
    let mut text = String::new();
    push_blocks(&doc.blocks, doc.body_start(), &mut text);
    text
}

fn push_blocks(blocks: &[Block], body_start: usize, out: &mut String) {
    for block in blocks {
        if block.range().start < body_start {
            continue;
        }
        match block {
            Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
                push_runs(runs, out);
                out.push('\n');
            }
            Block::CodeBlock { text, .. } => {
                out.push_str(text);
                out.push('\n');
            }
            Block::BlockQuote { blocks, .. } => push_blocks(blocks, body_start, out),
            Block::FootnoteDefinition { blocks, .. } => push_blocks(blocks, body_start, out),
            Block::List { items, .. } => {
                for item in items {
                    push_blocks(&item.blocks, body_start, out);
                }
            }
            Block::Table { header, rows, .. } => {
                for cell in header {
                    push_runs(&cell.runs, out);
                    out.push(' ');
                }
                out.push('\n');
                for row in rows {
                    for cell in row {
                        push_runs(&cell.runs, out);
                        out.push(' ');
                    }
                    out.push('\n');
                }
            }
            Block::Image { alt, .. } => {
                if !alt.is_empty() {
                    out.push_str(alt);
                    out.push('\n');
                }
            }
            Block::Rule { .. } | Block::RawHtml { .. } => {}
        }
    }
}

fn push_runs(runs: &[StyledRun], out: &mut String) {
    for run in runs {
        out.push_str(&run.text);
    }
    out.push(' ');
}

/// Count words with Unicode word boundaries and CJK-per-character rules.
///
/// A word that contains CJK characters contributes one count per CJK character
/// plus one for any remaining non-CJK run. This makes `你好`, `hello`, and
/// `你好world` count as 2, 1, and 3 respectively.
pub fn count_words(text: &str) -> usize {
    text.unicode_words()
        .map(|word| {
            let mut cjk = 0usize;
            let mut has_other = false;
            for character in word.chars() {
                if is_cjk(character) {
                    cjk += 1;
                } else {
                    has_other = true;
                }
            }
            cjk + usize::from(has_other)
        })
        .sum()
}

/// Compute word count and reading time for a parsed document.
pub fn stats(doc: &MarkdownDoc) -> TextStats {
    let words = count_words(&preview_text(doc));
    TextStats {
        words,
        reading_minutes: words.div_ceil(200),
    }
}

/// CJK scripts counted per character. Emoji and punctuation are not CJK.
fn is_cjk(character: char) -> bool {
    matches!(character as u32,
        0x3040..=0x30FF     // Hiragana / Katakana
        | 0x3400..=0x4DBF   // CJK Extension A
        | 0x4E00..=0x9FFF   // CJK Unified Ideographs
        | 0xAC00..=0xD7AF   // Hangul syllables
        | 0xF900..=0xFAFF   // CJK Compatibility Ideographs
        | 0x20000..=0x2FA1F // CJK Extensions B-F / compatibility supplement
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::core::markdown;
    use crate::core::wysiwyg::{FontMetrics, WysiwygLayout};

    fn apply_cache_edit(
        source: &mut String,
        layout: &mut WysiwygLayout,
        cache: &mut AnalysisCache,
        range: Range<usize>,
        replacement: &str,
    ) -> bool {
        let window = layout.analysis_edit_window(&range, replacement);
        if layout
            .apply_local_edit(range.clone(), replacement)
            .is_none()
        {
            return false;
        }
        source.replace_range(range, replacement);
        let Some(window) = window else {
            return false;
        };
        let doc = markdown::parse(&window.new_source);
        assert!(
            cache.apply_window(window.start, window.old_len, &window.new_source, &doc),
            "window cache update must succeed for {source:?}"
        );
        assert_eq!(cache.analysis(), analyze_source(source));
        true
    }

    #[test]
    fn analysis_cache_from_doc_matches_full_analysis() {
        let sources = [
            "# One\n\npara **bold** and *em*\n\n- item\n- second\n\n> quote\n\n```\ncode line\n```\n",
            "| a | b |\n| - | - |\n| 1 | 2 |\n\ntail\n",
            "text\n\n<div>raw</div>\n\n[ref]: https://example.com\n\nsee [ref] and [^a]\n\n[^a]: note body\n",
            "---\ntitle: meta\n---\n\n# Heading\n\nBody words here.\n",
            "Setext\n===\n\n![alt text](x.png)\n",
            "First line\nsecond line\n---\n\ntail\n",
            "> ## Quoted heading\n>\n> quote body\n",
        ];
        for source in sources {
            let doc = markdown::parse(source);
            let cache = AnalysisCache::from_doc(&doc);
            assert_eq!(
                cache.analysis(),
                analyze_source(source),
                "source {source:?}"
            );
        }
    }

    #[test]
    fn random_cache_edits_match_full_analysis_when_accepted() {
        fn next(seed: &mut u64) -> u64 {
            *seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *seed >> 33
        }
        let sources = [
            "# heading\n\nbody **bold** text\n\ntail\n",
            "- item one\n- item two\n\n> quote\n\npara\n",
            "| a | b |\n| - | - |\n| 1 | 2 |\n\ntail\n",
            "```\ncode line\n```\n\npara\n",
            "---\ntitle: meta\n---\n\n# body heading\n\ntext\n",
            "raw <div>x</div>\n\n[ref]: https://example.com\n\nsee [ref]\n",
        ];
        let replacements = [
            "*", "**", "[", "]", "~", "_", "#", "\\", "|", "=", "!", "<", "\n", "\n\n", " ", "x",
            "中", "- ", "> ",
        ];
        let mut seed = 0x5eed_cafe_u64;
        for source in sources {
            let mut source = source.to_owned();
            let doc = markdown::parse(&source);
            let mut layout = WysiwygLayout::build(&source, &doc);
            let mut cache = AnalysisCache::from_doc(&doc);
            for _ in 0..80 {
                if source.is_empty() {
                    break;
                }
                let boundaries: Vec<usize> = source
                    .char_indices()
                    .map(|(index, _)| index)
                    .chain(std::iter::once(source.len()))
                    .collect();
                let a_index = (next(&mut seed) as usize) % boundaries.len();
                let b_index = (a_index + (next(&mut seed) as usize % 3)).min(boundaries.len() - 1);
                let a = boundaries[a_index];
                let b = boundaries[b_index];
                let replacement = replacements[(next(&mut seed) as usize) % replacements.len()];
                let window = layout.analysis_edit_window(&(a..b), replacement);
                let mut edited = source.clone();
                edited.replace_range(a..b, replacement);
                if layout.apply_local_edit(a..b, replacement).is_some() {
                    source = edited;
                    if let Some(window) = window {
                        let window_doc = markdown::parse(&window.new_source);
                        if cache.apply_window(
                            window.start,
                            window.old_len,
                            &window.new_source,
                            &window_doc,
                        ) {
                            assert_eq!(
                                cache.analysis(),
                                analyze_source(&source),
                                "source {source:?}"
                            );
                        } else {
                            cache = AnalysisCache::from_doc(&markdown::parse(&source));
                        }
                    } else {
                        cache = AnalysisCache::from_doc(&markdown::parse(&source));
                    }
                } else {
                    source = edited;
                    let doc = markdown::parse(&source);
                    layout = WysiwygLayout::build_owned(&source, doc.clone());
                    cache = AnalysisCache::from_doc(&doc);
                }
            }
        }
    }

    #[test]
    fn analysis_cache_tracks_local_edits_like_full_analysis() {
        let mut source = String::from(
            "# Title\n\npara **bold** and `code`\n\n- item one\n- item two\n\n> quote\n\n> ## quoted heading\n\n```\ncode line\n```\n\ntail\n",
        );
        let mut layout = WysiwygLayout::build(&source, &markdown::parse(&source));
        let mut cache = AnalysisCache::from_doc(&markdown::parse(&source));
        assert_eq!(cache.analysis(), analyze_source(&source));

        // Deterministic sequence with recalculated offsets after each edit.
        for needle in ["Title", "bold", "item one", "quote", "code line", "tail"] {
            let at = source.find(needle).unwrap();
            assert!(apply_cache_edit(
                &mut source,
                &mut layout,
                &mut cache,
                at..at,
                "*"
            ));
        }
        assert_eq!(cache.analysis(), analyze_source(&source));

        // Deleting text inside a paragraph and splitting it with a newline.
        let at = source.find("para").unwrap() + 2;
        assert!(apply_cache_edit(
            &mut source,
            &mut layout,
            &mut cache,
            at..at,
            "\n"
        ));
        assert_eq!(
            cache.analysis().stats.words,
            analyze_source(&source).stats.words
        );
        assert!(cache.analysis().stats.words > 0);
        let _ = FontMetrics::default();
    }

    fn outline_of(source: &str) -> Vec<OutlineItem> {
        outline(&super::super::markdown::parse(source))
    }

    #[test]
    fn outline_covers_atx_setext_quotes_and_ignores_code() {
        let source = "\
# One
## Two **bold** and `code`
Setext H1
=========
> # quoted

> > ## nested quote

> - ### quoted list
```md
# not a heading
```
List item
- ### nested heading
";
        let items = outline_of(source);
        let levels: Vec<u8> = items.iter().map(|item| item.level).collect();
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(levels, vec![1, 2, 1, 1, 2, 3, 3]);
        assert_eq!(
            texts,
            vec![
                "One",
                "Two bold and code",
                "Setext H1",
                "quoted",
                "nested quote",
                "quoted list",
                "nested heading"
            ]
        );
        assert_eq!(source[items[0].source_range.clone()].trim_end(), "# One");
        assert_eq!(
            source[items[2].source_range.clone()].trim_end(),
            "Setext H1\n========="
        );
        assert_eq!(source[items[3].source_range.clone()].trim_end(), "# quoted");
        assert_eq!(
            source[items[5].source_range.clone()].trim_end(),
            "### quoted list"
        );
    }

    #[test]
    fn outline_and_cache_include_nested_blockquote_headings() {
        let source =
            "> ## Quoted\n\n> > ### Nested quote\n\n> - #### Quote list\n\n- > ##### List quote\n";
        let doc = super::super::markdown::parse(source);
        let items = outline(&doc);
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        let levels: Vec<u8> = items.iter().map(|item| item.level).collect();
        assert_eq!(
            texts,
            vec!["Quoted", "Nested quote", "Quote list", "List quote"]
        );
        assert_eq!(levels, vec![2, 3, 4, 5]);
        assert!(items.iter().all(|item| {
            source[item.source_range.clone()]
                .trim_end()
                .starts_with('#')
        }));
        assert_eq!(AnalysisCache::from_doc(&doc).analysis().outline, items);

        let anchors = heading_anchors(&doc);
        let ids: Vec<&str> = anchors.iter().map(|anchor| anchor.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["quoted", "nested-quote", "quote-list", "list-quote"]
        );
        assert_eq!(
            anchors
                .iter()
                .map(|anchor| anchor.source_start)
                .collect::<Vec<_>>(),
            items
                .iter()
                .map(|item| item.source_range.start)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn analysis_cache_updates_blockquote_outline_after_local_edit() {
        let mut source = String::from("> ## Quoted heading\n>\n> quote body\n");
        let doc = super::super::markdown::parse(&source);
        let mut layout = WysiwygLayout::build(&source, &doc);
        let mut cache = AnalysisCache::from_doc(&doc);
        let at = source.find("heading").unwrap() + "heading".len();
        assert!(apply_cache_edit(
            &mut source,
            &mut layout,
            &mut cache,
            at..at,
            "!"
        ));
        let texts: Vec<String> = cache
            .analysis()
            .outline
            .into_iter()
            .map(|item| item.text)
            .collect();
        assert_eq!(texts, vec!["Quoted heading!"]);
        assert!(source.contains("> ## Quoted heading!"));
    }

    #[test]
    fn outline_flattens_multiline_setext_heading_breaks() {
        let source = "First line\nsecond **line**\n---\n\nHard  \nbreak\n===\n";
        let doc = super::super::markdown::parse(source);
        let items = outline(&doc);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].level, 2);
        assert_eq!(items[0].text, "First line second line");
        assert_eq!(items[1].level, 1);
        assert_eq!(items[1].text, "Hard break");
        assert!(items.iter().all(|item| !item.text.contains('\n')));

        let anchors = heading_anchors(&doc);
        assert_eq!(anchors[0].text, "First line second line");
        assert_eq!(anchors[0].id, "first-line-second-line");
        assert_eq!(anchors[1].text, "Hard break");
        assert_eq!(anchors[1].id, "hard-break");
    }

    #[test]
    fn outline_keeps_duplicate_and_empty_headings() {
        let source = "#\n\n# Same\n\n# Same\n";
        let items = outline_of(source);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].text, "");
        assert_eq!(items[1].text, "Same");
        assert_eq!(items[2].text, "Same");
    }

    #[test]
    fn heading_anchors_use_github_style_slugs_and_duplicate_suffixes() {
        assert_eq!(slugify_heading("Hello, World!"), "hello-world");
        assert_eq!(slugify_heading(" 标题 A "), "标题-a");
        assert_eq!(slugify_heading("a_b-c"), "a_b-c");
        assert_eq!(slugify_heading("---"), "---");
        assert_eq!(slugify_heading("!!!"), "");
        assert_eq!(slugify_heading("hello-world"), "hello-world");

        let doc = super::super::markdown::parse("# Same\n\n# Same\n\n# Same-1\n");
        let anchors = heading_anchors(&doc);
        let ids: Vec<&str> = anchors.iter().map(|anchor| anchor.id.as_str()).collect();
        assert_eq!(ids, vec!["same", "same-1", "same-1-1"]);
        assert!(
            anchors
                .windows(2)
                .all(|pair| pair[0].source_start < pair[1].source_start)
        );
    }

    #[test]
    fn heading_anchors_include_quoted_and_nested_headings_but_skip_front_matter() {
        let source = "---\n# not a heading\n---\n\n# Real\n\n> ## Quoted\n\n- ### Nested\n";
        let doc = super::super::markdown::parse(source);
        let anchors = heading_anchors(&doc);
        let ids: Vec<&str> = anchors.iter().map(|anchor| anchor.id.as_str()).collect();
        assert_eq!(ids, vec!["real", "quoted", "nested"]);
        for anchor in &anchors {
            assert!(anchor.source_start >= doc.body_start());
            assert!(source[anchor.source_start..].starts_with(['#', '>', '-']));
        }

        let outline_ids: Vec<String> = outline(&doc).into_iter().map(|item| item.text).collect();
        assert_eq!(outline_ids, vec!["Real", "Quoted", "Nested"]);
    }

    #[test]
    fn resolve_anchor_normalizes_fragments_and_handles_the_top() {
        let doc = super::super::markdown::parse("# Hello, World!\n\ntext\n");
        let anchors = heading_anchors(&doc);
        let hello = anchors[0].source_start;
        assert_eq!(resolve_anchor(&anchors, ""), Some(0));
        assert_eq!(resolve_anchor(&anchors, "Hello World"), Some(hello));
        assert_eq!(resolve_anchor(&anchors, "hello-world"), Some(hello));
        assert_eq!(resolve_anchor(&anchors, "missing"), None);
        assert_eq!(resolve_anchor(&anchors, "!!!"), None);
    }

    #[test]
    fn active_outline_uses_last_heading_at_or_before_cursor() {
        let source = "# A\ntext\n\n## B\n";
        let items = outline_of(source);
        assert_eq!(active_outline_index(&items, 0), Some(0));
        assert_eq!(active_outline_index(&items, 3), Some(0));
        assert_eq!(
            active_outline_index(&items, source.find("## B").unwrap()),
            Some(1)
        );
        assert_eq!(active_outline_index(&[], 10), None);
        assert_eq!(
            active_outline_index(&items, source.find("text").unwrap()),
            Some(0)
        );
    }

    #[test]
    fn preview_text_excludes_markers_and_includes_code() {
        let source = "# Title\n\n**bold** and `code`\n\n```\nlet x = 1;\n```\n";
        let text = preview_text(&super::super::markdown::parse(source));
        assert!(text.contains("Title"));
        assert!(text.contains("bold"));
        assert!(text.contains("code"));
        assert!(text.contains("let x = 1;"));
        assert!(!text.contains('#'));
        assert!(!text.contains("```"));
        assert!(!text.contains("**"));
    }

    #[test]
    fn front_matter_is_not_prose_or_outline() {
        let source =
            "---\ntitle: Demo\ntags: [alpha, beta]\n# not a heading\n---\n\n# Real\nbody\n";
        let doc = super::super::markdown::parse(source);
        let items = outline(&doc);
        assert_eq!(items.len(), 1, "front matter must not reach the outline");
        assert_eq!(items[0].text, "Real");
        assert_eq!(items[0].level, 1);
        assert_eq!(source[items[0].source_range.clone()].trim_end(), "# Real");

        let preview = preview_text(&doc);
        assert!(
            !preview.contains("Demo"),
            "metadata stays out of the preview"
        );
        assert!(!preview.contains("alpha"));
        assert!(preview.contains("Real"));
        assert!(preview.contains("body"));
        assert_eq!(stats(&doc).words, 2);
    }

    #[test]
    fn closing_fence_setext_candidate_stays_metadata() {
        // `title: Demo` followed by the closing `---` is a Setext H2 for the
        // parser; it must not become an outline entry.
        let source = "---\ntitle: Demo\n---\n\nbody\n";
        let doc = super::super::markdown::parse(source);
        assert!(outline(&doc).is_empty());
        assert_eq!(stats(&doc).words, 1);
    }

    #[test]
    fn word_count_uses_unicode_words_and_cjk_characters() {
        assert_eq!(count_words("hello world"), 2);
        assert_eq!(count_words("你好 世界"), 4);
        assert_eq!(count_words("hello 你好 world"), 4);
        assert_eq!(count_words("don't stop"), 2);
        assert_eq!(count_words("你好world"), 3);
        assert_eq!(count_words("😀 emoji"), 1);
    }

    #[test]
    fn outline_folding_hides_only_deeper_sections() {
        let items = outline_of(
            "# H1
## H2
### H3
## H2b
# H1b
",
        );
        assert!(heading_has_children(&items, 0));
        assert!(heading_has_children(&items, 1));
        assert!(!heading_has_children(&items, 2));
        assert_eq!(
            visible_outline_indices(&items, &[false; 5]),
            vec![0, 1, 2, 3, 4]
        );
        assert_eq!(
            visible_outline_indices(&items, &[true, false, false, false, false]),
            vec![0, 4]
        );
        assert_eq!(
            visible_outline_indices(&items, &[false, true, false, false, false]),
            vec![0, 1, 3, 4]
        );
        assert_eq!(
            visible_outline_indices(&items, &[true, true, false, false, false]),
            vec![0, 4]
        );
    }

    #[test]
    fn stats_use_preview_text_and_reading_time() {
        let source = "# 标题\n\n```\ncode\n```\n\nplain words\n";
        let short = stats(&super::super::markdown::parse(source));
        // 标题 counts as 2 CJK chars; code and plain/words are 3 words.
        assert_eq!(short.words, 5);
        assert_eq!(short.reading_minutes, 1);

        let long = "word ".repeat(400);
        let stats = stats(&super::super::markdown::parse(&long));
        assert_eq!(stats.words, 400);
        assert_eq!(stats.reading_minutes, 2);
    }
}
