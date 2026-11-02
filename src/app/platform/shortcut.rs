//! Platform shortcut helpers.
//!
//! Slint reports the Command key as `control` on macOS (and Control as `meta`),
//! so `event.modifiers.control` is already the cross-platform `Primary`
//! modifier. Keeping the check here prevents UI code from growing per-platform
//! `cfg` branches.

/// Whether the Slint `control` modifier represents the platform's `Primary`
/// modifier (Command on macOS, Control elsewhere).
pub const fn is_primary(control: bool) -> bool {
    control
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_is_the_slint_control_modifier() {
        assert!(is_primary(true));
        assert!(!is_primary(false));
    }
}
