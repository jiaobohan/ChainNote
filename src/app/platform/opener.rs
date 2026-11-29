//! Cross-platform external link and local-path opener.
//!
//! The controller decides whether an external link may be opened; this module
//! rechecks the same whitelist before handing the URL to the operating system.
//! Local paths are only handed to the OS after an explicit file-tree action
//! and are never routed through a shell; local Markdown links open in-app via
//! `link_service` instead.

use std::path::Path;

use crate::app::i18n;
use crate::core::markdown::is_allowed_link;

/// Error returned when a link cannot be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("Link protocol is not allowed")]
    Blocked,
    #[error("Could not open link: {0}")]
    Failed(String),
    #[error("Could not open file: {0}")]
    FileFailed(String),
}

impl OpenError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Blocked => i18n::tr("Link protocol is not allowed").to_owned(),
            Self::Failed(error) => {
                i18n::trf("Could not open link: {error}", &[("error", error.clone())])
            }
            Self::FileFailed(error) => {
                i18n::trf("Could not open file: {error}", &[("error", error.clone())])
            }
        }
    }
}

/// Open an `http`/`https`/`mailto` link with the system default application.
pub fn open_external(url: &str) -> Result<(), OpenError> {
    if !is_allowed_link(url) {
        return Err(OpenError::Blocked);
    }
    open::that_detached(url).map_err(|error| OpenError::Failed(error.to_string()))
}

/// Open a local file or folder with the system default application.
pub fn open_local_path(path: &Path) -> Result<(), OpenError> {
    open::that_detached(path).map_err(|error| OpenError::FileFailed(error.to_string()))
}

/// Testable variant with an injected opener.
pub fn open_external_with(
    url: &str,
    opener: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), OpenError> {
    if !is_allowed_link(url) {
        return Err(OpenError::Blocked);
    }
    opener(url).map_err(OpenError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_schemes_never_reach_the_opener() {
        let mut called = false;
        let result = open_external_with("javascript:alert(1)", |_| {
            called = true;
            Ok(())
        });
        assert!(matches!(result, Err(OpenError::Blocked)));
        assert!(!called);
    }

    #[test]
    fn allowed_schemes_reach_the_opener() {
        let mut opened = String::new();
        let result = open_external_with("https://example.com/a", |url| {
            opened = url.to_owned();
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(opened, "https://example.com/a");
    }

    #[test]
    fn opener_failure_is_reported() {
        let result = open_external_with("mailto:a@example.com", |_| Err("no browser".into()));
        assert!(matches!(result, Err(OpenError::Failed(message)) if message == "no browser"));
    }
}
