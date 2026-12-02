use std::fs;
use std::path::PathBuf;

use chainnote::app::tab_manager::{CloseScope, CloseStep, TabManager};

fn temp_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path
}

fn type_text(manager: &mut TabManager, text: &str) {
    let cursor = text.len();
    manager.on_full_text_edited_with_cursor(text.to_owned(), cursor, cursor);
}

#[test]
fn close_others_keeps_target_and_prompts_dirty_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    type_text(&mut manager, "c changed\n");

    assert_eq!(manager.active_id(), c_id);
    assert_eq!(manager.begin_close_others(a_id), CloseStep::Prompt(c_id));
    assert_eq!(
        manager.close_discard(),
        CloseStep::Done(CloseScope::Tabs(vec![b_id, c_id]))
    );
    assert!(!manager.is_closing());
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_id(), a_id);
    assert_eq!(manager.active().document().text(), "a\n");
    assert!(!manager.active().is_dirty());
}

#[test]
fn close_others_keeps_a_dirty_target_open() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    manager.activate_id(a_id);
    type_text(&mut manager, "a changed\n");

    assert_eq!(
        manager.begin_close_others(a_id),
        CloseStep::Done(CloseScope::Tabs(vec![b_id]))
    );
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_id(), a_id);
    assert!(manager.active().is_dirty());
    assert_eq!(manager.active().document().text(), "a changed\n");
}

#[test]
fn close_others_cancel_keeps_every_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    manager.open_in_new_tab(&c).unwrap();
    manager.activate_id(b_id);
    type_text(&mut manager, "b changed\n");

    assert_eq!(manager.begin_close_others(a_id), CloseStep::Prompt(b_id));
    assert_eq!(manager.close_cancel(), CloseStep::Cancelled);
    assert!(!manager.is_closing());
    assert_eq!(manager.tab_count(), 3);
    assert!(manager.tab_by_id(b_id).unwrap().controller().is_dirty());
}

#[test]
fn close_others_on_single_tab_is_a_noop() {
    let mut manager = TabManager::new();
    let id = manager.active_id();

    assert_eq!(
        manager.begin_close_others(id),
        CloseStep::Done(CloseScope::Tabs(Vec::new()))
    );
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_id(), id);
}

#[test]
fn close_all_on_single_tab_leaves_a_blank_tab() {
    let mut manager = TabManager::new();
    let id = manager.active_id();

    assert_eq!(
        manager.begin_close_all(),
        CloseStep::Done(CloseScope::Tabs(vec![id]))
    );
    assert_eq!(manager.tab_count(), 1);
    assert_ne!(manager.active_id(), id);
    assert!(manager.active().path().is_none());
    assert_eq!(manager.active().document().text(), "");
    assert!(!manager.active().is_dirty());
}

#[test]
fn close_to_left_removes_only_earlier_tabs_and_preserves_active_right() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let d = temp_file(&directory, "d.md", "d\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    let d_id = manager.open_in_new_tab(&d).unwrap();
    manager.activate_id(d_id);

    assert_eq!(
        manager.begin_close_to_left(b_id),
        CloseStep::Done(CloseScope::Tabs(vec![a_id]))
    );
    assert_eq!(manager.tab_count(), 3);
    assert_eq!(manager.active_id(), d_id);
    assert_eq!(
        manager
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect::<Vec<_>>(),
        [b_id, c_id, d_id]
    );
}

#[test]
fn close_to_left_prompts_dirty_tab_and_cancel_keeps_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    type_text(&mut manager, "c changed\n");
    manager.activate_id(a_id);
    type_text(&mut manager, "a changed\n");

    assert_eq!(manager.begin_close_to_left(c_id), CloseStep::Prompt(a_id));
    assert_eq!(manager.close_cancel(), CloseStep::Cancelled);
    assert_eq!(manager.tab_count(), 3);
    assert!(manager.tab_by_id(a_id).unwrap().controller().is_dirty());
}

#[test]
fn close_to_left_on_first_tab_is_a_noop() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();

    assert_eq!(
        manager.begin_close_to_left(a_id),
        CloseStep::Done(CloseScope::Tabs(Vec::new()))
    );
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), b_id);
}

#[test]
fn close_to_right_removes_only_later_tabs_and_preserves_active_left() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let d = temp_file(&directory, "d.md", "d\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    let d_id = manager.open_in_new_tab(&d).unwrap();
    manager.activate_id(a_id);

    assert_eq!(
        manager.begin_close_to_right(b_id),
        CloseStep::Done(CloseScope::Tabs(vec![c_id, d_id]))
    );
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), a_id);
    assert_eq!(
        manager
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect::<Vec<_>>(),
        [a_id, b_id]
    );
}

#[test]
fn close_to_right_prompts_dirty_tab_and_cancel_keeps_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let c = temp_file(&directory, "c.md", "c\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    type_text(&mut manager, "c changed\n");
    manager.activate_id(a_id);

    assert_eq!(manager.begin_close_to_right(a_id), CloseStep::Prompt(c_id));
    assert_eq!(manager.close_cancel(), CloseStep::Cancelled);
    assert_eq!(manager.tab_count(), 3);
    assert!(manager.tab_by_id(c_id).unwrap().controller().is_dirty());
}

#[test]
fn close_to_right_on_last_tab_is_a_noop() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();

    assert_eq!(
        manager.begin_close_to_right(b_id),
        CloseStep::Done(CloseScope::Tabs(Vec::new()))
    );
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), b_id);
    assert_eq!(manager.tabs()[0].id(), a_id);
}

#[test]
fn close_all_leaves_one_untitled_and_keeps_window_open() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    type_text(&mut manager, "b changed\n");

    assert_eq!(manager.begin_close_all(), CloseStep::Prompt(b_id));
    assert_eq!(
        manager.close_discard(),
        CloseStep::Done(CloseScope::Tabs(vec![a_id, b_id]))
    );
    assert!(!manager.is_closing());
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_index(), 0);
    assert!(manager.active().path().is_none());
    assert_eq!(manager.active().document().text(), "");
    assert!(!manager.active().is_dirty());
}

#[test]
fn close_all_uses_save_as_for_an_untitled_tab() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("draft.md");
    let mut manager = TabManager::new();
    let id = manager.active_id();
    type_text(&mut manager, "draft\n");

    assert_eq!(manager.begin_close_all(), CloseStep::Prompt(id));
    assert_eq!(manager.close_save(), CloseStep::NeedsSaveAs(id));
    assert_eq!(
        manager.close_save_as(&target),
        CloseStep::Done(CloseScope::Tabs(vec![id]))
    );
    assert_eq!(manager.tab_count(), 1);
    assert!(manager.active().path().is_none());
    assert_eq!(manager.active().document().text(), "");
    assert_eq!(fs::read_to_string(&target).unwrap(), "draft\n");
}

#[test]
fn batch_close_save_failure_aborts_the_whole_batch() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    manager.open_in_new_tab(&b).unwrap();
    manager.activate_id(a_id);
    type_text(&mut manager, "a changed\n");

    let mut permissions = fs::metadata(&a).unwrap().permissions();
    let original = permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&a, permissions).unwrap();
    assert_eq!(manager.begin_close_all(), CloseStep::Prompt(a_id));
    assert_eq!(manager.close_save(), CloseStep::SaveFailed);
    assert!(!manager.is_closing());
    assert_eq!(manager.tab_count(), 2);
    assert!(manager.tab_by_id(a_id).unwrap().controller().is_dirty());
    fs::set_permissions(&a, original).unwrap();
}

#[test]
fn close_others_with_unknown_target_is_a_noop() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let b = temp_file(&directory, "b.md", "b\n");
    let mut manager = TabManager::new();
    manager.open_in_new_tab(&a).unwrap();
    manager.open_in_new_tab(&b).unwrap();
    // Tab ids are process-unique, so an id from another manager cannot match.
    let missing = TabManager::new().active_id();
    assert_eq!(
        manager.begin_close_others(missing),
        CloseStep::Done(CloseScope::Tabs(Vec::new()))
    );
    assert_eq!(manager.tab_count(), 2);
}

#[test]
fn tab_context_menu_is_wired_in_the_ui_source() {
    const WINDOW: &str = include_str!("../ui/app-window.slint");
    for needle in [
        "tab-context-menu-requested",
        "tab-context-rename",
        "tab-menu-can-rename",
        "tab-menu-dismissed",
        "tab-context-close",
        "tab-context-close-others",
        "tab-context-close-to-left",
        "tab-context-close-to-right",
        "tab-context-close-all",
        "text: @tr(\"Rename…\")",
        "text: @tr(\"Close\")",
        "text: @tr(\"Close other tabs\")",
        "text: @tr(\"Close tabs to the left\")",
        "text: @tr(\"Close tabs to the right\")",
        "text: @tr(\"Close all tabs\")",
        "focus-tab-menu",
        "PointerEventButton.right",
    ] {
        assert!(
            WINDOW.contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
    let menu_start = WINDOW
        .find("tab-menu-content := VerticalLayout")
        .expect("tab menu content");
    let menu = &WINDOW[menu_start..];
    let rename = menu.find("tab-context-rename").expect("rename menu item");
    let close = menu.find("tab-context-close();").expect("close menu item");
    assert!(rename < close, "rename must be the first tab menu item");
    assert!(!WINDOW.contains("tab-menu-can-close-others"));
    assert!(!WINDOW.contains("tab-menu-can-close-to-left"));
    assert!(!WINDOW.contains("tab-menu-can-close-to-right"));
    assert!(!WINDOW.contains("tab-menu-can-close-all"));
}
