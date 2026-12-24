use super::{FontMetrics, settings, should_apply_default_font_fallback};

#[test]
fn only_the_shipped_default_switches_to_the_platform_fallback() {
    let proportional = FontMetrics {
        space: FontMetrics::default().cell * 0.25,
        narrow: FontMetrics::default().cell * 0.3,
        ..FontMetrics::default()
    };
    assert!(!proportional.looks_monospace());
    assert!(should_apply_default_font_fallback(
        settings::DEFAULT_FONT_FAMILY,
        &proportional,
        false
    ));
    assert!(!should_apply_default_font_fallback(
        "Noto Sans CJK SC",
        &proportional,
        false
    ));
    assert!(!should_apply_default_font_fallback(
        settings::DEFAULT_FONT_FAMILY,
        &FontMetrics::default(),
        false
    ));
    assert!(!should_apply_default_font_fallback(
        settings::DEFAULT_FONT_FAMILY,
        &proportional,
        true
    ));
}
