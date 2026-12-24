//! Folder file operations, clipboard, drag/move and dialogs.

use super::*;
pub(crate) fn folder_context_refresh(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let _ = take_folder_target(ui, shared);
    refresh_workspace_folder_async(ui, shared);
}
pub(crate) fn folder_context_open(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    if target.is_dir {
        if let Some(note) = folder_note_path(&target.path) {
            open_node_path(ui, shared, &note, true);
        } else {
            ui.invoke_focus_editor();
        }
    } else {
        open_folder_file(ui, shared, &target.path);
    }
}
pub(crate) fn folder_context_open_external(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    if let Err(error) = opener::open_local_path(&target.path) {
        set_folder_error(ui, shared, error.user_message());
    } else {
        ui.invoke_focus_editor();
    }
}
pub(crate) fn folder_context_reveal(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    let result = if target.is_dir {
        reveal::open_folder(&target.path)
    } else {
        reveal::show_in_folder(&target.path)
    };
    if let Err(error) = result {
        set_folder_error(ui, shared, error.user_message());
    } else {
        ui.invoke_focus_editor();
    }
}
pub(crate) fn folder_context_copy_path(ui: &AppWindow, shared: &Shared, relative: bool) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    let text = if relative {
        if target.is_root {
            ".".to_owned()
        } else {
            let root = shared.folder.borrow().root().map(Path::to_path_buf);
            match root
                .as_deref()
                .and_then(|root| relative_path_text(root, &target.path))
            {
                Some(text) => text,
                None => {
                    set_folder_error(
                        ui,
                        shared,
                        i18n::tr("Could not compute a relative path.").to_owned(),
                    );
                    return;
                }
            }
        }
    } else {
        target.path.display().to_string()
    };
    set_clipboard_text(&text);
    ui.invoke_focus_editor();
}
pub(crate) fn folder_context_clipboard(
    ui: &AppWindow,
    shared: &Shared,
    action: file_ops::ClipboardAction,
) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    perform_folder_clipboard(ui, shared, target, action);
}
pub(crate) fn perform_folder_clipboard(
    ui: &AppWindow,
    shared: &Shared,
    target: FolderMenuTarget,
    action: file_ops::ClipboardAction,
) {
    if target.is_root {
        ui.invoke_focus_editor();
        return;
    }
    match file_ops::clipboard_entry(&target.path, action) {
        Ok(entry) => {
            if let Some(error) = capture_internal_file_clipboard(shared, entry) {
                set_folder_error(ui, shared, error);
            } else {
                ui.invoke_focus_editor();
            }
        }
        Err(error) => set_folder_error(ui, shared, error.user_message()),
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FilePasteSource {
    Internal(file_ops::FileClipboard),
    System(Vec<PathBuf>),
}
pub(crate) fn current_system_file_list() -> Option<Vec<PathBuf>> {
    platform_clipboard::read_file_list()
        .ok()
        .filter(|files| !files.is_empty())
}
pub(crate) fn has_file_paste_source(shared: &Shared) -> bool {
    shared.file_clipboard.borrow().is_some() || current_system_file_list().is_some()
}
pub(crate) fn capture_internal_file_clipboard(
    shared: &Shared,
    entry: file_ops::FileClipboard,
) -> Option<String> {
    capture_internal_file_clipboard_with(
        shared,
        entry,
        platform_clipboard::write_file_list,
        current_system_file_list,
    )
}
/// Capture an in-app Copy/Cut entry. Only Copy publishes a system file list;
/// Cut remains an in-process operation because system cut semantics require
/// platform-specific markers and source-file move handling. The system list
/// is read back after a write so the snapshot matches what paste observes.
pub(crate) fn capture_internal_file_clipboard_with(
    shared: &Shared,
    entry: file_ops::FileClipboard,
    write_system: impl FnOnce(&[PathBuf]) -> Result<(), platform_clipboard::FileClipboardError>,
    read_system: impl FnOnce() -> Option<Vec<PathBuf>>,
) -> Option<String> {
    let publish = entry.action == file_ops::ClipboardAction::Copy;
    let source = entry.source.clone();
    *shared.file_clipboard.borrow_mut() = Some(entry);
    let write_error = if publish {
        write_system(std::slice::from_ref(&source))
            .err()
            .map(|error| error.user_message())
    } else {
        None
    };
    *shared.os_file_clipboard_snapshot.borrow_mut() = read_system();
    write_error
}
pub(crate) fn clear_internal_file_clipboard(shared: &Shared) {
    shared.file_clipboard.borrow_mut().take();
    shared.os_file_clipboard_snapshot.borrow_mut().take();
}
pub(crate) fn choose_file_paste_source(
    internal: Option<file_ops::FileClipboard>,
    snapshot: Option<&[PathBuf]>,
    system: Option<Vec<PathBuf>>,
) -> Option<FilePasteSource> {
    match system {
        Some(files) if internal.is_some() && snapshot == Some(files.as_slice()) => {
            internal.map(FilePasteSource::Internal)
        }
        Some(files) => Some(FilePasteSource::System(files)),
        None => internal.map(FilePasteSource::Internal),
    }
}
pub(crate) fn resolve_file_paste_source(shared: &Shared) -> Option<FilePasteSource> {
    let internal = shared.file_clipboard.borrow().clone();
    let snapshot = shared.os_file_clipboard_snapshot.borrow().clone();
    let system = current_system_file_list();
    choose_file_paste_source(internal, snapshot.as_deref(), system)
}
pub(crate) fn folder_context_paste(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    perform_folder_paste(ui, shared, target);
}
pub(crate) fn perform_folder_paste(ui: &AppWindow, shared: &Shared, target: FolderMenuTarget) {
    let Some(paste_target) = folder_paste_target(&target.path, target.is_dir) else {
        ui.invoke_focus_editor();
        return;
    };
    let Some(source) = resolve_file_paste_source(shared) else {
        ui.invoke_focus_editor();
        return;
    };
    if matches!(&source, FilePasteSource::System(_)) {
        clear_internal_file_clipboard(shared);
    }
    match paste_target {
        FolderPasteTarget::Directory(target_dir) => match source {
            FilePasteSource::Internal(clipboard) => {
                match file_ops::paste_entry(&clipboard, &target_dir) {
                    Ok(pasted) => apply_pasted_entry(ui, shared, &clipboard, &pasted),
                    Err(error) => set_folder_error(ui, shared, error.user_message()),
                }
            }
            FilePasteSource::System(sources) => {
                match file_ops::paste_copies(&sources, &target_dir) {
                    Ok(paths) => apply_copied_paths(ui, shared, &paths),
                    Err(error) => set_folder_error(ui, shared, error.user_message()),
                }
            }
        },
        FolderPasteTarget::NoteFile(target_note) => {
            if let Some(note) = file_ops::note_folder_path(&target_note)
                .and_then(|folder| folder_note_path(&folder))
                && paths::path_key(&note) != paths::path_key(&target_note)
                && shared.tabs.borrow().find_tab_by_path(&note).is_some()
            {
                set_folder_error(
                    ui,
                    shared,
                    i18n::tr(
                        "The target folder note is already open in a tab; close it before creating a child node.",
                    )
                    .to_owned(),
                );
                return;
            }
            match source {
                FilePasteSource::Internal(clipboard) => {
                    match file_ops::paste_into_note(&clipboard, &target_note) {
                        Ok(pasted) => apply_pasted_note_child(ui, shared, &clipboard, &pasted),
                        Err(error) => set_folder_error(ui, shared, error.user_message()),
                    }
                }
                FilePasteSource::System(sources) => {
                    match file_ops::paste_copies_into_note(&sources, &target_note) {
                        Ok(pasted) => apply_pasted_note_copies(ui, shared, &pasted),
                        Err(error) => set_folder_error(ui, shared, error.user_message()),
                    }
                }
            }
        }
    }
}
pub(crate) fn clear_file_clipboard_if_matching(
    shared: &Shared,
    clipboard: &file_ops::FileClipboard,
) {
    let mut current = shared.file_clipboard.borrow_mut();
    if current.as_ref() == Some(clipboard) {
        *current = None;
        shared.os_file_clipboard_snapshot.borrow_mut().take();
    }
}
pub(crate) fn apply_copied_paths(ui: &AppWindow, shared: &Shared, paths: &[PathBuf]) {
    for path in paths {
        shared.folder.borrow_mut().reveal(path);
    }
    let mut dirs = Vec::new();
    for path in paths {
        push_parent_dir(&mut dirs, path);
    }
    refresh_workspace_paths(ui, shared, &dirs);
    save_session(ui, shared);
    ui.invoke_focus_editor();
}
pub(crate) fn apply_pasted_entry(
    ui: &AppWindow,
    shared: &Shared,
    clipboard: &file_ops::FileClipboard,
    pasted: &file_ops::PastedEntry,
) {
    if pasted.action == file_ops::ClipboardAction::Cut {
        clear_file_clipboard_if_matching(shared, clipboard);
        apply_moved_entry(ui, shared, &clipboard.source, &pasted.path, pasted.is_dir);
    } else {
        apply_copied_paths(ui, shared, std::slice::from_ref(&pasted.path));
    }
}
pub(crate) fn apply_pasted_note_child(
    ui: &AppWindow,
    shared: &Shared,
    clipboard: &file_ops::FileClipboard,
    pasted: &file_ops::PastedNoteChild,
) {
    if pasted.action == file_ops::ClipboardAction::Cut {
        clear_file_clipboard_if_matching(shared, clipboard);
    }
    let moved = (pasted.action == file_ops::ClipboardAction::Cut).then_some((
        clipboard.source.as_path(),
        pasted.path.as_path(),
        pasted.is_dir,
    ));
    apply_pasted_note_paths(
        ui,
        shared,
        &pasted.target_note,
        &pasted.note,
        std::slice::from_ref(&pasted.path),
        moved,
    );
}
pub(crate) fn apply_pasted_note_copies(
    ui: &AppWindow,
    shared: &Shared,
    pasted: &file_ops::PastedNoteCopies,
) {
    apply_pasted_note_paths(
        ui,
        shared,
        &pasted.target_note,
        &pasted.note,
        &pasted.paths,
        None,
    );
}
pub(crate) fn apply_pasted_note_paths(
    ui: &AppWindow,
    shared: &Shared,
    target_note: &Path,
    note: &Path,
    pasted_paths: &[PathBuf],
    moved: Option<(&Path, &Path, bool)>,
) {
    if let Some(folder) = note.parent() {
        set_folder_selection(
            shared,
            FolderMenuTarget {
                path: folder.to_path_buf(),
                is_dir: true,
                is_root: false,
            },
        );
    }
    let old_active = shared.tabs.borrow().path().map(Path::to_path_buf);
    shared.tabs.borrow_mut().rename_paths(target_note, note);
    shared
        .tabs
        .borrow_mut()
        .sync_node_move_references(target_note, note);
    let mut warning = None;
    let mut demoted = None;
    if let Some((source, destination, is_dir)) = moved {
        shared.tabs.borrow_mut().rename_paths(source, destination);
        if is_dir {
            shared
                .folder
                .borrow_mut()
                .rebase_expanded(source, destination);
        }
        demoted = demote_source_parent_after_move(shared, source, &mut warning);
    }
    let mut dirs = Vec::new();
    push_parent_dir(&mut dirs, target_note);
    if let Some(folder) = note.parent() {
        push_dir(&mut dirs, folder);
    }
    for path in pasted_paths {
        push_parent_dir(&mut dirs, path);
    }
    if let Some((source, destination, _)) = moved {
        push_parent_dir(&mut dirs, source);
        if let Some(grandparent) = source.parent().and_then(Path::parent) {
            push_dir(&mut dirs, grandparent);
        }
        push_parent_dir(&mut dirs, destination);
    }
    refresh_workspace_paths(ui, shared, &dirs);
    // The folder may have been created or adopted by this promotion, so
    // expand and reveal pasted children after the tree has rescanned.
    for path in pasted_paths {
        shared.folder.borrow_mut().reveal(path);
    }
    refresh_folder(ui, shared);
    refresh_tabs(ui, shared);
    refresh_recent(shared);
    refresh_ui_status(ui, shared);

    let promoted_active = old_active
        .as_deref()
        .is_some_and(|path| paths::path_key(path) == paths::path_key(target_note));
    let demoted_active = demoted.as_ref().is_some_and(|demoted| {
        shared
            .tabs
            .borrow()
            .path()
            .is_some_and(|path| paths::path_key(path) == paths::path_key(&demoted.restored))
    });
    let moved_active = moved.is_some_and(|(source, _, _)| {
        old_active
            .as_deref()
            .is_some_and(|path| paths::is_within(path, source))
    });
    if (promoted_active || demoted_active)
        || (moved_active && shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg)
    {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    }
    schedule_recovery(ui, shared);
    save_session(ui, shared);
    if let Some(warning) = warning {
        set_folder_error(ui, shared, warning);
    } else {
        ui.invoke_focus_editor();
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderPasteTarget {
    Directory(PathBuf),
    NoteFile(PathBuf),
}
/// Resolve a Paste menu action for a file-tree context target.
///
/// Folder nodes (including the workspace root) paste into themselves. A
/// promotable Markdown file node pastes as its child (promoting the file to a
/// folder node); other leaf files fall back to their containing directory.
pub(crate) fn folder_paste_target(path: &Path, is_dir: bool) -> Option<FolderPasteTarget> {
    if is_dir {
        Some(FolderPasteTarget::Directory(path.to_path_buf()))
    } else if file_ops::note_folder_path(path).is_some() {
        Some(FolderPasteTarget::NoteFile(path.to_path_buf()))
    } else {
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| FolderPasteTarget::Directory(parent.to_path_buf()))
    }
}
pub(crate) fn folder_context_new(ui: &AppWindow, shared: &Shared, action: FolderNameAction) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    show_folder_new_dialog(ui, shared, action, target);
}
pub(crate) fn show_folder_new_dialog(
    ui: &AppWindow,
    shared: &Shared,
    action: FolderNameAction,
    target: FolderMenuTarget,
) {
    if action == FolderNameAction::CreateChild {
        if !target.is_dir && file_ops::note_folder_path(&target.path).is_none() {
            return;
        }
    } else if action == FolderNameAction::CreateSibling {
        if target.is_root || target.path.parent().is_none() {
            return;
        }
    } else if !target.is_dir {
        return;
    }
    let location = if action == FolderNameAction::CreateChild {
        if target.is_dir {
            folder_location_text(shared, &target.path)
        } else {
            target
                .path
                .parent()
                .map(|parent| folder_location_text(shared, parent))
                .unwrap_or_default()
        }
    } else if action == FolderNameAction::CreateSibling {
        target
            .path
            .parent()
            .map(|parent| folder_location_text(shared, parent))
            .unwrap_or_default()
    } else {
        folder_location_text(shared, &target.path)
    };
    let (kind, title, subtitle, label, hint, value, suffix, confirm) = match action {
        FolderNameAction::CreateFile => (
            0,
            i18n::tr("New file").to_owned(),
            i18n::tr("Create a new Markdown note").to_owned(),
            i18n::tr("Node title").to_owned(),
            i18n::tr(
                "Enter a title only; a .md file will be created and existing files will not be overwritten.",
            )
            .to_owned(),
            i18n::tr("Untitled").to_owned(),
            node_title::DEFAULT_NOTE_SUFFIX.to_owned(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::CreateChild => (
            0,
            i18n::tr("New child node").to_owned(),
            i18n::tr("Create a Markdown child node for the current node").to_owned(),
            i18n::tr("Node title").to_owned(),
            i18n::tr(
                "Enter a title only; a .md child node will be created and existing files will not be overwritten.",
            )
            .to_owned(),
            i18n::tr("Untitled").to_owned(),
            node_title::DEFAULT_NOTE_SUFFIX.to_owned(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::CreateSibling => (
            0,
            i18n::tr("New sibling node").to_owned(),
            i18n::tr("Create a Markdown node at the current node's level").to_owned(),
            i18n::tr("Node title").to_owned(),
            i18n::tr(
                "Enter a title only; a .md sibling node will be created and existing files will not be overwritten.",
            )
            .to_owned(),
            i18n::tr("Untitled").to_owned(),
            node_title::DEFAULT_NOTE_SUFFIX.to_owned(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::CreateFolder => (
            1,
            i18n::tr("New folder").to_owned(),
            i18n::tr("Create a folder for organizing notes").to_owned(),
            i18n::tr("Folder name").to_owned(),
            i18n::tr(
                "Existing folders will not be overwritten; the name cannot contain path separators.",
            )
            .to_owned(),
            i18n::tr("New folder").to_owned(),
            String::new(),
            i18n::tr("Create").to_owned(),
        ),
        FolderNameAction::Rename => return,
    };
    let parent = if action == FolderNameAction::CreateSibling {
        target
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| target.path.clone())
    } else {
        target.path
    };
    *shared.pending_folder_name.borrow_mut() = Some(PendingFolderName {
        action,
        parent,
        old_path: None,
        is_dir: action == FolderNameAction::CreateFolder,
        suffix: matches!(
            action,
            FolderNameAction::CreateFile
                | FolderNameAction::CreateChild
                | FolderNameAction::CreateSibling
        )
        .then(|| node_title::DEFAULT_NOTE_SUFFIX.to_owned()),
    });
    show_folder_name_dialog(
        ui,
        FolderNameDialog {
            kind,
            title,
            subtitle,
            location,
            label,
            hint,
            value,
            suffix,
            confirm,
        },
    );
}
pub(crate) fn folder_context_rename(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    if target.is_root {
        return;
    }
    show_rename_dialog(ui, shared, target.path, target.is_dir);
}
/// Open the shared name dialog for an in-place file or folder rename.
pub(crate) fn show_rename_dialog(ui: &AppWindow, shared: &Shared, path: PathBuf, is_dir: bool) {
    let Some(parent) = path.parent().map(Path::to_path_buf) else {
        return;
    };
    let value = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let suffix = (!is_dir).then(|| node_title::note_suffix(&value)).flatten();
    let title = suffix
        .and_then(|suffix| value.strip_suffix(suffix))
        .unwrap_or(&value)
        .to_owned();
    let location = folder_location_text(shared, &parent);
    let subtitle = i18n::trf("Rename “{title}”", &[("title", title.clone())]);
    let label = if suffix.is_some() {
        i18n::tr("Node title").to_owned()
    } else {
        i18n::tr("New name").to_owned()
    };
    let hint = suffix.map_or_else(
        || {
            i18n::tr("Only the name changes; content, location, and open tabs stay the same.")
                .to_owned()
        },
        |suffix| {
            i18n::trf(
                "Only the node title changes; the {suffix} extension stays the same.",
                &[("suffix", suffix.to_owned())],
            )
        },
    );
    *shared.pending_folder_name.borrow_mut() = Some(PendingFolderName {
        action: FolderNameAction::Rename,
        parent,
        old_path: Some(path),
        is_dir,
        suffix: suffix.map(str::to_owned),
    });
    show_folder_name_dialog(
        ui,
        FolderNameDialog {
            kind: 2,
            title: i18n::tr("Rename").to_owned(),
            subtitle,
            location,
            label,
            hint,
            value: title,
            suffix: suffix.unwrap_or("").to_owned(),
            confirm: i18n::tr("Rename").to_owned(),
        },
    );
}
pub(crate) fn show_folder_name_dialog(ui: &AppWindow, dialog: FolderNameDialog) {
    ui.set_folder_name_kind(dialog.kind);
    ui.set_folder_name_title(dialog.title.into());
    ui.set_folder_name_subtitle(dialog.subtitle.into());
    ui.set_folder_name_location(dialog.location.into());
    ui.set_folder_name_label(dialog.label.into());
    ui.set_folder_name_hint(dialog.hint.into());
    ui.set_folder_name_suffix(dialog.suffix.into());
    ui.set_folder_name_confirm_label(dialog.confirm.into());
    ui.set_folder_name_value(dialog.value.into());
    ui.set_folder_name_error("".into());
    ui.set_folder_name_visible(true);
    ui.invoke_focus_folder_name();
}
pub(crate) fn confirm_folder_name(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(pending) = shared.pending_folder_name.borrow().clone() else {
        ui.set_folder_name_visible(false);
        return;
    };
    let value = ui.get_folder_name_value().to_string();
    let physical_value = pending.suffix.as_deref().map_or_else(
        || value.clone(),
        |suffix| node_title::file_name_for_title(&value, suffix),
    );
    if pending.action == FolderNameAction::CreateChild {
        confirm_node_child(ui, shared, &pending, &physical_value);
        return;
    }
    let result = match pending.action {
        FolderNameAction::CreateChild => return,
        FolderNameAction::CreateFile | FolderNameAction::CreateSibling => {
            file_ops::create_file(&pending.parent, &physical_value)
        }
        FolderNameAction::CreateFolder => file_ops::create_folder(&pending.parent, &physical_value),
        FolderNameAction::Rename => pending
            .old_path
            .as_deref()
            .ok_or_else(|| file_ops::FileOpError::NotDirectory(pending.parent.clone()))
            .and_then(|path| {
                if pending.is_dir {
                    file_ops::rename_folder_with_note(path, &physical_value)
                } else {
                    file_ops::rename(path, &physical_value)
                }
            }),
    };
    let new_path = match result {
        Ok(path) => path,
        Err(error) => {
            ui.set_folder_name_error(error.user_message().into());
            ui.invoke_focus_folder_name();
            return;
        }
    };
    shared.pending_folder_name.borrow_mut().take();
    ui.set_folder_name_visible(false);
    match pending.action {
        FolderNameAction::CreateChild => (),
        FolderNameAction::CreateFile
        | FolderNameAction::CreateSibling
        | FolderNameAction::CreateFolder => {
            shared.folder.borrow_mut().reveal(&new_path);
            let mut dirs = Vec::new();
            push_parent_dir(&mut dirs, &new_path);
            refresh_workspace_paths(ui, shared, &dirs);
            if matches!(
                pending.action,
                FolderNameAction::CreateFile | FolderNameAction::CreateSibling
            ) {
                open_folder_file(ui, shared, &new_path);
            }
            save_session(ui, shared);
            finish_folder_keyboard_flow(ui, shared);
        }
        FolderNameAction::Rename => {
            let Some(old_path) = pending.old_path else {
                finish_folder_keyboard_flow(ui, shared);
                return;
            };
            let mode_before = shared.tabs.borrow().view_mode();
            shared.tabs.borrow_mut().rename_paths(&old_path, &new_path);
            rebase_folder_selection(shared, &old_path, &new_path);
            // A folder note's filename also changes with the folder name.
            // The first rebase moved `<old>/.<old>.md` to `<new>/.<old>.md`;
            // move the tab/recent entry to the convention-correct note path.
            if pending.is_dir
                && let (Some(old_note), Some(new_note)) =
                    (folder_note_path(&old_path), folder_note_path(&new_path))
            {
                let rebased_note = old_note
                    .file_name()
                    .map(|name| new_path.join(name))
                    .unwrap_or(old_note);
                shared
                    .tabs
                    .borrow_mut()
                    .rename_paths(&rebased_note, &new_note);
            }
            let active_path = shared.tabs.borrow().path().map(Path::to_path_buf);
            let active_changed = active_path
                .as_deref()
                .is_some_and(|path| paths::is_within(path, &new_path));
            if pending.is_dir {
                shared
                    .folder
                    .borrow_mut()
                    .rebase_expanded(&old_path, &new_path);
            }
            let mut dirs = Vec::new();
            push_parent_dir(&mut dirs, &old_path);
            push_parent_dir(&mut dirs, &new_path);
            let refresh = refresh_workspace_paths_data(shared, &dirs);
            shared.folder.borrow_mut().reveal(&new_path);
            match refresh {
                Ok(()) => {
                    refresh_folder(ui, shared);
                    show_folder_warnings(ui, shared);
                }
                Err(error) => set_folder_error(
                    ui,
                    shared,
                    i18n::trf(
                        "Could not refresh folder: {error}",
                        &[("error", error.user_message())],
                    ),
                ),
            }
            refresh_tabs(ui, shared);
            refresh_recent(shared);
            refresh_ui_status(ui, shared);
            if active_changed {
                let mode_after = shared.tabs.borrow().view_mode();
                if mode_after == ViewMode::Wysiwyg || mode_before != mode_after {
                    wysiwyg::rebuild_preserving_source_anchor(ui, shared);
                }
            }
            schedule_recovery(ui, shared);
            save_session(ui, shared);
            finish_folder_keyboard_flow(ui, shared);
        }
    }
}
pub(crate) fn confirm_node_child(
    ui: &AppWindow,
    shared: &Shared,
    pending: &PendingFolderName,
    physical_value: &str,
) {
    let source = pending.parent.clone();
    if source.is_dir() {
        let new_path = match file_ops::create_file(&source, physical_value) {
            Ok(path) => path,
            Err(error) => {
                ui.set_folder_name_error(error.user_message().into());
                ui.invoke_focus_folder_name();
                return;
            }
        };
        shared.pending_folder_name.borrow_mut().take();
        ui.set_folder_name_visible(false);
        shared.folder.borrow_mut().reveal(&new_path);
        refresh_workspace_paths(ui, shared, std::slice::from_ref(&source));
        open_folder_file(ui, shared, &new_path);
        save_session(ui, shared);
        finish_folder_keyboard_flow(ui, shared);
        return;
    }

    if let Some(target_note) =
        file_ops::note_folder_path(&source).and_then(|folder| folder_note_path(&folder))
        && paths::path_key(&target_note) != paths::path_key(&source)
        && shared
            .tabs
            .borrow()
            .find_tab_by_path(&target_note)
            .is_some()
    {
        ui.set_folder_name_error(
            i18n::tr(
                "The target folder note is already open in a tab; close it before creating a child node.",
            )
            .into(),
        );
        ui.invoke_focus_folder_name();
        return;
    }

    let created = match file_ops::create_child_note(&source, physical_value) {
        Ok(created) => created,
        Err(error) => {
            ui.set_folder_name_error(error.user_message().into());
            ui.invoke_focus_folder_name();
            return;
        }
    };
    shared.pending_folder_name.borrow_mut().take();
    ui.set_folder_name_visible(false);

    shared
        .tabs
        .borrow_mut()
        .rename_paths(&source, &created.note);
    shared
        .tabs
        .borrow_mut()
        .sync_node_move_references(&source, &created.note);
    {
        let mut target = shared.folder_selection.borrow_mut();
        if let Some(target) = target.as_mut()
            && paths::path_key(&target.path) == paths::path_key(&source)
        {
            target.path = created.folder.clone();
            target.is_dir = true;
            target.is_root = false;
        }
    }
    let mut dirs = Vec::new();
    push_parent_dir(&mut dirs, &source);
    push_dir(&mut dirs, &created.folder);
    refresh_workspace_paths(ui, shared, &dirs);
    // The folder may have been created by this operation, so expand it only
    // after the tree has rescanned and the child row exists.
    shared.folder.borrow_mut().reveal(&created.child);
    refresh_folder(ui, shared);
    refresh_tabs(ui, shared);
    refresh_recent(shared);
    refresh_ui_status(ui, shared);
    open_folder_file(ui, shared, &created.child);
    schedule_recovery(ui, shared);
    save_session(ui, shared);
    finish_folder_keyboard_flow(ui, shared);
}
pub(crate) fn cancel_folder_name(ui: &AppWindow, shared: &Shared) {
    shared.pending_folder_name.borrow_mut().take();
    ui.set_folder_name_visible(false);
    ui.set_folder_name_error("".into());
    finish_folder_keyboard_flow(ui, shared);
}
pub(crate) fn folder_context_delete(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    request_folder_delete(ui, shared, target);
}
/// Open the shared delete-to-trash confirmation for a file-tree node. Both the
/// context-menu action and the Delete shortcut call this so dirty checks,
/// dialog copy and the eventual trash/demotion flow have one implementation.
pub(crate) fn request_folder_delete(ui: &AppWindow, shared: &Shared, target: FolderMenuTarget) {
    if shared.tabs.borrow().is_closing() || target.is_root {
        return;
    }
    let dirty = shared.tabs.borrow().dirty_tabs_under(&target.path);
    if !dirty.is_empty() {
        set_folder_error(
            ui,
            shared,
            i18n::trf(
                "Cannot delete: {count} open files have unsaved changes; save or close them first.",
                &[("count", dirty.len().to_string())],
            ),
        );
        return;
    }
    let name = target
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| target.path.display().to_string());
    let has_open_tab = shared.tabs.borrow().has_tab_under(&target.path);
    let message = if target.is_dir {
        i18n::trf(
            "Move folder “{name}” and its contents to the trash?",
            &[("name", name)],
        )
    } else {
        i18n::trf("Move “{name}” to the trash?", &[("name", name)])
    };
    let message = if has_open_tab {
        message
    } else {
        i18n::trf(
            "{message} It can be restored from the system trash.",
            &[("message", message)],
        )
    };
    *shared.pending_folder_delete.borrow_mut() = Some(target.path);
    ui.set_folder_delete_title(i18n::tr("Delete to Trash").into());
    ui.set_folder_delete_message(message.into());
    ui.set_folder_delete_error("".into());
    ui.set_folder_delete_visible(true);
    ui.invoke_focus_folder_delete();
}
pub(crate) fn confirm_folder_delete(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(path) = shared.pending_folder_delete.borrow().clone() else {
        ui.set_folder_delete_visible(false);
        return;
    };
    let dirty = shared.tabs.borrow().dirty_tabs_under(&path);
    if !dirty.is_empty() {
        ui.set_folder_delete_error(
            i18n::trf(
                "{count} open files have unsaved changes; save or close them first.",
                &[("count", dirty.len().to_string())],
            )
            .into(),
        );
        ui.invoke_focus_folder_delete();
        return;
    }
    match file_ops::move_to_trash(&path) {
        Ok(()) => {
            let mut warning = None;
            let removed = match shared.tabs.borrow_mut().remove_clean_tabs_under(&path) {
                Ok(ids) => ids,
                Err(dirty) => {
                    warning = Some(i18n::trf(
                        "The file was moved to the trash, but {count} tabs still have unsaved changes.",
                        &[("count", dirty.len().to_string())],
                    ));
                    Vec::new()
                }
            };
            for id in &removed {
                delete_recovery_snapshot(id.value());
            }
            let mut demoted = None;
            if let Some(parent) = path.parent() {
                match sync_demoted_folder_after_child_delete(shared, parent) {
                    Ok(Some(restored)) => demoted = Some(restored),
                    Ok(None) => {}
                    Err(error) => {
                        let message = i18n::trf(
                            "Deleted, but could not restore the parent note: {error}",
                            &[("error", error.user_message())],
                        );
                        warning = Some(match warning {
                            Some(existing) => format!("{existing} {message}"),
                            None => message,
                        });
                    }
                }
            }
            let active_restored =
                demoted.as_ref().is_some_and(|demoted| {
                    shared.tabs.borrow().path().is_some_and(|path| {
                        paths::path_key(path) == paths::path_key(&demoted.restored)
                    })
                });
            let keyboard_delete = shared.folder_keyboard_flow.get();
            let had_cursor = shared.folder_selection.borrow().is_some();
            shared.pending_folder_delete.borrow_mut().take();
            clear_folder_selection_within(shared, &path);
            let cursor_cleared = had_cursor && shared.folder_selection.borrow().is_none();
            ui.set_folder_delete_visible(false);
            ui.set_folder_delete_error("".into());
            let mut dirs = Vec::new();
            push_parent_dir(&mut dirs, &path);
            if let Some(demoted) = &demoted
                && let Some(parent) = demoted.folder.parent()
            {
                push_dir(&mut dirs, parent);
            }
            refresh_workspace_paths(ui, shared, &dirs);
            if keyboard_delete && cursor_cleared {
                select_folder_fallback_after_delete(shared, &path);
            }
            refresh_tabs(ui, shared);
            refresh_recent(shared);
            if removed.is_empty() && !active_restored {
                refresh_ui_status(ui, shared);
            } else {
                reload_after_close(ui, shared);
            }
            if demoted.is_some() {
                schedule_recovery(ui, shared);
            }
            save_session(ui, shared);
            if let Some(warning) = warning {
                set_folder_error(ui, shared, warning);
            }
            finish_folder_keyboard_flow(ui, shared);
        }
        Err(error) => {
            ui.set_folder_delete_error(error.user_message().into());
            ui.invoke_focus_folder_delete();
        }
    }
}
pub(crate) fn cancel_folder_delete(ui: &AppWindow, shared: &Shared) {
    shared.pending_folder_delete.borrow_mut().take();
    ui.set_folder_delete_visible(false);
    ui.set_folder_delete_error("".into());
    finish_folder_keyboard_flow(ui, shared);
}
/// Pick a visible fallback after a keyboard menu Delete removed the cursor row.
pub(crate) fn select_folder_fallback_after_delete(shared: &Shared, deleted: &Path) {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let Some(root) = root else {
        return;
    };
    if let Some(parent) = deleted.parent()
        && paths::path_key(parent) != paths::path_key(&root)
    {
        let index = shared
            .folder
            .borrow()
            .find_row_index(|row| row.is_dir && row.path == parent);
        if let Some(index) = index
            && let Some(row) = shared.folder.borrow().row(index)
        {
            set_folder_selection(
                shared,
                FolderMenuTarget {
                    path: row.path,
                    is_dir: true,
                    is_root: false,
                },
            );
            return;
        }
    }
    set_folder_selection(
        shared,
        FolderMenuTarget {
            path: root,
            is_dir: true,
            is_root: true,
        },
    );
}
/// Restore the parent folder node after a child was moved to the trash, then
/// rebase open tabs and reveal the restored file.
///
/// The workspace root is copied out before mutable folder access so no
/// `RefCell` borrow is held across `reveal`.
pub(crate) fn sync_demoted_folder_after_child_delete(
    shared: &Shared,
    parent: &Path,
) -> Result<Option<file_ops::DemotedFolder>, file_ops::FileOpError> {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let Some(root) = root else {
        return Ok(None);
    };
    let Some(demoted) = file_ops::demote_folder_after_child_delete(parent, &root)? else {
        return Ok(None);
    };
    shared
        .tabs
        .borrow_mut()
        .rename_paths(&demoted.note, &demoted.restored);
    shared
        .tabs
        .borrow_mut()
        .sync_node_move_references(&demoted.note, &demoted.restored);
    {
        let mut target = shared.folder_selection.borrow_mut();
        if let Some(target) = target.as_mut() {
            let key = paths::path_key(&target.path);
            if key == paths::path_key(&demoted.folder) || key == paths::path_key(&demoted.note) {
                target.path = demoted.restored.clone();
                target.is_dir = false;
                target.is_root = false;
            }
        }
    }
    shared.folder.borrow_mut().reveal(&demoted.restored);
    Ok(Some(demoted))
}
/// After a move removes a child from its parent, restore the parent folder
/// node when only its hidden note remains. Failures keep the move successful
/// and are returned as a user-facing warning.
pub(crate) fn demote_source_parent_after_move(
    shared: &Shared,
    moved_source: &Path,
    warning: &mut Option<String>,
) -> Option<file_ops::DemotedFolder> {
    let parent = moved_source.parent()?;
    match sync_demoted_folder_after_child_delete(shared, parent) {
        Ok(demoted) => demoted,
        Err(error) => {
            let message = i18n::trf(
                "Moved, but could not restore the parent note: {error}",
                &[("error", error.user_message())],
            );
            *warning = Some(match warning.take() {
                Some(existing) => format!("{existing} {message}"),
                None => message,
            });
            None
        }
    }
}
/// Resolve a Slint drop-slot value into the directory that would receive the
/// dragged item. A file row is not a valid target; the root slot is.
pub(crate) fn folder_drop_target(shared: &Shared, slot: i32) -> Option<PathBuf> {
    if slot == FOLDER_DROP_ROOT {
        return shared.folder.borrow().root().map(Path::to_path_buf);
    }
    let index = usize::try_from(slot).ok()?;
    let row = shared.folder.borrow().row(index)?;
    row.is_dir.then_some(row.path)
}
pub(crate) fn folder_drag_started(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(row) = shared.folder.borrow().row(index) else {
        return;
    };
    *shared.folder_drag.borrow_mut() = Some(FolderDrag {
        source: row.path,
        is_dir: row.is_dir,
        checked_target: None,
        target_valid: false,
    });
    ui.set_folder_drop_slot(FOLDER_DROP_NONE);
}
/// Validate the folder under the pointer for drop highlighting. The result is
/// cached per target path, so a target directory is not rescanned on every
/// pointer move within the same row.
pub(crate) fn folder_drag_moved(ui: &AppWindow, shared: &Shared, slot: i32) {
    let Some(target) = folder_drop_target(shared, slot) else {
        ui.set_folder_drop_slot(FOLDER_DROP_NONE);
        return;
    };
    let valid = {
        let mut drag = shared.folder_drag.borrow_mut();
        let Some(drag) = drag.as_mut() else {
            ui.set_folder_drop_slot(FOLDER_DROP_NONE);
            return;
        };
        if drag.checked_target.as_deref() != Some(target.as_path()) {
            drag.checked_target = Some(target.clone());
            drag.target_valid = file_ops::check_move(&drag.source, &target).is_ok();
        }
        drag.target_valid
    };
    ui.set_folder_drop_slot(if valid { slot } else { FOLDER_DROP_NONE });
}
pub(crate) fn folder_drag_ended(ui: &AppWindow, shared: &Shared, slot: i32) {
    ui.set_folder_drop_slot(FOLDER_DROP_NONE);
    let Some(drag) = shared.folder_drag.borrow_mut().take() else {
        return;
    };
    let Some(target) = folder_drop_target(shared, slot) else {
        ui.invoke_focus_editor();
        return;
    };
    // Dropping a folder back onto itself cancels the drag silently.
    if target == drag.source {
        ui.invoke_focus_editor();
        return;
    }
    match file_ops::check_move(&drag.source, &target) {
        Ok(_) => show_folder_move_dialog(ui, shared, drag.source, target, drag.is_dir),
        // Dropping back where the item already lives is a harmless cancel.
        Err(file_ops::FileOpError::SameParent) => ui.invoke_focus_editor(),
        Err(error) => set_folder_error(
            ui,
            shared,
            i18n::trf(
                "Could not move: {error}",
                &[("error", error.user_message())],
            ),
        ),
    }
}
pub(crate) fn show_folder_move_dialog(
    ui: &AppWindow,
    shared: &Shared,
    source: PathBuf,
    target_dir: PathBuf,
    is_dir: bool,
) {
    let source_name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| source.display().to_string());
    let target_label = folder_location_text(shared, &target_dir);
    *shared.pending_folder_move.borrow_mut() = Some(PendingFolderMove {
        source,
        target_dir,
        is_dir,
    });
    ui.set_folder_move_title(
        if is_dir {
            i18n::tr("Move folder")
        } else {
            i18n::tr("Move file")
        }
        .into(),
    );
    ui.set_folder_move_message(
        i18n::trf(
            "Move “{source}” to “{target}”?",
            &[("source", source_name), ("target", target_label)],
        )
        .into(),
    );
    ui.set_folder_move_error("".into());
    ui.set_folder_move_visible(true);
    ui.invoke_focus_folder_move();
}
pub(crate) fn confirm_folder_move(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(pending) = shared.pending_folder_move.borrow().clone() else {
        ui.set_folder_move_visible(false);
        return;
    };
    let new_path = match file_ops::move_entry(&pending.source, &pending.target_dir) {
        Ok(path) => path,
        Err(error) => {
            ui.set_folder_move_error(error.user_message().into());
            ui.invoke_focus_folder_move();
            return;
        }
    };
    shared.pending_folder_move.borrow_mut().take();
    ui.set_folder_move_visible(false);
    ui.set_folder_move_error("".into());
    apply_moved_entry(ui, shared, &pending.source, &new_path, pending.is_dir);
}
/// Apply all tab, recent-file, tree-expansion and layout updates after a file
/// or folder already moved on disk. Drag-and-drop and cut/paste share this
/// path so both keep open documents and the sidebar in sync identically.
pub(crate) fn apply_moved_entry(
    ui: &AppWindow,
    shared: &Shared,
    old_path: &Path,
    new_path: &Path,
    is_dir: bool,
) {
    let mode_before = shared.tabs.borrow().view_mode();
    shared.tabs.borrow_mut().rename_paths(old_path, new_path);
    rebase_folder_selection(shared, old_path, new_path);
    let active_path = shared.tabs.borrow().path().map(Path::to_path_buf);
    let active_changed = active_path
        .as_deref()
        .is_some_and(|path| paths::is_within(path, new_path));
    if is_dir {
        shared
            .folder
            .borrow_mut()
            .rebase_expanded(old_path, new_path);
    }
    let mut warning = None;
    let demoted = demote_source_parent_after_move(shared, old_path, &mut warning);
    // Expand the destination before the rebuild. This keeps nested expansion
    // state inside a moved directory when the drop target was collapsed.
    shared.folder.borrow_mut().reveal(new_path);
    let mut dirs = Vec::new();
    push_parent_dir(&mut dirs, old_path);
    push_parent_dir(&mut dirs, new_path);
    if let Some(demoted) = &demoted
        && let Some(parent) = demoted.folder.parent()
    {
        push_dir(&mut dirs, parent);
    }
    let refresh = refresh_workspace_paths_data(shared, &dirs);
    match refresh {
        Ok(()) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => set_folder_error(
            ui,
            shared,
            i18n::trf(
                "Could not refresh folder: {error}",
                &[("error", error.user_message())],
            ),
        ),
    }
    refresh_tabs(ui, shared);
    refresh_recent(shared);
    refresh_ui_status(ui, shared);
    let demoted_active = demoted.as_ref().is_some_and(|demoted| {
        shared
            .tabs
            .borrow()
            .path()
            .is_some_and(|path| paths::path_key(path) == paths::path_key(&demoted.restored))
    });
    if demoted_active {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    } else if active_changed {
        let mode_after = shared.tabs.borrow().view_mode();
        if mode_after == ViewMode::Wysiwyg || mode_before != mode_after {
            wysiwyg::rebuild_preserving_source_anchor(ui, shared);
        }
    }
    schedule_recovery(ui, shared);
    save_session(ui, shared);
    if let Some(warning) = warning {
        set_folder_error(ui, shared, warning);
    } else {
        ui.invoke_focus_editor();
    }
}
pub(crate) fn cancel_folder_move(ui: &AppWindow, shared: &Shared) {
    shared.pending_folder_move.borrow_mut().take();
    ui.set_folder_move_visible(false);
    ui.set_folder_move_error("".into());
    ui.invoke_focus_editor();
}
pub(crate) fn folder_context_close_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Some(target) = take_folder_target(ui, shared) else {
        return;
    };
    let path = if target.is_dir {
        folder_note_path(&target.path).unwrap_or(target.path)
    } else {
        target.path
    };
    let Some(id) = shared.tabs.borrow().find_tab_id_by_path(&path) else {
        ui.invoke_focus_editor();
        return;
    };
    request_close_tab_id(ui, shared, id);
}
pub(crate) fn folder_location_text(shared: &Shared, path: &Path) -> String {
    let root = shared.folder.borrow().root().map(Path::to_path_buf);
    let Some(root) = root else {
        return i18n::tr("Working folder root").to_owned();
    };
    if let Some(relative) = relative_path_text(&root, path) {
        return relative;
    }
    if paths::path_key(&root) == paths::path_key(path) {
        i18n::tr("Working folder root").to_owned()
    } else {
        path.display().to_string()
    }
}
pub(crate) fn relative_path_text(root: &Path, path: &Path) -> Option<String> {
    let relative = match path.strip_prefix(root) {
        Ok(relative) => relative.to_path_buf(),
        Err(_) => {
            if !paths::is_within(path, root) {
                return None;
            }
            let root_components = root.components().count();
            path.components().skip(root_components).collect()
        }
    };
    if relative.as_os_str().is_empty() {
        return None;
    }
    let mut text = String::new();
    for component in relative.components() {
        if !text.is_empty() {
            text.push('/');
        }
        text.push_str(&component.as_os_str().to_string_lossy());
    }
    (!text.is_empty()).then_some(text)
}
