//! Node display titles for the workspace tree and editor chrome.
//!
//! A node's filesystem path is its identity; the title is a presentation-only
//! projection. Note suffixes are matched case-sensitively and are never removed
//! from the physical filename. Only lowercase `.md`/`.markdown` are treated as
//! note suffixes; attachments keep their extension so they remain
//! distinguishable from editable notes.
//!
//! Sibling titles are resolved together so the tree never shows two identical
//! labels: folders keep their bare name, while colliding files fall back to
//! their full physical filename.

use std::collections::HashMap;
use std::path::Path;

/// Lowercase note suffixes hidden from node titles. Matching is exact-case.
pub const NOTE_SUFFIXES: [&str; 2] = [".md", ".markdown"];

/// Extensions treated as Markdown when choosing the default view mode.
///
/// This is deliberately broader and case-insensitive compared with
/// [`NOTE_SUFFIXES`]: the open/save dialogs accept `.mdown`, and `README.MD`
/// should still open as a Markdown document. Display titles keep their own
/// exact-case rule so an uppercase suffix remains visible in the tree.
pub const MARKDOWN_EXTENSIONS: [&str; 3] = ["md", "markdown", "mdown"];

/// Default suffix used when creating a new note from a title.
pub const DEFAULT_NOTE_SUFFIX: &str = ".md";

/// Whether `path` names a Markdown document for view-mode selection.
///
/// The extension match is ASCII case-insensitive and also accepts `.mdown`,
/// matching the native open/save dialog filters.
pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            MARKDOWN_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

/// Strip a lowercase note suffix from `name`.
///
/// Returns `None` for empty stems, attachments and uppercase extensions such
/// as `README.MD`.
pub fn strip_note_suffix(name: &str) -> Option<&str> {
    NOTE_SUFFIXES
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix).filter(|stem| !stem.is_empty()))
}

/// The trailing note suffix of `name`, matched case-sensitively.
pub fn note_suffix(name: &str) -> Option<&'static str> {
    NOTE_SUFFIXES
        .iter()
        .copied()
        .find(|suffix| name.len() > suffix.len() && name.ends_with(suffix))
}

/// Display title for one file or folder name.
///
/// Folders keep their name. Files strip only a lowercase note suffix; all
/// other names, including attachments and uppercase `.MD`, are unchanged.
pub fn node_title(name: &str, is_dir: bool) -> String {
    if is_dir {
        name.to_owned()
    } else {
        strip_note_suffix(name).unwrap_or(name).to_owned()
    }
}

/// Build a physical filename from a title and a fixed suffix.
///
/// Any note suffix already typed into the title is stripped first, so
/// `todo.md` with suffix `.md` becomes `todo.md`, not `todo.md.md`. Matching
/// stays case-sensitive: `README.MD` is treated as part of the title.
pub fn file_name_for_title(title: &str, suffix: &str) -> String {
    let title = title.trim();
    // `.` and `..` are relative directories, not titles. Keep them unchanged so
    // the file-operation validator rejects them instead of turning them into
    // different (but valid) dot-prefixed names by appending a suffix.
    if title == "." || title == ".." {
        return title.to_owned();
    }
    let stem = strip_note_suffix(title).unwrap_or(title);
    let mut name = String::with_capacity(stem.len() + suffix.len());
    name.push_str(stem);
    name.push_str(suffix);
    name
}

/// Resolve display titles for one visible sibling group.
///
/// `entries` yields `(physical file name, is_dir)`. A shared title is resolved
/// deterministically:
///
/// - folders keep the bare title;
/// - every file in the collision falls back to its full physical name;
/// - matching is case-sensitive, so `Note.md` and `note.md` do not collide.
///
/// Callers pass only visible rows, so a hidden folder note never forces a
/// sibling file to expose its extension.
pub fn resolve_titles<'a, I>(entries: I) -> Vec<String>
where
    I: IntoIterator<Item = (&'a str, bool)>,
{
    let entries = entries.into_iter().collect::<Vec<_>>();
    let base = entries
        .iter()
        .map(|(name, is_dir)| node_title(name, *is_dir))
        .collect::<Vec<_>>();
    let mut counts = HashMap::<String, usize>::new();
    for title in &base {
        *counts.entry(title.clone()).or_insert(0) += 1;
    }
    entries
        .iter()
        .enumerate()
        .map(|(index, (name, is_dir))| {
            if !*is_dir && counts.get(&base[index]).copied().unwrap_or(0) > 1 {
                (*name).to_owned()
            } else {
                base[index].clone()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(entries: &[(&str, bool)]) -> Vec<String> {
        resolve_titles(entries.iter().copied())
    }

    #[test]
    fn markdown_paths_accept_dialog_suffixes_case_insensitively() {
        for name in [
            "note.md",
            "note.markdown",
            "note.mdown",
            "README.MD",
            "Notes.Markdown",
        ] {
            assert!(is_markdown_path(Path::new(name)), "{name}");
        }
        for name in [
            "note.txt",
            "note.md.txt",
            "note",
            "LICENSE",
            "photo.png",
            ".md",
        ] {
            assert!(!is_markdown_path(Path::new(name)), "{name}");
        }
        assert!(!is_markdown_path(Path::new("")));
    }

    #[test]
    fn note_suffixes_are_case_sensitive_and_keep_multi_dot_stems() {
        assert_eq!(node_title("todo.md", false), "todo");
        assert_eq!(node_title("todo.markdown", false), "todo");
        assert_eq!(node_title("meeting.2026.md", false), "meeting.2026");
        assert_eq!(node_title("README.MD", false), "README.MD");
        assert_eq!(node_title("notes.Markdown", false), "notes.Markdown");
        assert_eq!(node_title("photo.png", false), "photo.png");
        assert_eq!(node_title("no-extension", false), "no-extension");
        assert_eq!(node_title(".md", false), ".md");
    }

    #[test]
    fn folders_never_lose_a_dot_suffix() {
        assert_eq!(node_title("notes.md", true), "notes.md");
        assert_eq!(node_title("v1.2", true), "v1.2");
    }

    #[test]
    fn folder_wins_the_bare_title_and_colliding_files_expose_their_names() {
        assert_eq!(
            titles(&[("docs", true), ("docs.md", false), ("docs.markdown", false)]),
            ["docs", "docs.md", "docs.markdown"]
        );
    }

    #[test]
    fn file_only_collisions_expose_every_physical_name() {
        assert_eq!(
            titles(&[("a.md", false), ("a.markdown", false), ("a", false)]),
            ["a.md", "a.markdown", "a"]
        );
    }

    #[test]
    fn collisions_are_case_sensitive() {
        assert_eq!(
            titles(&[("Note.md", false), ("note.md", false)]),
            ["Note", "note"]
        );
    }

    #[test]
    fn hidden_suffixes_do_not_force_a_sibling_extension() {
        assert_eq!(
            titles(&[("docs", true), ("todo.md", false)]),
            ["docs", "todo"]
        );
    }

    #[test]
    fn titles_build_physical_note_names_idempotently() {
        assert_eq!(file_name_for_title("todo", ".md"), "todo.md");
        assert_eq!(file_name_for_title("todo.md", ".md"), "todo.md");
        assert_eq!(file_name_for_title("todo.markdown", ".md"), "todo.md");
        assert_eq!(
            file_name_for_title("meeting.2026.md", ".md"),
            "meeting.2026.md"
        );
        assert_eq!(file_name_for_title("README.MD", ".md"), "README.MD.md");
        assert_eq!(file_name_for_title("todo.md", ".markdown"), "todo.markdown");
        assert_eq!(file_name_for_title(" todo ", ".md"), "todo.md");
        assert_eq!(file_name_for_title(".", ".md"), ".");
        assert_eq!(file_name_for_title(" .. ", ".md"), "..");
    }
}
