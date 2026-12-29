//! Folder workspace state, panel coordination and shared folder types.

use super::*;

mod children;
mod menu;
mod model;
mod ops;
mod scan;
mod tree;

pub(crate) use self::children::*;
pub(crate) use self::menu::*;
pub(crate) use self::model::*;
pub(crate) use self::ops::*;
pub(crate) use self::scan::*;
pub(crate) use self::tree::*;
/// The file-tree row or blank area that opened the folder context menu.
#[derive(Clone, Debug)]
pub(crate) struct FolderMenuTarget {
    pub(crate) path: PathBuf,
    pub(crate) is_dir: bool,
    pub(crate) is_root: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderNameAction {
    CreateFile,
    CreateFolder,
    CreateChild,
    CreateSibling,
    Rename,
}
/// Name-dialog state retained until the user confirms or cancels.
#[derive(Clone, Debug)]
pub(crate) struct PendingFolderName {
    action: FolderNameAction,
    parent: PathBuf,
    old_path: Option<PathBuf>,
    is_dir: bool,
    /// Fixed note suffix for new/renamed notes. `None` means the input is the
    /// complete physical name (folders and attachments).
    suffix: Option<String>,
}
pub(crate) struct FolderNameDialog {
    kind: i32,
    title: String,
    subtitle: String,
    location: String,
    label: String,
    hint: String,
    value: String,
    /// Displayed after the input as a fixed suffix; empty for folders and
    /// attachments.
    suffix: String,
    confirm: String,
}
/// A move confirmed by drag-and-drop and waiting for the user's decision.
#[derive(Clone, Debug)]
pub(crate) struct PendingFolderMove {
    source: PathBuf,
    target_dir: PathBuf,
    is_dir: bool,
}
/// One in-progress folder-tree drag. `checked_target` caches the last hover
/// validation so pointer moves inside the same row do not rescan the target
/// directory on every frame.
#[derive(Clone, Debug)]
pub(crate) struct FolderDrag {
    source: PathBuf,
    is_dir: bool,
    checked_target: Option<PathBuf>,
    target_valid: bool,
}
/// Drop-slot values shared with `ui/regions/folder-pane.slint`.
pub(crate) const FOLDER_DROP_NONE: i32 = -1;
pub(crate) const FOLDER_DROP_ROOT: i32 = -2;
pub(crate) fn open_recent_folder(ui: &AppWindow, shared: &Shared, index: i32) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(path) = shared
        .tabs
        .borrow()
        .recent_folder_path(index)
        .map(Path::to_path_buf)
    else {
        return;
    };
    if !path.is_dir() {
        shared.tabs.borrow_mut().remove_recent_folder(&path);
        set_transient_error(
            ui,
            shared,
            i18n::trf(
                "Recent folder does not exist: {path}",
                &[("path", path.display().to_string())],
            ),
        );
        refresh_recent(shared);
        return;
    }
    open_workspace_folder(ui, shared, &path);
}
pub(crate) fn refresh_recent(shared: &Shared) {
    let entries: Vec<SharedString> = shared
        .tabs
        .borrow()
        .recent_folders()
        .iter()
        .map(|path| SharedString::from(path.display().to_string()))
        .collect();
    shared.recent_model.set_vec(entries);
}
pub(crate) fn choose_workspace_folder(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let window_handle = ui.window().window_handle();
    match file_dialog::open_folder(Some(&window_handle)) {
        Ok(Some(path)) => open_workspace_folder(ui, shared, &path),
        Ok(None) => ui.invoke_focus_editor(),
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(error.user_message());
            refresh_ui_status(ui, shared);
            ui.invoke_focus_editor();
        }
    }
}
pub(crate) fn open_workspace_folder(ui: &AppWindow, shared: &Shared, path: &Path) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    shared.folder_menu_target.borrow_mut().take();
    shared.folder_context_key.borrow_mut().take();
    clear_folder_selection(shared);
    ui.set_folder_menu_visible(false);
    if shared.folder.borrow().is_open() {
        refresh_folder_context(shared);
    }
    let root = paths::storage_path(&paths::absolute_path(path));
    invalidate_folder_scans(shared);
    schedule_folder_scan(ui, shared, root, FolderScanPurpose::Open);
    ui.invoke_focus_editor();
}
/// Rescan only the affected directories after a file operation.
pub(crate) fn refresh_workspace_paths_data(
    shared: &Shared,
    paths: &[PathBuf],
) -> Result<(), FolderError> {
    if paths.is_empty() {
        return Ok(());
    }
    invalidate_folder_scans(shared);
    shared.folder.borrow_mut().refresh_paths(paths)
}
pub(crate) fn refresh_workspace_paths(ui: &AppWindow, shared: &Shared, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    match refresh_workspace_paths_data(shared, paths) {
        Ok(()) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not refresh folder: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}
pub(crate) fn push_parent_dir(dirs: &mut Vec<PathBuf>, path: &Path) {
    if let Some(parent) = path.parent() {
        let parent = parent.to_path_buf();
        if !dirs.contains(&parent) {
            dirs.push(parent);
        }
    }
}
pub(crate) fn push_dir(dirs: &mut Vec<PathBuf>, path: &Path) {
    let path = path.to_path_buf();
    if !dirs.contains(&path) {
        dirs.push(path);
    }
}
/// Manual refresh: scan the root and expanded directories on the worker so a
/// huge folder cannot block the UI thread.
pub(crate) fn schedule_workspace_refresh(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some((root, targets)) = current_refresh_request(shared) else {
        return;
    };
    invalidate_folder_scans(shared);
    schedule_folder_refresh(ui, shared, root, targets);
}
pub(crate) fn refresh_workspace_folder_async(ui: &AppWindow, shared: &Shared) {
    schedule_workspace_refresh(ui, shared);
    ui.invoke_focus_editor();
}
pub(crate) fn reopen_workspace_folder(ui: &AppWindow, shared: &Shared) {
    let path = shared.last_folder.borrow().clone();
    let Some(path) = path else {
        return;
    };
    open_workspace_folder(ui, shared, &path);
}
/// Close the folder search pane and bring the file tree into focus. Returns
/// `false` when no search pane was open.
pub(crate) fn restore_file_tree_from_search(ui: &AppWindow, shared: &Shared) -> bool {
    if !ui.get_folder_search_visible() {
        return false;
    }
    cancel_folder_search(shared);
    ui.set_folder_search_visible(false);
    ui.set_folder_sidebar_visible(true);
    update_folder_search_status(ui, shared);
    focus_folder_tree_entry(ui, shared);
    true
}
pub(crate) fn show_folder_sidebar(ui: &AppWindow, shared: &Shared) {
    ui.set_folder_sidebar_visible(true);
    focus_folder_tree_entry(ui, shared);
}
pub(crate) fn hide_folder_sidebar(ui: &AppWindow) {
    ui.set_folder_sidebar_visible(false);
    ui.invoke_focus_editor();
}
/// Keyboard shortcut `Primary+Shift+B`: show and focus a hidden tree, focus a
/// visible but unfocused tree, and hide an already focused tree. The rail
/// button uses `toggle_file_tree` instead so a mouse click closes immediately.
pub(crate) fn toggle_folder_sidebar(ui: &AppWindow, shared: &Shared) {
    if !shared.folder.borrow().is_open() {
        return;
    }
    if restore_file_tree_from_search(ui, shared) {
        return;
    }
    if !ui.get_folder_sidebar_visible() {
        show_folder_sidebar(ui, shared);
        return;
    }
    if !ui.get_folder_tree_focused() {
        focus_folder_tree_entry(ui, shared);
        return;
    }
    hide_folder_sidebar(ui);
}
pub(crate) fn folder_document_mode(shared: &Shared) -> bool {
    shared.settings.borrow().workspace.folder_display == FolderDisplayMode::Document
}
pub(crate) fn set_folder_error(ui: &AppWindow, shared: &Shared, message: String) {
    shared.tabs.borrow_mut().active_mut().set_error(message);
    refresh_ui_status(ui, shared);
    ui.invoke_focus_editor();
}
pub(crate) fn reveal_active_file(shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    if let Some(path) = active_path {
        shared.folder.borrow_mut().reveal(&path);
    }
}
pub(crate) fn show_folder_warnings(ui: &AppWindow, shared: &Shared) {
    let warnings = shared.folder.borrow_mut().take_warnings();
    if warnings.is_empty() {
        return;
    }
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_error(warnings.join("；"));
    refresh_ui_status(ui, shared);
}
pub(crate) fn finish_open_workspace(ui: &AppWindow, shared: &Shared) {
    shared
        .folder
        .borrow_mut()
        .set_document_mode(folder_document_mode(shared));
    // Opening an explicit folder always reveals the sidebar; a restored
    // workspace keeps the visibility saved in the session.
    *shared.last_folder.borrow_mut() = shared.folder.borrow().root().map(Path::to_path_buf);
    if let Some(root) = shared.last_folder.borrow().clone() {
        shared.tabs.borrow_mut().record_recent_folder(&root);
    }
    ui.set_folder_sidebar_visible(true);
    refresh_folder(ui, shared);
    reveal_active_file_async(ui, shared);
    refresh_recent(shared);
    show_folder_warnings(ui, shared);
}
/// Why the header's locate action has no row to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderLocateError {
    NoWorkspace,
    Untitled,
    OutsideWorkspace,
    NoVisibleRow,
}
impl FolderLocateError {
    fn message(self) -> &'static str {
        match self {
            Self::NoWorkspace => i18n::tr("No file tree is open."),
            Self::Untitled => {
                i18n::tr("The current tab is not saved, so there is no node to reveal.")
            }
            Self::OutsideWorkspace => {
                i18n::tr("The current tab is outside the open file tree and cannot be revealed.")
            }
            Self::NoVisibleRow => i18n::tr(
                "The current tab has no visible node in the file tree and cannot be revealed.",
            ),
        }
    }
}
/// Why the header's collapse action folded nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderCollapseError {
    NoWorkspace,
    Untitled,
    OutsideWorkspace,
    NothingExpanded,
}
impl FolderCollapseError {
    fn message(self) -> &'static str {
        match self {
            Self::NoWorkspace => i18n::tr("No file tree is open."),
            Self::Untitled => {
                i18n::tr("The current tab is not saved, so there is no folder to collapse.")
            }
            Self::OutsideWorkspace => i18n::tr(
                "The current tab is outside the open file tree and cannot collapse folders.",
            ),
            Self::NothingExpanded => i18n::tr(
                "All folders for the current tab are already collapsed; there is no parent folder to collapse.",
            ),
        }
    }
}
/// Update only the context-menu highlight. The active row and scroll position
/// are untouched, so right-clicking never jumps the tree.
pub(crate) fn refresh_folder_context(shared: &Shared) {
    if !shared.folder.borrow().is_open() {
        return;
    }
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let entries = {
        let folder = shared.folder.borrow();
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode: folder.is_document_mode(),
        };
        build_folder_entries_range(&folder, 0, shared.folder_row_limit.get(), &flags)
    };
    if shared.folder_model.row_count() == entries.len() {
        for (index, entry) in entries.into_iter().enumerate() {
            if shared
                .folder_model
                .row_data(index)
                .is_none_or(|old| old.context != entry.context || old.cursor != entry.cursor)
            {
                shared.folder_model.set_row_data(index, entry);
            }
        }
    } else {
        shared.folder_model.set_vec(entries);
    }
}
