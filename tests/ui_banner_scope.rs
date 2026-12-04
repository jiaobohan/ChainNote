//! Static UI checks for warning-banner placement.

const WINDOW: &str = include_str!("../ui/app-window.slint");

#[test]
fn warning_banners_are_confined_to_the_editor_column() {
    let editor = WINDOW.find("// Editor area.").expect("editor area");
    let error = WINDOW
        .find("// Non-blocking error strip.")
        .expect("error banner");
    let font = WINDOW
        .find("// Non-blocking non-monospace font warning.")
        .expect("font warning");
    let pane = WINDOW
        .find("// Virtualized editor pane used by both modes.")
        .expect("editor pane");

    assert!(
        editor < error && error < font && font < pane,
        "warnings must be declared inside the editor area before the pane"
    );

    let error_block = &WINDOW[error..font];
    assert!(error_block.contains("x: root.folder-offset"));
    assert!(error_block.contains("height: root.error-banner-height"));
    let font_block = &WINDOW[font..pane];
    assert!(font_block.contains("x: root.folder-offset"));
    assert!(font_block.contains("y: root.error-banner-height"));
}

#[test]
fn only_the_editor_viewport_reserves_banner_height() {
    let pane = WINDOW
        .find("wysiwyg-pane := Rectangle {")
        .expect("editor pane");
    let pane_block = &WINDOW[pane..];
    assert!(pane_block.contains("y: root.editor-banner-height + root.search-bar-height"));
    assert!(
        pane_block.contains("parent.height - root.editor-banner-height - root.search-bar-height")
    );

    assert!(
        WINDOW.contains("y: root.editor-banner-height;\n"),
        "the search toolbar must move below the warnings"
    );
}
