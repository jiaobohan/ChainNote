//! Platform fallbacks for editor typography.
//!
//! The configured default editor family is a bundled-looking choice that users
//! may not have installed. Slint then falls back to the platform UI font, which
//! is proportional on several Linux and macOS setups. WYSIWYG geometry assumes
//! a monospace grid, so a proportional fallback makes pointer hit-testing and
//! selection highlights drift by several characters. The bridge detects that
//! case through the measured font metrics and swaps in the platform monospace
//! face before the user starts editing.

/// Platform monospace family used when the configured default resolves to a
/// proportional fallback.
///
/// These are system fonts on the target platforms: Consolas ships with
/// Windows, Menlo with macOS, and DejaVu Sans Mono is part of the default
/// desktop font set on common Linux distributions. Users can still choose any
/// other installed family in Settings.
#[cfg(target_os = "windows")]
pub const DEFAULT_MONOSPACE_FALLBACK: &str = "Consolas";

#[cfg(target_os = "macos")]
pub const DEFAULT_MONOSPACE_FALLBACK: &str = "Menlo";

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const DEFAULT_MONOSPACE_FALLBACK: &str = "DejaVu Sans Mono";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_fallback_is_a_concrete_family_name() {
        let family = DEFAULT_MONOSPACE_FALLBACK.trim();
        assert!(!family.is_empty());
        assert!(family.chars().all(|character| !character.is_control()));
        assert!(!family.contains(','));
    }
}
