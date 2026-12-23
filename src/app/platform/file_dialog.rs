//! Native file dialogs behind one cross-platform interface.
//!
//! `rfd` provides the Windows, macOS and Linux implementations. Keeping this
//! wrapper means the UI bridge never depends on a specific dialog crate.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use rfd::FileDialog;
use thiserror::Error;

use crate::app::i18n;

/// Native dialog filter shared by the open dialog and image insertion picker.
const IMAGE_FILTER_LABEL: &str =
    "Images (*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.ico;*.svg;*.svgz)";
const IMAGE_DIALOG_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "svgz",
];

#[derive(Debug, Error)]
pub enum DialogError {
    #[error("file dialog is unavailable: {0}")]
    Unavailable(String),

    #[error("file dialog failed: {0}")]
    Failed(String),
}

impl DialogError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Unavailable(error) => i18n::trf(
                "File dialog is unavailable: {error}",
                &[("error", error.clone())],
            ),
            Self::Failed(error) => {
                i18n::trf("File dialog failed: {error}", &[("error", error.clone())])
            }
        }
    }
}

/// A native window that owns the dialog.
///
/// The blanket implementation accepts Slint's window handle (or any other
/// `raw-window-handle` 0.6 provider) without making this module depend on Slint.
pub trait DialogParent: HasWindowHandle + HasDisplayHandle {}

impl<T: HasWindowHandle + HasDisplayHandle + ?Sized> DialogParent for T {}

/// Only one native dialog may run at a time.
///
/// `rfd`'s synchronous dialogs run a nested event loop, so the application can
/// dispatch another dialog request while the first one is still open. That
/// used to stack dialogs behind the main window and look like a freeze.
struct DialogGate(AtomicBool);

impl DialogGate {
    const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    fn try_acquire(&self) -> Option<DialogGuard<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| DialogGuard { gate: self })
    }
}

struct DialogGuard<'a> {
    gate: &'a DialogGate,
}

impl Drop for DialogGuard<'_> {
    fn drop(&mut self) {
        self.gate.0.store(false, Ordering::Release);
    }
}

static DIALOG_GATE: DialogGate = DialogGate::new();

fn active_dialog() -> Option<DialogGuard<'static>> {
    DIALOG_GATE.try_acquire()
}

fn dialog(parent: Option<&dyn DialogParent>) -> FileDialog {
    let dialog = FileDialog::new();
    match parent {
        Some(parent) => dialog.set_parent(parent),
        None => dialog,
    }
}

/// Ask the user for a file to open. `None` means the dialog was cancelled or
/// another native dialog is already active.
pub fn open_file(parent: Option<&dyn DialogParent>) -> Result<Option<PathBuf>, DialogError> {
    let Some(_active) = active_dialog() else {
        return Ok(None);
    };
    Ok(dialog(parent)
        .set_title(i18n::tr("Open file"))
        .add_filter(
            "Markdown (*.md;*.markdown;*.mdown)",
            &["md", "markdown", "mdown"],
        )
        .add_filter(IMAGE_FILTER_LABEL, IMAGE_DIALOG_EXTENSIONS)
        .add_filter("Text (*.txt)", &["txt"])
        .add_filter("All files (*.*)", &["*"])
        .pick_file())
}

/// Ask the user for one or more image files to insert into the active document.
/// `None` means the dialog was cancelled or another native dialog is active.
pub fn pick_images(parent: Option<&dyn DialogParent>) -> Result<Option<Vec<PathBuf>>, DialogError> {
    let Some(_active) = active_dialog() else {
        return Ok(None);
    };
    Ok(dialog(parent)
        .set_title(i18n::tr("Insert image"))
        .add_filter(IMAGE_FILTER_LABEL, IMAGE_DIALOG_EXTENSIONS)
        .pick_files())
}

/// Ask the user for a folder to open as the workspace sidebar root.
/// `None` means the dialog was cancelled or another native dialog is active.
pub fn open_folder(parent: Option<&dyn DialogParent>) -> Result<Option<PathBuf>, DialogError> {
    let Some(_active) = active_dialog() else {
        return Ok(None);
    };
    Ok(dialog(parent)
        .set_title(i18n::tr("Open folder"))
        .pick_folder())
}

/// Ask the user for a save path. `None` means the dialog was cancelled or
/// another native dialog is already active.
pub fn save_file(
    default_name: &str,
    parent: Option<&dyn DialogParent>,
) -> Result<Option<PathBuf>, DialogError> {
    let Some(_active) = active_dialog() else {
        return Ok(None);
    };
    Ok(dialog(parent)
        .set_title(i18n::tr("Save Markdown file"))
        .add_filter(
            "Markdown (*.md;*.markdown;*.mdown)",
            &["md", "markdown", "mdown"],
        )
        .add_filter("Text (*.txt)", &["txt"])
        .add_filter("All files (*.*)", &["*"])
        .set_file_name(default_name)
        .save_file())
}

#[cfg(test)]
mod tests {
    use super::{DialogGate, IMAGE_DIALOG_EXTENSIONS};

    #[test]
    fn image_dialog_filter_matches_the_supported_extensions() {
        assert_eq!(
            IMAGE_DIALOG_EXTENSIONS,
            crate::app::image_service::IMAGE_EXTENSIONS
        );
    }

    #[test]
    fn only_one_native_dialog_can_be_active() {
        let gate = DialogGate::new();
        let first = gate.try_acquire().expect("first dialog should acquire");
        assert!(gate.try_acquire().is_none());
        drop(first);
        assert!(gate.try_acquire().is_some());
    }
}
