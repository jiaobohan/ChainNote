//! Recently opened/saved paths, de-duplicated through the platform path key.
//!
//! The same bounded list backs recent files and recent workspace folders; the
//! caller decides which paths to record and which existence check to apply.

use std::path::{Path, PathBuf};

use crate::app::platform::paths;

/// M8 default: keep the most recent ten files (M9 makes this configurable).
pub const MAX_RECENT_FILES: usize = 10;

/// Recent workspace folders use the same bounded history as files.
pub const MAX_RECENT_FOLDERS: usize = MAX_RECENT_FILES;

/// Most-recently-used path list. Only paths are stored, never document text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFiles {
    paths: Vec<PathBuf>,
    max: usize,
}

impl Default for RecentFiles {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            max: MAX_RECENT_FILES,
        }
    }
}

impl RecentFiles {
    /// Build a de-duplicated list, keeping the order of `input`.
    pub fn new(input: impl IntoIterator<Item = PathBuf>) -> Self {
        Self::with_max(input, MAX_RECENT_FILES)
    }

    /// Build a list with an explicit limit. `max` is clamped to at least 1.
    pub fn with_max(input: impl IntoIterator<Item = PathBuf>, max: usize) -> Self {
        let mut recent = Self {
            paths: Vec::new(),
            max: max.max(1),
        };
        for path in input {
            recent.push_unique(path, false);
        }
        recent.paths.truncate(recent.max);
        recent
    }

    /// Change the limit and drop entries beyond it.
    pub fn set_max(&mut self, max: usize) {
        self.max = max.max(1);
        self.paths.truncate(self.max);
    }

    pub fn max(&self) -> usize {
        self.max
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
        self.paths.truncate(self.max);
    }

    /// Rebase entries after a file or directory rename, preserving order.
    pub fn rename_paths(&mut self, old_root: &Path, new_root: &Path) {
        for path in &mut self.paths {
            if let Some(rebased) = paths::rebase_path(path, old_root, new_root) {
                *path = rebased;
            }
        }
    }

    /// Remove entries at or below a deleted file/folder.
    pub fn remove_paths_under(&mut self, root: &Path) {
        self.paths
            .retain(|candidate| !paths::is_within(candidate, root));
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
        self.remove_missing_where(Path::is_file)
    }

    /// Remove folder entries that no longer exist and return them for prompting.
    pub fn remove_missing_folders(&mut self) -> Vec<PathBuf> {
        self.remove_missing_where(Path::is_dir)
    }

    fn remove_missing_where(&mut self, exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        let mut missing = Vec::new();
        self.paths.retain(|path| {
            if exists(path) {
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
    fn custom_limit_truncates_and_applies_to_new_entries() {
        let mut recent = RecentFiles::with_max(
            (0..5).map(|index| PathBuf::from(format!("note-{index}.md"))),
            3,
        );
        assert_eq!(recent.len(), 3);
        assert_eq!(recent.max(), 3);
        recent.record(Path::new("new.md"));
        assert_eq!(recent.len(), 3);
        assert_eq!(recent.paths()[0], PathBuf::from("new.md"));

        recent.set_max(1);
        assert_eq!(recent.paths(), [PathBuf::from("new.md")]);
        recent.set_max(0);
        assert_eq!(recent.max(), 1);
    }

    #[test]
    fn remove_and_clear() {
        let mut recent = RecentFiles::new([PathBuf::from("a.md"), PathBuf::from("b.md")]);
        recent.remove(Path::new("a.md"));
        assert_eq!(recent.paths(), [PathBuf::from("b.md")]);
        recent.clear();
        assert!(recent.is_empty());
    }

    #[test]
    fn missing_folders_are_removed_and_existing_folders_kept() {
        let directory = tempfile::tempdir().unwrap();
        let existing = directory.path().join("notes");
        std::fs::create_dir(&existing).unwrap();
        let missing = directory.path().join("gone");
        let file = directory.path().join("notes.md");
        std::fs::write(&file, b"x").unwrap();

        let mut recent = RecentFiles::new([existing.clone(), missing.clone(), file.clone()]);
        let removed = recent.remove_missing_folders();
        assert_eq!(removed, [missing, file]);
        assert_eq!(recent.paths(), [existing]);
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
