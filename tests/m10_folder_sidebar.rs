//! M10 folder sidebar integration: the app-level tree and tabs share paths
//! without the UI layer reading the filesystem.

mod ui_source;

use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::folder_tree::{FolderActivation, FolderTree};
use chainnote::app::platform::paths;
use chainnote::app::session::{self, SESSION_VERSION, SessionDto, WindowBounds};
use chainnote::app::tab_manager::TabManager;

fn write(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, "# Note\n").unwrap();
}

fn row_index(tree: &FolderTree, name: &str) -> usize {
    tree.rows()
        .iter()
        .position(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing row {name}"))
}

#[test]
fn clicking_a_folder_file_opens_it_in_a_tab() {
    let directory = tempfile::tempdir().unwrap();
    let root = paths::storage_path(&paths::absolute_path(directory.path()));
    let note = root.join("notes").join("one.md");
    write(&note);
    write(&root.join("notes").join("two.txt"));

    let mut tree = FolderTree::default();
    tree.open(&root).unwrap();
    let folder_index = row_index(&tree, "notes");
    assert_eq!(
        tree.activate(folder_index).unwrap(),
        Some(FolderActivation::Expanded)
    );
    let file_index = row_index(&tree, "one.md");
    let activation = tree.activate(file_index).unwrap();
    let Some(FolderActivation::File(path)) = activation else {
        panic!("expected file activation, got {activation:?}");
    };

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&path).unwrap();
    assert_eq!(manager.active().path(), Some(note.as_path()));
    assert_eq!(manager.active().document().text(), "# Note\n");
}

#[test]
fn workspace_folder_roundtrips_through_the_session_dto() {
    let directory = tempfile::tempdir().unwrap();
    let note: PathBuf = directory.path().join("note.md");
    write(&note);

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&note).unwrap();
    let bounds = WindowBounds::default();
    let dto = session::to_dto_with_workspace(&manager, bounds, Some(directory.path()), true, true);
    assert_eq!(dto.version, SESSION_VERSION);
    assert_eq!(dto.workspace_folder.as_deref(), directory.path().to_str());
    assert_eq!(dto.last_workspace_folder, dto.workspace_folder);
    assert!(dto.folder_sidebar_visible);
    assert!(dto.children_panel_enabled);

    let file = directory.path().join("session.json");
    session::save_to(&file, &dto).unwrap();
    let loaded = session::load_from(&file).unwrap().unwrap();
    assert_eq!(loaded, dto);

    let restored = session::restore(&loaded);
    assert!(restored.warnings.is_empty());
    assert_eq!(restored.workspace_folder.as_deref(), Some(directory.path()));
    assert_eq!(
        restored.last_workspace_folder.as_deref(),
        Some(directory.path())
    );
    assert!(restored.folder_sidebar_visible);
    assert!(restored.children_panel_enabled);
    assert_eq!(restored.manager.tab_count(), 1);
}

#[test]
fn closing_a_folder_is_not_persisted_as_an_open_workspace() {
    let manager = TabManager::new();
    let dto = session::to_dto_with_workspace(&manager, WindowBounds::default(), None, false, false);
    assert!(dto.workspace_folder.is_none());
    assert!(!dto.folder_sidebar_visible);
    assert!(!dto.children_panel_enabled);

    let restored = session::restore(&dto);
    assert!(restored.workspace_folder.is_none());
    assert!(!restored.folder_sidebar_visible);
    assert!(!restored.children_panel_enabled);
    assert!(restored.last_workspace_folder.is_none());
}

#[test]
fn a_closed_workspace_keeps_the_last_folder_for_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let dto = SessionDto {
        last_workspace_folder: Some(directory.path().to_str().unwrap().to_owned()),
        ..Default::default()
    };
    let restored = session::restore(&dto);
    assert!(restored.workspace_folder.is_none());
    assert_eq!(
        restored.last_workspace_folder.as_deref(),
        Some(directory.path())
    );
    assert!(!restored.folder_sidebar_visible);
}

#[test]
fn folder_sidebar_hides_absolute_path_tooltips() {
    // Hovering the tree header or a row must not cover neighbouring toolbar
    // tooltips with a long absolute-path overlay. Names stay visible in the
    // tree and the context menu still copies paths.
    for needle in ["folder-root-path", "entry.path"] {
        assert!(
            !crate::ui_source::window().contains(needle),
            "app-window.slint should not reference {needle}"
        );
    }
}

#[test]
fn folder_sidebar_ui_hooks_stay_wired() {
    for needle in [
        "export struct FolderEntry",
        "file-name: string,",
        "accessible-label: entry.file-name",
        "folder-items",
        "folder-visible",
        "folder-loading",
        "folder-sidebar-visible",
        "folder-can-reopen",
        "folder-root-name",
        "settings-reveal-on-tab-switch",
        "@tr(\"Expand tree on tab switch\")",
        "folder-last-path",
        "open-folder-requested",
        "reopen-folder-requested",
        "folder-row-clicked",
        "folder-refresh-requested",
        "callback folder-load-more-requested();",
        "root.folder-load-more-requested();",
        "changed content-y =>",
        "folder-locate-requested",
        "folder-collapse-requested",
        "Reveal active file",
        "icon: Icons.locate;",
        "Collapse the active file's folder (click again to collapse parent folders)",
        "icon: Icons.chevrons-up;",
        "folder-width",
        "public function scroll-folder-to-index",
        "folder-view.content-y",
        "icon: Icons.folder-open;",
        "@tr(\"Open folder (Ctrl+Shift+K)\")",
        "icon: Icons.file-tree;",
        "@tr(\"Show file tree (Ctrl+Shift+B)\")",
        "Open a folder to show the file tree",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
}

#[test]
fn overflow_menu_lists_recent_folders_not_files() {
    for needle in [
        "in-out property <[string]> recent-folders;",
        "callback recent-folder-selected(int);",
        "callback recent-folders-clear-requested();",
        "text: @tr(\"Recent folders\");",
        "text: @tr(\"No recent folders\");",
        "for recent[index] in root.recent-folders : MenuItem",
        "text: root.recent-folders[index];",
        "icon: Icons.folder;",
        "root.recent-folder-selected(index);",
        "text: @tr(\"Clear recent folders\");",
        "root.recent-folders-clear-requested();",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window.slint is missing the recent-folder hook {needle}"
        );
    }
    for stale in [
        "recent-files",
        "recent-index",
        "recent-selected",
        "recent-clear-requested",
        "text: \"暂无最近文件\";",
        "text: \"清除最近文件\";",
        "text: \"最近文件\";",
    ] {
        assert!(
            !crate::ui_source::window().contains(stale),
            "app-window.slint still contains the old recent-file hook {stale}"
        );
    }
}

#[test]
fn folder_rows_follow_the_outline_metrics() {
    // Keep the left tree visually aligned with the right outline: same row
    // height, 12 px per-level indent and chevron disclosure column. Rows no
    // longer draw file/folder glyphs; labels start in the freed column. The
    // active row is a raised white card, not a flat accent fill; a valid drop
    // target is the only row-level accent fill.
    for needle in [
        "height: Theme.metrics.tree-row-height;",
        "x: 8px + entry.depth * 12px;",
        "x: 26px + entry.depth * 12px;",
        "Icons.chevron-down : Icons.chevron-right",
        "background: root.folder-drop-slot == index",
        "? Theme.color.surface-raised",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "folder rows must match the outline metric: {needle}"
        );
    }
    for needle in [
        "entry.is-dir ? Icons.folder : Icons.file",
        "x: 44px + entry.depth * 12px;",
    ] {
        assert!(
            !crate::ui_source::window().contains(needle),
            "folder rows must not draw file/folder glyphs: {needle}"
        );
    }
}

#[test]
fn root_cursor_matches_tree_row_selection_geometry() {
    let folder = crate::ui_source::file("regions/folder-pane.slint");
    let header = folder
        .find("folder-root-target := Rectangle")
        .expect("root target");
    let end = folder[header..]
        .find("folder-root-touch := TouchArea")
        .expect("root touch area");
    let root = &folder[header..header + end];
    for needle in [
        "height: Theme.metrics.tree-row-height;",
        "border-radius: Theme.radius.md;",
        "? Theme.color.accent-subtle",
        "? Theme.border.focus-width",
        "? Theme.color.focus-ring",
    ] {
        assert!(
            root.contains(needle),
            "root cursor must match rows: {needle}"
        );
    }
    let table = "padding-left: 6px;\n                padding-right: 6px;";
    assert!(
        folder.contains(table),
        "header padding must inset the root target like the tree rows"
    );
    assert!(
        folder.contains("padding-left: 8px;\n                        padding-right: 4px;"),
        "root content padding must keep the icon and text aligned"
    );
}
