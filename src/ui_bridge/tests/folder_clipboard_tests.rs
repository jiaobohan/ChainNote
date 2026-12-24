use super::*;

#[test]
fn folder_rows_paste_into_themselves_and_note_files_paste_as_children() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let folder = root.join("notes");
    let note = folder.join("note.md");
    let attachment = folder.join("photo.png");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&note, "# Note\n").unwrap();
    std::fs::write(&attachment, "png").unwrap();

    assert_eq!(
        folder_paste_target(&root, true),
        Some(FolderPasteTarget::Directory(root.clone()))
    );
    assert_eq!(
        folder_paste_target(&folder, true),
        Some(FolderPasteTarget::Directory(folder.clone()))
    );
    assert_eq!(
        folder_paste_target(&note, false),
        Some(FolderPasteTarget::NoteFile(note.clone()))
    );
    assert_eq!(
        folder_paste_target(&attachment, false),
        Some(FolderPasteTarget::Directory(folder))
    );
    assert_eq!(folder_paste_target(Path::new("photo.png"), false), None);
}

#[test]
fn newer_system_file_lists_override_internal_clipboard_but_same_snapshot_keeps_cut() {
    let internal = Some(file_ops::FileClipboard {
        source: PathBuf::from("local.md"),
        action: file_ops::ClipboardAction::Cut,
    });
    let old_snapshot = [PathBuf::from("os-old.md")];

    let same = choose_file_paste_source(
        internal.clone(),
        Some(&old_snapshot),
        Some(old_snapshot.to_vec()),
    )
    .unwrap();
    assert!(
        matches!(same, FilePasteSource::Internal(entry) if entry.source == Path::new("local.md") && entry.action == file_ops::ClipboardAction::Cut)
    );

    let newer = vec![PathBuf::from("os-new.md")];
    assert_eq!(
        choose_file_paste_source(internal.clone(), Some(&old_snapshot), Some(newer.clone()),),
        Some(FilePasteSource::System(newer.clone()))
    );
    assert_eq!(
        choose_file_paste_source(internal.clone(), Some(&old_snapshot), None),
        internal.map(FilePasteSource::Internal)
    );
    assert_eq!(
        choose_file_paste_source(None, None, Some(newer.clone())),
        Some(FilePasteSource::System(newer))
    );
    assert_eq!(choose_file_paste_source(None, None, None), None);
}

#[test]
fn internal_copy_publishes_system_files_but_cut_does_not() {
    let manager = TabManager::new();
    let shared = Shared::new(manager, Settings::default(), FolderTree::default(), None);
    let source = PathBuf::from("note.md");
    let mut published = Vec::new();
    let error = capture_internal_file_clipboard_with(
        &shared,
        file_ops::FileClipboard {
            source: source.clone(),
            action: file_ops::ClipboardAction::Copy,
        },
        |paths| {
            published.extend_from_slice(paths);
            Ok(())
        },
        || Some(vec![source.clone()]),
    );
    assert!(error.is_none());
    assert_eq!(published, vec![source.clone()]);
    assert_eq!(
        *shared.os_file_clipboard_snapshot.borrow(),
        Some(vec![source.clone()])
    );
    assert_eq!(
        shared.file_clipboard.borrow().as_ref().unwrap().action,
        file_ops::ClipboardAction::Copy
    );

    let cut_source = PathBuf::from("cut.md");
    let error = capture_internal_file_clipboard_with(
        &shared,
        file_ops::FileClipboard {
            source: cut_source.clone(),
            action: file_ops::ClipboardAction::Cut,
        },
        |_| panic!("in-app Cut must not publish system clipboard files"),
        || None,
    );
    assert!(error.is_none());
    assert_eq!(
        shared.file_clipboard.borrow().as_ref().unwrap().action,
        file_ops::ClipboardAction::Cut
    );
    assert_eq!(*shared.os_file_clipboard_snapshot.borrow(), None);

    let failing_source = PathBuf::from("fail.md");
    let error = capture_internal_file_clipboard_with(
        &shared,
        file_ops::FileClipboard {
            source: failing_source.clone(),
            action: file_ops::ClipboardAction::Copy,
        },
        |_| Err(platform_clipboard::FileClipboardError::Write("busy".into())),
        || None,
    );
    assert!(error.unwrap().contains("busy"));
    assert_eq!(
        shared.file_clipboard.borrow().as_ref().unwrap().source,
        failing_source
    );
}

#[test]
fn folder_shortcuts_map_chords_without_shift_or_alt() {
    assert_eq!(
        folder_shortcut_action("c", true, false, false),
        Some(FolderShortcutAction::Copy)
    );
    assert_eq!(
        folder_shortcut_action("X", true, false, false),
        Some(FolderShortcutAction::Cut)
    );
    assert_eq!(
        folder_shortcut_action("V", true, false, false),
        Some(FolderShortcutAction::Paste)
    );
    assert_eq!(folder_shortcut_action("c", false, false, false), None);
    assert_eq!(folder_shortcut_action("c", true, true, false), None);
    assert_eq!(folder_shortcut_action("c", true, false, true), None);
    assert_eq!(folder_shortcut_action("z", true, false, false), None);
    assert_eq!(
        folder_shortcut_action("\u{7f}", false, false, false),
        Some(FolderShortcutAction::Delete)
    );
    assert_eq!(folder_shortcut_action("\u{7f}", true, false, false), None);
    assert_eq!(folder_shortcut_action("\u{7f}", false, true, false), None);
    assert_eq!(folder_shortcut_action("\u{7f}", false, false, true), None);
    assert_eq!(folder_shortcut_action("\u{8}", false, false, false), None);
}

#[test]
fn modifier_key_events_are_not_treated_as_editor_input() {
    for modifier in [
        "\u{10}", "\u{11}", "\u{12}", "\u{13}", "\u{14}", "\u{15}", "\u{16}", "\u{17}", "\u{18}",
    ] {
        assert!(is_modifier_key(modifier), "{modifier:?}");
    }
    assert!(!is_modifier_key("v"));
    assert!(!is_modifier_key("\u{1b}"));
}

#[test]
fn folder_selection_rebases_and_clears_within_paths() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        FolderTree::default(),
        None,
    );
    let source = root.join("drafts/note.md");
    set_folder_selection(
        &shared,
        FolderMenuTarget {
            path: source,
            is_dir: false,
            is_root: false,
        },
    );
    rebase_folder_selection(&shared, &root.join("drafts"), &root.join("archive"));
    assert_eq!(
        shared.folder_selection.borrow().as_ref().unwrap().path,
        root.join("archive/note.md")
    );
    clear_folder_selection_within(&shared, &root.join("drafts"));
    assert!(shared.folder_selection.borrow().is_some());
    clear_folder_selection_within(&shared, &root.join("archive"));
    assert!(shared.folder_selection.borrow().is_none());
}

#[test]
fn blank_tree_area_selects_the_workspace_root_for_shortcut_paste() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);
    assert!(select_folder_root_target(&shared));
    let target = shared.folder_selection.borrow().clone().unwrap();
    assert_eq!(target.path, root);
    assert!(target.is_dir);
    assert!(target.is_root);
}

#[test]
fn folder_tree_focus_scope_owns_keyboard_focus_until_editor_takes_it_back() {
    i_slint_backend_testing::init_no_event_loop();
    use slint::ModelRc;

    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, Some(root));
    let ui = AppWindow::new().unwrap();
    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    let ime_timer = Rc::new(Timer::default());
    install_callbacks(&ui, &shared, &ime_timer);
    refresh_folder(&ui, &shared);
    load_active_tab(&ui, &shared);
    ui.set_folder_sidebar_visible(true);
    ui.show().unwrap();

    assert!(ui.get_folder_visible());
    assert!(ui.get_hidden_focused());
    ui.invoke_focus_folder_tree();
    assert!(ui.get_folder_tree_focused());
    assert!(!ui.get_hidden_focused());
    ui.invoke_focus_editor();
    assert!(!ui.get_folder_tree_focused());
    assert!(ui.get_hidden_focused());

    assert!(select_folder_root_target(&shared));
    ui.invoke_focus_folder_tree();
    ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: "\u{7f}".into(),
    });
    assert!(ui.get_folder_tree_focused());
    assert!(shared.folder_selection.borrow().is_some());

    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
    assert!(!ui.get_folder_tree_focused());
    assert!(ui.get_hidden_focused());
    assert!(shared.folder_selection.borrow().is_none());
    assert_eq!(shared.tabs.borrow().document().text(), "a");
}

#[test]
fn moving_the_sole_child_out_restores_the_parent_file_node() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let source = root.join("topic.md");
    let other = root.join("other.md");
    std::fs::write(&source, "[other](other.md)\n").unwrap();
    std::fs::write(&other, "# Other\n").unwrap();
    let created = file_ops::create_child_note(&source, "child").unwrap();
    let destination = root.join("dest");
    std::fs::create_dir(&destination).unwrap();

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&created.note).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    tree.set_document_mode(true);
    tree.refresh().unwrap();
    let shared = Shared::new(manager, Settings::default(), tree, None);
    set_folder_selection(
        &shared,
        FolderMenuTarget {
            path: created.folder.clone(),
            is_dir: true,
            is_root: false,
        },
    );

    let moved = file_ops::move_entry(&created.child, &destination).unwrap();
    assert_eq!(moved, destination.join("child.md"));
    let mut warning = None;
    let demoted = demote_source_parent_after_move(&shared, &created.child, &mut warning)
        .expect("parent folder demoted");
    assert!(warning.is_none());
    assert_eq!(demoted.restored, source);
    assert!(!created.folder.exists());
    assert_eq!(
        std::fs::read_to_string(&source).unwrap(),
        "[other](other.md)\n"
    );
    assert_eq!(shared.tabs.borrow().path(), Some(source.as_path()));
    let target = shared.folder_selection.borrow().clone().unwrap();
    assert_eq!(target.path, source);
    assert!(!target.is_dir);
    assert!(!target.is_root);
    shared.folder.borrow_mut().refresh().unwrap();
    let row = shared
        .folder
        .borrow()
        .rows()
        .into_iter()
        .find(|row| row.name == "topic.md")
        .expect("restored file row");
    assert!(!row.is_dir);
}

#[test]
fn moving_one_child_keeps_a_parent_that_still_has_children() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let source = root.join("topic.md");
    std::fs::write(&source, "# Topic\n").unwrap();
    let created = file_ops::create_child_note(&source, "child").unwrap();
    let second = file_ops::create_file(&created.folder, "second").unwrap();
    let destination = root.join("dest");
    std::fs::create_dir(&destination).unwrap();
    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let shared = Shared::new(TabManager::new(), Settings::default(), tree, None);

    file_ops::move_entry(&created.child, &destination).unwrap();
    let mut warning = None;
    assert!(demote_source_parent_after_move(&shared, &created.child, &mut warning).is_none());
    assert!(warning.is_none());
    assert!(created.folder.is_dir());
    assert!(created.note.is_file());
    assert!(second.is_file());
    assert!(!source.exists());
}
