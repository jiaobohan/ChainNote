//! Static checks for the left activity rail and its shared button primitive.
//!
//! These checks keep the intentional order, grouping and accessibility hooks
//! from drifting.

mod ui_source;

const CONTROLS: &str = include_str!("../ui/controls.slint");

/// Compare Slint snippets without depending on indentation after a layout move.
fn compact(source: &str) -> String {
    source.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rail_source() -> &'static str {
    crate::ui_source::file("regions/activity-rail.slint")
}

#[test]
fn activity_rail_groups_document_workspace_and_utility_actions() {
    let rail = rail_source();
    let order = [
        "icon: Icons.new-file;",
        "icon: Icons.open-file;",
        "icon: Icons.folder-open;",
        "icon: Icons.file-tree;",
        "icon: Icons.outline;",
        "icon: Icons.child-nodes;",
        "icon: Icons.history;",
        "icon: Icons.settings;",
    ];

    let mut previous = 0;
    for needle in order {
        let position = rail
            .find(needle)
            .unwrap_or_else(|| panic!("activity rail is missing {needle}"));
        assert!(
            position >= previous,
            "activity rail order changed before {needle}"
        );
        previous = position;
    }

    assert!(
        !rail.contains("icon: Icons.search;"),
        "find is reached from Ctrl+F, the more menu and the search bar close button instead"
    );
    assert!(rail.contains("button-width: Theme.metrics.rail-width;"));
    assert!(rail.contains("show-active-indicator: true;"));
    assert!(rail.contains("padding-top: Theme.space.xxs;"));
    assert!(rail.contains("vertical-stretch: 1;"));
    assert!(
        !rail.contains("y: 41px;"),
        "rail should not use magic y coordinates"
    );
}

#[test]
fn file_tree_without_a_workspace_opens_the_folder_picker() {
    let rail = rail_source();
    assert!(compact(rail).contains(&compact(
        "if (root.folder-visible) {\n            root.folder-sidebar-visible = !root.folder-sidebar-visible;\n            root.focus-editor();\n        } else {\n            root.open-folder-requested();\n        }"
    )));
}

#[test]
fn child_nodes_toggle_stays_visible_but_disabled_without_a_document_path() {
    let rail = rail_source();
    assert!(
        rail.contains("if root.folder-visible && root.folder-document-mode : IconButton"),
        "the child-nodes toggle must stay in the rail while a document-node workspace is open"
    );
    assert!(
        rail.contains("enabled: root.children-panel-available;"),
        "a new untitled document must disable the toggle instead of hiding it"
    );
    assert!(
        rail.contains("Save the document to see its child nodes"),
        "the disabled toggle keeps an explanatory tooltip"
    );
}

#[test]
fn side_panels_start_at_the_window_top_and_stop_above_the_status_bar() {
    assert!(
        crate::ui_source::window().contains(
            "property <length> side-panel-height: max(0px, root.height - Theme.metrics.status-height);"
        ),
        "side panels need a shared height above the status bar"
    );
    assert_eq!(
        crate::ui_source::window()
            .lines()
            .filter(|line| line.trim() == "height: root.side-panel-height;")
            .count(),
        4,
        "rail, folder pane, folder drag and outline drag must use the shared height"
    );
    assert!(
        crate::ui_source::window().contains("property <length> outline-pane-height:"),
        "the outline height must yield space to the child nodes panel"
    );
    let window = crate::ui_source::file("app-window.slint");
    let status = window.find("status-bar := StatusBar").expect("status bar");
    let rail = window
        .find("activity-rail := ActivityRail")
        .expect("activity rail");
    let outline_drag = window
        .find("outline-drag := Rectangle")
        .expect("outline drag");
    let first_overlay = window.find("more-menu := MoreMenu").expect("overflow menu");
    assert!(
        rail > status && outline_drag > status && outline_drag < first_overlay,
        "side panels must live outside the center VStack so they reach the window top"
    );
}

#[test]
fn folder_header_root_target_does_not_hardcode_the_action_width() {
    assert!(!crate::ui_source::window().contains("width: max(0px, parent.width - 124px);"));
    assert!(crate::ui_source::window().contains("folder-root-target := Rectangle"));
    assert!(crate::ui_source::window().contains("folder-root-touch := TouchArea"));
    assert!(crate::ui_source::window().contains("button-size: 28px;"));
}

#[test]
fn icon_button_exposes_the_full_rail_hit_target_and_accessible_tooltips() {
    assert!(CONTROLS.contains("button-width: self.button-size;"));
    assert!(CONTROLS.contains("visual-size: self.button-size;"));
    assert!(CONTROLS.contains("show-active-indicator: false;"));
    assert!(CONTROLS.contains("i-disabled-hover := TouchArea"));
    assert!(
        CONTROLS.contains(
            "hovered: i-touch.has-hover || i-disabled-hover.has-hover || root.has-focus;"
        )
    );
}

#[test]
fn outline_keeps_its_panel_without_an_empty_state_placeholder() {
    for needle in [
        "x: root.width - root.outline-width;",
        "width: root.outline-visible ? root.outline-width : 0px;",
        "height: root.outline-pane-height;",
        "visible: root.outline-visible;",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "the outline panel shell must stay unchanged: {needle}"
        );
    }
    assert!(
        !crate::ui_source::window().contains("This document has no headings"),
        "an empty outline list must not render placeholder copy"
    );
    assert!(
        !crate::ui_source::window().contains("outline-items.length == 0"),
        "the outline list must stay the only content when entries exist"
    );
    let po = include_str!("../translations/zh_CN/LC_MESSAGES/chainnote.po").replace("\r\n", "\n");
    assert!(
        !po.contains("This document has no headings"),
        "remove the retired empty-state translation entry"
    );
}
