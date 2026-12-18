//! Lazily scanned folder tree for the left workspace sidebar (M10).
//!
//! The tree owns folder metadata only, never document text. Directories are
//! read one level at a time; UI-facing rows are flattened on demand and the
//! Slint bridge maps them to a small DTO. All regular files and directories are
//! listed, including dot-prefixed names; only the folder's own reserved note
//! (`.<folder-name>.md`) is hidden. Symlinks are skipped so the tree cannot
//! follow link cycles. The folder's own reserved note is hidden by default;
//! `show_folder_notes` can expose it for users who need the physical file.

use std::cell::Cell;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::i18n;
use crate::app::node_title;
use crate::app::platform::paths;

/// Upper bound for one directory listing, so a huge folder stays responsive.
pub const MAX_DIRECTORY_ENTRIES: usize = 2_000;

/// Folder-tree failures. Errors never contain document text.
#[derive(Debug, Error)]
pub enum FolderError {
    #[error("Could not read folder {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Path is not a directory: {0}")]
    NotDirectory(PathBuf),
}

impl FolderError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Read { path, source } => i18n::trf(
                "Could not read folder {path}: {source}",
                &[
                    ("path", path.display().to_string()),
                    ("source", source.to_string()),
                ],
            ),
            Self::NotDirectory(path) => i18n::trf(
                "Path is not a directory: {path}",
                &[("path", path.display().to_string())],
            ),
        }
    }
}

/// One flattened row visible in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRow {
    /// Filesystem identity of the node (a file or a directory).
    pub path: PathBuf,
    /// The document opened by this node. Files use their own path; folders use
    /// `<folder>/.<folder-name>.md` and may point at a file that does not exist
    /// yet (the bridge then opens a path-bound empty document).
    pub content_path: Option<PathBuf>,
    /// Physical file or folder name. Kept for operations, accessibility and
    /// full-name disambiguation.
    pub name: String,
    /// Presentation-only node title. Note extensions are hidden; sibling
    /// collisions fall back to the physical name. Never persisted.
    pub title: String,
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

/// Result of collapsing the directory that contains the active document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveDirectoryCollapse {
    /// The closest expanded directory was collapsed and is no longer expanded.
    Collapsed(PathBuf),
    NoWorkspace,
    OutsideWorkspace,
    /// No ancestor directory of the active document is currently expanded, so
    /// there is nothing left to fold. The fixed root header is never a
    /// foldable row.
    NothingExpanded,
}

#[derive(Debug, Clone)]
struct Node {
    path: PathBuf,
    name: String,
    is_dir: bool,
    /// `None` means the directory has not been read yet. Files always use
    /// `None` and are never expanded.
    children: Option<Vec<usize>>,
    /// Lazily probed answer to "does this directory show a child row?".
    /// Document mode sorts parents first; the probe result is cached until the
    /// next refresh so flattening does not read the same directory again.
    has_children: Cell<Option<bool>>,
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
    /// Document mode keeps the tree hierarchy but treats folders as documents.
    document_mode: bool,
    /// Whether the reserved folder note (`.<folder>.md`) is listed as a child.
    show_folder_notes: bool,
}

impl FolderTree {
    /// Open a folder, replacing the current tree only after it was read
    /// successfully. A failed open preserves the previous workspace.
    pub fn open(&mut self, path: &Path) -> Result<(), FolderError> {
        let document_mode = self.document_mode;
        let show_folder_notes = self.show_folder_notes;
        let mut next = Self {
            document_mode,
            show_folder_notes,
            ..Self::default()
        };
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
            has_children: Cell::new(None),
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

        let mut next = Self {
            document_mode: self.document_mode,
            show_folder_notes: self.show_folder_notes,
            ..Self::default()
        };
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
                next.warn(i18n::trf(
                    "Could not refresh subfolder: {error}",
                    &[("error", error.user_message())],
                ));
            }
        }
        *self = next;
        Ok(())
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

    /// Whether folders are presented as document nodes.
    pub fn is_document_mode(&self) -> bool {
        self.document_mode
    }

    /// Whether the reserved folder note is shown as a child node.
    pub fn show_folder_notes(&self) -> bool {
        self.show_folder_notes
    }

    /// Change whether reserved folder notes are listed. The caller must
    /// refresh the tree to rescan expanded directories.
    pub fn set_show_folder_notes(&mut self, show: bool) -> bool {
        if self.show_folder_notes == show {
            return false;
        }
        self.show_folder_notes = show;
        // The probe hides the reserved folder note, so cached child counts are
        // stale even when the caller does not rescan every directory.
        for node in &mut self.nodes {
            node.has_children.set(None);
        }
        true
    }

    /// Change the presentation mode. The tree does not rescan here: only the
    /// document-mode sort changes while flattening; each folder's own reserved
    /// note is skipped by the directory scanner unless `show_folder_notes` is
    /// enabled.
    pub fn set_document_mode(&mut self, document_mode: bool) -> bool {
        if self.document_mode == document_mode {
            return false;
        }
        self.document_mode = document_mode;
        true
    }

    /// Path of the same-name Markdown note that backs a folder node.
    ///
    /// Uses `OsString` so a non-UTF-8 folder name remains a valid path rather
    /// than being replaced by its lossy display form.
    pub fn root_note_path(&self) -> Option<PathBuf> {
        self.root.as_deref().and_then(root_note_path)
    }

    /// Flatten currently visible rows. Tree mode keeps directories first; in
    /// document mode nodes with visible children come first, then every node
    /// is sorted by title and each folder's note file is hidden.
    pub fn rows(&self) -> Vec<FolderRow> {
        let mut rows = Vec::new();
        for (index, title) in self.titled_children(0) {
            self.collect_rows(index, 0, title, &mut rows);
        }
        rows
    }

    /// Direct visible children of one folder, without recursing.
    ///
    /// This is the single query used by the child nodes panel. It lazily
    /// scans the folder once, applies the same reserved-note/symlink/limit
    /// rules as the tree, and never changes the folder's expanded state.
    pub fn children_of(&mut self, folder: &Path) -> Result<Vec<FolderRow>, FolderError> {
        let Some(index) = self.node_index_for_key(folder) else {
            return Err(FolderError::NotDirectory(folder.to_path_buf()));
        };
        if !self.nodes[index].is_dir {
            return Err(FolderError::NotDirectory(folder.to_path_buf()));
        }
        self.ensure_children(index)?;
        Ok(self
            .titled_children(index)
            .into_iter()
            .filter_map(|(child, title)| self.row_for_node(child, 0, title))
            .collect())
    }

    /// Whether `path` is a directory node currently present in this tree.
    pub fn is_directory_node(&self, path: &Path) -> bool {
        self.node_index_for_key(path)
            .is_some_and(|index| self.nodes[index].is_dir)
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
    /// workspace, so an explicitly opened file can be shown and highlighted.
    /// Tab switches intentionally do not call this: they must preserve the
    /// tree's current expansion state. The operation is best-effort and stores
    /// scan warnings instead of failing the open action. Returns whether the
    /// visible tree changed.
    pub fn reveal(&mut self, path: &Path) -> bool {
        let Some(root) = self.root.clone() else {
            return false;
        };
        let absolute = paths::storage_path(&paths::absolute_path(path));
        // In document mode the active document is a folder note; highlight its
        // folder row (the note file itself is hidden from the tree).
        let target = if self.document_mode {
            folder_node_for_document(&absolute).unwrap_or(absolute)
        } else {
            absolute
        };
        let relative = target
            .strip_prefix(&root)
            .ok()
            .map(Path::to_path_buf)
            .or_else(|| {
                paths::is_within(&target, &root).then(|| {
                    target
                        .components()
                        .skip(root.components().count())
                        .collect::<PathBuf>()
                })
            });
        let Some(relative) = relative else {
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
            let Some(index) = self.node_index_for_key(&current) else {
                return changed;
            };
            if !self.nodes[index].is_dir {
                return changed;
            }
            if let Err(error) = self.ensure_children(index) {
                self.warn(i18n::trf(
                    "Could not expand the active file's folder: {error}",
                    &[("error", error.user_message())],
                ));
                return changed;
            }
            if self.expanded.insert(current.clone()) {
                changed = true;
            }
        }
        changed
    }

    /// Collapse the closest expanded directory that contains `path`.
    ///
    /// The search starts at the directory that represents the active document.
    /// In document mode a folder note starts at its own folder node (the note
    /// row itself is hidden); every other document starts at its parent
    /// directory. Repeated calls therefore walk upward one expanded directory
    /// per click. The workspace root header is always expanded and is not a
    /// foldable row, so the walk stops before it. Directories that are already
    /// collapsed are skipped instead of being re-collapsed, so the button can
    /// never fold a hidden parent before it is visible.
    pub fn collapse_active_directory(&mut self, path: &Path) -> ActiveDirectoryCollapse {
        let Some(root) = self.root.clone() else {
            return ActiveDirectoryCollapse::NoWorkspace;
        };
        let absolute = paths::storage_path(&paths::absolute_path(path));
        if !paths::is_within(&absolute, &root) {
            return ActiveDirectoryCollapse::OutsideWorkspace;
        }
        let start = if self.document_mode {
            folder_node_for_document(&absolute).unwrap_or(absolute)
        } else {
            absolute
        };
        let root_key = paths::path_key(&root);
        let mut current = Some(start.as_path());
        while let Some(directory) = current {
            if !paths::is_within(directory, &root) {
                break;
            }
            // The root is a fixed header, not a tree row: `rows()` always
            // lists its children, so its expanded flag has no visible effect.
            if paths::path_key(directory) == root_key {
                break;
            }
            if let Some(index) = self.node_index_for_key(directory)
                && self.nodes[index].is_dir
                && self.expanded.remove(directory)
            {
                return ActiveDirectoryCollapse::Collapsed(directory.to_path_buf());
            }
            current = directory.parent();
        }
        ActiveDirectoryCollapse::NothingExpanded
    }

    /// Expand/collapse a directory row or return the path of a file row.
    pub fn activate(&mut self, row_index: usize) -> Result<Option<FolderActivation>, FolderError> {
        let Some(row) = self.rows().get(row_index).cloned() else {
            return Ok(None);
        };
        if !row.is_dir {
            return Ok(Some(FolderActivation::File(row.path)));
        }
        self.toggle(row_index)
    }

    /// Toggle a directory row without opening its document. Files are a no-op.
    pub fn toggle(&mut self, row_index: usize) -> Result<Option<FolderActivation>, FolderError> {
        let Some(row) = self.rows().get(row_index).cloned() else {
            return Ok(None);
        };
        if !row.is_dir {
            return Ok(None);
        }
        let Some(index) = self.node_index_for_key(&row.path) else {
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

    fn collect_rows(&self, index: usize, depth: usize, title: String, rows: &mut Vec<FolderRow>) {
        let Some(row) = self.row_for_node(index, depth, title) else {
            return;
        };
        let expanded = row.expanded;
        rows.push(row);
        if !expanded {
            return;
        }
        for (child, title) in self.titled_children(index) {
            self.collect_rows(child, depth + 1, title, rows);
        }
    }

    fn row_for_node(&self, index: usize, depth: usize, title: String) -> Option<FolderRow> {
        let node = self.nodes.get(index)?;
        let expanded = node.is_dir && self.expanded.contains(&node.path);
        Some(FolderRow {
            path: node.path.clone(),
            content_path: if node.is_dir {
                folder_note_path(&node.path)
            } else {
                Some(node.path.clone())
            },
            name: node.name.clone(),
            title,
            is_dir: node.is_dir,
            depth,
            expanded,
        })
    }

    /// Child indices visible in the current mode. Sorting and title collision
    /// resolution happen in [`Self::titled_children`].
    fn visible_children(&self, index: usize) -> Vec<usize> {
        let Some(node) = self.nodes.get(index) else {
            return Vec::new();
        };
        let Some(children) = &node.children else {
            return Vec::new();
        };
        children.to_vec()
    }

    /// Visible children with resolved display titles, sorted for display.
    ///
    /// Tree mode keeps directories first. Document mode puts nodes that have a
    /// visible child row before leaves, so a folder never falls below the
    /// notes it contains. Titles are compared case-sensitively and physical
    /// names break ties so refresh order stays deterministic.
    fn titled_children(&self, index: usize) -> Vec<(usize, String)> {
        let children = self.visible_children(index);
        let titles = node_title::resolve_titles(children.iter().map(|&child| {
            let node = &self.nodes[child];
            (node.name.as_str(), node.is_dir)
        }));
        let mut titled = children.into_iter().zip(titles).collect::<Vec<_>>();
        titled.sort_by(|(left_index, left_title), (right_index, right_title)| {
            let left = &self.nodes[*left_index];
            let right = &self.nodes[*right_index];
            let node_order = if self.document_mode {
                // `true` (has children) must sort before `false`.
                self.has_children(*right_index)
                    .cmp(&self.has_children(*left_index))
            } else {
                right.is_dir.cmp(&left.is_dir)
            };
            node_order
                .then_with(|| left_title.cmp(right_title))
                .then_with(|| left.name.cmp(&right.name))
        });
        titled
    }

    /// Whether one node currently shows at least one child row.
    ///
    /// Directories are read lazily, but document mode needs the answer for
    /// every visible row. Unread directories are probed once and the result is
    /// cached until the next refresh; files never have children.
    fn has_children(&self, index: usize) -> bool {
        let Some(node) = self.nodes.get(index) else {
            return false;
        };
        if !node.is_dir {
            return false;
        }
        if let Some(children) = &node.children {
            return !children.is_empty();
        }
        if let Some(known) = node.has_children.get() {
            return known;
        }
        let known = self.directory_has_visible_child(&node.path);
        node.has_children.set(Some(known));
        known
    }

    /// Probe a directory until one visible entry is found.
    ///
    /// Uses the scanner's visibility rules so the answer matches what
    /// expanding the directory would show. Read errors count as "no
    /// children"; expansion reports the real error.
    fn directory_has_visible_child(&self, path: &Path) -> bool {
        let Ok(reader) = fs::read_dir(path) else {
            return false;
        };
        reader.flatten().any(|entry| {
            entry
                .file_type()
                .ok()
                .and_then(|file_type| self.visible_entry(path, file_type, &entry.file_name()))
                .is_some()
        })
    }

    /// Whether one directory entry becomes a tree row, and whether it is a
    /// directory.
    ///
    /// Symlinks are skipped instead of followed so a link cycle cannot make
    /// the lazily expanded tree recurse forever. Only the folder's own reserved
    /// note (`.<folder-name>.md`) is hidden; other dot-prefixed files and
    /// directories are ordinary nodes, so notes such as `.draft.md` stay
    /// reachable. Shared by the scanner and the document-mode probe.
    fn visible_entry(&self, folder: &Path, file_type: fs::FileType, name: &OsStr) -> Option<bool> {
        if file_type.is_symlink() {
            return None;
        }
        if file_type.is_file() && !self.show_folder_notes && is_folder_note_name(folder, name) {
            return None;
        }
        if file_type.is_dir() {
            Some(true)
        } else {
            file_type.is_file().then_some(false)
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
                has_children: Cell::new(None),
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
                    self.warn(i18n::trf(
                        "Could not read an entry in the folder ({path}): {source}",
                        &[
                            ("path", path.display().to_string()),
                            ("source", source.to_string()),
                        ],
                    ));
                    continue;
                }
            };
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(source) => {
                    self.warn(i18n::trf(
                        "Could not read file type {path}: {source}",
                        &[
                            ("path", entry.path().display().to_string()),
                            ("source", source.to_string()),
                        ],
                    ));
                    continue;
                }
            };
            // Symlinks are skipped instead of followed: a link cycle must not
            // make the lazily expanded tree recurse forever. Only the folder's
            // own reserved note (`.<folder-name>.md`) is hidden. Other
            // dot-prefixed files and directories are ordinary nodes, so notes
            // such as `.draft.md` stay reachable from the tree. Visibility is
            // shared with the document-mode probe via `visible_entry`.
            let file_name = entry.file_name();
            let Some(is_dir) = self.visible_entry(path, file_type, &file_name) else {
                continue;
            };
            entries.push(ScannedEntry {
                path: entry.path(),
                name: file_name.to_string_lossy().into_owned(),
                is_dir,
            });
            if entries.len() >= MAX_DIRECTORY_ENTRIES {
                truncated = true;
                break;
            }
        }
        if truncated {
            self.warn(i18n::trf(
                "Folder {path} has more than {max} visible entries; the list was truncated.",
                &[
                    ("path", path.display().to_string()),
                    ("max", MAX_DIRECTORY_ENTRIES.to_string()),
                ],
            ));
        }
        // Ordering is applied by `titled_children`, so titles and collisions
        // stay the single source of truth for display order.
        Ok(entries)
    }

    fn node_index_for_path(&self, path: &Path) -> Option<usize> {
        self.nodes.iter().position(|node| node.path == path)
    }

    fn node_index_for_key(&self, path: &Path) -> Option<usize> {
        if let Some(index) = self.node_index_for_path(path) {
            return Some(index);
        }
        let key = paths::path_key(path);
        self.nodes
            .iter()
            .position(|node| paths::path_key(&node.path) == key)
    }

    fn warn(&mut self, message: String) {
        // A folder with many unreadable entries must not build an unbounded
        // warning list; the error strip only has room for a short summary.
        if self.warnings.len() < 5 {
            self.warnings.push(message);
        }
    }
}

/// Hidden Markdown note that backs a folder document node.
///
/// Every folder node uses `.<folder-name>.md`, including the workspace root.
/// The folder's own name is kept as an `OsString`; lossy display text must not
/// be used to build a filesystem path. Drive roots have no file name, so they
/// have no folder note.
pub fn folder_note_path(folder: &Path) -> Option<PathBuf> {
    let name = folder.file_name()?;
    if name.is_empty() {
        return None;
    }
    Some(folder.join(folder_note_file_name(name)))
}

/// Hidden same-name note used by the workspace root node.
///
/// The root follows the same convention as every other folder. The normal scan
/// skips the folder's own reserved note, which keeps the root note out of the
/// child list in both display modes.
pub fn root_note_path(root: &Path) -> Option<PathBuf> {
    folder_note_path(root)
}

/// Folder node that owns a document path, if the path follows the
/// `<folder>/.<folder-name>.md` convention.
///
/// This is a path-only check; it does not stat the note. It therefore also
/// recognises the virtual empty documents opened for folders whose note has
/// not been created yet.
pub fn folder_node_for_document(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let parent_name = parent.file_name()?;
    // Compare the direct child name only. This is a hot path for tab/window
    // titles and must not canonicalize the filesystem on every keystroke.
    let note_name = folder_note_file_name(parent_name);
    same_file_name(path.file_name()?, &note_name).then(|| parent.to_path_buf())
}

fn folder_note_file_name(name: &OsStr) -> OsString {
    let mut note = OsString::from(".");
    note.push(name);
    note.push(".md");
    note
}

/// Whether `name` is the reserved note name of `folder`
/// (`.<folder-name>.md`).
///
/// This is the single name-level rule shared by the directory scanner and the
/// create/rename/move validation in `file_ops`. Matching follows the platform
/// file-name rules used by [`folder_note_path`] and [`folder_node_for_document`].
pub fn is_folder_note_name(folder: &Path, name: &OsStr) -> bool {
    folder
        .file_name()
        .is_some_and(|folder_name| same_file_name(name, &folder_note_file_name(folder_name)))
}

fn same_file_name(left: &OsStr, right: &OsStr) -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        left == right
    }
}

/// Collect direct Markdown files and directories for path-scoped link
/// suggestions (`../`, `notes/`, ...). Symlinks and unreadable entries are
/// skipped; results are sorted for deterministic filtering.
pub fn collect_link_entries_in_dir(directory: &Path, max_entries: usize) -> Vec<(PathBuf, bool)> {
    if max_entries == 0 {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let hidden_directory =
            file_type.is_dir() && entry.file_name().to_string_lossy().starts_with('.');
        if file_type.is_dir() && !hidden_directory {
            result.push((path, true));
        } else if file_type.is_file() {
            result.push((path, false));
        }
        if result.len() >= max_entries {
            break;
        }
    }
    result.sort_by_key(|(path, _)| path.to_string_lossy().to_lowercase());
    result
}

/// File-only wrapper used by tests and callers that do not need directories.
pub fn collect_markdown_files_in_dir(directory: &Path, max_files: usize) -> Vec<PathBuf> {
    collect_link_entries_in_dir(directory, max_files)
        .into_iter()
        .filter_map(|(path, is_dir)| {
            (!is_dir && node_title::is_markdown_path(&path)).then_some(path)
        })
        .collect()
}

/// Collect Markdown files and directories below `root` for link suggestions.
///
/// The walk is bounded by `max_entries` and skips symlinks so a workspace can
/// never create a cycle. Errors on individual entries are ignored: suggestions
/// are best-effort and must not surface filesystem noise. Results are sorted by
/// path for deterministic filtering in the UI.
pub fn collect_link_entries(root: &Path, max_entries: usize) -> Vec<(PathBuf, bool)> {
    if max_entries == 0 {
        return Vec::new();
    }
    let max_directories = max_entries.saturating_mul(4).max(64);
    let mut result = Vec::new();
    let mut directories = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(directory) = directories.pop() {
        if visited >= max_directories {
            break;
        }
        visited += 1;
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            let hidden_directory =
                file_type.is_dir() && entry.file_name().to_string_lossy().starts_with('.');
            if file_type.is_dir() && !hidden_directory {
                result.push((path.clone(), true));
                if directories.len() < max_directories {
                    directories.push(path);
                }
            } else if file_type.is_file() {
                result.push((path, false));
            }
            if result.len() >= max_entries {
                result.sort_by_key(|(path, _)| path.to_string_lossy().to_lowercase());
                return result;
            }
        }
    }
    result.sort_by_key(|(path, _)| path.to_string_lossy().to_lowercase());
    result
}

/// File-only wrapper used by tests and callers that do not need directories.
pub fn collect_markdown_files(root: &Path, max_files: usize) -> Vec<PathBuf> {
    collect_link_entries(root, max_files)
        .into_iter()
        .filter_map(|(path, is_dir)| {
            (!is_dir && node_title::is_markdown_path(&path)).then_some(path)
        })
        .collect()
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

    fn titles(tree: &FolderTree) -> Vec<String> {
        tree.rows().into_iter().map(|row| row.title).collect()
    }

    fn opened_root(directory: &tempfile::TempDir) -> PathBuf {
        paths::storage_path(&paths::absolute_path(directory.path()))
    }

    #[test]
    fn rows_show_node_titles_and_disambiguate_collisions_case_sensitively() {
        let directory = tempfile::tempdir().unwrap();
        let docs = directory.path().join("docs");
        fs::create_dir(&docs).unwrap();
        write(&docs.join("child.md"));
        write(&directory.path().join("docs.md"));
        write(&directory.path().join("docs.markdown"));
        write(&directory.path().join("README.MD"));
        write(&directory.path().join("todo.md"));

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(
            titles(&tree),
            ["docs", "README.MD", "docs.markdown", "docs.md", "todo"]
        );
        assert_eq!(
            names(&tree),
            ["docs", "README.MD", "docs.markdown", "docs.md", "todo.md"]
        );
        assert_eq!(titles(&tree)[0], "docs");
        assert_eq!(titles(&tree)[2], "docs.markdown");
        assert_eq!(titles(&tree)[3], "docs.md");

        tree.set_document_mode(true);
        let rows = tree.rows();
        let docs_row = rows.iter().find(|row| row.name == "docs").unwrap();
        assert_eq!(docs_row.title, "docs");
        let docs_index = rows.iter().position(|row| row.name == "docs").unwrap();
        tree.toggle(docs_index).unwrap();
        assert_eq!(
            tree.children_of(&docs)
                .unwrap()
                .iter()
                .map(|row| (row.name.as_str(), row.title.as_str()))
                .collect::<Vec<_>>(),
            [("child.md", "child")]
        );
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
                ".hidden.md",
                "README.MD",
                "archive.zip",
                "image.png",
                "no-extension",
                "notes.md",
                "plain.txt",
            ]
        );
        assert!(rows[0].is_dir);
        assert!(rows[2..].iter().all(|row| !row.is_dir));
        assert!(tree.take_warnings().is_empty());
    }

    #[test]
    fn only_the_reserved_folder_note_is_hidden_from_the_tree() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        write(&root_note_path(directory.path()).unwrap());
        write(&directory.path().join(".other.md"));
        write(&folder.join(".notes.md"));
        write(&folder.join(".draft.md"));
        write(&folder.join(".gitignore"));
        write(&folder.join("plain.md"));
        write(&folder.join(".trash/old.md"));

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(
            names(&tree),
            ["notes", ".other.md"],
            "the root note stays hidden while other dot files are visible"
        );

        assert_eq!(tree.toggle(0).unwrap(), Some(FolderActivation::Expanded));
        assert_eq!(
            names(&tree),
            [
                "notes",
                ".trash",
                ".draft.md",
                ".gitignore",
                "plain.md",
                ".other.md"
            ]
        );
        assert_eq!(
            titles(&tree),
            ["notes", ".trash", ".draft", ".gitignore", "plain", ".other"]
        );
        assert!(
            names(&tree).iter().all(|name| name != ".notes.md"),
            "the folder's own reserved note must not be a child"
        );
        assert_eq!(
            tree.children_of(&folder)
                .unwrap()
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            [".trash", ".draft.md", ".gitignore", "plain.md"]
        );

        let trash = names(&tree)
            .iter()
            .position(|name| name == ".trash")
            .expect("dot directory row");
        assert_eq!(
            tree.toggle(trash).unwrap(),
            Some(FolderActivation::Expanded)
        );
        assert!(
            names(&tree).iter().any(|name| name == "old.md"),
            "dot-prefixed directories expand like any other folder"
        );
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
    fn collapse_active_directory_walks_up_one_expanded_ancestor_at_a_time() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("chapter/section/note.md");
        write(&note);
        let root = opened_root(&directory);
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert!(tree.reveal(&note));
        assert_eq!(names(&tree), ["chapter", "section", "note.md"]);

        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::Collapsed(root.join("chapter").join("section"))
        );
        assert_eq!(names(&tree), ["chapter", "section"]);

        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::Collapsed(root.join("chapter"))
        );
        assert_eq!(names(&tree), ["chapter"]);

        // The workspace root header is not a foldable row, so the walk stops
        // after the last real directory row.
        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::NothingExpanded
        );
    }

    #[test]
    fn collapse_active_directory_skips_an_already_collapsed_parent() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("chapter/section/note.md");
        write(&note);
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert!(tree.reveal(&note));
        let section_index = names(&tree)
            .iter()
            .position(|name| name == "section")
            .expect("section row");
        tree.toggle(section_index).unwrap();
        assert_eq!(names(&tree), ["chapter", "section"]);

        // The note's own folder is already folded, so the first click must
        // fold the next expanded ancestor instead of consuming a no-op click.
        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::Collapsed(opened_root(&directory).join("chapter"))
        );
    }

    #[test]
    fn collapse_active_directory_maps_a_folder_note_to_its_folder() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("a/b");
        let note = folder.join(".b.md");
        write(&note);
        write(&folder.join("child.md"));
        let root = opened_root(&directory);
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        assert!(tree.reveal(&note));
        let folder_index = names(&tree)
            .iter()
            .position(|name| name == "b")
            .expect("folder row");
        tree.toggle(folder_index).unwrap();
        assert_eq!(names(&tree), ["a", "b", "child.md"]);

        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::Collapsed(root.join("a").join("b"))
        );
        assert_eq!(names(&tree), ["a", "b"]);
        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::Collapsed(root.join("a"))
        );
    }

    #[test]
    fn collapse_active_directory_reports_missing_workspace_and_outside_paths() {
        let directory = tempfile::tempdir().unwrap();
        let note = directory.path().join("note.md");
        write(&note);
        let mut tree = FolderTree::default();
        assert_eq!(
            tree.collapse_active_directory(&note),
            ActiveDirectoryCollapse::NoWorkspace
        );

        tree.open(directory.path()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_note = outside.path().join("outside.md");
        write(&outside_note);
        assert_eq!(
            tree.collapse_active_directory(&outside_note),
            ActiveDirectoryCollapse::OutsideWorkspace
        );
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
        assert_eq!(
            activation,
            Some(FolderActivation::File(
                opened_root(&directory).join("note.md")
            ))
        );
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

        let expected_root = opened_root(&directory);
        let missing = directory.path().join("missing");
        assert!(tree.open(&missing).is_err());
        assert_eq!(tree.root(), Some(expected_root.as_path()));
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
    fn show_folder_notes_lists_the_reserved_root_note() {
        let directory = tempfile::tempdir().expect("tempdir");
        let note = root_note_path(directory.path()).expect("root note path");
        write(&note);
        let note_name = note.file_name().unwrap().to_string_lossy().into_owned();

        let mut tree = FolderTree::default();
        tree.open(directory.path()).expect("open");
        assert!(!names(&tree).contains(&note_name));

        assert!(tree.set_show_folder_notes(true));
        tree.refresh().expect("refresh");
        assert!(names(&tree).contains(&note_name));
    }

    #[test]
    fn document_mode_hides_the_folder_note_and_sorts_by_name() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        write(&folder.join(".notes.md"));
        write(&folder.join("zeta.md"));
        write(&folder.join("alpha.md"));
        write(&folder.join("sub/deep.md"));

        let expected_folder = opened_root(&directory).join("notes");
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        assert_eq!(names(&tree), ["notes"]);

        assert_eq!(tree.toggle(0).unwrap(), Some(FolderActivation::Expanded));
        let rows = tree.rows();
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            ["notes", "sub", "alpha.md", "zeta.md"],
            "a folder with visible children sorts before leaf notes"
        );
        assert!(
            rows.iter().all(|row| row.name != ".notes.md"),
            "the folder's own note must not appear as a child"
        );
        assert_eq!(
            rows[0].content_path.as_deref(),
            Some(expected_folder.join(".notes.md").as_path())
        );
        assert_eq!(
            rows[2].content_path.as_deref(),
            Some(expected_folder.join("alpha.md").as_path())
        );
        assert!(rows[1].is_dir);
    }

    #[test]
    fn document_mode_sorts_nodes_with_children_before_leaf_nodes() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("alpha.md"));
        write(&directory.path().join("bravo/.bravo.md"));
        write(&directory.path().join("charlie/child.md"));
        write(&directory.path().join("delta.md"));
        write(&directory.path().join("zulu/.zulu.md"));
        write(&directory.path().join("zulu/deep.md"));
        write(&directory.path().join("zulu/kid/note.md"));

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        assert_eq!(
            names(&tree),
            ["charlie", "zulu", "alpha.md", "bravo", "delta.md"],
            "nodes with visible children come first, then titles decide"
        );
        assert_eq!(
            tree.children_of(directory.path())
                .unwrap()
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["charlie", "zulu", "alpha.md", "bravo", "delta.md"],
            "the child panel uses the same order as the tree"
        );
        assert!(
            names(&tree).iter().all(|name| name != "child.md"),
            "probing for children must not expand the tree"
        );

        // A folder that only holds its own hidden note has no visible child,
        // so it stays in the leaf group instead of floating to the top.
        assert_eq!(
            names(&tree).iter().position(|name| name == "bravo"),
            Some(3)
        );

        let zulu_index = names(&tree)
            .iter()
            .position(|name| name == "zulu")
            .expect("zulu row");
        tree.toggle(zulu_index).unwrap();
        assert_eq!(
            names(&tree),
            [
                "charlie", "zulu", "kid", "deep.md", "alpha.md", "bravo", "delta.md"
            ],
            "nested groups use the same children-first order"
        );
        tree.toggle(zulu_index).unwrap();

        // Showing folder notes turns `bravo`'s reserved note into a visible
        // child, so its cached probe answer must be discarded.
        assert!(tree.set_show_folder_notes(true));
        assert_eq!(
            names(&tree),
            ["bravo", "charlie", "zulu", "alpha.md", "delta.md"],
            "a visible folder note counts as a child"
        );
    }

    #[test]
    fn document_mode_children_of_is_direct_only_and_does_not_expand() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        write(&folder.join(".notes.md"));
        write(&folder.join("one.md"));
        write(&folder.join("nested/deep.md"));

        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        let before = names(&tree);
        let children = tree.children_of(&folder).unwrap();
        assert_eq!(
            children
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["nested", "one.md"]
        );
        assert_eq!(
            children
                .iter()
                .map(|row| row.title.as_str())
                .collect::<Vec<_>>(),
            ["nested", "one"]
        );
        assert_eq!(names(&tree), before, "children_of must not expand the tree");
        assert!(children.iter().all(|row| row.depth == 0));
        assert!(children.iter().all(|row| row.name != ".notes.md"));
    }

    #[test]
    fn note_paths_recognise_existing_and_virtual_folder_documents() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        fs::create_dir_all(&folder).unwrap();
        let note = folder_note_path(&folder).unwrap();
        assert_eq!(note, folder.join(".notes.md"));
        assert_eq!(
            folder_node_for_document(&note).as_deref(),
            Some(folder.as_path())
        );
        // The note does not exist yet; the virtual document still maps back to
        // its folder node.
        assert!(!note.exists());
        assert_eq!(
            folder_node_for_document(&note).as_deref(),
            Some(folder.as_path())
        );
        assert!(folder_node_for_document(&folder.join("other.md")).is_none());
        assert!(
            folder_node_for_document(&folder.join("notes.md")).is_none(),
            "the old visible note name is no longer a folder note"
        );
        assert!(is_folder_note_name(&folder, OsStr::new(".notes.md")));
        assert!(!is_folder_note_name(&folder, OsStr::new(".other.md")));
        assert!(
            !is_folder_note_name(&folder, OsStr::new("notes.md")),
            "only the dot-prefixed name is reserved"
        );
    }

    #[test]
    fn reveal_maps_a_folder_note_to_its_folder_row() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("a/b");
        let note = folder.join(".b.md");
        write(&note);
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        assert_eq!(names(&tree), ["a"]);

        assert!(tree.reveal(&note));
        assert_eq!(names(&tree), ["a", "b"]);
        assert!(!tree.reveal(&note), "a second reveal is a no-op");
    }

    #[test]
    fn document_mode_survives_refresh_and_open() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        write(&folder.join(".notes.md"));
        write(&folder.join("one.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        tree.refresh().unwrap();
        assert!(tree.is_document_mode());
        tree.open(directory.path()).unwrap();
        assert!(tree.is_document_mode());
        assert_eq!(names(&tree), ["notes"]);
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn document_mode_hides_a_case_variant_folder_note_on_windows() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        write(&folder.join(".NOTES.MD"));
        write(&folder.join("child.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        assert_eq!(tree.toggle(0).unwrap(), Some(FolderActivation::Expanded));
        assert_eq!(names(&tree), ["notes", "child.md"]);
        assert_eq!(
            folder_node_for_document(&folder.join(".notes.md")).as_deref(),
            Some(folder.as_path())
        );
    }
    #[test]
    fn document_mode_hides_the_root_note_and_exposes_its_path() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        let root_note = root_note_path(&root).unwrap();
        write(&root_note);
        write(&root.join("child.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.set_document_mode(true);
        assert_eq!(tree.root_note_path().as_deref(), Some(root_note.as_path()));
        assert_eq!(
            folder_node_for_document(&root_note).as_deref(),
            Some(root.as_path())
        );
        assert_eq!(names(&tree), ["child.md"]);
    }

    #[test]
    fn collect_markdown_files_finds_nested_notes_and_skips_other_files() {
        let directory = tempfile::tempdir().expect("tempdir");
        let nested = directory.path().join("notes");
        fs::create_dir_all(&nested).expect("nested");
        fs::write(directory.path().join("root.md"), "# root\n").expect("root");
        fs::write(nested.join("a.markdown"), "# a\n").expect("a");
        fs::write(nested.join("b.txt"), "text").expect("b");
        fs::write(directory.path().join("image.png"), "png").expect("png");

        let files = collect_markdown_files(directory.path(), 10);
        let names: Vec<String> = files
            .iter()
            .map(|path| {
                path.strip_prefix(directory.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert!(names.contains(&"root.md".to_owned()));
        assert!(names.contains(&"notes/a.markdown".to_owned()));
        assert!(!names.iter().any(|name| name.ends_with(".txt")));
        assert!(!names.iter().any(|name| name.ends_with(".png")));
    }

    #[test]
    fn collect_markdown_files_in_dir_lists_only_direct_children() {
        let directory = tempfile::tempdir().expect("tempdir");
        let nested = directory.path().join("nested");
        fs::create_dir_all(&nested).expect("nested");
        fs::write(directory.path().join("a.md"), "# a\n").expect("a");
        fs::write(directory.path().join("c.txt"), "text").expect("c");
        fs::write(nested.join("b.md"), "# b\n").expect("b");

        let files = collect_markdown_files_in_dir(directory.path(), 10);
        let names: Vec<String> = files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.md"]);

        let all = collect_link_entries_in_dir(directory.path(), 10);
        assert!(all.iter().any(|(path, is_dir)| {
            !is_dir && path.file_name().is_some_and(|name| name == "c.txt")
        }));
    }
}
