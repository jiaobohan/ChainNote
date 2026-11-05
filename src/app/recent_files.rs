//! Recently opened/saved paths, de-duplicated through the platform path key.

use std::path::{Path, PathBuf};

use crate::app::platform::paths;

/// M8: keep the most recent ten files.
pub const MAX_RECENT_FILES: usize = 10;

/// Most-recently-used path list. Only paths are stored, never document text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecentFiles {
    paths: Vec<PathBuf>,
}

impl RecentFiles {
    /// Build a de-duplicated list, keeping the order of `input`.
    pub fn new(input: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut recent = Self::default();
        for path in input {
            recent.push_unique(path, false);
        }
        recent.paths.truncate(MAX_RECENT_FILES);
        recent
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Record a successful open/save. The newest entry moves to the front.
    pub fn record(&mut self, path: &Path) {
        self.push_unique(path.to_path_buf(), true);
        self.paths.truncate(MAX_RECENT_FILES);
    }

    /// Remove one path by platform identity.
    pub fn remove(&mut self, path: &Path) {
        let key = paths::path_key(path);
        self.paths
            .retain(|candidate| paths::path_key(candidate) != key);
    }

    pub fn clear(&mut self) {
        self.paths.clear();
    }

    /// Remove entries whose file no longer exists and return them for prompting.
    pub fn remove_missing(&mut self) -> Vec<PathBuf> {
        let mut missing = Vec::new();
        self.paths.retain(|path| {
            if path.is_file() {
                true
            } else {
                missing.push(path.clone());
                false
            }
        });
        missing
    }

    fn push_unique(&mut self, path: PathBuf, front: bool) {
        if path.as_os_str().is_empty() {
            return;
        }
        let key = paths::path_key(&path);
        if let Some(index) = self
            .paths
            .iter()
            .position(|candidate| paths::path_key(candidate) == key)
        {
            if front {
                self.paths.remove(index);
                self.paths.insert(0, path);
            }
            return;
        }
        if front {
            self.paths.insert(0, path);
        } else {
            self.paths.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_keeps_newest_first_and_deduplicates() {
        let mut recent = RecentFiles::default();
        recent.record(Path::new("a.md"));
        recent.record(Path::new("b.md"));
        recent.record(Path::new("a.md"));
        assert_eq!(
            recent.paths(),
            [PathBuf::from("a.md"), PathBuf::from("b.md")]
        );
    }

    #[test]
    fn list_is_capped_at_ten() {
        let mut recent = RecentFiles::default();
        for index in 0..12 {
            recent.record(Path::new(&format!("note-{index}.md")));
        }
        assert_eq!(recent.len(), MAX_RECENT_FILES);
        assert_eq!(recent.paths()[0], PathBuf::from("note-11.md"));
        assert_eq!(recent.paths()[9], PathBuf::from("note-2.md"));
    }

    #[test]
    fn constructor_deduplicates_and_truncates() {
        let recent = RecentFiles::new(
            (0..12)
                .map(|index| PathBuf::from(format!("note-{}.md", index % 11)))
                .chain([PathBuf::from("note-11.md")]),
        );
        assert_eq!(recent.len(), MAX_RECENT_FILES);
        assert_eq!(recent.paths()[0], PathBuf::from("note-0.md"));
    }

    #[test]
    fn remove_and_clear() {
        let mut recent = RecentFiles::new([PathBuf::from("a.md"), PathBuf::from("b.md")]);
        recent.remove(Path::new("a.md"));
        assert_eq!(recent.paths(), [PathBuf::from("b.md")]);
        recent.clear();
        assert!(recent.is_empty());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_deduplicates_by_case_insensitive_key() {
        let directory = tempfile::tempdir().unwrap();
        let lower = directory.path().join("notes.md");
        std::fs::write(&lower, b"x").unwrap();
        let mut recent = RecentFiles::default();
        recent.record(&lower);
        recent.record(&directory.path().join("NOTES.MD"));
        assert_eq!(recent.len(), 1);
    }
}
