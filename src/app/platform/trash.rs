//! Move files to the platform recycle bin / trash.
//!
//! Destructive file operations never fall back to a permanent unlink. When a
//! platform trash location is unavailable the operation fails and the caller
//! keeps the file and its open tabs untouched.
//!
//! Windows uses the shell file-operation API (`SHFileOperationW` with
//! `FOF_ALLOWUNDO`), macOS uses `~/.Trash`, and Linux follows the freedesktop
//! Trash specification (`$XDG_DATA_HOME/Trash`).

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::app::i18n;
use crate::app::platform::paths;

/// Errors returned when a path cannot be moved to the trash.
#[derive(Debug, Error)]
pub enum TrashError {
    #[error("Target does not exist: {0}")]
    Missing(PathBuf),
    #[error("Cannot delete a root directory or drive")]
    Refused,
    #[error("This platform does not support trash deletion")]
    Unsupported,
    #[error("{0}")]
    Failed(String),
    #[error("Could not read the trash directory: {0}")]
    Io(String),
}

impl TrashError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::Missing(path) => i18n::trf(
                "Target does not exist: {path}",
                &[("path", path.display().to_string())],
            ),
            Self::Refused => i18n::tr("Cannot delete a root directory or drive").to_owned(),
            Self::Unsupported => {
                i18n::tr("This platform does not support trash deletion").to_owned()
            }
            Self::Failed(message) => message.clone(),
            Self::Io(message) => i18n::trf(
                "Could not read the trash directory: {path}",
                &[("path", message.clone())],
            ),
        }
    }
}

/// Move one file or directory to the system trash.
pub fn trash(path: &Path) -> Result<(), TrashError> {
    let path = paths::storage_path(&paths::absolute_path(path));
    if !path.exists() {
        return Err(TrashError::Missing(path));
    }
    if path.parent().is_none() {
        return Err(TrashError::Refused);
    }
    trash_impl(&path)
}

#[cfg(windows)]
fn trash_impl(path: &Path) -> Result<(), TrashError> {
    use std::iter;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };

    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    // SHFileOperation requires a double-NUL terminated source list.
    from.extend(iter::repeat_n(0, 2));

    let mut operation = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };

    // SAFETY: `from` is a double-NUL terminated UTF-16 buffer that stays alive
    // for the duration of the call; pTo is null for deletion.
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result != 0 {
        return Err(TrashError::Failed(i18n::trf(
            "System file operation failed (error code {code})",
            &[("code", result.to_string())],
        )));
    }
    if operation.fAnyOperationsAborted != 0 {
        return Err(TrashError::Failed(
            i18n::tr("Operation cancelled").to_owned(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn trash_impl(path: &Path) -> Result<(), TrashError> {
    let trash_dir = macos_trash_dir().ok_or(TrashError::Unsupported)?;
    std::fs::create_dir_all(&trash_dir)
        .map_err(|error| TrashError::Io(format!("{}: {error}", trash_dir.display())))?;
    let name = path.file_name().ok_or_else(|| {
        TrashError::Failed(i18n::tr("Could not determine the file name").to_owned())
    })?;
    let target = unique_target(&trash_dir, name);
    std::fs::rename(path, &target).map_err(|error| {
        TrashError::Failed(i18n::trf(
            "Could not move to trash: {error}",
            &[("error", format!("{}: {error}", path.display()))],
        ))
    })?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn macos_trash_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .map(|home| home.join(".Trash"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn trash_impl(path: &Path) -> Result<(), TrashError> {
    let trash_dir = freedesktop_trash_dir().ok_or(TrashError::Unsupported)?;
    let files_dir = trash_dir.join("files");
    let info_dir = trash_dir.join("info");
    std::fs::create_dir_all(&files_dir)
        .map_err(|error| TrashError::Io(format!("{}: {error}", files_dir.display())))?;
    std::fs::create_dir_all(&info_dir)
        .map_err(|error| TrashError::Io(format!("{}: {error}", info_dir.display())))?;

    let file_name = path.file_name().ok_or_else(|| {
        TrashError::Failed(i18n::tr("Could not determine the file name").to_owned())
    })?;
    let target = unique_target_with(&files_dir, file_name, |candidate| {
        candidate.exists()
            || candidate.file_name().is_some_and(|name| {
                info_dir
                    .join(format!("{}.trashinfo", name.to_string_lossy()))
                    .exists()
            })
    });
    let target_name = target.file_name().ok_or_else(|| {
        TrashError::Failed(i18n::tr("Could not determine the trash file name").to_owned())
    })?;
    let info_path = info_dir.join(format!("{}.trashinfo", target_name.to_string_lossy()));
    let info = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode_path(&path.to_string_lossy()),
        utc_timestamp()
    );
    // Reserve the info file first so a failed rename cannot leave a stale
    // entry claiming a file that was never moved. `create_new` avoids
    // overwriting a stale entry or following a pre-existing symlink.
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
            .map_err(|error| TrashError::Io(format!("{}: {error}", info_path.display())))?;
        file.write_all(info.as_bytes())
            .map_err(|error| TrashError::Io(format!("{}: {error}", info_path.display())))?;
    }
    if let Err(error) = std::fs::rename(path, &target) {
        let _ = std::fs::remove_file(&info_path);
        return Err(TrashError::Failed(i18n::trf(
            "Could not move to trash: {error}",
            &[("error", format!("{}: {error}", path.display()))],
        )));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn trash_impl(_path: &Path) -> Result<(), TrashError> {
    Err(TrashError::Unsupported)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn freedesktop_trash_dir() -> Option<PathBuf> {
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        let data_home = PathBuf::from(data_home);
        if data_home.is_absolute() {
            return Some(data_home.join("Trash"));
        }
    }
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .map(|home| home.join(".local/share/Trash"))
}

/// Return `dir/name`, adding a numeric suffix when `occupied` says the name is
/// already taken.
///
/// Used by the macOS and freedesktop trash implementations; Windows uses the
/// shell API, so the helper is only compiled on Unix and in unit tests.
#[cfg(any(unix, test))]
fn unique_target_with(
    dir: &Path,
    name: &std::ffi::OsStr,
    occupied: impl Fn(&Path) -> bool,
) -> PathBuf {
    let candidate = dir.join(name);
    if !occupied(&candidate) {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().into_owned());
    for index in 2..10_000 {
        let suffix = match &extension {
            Some(extension) if !extension.is_empty() => format!("{stem} ({index}).{extension}"),
            _ => format!("{stem} ({index})"),
        };
        let candidate = dir.join(suffix);
        if !occupied(&candidate) {
            return candidate;
        }
    }
    dir.join(format!(
        "{stem} ({}).{}",
        10_000,
        extension.unwrap_or_default()
    ))
}

/// Return `dir/name`, adding a numeric suffix when that name already exists.
///
/// Only the macOS trash path uses this directly; the freedesktop path needs the
/// `.trashinfo` check and calls `unique_target_with` itself.
#[cfg(any(target_os = "macos", test))]
fn unique_target(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    unique_target_with(dir, name, |candidate| candidate.exists())
}

/// Percent-encode a UTF-8 path for a `.trashinfo` `Path=` entry.
#[cfg(all(unix, not(target_os = "macos")))]
fn percent_encode_path(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// Format the current UTC time as `YYYY-MM-DDThh:mm:ss`.
#[cfg(all(unix, not(target_os = "macos")))]
fn utc_timestamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (seconds / 86_400) as i64;
    let time = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        time / 3_600,
        (time % 3_600) / 60,
        time % 60
    )
}

/// Convert days since the Unix epoch to a civil UTC date.
#[cfg(all(unix, not(target_os = "macos")))]
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let month = month as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_target_keeps_the_original_name_when_free() {
        let directory = tempfile::tempdir().unwrap();
        let target = unique_target(directory.path(), std::ffi::OsStr::new("note.md"));
        assert_eq!(target, directory.path().join("note.md"));
    }

    #[test]
    fn unique_target_adds_a_number_before_the_extension() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("note.md"), b"x").unwrap();
        let target = unique_target(directory.path(), std::ffi::OsStr::new("note.md"));
        assert_eq!(target, directory.path().join("note (2).md"));
    }

    #[test]
    fn unique_target_handles_names_without_extension() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("folder"), b"x").unwrap();
        let target = unique_target(directory.path(), std::ffi::OsStr::new("folder"));
        assert_eq!(target, directory.path().join("folder (2)"));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn trash_info_paths_are_percent_encoded() {
        assert_eq!(
            percent_encode_path("/home/a/My Note.md"),
            "/home/a/My%20Note.md"
        );
        assert_eq!(percent_encode_path("/home/a/100%.md"), "/home/a/100%25.md");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn civil_dates_match_known_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }
}
