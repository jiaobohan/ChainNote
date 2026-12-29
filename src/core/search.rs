//! Literal search and replace-all planning.
//!
//! The search needle is always escaped before it reaches the regex engine, so
//! user input is never interpreted as a regular expression. Match offsets are
//! UTF-8 byte ranges on character boundaries.

use std::ops::Range;

use regex::RegexBuilder;

use crate::core::history::Edit;

/// A literal search query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub needle: String,
    /// Default: case-sensitive.
    pub case_sensitive: bool,
    /// Default: whole-word off.
    pub whole_word: bool,
}

impl SearchQuery {
    pub fn new(needle: impl Into<String>, case_sensitive: bool, whole_word: bool) -> Self {
        Self {
            needle: needle.into(),
            case_sensitive,
            whole_word,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.needle.is_empty()
    }
}

/// UI-facing match counter. `current == 0` means "no current match".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchStatus {
    pub current: usize,
    pub total: usize,
}

impl SearchStatus {
    pub fn label(self) -> String {
        format!("{}/{}", self.current, self.total)
    }
}

/// A compiled literal matcher shared by document search and folder search.
///
/// The pattern is always built from the escaped needle with the same
/// case/whole-word options, so both search surfaces report identical matches.
#[derive(Debug, Clone)]
pub struct LiteralMatcher {
    regex: regex::Regex,
}

impl LiteralMatcher {
    /// Compile `query`; an empty or invalid query has no matcher.
    pub fn new(query: &SearchQuery) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        compile_regex(query).map(|regex| Self { regex })
    }

    /// All non-overlapping matches in ascending order.
    pub fn matches_in<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        self.regex.find_iter(text).map(|matched| matched.range())
    }

    /// Find all non-overlapping matches as a vector.
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>> {
        self.matches_in(text).collect()
    }
}

/// Session state for one find/replace bar.
#[derive(Debug, Clone, Default)]
pub struct SearchSession {
    query: SearchQuery,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    /// Compiled literal pattern for the current query/options. Find refresh
    /// runs on every edit while the bar is open; recompiling the regex there
    /// was pure overhead.
    compiled: Option<(SearchQuery, LiteralMatcher)>,
}

impl SearchSession {
    pub fn query(&self) -> &SearchQuery {
        &self.query
    }

    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }

    pub fn current_match(&self) -> Option<Range<usize>> {
        self.current
            .and_then(|index| self.matches.get(index).cloned())
    }

    pub fn status(&self) -> SearchStatus {
        SearchStatus {
            current: self.current.map_or(0, |index| index + 1),
            total: self.matches.len(),
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Replace the query and select the match at/after `focus` (wrapping).
    pub fn set_query(&mut self, text: &str, query: SearchQuery, focus: usize) -> SearchStatus {
        self.query = query;
        self.recompute(text);
        self.current = self
            .index_containing(focus)
            .or_else(|| self.index_at_or_after(focus))
            .or_else(|| (!self.matches.is_empty()).then_some(0));
        self.status()
    }

    /// Recompute matches after a document change without moving the selection.
    ///
    /// Keeps the current match when it still exists at `focus`; otherwise picks
    /// the first match after `focus`. It intentionally does not wrap.
    pub fn refresh(&mut self, text: &str, focus: usize) -> SearchStatus {
        self.recompute(text);
        self.current = self
            .index_containing(focus)
            .or_else(|| self.index_at_or_after(focus));
        self.status()
    }

    /// Recompute matches after a replacement and continue strictly after
    /// `offset` so the text just inserted is never selected again.
    pub fn refresh_after(&mut self, text: &str, offset: usize) -> SearchStatus {
        self.recompute(text);
        self.current = self.index_at_or_after(offset);
        self.status()
    }

    /// Advance to the next match from `cursor`, wrapping at the end.
    pub fn next_from(&mut self, cursor: usize) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            self.current = None;
            return None;
        }
        let index = match self.current {
            Some(index) if self.match_contains(index, cursor) => (index + 1) % self.matches.len(),
            Some(_) => self
                .index_containing(cursor)
                .map(|index| (index + 1) % self.matches.len())
                .or_else(|| self.index_at_or_after(cursor))
                .unwrap_or(0),
            None => self.index_at_or_after(cursor).unwrap_or(0),
        };
        self.current = Some(index);
        self.current_match()
    }

    /// Move to the previous match from `cursor`, wrapping at the start.
    pub fn previous_from(&mut self, cursor: usize) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            self.current = None;
            return None;
        }
        let index = match self.current {
            Some(index) if self.match_contains(index, cursor) => {
                (index + self.matches.len() - 1) % self.matches.len()
            }
            Some(_) => self
                .index_containing(cursor)
                .map(|index| (index + self.matches.len() - 1) % self.matches.len())
                .or_else(|| self.index_before(cursor))
                .unwrap_or(self.matches.len() - 1),
            None => self.index_before(cursor).unwrap_or(self.matches.len() - 1),
        };
        self.current = Some(index);
        self.current_match()
    }

    /// Keep navigation anchored to the match containing the caret, if any.
    pub fn sync_cursor(&mut self, cursor: usize) {
        if self.matches.is_empty() {
            self.current = None;
        } else if self
            .current
            .is_none_or(|index| !self.match_contains(index, cursor))
        {
            self.current = self.index_containing(cursor);
        }
    }

    fn recompute(&mut self, text: &str) {
        if self.query.is_empty() {
            self.matches.clear();
            self.compiled = None;
            return;
        }
        let matcher = match self.compiled.take() {
            Some((query, matcher)) if query == self.query => {
                self.compiled = Some((query, matcher.clone()));
                matcher
            }
            _ => {
                let Some(matcher) = LiteralMatcher::new(&self.query) else {
                    self.matches.clear();
                    self.compiled = None;
                    return;
                };
                self.compiled = Some((self.query.clone(), matcher.clone()));
                matcher
            }
        };
        self.matches = matcher.find_all(text);
    }

    fn match_contains(&self, index: usize, offset: usize) -> bool {
        self.matches
            .get(index)
            .is_some_and(|range| range.start <= offset && offset <= range.end)
    }

    fn index_containing(&self, offset: usize) -> Option<usize> {
        self.matches
            .iter()
            .position(|range| range.start <= offset && offset <= range.end)
    }

    fn index_at_or_after(&self, offset: usize) -> Option<usize> {
        self.matches.iter().position(|range| range.start >= offset)
    }

    fn index_before(&self, offset: usize) -> Option<usize> {
        self.matches.iter().rposition(|range| range.start < offset)
    }
}

fn compile_regex(query: &SearchQuery) -> Option<regex::Regex> {
    let pattern = if query.whole_word {
        format!(r"\b(?:{})\b", regex::escape(&query.needle))
    } else {
        regex::escape(&query.needle)
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!query.case_sensitive)
        .build()
        .ok()
}

/// Find all non-overlapping literal matches.
pub fn find_all(text: &str, query: &SearchQuery) -> Vec<Range<usize>> {
    LiteralMatcher::new(query).map_or_else(Vec::new, |matcher| matcher.find_all(text))
}

/// Build literal replacement edits from matches, newest first.
///
/// The caller records the result as one [`crate::core::history::EditKind::ReplaceAll`]
/// transaction so the whole operation is a single undo step. Matches whose
/// replacement text is identical are skipped.
pub fn replacement_edits(text: &str, matches: &[Range<usize>], replacement: &str) -> Vec<Edit> {
    matches
        .iter()
        .rev()
        .filter_map(|range| {
            let removed = text.get(range.clone())?;
            (removed != replacement).then(|| Edit {
                range: range.clone(),
                removed: removed.to_owned(),
                inserted: replacement.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(
        text: &str,
        needle: &str,
        case_sensitive: bool,
        whole_word: bool,
    ) -> Vec<Range<usize>> {
        find_all(text, &SearchQuery::new(needle, case_sensitive, whole_word))
    }

    #[test]
    fn literal_search_is_case_sensitive_by_default() {
        assert_eq!(ranges("Cat cat CAT", "cat", true, false), vec![4..7]);
        assert_eq!(
            ranges("Cat cat CAT", "cat", false, false),
            vec![0..3, 4..7, 8..11]
        );
    }

    #[test]
    fn whole_word_does_not_match_inside_words() {
        assert_eq!(
            ranges("cat concatenate cat.", "cat", true, true),
            vec![0..3, 16..19]
        );
    }

    #[test]
    fn unicode_case_folding_and_offsets_are_correct() {
        assert_eq!(
            ranges("Ä ä 😀ä", "ä", false, false),
            vec![0..2, 3..5, 10..12]
        );
        assert_eq!(ranges("a😀b😀", "😀", true, false), vec![1..5, 6..10]);
    }

    #[test]
    fn cjk_whole_word_uses_unicode_word_boundaries() {
        // CJK characters are word characters: "你好" is not a whole word inside
        // "你好世界". This limitation is documented in the M4 milestone.
        assert!(ranges("你好世界", "你好", true, true).is_empty());
        assert_eq!(ranges("你好 世界", "你好", true, true), vec![0..6]);
    }

    #[test]
    fn multiline_needles_and_non_overlapping_matches() {
        assert_eq!(ranges("a\nb a\nb", "a\nb", true, false), vec![0..3, 4..7]);
        assert_eq!(ranges("aaa", "aa", true, false), vec![0..2]);
    }

    #[test]
    fn empty_query_has_no_matches() {
        assert!(ranges("anything", "", true, false).is_empty());
    }

    #[test]
    fn literal_matcher_matches_find_all_and_rejects_empty_queries() {
        let query = SearchQuery::new("cat", false, true);
        let matcher = LiteralMatcher::new(&query).expect("matcher");
        assert_eq!(
            matcher.find_all("Cat cat scatter"),
            find_all("Cat cat scatter", &query)
        );
        assert_eq!(matcher.find_all("Cat cat scatter").len(), 2);
        assert!(LiteralMatcher::new(&SearchQuery::default()).is_none());
    }

    #[test]
    fn session_navigation_wraps_and_respects_cursor() {
        let text = "cat dog cat";
        let mut session = SearchSession::default();
        session.set_query(text, SearchQuery::new("cat", true, false), 0);
        assert_eq!(
            session.status(),
            SearchStatus {
                current: 1,
                total: 2
            }
        );
        assert_eq!(session.next_from(3), Some(8..11));
        assert_eq!(
            session.status(),
            SearchStatus {
                current: 2,
                total: 2
            }
        );
        assert_eq!(session.next_from(11), Some(0..3));
        assert_eq!(session.previous_from(0), Some(8..11));

        session.set_query(text, SearchQuery::new("cat", true, false), 5);
        assert_eq!(session.current_match(), Some(8..11));
    }

    #[test]
    fn refresh_keeps_or_advances_current_match() {
        let mut session = SearchSession::default();
        session.set_query("cat cat", SearchQuery::new("cat", true, false), 0);
        assert_eq!(session.current_match(), Some(0..3));
        session.refresh("cat cat cat", 0);
        assert_eq!(
            session.status(),
            SearchStatus {
                current: 1,
                total: 3
            }
        );
        session.refresh("dog dog", 0);
        assert_eq!(
            session.status(),
            SearchStatus {
                current: 0,
                total: 0
            }
        );
    }

    #[test]
    fn replacement_edits_are_newest_first_and_literal() {
        let text = "foo foo";
        let matches = ranges(text, "foo", true, false);
        let edits = replacement_edits(text, &matches, "$1bar");
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].range, 4..7);
        assert_eq!(edits[0].removed, "foo");
        assert_eq!(edits[0].inserted, "$1bar");
        assert_eq!(edits[1].range, 0..3);
    }

    #[test]
    fn replacement_edits_skip_identical_text() {
        let text = "foo";
        let matches = ranges(text, "foo", true, false);
        assert!(replacement_edits(text, &matches, "foo").is_empty());
    }
}
