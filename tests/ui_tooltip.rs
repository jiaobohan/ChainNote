//! Static guards for the shared tooltip host in `ui/controls.slint`.
//!
//! All tooltips are published into one window-level `TooltipHost`. Ownership
//! used to be derived from the tooltip text and the anchor geometry, so a
//! click that swapped the text (format bar, Wysiwyg/Source, read-only) or
//! reflowed the layout silently dropped the owner, and the tooltip stayed
//! visible after the pointer left until another control was hovered. A click
//! could also destroy the hovered source (dialog/menu button, rebuilt table
//! strip) before it ever saw a hover exit.
//!
//! These checks keep the stable per-source owner id, the hover-exit dismiss
//! and the click dismiss wiring from regressing. Real window behaviour is
//! covered by the current-platform GUI acceptance in
//! `doc/evidence/UI-tooltip-placement/`.

const CONTROLS: &str = include_str!("../ui/controls.slint");

/// Slice a top-level declaration up to its closing brace at column 0.
fn declaration(marker: &str) -> &'static str {
    let start = CONTROLS
        .find(marker)
        .unwrap_or_else(|| panic!("ui/controls.slint is missing {marker}"));
    let end = start
        + CONTROLS[start..]
            .find("\n}\n")
            .unwrap_or_else(|| panic!("{marker} has no top-level closing brace"));
    &CONTROLS[start..end]
}

#[test]
fn tooltip_host_exposes_a_stable_owner_and_a_dismiss_helper() {
    let host = declaration("export global TooltipHost");
    assert!(
        host.contains("in-out property <int> owner: 0;"),
        "the host needs an owner id instead of inferring it from text/anchor"
    );
    assert!(
        host.contains("public function new-owner() -> int"),
        "each TooltipSource needs a unique owner id"
    );
    assert!(
        host.contains("public function dismiss()"),
        "hover exits and clicks need one dismiss path"
    );
    assert!(
        host.contains("self.owner = 0;") && host.contains("self.visible = false;"),
        "dismiss must drop both visibility and ownership"
    );
}

#[test]
fn tooltip_ownership_is_not_derived_from_text_or_geometry() {
    let source = declaration("export component TooltipSource");
    assert!(
        source.contains("TooltipHost.owner == root.id"),
        "ownership must compare the stable id"
    );
    for stale in [
        "TooltipHost.text == root.text",
        "TooltipHost.anchor-x == root.anchor-x",
        "TooltipHost.anchor-y == root.anchor-y",
        "TooltipHost.anchor-width == root.anchor-width",
        "TooltipHost.anchor-height == root.anchor-height",
    ] {
        assert!(
            !source.contains(stale),
            "{stale} makes the owner lose the tooltip when a click swaps the text or reflows the layout"
        );
    }
    assert!(
        source.contains("init => { root.id = TooltipHost.new-owner(); }"),
        "the owner id must be allocated once on creation"
    );
}

#[test]
fn tooltip_text_keeps_following_the_owning_control() {
    let source = declaration("export component TooltipSource");
    assert!(
        source.contains("changed text =>"),
        "a toggle that renames itself must refresh the visible tooltip"
    );
    assert!(
        source.contains("TooltipHost.text = root.text;"),
        "the owner updates the host instead of re-publishing with a new identity"
    );
}

#[test]
fn a_hovered_source_never_steals_a_live_tooltip() {
    let source = declaration("export component TooltipSource");
    assert!(
        source.contains("if (TooltipHost.owner == 0) {"),
        "a focused control must not take the tooltip back from the hovered control every 500 ms"
    );
}

#[test]
fn leaving_a_control_dismisses_its_tooltip() {
    let source = declaration("export component TooltipSource");
    assert!(
        source.contains("} else if (TooltipHost.owner == root.id) {"),
        "hover exit must dismiss the tooltip this source still owns"
    );
    assert!(
        source.contains("TooltipHost.dismiss();"),
        "hover exit uses the shared dismiss helper"
    );
}

#[test]
fn clicking_a_shared_control_dismisses_the_tooltip() {
    for component in [
        "export component AppButton",
        "export component IconButton",
        "export component ToggleSwitch",
        "export component SelectButton",
        "export component HoverAction",
    ] {
        let body = declaration(component);
        assert!(
            body.contains("TooltipHost.dismiss();"),
            "{component} must dismiss its tooltip before the click can destroy the source"
        );
    }
}
