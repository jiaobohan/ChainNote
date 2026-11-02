//! Platform-specific atomic file replacement.
//!
//! The temporary file is always created in the target's directory by the file
//! service, so replacement never crosses filesystems.

use std::io;
use std::path::Path;

/// Atomically replace `target` with the already-written and synced
/// `temporary` file.
pub fn replace_file(temporary: &Path, target: &Path) -> io::Result<()> {
    replace_file_impl(temporary, target)
}

#[cfg(unix)]
fn replace_file_impl(temporary: &Path, target: &Path) -> io::Result<()> {
    use std::fs::{self, File};

    fs::rename(temporary, target)?;

    // Persist the directory entry. The file has already been replaced at this
    // point; a directory-sync failure cannot be reported as a failed save
    // without lying about the target contents, so it is best-effort.
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if let Ok(directory) = File::open(parent) {
        let _ = directory.sync_all();
    }

    Ok(())
}

#[cfg(windows)]
fn replace_file_impl(temporary: &Path, target: &Path) -> io::Result<()> {
    use std::iter;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let temporary_wide: Vec<u16> = temporary
        .as_os_str()
        .encode_wide()
        .chain(iter::once(0))
        .collect();
    let target_wide: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(iter::once(0))
        .collect();

    // SAFETY: both pointers reference NUL-terminated UTF-16 buffers that stay
    // alive for the duration of the call.
    let moved = unsafe {
        MoveFileExW(
            temporary_wide.as_ptr(),
            target_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };

    if moved == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
fn replace_file_impl(temporary: &Path, target: &Path) -> io::Result<()> {
    std::fs::rename(temporary, target)
}
