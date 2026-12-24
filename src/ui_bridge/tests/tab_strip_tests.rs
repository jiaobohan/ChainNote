use super::{tab_scroll_target, tab_wheel_target, unlocked_tab_index};

#[test]
fn zero_viewport_is_ignored_before_the_first_layout() {
    assert_eq!(tab_scroll_target(0, 154.0, 156.0, 0.0, 0.0), None);
    assert_eq!(tab_scroll_target(0, 154.0, 156.0, 1.0, -153.0), None);
}

#[test]
fn locked_tabs_have_no_scroll_index() {
    assert_eq!(unlocked_tab_index(0, 2), None);
    assert_eq!(unlocked_tab_index(2, 2), Some(0));
    assert_eq!(unlocked_tab_index(5, 2), Some(3));
}

#[test]
fn first_tab_resets_a_stale_initial_scroll() {
    assert_eq!(tab_scroll_target(0, 154.0, 156.0, 800.0, -153.0), Some(0.0));
}

#[test]
fn active_tab_is_scrolled_into_view() {
    let scroll = tab_scroll_target(7, 154.0, 156.0, 600.0, 0.0).unwrap();
    let left = 7.0 * 156.0;
    assert!(scroll < 0.0);
    assert!(left + 154.0 <= -scroll + 600.0 + 0.01);
    assert!(left >= -scroll - 0.01);
}

#[test]
fn wheel_ignores_a_tab_strip_that_fits() {
    assert_eq!(tab_wheel_target(-60.0, 0.0, 800.0, 400.0), None);
    assert_eq!(tab_wheel_target(-60.0, 0.0, 0.0, 400.0), None);
    assert_eq!(tab_wheel_target(0.0, 0.0, 600.0, 1000.0), None);
}

#[test]
fn wheel_scrolls_the_overflowing_tab_strip_horizontally() {
    assert_eq!(tab_wheel_target(-60.0, 0.0, 600.0, 1000.0), Some(-60.0));
    assert_eq!(tab_wheel_target(60.0, -60.0, 600.0, 1000.0), Some(0.0));
}

#[test]
fn wheel_clamps_to_the_tab_strip_bounds() {
    assert_eq!(
        tab_wheel_target(-100.0, -350.0, 600.0, 1000.0),
        Some(-400.0)
    );
    assert_eq!(tab_wheel_target(-60.0, -400.0, 600.0, 1000.0), None);
    assert_eq!(tab_wheel_target(100.0, -20.0, 600.0, 1000.0), Some(0.0));
}
