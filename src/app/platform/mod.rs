//! Platform-specific adapters. UI code must not call platform APIs directly.

pub mod file_dialog;
pub mod fs;
pub mod opener;
pub mod paths;
pub mod reveal;
pub mod shortcut;
pub mod trash;
pub mod window_icon;
