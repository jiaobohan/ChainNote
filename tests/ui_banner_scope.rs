//! Static UI checks for warning-banner placement.

mod ui_source;

#[test]
fn warning_banners_are_confined_to_the_editor_column() {
    let editor = crate::ui_source::window()
        .find("// Editor area.")
        .expect("editor area");
    let error = crate::ui_source::window()
        .find("// Non-blocking error strip.")
        .expect("error banner");
    let font = crate::ui_source::window()
        .find("// Non-blocking non-monospace font warning.")
        .expect("font warning");
    let pane = crate::ui_source::window()
        .find("// Virtualized editor pane used by both modes.")
        .expect("editor pane");

    assert!(
        editor < error && error < font && font < pane,
        "warnings must be declared inside the editor area before the pane"
    );

    let error_block = &crate::ui_source::window()[error..font];
    assert!(error_block.contains("x: root.folder-offset"));
    assert!(error_block.contains("height: root.error-banner-height"));
    let font_block = &crate::ui_source::window()[font..pane];
    assert!(font_block.contains("x: root.folder-offset"));
    assert!(font_block.contains("y: root.error-banner-height"));
}

#[test]
fn only_the_editor_viewport_reserves_banner_height() {
    let pane = crate::ui_source::window()
        .find("wysiwyg-pane := Rectangle {")
        .expect("editor pane");
    let pane_block = &crate::ui_source::window()[pane..];
    assert!(pane_block.contains("y: root.editor-banner-height + root.search-bar-height"));
    assert!(
        pane_block.contains("parent.height - root.editor-banner-height - root.search-bar-height")
    );

    assert!(
        crate::ui_source::window().contains("y: root.editor-banner-height;\n"),
        "the search toolbar must move below the warnings"
    );
}
