//! Static wiring checks for right-click retargeting while a menu is open.
//!
//! The actual hit-test replay lives in `src/ui_bridge`; these checks keep every
//! menu surface (including menu rows and flyouts) routed through the same
//! `MenuHost.retarget` callback so one overlay cannot silently swallow a
//! right click again.

mod ui_source;

#[test]
fn every_menu_surface_routes_right_clicks_to_the_content_below() {
    const CONTROLS: &str = include_str!("../ui/controls.slint");

    assert!(CONTROLS.contains("export global MenuHost"));
    assert!(CONTROLS.contains("callback retarget(length, length)"));
    assert!(CONTROLS.contains("event.button == PointerEventButton.right"));
    assert!(CONTROLS.contains("MenuHost.retarget("));

    // more, editor context, format flyout, insert flyout, folder and tab menus.
    let routed = crate::ui_source::window()
        .matches("MenuHost.retarget(")
        .count();
    assert!(
        routed >= 6,
        "only {routed} menu surfaces route right clicks; expected at least 6"
    );
    assert!(crate::ui_source::window().contains("export { MenuHost } from \"controls.slint\""));
}
