//! ChainNote library surface.
//!
//! `core` contains UI- and filesystem-independent document logic.
//! `app` contains the editor controller, filesystem service and platform adapters.
//!
//! The Slint UI lives in `src/main.rs` and `ui/`; nothing in this library
//! depends on Slint.

pub mod app;
pub mod core;

pub use app::editor_controller::EditorController;
pub use app::file_service::{
    FileContent, FileError, SaveContent, SaveError, read as read_file, save_document,
    save_document_as, write_atomic as write_file_atomic,
};
pub use app::tab_manager::{Tab, TabId, TabManager};
pub use core::document::{Document, LineCol, LineEnding, LineIndex};
pub use core::editor_window::EditorWindow;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_smoke_test() {
        let mut document = Document::untitled();
        assert!(!document.is_dirty());
        assert!(document.replace_all("hello\n".to_owned()));
        assert!(document.is_dirty());
        assert_eq!(document.line_index().line_count(), 2);
        assert_eq!(document.line_ending(), LineEnding::Lf);
    }
}
