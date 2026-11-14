//! Cross-platform external link and local-path opener.
//!
//! The controller decides whether a link may be opened; this module rechecks
//! the same whitelist before handing the URL to the operating system. Local
//! paths are only opened after an explicit user action in the file tree and are
//! never routed through a shell.

use std::path::Path;

use crate::core::markdown::is_allowed_link;

/// Error returned when a link cannot be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("链接协议不在允许列表中")]
    Blocked,
    #[error("无法打开链接：{0}")]
    Failed(String),
    #[error("无法打开文件：{0}")]
    FileFailed(String),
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
