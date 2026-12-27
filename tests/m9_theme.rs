//! M9 static theme checks: light/dark palettes stay complete, contrast meets
//! the documented targets, and the runtime settings hooks exist.

mod ui_source;

use std::collections::BTreeMap;

const THEME: &str = include_str!("../ui/theme.slint");

fn palette(start: &str, end: &str) -> BTreeMap<String, String> {
    let after_start = THEME
        .split_once(start)
        .unwrap_or_else(|| panic!("missing {start}"))
        .1;
    let section = after_start
        .split_once(end)
        .unwrap_or_else(|| panic!("missing {end}"))
        .0;
    let mut colors = BTreeMap::new();
    for line in section.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_end_matches(',');
        if value.starts_with('#') {
            colors.insert(key.trim().to_owned(), value.to_owned());
        }
    }
    colors
}

fn channel(value: &str) -> f32 {
    let value = u8::from_str_radix(value, 16).expect("hex channel") as f32 / 255.0;
    if value <= 0.039_28 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance for an opaque `#rrggbb` color.
fn luminance(color: &str) -> f32 {
    let hex = color.trim_start_matches('#');
    assert_eq!(
        hex.len(),
        6,
        "contrast helper expects an opaque color: {color}"
    );
    0.2126 * channel(&hex[0..2]) + 0.7152 * channel(&hex[2..4]) + 0.0722 * channel(&hex[4..6])
}

fn contrast(foreground: &str, background: &str) -> f32 {
    let first = luminance(foreground);
    let second = luminance(background);
    let (lighter, darker) = if first >= second {
        (first, second)
    } else {
        (second, first)
    };
    (lighter + 0.05) / (darker + 0.05)
}

fn assert_contrast(palette: &BTreeMap<String, String>, fg: &str, bg: &str, minimum: f32) {
    let foreground = palette
        .get(fg)
        .unwrap_or_else(|| panic!("missing color {fg}"));
    let background = palette
        .get(bg)
        .unwrap_or_else(|| panic!("missing color {bg}"));
    let ratio = contrast(foreground, background);
    assert!(
        ratio >= minimum,
        "{fg} on {bg} contrast {ratio:.2} is below {minimum:.1} ({foreground} on {background})"
    );
}

#[test]
fn light_and_dark_palettes_define_the_same_tokens() {
    let light = palette("global ThemeLight", "global ThemeDark");
    let dark = palette("global ThemeDark", "export global Theme");
    assert_eq!(light.len(), 99, "light palette looks incomplete");
    assert_eq!(
        light.keys().collect::<Vec<_>>(),
        dark.keys().collect::<Vec<_>>(),
        "light/dark palettes must expose the same semantic tokens"
    );
}

#[test]
fn runtime_theme_and_font_hooks_exist() {
    for needle in [
        "in-out property <int> mode",
        "Palette.color-scheme == ColorScheme.dark",
        "in-out property <string> configured-font-family",
        "in-out property <string> editor-font-fallback",
        "out property <string> effective-editor-family",
        "in-out property <length> configured-font-size",
        "in-out property <bool> word-wrap",
        "in-out property <bool> center-layout",
        "editor-centered-width",
        "editor-family: effective-editor-family",
        "editor-size: configured-font-size",
    ] {
        assert!(THEME.contains(needle), "theme.slint is missing {needle}");
    }
    for needle in [
        "settings-open-requested",
        "settings-apply-requested",
        "settings-editor-font",
        "in-out property <string> settings-effective-font",
        "in-out property <bool> settings-font-substituted",
        "property <string> settings-effective-font-label",
        "@tr(\"In use: {}\", root.settings-effective-font)",
        "text: root.settings-effective-font-label",
        "settings-editor-size",
        "settings-theme-mode",
        "settings-reveal-on-tab-switch",
        "settings-source-for-non-markdown",
        "settings-syntax-highlighting",
        "measured-editor-metrics",
        "EditorFontMetrics",
        "editor-metrics-changed",
        "font-warning-visible",
        "font-warning-dismissed",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "app-window.slint is missing {needle}"
        );
    }
}

#[test]
fn body_and_status_text_meet_wcag_aa_contrast() {
    for (name, palette) in [
        ("light", palette("global ThemeLight", "global ThemeDark")),
        ("dark", palette("global ThemeDark", "export global Theme")),
    ] {
        assert_contrast(&palette, "text", "background", 4.5);
        assert_contrast(&palette, "text", "surface-raised", 4.5);
        assert_contrast(&palette, "text-muted", "background", 3.0);
        assert_contrast(&palette, "status-text", "status", 4.5);
        assert_contrast(&palette, "on-accent", "accent", 4.5);
        // Primary buttons keep the label legible in hover and pressed states.
        assert_contrast(&palette, "on-accent", "accent-hover", 4.5);
        assert_contrast(&palette, "on-accent", "accent-pressed", 4.5);
        // Links and inline accents are rendered as text on the editor canvas.
        assert_contrast(&palette, "accent", "editor-background", 4.5);
        // Footnote cards and citations use their own tokens; the reference
        // text and the number chip must stay readable on those surfaces.
        assert_contrast(&palette, "text", "footnote-surface", 4.5);
        assert_contrast(&palette, "footnote-badge-text", "footnote-badge", 4.5);
        assert_contrast(&palette, "footnote-reference", "editor-background", 4.5);
        // Code-file syntax highlighting categories stay legible on the editor
        // canvas in both themes (P4). Every paired syntax token must meet AA
        // contrast; the 40-token set covers scope families, declarations,
        // types/functions/members, decorators/attributes/annotations,
        // operators/punctuation and SQL/CSS categories.
        let syntax_tokens: Vec<&String> = palette
            .keys()
            .filter(|token| token.starts_with("syntax-"))
            .collect();
        assert_eq!(
            syntax_tokens.len(),
            40,
            "{name} palette must define every syntax token"
        );
        for token in syntax_tokens {
            assert_contrast(&palette, token, "editor-background", 4.5);
        }
        // Mermaid diagram cards: labels meet AA on the card surface, lines and
        // node outlines meet the 3:1 non-text minimum.
        assert_contrast(&palette, "diagram-label", "diagram-background", 4.5);
        assert_contrast(&palette, "diagram-edge", "diagram-background", 3.0);
        assert_contrast(&palette, "diagram-node-stroke", "diagram-node-fill", 3.0);
        let mut pie_colors = std::collections::BTreeSet::new();
        for index in 1..=6 {
            let token = format!("diagram-pie-{index}");
            assert_contrast(&palette, &token, "diagram-background", 4.5);
            assert!(
                pie_colors.insert(palette.get(&token).unwrap().clone()),
                "pie palette colors must be distinct"
            );
        }
        // `AppButton.danger` paints its label on both the banner and pressed fills.
        assert_contrast(&palette, "danger", "danger-background", 4.5);
        assert_contrast(&palette, "danger", "danger-border", 4.5);
        // Focus rings are non-text UI: WCAG 1.4.11 requires 3:1.
        assert_contrast(&palette, "focus-ring", "surface", 3.0);
        assert_contrast(&palette, "notice", "notice-background", 4.5);
        println!("{name} palette contrast checks passed");
    }
}

#[test]
fn diagram_node_fill_and_outline_use_separate_paths() {
    // Slint 1.18 lightens part of a Path outline when the same Path also has a
    // fill; node shapes must paint their fill and outline as two Paths.
    let start = crate::ui_source::window()
        .find("if row.diagram-card")
        .expect("diagram card");
    let card = crate::ui_source::window()[start..]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(card.contains(
        "commands: row.diagram-node-commands; fill: Theme.color.diagram-node-fill; stroke: transparent;"
    ));
    assert!(card.contains(
        "commands: row.diagram-node-commands; fill: transparent; stroke: Theme.color.diagram-node-stroke;"
    ));
    assert!(card.contains("for fill in row.diagram-palette-fills : Path {"));
    for index in 1..=6 {
        assert!(
            crate::ui_source::window().contains(&format!("Theme.color.diagram-pie-{index}")),
            "missing pie palette color {index}"
        );
    }
    assert!(crate::ui_source::window().contains("base-color.mix(Theme.color.diagram-label"));
}
