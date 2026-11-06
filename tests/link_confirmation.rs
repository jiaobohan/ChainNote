//! Link confirmation state for WYSIWYG and Source mode.
//!
//! The M5 split preview panel was removed in the W2 font-metric cleanup; the
//! parser/model it used remains shared with WYSIWYG and analysis.

use chainnote::EditorController;
use chainnote::app::editor_controller::LinkDecision;

fn edit(controller: &mut EditorController, text: &str) {
    controller.on_text_edited(text.to_owned());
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
