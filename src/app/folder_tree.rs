//! Lazily scanned folder tree for the left workspace sidebar (M10).
//!
//! The tree owns folder metadata only, never document text. Directories are
//! read one level at a time; UI-facing rows are flattened on demand and the
//! Slint bridge maps them to a small DTO. All regular files and directories are
//! listed, including dot-prefixed names; only the folder's own reserved note
//! (`.<folder-name>.md`) is hidden. Symlinks are skipped so the tree cannot
//! follow link cycles. The folder's own reserved note is hidden by default;
//! `show_folder_notes` can expose it for users who need the physical file.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use thiserror::Error;

use crate::app::i18n;
use crate::app::node_title;
use crate::app::platform::paths;

/// A directory with many unreadable entries must not build an unbounded
/// warning list; the error strip only has room for a short summary.
const MAX_SCAN_WARNINGS: usize = 5;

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

/// Result of one non-blocking reveal step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevealStep {
    /// All ancestors are scanned and expanded.
    Ready { changed: bool },
    /// The given directory must be scanned before reveal can continue.
    NeedsScan { directory: PathBuf, changed: bool },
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
pub(crate) struct ScannedEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    /// Precomputed `has_children` probe for document mode; `None` means the
    /// probe is not needed (tree mode) or the entry is a file.
    has_children: Option<bool>,
}

/// One directory-level scan result. Produced on a background worker and
/// applied to [`FolderTree`] on the UI thread, or built synchronously by app
/// callers and tests.
#[derive(Debug)]
pub struct ScannedDirectory {
    entries: Vec<ScannedEntry>,
    warnings: Vec<String>,
}

/// Root folder plus every directory that has been scanned so far.
///
/// `expanded` keeps nested expansion state while a parent is collapsed. Paths
/// in the tree always come from the same normalized root, so plain `PathBuf`
/// equality is sufficient inside this module.
type ResolvedChildren = Rc<Vec<(usize, String)>>;

#[derive(Debug, Default)]
pub struct FolderTree {
    root: Option<PathBuf>,
    root_name: String,
    nodes: Vec<Node>,
    /// Exact-path index into `nodes`; keeps row/context lookups O(1) instead
    /// of scanning every loaded node on each UI event.
    node_index: HashMap<PathBuf, usize>,
    /// Sorted visible children with resolved titles, keyed by parent node
    /// index. Cleared whenever children, mode or folder-note visibility change.
    sorted_children: RefCell<HashMap<usize, ResolvedChildren>>,
    /// Cached flattened rows for the current expansion state. `rows()` is
    /// called repeatedly by toolbar/event paths, and sorting the whole tree on
    /// every call made large folders quadratic.
    rows_cache: RefCell<Option<Rc<Vec<FolderRow>>>>,
    expanded: HashSet<PathBuf>,
    /// Reusable node slots left behind by localized refreshes.
    free_nodes: Vec<usize>,
    /// Monotonic structural/expansion revision; background refresh jobs use it
    /// to discard snapshots that a newer user action made stale.
    revision: u64,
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
            revision: self.revision,
            ..Self::default()
        };
        next.load(path)?;
        next.bump_revision();
        *self = next;
        Ok(())
    }

    fn load(&mut self, path: &Path) -> Result<(), FolderError> {
        self.load_root(path)?;
        self.ensure_children(0)
    }

    fn load_root(&mut self, path: &Path) -> Result<(), FolderError> {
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
        self.node_index.insert(root.clone(), 0);
        self.nodes.push(Node {
            path: root.clone(),
            name: String::new(),
            is_dir: true,
            children: None,
            has_children: Cell::new(None),
        });
        self.expanded.insert(root);
        Ok(())
    }

    /// Open a folder from a root directory scan done off the UI thread.
    ///
    /// The metadata check still happens here so a failed open keeps the
    /// previous workspace, matching [`Self::open`]. The scan result is applied
    /// only after that check succeeds.
    pub fn open_with_scan(
        &mut self,
        path: &Path,
        scanned: ScannedDirectory,
    ) -> Result<(), FolderError> {
        let document_mode = self.document_mode;
        let show_folder_notes = self.show_folder_notes;
        let mut next = Self {
            document_mode,
            show_folder_notes,
            revision: self.revision,
            ..Self::default()
        };
        next.load_root(path)?;
        let root = next
            .root
            .clone()
            .ok_or_else(|| FolderError::NotDirectory(path.to_path_buf()))?;
        next.apply_directory_scan(&root, scanned)?;
        next.bump_revision();
        *self = next;
        Ok(())
    }

    /// Open a folder with only a metadata check; the root directory listing is
    /// filled later by [`Self::apply_directory_scan`] on the UI thread.
    pub fn open_lazy(&mut self, path: &Path) -> Result<(), FolderError> {
        let mut next = Self {
            document_mode: self.document_mode,
            show_folder_notes: self.show_folder_notes,
            revision: self.revision,
            ..Self::default()
        };
        next.load_root(path)?;
        next.bump_revision();
        *self = next;
        Ok(())
    }

    /// Re-read the root and every directory that was expanded before. Missing
    /// subdirectories are dropped with a warning; a root failure keeps the old
    /// tree and is returned to the caller.
    pub fn refresh(&mut self) -> Result<(), FolderError> {
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        let targets = self.refresh_targets();
        let mut scans = Vec::with_capacity(targets.len().saturating_sub(1));
        for path in targets.into_iter().skip(1) {
            scans.push((
                path.clone(),
                scan_directory_entries(&path, self.show_folder_notes, self.document_mode),
            ));
        }
        let root_scan = scan_root_directory(&root, self.show_folder_notes, self.document_mode)?;
        self.refresh_with_scans(&root, root_scan, scans)?;
        Ok(())
    }

    /// Directories whose scans are needed to rebuild the tree: the root first,
    /// then every previously expanded directory ordered by depth.
    pub fn refresh_targets(&self) -> Vec<PathBuf> {
        let Some(root) = self.root.as_ref() else {
            return Vec::new();
        };
        let mut expanded: Vec<PathBuf> = self
            .expanded
            .iter()
            .filter(|path| *path != root)
            .cloned()
            .collect();
        expanded.sort_by_key(|path| path.components().count());
        let mut targets = Vec::with_capacity(expanded.len() + 1);
        targets.push(root.clone());
        targets.extend(expanded);
        targets
    }

    /// Rebuild the tree from an off-thread refresh scan.
    ///
    /// `root_scan` replaces the root listing; each entry in `expanded_scans`
    /// carries the scan result for one previously expanded directory. Missing
    /// or failed subdirectories drop their expansion state with the same
    /// warning as a synchronous refresh.
    pub fn refresh_with_scans(
        &mut self,
        root: &Path,
        root_scan: ScannedDirectory,
        expanded_scans: Vec<(PathBuf, Result<ScannedDirectory, FolderError>)>,
    ) -> Result<(), FolderError> {
        let mut next = Self {
            document_mode: self.document_mode,
            show_folder_notes: self.show_folder_notes,
            revision: self.revision,
            ..Self::default()
        };
        next.open_with_scan(root, root_scan)?;
        for (path, result) in expanded_scans {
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
            match result {
                Ok(scan) => {
                    if let Err(error) = next.apply_directory_scan(&path, scan) {
                        next.expanded.remove(&path);
                        next.warn(i18n::trf(
                            "Could not refresh subfolder: {error}",
                            &[("error", error.user_message())],
                        ));
                    }
                }
                Err(error) => {
                    next.expanded.remove(&path);
                    next.warn(i18n::trf(
                        "Could not refresh subfolder: {error}",
                        &[("error", error.user_message())],
                    ));
                }
            }
        }
        next.bump_revision();
        *self = next;
        Ok(())
    }

    /// Monotonic revision bumped by structural or expansion changes.
    pub fn expansion_revision(&self) -> u64 {
        self.revision
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Rescan only the requested directories (usually file-operation parents)
    /// and any newly created/recreated expanded directories below them.
    ///
    /// Existing scanned child subtrees are reused, so unrelated expanded
    /// directories are not read from disk and keep their expansion state.
    pub fn refresh_paths(&mut self, paths: &[PathBuf]) -> Result<(), FolderError> {
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        let mut queue = Vec::new();
        for path in paths {
            let path = paths::storage_path(&paths::absolute_path(path));
            if !queue.contains(&path) {
                queue.push(path);
            }
        }
        if queue.is_empty() {
            return Ok(());
        }
        queue.sort_by_key(|path| path.components().count());
        let mut processed = 0usize;
        let mut changed = false;
        while processed < queue.len() {
            let path = queue[processed].clone();
            processed += 1;
            let Some(index) = self.node_index_for_key(&path) else {
                continue;
            };
            if !self.nodes[index].is_dir {
                continue;
            }
            let scan = match scan_directory_entries(
                &self.nodes[index].path,
                self.show_folder_notes,
                self.document_mode,
            ) {
                Ok(scan) => scan,
                Err(error) => {
                    if path == root {
                        return Err(error);
                    }
                    if self.expanded.remove(&path) {
                        self.bump_revision();
                    }
                    self.warn(i18n::trf(
                        "Could not refresh subfolder: {error}",
                        &[("error", error.user_message())],
                    ));
                    changed = true;
                    continue;
                }
            };
            let follow = self.replace_directory_children(index, scan);
            changed = true;
            for child in follow {
                if !queue.contains(&child) {
                    queue.push(child);
                }
            }
            if processed < queue.len() {
                queue[processed..].sort_by_key(|path| path.components().count());
            }
        }
        if changed {
            self.invalidate_all_caches();
            self.bump_revision();
        }
        Ok(())
    }

    fn alloc_node(&mut self, node: Node) -> usize {
        if let Some(index) = self.free_nodes.pop() {
            self.nodes[index] = node;
            index
        } else {
            let index = self.nodes.len();
            self.nodes.push(node);
            index
        }
    }

    fn remove_subtree(&mut self, root_index: usize) {
        let mut stack = vec![root_index];
        while let Some(index) = stack.pop() {
            let path = self.nodes[index].path.clone();
            if self.node_index.get(&path) == Some(&index) {
                self.node_index.remove(&path);
            }
            if self.root.as_ref() != Some(&path) {
                self.expanded.remove(&path);
            }
            if let Some(children) = self.nodes[index].children.take() {
                stack.extend(children);
            }
            self.nodes[index].has_children.set(None);
            self.free_nodes.push(index);
        }
    }

    /// Replace one directory node's children with a fresh scan while reusing
    /// existing child subtrees whose path and type still match. Returns the
    /// unscanned expanded child directories that should be scanned next.
    fn replace_directory_children(&mut self, index: usize, scan: ScannedDirectory) -> Vec<PathBuf> {
        for warning in scan.warnings {
            self.warn(warning);
        }
        let old_indices = self.nodes[index].children.take().unwrap_or_default();
        let mut old: HashMap<PathBuf, usize> = old_indices
            .into_iter()
            .map(|child| (self.nodes[child].path.clone(), child))
            .collect();
        let mut children = Vec::with_capacity(scan.entries.len());
        let mut follow = Vec::new();
        for entry in scan.entries {
            if let Some(child_index) = old.remove(&entry.path) {
                let existing = &self.nodes[child_index];
                if existing.path == entry.path && existing.is_dir == entry.is_dir {
                    self.nodes[child_index].name = entry.name;
                    if entry.is_dir
                        && self.nodes[child_index].children.is_none()
                        && entry.has_children.is_some()
                    {
                        self.nodes[child_index].has_children.set(entry.has_children);
                    }
                    let needs_scan = self.nodes[child_index].is_dir
                        && self.nodes[child_index].children.is_none()
                        && self.expanded.contains(&entry.path);
                    if needs_scan {
                        follow.push(entry.path);
                    }
                    children.push(child_index);
                    continue;
                }
                self.remove_subtree(child_index);
            }
            let node = Node {
                path: entry.path.clone(),
                name: entry.name,
                is_dir: entry.is_dir,
                children: None,
                has_children: Cell::new(entry.has_children),
            };
            let child_index = self.alloc_node(node);
            self.node_index.insert(entry.path.clone(), child_index);
            if entry.is_dir && self.expanded.contains(&entry.path) {
                follow.push(entry.path);
            }
            children.push(child_index);
        }
        for (_, stale_index) in old {
            self.remove_subtree(stale_index);
        }
        self.nodes[index].children = Some(children);
        follow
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
        self.invalidate_all_caches();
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
        self.invalidate_all_caches();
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
    fn cached_rows(&self) -> Rc<Vec<FolderRow>> {
        if let Some(cached) = self.rows_cache.borrow().as_ref() {
            return cached.clone();
        }
        let mut rows = Vec::new();
        for (index, title) in self.titled_children(0).iter() {
            self.collect_rows(*index, 0, title.clone(), &mut rows);
        }
        let cached = Rc::new(rows);
        *self.rows_cache.borrow_mut() = Some(cached.clone());
        cached
    }

    pub fn rows(&self) -> Vec<FolderRow> {
        (*self.cached_rows()).clone()
    }

    /// Number of currently visible rows without cloning the flattened list.
    pub fn row_count(&self) -> usize {
        self.cached_rows().len()
    }

    /// Slice of currently visible rows for paged UI model publication.
    pub fn row_range(&self, start: usize, end: usize) -> Vec<FolderRow> {
        let rows = self.cached_rows();
        let end = end.min(rows.len());
        if start >= end {
            return Vec::new();
        }
        rows[start..end].to_vec()
    }

    /// Position of the first visible row matching `predicate`, without
    /// cloning the flattened row list.
    pub fn find_row_index(&self, predicate: impl FnMut(&FolderRow) -> bool) -> Option<usize> {
        self.cached_rows().iter().position(predicate)
    }

    fn invalidate_all_caches(&self) {
        self.sorted_children.borrow_mut().clear();
        *self.rows_cache.borrow_mut() = None;
    }

    fn invalidate_row_cache(&self) {
        *self.rows_cache.borrow_mut() = None;
    }

    /// Direct visible children of one folder, without recursing.
    ///
    /// This is the single query used by the child nodes panel. It lazily
    /// scans the folder once, applies the same reserved-note/symlink/limit
    /// rules as the tree, and never changes the folder's expanded state.
    pub fn children_of(&mut self, folder: &Path) -> Result<Vec<FolderRow>, FolderError> {
        let (rows, _) = self.children_of_range(folder, 0, usize::MAX)?;
        Ok(rows)
    }

    /// A page of direct visible children plus the total child count.
    pub fn children_of_range(
        &mut self,
        folder: &Path,
        start: usize,
        end: usize,
    ) -> Result<(Vec<FolderRow>, usize), FolderError> {
        let index = self.directory_index(folder)?;
        self.ensure_children(index)?;
        let sorted = self.titled_children(index);
        let total = sorted.len();
        let end = end.min(total);
        let rows = if start < end {
            sorted[start..end]
                .iter()
                .filter_map(|(child, title)| self.row_for_node(*child, 0, title.clone()))
                .collect()
        } else {
            Vec::new()
        };
        Ok((rows, total))
    }

    fn directory_index(&self, folder: &Path) -> Result<usize, FolderError> {
        let index = self
            .node_index_for_key(folder)
            .ok_or_else(|| FolderError::NotDirectory(folder.to_path_buf()))?;
        if !self.nodes[index].is_dir {
            return Err(FolderError::NotDirectory(folder.to_path_buf()));
        }
        Ok(index)
    }

    /// Whether this folder node exists but has not been scanned yet.
    pub fn children_scan_needed(&self, folder: &Path) -> Result<bool, FolderError> {
        let index = self.directory_index(folder)?;
        Ok(self.nodes[index].children.is_none())
    }

    /// Apply an off-thread directory scan to an unscanned folder node.
    ///
    /// Returns `false` when the node already has children or the scan no
    /// longer matches the current tree; callers can ignore stale results.
    pub fn apply_directory_scan(
        &mut self,
        folder: &Path,
        scanned: ScannedDirectory,
    ) -> Result<bool, FolderError> {
        let index = self.directory_index(folder)?;
        if self.nodes[index].children.is_some() {
            return Ok(false);
        }
        for warning in scanned.warnings {
            self.warn(warning);
        }
        let mut children = Vec::with_capacity(scanned.entries.len());
        for entry in scanned.entries {
            let child_index = self.nodes.len();
            self.node_index.insert(entry.path.clone(), child_index);
            self.nodes.push(Node {
                path: entry.path,
                name: entry.name,
                is_dir: entry.is_dir,
                children: None,
                has_children: Cell::new(entry.has_children),
            });
            children.push(child_index);
        }
        self.nodes[index].children = Some(children);
        self.invalidate_all_caches();
        self.bump_revision();
        Ok(true)
    }

    /// Mark a scanned folder node expanded without toggling it closed.
    pub fn expand_path(&mut self, path: &Path) -> bool {
        let Some(index) = self.node_index_for_key(path) else {
            return false;
        };
        if !self.nodes[index].is_dir || self.nodes[index].children.is_none() {
            return false;
        }
        let node_path = self.nodes[index].path.clone();
        if self.expanded.insert(node_path) {
            self.invalidate_row_cache();
            self.bump_revision();
            true
        } else {
            false
        }
    }

    /// Whether `path` is a directory node currently present in this tree.
    pub fn is_directory_node(&self, path: &Path) -> bool {
        self.node_index_for_key(path)
            .is_some_and(|index| self.nodes[index].is_dir)
    }

    /// One currently visible row by flat index.
    pub fn row(&self, row_index: usize) -> Option<FolderRow> {
        if let Some(cached) = self.rows_cache.borrow().as_ref() {
            return cached.get(row_index).cloned();
        }
        self.rows().get(row_index).cloned()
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
        self.invalidate_row_cache();
        self.bump_revision();
    }

    /// Expand every ancestor directory of `path` that lies inside the
    /// workspace, so an explicitly opened file can be shown and highlighted.
    /// Tab switches intentionally do not call this: they must preserve the
    /// tree's current expansion state. The operation is best-effort and stores
    /// scan warnings instead of failing the open action. Returns whether the
    /// visible tree changed.
    pub fn reveal(&mut self, path: &Path) -> bool {
        let mut changed = false;
        loop {
            match self.reveal_step(path) {
                RevealStep::Ready {
                    changed: step_changed,
                } => {
                    changed |= step_changed;
                    break;
                }
                RevealStep::NeedsScan {
                    directory,
                    changed: step_changed,
                } => {
                    changed |= step_changed;
                    let Some(index) = self.node_index_for_key(&directory) else {
                        break;
                    };
                    if !self.nodes[index].is_dir {
                        break;
                    }
                    if let Err(error) = self.ensure_children(index) {
                        self.warn(i18n::trf(
                            "Could not expand the active file's folder: {error}",
                            &[("error", error.user_message())],
                        ));
                        break;
                    }
                }
            }
        }
        changed
    }

    /// One non-blocking step of [`Self::reveal`]. Expands already-scanned
    /// ancestors and either finishes or reports the next unscanned directory.
    pub fn reveal_step(&mut self, path: &Path) -> RevealStep {
        let Some(root) = self.root.clone() else {
            return RevealStep::Ready { changed: false };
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
            return RevealStep::Ready { changed: false };
        };
        if relative.as_os_str().is_empty() {
            return RevealStep::Ready { changed: false };
        }
        let components = relative.components().collect::<Vec<_>>();
        let mut current = root;
        let mut changed = false;
        let mut step_result = RevealStep::Ready { changed: false };
        'walk: {
            let Some(root_index) = self.node_index_for_key(&current) else {
                break 'walk;
            };
            if !self.nodes[root_index].is_dir {
                break 'walk;
            }
            if self.nodes[root_index].children.is_none() {
                step_result = RevealStep::NeedsScan {
                    directory: current,
                    changed: false,
                };
                break 'walk;
            }
            for component in components.iter().take(components.len().saturating_sub(1)) {
                let Some(index) = self.node_index_for_key(&current) else {
                    break 'walk;
                };
                if !self.nodes[index].is_dir {
                    break 'walk;
                }
                if self.nodes[index].children.is_none() {
                    step_result = RevealStep::NeedsScan {
                        directory: current,
                        changed,
                    };
                    break 'walk;
                }
                current.push(component.as_os_str());
                let Some(child_index) = self.node_index_for_key(&current) else {
                    break 'walk;
                };
                if !self.nodes[child_index].is_dir {
                    break 'walk;
                }
                let node_path = self.nodes[child_index].path.clone();
                if self.expanded.insert(node_path) {
                    changed = true;
                }
                current = self.nodes[child_index].path.clone();
            }
            if components.len() > 1 {
                let Some(index) = self.node_index_for_key(&current) else {
                    break 'walk;
                };
                if self.nodes[index].is_dir && self.nodes[index].children.is_none() {
                    step_result = RevealStep::NeedsScan {
                        directory: current,
                        changed,
                    };
                }
            }
        }
        if changed {
            self.invalidate_row_cache();
            self.bump_revision();
        }
        match step_result {
            RevealStep::Ready { .. } => RevealStep::Ready { changed },
            RevealStep::NeedsScan { directory, .. } => RevealStep::NeedsScan { directory, changed },
        }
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
                self.invalidate_row_cache();
                self.bump_revision();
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
            self.invalidate_row_cache();
            self.bump_revision();
            return Ok(Some(FolderActivation::Collapsed));
        }
        self.ensure_children(index)?;
        self.expanded.insert(row.path);
        self.invalidate_row_cache();
        self.bump_revision();
        Ok(Some(FolderActivation::Expanded))
    }

    /// Drain non-fatal scan warnings (unreadable entries and scan failures).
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
        for (child, title) in self.titled_children(index).iter() {
            self.collect_rows(*child, depth + 1, title.clone(), rows);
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
    /// Visible children with resolved display titles, sorted for display.
    ///
    /// Tree mode keeps directories first. Document mode puts nodes that have a
    /// visible child row before leaves, so a folder never falls below the
    /// notes it contains. Titles are compared case-sensitively and physical
    /// names break ties so refresh order stays deterministic.
    ///
    /// The result is cached per parent node: sorting and title collision
    /// resolution no longer rerun for every `rows()`, `row()` or `children_of`
    /// call. Mutating operations invalidate this cache.
    fn titled_children(&self, index: usize) -> ResolvedChildren {
        if let Some(cached) = self.sorted_children.borrow().get(&index) {
            return cached.clone();
        }
        let Some(children) = self
            .nodes
            .get(index)
            .and_then(|node| node.children.as_ref())
            .filter(|children| !children.is_empty())
        else {
            let empty = Rc::new(Vec::new());
            self.sorted_children
                .borrow_mut()
                .insert(index, empty.clone());
            return empty;
        };
        let children = children.clone();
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
        let sorted = Rc::new(titled);
        self.sorted_children
            .borrow_mut()
            .insert(index, sorted.clone());
        sorted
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
        directory_has_visible_child(path, self.show_folder_notes)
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
        let scanned = scan_directory_entries(&path, self.show_folder_notes, self.document_mode)?;
        for warning in scanned.warnings {
            self.warn(warning);
        }
        let mut children = Vec::with_capacity(scanned.entries.len());
        for entry in scanned.entries {
            let child_index = self.nodes.len();
            self.node_index.insert(entry.path.clone(), child_index);
            self.nodes.push(Node {
                path: entry.path,
                name: entry.name,
                is_dir: entry.is_dir,
                children: None,
                has_children: Cell::new(entry.has_children),
            });
            children.push(child_index);
        }
        self.nodes[index].children = Some(children);
        self.invalidate_all_caches();
        self.bump_revision();
        Ok(())
    }

    fn node_index_for_path(&self, path: &Path) -> Option<usize> {
        self.node_index.get(path).copied()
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
        if self.warnings.len() < MAX_SCAN_WARNINGS {
            self.warnings.push(message);
        }
    }
}

/// Read one directory level with the tree's visibility rules.
///
/// Symlinks are skipped instead of followed so a link cycle cannot make the
/// lazily expanded tree recurse forever. Only the folder's own reserved note
/// (`.<folder-name>.md`) is hidden; other dot-prefixed files and directories
/// are ordinary nodes, so notes such as `.draft.md` stay reachable.
///
/// This is the single directory scanner shared by synchronous app operations,
/// tests and the UI background worker. No entry-count cap is applied; the UI
/// publishes rows in pages so huge folders remain responsive without hiding
/// files from the tree or child panel.
pub fn scan_directory_entries(
    path: &Path,
    show_folder_notes: bool,
    probe_children: bool,
) -> Result<ScannedDirectory, FolderError> {
    match scan_directory_entries_inner(path, show_folder_notes, probe_children, None)? {
        Some(scan) => Ok(scan),
        None => Ok(ScannedDirectory {
            entries: Vec::new(),
            warnings: Vec::new(),
        }),
    }
}

/// Cancellable variant used by the background worker. Returns `Ok(None)` when
/// `cancel()` requested an early stop, so obsolete scans stop consuming disk
/// and CPU instead of merely discarding their result later.
pub fn scan_directory_entries_cancellable(
    path: &Path,
    show_folder_notes: bool,
    probe_children: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<Option<ScannedDirectory>, FolderError> {
    scan_directory_entries_inner(path, show_folder_notes, probe_children, Some(cancel))
}

fn scan_directory_entries_inner(
    path: &Path,
    show_folder_notes: bool,
    probe_children: bool,
    cancel: Option<&dyn Fn() -> bool>,
) -> Result<Option<ScannedDirectory>, FolderError> {
    if cancel.is_some_and(|cancel| cancel()) {
        return Ok(None);
    }
    let reader = fs::read_dir(path).map_err(|source| FolderError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    for (visited, entry) in reader.enumerate() {
        if visited.is_multiple_of(64) && cancel.is_some_and(|cancel| cancel()) {
            return Ok(None);
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(source) => {
                push_scan_warning(
                    &mut warnings,
                    i18n::trf(
                        "Could not read an entry in the folder ({path}): {source}",
                        &[
                            ("path", path.display().to_string()),
                            ("source", source.to_string()),
                        ],
                    ),
                );
                continue;
            }
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(source) => {
                push_scan_warning(
                    &mut warnings,
                    i18n::trf(
                        "Could not read file type {path}: {source}",
                        &[
                            ("path", entry.path().display().to_string()),
                            ("source", source.to_string()),
                        ],
                    ),
                );
                continue;
            }
        };
        let file_name = entry.file_name();
        let Some(is_dir) = visible_entry(path, show_folder_notes, file_type, &file_name) else {
            continue;
        };
        let child_path = entry.path();
        let has_children = if is_dir && probe_children {
            match directory_has_visible_child_with_cancel(&child_path, show_folder_notes, cancel) {
                Some(has) => Some(has),
                None => return Ok(None),
            }
        } else {
            None
        };
        entries.push(ScannedEntry {
            path: child_path,
            name: file_name.to_string_lossy().into_owned(),
            is_dir,
            has_children,
        });
    }
    // Ordering is applied by `titled_children`, so titles and collisions stay
    // the single source of truth for display order.
    Ok(Some(ScannedDirectory { entries, warnings }))
}

/// Validate and scan a workspace root for asynchronous folder opening.
pub fn scan_root_directory(
    path: &Path,
    show_folder_notes: bool,
    probe_children: bool,
) -> Result<ScannedDirectory, FolderError> {
    match scan_root_directory_inner(path, show_folder_notes, probe_children, None)? {
        Some(scan) => Ok(scan),
        None => Ok(ScannedDirectory {
            entries: Vec::new(),
            warnings: Vec::new(),
        }),
    }
}

/// Cancellable root scan used by the background worker.
pub fn scan_root_directory_cancellable(
    path: &Path,
    show_folder_notes: bool,
    probe_children: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<Option<ScannedDirectory>, FolderError> {
    scan_root_directory_inner(path, show_folder_notes, probe_children, Some(cancel))
}

fn scan_root_directory_inner(
    path: &Path,
    show_folder_notes: bool,
    probe_children: bool,
    cancel: Option<&dyn Fn() -> bool>,
) -> Result<Option<ScannedDirectory>, FolderError> {
    let metadata = fs::metadata(path).map_err(|source| FolderError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    if !metadata.is_dir() {
        return Err(FolderError::NotDirectory(path.to_path_buf()));
    }
    scan_directory_entries_inner(path, show_folder_notes, probe_children, cancel)
}

fn push_scan_warning(warnings: &mut Vec<String>, message: String) {
    if warnings.len() < MAX_SCAN_WARNINGS {
        warnings.push(message);
    }
}

fn directory_has_visible_child(path: &Path, show_folder_notes: bool) -> bool {
    directory_has_visible_child_with_cancel(path, show_folder_notes, None).unwrap_or(false)
}

fn directory_has_visible_child_with_cancel(
    path: &Path,
    show_folder_notes: bool,
    cancel: Option<&dyn Fn() -> bool>,
) -> Option<bool> {
    if cancel.is_some_and(|cancel| cancel()) {
        return None;
    }
    let Ok(reader) = fs::read_dir(path) else {
        return Some(false);
    };
    for (visited, entry) in reader.flatten().enumerate() {
        if visited.is_multiple_of(64) && cancel.is_some_and(|cancel| cancel()) {
            return None;
        }
        if entry
            .file_type()
            .ok()
            .and_then(|file_type| {
                visible_entry(path, show_folder_notes, file_type, &entry.file_name())
            })
            .is_some()
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Whether one directory entry becomes a tree row, and whether it is a
/// directory. Shared by the scanner and the document-mode probe.
fn visible_entry(
    folder: &Path,
    show_folder_notes: bool,
    file_type: fs::FileType,
    name: &OsStr,
) -> Option<bool> {
    if file_type.is_symlink() {
        return None;
    }
    if file_type.is_file() && !show_folder_notes && is_folder_note_name(folder, name) {
        return None;
    }
    if file_type.is_dir() {
        Some(true)
    } else {
        file_type.is_file().then_some(false)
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
    #[test]
    fn directories_above_the_old_cap_are_not_truncated() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        for index in 0..2_001 {
            fs::File::create(directory.path().join(format!("note-{index:04}.md"))).unwrap();
        }
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(tree.row_count(), 2_001);
        assert_eq!(tree.rows().len(), 2_001);
        assert!(tree.take_warnings().is_empty());
        assert_eq!(tree.children_of(&root).unwrap().len(), 2_001);
    }

    #[test]
    fn row_ranges_and_child_ranges_page_without_changing_order() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("notes");
        write(&folder.join("alpha.md"));
        write(&folder.join("beta.md"));
        write(&folder.join("gamma.md"));
        let root = opened_root(&directory);
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(tree.toggle(0).unwrap(), Some(FolderActivation::Expanded));

        let rows = tree.rows();
        assert_eq!(rows.len(), 4);
        assert_eq!(tree.row_count(), rows.len());
        assert_eq!(tree.row_range(0, 1), rows[0..1].to_vec());
        assert_eq!(tree.row_range(1, 3), rows[1..3].to_vec());
        assert!(tree.row_range(9, 12).is_empty());
        assert_eq!(
            tree.find_row_index(|row| row.path == folder),
            rows.iter().position(|row| row.path == folder)
        );

        let children = tree.children_of(&folder).unwrap();
        let (middle, total) = tree.children_of_range(&folder, 1, 3).unwrap();
        assert_eq!(total, children.len());
        assert_eq!(middle, children[1..3].to_vec());
        let (tail, total) = tree.children_of_range(&folder, 3, 99).unwrap();
        assert!(tail.is_empty());
        assert_eq!(total, 3);
        let _ = root;
    }

    #[test]
    fn off_thread_scan_results_fill_a_lazy_root_and_expand_children() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        write(&directory.path().join("notes/one.md"));

        let mut tree = FolderTree::default();
        tree.open_lazy(directory.path()).unwrap();
        assert_eq!(tree.row_count(), 0);
        assert!(tree.children_scan_needed(&root).unwrap());
        let scan = scan_root_directory(directory.path(), false, false).unwrap();
        assert!(tree.apply_directory_scan(&root, scan).unwrap());
        assert!(!tree.children_scan_needed(&root).unwrap());
        assert_eq!(names(&tree), ["notes"]);

        let folder = root.join("notes");
        assert!(tree.children_scan_needed(&folder).unwrap());
        let scan = scan_directory_entries(&folder, false, false).unwrap();
        assert!(tree.apply_directory_scan(&folder, scan).unwrap());
        assert!(tree.expand_path(&folder));
        assert_eq!(names(&tree), ["notes", "one.md"]);

        let scanned_root = scan_root_directory(directory.path(), false, false).unwrap();
        let mut direct = FolderTree::default();
        direct
            .open_with_scan(directory.path(), scanned_root)
            .unwrap();
        assert_eq!(names(&direct), ["notes"]);
    }

    #[test]
    fn refresh_with_scans_preserves_expansion_and_picks_up_changes() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        write(&directory.path().join("chapter/one.md"));
        write(&directory.path().join("other.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.activate(0).unwrap();
        assert_eq!(names(&tree), ["chapter", "one.md", "other.md"]);

        write(&directory.path().join("chapter/two.md"));
        let targets = tree.refresh_targets();
        assert_eq!(targets, vec![root.clone(), root.join("chapter")]);
        let root_scan = scan_root_directory(&root, false, false).unwrap();
        let expanded = targets
            .into_iter()
            .skip(1)
            .map(|path| {
                let scan = scan_directory_entries(&path, false, false);
                (path, scan)
            })
            .collect();
        tree.refresh_with_scans(&root, root_scan, expanded).unwrap();
        assert_eq!(names(&tree), ["chapter", "one.md", "two.md", "other.md"]);
    }
    #[test]
    fn refresh_paths_rescans_one_directory_and_keeps_other_subtrees() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        write(&directory.path().join("alpha/one.md"));
        write(&directory.path().join("beta/two.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        assert_eq!(tree.toggle(0).unwrap(), Some(FolderActivation::Expanded));
        let rows = tree.rows();
        let beta_index = rows.iter().position(|row| row.name == "beta").unwrap();
        assert_eq!(
            tree.toggle(beta_index).unwrap(),
            Some(FolderActivation::Expanded)
        );
        assert_eq!(names(&tree), ["alpha", "one.md", "beta", "two.md"]);
        let rows = tree.rows();
        let beta_expanded_before = rows.iter().find(|row| row.name == "beta").unwrap();
        assert!(beta_expanded_before.expanded);

        write(&directory.path().join("alpha/three.md"));
        tree.refresh_paths(&[root.join("alpha")]).unwrap();
        assert_eq!(
            names(&tree),
            ["alpha", "one.md", "three.md", "beta", "two.md"]
        );
        let rows = tree.rows();
        assert!(
            rows.iter().find(|row| row.name == "beta").unwrap().expanded,
            "unrelated expanded subtree keeps its state"
        );

        fs::remove_file(directory.path().join("beta/two.md")).unwrap();
        tree.refresh_paths(&[root.join("beta")]).unwrap();
        assert_eq!(names(&tree), ["alpha", "one.md", "three.md", "beta"]);
        assert!(tree.take_warnings().is_empty());
    }

    #[test]
    fn refresh_paths_scans_a_newly_created_expanded_folder_after_rename() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        write(&directory.path().join("notes/child.md"));
        write(&directory.path().join("notes/deep/grand.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        tree.toggle(0).unwrap();
        let child_index = names(&tree).iter().position(|name| name == "deep").unwrap();
        tree.toggle(child_index).unwrap();
        assert_eq!(names(&tree), ["notes", "deep", "grand.md", "child.md"]);

        let old = root.join("notes");
        let new = root.join("docs");
        fs::rename(&old, &new).unwrap();
        tree.rebase_expanded(&old, &new);
        tree.refresh_paths(std::slice::from_ref(&root)).unwrap();
        assert_eq!(
            names(&tree),
            ["docs", "deep", "grand.md", "child.md"],
            "renamed expanded folder and its nested expansion are rescanned"
        );
    }

    #[test]
    fn reveal_step_reports_each_unscanned_ancestor_before_finishing() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        let note = root.join("chapter/note.md");
        write(&note);
        let mut tree = FolderTree::default();
        tree.open_lazy(directory.path()).unwrap();

        assert!(matches!(
            tree.reveal_step(&note),
            RevealStep::NeedsScan { directory, .. } if directory == root
        ));
        let scan = scan_directory_entries(&root, false, false).unwrap();
        tree.apply_directory_scan(&root, scan).unwrap();
        let chapter = root.join("chapter");
        assert!(matches!(
            tree.reveal_step(&note),
            RevealStep::NeedsScan { directory, .. } if directory == chapter
        ));
        let scan = scan_directory_entries(&chapter, false, false).unwrap();
        tree.apply_directory_scan(&chapter, scan).unwrap();
        assert_eq!(
            tree.reveal_step(&note),
            RevealStep::Ready { changed: false }
        );
        assert_eq!(names(&tree), ["chapter", "note.md"]);
    }
    #[test]
    fn cancellable_scan_stops_before_returning_partial_entries() {
        let directory = tempfile::tempdir().unwrap();
        write(&directory.path().join("one.md"));
        let scan =
            scan_directory_entries_cancellable(directory.path(), false, false, &|| true).unwrap();
        assert!(scan.is_none());
        let scan =
            scan_directory_entries_cancellable(directory.path(), false, false, &|| false).unwrap();
        assert_eq!(scan.unwrap().entries.len(), 1);
    }
    #[test]
    fn expansion_revision_advances_on_toggle_and_refresh_paths() {
        let directory = tempfile::tempdir().unwrap();
        let root = opened_root(&directory);
        write(&directory.path().join("notes/one.md"));
        let mut tree = FolderTree::default();
        tree.open(directory.path()).unwrap();
        let opened = tree.expansion_revision();
        tree.toggle(0).unwrap();
        let expanded = tree.expansion_revision();
        assert!(expanded > opened);
        write(&directory.path().join("notes/two.md"));
        tree.refresh_paths(std::slice::from_ref(&root.join("notes")))
            .unwrap();
        assert!(tree.expansion_revision() > expanded);
    }
}
