//! Folder tree activation, selection, keyboard navigation and collapse.

use super::*;
/// Enter the file tree from the keyboard: prefer the active document's row,
/// then the existing cursor row, then the first row or the workspace root.
pub(crate) fn focus_folder_tree_entry(ui: &AppWindow, shared: &Shared) {
    if !ui.get_folder_visible()
        || !ui.get_folder_sidebar_visible()
        || ui.get_folder_search_visible()
    {
        ui.invoke_focus_editor();
        return;
    }
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let document_mode = shared.folder.borrow().is_document_mode();
    let active_row = shared.folder.borrow().find_row_index(|row| {
        is_active_folder_row(
            row,
            active_path.as_deref(),
            active_key.as_ref(),
            document_mode,
        )
    });
    let cursor_is_root = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| target.is_root);
    if let Some(index) = active_row {
        select_folder_cursor_index(ui, shared, index);
    } else if let Some(index) = folder_cursor_row_index(shared) {
        select_folder_cursor_index(ui, shared, index);
    } else if cursor_is_root {
        // Preserve a workspace-root cursor when the active document has no
        // visible row in the current tree.
    } else if shared.folder.borrow().row_count() > 0 {
        select_folder_cursor_index(ui, shared, 0);
    } else {
        select_folder_root_target(shared);
    }
    focus_folder_tree_if_visible(ui, shared);
}
pub(crate) fn activate_folder_row(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    select_folder_row_target(shared, index);
    if folder_document_mode(shared) {
        let Some(row) = shared.folder.borrow().row(index) else {
            return;
        };
        let (path, allow_missing) = match row.content_path {
            Some(path) => (path, row.is_dir),
            None => (row.path, false),
        };
        open_node_path(ui, shared, &path, allow_missing);
        return;
    }
    let pending_scan = {
        let folder = shared.folder.borrow();
        let Some(row) = folder.row(index) else {
            return;
        };
        row.is_dir
            .then(|| {
                folder
                    .children_scan_needed(&row.path)
                    .unwrap_or(false)
                    .then_some(row.path)
            })
            .flatten()
    };
    if let Some(path) = pending_scan {
        schedule_folder_scan(ui, shared, path, FolderScanPurpose::Expand);
        return;
    }
    let result = shared.folder.borrow_mut().activate(index);
    match result {
        Ok(Some(FolderActivation::Expanded | FolderActivation::Collapsed)) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Ok(Some(FolderActivation::File(path))) => open_folder_file(ui, shared, &path),
        Ok(None) => {}
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not expand folder: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}
pub(crate) fn toggle_folder_row(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    select_folder_row_target(shared, index);
    let pending_scan = {
        let folder = shared.folder.borrow();
        folder.row(index).and_then(|row| {
            (row.is_dir && folder.children_scan_needed(&row.path).unwrap_or(false))
                .then_some(row.path)
        })
    };
    if let Some(path) = pending_scan {
        schedule_folder_scan(ui, shared, path, FolderScanPurpose::Expand);
        return;
    }
    let result = shared.folder.borrow_mut().toggle(index);
    match result {
        Ok(Some(FolderActivation::Expanded | FolderActivation::Collapsed)) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Ok(Some(FolderActivation::File(_)) | None) => {}
        Err(error) => {
            shared.tabs.borrow_mut().active_mut().set_error(i18n::trf(
                "Could not expand folder: {error}",
                &[("error", error.user_message())],
            ));
            refresh_ui_status(ui, shared);
        }
    }
}
pub(crate) fn select_folder_root_target(shared: &Shared) -> bool {
    let Some(root) = shared.folder.borrow().root().map(Path::to_path_buf) else {
        return false;
    };
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: root,
            is_dir: true,
            is_root: true,
        },
    );
    true
}
pub(crate) fn select_folder_empty_root(shared: &Shared) {
    if shared.tabs.borrow().is_closing() || !select_folder_root_target(shared) {
        return;
    }
    if shared.folder_context_key.borrow_mut().take().is_some() {
        refresh_folder_context(shared);
    }
}
pub(crate) fn open_root_folder_note(ui: &AppWindow, shared: &Shared) {
    if !select_folder_root_target(shared) {
        return;
    }
    let Some(path) = shared.folder.borrow().root_note_path() else {
        return;
    };
    open_node_path(ui, shared, &path, true);
}
pub(crate) fn open_folder_file(ui: &AppWindow, shared: &Shared, path: &Path) {
    open_node_path(ui, shared, path, false);
}
/// Open a file, or a folder note that may not exist yet.
///
/// `allow_missing` must only be true when the caller resolved a folder node.
/// A confirmed `NotFound` becomes a clean path-bound empty document; every
/// other open error still leaves the current document untouched.
pub(crate) fn open_node_path(ui: &AppWindow, shared: &Shared, path: &Path, allow_missing: bool) {
    open_node_path_at(ui, shared, path, allow_missing, None, false);
}
/// Open or activate a Markdown target and, when `fragment` is present, jump to
/// the matching heading after the tab has loaded.
///
/// The fragment is stored on the tab and consumed by `load_active_tab`, which
/// replaces the deferred saved-scroll restore. This avoids the old scroll
/// timer overwriting a jump performed immediately after opening.
pub(crate) fn open_node_path_at(
    ui: &AppWindow,
    shared: &Shared,
    path: &Path,
    allow_missing: bool,
    fragment: Option<&str>,
    force_source: bool,
) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let already_active = shared
        .tabs
        .borrow()
        .active()
        .path()
        .is_some_and(|active| paths::path_key(active) == paths::path_key(path));
    if already_active {
        let id = shared.tabs.borrow().active_id();
        capture_view(ui, shared);
        let _ = shared
            .tabs
            .borrow_mut()
            .active_mut()
            .reset_display_encoding();
        if force_source {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_view_mode(ViewMode::Source);
        }
        let conflict = prepare_active_disk(shared);
        if conflict.is_none()
            && let Some(fragment) = fragment
        {
            shared
                .tabs
                .borrow_mut()
                .set_pending_anchor(id, fragment.to_owned());
        }
        reset_search_ui(ui, shared);
        reveal_active_file_async(ui, shared);
        reload_active_tab_keep_layout(ui, shared);
        if let Some(change) = conflict {
            show_reload_prompt(ui, shared, change);
        }
        ui.invoke_focus_editor();
        return;
    }
    capture_view(ui, shared);
    let result = shared
        .tabs
        .borrow_mut()
        .open_node_in_new_tab(path, allow_missing);
    match result {
        Ok(id) => {
            if force_source {
                shared
                    .tabs
                    .borrow_mut()
                    .active_mut()
                    .set_view_mode(ViewMode::Source);
            }
            let conflict = prepare_active_disk(shared);
            if conflict.is_none()
                && let Some(fragment) = fragment
            {
                shared
                    .tabs
                    .borrow_mut()
                    .set_pending_anchor(id, fragment.to_owned());
            }
            reset_search_ui(ui, shared);
            reveal_active_file_async(ui, shared);
            load_active_tab_keep_layout(ui, shared);
            if let Some(change) = conflict {
                show_reload_prompt(ui, shared, change);
            }
            refresh_recent(shared);
            ui.invoke_focus_editor();
        }
        Err(error) => {
            set_transient_error(
                ui,
                shared,
                i18n::trf(
                    "Could not open {path}: {error}",
                    &[
                        ("path", path.display().to_string()),
                        ("error", error.user_message()),
                    ],
                ),
            );
            ui.invoke_focus_editor();
        }
    }
}
/// End a file-tree menu/dialog interaction. Keyboard-initiated flows return
/// focus to the tree after the closing dialog/item action; pointer-initiated
/// flows keep the existing editor-focus rule. Dialogs that stay open keep the
/// keyboard origin for their eventual confirm/cancel path.
pub(crate) fn finish_folder_keyboard_flow(ui: &AppWindow, shared: &Shared) {
    if folder_tree_dialog_open(ui) {
        return;
    }
    if ui.get_unsaved_visible() || ui.get_external_visible() {
        shared.folder_keyboard_flow.set(false);
        return;
    }
    if shared.folder_keyboard_flow.replace(false) {
        focus_folder_tree_if_visible(ui, shared);
        if ui.get_folder_visible()
            && ui.get_folder_sidebar_visible()
            && !ui.get_folder_search_visible()
            && let Some(index) = folder_cursor_row_index(shared)
        {
            schedule_folder_row_visible(ui, index);
        }
    } else {
        ui.invoke_focus_editor();
    }
}
pub(crate) fn sync_folder_root_cursor(ui: &AppWindow, shared: &Shared) {
    let is_root = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| target.is_root);
    ui.set_folder_root_cursor(is_root);
}
pub(crate) fn folder_cursor_row_path(shared: &Shared) -> Option<PathBuf> {
    let selection = shared.folder_selection.borrow();
    let target = selection.as_ref()?;
    (!target.is_root).then(|| target.path.clone())
}
/// Update the visible cursor marker on the model rows touched by a cursor
/// change. Full rebuilds also set this field, so callers that refresh the tree
/// afterwards stay consistent.
pub(crate) fn update_folder_cursor_markers(
    shared: &Shared,
    previous: Option<&FolderMenuTarget>,
    next: Option<&FolderMenuTarget>,
) {
    let old_path = previous
        .filter(|target| !target.is_root)
        .map(|target| target.path.as_path());
    let new_path = next
        .filter(|target| !target.is_root)
        .map(|target| target.path.as_path());
    if old_path == new_path {
        return;
    }
    let folder = shared.folder.borrow();
    let update = |path: &Path, cursor: bool| {
        let Some(index) = folder_row_index_for_path(&folder, path) else {
            return;
        };
        if index >= shared.folder_model.row_count() {
            return;
        }
        let Some(mut entry) = shared.folder_model.row_data(index) else {
            return;
        };
        if entry.cursor != cursor {
            entry.cursor = cursor;
            shared.folder_model.set_row_data(index, entry);
        }
    };
    if let Some(path) = old_path {
        update(path, false);
    }
    if let Some(path) = new_path {
        update(path, true);
    }
}
pub(crate) fn set_folder_selection(shared: &Shared, target: FolderMenuTarget) {
    let previous = shared.folder_selection.borrow().clone();
    update_folder_cursor_markers(shared, previous.as_ref(), Some(&target));
    *shared.folder_selection.borrow_mut() = Some(target);
}
pub(crate) fn clear_folder_selection(shared: &Shared) {
    let previous = shared.folder_selection.borrow_mut().take();
    if let Some(previous) = previous.as_ref() {
        update_folder_cursor_markers(shared, Some(previous), None);
    }
}
pub(crate) fn select_folder_row_target(shared: &Shared, index: usize) {
    let Some(row) = shared.folder.borrow().row(index) else {
        return;
    };
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: row.path,
            is_dir: row.is_dir,
            is_root: false,
        },
    );
}
/// Keep the path-anchored keyboard cursor on a visible row after collapses,
/// rescans, renames or deletions changed the flattened row list.
pub(crate) fn reconcile_folder_selection(shared: &Shared) {
    let mut selection = shared.folder_selection.borrow_mut();
    let Some(target) = selection.as_ref() else {
        return;
    };
    if target.is_root {
        return;
    }
    let target_path = target.path.clone();
    let fallback = {
        let folder = shared.folder.borrow();
        if folder.root().is_none() {
            None
        } else if folder_row_index_for_path(&folder, &target_path).is_some() {
            return;
        } else {
            let mut current = target_path.parent();
            let mut found = None;
            while let Some(path) = current {
                if let Some(index) = folder.find_row_index(|row| row.path == path) {
                    found = folder.row(index).map(|row| (row.path, row.is_dir));
                    break;
                }
                current = path.parent();
            }
            found
        }
    };
    match fallback {
        Some((path, is_dir)) => {
            if let Some(target) = selection.as_mut() {
                target.path = path;
                target.is_dir = is_dir;
                target.is_root = false;
            }
        }
        None => {
            selection.take();
        }
    }
}
pub(crate) fn rebase_folder_selection(shared: &Shared, old_root: &Path, new_root: &Path) {
    let rebased = {
        let target = shared.folder_selection.borrow();
        target.as_ref().and_then(|target| {
            paths::rebase_path(&target.path, old_root, new_root).map(|path| (path, target.is_dir))
        })
    };
    if let Some((path, is_dir)) = rebased {
        *shared.folder_selection.borrow_mut() = Some(FolderMenuTarget {
            path,
            is_dir,
            is_root: false,
        });
    }
}
pub(crate) fn clear_folder_selection_within(shared: &Shared, root: &Path) {
    let within = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| paths::is_within(&target.path, root));
    if within {
        clear_folder_selection(shared);
    }
}
/// Keep keyboard focus in the tree after a tree-origin action so repeated
/// shortcuts work without clicking the row again.
pub(crate) fn focus_folder_tree_if_visible(ui: &AppWindow, shared: &Shared) {
    if ui.get_folder_visible() && ui.get_folder_sidebar_visible() && !ui.get_folder_search_visible()
    {
        sync_folder_root_cursor(ui, shared);
        ui.invoke_focus_folder_tree();
    } else {
        ui.invoke_focus_editor();
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderShortcutAction {
    Copy,
    Cut,
    Paste,
    Delete,
}
pub(crate) fn folder_shortcut_action(
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> Option<FolderShortcutAction> {
    if text == "\u{7f}" && !control && !shift && !alt {
        return Some(FolderShortcutAction::Delete);
    }
    if !shortcut::is_primary(control) || shift || alt {
        return None;
    }
    match text.to_lowercase().as_str() {
        "c" => Some(FolderShortcutAction::Copy),
        "x" => Some(FolderShortcutAction::Cut),
        "v" => Some(FolderShortcutAction::Paste),
        _ => None,
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderNavigationAction {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Activate,
    Toggle,
    Rename,
    OpenMenu,
    Leave,
}
/// Single-cursor tree navigation keys. Only unmodified keys (plus the
/// conventional Shift+F10 context-menu chord) are consumed so editor and
/// window chords stay untouched when focus is transferred back.
pub(crate) fn folder_navigation_action(
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> Option<FolderNavigationAction> {
    if control || alt {
        return None;
    }
    if text == "\u{F70D}" {
        return (shift && !control && !alt).then_some(FolderNavigationAction::OpenMenu);
    }
    if shift {
        return None;
    }
    match text {
        "\u{F700}" => Some(FolderNavigationAction::Up),
        "\u{F701}" => Some(FolderNavigationAction::Down),
        "\u{F702}" => Some(FolderNavigationAction::Left),
        "\u{F703}" => Some(FolderNavigationAction::Right),
        "\u{F729}" => Some(FolderNavigationAction::Home),
        "\u{F72B}" => Some(FolderNavigationAction::End),
        "\u{000a}" => Some(FolderNavigationAction::Activate),
        " " => Some(FolderNavigationAction::Toggle),
        "\u{F705}" => Some(FolderNavigationAction::Rename),
        "\u{F735}" => Some(FolderNavigationAction::OpenMenu),
        "\u{001b}" => Some(FolderNavigationAction::Leave),
        _ => None,
    }
}
pub(crate) fn schedule_folder_row_visible(ui: &AppWindow, row: usize) {
    let index = i32::try_from(row).unwrap_or(i32::MAX);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(0), move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_ensure_folder_row_visible(index);
        }
    });
}
pub(crate) fn select_folder_cursor_index(ui: &AppWindow, shared: &Shared, index: usize) -> bool {
    let Some(row) = shared.folder.borrow().row(index) else {
        return false;
    };
    ensure_folder_row_published(shared, index);
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: row.path,
            is_dir: row.is_dir,
            is_root: false,
        },
    );
    ui.set_folder_root_cursor(false);
    schedule_folder_row_visible(ui, index);
    true
}
pub(crate) fn folder_cursor_row_index(shared: &Shared) -> Option<usize> {
    let target = shared.folder_selection.borrow().clone()?;
    if target.is_root {
        return None;
    }
    let folder = shared.folder.borrow();
    folder_row_index_for_path(&folder, &target.path)
}
pub(crate) fn handle_folder_tree_navigation(
    ui: &AppWindow,
    shared: &Shared,
    action: FolderNavigationAction,
) -> bool {
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if !shared.folder.borrow().is_open() {
        return false;
    }
    if action == FolderNavigationAction::Leave {
        clear_folder_selection(shared);
        ui.set_folder_root_cursor(false);
        ui.invoke_focus_editor();
        return true;
    }
    let is_root = shared
        .folder_selection
        .borrow()
        .as_ref()
        .is_some_and(|target| target.is_root);
    let cursor_index = if is_root {
        None
    } else {
        folder_cursor_row_index(shared)
    };
    let row_count = shared.folder.borrow().row_count();
    match action {
        FolderNavigationAction::Up => {
            if let Some(index) = cursor_index
                && index > 0
            {
                select_folder_cursor_index(ui, shared, index - 1);
            }
        }
        FolderNavigationAction::Down => {
            if let Some(index) = cursor_index {
                if index + 1 < row_count {
                    select_folder_cursor_index(ui, shared, index + 1);
                }
            } else if row_count > 0 {
                select_folder_cursor_index(ui, shared, 0);
            }
        }
        FolderNavigationAction::Home => {
            if row_count > 0 {
                select_folder_cursor_index(ui, shared, 0);
            }
        }
        FolderNavigationAction::End => {
            if row_count > 0 {
                select_folder_cursor_index(ui, shared, row_count - 1);
            }
        }
        FolderNavigationAction::Left => {
            if let Some(index) = cursor_index {
                let Some(row) = shared.folder.borrow().row(index) else {
                    return true;
                };
                if row.is_dir && row.expanded {
                    toggle_folder_row(ui, shared, index as i32);
                    focus_folder_tree_if_visible(ui, shared);
                    return true;
                }
                let Some(parent) = row.path.parent() else {
                    return true;
                };
                let parent_index = shared
                    .folder
                    .borrow()
                    .find_row_index(|candidate| candidate.is_dir && candidate.path == parent);
                if let Some(parent_index) = parent_index {
                    select_folder_cursor_index(ui, shared, parent_index);
                }
            }
        }
        FolderNavigationAction::Right => {
            if let Some(index) = cursor_index {
                let Some(row) = shared.folder.borrow().row(index) else {
                    return true;
                };
                if row.is_dir && !row.expanded {
                    toggle_folder_row(ui, shared, index as i32);
                    focus_folder_tree_if_visible(ui, shared);
                    return true;
                }
                if row.is_dir && row.expanded && index + 1 < row_count {
                    let next_is_child = shared
                        .folder
                        .borrow()
                        .row(index + 1)
                        .is_some_and(|next| next.depth > row.depth);
                    if next_is_child {
                        select_folder_cursor_index(ui, shared, index + 1);
                    }
                }
            } else if row_count > 0 {
                select_folder_cursor_index(ui, shared, 0);
            }
        }
        FolderNavigationAction::Activate => {
            if is_root {
                open_root_folder_note(ui, shared);
                focus_folder_tree_if_visible(ui, shared);
            } else if let Some(index) = cursor_index {
                activate_folder_row(ui, shared, index as i32);
                focus_folder_tree_if_visible(ui, shared);
            } else if row_count > 0 && select_folder_cursor_index(ui, shared, 0) {
                activate_folder_row(ui, shared, 0);
                focus_folder_tree_if_visible(ui, shared);
            }
        }
        FolderNavigationAction::Toggle => {
            if let Some(index) = cursor_index {
                let is_dir = shared
                    .folder
                    .borrow()
                    .row(index)
                    .is_some_and(|row| row.is_dir);
                if is_dir {
                    toggle_folder_row(ui, shared, index as i32);
                    focus_folder_tree_if_visible(ui, shared);
                }
            }
        }
        FolderNavigationAction::Rename => {
            if let Some(index) = cursor_index
                && let Some(row) = shared.folder.borrow().row(index)
            {
                shared.folder_keyboard_flow.set(true);
                show_rename_dialog(ui, shared, row.path, row.is_dir);
            }
        }
        FolderNavigationAction::OpenMenu => {
            open_folder_menu_from_keyboard(ui, shared);
        }
        FolderNavigationAction::Leave => {}
    }
    true
}
/// Route Ctrl+C/X/V and Delete to the selected file-tree node while the tree
/// FocusScope owns the keyboard. Slint reports modifier key presses as private
/// control characters before the actual chord key (for example Control
/// `\u{11}` then `v`); those events must not leave the tree focus.
pub(crate) fn is_modifier_key(text: &str) -> bool {
    matches!(
        text,
        "\u{10}"
            | "\u{11}"
            | "\u{12}"
            | "\u{13}"
            | "\u{14}"
            | "\u{15}"
            | "\u{16}"
            | "\u{17}"
            | "\u{18}"
    )
}
/// Any key other than the tree shortcuts and navigation keys leaves tree focus
/// and is replayed through the normal editor path, preserving both typing after
/// a tree click and the existing window shortcuts.
pub(crate) fn forward_folder_tree_key_to_editor(
    ui: &AppWindow,
    shared: &Shared,
    ime_timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    clear_folder_selection(shared);
    ui.set_folder_root_cursor(false);
    ui.invoke_focus_editor();
    let handled = handle_editor_key_event(ui, shared, ime_timer, text, control, shift, alt);
    if !handled && !control && !alt {
        // Let the focused hidden TextInput apply the key natively (printable
        // text, native line editing) now that it owns focus again.
        #[cfg(target_os = "linux")]
        let previous = shared.ime.emitting_commit.replace(true);
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        #[cfg(target_os = "linux")]
        shared.ime.emitting_commit.set(previous);
    }
    true
}
pub(crate) fn handle_folder_tree_key_event(
    ui: &AppWindow,
    shared: &Shared,
    ime_timer: &Rc<Timer>,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if text.is_empty() || is_modifier_key(text) {
        return false;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if let Some(action) = folder_navigation_action(text, control, shift, alt)
        && handle_folder_tree_navigation(ui, shared, action)
    {
        return true;
    }
    let Some(action) = folder_shortcut_action(text, control, shift, alt) else {
        return forward_folder_tree_key_to_editor(ui, shared, ime_timer, text, control, shift, alt);
    };
    let Some(target) = shared.folder_selection.borrow().clone() else {
        return forward_folder_tree_key_to_editor(ui, shared, ime_timer, text, control, shift, alt);
    };
    match action {
        FolderShortcutAction::Copy => {
            perform_folder_clipboard(ui, shared, target, file_ops::ClipboardAction::Copy);
        }
        FolderShortcutAction::Cut => {
            perform_folder_clipboard(ui, shared, target, file_ops::ClipboardAction::Cut);
        }
        FolderShortcutAction::Paste => perform_folder_paste(ui, shared, target),
        // Reuse the context-menu delete flow so dirty checks, the trash
        // confirmation dialog, tab closing and parent demotion stay in one path.
        FolderShortcutAction::Delete => {
            shared.folder_keyboard_flow.set(false);
            request_folder_delete(ui, shared, target);
            if ui.get_folder_delete_visible() {
                shared.folder_keyboard_flow.set(true);
                return true;
            }
        }
    }
    focus_folder_tree_if_visible(ui, shared);
    true
}
/// Reveal the active file and rebuild the tree so its row exists.
///
/// This is the model half of the header's locate action; it works regardless
/// of the tab-switch setting. A missing workspace, an untitled tab, a path
/// outside the workspace, and a target without a visible row all report a
/// distinct error so the caller can show a useful notice instead of silently
/// doing nothing.
pub(crate) fn folder_locate_target(shared: &Shared) -> Result<PathBuf, FolderLocateError> {
    let Some(path) = shared.tabs.borrow().active().path().map(Path::to_path_buf) else {
        return Err(FolderLocateError::Untitled);
    };
    let (root, document_mode) = {
        let folder = shared.folder.borrow();
        let Some(root) = folder.root().map(Path::to_path_buf) else {
            return Err(FolderLocateError::NoWorkspace);
        };
        (root, folder.is_document_mode())
    };
    let target = if document_mode {
        folder_node_for_document(&path).unwrap_or(path)
    } else {
        path
    };
    if !paths::is_within(&target, &root) {
        return Err(FolderLocateError::OutsideWorkspace);
    }
    Ok(target)
}
#[cfg(test)]
pub(crate) fn prepare_folder_locate(shared: &Shared) -> Result<usize, FolderLocateError> {
    folder_locate_target(shared)?;
    reveal_active_file(shared);
    refresh_folder_active(shared, true).ok_or(FolderLocateError::NoVisibleRow)
}
/// Fold the closest expanded directory above the active document.
///
/// The tree walks at most one level per call, so consecutive clicks keep
/// folding parents until the top-level folder row is collapsed. The bridge only
/// translates the tree outcome into a user-facing notice; it never reimplements
/// the ancestor walk.
pub(crate) fn prepare_folder_collapse(shared: &Shared) -> Result<PathBuf, FolderCollapseError> {
    let Some(path) = shared.tabs.borrow().active().path().map(Path::to_path_buf) else {
        return Err(FolderCollapseError::Untitled);
    };
    match shared.folder.borrow_mut().collapse_active_directory(&path) {
        ActiveDirectoryCollapse::Collapsed(path) => Ok(path),
        ActiveDirectoryCollapse::NoWorkspace => Err(FolderCollapseError::NoWorkspace),
        ActiveDirectoryCollapse::OutsideWorkspace => Err(FolderCollapseError::OutsideWorkspace),
        ActiveDirectoryCollapse::NothingExpanded => Err(FolderCollapseError::NothingExpanded),
    }
}
/// Header action: collapse the active document's directory, then its parents.
pub(crate) fn collapse_active_folder_directory(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    match prepare_folder_collapse(shared) {
        Ok(_) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => set_transient_error(ui, shared, error.message()),
    }
    ui.invoke_focus_editor();
}
