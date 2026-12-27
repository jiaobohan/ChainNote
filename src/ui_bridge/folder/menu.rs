//! Folder tree context menu commands and keyboard menus.

use super::*;
pub(crate) fn show_folder_row_menu(
    ui: &AppWindow,
    shared: &Shared,
    index: i32,
    x: f32,
    y: f32,
    from_keyboard: bool,
) {
    shared.folder_keyboard_flow.set(false);
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(row) = shared.folder.borrow().row(index) else {
        return;
    };
    let has_open_tab = if row.is_dir {
        folder_note_path(&row.path)
            .is_some_and(|note| shared.tabs.borrow().find_tab_by_path(&note).is_some())
    } else {
        shared.tabs.borrow().find_tab_by_path(&row.path).is_some()
    };
    // Use the same rule as `create_child_note`: attachments and dot-prefixed
    // notes (reserved folder-note namespace) have no folder target.
    let can_create_child = row.is_dir || file_ops::note_folder_path(&row.path).is_some();
    let can_paste =
        has_file_paste_source(shared) && folder_paste_target(&row.path, row.is_dir).is_some();
    let menu_target = FolderMenuTarget {
        path: row.path.clone(),
        is_dir: row.is_dir,
        is_root: false,
    };
    set_folder_selection(shared, menu_target.clone());
    *shared.folder_menu_target.borrow_mut() = Some(menu_target);
    *shared.folder_context_key.borrow_mut() = Some(row.path);
    ui.set_folder_menu_on_file(!row.is_dir);
    ui.set_folder_menu_on_dir(row.is_dir);
    ui.set_folder_menu_on_node(true);
    ui.set_folder_menu_on_root(false);
    ui.set_folder_menu_has_open_tab(has_open_tab);
    ui.set_folder_menu_can_create_child(can_create_child);
    ui.set_folder_menu_can_paste(can_paste);
    ui.set_folder_menu_x(x.max(0.0));
    ui.set_folder_menu_y(y.max(0.0));
    ui.set_folder_menu_visible(true);
    wysiwyg::dismiss_context_menu(ui, shared);
    refresh_folder_context(shared);
    shared.folder_keyboard_flow.set(from_keyboard);
    ui.set_folder_menu_selected(if from_keyboard {
        folder_menu_commands(ui)
            .first()
            .map_or(-1, |command| *command as i32)
    } else {
        -1
    });
    ui.invoke_focus_folder_menu();
}
pub(crate) fn show_folder_empty_menu(
    ui: &AppWindow,
    shared: &Shared,
    x: f32,
    y: f32,
    from_keyboard: bool,
) {
    shared.folder_keyboard_flow.set(false);
    if shared.tabs.borrow().is_closing() || ui.get_folder_menu_visible() {
        return;
    }
    let Some(root) = shared.folder.borrow().root().map(Path::to_path_buf) else {
        return;
    };
    let has_open_tab = folder_note_path(&root)
        .is_some_and(|note| shared.tabs.borrow().find_tab_by_path(&note).is_some());
    let can_paste = has_file_paste_source(shared);
    let menu_target = FolderMenuTarget {
        path: root,
        is_dir: true,
        is_root: true,
    };
    set_folder_selection(shared, menu_target.clone());
    *shared.folder_menu_target.borrow_mut() = Some(menu_target);
    shared.folder_context_key.borrow_mut().take();
    ui.set_folder_menu_on_file(false);
    ui.set_folder_menu_on_dir(false);
    ui.set_folder_menu_on_node(false);
    ui.set_folder_menu_on_root(true);
    ui.set_folder_menu_has_open_tab(has_open_tab);
    ui.set_folder_menu_can_create_child(true);
    ui.set_folder_menu_can_paste(can_paste);
    ui.set_folder_menu_x(x.max(0.0));
    ui.set_folder_menu_y(y.max(0.0));
    ui.set_folder_menu_visible(true);
    wysiwyg::dismiss_context_menu(ui, shared);
    refresh_folder_context(shared);
    shared.folder_keyboard_flow.set(from_keyboard);
    ui.set_folder_menu_selected(if from_keyboard {
        folder_menu_commands(ui)
            .first()
            .map_or(-1, |command| *command as i32)
    } else {
        -1
    });
    ui.invoke_focus_folder_menu();
}
pub(crate) fn dismiss_folder_menu(ui: &AppWindow, shared: &Shared) {
    let had_menu = ui.get_folder_menu_visible()
        || shared.folder_menu_target.borrow().is_some()
        || shared.folder_context_key.borrow().is_some();
    shared.folder_menu_target.borrow_mut().take();
    ui.set_folder_menu_visible(false);
    ui.set_folder_menu_selected(-1);
    if shared.folder_context_key.borrow_mut().take().is_some() {
        refresh_folder_context(shared);
    }
    if had_menu {
        finish_folder_keyboard_flow(ui, shared);
    } else {
        shared.folder_keyboard_flow.set(false);
    }
}
pub(crate) fn take_folder_target(ui: &AppWindow, shared: &Shared) -> Option<FolderMenuTarget> {
    let target = shared.folder_menu_target.borrow_mut().take();
    ui.set_folder_menu_visible(false);
    ui.set_folder_menu_selected(-1);
    if shared.folder_context_key.borrow_mut().take().is_some() {
        refresh_folder_context(shared);
    }
    if target.is_none() {
        ui.invoke_focus_editor();
    }
    target
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum FolderMenuCommand {
    Open = 0,
    NewChild = 1,
    NewSibling = 2,
    Copy = 3,
    Cut = 4,
    Paste = 5,
    OpenExternal = 6,
    Reveal = 7,
    CopyPath = 8,
    CopyRelativePath = 9,
    Refresh = 10,
    Rename = 11,
    Delete = 12,
    CloseTab = 13,
}
/// Enabled folder-menu commands in visual order. The integer values match the
/// `folder-menu-selected` comparisons in `ui/overlays/folder-menu.slint`.
pub(crate) fn folder_menu_commands(ui: &AppWindow) -> Vec<FolderMenuCommand> {
    let mut commands = Vec::new();
    if ui.get_folder_menu_on_node() {
        commands.push(FolderMenuCommand::Open);
        if ui.get_folder_menu_can_create_child() {
            commands.push(FolderMenuCommand::NewChild);
        }
        commands.push(FolderMenuCommand::NewSibling);
        commands.extend([FolderMenuCommand::Copy, FolderMenuCommand::Cut]);
        if ui.get_folder_menu_can_paste() {
            commands.push(FolderMenuCommand::Paste);
        }
        commands.extend([
            FolderMenuCommand::OpenExternal,
            FolderMenuCommand::Reveal,
            FolderMenuCommand::CopyPath,
            FolderMenuCommand::CopyRelativePath,
            FolderMenuCommand::Refresh,
            FolderMenuCommand::Rename,
            FolderMenuCommand::Delete,
        ]);
        if ui.get_folder_menu_has_open_tab() {
            commands.push(FolderMenuCommand::CloseTab);
        }
    } else if ui.get_folder_menu_on_root() {
        commands.push(FolderMenuCommand::Open);
        commands.push(FolderMenuCommand::NewChild);
        if ui.get_folder_menu_can_paste() {
            commands.push(FolderMenuCommand::Paste);
        }
        commands.extend([
            FolderMenuCommand::OpenExternal,
            FolderMenuCommand::Reveal,
            FolderMenuCommand::CopyPath,
            FolderMenuCommand::CopyRelativePath,
            FolderMenuCommand::Refresh,
        ]);
        if ui.get_folder_menu_has_open_tab() {
            commands.push(FolderMenuCommand::CloseTab);
        }
    }
    commands
}
pub(crate) fn execute_folder_menu_command(
    ui: &AppWindow,
    shared: &Shared,
    command: FolderMenuCommand,
) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    ui.set_folder_menu_visible(false);
    ui.set_folder_menu_selected(-1);
    match command {
        FolderMenuCommand::Open => folder_context_open(ui, shared),
        FolderMenuCommand::NewChild => {
            folder_context_new(ui, shared, FolderNameAction::CreateChild)
        }
        FolderMenuCommand::NewSibling => {
            folder_context_new(ui, shared, FolderNameAction::CreateSibling)
        }
        FolderMenuCommand::Copy => {
            folder_context_clipboard(ui, shared, file_ops::ClipboardAction::Copy)
        }
        FolderMenuCommand::Cut => {
            folder_context_clipboard(ui, shared, file_ops::ClipboardAction::Cut)
        }
        FolderMenuCommand::Paste => folder_context_paste(ui, shared),
        FolderMenuCommand::OpenExternal => folder_context_open_external(ui, shared),
        FolderMenuCommand::Reveal => folder_context_reveal(ui, shared),
        FolderMenuCommand::CopyPath => folder_context_copy_path(ui, shared, false),
        FolderMenuCommand::CopyRelativePath => folder_context_copy_path(ui, shared, true),
        FolderMenuCommand::Refresh => folder_context_refresh(ui, shared),
        FolderMenuCommand::Rename => folder_context_rename(ui, shared),
        FolderMenuCommand::Delete => folder_context_delete(ui, shared),
        FolderMenuCommand::CloseTab => folder_context_close_tab(ui, shared),
    }
    finish_folder_keyboard_flow(ui, shared);
}
pub(crate) fn handle_folder_menu_key_event(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if !ui.get_folder_menu_visible() {
        return false;
    }
    if shared.tabs.borrow().is_closing() {
        return true;
    }
    if control || shift || alt {
        return false;
    }
    let commands = folder_menu_commands(ui);
    if commands.is_empty() {
        return false;
    }
    let selected = ui.get_folder_menu_selected();
    let current = commands
        .iter()
        .position(|command| *command as i32 == selected);
    match text {
        "\u{F700}" => {
            let index = match current {
                None | Some(0) => commands.len() - 1,
                Some(index) => index - 1,
            };
            ui.set_folder_menu_selected(commands[index] as i32);
            true
        }
        "\u{F701}" => {
            let index = match current {
                None => 0,
                Some(index) => (index + 1) % commands.len(),
            };
            ui.set_folder_menu_selected(commands[index] as i32);
            true
        }
        "\u{F729}" => {
            ui.set_folder_menu_selected(commands[0] as i32);
            true
        }
        "\u{F72B}" => {
            let last = commands.len() - 1;
            ui.set_folder_menu_selected(commands[last] as i32);
            true
        }
        "\u{000a}" => {
            if let Some(command) = current.map(|index| commands[index]) {
                execute_folder_menu_command(ui, shared, command);
            } else {
                ui.set_folder_menu_selected(commands[0] as i32);
            }
            true
        }
        _ => false,
    }
}
pub(crate) fn folder_tree_dialog_open(ui: &AppWindow) -> bool {
    ui.get_folder_name_visible() || ui.get_folder_delete_visible() || ui.get_folder_move_visible()
}
pub(crate) fn open_folder_menu_from_keyboard(ui: &AppWindow, shared: &Shared) -> bool {
    if shared.tabs.borrow().is_closing() {
        return false;
    }
    let Some(target) = shared.folder_selection.borrow().clone() else {
        return false;
    };
    if target.is_root {
        let x = ui.get_folder_root_x();
        let y = ui.get_folder_root_bottom_y();
        show_folder_empty_menu(ui, shared, x, y, true);
        return true;
    }
    let Some(index) = ({
        let folder = shared.folder.borrow();
        folder_row_index_for_path(&folder, &target.path)
    }) else {
        return false;
    };
    ensure_folder_row_published(shared, index);
    if let Ok(row) = i32::try_from(index) {
        ui.invoke_ensure_folder_row_visible(row);
    }
    let row_height = ui.get_folder_row_height();
    let list_y = ui.get_folder_view_y();
    let content_y = ui.get_folder_view_content_y();
    let visible_height = ui.get_folder_view_visible_height();
    let row_top = list_y + content_y + index as f32 * row_height;
    let min_y = list_y;
    let max_y = (list_y + visible_height - row_height).max(min_y);
    let y = row_top.clamp(min_y, max_y) + row_height;
    let x = ui.get_folder_view_x() + 32.0;
    show_folder_row_menu(ui, shared, index as i32, x, y, true);
    true
}
