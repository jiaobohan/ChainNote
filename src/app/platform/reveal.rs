//! Open the system file manager at a file or directory.
//!
//! The UI never builds shell command lines; this module centralizes the
//! Windows/macOS/Linux differences and reports spawn failures to the caller.

use std::path::Path;
use std::process::Command;

use thiserror::Error;

use crate::app::i18n;
use crate::app::platform::paths;

/// Error returned when the file manager cannot be started.
#[derive(Debug, Error)]
pub enum RevealError {
    #[error("Could not open the file manager: {0}")]
    Failed(String),
    #[error("This platform does not support revealing files in the file manager")]
    UnsupportedReveal,
    #[error("This platform does not support the file manager")]
    UnsupportedFolder,
}

impl RevealError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Failed(error) => i18n::trf(
                "Could not open the file manager: {error}",
                &[("error", error.clone())],
            ),
            Self::UnsupportedReveal => {
                i18n::tr("This platform does not support revealing files in the file manager")
                    .to_owned()
            }
            Self::UnsupportedFolder => {
                i18n::tr("This platform does not support the file manager").to_owned()
            }
        }
    }
}

/// Show a file in its containing folder and select it when supported.
pub fn show_in_folder(path: &Path) -> Result<(), RevealError> {
    let path = paths::storage_path(&paths::absolute_path(path));
    show_in_folder_impl(&path)
}

/// Open a directory in the system file manager.
pub fn open_folder(path: &Path) -> Result<(), RevealError> {
    let path = paths::storage_path(&paths::absolute_path(path));
    open_folder_impl(&path)
}

fn spawn_error(program: &str, error: std::io::Error) -> RevealError {
    RevealError::Failed(format!("{program}: {error}"))
}

#[cfg(windows)]
fn show_in_folder_impl(path: &Path) -> Result<(), RevealError> {
    // Explorer expects `/select,<path>` as one argument. Building it as an
    // OsString keeps non-UTF-8 Windows paths intact.
    let mut argument = std::ffi::OsString::from("/select,");
    argument.push(path.as_os_str());
    Command::new("explorer.exe")
        .arg(argument)
        .spawn()
        .map(|_| ())
        .map_err(|error| spawn_error("explorer.exe", error))
}

#[cfg(windows)]
fn open_folder_impl(path: &Path) -> Result<(), RevealError> {
    Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| spawn_error("explorer.exe", error))
}

#[cfg(target_os = "macos")]
fn show_in_folder_impl(path: &Path) -> Result<(), RevealError> {
    Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| spawn_error("open", error))
}

#[cfg(target_os = "macos")]
fn open_folder_impl(path: &Path) -> Result<(), RevealError> {
    Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| spawn_error("open", error))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn show_in_folder_impl(path: &Path) -> Result<(), RevealError> {
    let parent = path.parent().unwrap_or(path);
    Command::new("xdg-open")
        .arg(parent)
        .spawn()
        .map(|_| ())
        .map_err(|error| spawn_error("xdg-open", error))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_folder_impl(path: &Path) -> Result<(), RevealError> {
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| spawn_error("xdg-open", error))
}

#[cfg(not(any(unix, windows)))]
fn show_in_folder_impl(_path: &Path) -> Result<(), RevealError> {
    Err(RevealError::UnsupportedReveal)
}

#[cfg(not(any(unix, windows)))]
fn open_folder_impl(_path: &Path) -> Result<(), RevealError> {
    Err(RevealError::UnsupportedFolder)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn explorer_select_argument_contains_the_path() {
        let mut argument = std::ffi::OsString::from("/select,");
        argument.push(Path::new(r"C:\notes\a.md"));
        assert_eq!(argument.to_string_lossy(), r"/select,C:\notes\a.md");
    }
}
