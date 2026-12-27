//! M8.5 static UI checks: tokens stay centralized and the cursor matrix is
//! represented in the Slint sources. These tests prevent the most common
//! regressions cheaply.

mod ui_source;

const CONTROLS: &str = include_str!("../ui/controls.slint");
const THEME: &str = include_str!("../ui/theme.slint");

fn hex_color_count(source: &str) -> usize {
    source
        .split(|ch: char| !ch.is_ascii_hexdigit() && ch != '#')
        .filter(|token| {
            token.starts_with('#')
                && matches!(token.len(), 4 | 5 | 7 | 9)
                && token[1..].chars().all(|ch| ch.is_ascii_hexdigit())
        })
        .count()
}

#[test]
fn theme_is_the_only_place_with_literal_colors() {
    assert!(
        hex_color_count(THEME) > 0,
        "theme must define literal colors"
    );
    assert_eq!(
        hex_color_count(crate::ui_source::window()),
        0,
        "app-window.slint must use Theme.color.* tokens"
    );
    assert_eq!(
        hex_color_count(CONTROLS),
        0,
        "controls.slint must use Theme.color.* tokens"
    );
}

#[test]
fn theme_exposes_the_m8_5_semantic_tokens() {
    for token in [
        "background",
        "surface",
        "surface-raised",
        "border",
        "text",
        "text-muted",
        "text-disabled",
        "accent",
        "accent-hover",
        "accent-pressed",
        "danger",
        "warning",
        "notice",
        "editor-background",
        "selection",
        "focus-ring",
    ] {
        assert!(
            THEME.contains(&format!("{token}: color")),
            "missing Theme.color.{token}"
        );
    }
    for token in [
        "ui-family",
        "editor-family",
        "mono-family",
        "editor-size",
        "status-size",
        "line-height-editor",
    ] {
        assert!(
            THEME.contains(&format!("{token}:")),
            "missing Theme.font.{token}"
        );
    }
}

#[test]
fn components_do_not_hardcode_font_sizes_or_families() {
    for source in [crate::ui_source::window(), CONTROLS] {
        for line in source.lines().filter(|line| {
            (line.contains("font-size:") || line.contains("default-font-size:"))
                && line.contains("px")
        }) {
            assert!(
                line.contains("Theme.font."),
                "font size must use Theme.font.*: {line}"
            );
        }
        assert!(
            !source.contains("font-family: \""),
            "font families should use Theme.font.*"
        );
    }
}

#[test]
fn cursor_matrix_is_present() {
    for cursor in [
        "MouseCursor.text",
        "MouseCursor.pointer",
        "MouseCursor.grab",
        "MouseCursor.grabbing",
        "MouseCursor.col-resize",
        "MouseCursor.default",
    ] {
        assert!(
            crate::ui_source::window().contains(cursor) || CONTROLS.contains(cursor),
            "missing {cursor} in the UI sources"
        );
    }
    assert!(
        !crate::ui_source::window().contains("MouseCursor.not-allowed"),
        "disabled controls use the default cursor in M8.5"
    );
}

#[test]
fn tab_strip_reserves_space_below_cards_for_the_horizontal_scrollbar() {
    // Slint ScrollView draws its 14 px scrollbar over the bottom of the
    // viewport. Keep the tab cards above a dedicated band so the bar never
    // covers tab text, close buttons or drag hit areas.
    assert!(
        THEME.contains("tab-strip-height: 50px,"),
        "tab strip must reserve a scrollbar band"
    );
    for needle in [
        "height: Theme.metrics.tab-strip-height - 2px;",
        "content-height: Theme.metrics.tab-height;",
        "height: Theme.metrics.tab-height;",
        "cross-axis-alignment: start;",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "tab strip scrollbar/layout fix is missing: {needle}"
        );
    }
}

#[test]
fn tab_stacking_wraps_overflow_into_rows_and_hides_the_scrollbar() {
    // Stacked mode replaces the single scrolling row with a wrapping grid so
    // every open tab stays visible; the strip grows by whole rows.
    for needle in [
        "in-out property <bool> tab-stacking: false;",
        "in-out property <bool> settings-tab-stacking: false;",
        "checked <=> root.settings-tab-stacking;",
        "property <int> tab-stack-columns:",
        "property <int> tab-stack-total: root.pinned-tab-items.length + root.tab-items.length;",
        "property <int> tab-stack-rows:",
        "property <length> tab-stack-height:",
        "height: root.tab-stack-height;",
        "visible: !root.tab-stacking;",
        "if root.tab-stacking : tab-grid := Rectangle {",
        "x: root.tab-stack-card-x(entry.index);",
        "y: root.tab-stack-card-y(entry.index);",
        "function tab-stack-slot(pointer-x: length, pointer-y: length) -> int {",
        "if !root.tab-stacking : AppHScrollBar {",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "tab stacking wiring is missing: {needle}"
        );
    }
    assert!(
        crate::ui_source::window()
            .matches("for entry in root.pinned-tab-items : TabCard {")
            .count()
            >= 2,
        "stacked and scrolling layouts must both render pinned tabs"
    );
    assert!(
        crate::ui_source::window()
            .matches("for entry in root.tab-items : TabCard {")
            .count()
            >= 2,
        "stacked and scrolling layouts must both render unlocked tabs"
    );
}

#[test]
fn tab_stacking_setting_reaches_the_bridge_and_dialog() {
    let bridge = source_tree("src/ui_bridge");
    for needle in [
        "ui.set_tab_stacking(settings.workspace.tab_stacking);",
        "ui.set_settings_tab_stacking(settings.workspace.tab_stacking);",
        "ui.set_settings_tab_stacking(defaults.workspace.tab_stacking);",
        "tab_stacking: ui.get_settings_tab_stacking(),",
        "if ui.get_tab_stacking() {",
    ] {
        assert!(
            bridge.contains(needle),
            "tab stacking bridge wiring is missing: {needle}"
        );
    }
}

#[test]
fn tab_strip_aligns_with_the_editor_column() {
    // The tab cards belong directly above the editor pane, not above the
    // activity rail, folder tree or outline. The surrounding strip row stays
    // full-width so the window chrome remains continuous.
    for needle in [
        "padding-left: root.folder-offset + Theme.space.sm;",
        "padding-right: root.outline-offset + Theme.space.xs;",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "tab strip must align with the editor column: {needle}"
        );
    }
}

#[test]
fn tab_strip_maps_an_unhandled_wheel_delta_to_horizontal_scroll() {
    // The tab strip sits in a horizontal ScrollView. Slint's Flickable only
    // maps a vertical wheel to content-y, so the strip must translate the
    // rejected delta itself; Fit/horizontal-wheel cases stay in Flickable.
    for needle in [
        "callback tabs-wheel-scrolled(length);",
        "out property <length> tabs-content-width: max(tabs-view.visible-width, root.tab-items.length * Theme.metrics.tab-pitch);",
        "scroll-event(event) => {",
        "event.delta-x != 0px || event.delta-y == 0px",
        "root.tabs-wheel-scrolled(event.delta-y);",
        "return reject;",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "tab strip wheel handling is missing: {needle}"
        );
    }
}

#[test]
fn tab_strip_scrollbar_length_counts_pinned_tabs() {
    // Pinned tabs sit outside the ScrollView, but the custom bar must still use
    // the total tab count for its thumb ratio so locking does not resize it.
    for needle in [
        "horizontal-scrollbar-policy: ScrollBarPolicy.always-off;",
        "AppHScrollBar {",
        "property <length> tab-scrollbar-width:",
        "thumb-content-width:",
        "(root.tab-items.length + root.pinned-tab-items.length) * Theme.metrics.tab-pitch;",
        "thumb-viewport-width: root.tab-scrollbar-width;",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "tab strip scrollbar wiring is missing: {needle}"
        );
    }
    for needle in [
        "in property <length> thumb-content-width: -1px;",
        "in property <length> thumb-viewport-width: -1px;",
        "private property <length> effective-content-width:",
        "private property <length> effective-viewport-width:",
        "max(0px, effective-content-width - effective-viewport-width) > 0px;",
    ] {
        assert!(
            CONTROLS.contains(needle),
            "AppHScrollBar thumb sizing is missing: {needle}"
        );
    }
}

#[test]
fn caret_x_uses_the_measured_prefix_layout() {
    // The painted caret must use the same Slint text layout as the row spans;
    // otherwise ambiguous/fallback glyphs (①, ★, proportional fonts) drift.
    for needle in [
        "measure-prefix-layout := HorizontalLayout {",
        "in-out property <[RichSpan]> measure-prefix-spans;",
        "root.painted-caret-x",
        "root.measure-prefix-spans",
        "root.measure-prefix-font-size",
        "root.measure-prefix-heading",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "measured caret prefix wiring is missing: {needle}"
        );
    }
}

#[test]
fn table_cell_caret_uses_the_measured_prefix_layout() {
    // Table cells paint one Slint Text per style run (markers, bold, ...), so
    // their caret must use the same hidden measurement instead of the
    // character grid. Center/right cells also measure the full cell text to
    // derive the alignment offset from the painted layout.
    for needle in [
        "measure-cell-layout := HorizontalLayout {",
        "in-out property <bool> measure-prefix-table-cell: false;",
        "in-out property <[RichSpan]> measure-cell-spans;",
        "in-out property <length> measure-cell-width: 0px;",
        "in-out property <int> measure-cell-alignment: 0;",
        "out property <length> measured-table-cell-alignment:",
        "root.measure-cell-spans",
        "root.measure-cell-width",
        "root.measure-cell-alignment",
        "root.measure-prefix-table-cell ? 600 : 700",
    ] {
        assert!(
            crate::ui_source::window().contains(needle),
            "table-cell measured caret wiring is missing: {needle}"
        );
    }
}

#[test]
fn wysiwyg_rows_top_align_text_for_fallback_baseline_stability() {
    // Slint's centered text line box follows the fallback font's ascent, which
    // moved a pure-English line down when Chinese was inserted. WYSIWYG rows
    // top-align their text and offset the layout instead.
    assert_eq!(
        crate::ui_source::window().matches("row.text-top").count(),
        7,
        "all WYSIWYG row text, inline preedit, link-underline and strike-line layouts share the text-top offset"
    );
    assert!(
        crate::ui_source::window().contains("row.text-top + row.strike-offset"),
        "the strike line must be placed relative to the row's text-flow top, like the link underline"
    );
    assert!(
        !crate::ui_source::window().contains("row.font-size * 0.15 + row.strike-offset"),
        "the strike line must not add a hard-coded text-top offset"
    );
    assert_eq!(
        crate::ui_source::window()
            .matches("row.image-source ?")
            .count(),
        8,
        "active image rows, the inline preedit and the overlay share the centered source text geometry"
    );
    assert!(
        crate::ui_source::window()
            .matches("vertical-alignment: top")
            .count()
            >= 5,
        "WYSIWYG span/preedit text must be top-aligned"
    );
    // The line box ascent also depends on the first font run: an all-CJK line
    // resolves the CJK fallback font, while appending a Latin glyph switched the
    // metrics and moved the line when the configured font lacked CJK coverage
    // (JetBrains Mono 16 px). Every span and preedit text carries an invisible
    // zero-width sentinel so the primary-font run is always present.
    assert!(
        crate::ui_source::window().contains(r#"baseline-sentinel: "\u{200B}";"#),
        "the zero-width baseline sentinel must stay defined"
    );
    assert_eq!(
        crate::ui_source::window()
            .matches("text: span.text + root.baseline-sentinel;")
            .count(),
        7,
        "every WYSIWYG span text and the table-cell measurement layout must carry the baseline sentinel"
    );
    assert_eq!(
        crate::ui_source::window()
            .matches("+ root.baseline-sentinel;")
            .count(),
        9,
        "both preedit texts must carry the baseline sentinel too"
    );
}

#[test]
fn settings_theme_buttons_stay_controlled_checkables() {
    // AppButton toggles `checked` itself on click, and assigning to a property
    // with a binding removes that binding. The theme row binds `checked` to
    // `settings-theme-mode`, so it must opt out of the self-toggle; otherwise
    // every clicked option stays checked and the group can show several modes.
    assert!(
        CONTROLS.contains("if (root.checkable && root.toggle-on-click)"),
        "AppButton must keep the controlled-checkable escape hatch"
    );
    for mode in 0..=2 {
        let needle = format!("checked: root.settings-theme-mode == {mode};");
        let position = crate::ui_source::window()
            .find(&needle)
            .unwrap_or_else(|| panic!("missing theme option binding: {needle}"));
        let block_start = crate::ui_source::window()[..position]
            .rfind("AppButton {")
            .unwrap();
        let block = &crate::ui_source::window()[block_start..position];
        assert!(
            block.contains("toggle-on-click: false;"),
            "theme mode {mode} must not overwrite its checked binding"
        );
    }
}

fn source_tree(relative: &str) -> String {
    fn visit(dir: &std::path::Path, out: &mut String) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("source directory")
            .map(|entry| entry.expect("source entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push_str(&std::fs::read_to_string(&path).expect("source file"));
                out.push('\n');
            }
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let mut out = String::new();
    visit(&dir, &mut out);
    out
}
