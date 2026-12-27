mod ui_source;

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
fn locked_tab_still_closes_normally() {
    let mut manager = TabManager::new();
    let id = manager.active_id();
    assert!(manager.set_tab_locked(id, true));
    assert!(manager.tab_by_id(id).unwrap().is_locked());

    assert_eq!(
        manager.begin_close(CloseScope::Tab(id)),
        CloseStep::Done(CloseScope::Window)
    );
    assert_eq!(manager.tab_count(), 1);
    assert_ne!(manager.active_id(), id);
}

#[test]
fn locking_pins_a_tab_and_unlocking_moves_it_to_the_first_unlocked_slot() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(
        &directory, "a.md", "a
",
    );
    let b = temp_file(
        &directory, "b.md", "b
",
    );
    let c = temp_file(
        &directory, "c.md", "c
",
    );
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    assert_eq!(manager.active_id(), c_id);

    assert!(manager.set_tab_locked(b_id, true));
    assert_eq!(
        manager
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect::<Vec<_>>(),
        [b_id, a_id, c_id]
    );
    assert_eq!(manager.active_id(), c_id);

    assert!(manager.set_tab_locked(c_id, true));
    assert_eq!(
        manager
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect::<Vec<_>>(),
        [b_id, c_id, a_id]
    );

    assert!(manager.set_tab_locked(b_id, false));
    assert_eq!(
        manager
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .collect::<Vec<_>>(),
        [c_id, b_id, a_id]
    );
}

#[test]
fn batch_close_includes_locked_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(
        &directory, "a.md", "a
",
    );
    let b = temp_file(
        &directory, "b.md", "b
",
    );
    let c = temp_file(
        &directory, "c.md", "c
",
    );
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    assert!(manager.set_tab_locked(b_id, true));

    assert_eq!(
        manager.begin_close_all(),
        CloseStep::Done(CloseScope::Tabs(vec![b_id, a_id, c_id]))
    );
    assert_eq!(manager.tab_count(), 1);
    assert!(manager.active().path().is_none());
}

#[test]
fn close_others_includes_locked_tabs() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(
        &directory, "a.md", "a
",
    );
    let b = temp_file(
        &directory, "b.md", "b
",
    );
    let c = temp_file(
        &directory, "c.md", "c
",
    );
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    let b_id = manager.open_in_new_tab(&b).unwrap();
    let c_id = manager.open_in_new_tab(&c).unwrap();
    assert!(manager.set_tab_locked(b_id, true));

    assert_eq!(
        manager.begin_close_others(a_id),
        CloseStep::Done(CloseScope::Tabs(vec![b_id, c_id]))
    );
    assert_eq!(manager.tab_count(), 1);
    assert_eq!(manager.active_id(), a_id);
}

#[test]
fn opening_a_file_keeps_a_locked_untitled_tab() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(&directory, "a.md", "a\n");
    let mut manager = TabManager::new();
    let untitled = manager.active_id();
    assert!(manager.set_tab_locked(untitled, true));

    let opened = manager.open_in_new_tab(&a).unwrap();
    assert_eq!(manager.tab_count(), 2);
    assert_eq!(manager.active_id(), opened);
    assert!(
        manager
            .tab_by_id(untitled)
            .is_some_and(|tab| tab.is_locked())
    );
}

#[test]
fn tab_lock_does_not_change_while_a_close_flow_is_running() {
    let directory = tempfile::tempdir().unwrap();
    let a = temp_file(
        &directory, "a.md", "a
",
    );
    let mut manager = TabManager::new();
    let a_id = manager.open_in_new_tab(&a).unwrap();
    type_text(
        &mut manager,
        "a changed
",
    );
    assert_eq!(
        manager.begin_close(CloseScope::Tab(a_id)),
        CloseStep::Prompt(a_id)
    );
    assert!(!manager.set_tab_locked(a_id, true));
    assert!(!manager.tab_by_id(a_id).unwrap().is_locked());
    assert_eq!(manager.close_cancel(), CloseStep::Cancelled);
}

#[test]
fn tab_context_menu_is_wired_in_the_ui_source() {
    for needle in [
        "tab-context-menu-requested",
        "tab-context-rename",
        "tab-menu-can-rename",
        "tab-menu-locked",
        "tab-context-toggle-lock",
        "pinned-tab-items",
        "for entry in root.pinned-tab-items : TabCard",
        "for entry in root.tab-items : TabCard",
        "locked: bool",
        "if root.tab.locked : AppIcon",
        "commands: Icons.lock;",
        "clicked => { root.close-requested(root.tab.index); }",
        "tab-menu-dismissed",
        "tab-context-close",
        "tab-context-close-others",
        "tab-context-close-to-left",
        "tab-context-close-to-right",
        "tab-context-close-all",
        "text: @tr(\"Rename…\")",
        "@tr(\"Lock tab\")",
        "@tr(\"Unlock tab\")",
        "text: @tr(\"Close\")",
        "text: @tr(\"Close other tabs\")",
        "text: @tr(\"Close tabs to the left\")",
        "text: @tr(\"Close tabs to the right\")",
        "text: @tr(\"Close all tabs\")",
        "focus-tab-menu",
        "PointerEventButton.right",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
    let menu_start = crate::ui_source::window()
        .find("tab-menu-content := VerticalLayout")
        .expect("tab menu content");
    let menu = &crate::ui_source::window()[menu_start..];
    let rename = menu.find("tab-context-rename").expect("rename menu item");
    let lock = menu
        .find("tab-context-toggle-lock();")
        .expect("lock menu item");
    let close = menu.find("tab-context-close();").expect("close menu item");
    assert!(rename < lock, "rename must be the first tab menu item");
    assert!(lock < close, "lock must sit between rename and close");
    assert!(!crate::ui_source::window().contains("tab-menu-can-close-others"));
    assert!(!crate::ui_source::window().contains("tab-menu-can-close-to-left"));
    assert!(!crate::ui_source::window().contains("tab-menu-can-close-to-right"));
    assert!(!crate::ui_source::window().contains("tab-menu-can-close-all"));
    let pinned = crate::ui_source::window()
        .find("if root.pinned-tab-items.length > 0 : HorizontalLayout")
        .expect("pinned tab group");
    let scroll = crate::ui_source::window()
        .find("tabs-view := ScrollView")
        .expect("unlocked tab scroll view");
    assert!(
        pinned < scroll,
        "locked tabs must render outside the scrollable group"
    );
    assert!(
        !crate::ui_source::window().contains("if (!root.tab.locked)")
            && !crate::ui_source::window().contains("if (!tab.locked)"),
        "locked tabs must keep their close button"
    );
}
