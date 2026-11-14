//! Lazily scanned folder tree for the left workspace sidebar (M10).
//!
//! The tree owns folder metadata only, never document text. Directories are
//! read one level at a time; UI-facing rows are flattened on demand and the
//! Slint bridge maps them to a small DTO. All visible regular files are listed;
//! hidden entries and symlinks are skipped so the tree cannot follow link cycles
//! or show `.git` and similar metadata folders.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::platform::paths;

/// Upper bound for one directory listing, so a huge folder stays responsive.
pub const MAX_DIRECTORY_ENTRIES: usize = 2_000;

/// Folder-tree failures. Errors never contain document text.
#[derive(Debug, Error)]
pub enum FolderError {
    #[error("无法读取文件夹 {path}：{source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("该路径不是文件夹：{0}")]
    NotDirectory(PathBuf),
}

/// One flattened row visible in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRow {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
    pub expanded: bool,
}

/// What happened when a row was activated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderActivation {
    Expanded,
    Collapsed,
    /// The row is a file; the bridge should attempt to open it in a tab.
    File(PathBuf),
}

#[derive(Debug, Clone)]
struct Node {
    path: PathBuf,
    name: String,
    is_dir: bool,
    /// `None` means the directory has not been read yet. Files always use
    /// `None` and are never expanded.
    children: Option<Vec<usize>>,
}

#[derive(Debug, Clone)]
struct ScannedEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

/// Root folder plus every directory that has been scanned so far.
///
/// `expanded` keeps nested expansion state while a parent is collapsed. Paths
/// in the tree always come from the same normalized root, so plain `PathBuf`
/// equality is sufficient inside this module.
#[derive(Debug, Default)]
pub struct FolderTree {
    root: Option<PathBuf>,
    root_name: String,
    nodes: Vec<Node>,
    expanded: HashSet<PathBuf>,
    warnings: Vec<String>,
}

impl FolderTree {
    /// Open a folder, replacing the current tree only after it was read
    /// successfully. A failed open preserves the previous workspace.
    pub fn open(&mut self, path: &Path) -> Result<(), FolderError> {
        let mut next = Self::default();
        next.load(path)?;
        *self = next;
        Ok(())
    }

    fn load(&mut self, path: &Path) -> Result<(), FolderError> {
        let absolute = paths::absolute_path(path);
        let root = paths::storage_path(&absolute);
        let metadata = fs::metadata(&root).map_err(|source| FolderError::Read {
            path: root.clone(),
            source,
        })?;
        if !metadata.is_dir() {
            return Err(FolderError::NotDirectory(root));
        }
        let root_name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| root.display().to_string());
        self.root = Some(root.clone());
        self.root_name = root_name;
        self.nodes.push(Node {
            path: root.clone(),
            name: String::new(),
            is_dir: true,
            children: None,
        });
        self.expanded.insert(root);
        self.ensure_children(0)
    }

    /// Re-read the root and every directory that was expanded before. Missing
    /// subdirectories are dropped with a warning; a root failure keeps the old
    /// tree and is returned to the caller.
    pub fn refresh(&mut self) -> Result<(), FolderError> {
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        let mut expanded: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        // Parents must be scanned before nested expanded directories can be
        // found in the rebuilt node list.
        expanded.sort_by_key(|path| path.components().count());

        let mut next = Self::default();
        next.load(&root)?;
        for path in expanded {
            if path == root {
                continue;
            }
            let Some(index) = next.node_index_for_path(&path) else {
                continue;
            };
            if !next.nodes[index].is_dir {
                continue;
            }
            next.expanded.insert(path.clone());
            if let Err(error) = next.ensure_children(index) {
                next.expanded.remove(&path);
                next.warn(format!("无法刷新子文件夹：{error}"));
            }
        }
        *self = next;
        Ok(())
    }

    /// Close the workspace and release all cached directory entries.
    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn is_open(&self) -> bool {
        self.root.is_some()
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn root_name(&self) -> &str {
        &self.root_name
    }

    /// Flatten currently visible rows (directories first, then files, both
    /// case-insensitively sorted by name).
    pub fn rows(&self) -> Vec<FolderRow> {
        let mut rows = Vec::new();
        let Some(children) = self.nodes.first().and_then(|node| node.children.as_ref()) else {
            return rows;
        };
        for &index in children {
            self.collect_rows(index, 0, &mut rows);
        }
        rows
    }

    /// One currently visible row by flat index.
    pub fn row(&self, row_index: usize) -> Option<FolderRow> {
        self.rows().into_iter().nth(row_index)
    }

    /// Rebase stored expansion state after a directory rename. `refresh` then
    /// rescans the new paths and keeps nested folders open.
    pub fn rebase_expanded(&mut self, old_root: &Path, new_root: &Path) {
        self.expanded = self
            .expanded
            .iter()
            .map(|path| {
                paths::rebase_path(path, old_root, new_root).unwrap_or_else(|| path.clone())
            })
            .collect();
    }

    /// Expand every ancestor directory of `path` that lies inside the
    /// workspace, so the active file can be shown and highlighted. This is the
    /// folder-tree counterpart of the outline's active-section highlight; it is
    /// best-effort and stores scan warnings instead of failing tab switches.
    /// Returns whether the visible tree changed.
    pub fn reveal(&mut self, path: &Path) -> bool {
        let Some(root) = self.root.clone() else {
            return false;
        };
        let absolute = paths::storage_path(&paths::absolute_path(path));
        let Ok(relative) = absolute.strip_prefix(&root) else {
            return false;
        };
        if relative.as_os_str().is_empty() {
            return false;
        }

        let mut current = root;
        let mut changed = false;
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            // The last component is the file itself; only its ancestors are
            // expanded. A direct child therefore needs no tree change.
            if components.peek().is_none() {
                break;
            }
            current.push(component);
            let Some(index) = self.node_index_for_path(&current) else {
                return changed;
            };
            if !self.nodes[index].is_dir {
                return changed;
            }
            if let Err(error) = self.ensure_children(index) {
                self.warn(format!("无法展开活动文件所在目录：{error}"));
                return changed;
            }
            if self.expanded.insert(current.clone()) {
                changed = true;
            }
        }
        changed
    }

    /// Expand/collapse a directory row or return the path of a file row.
    pub fn activate(&mut self, row_index: usize) -> Result<Option<FolderActivation>, FolderError> {
        let Some(row) = self.rows().get(row_index).cloned() else {
            return Ok(None);
        };
        if !row.is_dir {
            return Ok(Some(FolderActivation::File(row.path)));
        }
        let Some(index) = self.node_index_for_path(&row.path) else {
            return Ok(None);
        };
        if self.expanded.remove(&row.path) {
            return Ok(Some(FolderActivation::Collapsed));
        }
        self.ensure_children(index)?;
        self.expanded.insert(row.path);
        Ok(Some(FolderActivation::Expanded))
    }

    /// Drain non-fatal scan warnings (unreadable entries, truncated folders).
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    fn collect_rows(&self, index: usize, depth: usize, rows: &mut Vec<FolderRow>) {
        let Some(node) = self.nodes.get(index) else {
            return;
        };
        let expanded = node.is_dir && self.expanded.contains(&node.path);
        rows.push(FolderRow {
            path: node.path.clone(),
            name: node.name.clone(),
            is_dir: node.is_dir,
            depth,
            expanded,
        });
        if !expanded {
            return;
        }
        if let Some(children) = &node.children {
            for &child in children {
                self.collect_rows(child, depth + 1, rows);
            }
        }
    }

    fn ensure_children(&mut self, index: usize) -> Result<(), FolderError> {
        if self
            .nodes
            .get(index)
            .is_none_or(|node| node.children.is_some())
        {
            return Ok(());
        }
        let path = self.nodes[index].path.clone();
        let scanned = self.scan_directory(&path)?;
        let mut children = Vec::with_capacity(scanned.len());
        for entry in scanned {
            let child_index = self.nodes.len();
            self.nodes.push(Node {
                path: entry.path,
                name: entry.name,
                is_dir: entry.is_dir,
                children: None,
            });
            children.push(child_index);
        }
        self.nodes[index].children = Some(children);
        Ok(())
    }

    fn scan_directory(&mut self, path: &Path) -> Result<Vec<ScannedEntry>, FolderError> {
        let reader = fs::read_dir(path).map_err(|source| FolderError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let mut entries = Vec::new();
        let mut truncated = false;
        for entry in reader {
            let entry = match entry {
                Ok(entry) => entry,
                Err(source) => {
                    self.warn(format!(
                        "无法读取文件夹中的一项（{}）：{source}",
                        path.display()
                    ));
                    continue;
                }
            };
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(source) => {
                    self.warn(format!(
                        "无法读取文件类型 {}：{source}",
                        entry.path().display()
                    ));
                    continue;
                }
            };
            // Symlinks are skipped instead of followed: a link cycle must not
            // make the lazily expanded tree recurse forever.
            if file_type.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let file_path = entry.path();
            if file_type.is_dir() {
                entries.push(ScannedEntry {
                    path: file_path,
                    name,
                    is_dir: true,
                });
            } else if file_type.is_file() {
                entries.push(ScannedEntry {
                    path: file_path,
                    name,
                    is_dir: false,
                });
            } else {
                continue;
            }
            if entries.len() >= MAX_DIRECTORY_ENTRIES {
                truncated = true;
                break;
            }
        }
        if truncated {
            self.warn(format!(
                "文件夹 {} 超过 {MAX_DIRECTORY_ENTRIES} 个可显示项，已截断显示。",
                path.display()
            ));
        }
        entries.sort_by(|left, right| {
            right
                .is_dir
                .cmp(&left.is_dir)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(entries)
    }

    fn node_index_for_path(&self, path: &Path) -> Option<usize> {
        self.nodes.iter().position(|node| node.path == path)
    }

    fn warn(&mut self, message: String) {
        // A folder with many unreadable entries must not build an unbounded
        // warning list; the error strip only has room for a short summary.
        if self.warnings.len() < 5 {
            self.warnings.push(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, "x").unwrap();
    }

    fn names(tree: &FolderTree) -> Vec<String> {
        tree.rows().into_iter().map(|row| row.name).collect()
    }

    #[test]
    fn rows_list_directories_first_and_include_every_visible_file() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("notes.md"));
        write(&directory.path().join("README.MD"));
        write(&directory.path().join("plain.txt"));
        write(&directory.path().join("image.png"));
        write(&directory.path().join("archive.zip"));
        write(&directory.path().join("no-extension"));
        write(&directory.path().join(".hidden.md"));
        fs::create_dir(directory.path().join("z-folder")).unwrap();
        fs::create_dir(directory.path().join("a-folder")).unwrap();

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let rows = tree.rows();
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            [
                "a-folder",
                "z-folder",
                "archive.zip",
                "image.png",
                "no-extension",
                "notes.md",
                "plain.txt",
                "README.MD",
            ]
        );
        assert!(rows[0].is_dir);
        assert!(rows[2..].iter().all(|row| !row.is_dir));
        assert!(tree.take_warnings().is_empty());
    }

    #[test]
    fn nested_directories_expand_collapse_and_keep_depth() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("chapter/one.md"));
        write(&directory.path().join("chapter/deeper/two.txt"));

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(names(&tree), ["chapter"]);

        let activation = tree.activate(0).unwrap();
        assert_eq!(activation, Some(FolderActivation::Expanded));
        assert_eq!(names(&tree), ["chapter", "deeper", "one.md"]);
        let rows = tree.rows();
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[2].depth, 1);

        let activation = tree.activate(1).unwrap();
        assert_eq!(activation, Some(FolderActivation::Expanded));
        let rows = tree.rows();
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            ["chapter", "deeper", "two.txt", "one.md"]
        );
        assert_eq!(rows[2].depth, 2);

        assert_eq!(tree.activate(0).unwrap(), Some(FolderActivation::Collapsed));
        assert_eq!(names(&tree), ["chapter"]);

        // Collapsing a parent hides descendants but retains their expansion
        // state when the parent is opened again.
        assert_eq!(tree.activate(0).unwrap(), Some(FolderActivation::Expanded));
        assert_eq!(
            tree.rows()
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["chapter", "deeper", "two.txt", "one.md"]
        );
    }

    #[test]
    fn reveal_expands_only_ancestors_inside_the_workspace() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("chapter/deeper/note.md");
        write(&note);
        let outside = tempfile::tempdir().unwrap();
        let outside_note = outside.path().join("outside.md");
        write(&outside_note);

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(names(&tree), ["chapter"]);

        assert!(tree.reveal(&note));
        let rows = tree.rows();
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            ["chapter", "deeper", "note.md"]
        );
        assert_eq!(rows[2].depth, 2);

        let before = names(&tree);
        assert!(!tree.reveal(&outside_note));
        assert_eq!(names(&tree), before);

        // A second reveal of the same file is a no-op for visible state.
        assert!(!tree.reveal(&note));
    }

    #[test]
    fn file_rows_return_their_path_and_do_not_mutate_the_tree() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("note.md");
        write(&file);
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let before = tree.rows();
        let activation = tree.activate(0).unwrap();
        assert_eq!(activation, Some(FolderActivation::File(file)));
        assert_eq!(tree.rows(), before);
    }

    #[test]
    fn refresh_preserves_expansion_and_picks_up_new_files() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("chapter/one.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.activate(0).unwrap();
        assert_eq!(names(&tree), ["chapter", "one.md"]);

        write(&directory.path().join("chapter/two.md"));
        tree.refresh().unwrap();
        assert_eq!(names(&tree), ["chapter", "one.md", "two.md"]);
    }

    #[test]
    fn failed_open_preserves_the_previous_workspace() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("note.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let before = tree.rows();

        let missing = directory.path().join("missing");
        assert!(tree.open(&missing).is_err());
        assert_eq!(tree.root(), Some(directory.path()));
        assert_eq!(tree.rows(), before);
    }

    #[test]
    fn a_file_path_is_not_accepted_as_a_folder() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("note.md");
        write(&file);
        let mut tree = FolderTree::default();
        assert!(matches!(
            tree.open(&file),
            Err(FolderError::NotDirectory(_))
        ));
        assert!(!tree.is_open());
    }

    #[test]
    fn close_releases_the_tree() {
        let directory = tempfile::tempdir().unwrap();
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert!(tree.is_open());
        tree.close();
        assert!(!tree.is_open());
        assert!(tree.rows().is_empty());
    }
}
