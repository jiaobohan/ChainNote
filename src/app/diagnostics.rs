//! Minimal crash diagnostics (M9).
//!
//! A panic hook appends a short line to the platform data directory so a crash
//! is not silent when the app was started from a launcher. The log contains the
//! panic location and message only; it never dumps document buffers or user
//! paths. Existing crash drafts are written by `app::recovery` on its normal
//! debounce/refresh schedule, so the hook does not need to touch document state.

use std::fs::OpenOptions;
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::app::platform::paths;

/// File name inside the platform data directory.
pub const PANIC_LOG_NAME: &str = "panic.log";

/// Install the process-wide panic hook. Safe to call once during startup.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = write_panic_log(info, &paths::data_dir());
        previous(info);
    }));
}

/// Format and append one panic record. Returns the log path on success.
pub fn write_panic_log(info: &PanicHookInfo<'_>, data_dir: &std::path::Path) -> Option<PathBuf> {
    let location = info
        .location()
        .map(|location| {
            format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            )
        })
        .unwrap_or_else(|| "unknown location".to_owned());
    let message = panic_message(info.payload());
    append_panic_log(data_dir, &location, &message)
}

/// Append one bounded record and create the data directory when needed.
fn append_panic_log(data_dir: &std::path::Path, location: &str, message: &str) -> Option<PathBuf> {
    let path = data_dir.join(PANIC_LOG_NAME);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()?;
    // Use a compact UTC timestamp without adding a date-time dependency.
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    writeln!(file, "{millis}\t{location}\t{message}").ok()?;
    Some(path)
}

/// Extract a bounded, single-line panic message without control characters.
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let text = if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_owned()
    };
    let mut bounded: String = text
        .chars()
        .take(500)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    if text.chars().count() > 500 {
        bounded.push('…');
    }
    bounded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_message_is_bounded_and_single_line() {
        let payload: Box<dyn std::any::Any + Send> = Box::new("line one\nline two\tend".to_owned());
        let message = panic_message(payload.as_ref());
        assert_eq!(message, "line one line two end");
        assert!(!message.contains('\n'));

        let long: Box<dyn std::any::Any + Send> = Box::new("x".repeat(900));
        let message = panic_message(long.as_ref());
        assert_eq!(message.chars().count(), 501);
    }

    #[test]
    fn panic_log_appends_without_document_text() {
        let directory = tempfile::tempdir().unwrap();
        let path = append_panic_log(directory.path(), "src/main.rs:1:2", "boom").unwrap();
        append_panic_log(directory.path(), "src/lib.rs:3:4", "again").unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("src/main.rs:1:2	boom"));
        assert!(text.contains("src/lib.rs:3:4	again"));
    }

    #[test]
    fn panic_message_handles_non_string_payloads() {
        let payload: Box<dyn std::any::Any + Send> = Box::new(42u32);
        assert_eq!(panic_message(payload.as_ref()), "non-string panic payload");
    }
}
