//! Folder row publishing, paging and active-row refresh.

use super::*;
pub(crate) fn folder_row_index_for_path(folder: &FolderTree, path: &Path) -> Option<usize> {
    folder.find_row_index(|row| row.path == path).or_else(|| {
        let key = paths::path_key(path);
        folder.find_row_index(|row| paths::path_key(&row.path) == key)
    })
}
/// Ensure the Slint page model contains the row index while preserving lazy
/// paging for rows the user never reaches.
pub(crate) fn ensure_folder_row_published(shared: &Shared, index: usize) {
    loop {
        let old = shared.folder_model.row_count();
        if old > index {
            break;
        }
        let total = shared.folder.borrow().row_count();
        if old >= total {
            break;
        }
        load_more_folder_rows(shared);
        if shared.folder_model.row_count() == old {
            break;
        }
    }
    let pages = index / FOLDER_PAGE_ROWS + 1;
    let needed = pages.saturating_mul(FOLDER_PAGE_ROWS);
    if shared.folder_row_limit.get() < needed {
        shared.folder_row_limit.set(needed);
    }
}
/// Rebuild the Slint folder rows from the app-level tree. The active file is
/// compared by platform path identity so casing/separator differences do not
/// hide the highlight. Only the current page is published; scrolling near the
/// end appends the next page without rebuilding the model.
pub(crate) fn refresh_folder(ui: &AppWindow, shared: &Shared) {
    // A full folder rebuild follows refresh/open/file operations. Drop the
    // snippet cache so changed or newly created children are re-read.
    invalidate_preview_cache(shared);
    let root_key = {
        let folder = shared.folder.borrow();
        folder.root().map(Path::to_path_buf)
    };
    {
        let mut published = shared.folder_published_root.borrow_mut();
        if *published != root_key {
            *published = root_key;
            shared.folder_row_limit.set(FOLDER_PAGE_ROWS);
        }
    }
    reconcile_folder_selection(shared);
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let (entries, root_name, open) = {
        let folder = shared.folder.borrow();
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode: folder.is_document_mode(),
        };
        let entries = build_folder_entries_range(&folder, 0, shared.folder_row_limit.get(), &flags);
        (entries, folder.root_name().to_owned(), folder.is_open())
    };
    *shared.folder_active_key.borrow_mut() = active_key;
    shared.folder_model.set_vec(entries);
    sync_folder_root_cursor(ui, shared);
    let last_folder = shared.last_folder.borrow().clone();
    ui.set_folder_visible(open);
    ui.set_folder_loading(shared.folder_loading.get());
    ui.set_folder_root_name(root_name.into());
    ui.set_folder_can_reopen(!open && last_folder.is_some());
    ui.set_folder_last_path(
        last_folder
            .map(|path| path.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    if !open {
        ui.set_folder_sidebar_visible(false);
    }
    refresh_children_panel(ui, shared);
    sync_folder_search_root(ui, shared);
}
/// Append the next folder-row page while preserving the current scroll.
pub(crate) fn load_more_folder_rows(shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let old = shared.folder_model.row_count();
    let entries = {
        let folder = shared.folder.borrow();
        let total = folder.row_count();
        if old >= total {
            return;
        }
        let end = old.saturating_add(FOLDER_PAGE_ROWS).min(total);
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode: folder.is_document_mode(),
        };
        let entries = build_folder_entries_range(&folder, old, end, &flags);
        shared.folder_row_limit.set(end.max(FOLDER_PAGE_ROWS));
        entries
    };
    if entries.is_empty() {
        return;
    }
    shared.folder_model.extend(entries);
}
/// Per-row presentation flags shared by all rows in one model snapshot.
pub(crate) struct FolderRowFlags<'a> {
    pub(crate) active_path: Option<&'a Path>,
    pub(crate) active_key: Option<&'a PathBuf>,
    pub(crate) context_path: Option<&'a Path>,
    pub(crate) cursor_path: Option<&'a Path>,
    pub(crate) document_mode: bool,
}
/// Build the Slint DTO rows for a range of the flattened tree.
pub(crate) fn build_folder_entries_range(
    folder: &FolderTree,
    start: usize,
    end: usize,
    flags: &FolderRowFlags<'_>,
) -> Vec<FolderEntry> {
    folder
        .row_range(start, end)
        .into_iter()
        .map(|row| folder_entry(row, flags))
        .collect()
}
pub(crate) fn is_active_folder_row(
    row: &FolderRow,
    active_path: Option<&Path>,
    active_key: Option<&PathBuf>,
    document_mode: bool,
) -> bool {
    // A folder document highlights the folder row in document mode. In tree
    // mode the folder's own reserved note is hidden from the tree, so it has no
    // row to highlight; files always compare by their own path.
    let active_target = if row.is_dir {
        document_mode
            .then_some(row.content_path.as_deref())
            .flatten()
    } else {
        Some(row.path.as_path())
    };
    match (active_target, active_path, active_key) {
        (Some(target), Some(active_path), Some(active_key)) => {
            target == active_path
                || (target.file_name() == active_path.file_name()
                    && paths::path_key(target) == *active_key)
        }
        _ => false,
    }
}
pub(crate) fn folder_entry(row: FolderRow, flags: &FolderRowFlags<'_>) -> FolderEntry {
    let active = is_active_folder_row(
        &row,
        flags.active_path,
        flags.active_key,
        flags.document_mode,
    );
    let context = flags
        .context_path
        .is_some_and(|context| row.path == context);
    let cursor = flags.cursor_path.is_some_and(|cursor| row.path == cursor);
    FolderEntry {
        name: row.title.into(),
        file_name: row.name.into(),
        depth: i32::try_from(row.depth).unwrap_or(i32::MAX),
        is_dir: row.is_dir,
        expanded: row.expanded,
        active,
        context,
        cursor,
    }
}
/// Refresh the active-row flags when the active tab's file identity changed.
///
/// Switching tabs keeps the workspace tree's visible content by default so the
/// sidebar does not jump around. The `reveal_active_on_tab_switch` setting
/// restores the old behaviour for users who want the active file's ancestors
/// expanded automatically. Explicit opens (recent files, dialogs, workspace
/// nodes) always call [`reveal_active_file`] before loading the tab.
///
/// `force` rebuilds the model even when the active path key did not change; the
/// header's manual locate action uses it after revealing collapsed ancestors.
///
/// Returns the visible row index of the active file when it is present in the
/// current tree. [`load_active_tab`] uses it to scroll the sidebar to that row
/// when the setting is enabled.
pub(crate) fn refresh_folder_active(shared: &Shared, force: bool) -> Option<usize> {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    if !force && *shared.folder_active_key.borrow() == active_key {
        return None;
    }
    if !shared.folder.borrow().is_open() {
        *shared.folder_active_key.borrow_mut() = active_key;
        return None;
    }
    if shared
        .settings
        .borrow()
        .workspace
        .reveal_active_on_tab_switch
        && let Some(path) = active_path.as_deref()
    {
        shared.folder.borrow_mut().reveal(path);
    }
    let context_path = shared.folder_context_key.borrow().clone();
    let cursor_path = folder_cursor_row_path(shared);
    let (active_row, entries) = {
        let folder = shared.folder.borrow();
        let document_mode = folder.is_document_mode();
        let active_row = folder.find_row_index(|row| {
            is_active_folder_row(
                row,
                active_path.as_deref(),
                active_key.as_ref(),
                document_mode,
            )
        });
        if let Some(index) = active_row {
            let limit = shared.folder_row_limit.get();
            if index >= limit {
                let pages = index / FOLDER_PAGE_ROWS + 1;
                shared
                    .folder_row_limit
                    .set(pages.saturating_mul(FOLDER_PAGE_ROWS));
            }
        }
        let flags = FolderRowFlags {
            active_path: active_path.as_deref(),
            active_key: active_key.as_ref(),
            context_path: context_path.as_deref(),
            cursor_path: cursor_path.as_deref(),
            document_mode,
        };
        let entries = build_folder_entries_range(&folder, 0, shared.folder_row_limit.get(), &flags);
        (active_row.filter(|index| *index < entries.len()), entries)
    };
    if shared.folder_model.row_count() == entries.len() {
        for (index, entry) in entries.into_iter().enumerate() {
            if shared.folder_model.row_data(index).is_none_or(|old| {
                old.active != entry.active
                    || old.context != entry.context
                    || old.cursor != entry.cursor
            }) {
                shared.folder_model.set_row_data(index, entry);
            }
        }
    } else {
        shared.folder_model.set_vec(entries);
    }
    *shared.folder_active_key.borrow_mut() = active_key;
    active_row
}
/// Center a folder row after the tree model/layout has updated.
///
/// `require_setting` is true for automatic tab-switch scrolling, which is
/// disabled unless `reveal_active_on_tab_switch` is on. The header's explicit
/// locate button passes false and always scrolls. A zero-delay timer lets
/// `ListView` finish laying out newly revealed rows before
/// `scroll-folder-to-index` computes the target.
pub(crate) fn schedule_folder_scroll(
    ui: &AppWindow,
    shared: &Shared,
    row: usize,
    require_setting: bool,
) {
    let index = i32::try_from(row).unwrap_or(i32::MAX);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if require_setting
            && !shared
                .settings
                .borrow()
                .workspace
                .reveal_active_on_tab_switch
        {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.invoke_scroll_folder_to_index(index);
    });
}
pub(crate) fn scroll_folder_to_row(ui: &AppWindow, shared: &Shared, row: usize) {
    if !shared
        .settings
        .borrow()
        .workspace
        .reveal_active_on_tab_switch
    {
        return;
    }
    schedule_folder_scroll(ui, shared, row, true);
}
