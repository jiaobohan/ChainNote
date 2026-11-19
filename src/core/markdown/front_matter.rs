//! Leading YAML front-matter detection.
//!
//! The Markdown parser deliberately keeps metadata blocks disabled (M5 scope),
//! so the opening `---` parses as a thematic break and the following lines can
//! even become Setext headings. Consumers that treat the block as document
//! metadata — the Wysiwyg literal placeholder, the outline and the word
//! statistics — share this one scan instead of re-implementing the rules.
//!
//! Both fences must start in column 0. An indented `---` is ordinary Markdown
//! (a rule or a Setext underline) or YAML block-scalar content, so it must
//! neither open nor close the block. A block without a closing fence is not
//! front matter: it falls back to normal Markdown rendering, which matches the
//! parser and keeps a lone leading rule editable.

use std::ops::Range;

/// Byte range of a leading YAML front-matter block, from byte 0 through the
/// closing fence (the final newline is excluded).
///
/// Returns `None` when the document does not start with a `---` line, when the
/// closing `---`/`...` fence is missing, or when either fence is indented.
pub fn front_matter_range(source: &str) -> Option<Range<usize>> {
    // Fast path: almost every document (and every incremental re-parse of a
    // large body) does not start with a fence. Avoid scanning to the first
    // newline in that case.
    if !source.starts_with("---") {
        return None;
    }
    let first_end = source.find('\n')?;
    if !is_fence(&source[..first_end], "---") {
        return None;
    }
    let mut position = first_end + 1;
    while position < source.len() {
        let end = source[position..]
            .find('\n')
            .map_or(source.len(), |index| position + index);
        let line = source.get(position..end)?;
        if is_fence(line, "---") || is_fence(line, "...") {
            return Some(0..end);
        }
        position = end + 1;
    }
    None
}

/// One fence line: the exact delimiter in column 0, optional trailing blanks.
fn is_fence(line: &str, fence: &str) -> bool {
    line.trim_end_matches([' ', '\t']) == fence
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::markdown::parse;

    fn block(source: &str) -> Option<&str> {
        front_matter_range(source).map(|range| &source[range])
    }

    #[test]
    fn detects_both_fences_and_trailing_blanks() {
        assert_eq!(
            block("---\ntitle: x\n---\nbody\n"),
            Some("---\ntitle: x\n---")
        );
        assert_eq!(
            block("---\ntitle: x\n...\nbody\n"),
            Some("---\ntitle: x\n...")
        );
        assert_eq!(
            block("---  \ntitle: x\n---\t\nbody\n"),
            Some("---  \ntitle: x\n---\t")
        );
        assert_eq!(block("---\n---\n"), Some("---\n---"));
    }

    #[test]
    fn rejects_unterminated_or_shifted_blocks() {
        assert_eq!(block("---"), None);
        assert_eq!(block("---\n"), None);
        assert_eq!(block("---\ntitle: x\nbody\n"), None);
        assert_eq!(block("text\n---\n---\n"), None);
        // An indented opener is ordinary Markdown: a rule under a paragraph.
        assert_eq!(block("  ---\ntitle: x\n---\n"), None);
        // An indented closer is not a fence either, so the block is unterminated.
        assert_eq!(block("---\ntitle: x\n  ---\n"), None);
    }

    #[test]
    fn block_scalar_dashes_do_not_close_the_block() {
        assert_eq!(
            block("---\ndesc: |\n  line1\n  ---\n  line2\n---\nbody\n"),
            Some("---\ndesc: |\n  line1\n  ---\n  line2\n---")
        );
        // A closing fence with trailing blanks still ends the block.
        assert_eq!(
            block("---\ndesc: |\n  ---\n...  \nbody\n"),
            Some("---\ndesc: |\n  ---\n...  ")
        );
    }

    #[test]
    fn parse_records_the_leading_block_once() {
        let source = "---\ntitle: x\n---\n\nbody\n";
        let doc = parse(source);
        let range = doc.front_matter().expect("front matter");
        assert_eq!(&source[range], "---\ntitle: x\n---");
        assert!(parse("body\n").front_matter().is_none());
    }
}
