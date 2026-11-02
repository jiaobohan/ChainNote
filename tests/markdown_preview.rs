//! M5 controller integration: preview refresh and link confirmation state.

use chainnote::EditorController;
use chainnote::app::editor_controller::LinkDecision;

fn edit(controller: &mut EditorController, text: &str) {
    controller.on_text_edited(text.to_owned());
}

#[test]
fn preview_refreshes_only_when_the_revision_changes() {
    let mut controller = EditorController::new();
    edit(&mut controller, "# title\n\nbody\n");

    assert!(controller.refresh_preview());
    assert!(!controller.refresh_preview());

    let first = controller
        .preview()
        .expect("preview after refresh")
        .debug_text();
    assert!(first.contains("heading"));
    assert!(first.contains("body"));

    edit(&mut controller, "# title\n\nbody changed\n");
    assert!(controller.refresh_preview());
    let second = controller
        .preview()
        .expect("preview after edit")
        .debug_text();
    assert_ne!(first, second);
    assert!(second.contains("body changed"));
}

#[test]
fn preview_refresh_does_not_change_document_or_cursor() {
    let mut controller = EditorController::new();
    edit(&mut controller, "before **bold** after\n");
    controller.update_cursor(3, 3);
    let revision = controller.document().revision();
    let dirty = controller.is_dirty();
    let cursor = controller.cursor();
    let anchor = controller.anchor();

    assert!(controller.refresh_preview());

    assert_eq!(controller.document().revision(), revision);
    assert_eq!(controller.is_dirty(), dirty);
    assert_eq!(controller.cursor(), cursor);
    assert_eq!(controller.anchor(), anchor);
    assert_eq!(controller.document().text(), "before **bold** after\n");
}

#[test]
fn new_and_open_documents_invalidate_the_preview() {
    let mut controller = EditorController::new();
    assert!(controller.refresh_preview());
    assert!(controller.preview().is_some());

    controller.new_document();
    assert!(controller.preview().is_none());
    assert!(controller.refresh_preview());
    assert!(
        controller
            .preview()
            .expect("empty preview")
            .blocks
            .is_empty()
    );
}

#[test]
fn undo_and_redo_refresh_to_the_matching_model() {
    let mut controller = EditorController::new();
    edit(&mut controller, "**one**\n");
    controller.refresh_preview();
    let one = controller.preview().expect("first preview").debug_text();

    edit(&mut controller, "**one**\n\n**two**\n");
    controller.refresh_preview();
    let two = controller.preview().expect("second preview").debug_text();
    assert_ne!(one, two);

    assert!(controller.undo());
    assert!(controller.refresh_preview());
    let undone = controller.preview().expect("undone preview").debug_text();
    assert!(!undone.contains("two"));

    assert!(controller.redo());
    assert!(controller.refresh_preview());
    let redone = controller.preview().expect("redone preview").debug_text();
    assert!(redone.contains("two"));
}

#[test]
fn safe_links_require_confirmation_and_are_taken_once() {
    let mut controller = EditorController::new();
    edit(&mut controller, "[link](https://example.com)\n");

    assert_eq!(
        controller.request_link("https://example.com"),
        LinkDecision::Confirm
    );
    assert_eq!(controller.pending_link(), Some("https://example.com"));
    assert_eq!(
        controller.take_pending_link().as_deref(),
        Some("https://example.com")
    );
    assert!(controller.pending_link().is_none());
}

#[test]
fn unsafe_links_are_rejected_with_an_error() {
    let mut controller = EditorController::new();
    for url in [
        "javascript:alert(1)",
        "file:///C:/secret.txt",
        "data:text/html,hello",
        "docs/local.md",
    ] {
        assert_eq!(
            controller.request_link(url),
            LinkDecision::Rejected,
            "{url}"
        );
        assert!(controller.pending_link().is_none(), "{url}");
        assert!(
            controller
                .error_message()
                .is_some_and(|message| message.contains("http")),
            "{url}"
        );
        controller.dismiss_error();
    }
}

#[test]
fn cancelling_a_pending_link_clears_it() {
    let mut controller = EditorController::new();
    assert_eq!(
        controller.request_link("mailto:a@example.com"),
        LinkDecision::Confirm
    );
    controller.cancel_pending_link();
    assert!(controller.pending_link().is_none());
}
