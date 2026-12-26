//! Platform-specific adapters. UI code must not call platform APIs directly.

pub mod clipboard;
pub mod file_dialog;
pub mod fonts;
pub mod fs;
#[cfg(target_os = "linux")]
pub mod linux_ime;
pub mod opener;
pub mod paths;
pub mod reveal;
pub mod shortcut;
pub mod trash;
pub mod watch;
pub mod window_icon;
