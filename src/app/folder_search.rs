//! On-demand folder content search.
//!
//! The scanner walks the workspace root off the UI thread, decodes readable
//! text files (including supported legacy encodings), and applies the same
//! literal matching semantics as document search. Results are reported
//! incrementally; callers can cancel between entries and between lines. No
//! persistent index or file content cache is kept.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use unicode_width::UnicodeWidthChar;

use crate::app::file_service;
use crate::app::platform::paths;
use crate::core::encoding;
use crate::core::search::{LiteralMatcher, SearchQuery};

/// Largest regular file read by folder search.
pub const DEFAULT_MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Display columns kept before the match in a preview snippet.
pub const PREVIEW_BEFORE_COLUMNS: usize = 10;
/// Characters kept after the match in a preview snippet.
pub const PREVIEW_AFTER_CHARS: usize = 72;
/// Files scanned between low-frequency progress events.
pub const PROGRESS_INTERVAL_FILES: usize = 64;

/// Tunable limits for one folder search run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSearchConfig {
    pub max_file_bytes: u64,
    pub max_results: usize,
}

impl Default for FolderSearchConfig {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_results: crate::app::settings::DEFAULT_SEARCH_MAX_RESULTS,
        }
    }
}

/// An unsaved editor buffer snapshot replacing the on-disk file content.
///
/// The text is shared by reference count; building the snapshot list costs one
/// pointer clone per dirty tab instead of copying the whole document on the UI
/// thread.
#[derive(Debug, Clone)]
pub struct FolderSearchOverride {
    pub path: PathBuf,
    pub text: Arc<String>,
}

/// One match within a normalized (`\n`-only) line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSearchMatch {
    /// Zero-based line number.
    pub line: usize,
    /// UTF-8 byte offset of the match within its line.
    pub column: usize,
    /// Match length in bytes.
    pub length: usize,
    /// Preview text before the match; includes a leading `…` when trimmed.
    pub preview_prefix: String,
    /// Exact matched text.
    pub preview_match: String,
    /// Preview text after the match; includes a trailing `…` when trimmed.
    pub preview_suffix: String,
}

/// All matches for one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSearchFile {
    pub path: PathBuf,
    pub matches: Vec<FolderSearchMatch>,
    /// True when the content came from an unsaved editor buffer.
    pub from_buffer: bool,
}

/// Running counters shared by progress events and the final outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderSearchStats {
    pub scanned_files: usize,
    pub matched_files: usize,
    pub matches: usize,
    pub skipped_binary: usize,
    pub skipped_large: usize,
    pub skipped_encoding: usize,
    pub read_errors: usize,
}

/// Incremental output of one search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderSearchEvent {
    /// A file with at least one match.
    File(FolderSearchFile),
    /// Low-frequency progress snapshot.
    Progress(FolderSearchStats),
}

/// Final state of one search.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderSearchOutcome {
    pub stats: FolderSearchStats,
    pub truncated: bool,
    pub cancelled: bool,
}

/// Search `root` for literal matches of `query`.
///
/// `overrides` supplies unsaved editor buffer text for paths inside the
/// workspace; an override replaces the on-disk content for that file. The
/// closure `cancel` is polled between directory entries and lines; returning
/// true stops the scan promptly and marks the outcome cancelled.
pub fn search_folder(
    root: &Path,
    query: &SearchQuery,
    overrides: &[FolderSearchOverride],
    config: &FolderSearchConfig,
    cancel: impl Fn() -> bool,
    mut on_event: impl FnMut(FolderSearchEvent),
) -> FolderSearchOutcome {
    let Some(matcher) = LiteralMatcher::new(query) else {
        return FolderSearchOutcome::default();
    };
    let on_event_dyn: &mut dyn FnMut(FolderSearchEvent) = &mut on_event;
    let mut run = Run {
        matcher: &matcher,
        overrides,
        config,
        cancel: &cancel,
        on_event: on_event_dyn,
        stats: FolderSearchStats::default(),
        visited_directories: HashSet::new(),
        truncated: false,
        cancelled: false,
        stop: false,
    };
    run.scan_directory(root);
    FolderSearchOutcome {
        stats: run.stats,
        truncated: run.truncated,
        cancelled: run.cancelled,
    }
}

struct Run<'a> {
    matcher: &'a LiteralMatcher,
    overrides: &'a [FolderSearchOverride],
    config: &'a FolderSearchConfig,
    cancel: &'a dyn Fn() -> bool,
    on_event: &'a mut dyn FnMut(FolderSearchEvent),
    stats: FolderSearchStats,
    /// Canonical directory paths already visited, so symlink cycles terminate
    /// without excluding linked directories in a normal tree.
    visited_directories: HashSet<PathBuf>,
    truncated: bool,
    cancelled: bool,
    stop: bool,
}

impl Run<'_> {
    fn scan_directory(&mut self, directory: &Path) {
        if self.stop || self.is_cancelled() {
            return;
        }
        let canonical = match fs::canonicalize(directory) {
            Ok(canonical) => canonical,
            Err(_) => {
                self.stats.read_errors = self.stats.read_errors.saturating_add(1);
                return;
            }
        };
        if !self.visited_directories.insert(canonical) {
            return;
        }
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(_) => {
                self.stats.read_errors = self.stats.read_errors.saturating_add(1);
                return;
            }
        };
        let mut entries = match entries.collect::<Result<Vec<_>, _>>() {
            Ok(entries) => entries,
            Err(_) => {
                self.stats.read_errors = self.stats.read_errors.saturating_add(1);
                return;
            }
        };
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if self.stop || self.is_cancelled() {
                return;
            }
            let path = entry.path();
            let metadata = match fs::metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    self.stats.read_errors = self.stats.read_errors.saturating_add(1);
                    continue;
                }
            };
            if metadata.is_dir() {
                self.scan_directory(&path);
            } else if metadata.is_file() {
                self.scan_file(&path, &metadata);
                if self
                    .stats
                    .scanned_files
                    .is_multiple_of(PROGRESS_INTERVAL_FILES)
                    && self.stats.scanned_files > 0
                    && !self.stop
                    && !self.cancelled
                {
                    (self.on_event)(FolderSearchEvent::Progress(self.stats));
                }
            } else {
                // Special entries (devices, sockets, pipes) are not regular
                // files; count them so the UI never filters silently.
                self.stats.read_errors = self.stats.read_errors.saturating_add(1);
            }
        }
    }

    fn is_cancelled(&mut self) -> bool {
        if !self.cancelled && (self.cancel)() {
            self.cancelled = true;
            self.stop = true;
        }
        self.cancelled
    }

    fn scan_file(&mut self, path: &Path, metadata: &fs::Metadata) {
        if self.is_cancelled() || self.stop {
            return;
        }
        if let Some(text) = override_text(self.overrides, path) {
            let text = Arc::clone(text);
            if text.len() as u64 > self.config.max_file_bytes {
                self.stats.skipped_large = self.stats.skipped_large.saturating_add(1);
                return;
            }
            self.stats.scanned_files = self.stats.scanned_files.saturating_add(1);
            self.search_text(path, text.as_str(), true);
            return;
        }
        if metadata.len() > self.config.max_file_bytes {
            self.stats.skipped_large = self.stats.skipped_large.saturating_add(1);
            return;
        }
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.stats.read_errors = self.stats.read_errors.saturating_add(1);
                return;
            }
        };
        let content = match file_service::decode_display_bytes(path, &bytes) {
            Ok(content) => content,
            Err(file_service::FileError::BinaryFile(_)) => {
                self.stats.skipped_binary = self.stats.skipped_binary.saturating_add(1);
                return;
            }
            Err(
                file_service::FileError::InvalidUtf8 { .. }
                | file_service::FileError::UnsupportedEncoding { .. }
                | file_service::FileError::EncodingErrors { .. },
            ) => {
                self.stats.skipped_encoding = self.stats.skipped_encoding.saturating_add(1);
                return;
            }
            Err(_) => {
                self.stats.read_errors = self.stats.read_errors.saturating_add(1);
                return;
            }
        };
        if encoding::looks_binary(content.text.as_bytes()) {
            self.stats.skipped_binary = self.stats.skipped_binary.saturating_add(1);
            return;
        }
        self.stats.scanned_files = self.stats.scanned_files.saturating_add(1);
        self.search_text(path, &content.text, false);
    }

    fn search_text(&mut self, path: &Path, text: &str, from_buffer: bool) {
        let mut matches = Vec::new();
        let mut truncated_in_file = false;
        for (line_index, line) in text.split('\n').enumerate() {
            if self.is_cancelled() || self.stop {
                break;
            }
            if line_index.is_multiple_of(64) && line_index > 0 && (self.cancel)() {
                self.cancelled = true;
                self.stop = true;
                break;
            }
            for range in self.matcher.matches_in(line) {
                if self.stats.matches >= self.config.max_results {
                    self.truncated = true;
                    truncated_in_file = true;
                    break;
                }
                let (preview_prefix, preview_match, preview_suffix) =
                    preview_parts(line, range.start, range.end);
                matches.push(FolderSearchMatch {
                    line: line_index,
                    column: range.start,
                    length: range.len(),
                    preview_prefix,
                    preview_match,
                    preview_suffix,
                });
                self.stats.matches = self.stats.matches.saturating_add(1);
            }
            if truncated_in_file {
                break;
            }
        }
        if matches.is_empty() {
            if truncated_in_file {
                self.stop = true;
            }
            return;
        }
        self.stats.matched_files = self.stats.matched_files.saturating_add(1);
        (self.on_event)(FolderSearchEvent::File(FolderSearchFile {
            path: path.to_path_buf(),
            matches,
            from_buffer,
        }));
        if truncated_in_file {
            self.stop = true;
        }
    }
}

fn override_text<'a>(
    overrides: &'a [FolderSearchOverride],
    path: &Path,
) -> Option<&'a Arc<String>> {
    let name = path.file_name();
    overrides.iter().find_map(|entry| {
        let matches = entry.path == path
            || (name.is_some()
                && name == entry.path.file_name()
                && paths::path_key(path) == paths::path_key(&entry.path));
        matches.then_some(&entry.text)
    })
}

fn preview_parts(line: &str, start: usize, end: usize) -> (String, String, String) {
    let prefix_text = &line[..start];
    let prefix_columns: usize = prefix_text.chars().map(|ch| ch.width().unwrap_or(0)).sum();
    let prefix = if prefix_columns > PREVIEW_BEFORE_COLUMNS {
        // Keep the tail of the prefix in display columns so wide CJK text
        // cannot push the highlighted match past the result row's clip edge.
        let mut used = 0usize;
        let mut keep_from = prefix_text.len();
        for (index, ch) in prefix_text.char_indices().rev() {
            let width = ch.width().unwrap_or(0);
            if used + width > PREVIEW_BEFORE_COLUMNS {
                break;
            }
            used += width;
            keep_from = index;
        }
        format!("…{}", &prefix_text[keep_from..])
    } else {
        prefix_text.to_owned()
    };
    let suffix_text = &line[end..];
    let suffix_chars = suffix_text.chars().count();
    let suffix = if suffix_chars > PREVIEW_AFTER_CHARS {
        let trimmed: String = suffix_text.chars().take(PREVIEW_AFTER_CHARS).collect();
        format!("{trimmed}…")
    } else {
        suffix_text.to_owned()
    };
    (prefix, line[start..end].to_owned(), suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn collect(
        root: &Path,
        query: &SearchQuery,
        overrides: &[FolderSearchOverride],
        config: &FolderSearchConfig,
    ) -> (Vec<FolderSearchFile>, FolderSearchOutcome) {
        let mut files = Vec::new();
        let outcome = search_folder(
            root,
            query,
            overrides,
            config,
            || false,
            |event| {
                if let FolderSearchEvent::File(file) = event {
                    files.push(file);
                }
            },
        );
        (files, outcome)
    }

    #[test]
    fn finds_literal_matches_with_line_and_preview() {
        let directory = tempfile::tempdir().unwrap();
        write(
            &directory.path().join("note.md"),
            b"first line\nsecond needle line\nthird needle\n",
        );
        let query = SearchQuery::new("needle", true, false);
        let (files, outcome) = collect(
            directory.path(),
            &query,
            &[],
            &FolderSearchConfig::default(),
        );
        assert_eq!(outcome.stats.scanned_files, 1);
        assert_eq!(outcome.stats.matched_files, 1);
        assert_eq!(outcome.stats.matches, 2);
        assert!(!outcome.truncated);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, directory.path().join("note.md"));
        assert_eq!(files[0].matches[0].line, 1);
        assert_eq!(files[0].matches[0].preview_prefix, "second ");
        assert_eq!(files[0].matches[0].preview_match, "needle");
        assert_eq!(files[0].matches[0].preview_suffix, " line");
        assert_eq!(files[0].matches[1].line, 2);
    }

    #[test]
    fn searches_all_directories_and_decodable_text_but_skips_binary_large_and_undecodable() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("ok.md"), b"needle\n");
        write(&directory.path().join("bin.dat"), b"needle\0binary");
        write(
            &directory.path().join("gbk.txt"),
            b"needle \xc4\xe3\xba\xc3 \xc4\xe3\xba\xc3 \xc4\xe3\xba\xc3",
        );
        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "needle\n".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        write(&directory.path().join("utf16.txt"), &utf16);
        write(
            &directory.path().join("utf32.txt"),
            &[0xFF, 0xFE, 0x00, 0x00],
        );
        write(
            &directory.path().join("large.md"),
            format!("needle\n{}", "x".repeat(120)).as_bytes(),
        );
        write(&directory.path().join(".git/needle.md"), b"needle\n");
        write(
            &directory.path().join("node_modules/needle.js"),
            b"needle\n",
        );
        write(&directory.path().join(".hidden/needle.md"), b"needle\n");
        write(&directory.path().join("src/needle.md"), b"needle\n");
        write(&directory.path().join("vector.svg"), b"<svg>needle</svg>\n");
        let config = FolderSearchConfig {
            max_file_bytes: 100,
            ..FolderSearchConfig::default()
        };
        let query = SearchQuery::new("needle", true, false);
        let (files, outcome) = collect(directory.path(), &query, &[], &config);
        assert_eq!(outcome.stats.skipped_binary, 1);
        assert_eq!(outcome.stats.skipped_encoding, 1);
        assert_eq!(outcome.stats.skipped_large, 1);
        let mut paths: Vec<String> = files
            .iter()
            .map(|file| {
                file.path
                    .strip_prefix(directory.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            [
                ".git/needle.md",
                ".hidden/needle.md",
                "gbk.txt",
                "node_modules/needle.js",
                "ok.md",
                "src/needle.md",
                "utf16.txt",
                "vector.svg",
            ]
        );
    }

    #[test]
    fn follows_symlinked_directories_and_files_without_looping() {
        let directory = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("needle.md"), b"needle\n");
        write(&directory.path().join("plain.md"), b"needle\n");
        #[cfg(unix)]
        let linked = {
            std::os::unix::fs::symlink(outside.path(), directory.path().join("linked")).unwrap();
            std::os::unix::fs::symlink(directory.path(), directory.path().join("loop")).unwrap();
            true
        };
        #[cfg(windows)]
        let linked = {
            let linked =
                std::os::windows::fs::symlink_dir(outside.path(), directory.path().join("linked"))
                    .is_ok();
            let _ =
                std::os::windows::fs::symlink_dir(directory.path(), directory.path().join("loop"));
            linked
        };
        let query = SearchQuery::new("needle", true, false);
        let (files, _) = collect(
            directory.path(),
            &query,
            &[],
            &FolderSearchConfig::default(),
        );
        let mut paths: Vec<String> = files
            .iter()
            .map(|file| {
                file.path
                    .strip_prefix(directory.path())
                    .unwrap_or(&file.path)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        paths.sort();
        assert!(paths.contains(&"plain.md".to_owned()));
        if linked {
            assert!(
                paths.iter().any(|path| path.ends_with("needle.md")),
                "linked directory content must be searched: {paths:?}"
            );
        }
    }

    #[test]
    fn overrides_replace_disk_content_and_mark_source() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("note.md");
        write(&note, b"stale disk\n");
        let query = SearchQuery::new("needle", true, false);
        let overrides = vec![FolderSearchOverride {
            path: note.clone(),
            text: Arc::new("unsaved needle\n".to_owned()),
        }];
        let (files, _) = collect(
            directory.path(),
            &query,
            &overrides,
            &FolderSearchConfig::default(),
        );
        assert_eq!(files.len(), 1);
        assert!(files[0].from_buffer);
        assert_eq!(files[0].matches[0].preview_match, "needle");
    }

    #[test]
    fn truncated_when_match_cap_is_exceeded() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("a.md"), b"needle needle needle\n");
        let config = FolderSearchConfig {
            max_results: 2,
            ..FolderSearchConfig::default()
        };
        let (files, outcome) = collect(
            directory.path(),
            &SearchQuery::new("needle", true, false),
            &[],
            &config,
        );
        assert!(outcome.truncated);
        assert_eq!(outcome.stats.matches, 2);
        assert_eq!(files[0].matches.len(), 2);
    }

    #[test]
    fn exact_match_cap_is_not_reported_as_truncated() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("a.md"), b"needle needle\n");
        let config = FolderSearchConfig {
            max_results: 2,
            ..FolderSearchConfig::default()
        };
        let (_, outcome) = collect(
            directory.path(),
            &SearchQuery::new("needle", true, false),
            &[],
            &config,
        );
        assert!(!outcome.truncated);
        assert_eq!(outcome.stats.matches, 2);
    }

    #[test]
    fn cancellation_stops_the_scan() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..20 {
            write(
                &directory.path().join(format!("file{index}.md")),
                b"needle\n",
            );
        }
        let called = std::sync::atomic::AtomicUsize::new(0);
        let mut files = 0;
        let outcome = search_folder(
            directory.path(),
            &SearchQuery::new("needle", true, false),
            &[],
            &FolderSearchConfig::default(),
            || called.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 2,
            |event| {
                if matches!(event, FolderSearchEvent::File(_)) {
                    files += 1;
                }
            },
        );
        assert!(outcome.cancelled);
        assert!(files < 20);
    }

    #[test]
    fn long_line_preview_keeps_match_visible() {
        let directory = tempfile::tempdir().unwrap();
        let wide_prefix = format!("{}needle{}", "字".repeat(80), "尾".repeat(80));
        let ascii_prefix = format!("{}needle{}", "x".repeat(200), "y".repeat(200));
        write(
            &directory.path().join("wide.txt"),
            format!("{wide_prefix}\n{ascii_prefix}\n").as_bytes(),
        );
        let (files, _) = collect(
            directory.path(),
            &SearchQuery::new("needle", true, false),
            &[],
            &FolderSearchConfig::default(),
        );
        assert_eq!(files[0].matches.len(), 2);
        for matched in &files[0].matches {
            assert_eq!(matched.preview_match, "needle");
            assert!(matched.preview_prefix.starts_with('…'));
            let columns: usize = matched
                .preview_prefix
                .chars()
                .map(|ch| ch.width().unwrap_or(0))
                .sum();
            assert!(
                columns <= PREVIEW_BEFORE_COLUMNS + 1,
                "preview prefix must stay narrow enough to show the match: {columns}"
            );
        }
    }

    #[test]
    fn crlf_and_bom_are_normalized() {
        let directory = tempfile::tempdir().unwrap();
        write(
            &directory.path().join("bom.md"),
            b"\xef\xbb\xbfneedle\r\nline needle\r\n",
        );
        let (files, _) = collect(
            directory.path(),
            &SearchQuery::new("needle", true, false),
            &[],
            &FolderSearchConfig::default(),
        );
        assert_eq!(files[0].matches.len(), 2);
        assert!(files[0].matches[0].preview_suffix.is_empty());
        assert_eq!(files[0].matches[1].line, 1);
    }

    #[test]
    fn case_and_whole_word_options_match_document_search() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("a.md"), b"Cat cat concatenate\n");
        let config = FolderSearchConfig::default();
        let (files, _) = collect(
            directory.path(),
            &SearchQuery::new("cat", false, true),
            &[],
            &config,
        );
        assert_eq!(files[0].matches.len(), 2);
        assert_eq!(files[0].matches[0].line, 0);
    }

    #[test]
    fn progress_is_reported_for_large_directories() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..PROGRESS_INTERVAL_FILES {
            write(&directory.path().join(format!("f{index}.md")), b"plain\n");
        }
        let mut progress = 0;
        let outcome = search_folder(
            directory.path(),
            &SearchQuery::new("needle", true, false),
            &[],
            &FolderSearchConfig::default(),
            || false,
            |event| {
                if matches!(event, FolderSearchEvent::Progress(_)) {
                    progress += 1;
                }
            },
        );
        assert_eq!(outcome.stats.scanned_files, PROGRESS_INTERVAL_FILES);
        assert!(progress >= 1);
    }
}
