use super::*;

#[test]
fn shell_notice_is_not_stored_on_the_active_tab() {
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        FolderTree::default(),
        None,
    );
    *shared.transient_error.borrow_mut() = Some("无法打开图片.png".to_owned());
    assert!(shared.tabs.borrow().active().error_message().is_none());
    assert_eq!(
        visible_error_message(
            shared.transient_error.borrow().as_deref(),
            shared.tabs.borrow().active().error_message(),
        ),
        Some("无法打开图片.png")
    );

    clear_transient_error(&shared);
    assert!(shared.transient_error.borrow().is_none());
    assert!(visible_error_message(None, None).is_none());
}

#[test]
fn controller_error_remains_visible_without_a_shell_notice() {
    assert_eq!(
        visible_error_message(None, Some("保存失败")),
        Some("保存失败")
    );
    assert_eq!(
        visible_error_message(Some("打开失败"), Some("保存失败")),
        Some("保存失败")
    );
}
