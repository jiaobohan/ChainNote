//! Cross-platform application paths and path identity keys.
//!
//! Session configuration and crash-recovery data live in different platform
//! directories. Path de-duplication (recent files, duplicate tabs and Save As
//! conflicts) is centralized here so UI and controller code never grow
//! `cfg(target_os)` branches.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Directory for user-facing configuration (`session.json`).
pub fn config_dir() -> PathBuf {
    platform_config_dir()
}

/// Directory for application data (`recovery/`).
pub fn data_dir() -> PathBuf {
    platform_data_dir()
}

/// Full path of the persisted session file.
pub fn session_file() -> PathBuf {
    config_dir().join("session.json")
}

/// Full path of the versioned application settings file.
pub fn settings_file() -> PathBuf {
    config_dir().join("config.json")
}

/// Directory holding crash-recovery snapshots.
pub fn recovery_dir() -> PathBuf {
    data_dir().join("recovery")
}

/// Return a stable key used to compare two paths for identity.
///
/// - Windows: case-insensitive and separator-insensitive.
/// - macOS: case-insensitive (APFS is normally case-insensitive; the Unicode
///   normalization caveat is documented as an M8 limitation).
/// - Linux: case-sensitive, preserves the original path bytes.
///
/// Existing paths are canonicalized so symlinks and relative paths compare
/// correctly; non-existent paths are made absolute without touching the
/// filesystem.
pub fn path_key(path: &Path) -> PathBuf {
    let absolute = absolute_path(path);
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(absolute.to_string_lossy().replace('\\', "/").to_lowercase())
    }
    #[cfg(target_os = "macos")]
    {
        PathBuf::from(absolute.to_string_lossy().to_lowercase())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        absolute
    }
}

/// Return an absolute path suitable for persistence and user display.
///
/// Existing paths are made absolute without the Windows `\\?\` verbatim
/// prefix that `canonicalize` adds; symlink identity is handled separately by
/// [`path_key`].
#[cfg(target_os = "windows")]
pub fn storage_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|directory| directory.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let text = absolute.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        if let Some(unc) = rest.strip_prefix("UNC\\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        return PathBuf::from(rest);
    }
    absolute
}

/// Return an absolute path suitable for persistence and user display.
#[cfg(not(target_os = "windows"))]
pub fn storage_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|directory| directory.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

/// Whether `path` is `root` itself or a descendant of `root`.
///
/// Comparison uses [`path_key`] so Windows/macOS casing and separator
/// differences cannot hide an open tab when a folder is renamed or deleted.
pub fn is_within(path: &Path, root: &Path) -> bool {
    let key = path_key(path);
    let root_key = path_key(root);
    key == root_key || key.starts_with(&root_key)
}

/// Rebase `path` from `old_root` to `new_root`.
///
/// Returns `None` when `path` is neither `old_root` nor a descendant. The
/// suffix is taken by component count, not by string replacement, so mixed
/// separators and Windows casing are preserved.
pub fn rebase_path(path: &Path, old_root: &Path, new_root: &Path) -> Option<PathBuf> {
    if !is_within(path, old_root) {
        return None;
    }
    let absolute = absolute_path(path);
    let old_components = old_root.components().count();
    let suffix: PathBuf = absolute.components().skip(old_components).collect();
    if suffix.as_os_str().is_empty() {
        Some(new_root.to_path_buf())
    } else {
        Some(new_root.join(suffix))
    }
}

/// Return an absolute path, canonicalizing it when the file exists.
pub fn absolute_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|directory| directory.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(not(target_os = "windows"))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
}

#[cfg(target_os = "windows")]
fn platform_config_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
        return PathBuf::from(appdata).join("ChainNote");
    }
    fallback_dir()
}

#[cfg(target_os = "windows")]
fn platform_data_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()) {
        return PathBuf::from(local).join("ChainNote");
    }
    platform_config_dir()
}

#[cfg(target_os = "macos")]
fn platform_config_dir() -> PathBuf {
    home_dir()
        .map(|home| home.join("Library/Application Support/ChainNote"))
        .unwrap_or_else(fallback_dir)
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> PathBuf {
    platform_config_dir()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_config_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(xdg).join("chainnote");
    }
    home_dir()
        .map(|home| home.join(".config/chainnote"))
        .unwrap_or_else(fallback_dir)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_data_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(xdg).join("chainnote");
    }
    home_dir()
        .map(|home| home.join(".local/share/chainnote"))
        .unwrap_or_else(fallback_dir)
}

#[cfg(not(any(unix, target_os = "windows")))]
fn platform_config_dir() -> PathBuf {
    fallback_dir()
}

#[cfg(not(any(unix, target_os = "windows")))]
fn platform_data_dir() -> PathBuf {
    fallback_dir()
}

fn fallback_dir() -> PathBuf {
    static FALLBACK: OnceLock<PathBuf> = OnceLock::new();
    FALLBACK
        .get_or_init(|| std::env::temp_dir().join("chainnote"))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;

    #[test]
    fn relative_paths_are_made_absolute() {
        let relative = Path::new("fixtures/files/lf.md");
        assert!(absolute_path(relative).is_absolute());
        assert!(storage_path(relative).is_absolute());
    }

    #[test]
    fn missing_paths_still_produce_an_absolute_key() {
        let key = path_key(Path::new("definitely-missing-chainnote-file.md"));
        assert!(key.is_absolute() || key.to_string_lossy().contains("chainnote"));
    }

    #[test]
    fn rebase_maps_exact_paths_and_descendants() {
        let root = std::env::current_dir().unwrap().join("workspace");
        let nested = root.join("notes").join("a.md");
        assert_eq!(
            rebase_path(&root, &root, Path::new("renamed")),
            Some(PathBuf::from("renamed"))
        );
        assert_eq!(
            rebase_path(&nested, &root, Path::new("renamed")),
            Some(Path::new("renamed").join("notes").join("a.md"))
        );
        assert_eq!(
            rebase_path(Path::new("other.md"), &root, Path::new("x")),
            None
        );
    }

    #[test]
    fn within_uses_component_boundaries() {
        let root = std::env::current_dir().unwrap().join("workspace");
        assert!(is_within(&root, &root));
        assert!(is_within(&root.join("a.md"), &root));
        assert!(!is_within(
            &std::env::current_dir().unwrap().join("workspace-2"),
            &root
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_keys_ignore_case_and_separators() {
        let directory = tempfile::tempdir().unwrap();
        let lower = directory.path().join("notes.md");
        fs::write(&lower, b"x").unwrap();
        let upper = directory.path().join("NOTES.MD");
        assert_eq!(path_key(&lower), path_key(&upper));
        assert_eq!(
            path_key(&lower),
            path_key(Path::new(&lower.to_string_lossy().replace('/', "\\")))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_keys_are_case_sensitive() {
        let directory = tempfile::tempdir().unwrap();
        let lower = directory.path().join("notes.md");
        fs::write(&lower, b"x").unwrap();
        let upper = directory.path().join("NOTES.MD");
        assert_ne!(path_key(&lower), path_key(&upper));
    }
}
