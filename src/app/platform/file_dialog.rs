//! Native file dialogs behind one cross-platform interface.
//!
//! `rfd` provides the Windows, macOS and Linux implementations. Keeping this
//! wrapper means the UI bridge never depends on a specific dialog crate.

use std::path::PathBuf;

use rfd::FileDialog;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DialogError {
    #[error("file dialog is unavailable: {0}")]
    Unavailable(String),

    #[error("file dialog failed: {0}")]
    Failed(String),
}

/// Ask the user for a file to open. `None` means the dialog was cancelled.
pub fn open_file() -> Result<Option<PathBuf>, DialogError> {
    Ok(FileDialog::new()
        .set_title("Open Markdown file")
        .add_filter(
            "Markdown (*.md;*.markdown;*.mdown)",
            &["md", "markdown", "mdown"],
        )
        .add_filter("Text (*.txt)", &["txt"])
        .add_filter("All files (*.*)", &["*"])
        .pick_file())
}

/// Ask the user for a folder to open as the workspace sidebar root.
/// `None` means the dialog was cancelled.
pub fn open_folder() -> Result<Option<PathBuf>, DialogError> {
    Ok(FileDialog::new().set_title("Open folder").pick_folder())
}

/// Ask the user for a save path. `None` means the dialog was cancelled.
pub fn save_file(default_name: &str) -> Result<Option<PathBuf>, DialogError> {
    Ok(FileDialog::new()
        .set_title("Save Markdown file")
        .add_filter(
            "Markdown (*.md;*.markdown;*.mdown)",
            &["md", "markdown", "mdown"],
        )
        .add_filter("Text (*.txt)", &["txt"])
        .add_filter("All files (*.*)", &["*"])
        .set_file_name(default_name)
        .save_file())
}
