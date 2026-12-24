use super::*;

#[test]
fn outline_jump_cancels_a_pending_layout_scroll_restore() {
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        FolderTree::default(),
        None,
    );
    // `refresh_active_wrap` schedules a deferred restore of the pre-jump
    // viewport after it rewraps the target heading.
    let pending = shared.begin_scroll_restore();
    assert!(shared.scroll_restore_is_current(pending));

    // The jump computes and applies its own target; the timer must not run.
    shared.claim_viewport();
    assert!(!shared.scroll_restore_is_current(pending));

    let next_layout_pass = shared.begin_scroll_restore();
    assert!(shared.scroll_restore_is_current(next_layout_pass));
}

#[test]
fn jump_path_claims_the_viewport_before_setting_the_target_scroll() {
    let source = include_str!("../outline.rs");
    let start = source.find("fn jump_to_source_offset").unwrap();
    let body = &source[start..=start + source[start..].find("\n}\n").unwrap()];
    let sync = body.find("wysiwyg::sync_caret").unwrap();
    let claim = body.find("shared.claim_viewport()").unwrap();
    let target = body.find("wysiwyg::scroll_top_for_row").unwrap();
    assert!(
        sync < claim && claim < target,
        "the jump must cancel pending layout restores after sync_caret and before scrolling"
    );
}

#[test]
fn search_reveal_cancels_a_pending_layout_scroll_restore() {
    let shared = Shared::new(
        TabManager::new(),
        Settings::default(),
        FolderTree::default(),
        None,
    );
    // Moving the search selection to another row reveals that row's
    // markers, so `sync_caret` schedules a restore of the pre-search
    // viewport.
    let pending = shared.begin_scroll_restore();
    assert!(shared.scroll_restore_is_current(pending));

    shared.claim_viewport();
    assert!(!shared.scroll_restore_is_current(pending));
}

#[test]
fn search_reveal_claims_the_viewport_before_the_match_scroll() {
    let source = include_str!("../search.rs");
    let start = source.find("fn reveal_search_selection").unwrap();
    let body = &source[start..=start + source[start..].find("\n}\n").unwrap()];
    let sync = body.find("wysiwyg::sync_caret").unwrap();
    let claim = sync + body[sync..].find("shared.claim_viewport()").unwrap();
    let target = claim + body[claim..].find("scroll_search_match_into_view").unwrap();
    assert!(
        sync < claim && claim < target,
        "search must cancel pending layout restores after sync_caret and before revealing the match"
    );
}
