//! Settings dialog, font metrics and font fallback warnings.

use super::*;
/// Apply a measurement reported by the hidden Slint `Text` probes.
///
/// Returns true when the advances changed and the Wysiwyg layout was rebuilt.
/// Measurements that are still zero/unsettled are ignored so the design
/// fallbacks stay in place until Slint has laid out the probe texts.
pub(crate) fn apply_measured_metrics(
    ui: &AppWindow,
    shared: &Shared,
    measured: EditorFontMetrics,
) -> bool {
    if !measured.size.is_finite()
        || measured.size <= 1.0
        || !measured.advance.is_finite()
        || measured.advance <= 1.0
        || !measured.descent.is_finite()
        || !measured.line_box.is_finite()
    {
        return false;
    }
    let mut metrics = FontMetrics::from_advances(
        measured.size,
        [
            measured.advance,
            measured.space,
            measured.narrow,
            measured.wide,
            measured.enclosed,
            measured.emoji,
            measured.zwj,
            measured.flag,
            measured.vs16,
        ],
    );
    metrics.ascent = measured.ascent / measured.size;
    metrics.descent = measured.descent / measured.size;
    metrics.line_box = measured.line_box / measured.size;
    metrics.x_height = measured.x_height / measured.size;
    metrics.cap_height = measured.cap_height / measured.size;
    let metrics = metrics.sanitized();
    // Opt-in probe used by the W2 GUI font-metric evidence script.
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "font_metrics size={:.3} ascent={:.3} descent={:.3} box={:.3} line_box={:.3} x_height={:.3} cap_height={:.3} advance={:.3} space={:.3} narrow={:.3} wide={:.3} emoji={:.3} zwj={:.3} flag={:.3} vs16={:.3} -> {:?}",
            measured.size,
            measured.ascent,
            measured.descent,
            metrics.caret_box() * measured.size,
            measured.line_box,
            measured.x_height,
            measured.cap_height,
            measured.advance,
            measured.space,
            measured.narrow,
            measured.wide,
            measured.emoji,
            measured.zwj,
            measured.flag,
            measured.vs16,
            metrics
        );
    }
    let previous = shared.font_metrics.replace(metrics);
    if apply_default_font_fallback(ui, shared, &metrics) {
        // The fallback changes the hidden probes; wait for their next
        // measurement instead of rebuilding the layout with the proportional
        // metrics that triggered the fallback.
        return false;
    }
    refresh_font_warning(ui, shared, &metrics);
    // Both modes use the measured advances for their row geometry. Rebuilding
    // only Wysiwyg left Source on the design fallback metrics, so the painted
    // glyphs and the caret drifted apart along the line (most visible on CJK
    // text because the first frame is built before Slint reports the probe).
    if metrics.differs(&previous) {
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
        true
    } else {
        false
    }
}
/// Swap the configured default family for the platform monospace face when the
/// former resolves to a proportional font.
///
/// The default family is a stylistic choice that may not be installed. Slint
/// then falls back to the platform UI font, and WYSIWYG hit-testing/selection
/// geometry (which assumes a monospace grid) drifts several characters away
/// from the measured caret. An explicitly chosen non-default family keeps its
/// warning and is left alone; only the shipped default self-heals.
pub(crate) fn apply_default_font_fallback(
    ui: &AppWindow,
    shared: &Shared,
    metrics: &FontMetrics,
) -> bool {
    let font_family = shared.settings.borrow().editor.font_family.clone();
    if !should_apply_default_font_fallback(
        &font_family,
        metrics,
        shared.font_fallback_applied.get(),
    ) {
        return false;
    }
    let fallback = fonts::DEFAULT_MONOSPACE_FALLBACK;
    shared.font_fallback_applied.set(true);
    ui.global::<Theme>()
        .set_editor_font_fallback(fallback.into());
    ui.set_settings_effective_font(fallback.into());
    ui.set_settings_font_substituted(true);
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "default font fallback: {} -> {} (measured metrics were proportional)",
            settings::DEFAULT_FONT_FAMILY,
            fallback
        );
    }
    // The theme change invalidates every hidden probe. Re-read after the next
    // layout pass; in most cases Slint also emits `measured-editor-metrics`,
    // and applying the same values twice is a no-op.
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let measured = ui.get_measured_editor_metrics();
        apply_measured_metrics(&ui, &shared, measured);
    });
    true
}
/// Whether the shipped default family needs the platform monospace fallback.
///
/// Explicit non-default choices keep their current warning instead of being
/// silently replaced, and a family whose measured advances already form a
/// monospace grid needs no fallback.
pub(crate) fn should_apply_default_font_fallback(
    font_family: &str,
    metrics: &FontMetrics,
    already_applied: bool,
) -> bool {
    !already_applied
        && !metrics.looks_monospace()
        && font_family == settings::DEFAULT_FONT_FAMILY
        && fonts::DEFAULT_MONOSPACE_FALLBACK != settings::DEFAULT_FONT_FAMILY
}
/// Show or hide the dismissible non-monospace font warning.
pub(crate) fn refresh_font_warning(ui: &AppWindow, shared: &Shared, metrics: &FontMetrics) {
    let monospace = metrics.looks_monospace();
    if monospace || shared.font_warning_dismissed.get() {
        ui.set_font_warning_visible(false);
        if monospace {
            ui.set_font_warning("".into());
        }
        return;
    }
    ui.set_font_warning(
        i18n::tr(
            "The current font is not monospaced; Source/Wysiwyg caret and selection geometry may drift. Use Cascadia Mono or Consolas.",
        )
        .into(),
    );
    ui.set_font_warning_visible(true);
}
/// Resolve a requested family to the face Slint actually selects.
///
/// Slint queries the requested family followed by the generic sans-serif and
/// system-UI families. If the requested name is not installed, the renderer
/// silently paints the first generic fallback; the settings dialog must show
/// that family instead of echoing the missing name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedFontFamily {
    family: String,
    substituted: bool,
}
pub(crate) fn resolve_effective_font_family(requested: &str) -> ResolvedFontFamily {
    let mut collection = slint::fontique_011::shared_collection();
    let requested_id = collection.family_id(requested);
    let mut source_cache = fontique::SourceCache::default();
    let selected = {
        let mut query = collection.query(&mut source_cache);
        // Same order as Slint's `FontRequest::query_fontique`: the named family
        // first, then the generic sans-serif/system-UI fallbacks.
        query.set_families(
            std::iter::once(fontique::QueryFamily::from(requested)).chain(
                [
                    fontique::GenericFamily::SansSerif,
                    fontique::GenericFamily::SystemUi,
                ]
                .map(fontique::QueryFamily::Generic),
            ),
        );
        let mut selected = None;
        query.matches_with(|font| {
            selected = Some(font.family.0);
            fontique::QueryStatus::Stop
        });
        selected
    };
    let Some(id) = selected else {
        // A backend without system-font metadata cannot resolve the fallback;
        // keep the requested name rather than inventing a family.
        return ResolvedFontFamily {
            family: requested.to_owned(),
            substituted: false,
        };
    };
    let family = collection.family_name(id).unwrap_or(requested).to_owned();
    ResolvedFontFamily {
        family,
        substituted: requested_id != Some(id),
    }
}
/// Refresh the settings-only "effective font" line. The default monospace
/// fallback is already known to the bridge; otherwise resolve the requested
/// family through Slint's shared font collection.
pub(crate) fn refresh_settings_effective_font(ui: &AppWindow, requested: &str) {
    let fallback = ui.global::<Theme>().get_editor_font_fallback();
    let (family, substituted) = if fallback.is_empty() {
        let resolved = resolve_effective_font_family(requested);
        (resolved.family, resolved.substituted)
    } else {
        (fallback.to_string(), true)
    };
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "settings effective font: requested={requested} actual={family} substituted={substituted}"
        );
    }
    ui.set_settings_effective_font(family.into());
    ui.set_settings_font_substituted(substituted);
}
/// Push the persisted profile into the Slint theme global.
pub(crate) fn apply_settings_to_ui(ui: &AppWindow, settings: &Settings) {
    let theme = ui.global::<Theme>();
    ui.set_settings_version(env!("CARGO_PKG_VERSION").into());
    ui.set_settings_language_mode(settings.language.as_slint_mode());
    theme.set_mode(settings.theme.as_slint_mode());
    theme.set_configured_font_family(settings.editor.font_family.as_str().into());
    theme.set_configured_font_size(settings.editor.font_size);
    theme.set_word_wrap(settings.editor.word_wrap);
    theme.set_center_layout(settings.editor.center_layout);
    ui.set_tab_stacking(settings.workspace.tab_stacking);
    ui.set_folder_document_mode(settings.workspace.folder_display == FolderDisplayMode::Document);
}
pub(crate) fn open_settings(ui: &AppWindow, shared: &Shared) {
    wysiwyg::hide_inline_link_completion(ui, shared);
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let settings = shared.settings.borrow().clone();
    ui.set_settings_category(0);
    ui.set_settings_language_menu_visible(false);
    ui.set_settings_language_mode(settings.language.as_slint_mode());
    ui.set_settings_theme_mode(settings.theme.as_slint_mode());
    ui.set_settings_editor_font(settings.editor.font_family.as_str().into());
    ui.set_settings_editor_size(format_font_size(settings.editor.font_size).into());
    ui.set_settings_search_max_results(settings.search.max_results.to_string().into());
    ui.set_settings_indent_width(i32::from(settings.editor.indent_width));
    ui.set_settings_word_wrap(settings.editor.word_wrap);
    ui.set_settings_center_layout(settings.editor.center_layout);
    ui.set_settings_source_for_non_markdown(settings.editor.source_for_non_markdown);
    ui.set_settings_syntax_highlighting(settings.editor.syntax_highlighting);
    ui.set_settings_node_mode(settings.workspace.folder_display == FolderDisplayMode::Document);
    ui.set_settings_show_folder_notes(settings.workspace.show_folder_notes);
    ui.set_settings_reveal_on_tab_switch(settings.workspace.reveal_active_on_tab_switch);
    ui.set_settings_tab_stacking(settings.workspace.tab_stacking);
    ui.set_settings_session_restore(settings.session.restore);
    ui.set_settings_recovery_enabled(settings.recovery.enabled);
    ui.set_settings_error("".into());
    refresh_settings_effective_font(ui, settings.editor.font_family.as_str());
    ui.set_settings_visible(true);
    ui.invoke_focus_settings();
}
pub(crate) fn reset_settings_dialog(ui: &AppWindow) {
    let defaults = Settings::default();
    ui.set_settings_language_menu_visible(false);
    ui.set_settings_language_mode(defaults.language.as_slint_mode());
    ui.set_settings_theme_mode(defaults.theme.as_slint_mode());
    ui.set_settings_editor_font(defaults.editor.font_family.as_str().into());
    ui.set_settings_editor_size(format_font_size(defaults.editor.font_size).into());
    ui.set_settings_search_max_results(defaults.search.max_results.to_string().into());
    ui.set_settings_indent_width(i32::from(defaults.editor.indent_width));
    ui.set_settings_word_wrap(defaults.editor.word_wrap);
    ui.set_settings_center_layout(defaults.editor.center_layout);
    ui.set_settings_source_for_non_markdown(defaults.editor.source_for_non_markdown);
    ui.set_settings_syntax_highlighting(defaults.editor.syntax_highlighting);
    ui.set_settings_node_mode(defaults.workspace.folder_display == FolderDisplayMode::Document);
    ui.set_settings_show_folder_notes(defaults.workspace.show_folder_notes);
    ui.set_settings_reveal_on_tab_switch(defaults.workspace.reveal_active_on_tab_switch);
    ui.set_settings_tab_stacking(defaults.workspace.tab_stacking);
    ui.set_settings_session_restore(defaults.session.restore);
    ui.set_settings_recovery_enabled(defaults.recovery.enabled);
    ui.set_settings_error("".into());
}
pub(crate) fn apply_settings_from_ui(ui: &AppWindow, shared: &Shared) {
    let raw_size = ui.get_settings_editor_size();
    let Ok(font_size) = raw_size.as_str().trim().parse::<f32>() else {
        ui.set_settings_error(
            i18n::trf(
                "Font size must be a number in {min}–{max}",
                &[
                    ("min", settings::MIN_FONT_SIZE.to_string()),
                    ("max", settings::MAX_FONT_SIZE.to_string()),
                ],
            )
            .into(),
        );
        return;
    };
    if !font_size.is_finite()
        || !(settings::MIN_FONT_SIZE..=settings::MAX_FONT_SIZE).contains(&font_size)
    {
        ui.set_settings_error(
            i18n::trf(
                "Font size must be between {min} and {max}",
                &[
                    ("min", settings::MIN_FONT_SIZE.to_string()),
                    ("max", settings::MAX_FONT_SIZE.to_string()),
                ],
            )
            .into(),
        );
        return;
    }

    let raw_search_limit = ui.get_settings_search_max_results();
    let Ok(search_max_results) = raw_search_limit.as_str().trim().parse::<usize>() else {
        ui.set_settings_error(
            i18n::trf(
                "Search result limit must be a number in {min}–{max}",
                &[
                    ("min", settings::MIN_SEARCH_MAX_RESULTS.to_string()),
                    ("max", settings::MAX_SEARCH_MAX_RESULTS.to_string()),
                ],
            )
            .into(),
        );
        return;
    };
    if !(settings::MIN_SEARCH_MAX_RESULTS..=settings::MAX_SEARCH_MAX_RESULTS)
        .contains(&search_max_results)
    {
        ui.set_settings_error(
            i18n::trf(
                "Search result limit must be between {min} and {max}",
                &[
                    ("min", settings::MIN_SEARCH_MAX_RESULTS.to_string()),
                    ("max", settings::MAX_SEARCH_MAX_RESULTS.to_string()),
                ],
            )
            .into(),
        );
        return;
    }

    let current = shared.settings.borrow().clone();
    let settings = Settings {
        language: match ui.get_settings_language_mode() {
            1 => Language::ZhCn,
            2 => Language::En,
            _ => Language::System,
        },
        theme: match ui.get_settings_theme_mode() {
            0 => ThemeChoice::Light,
            1 => ThemeChoice::Dark,
            _ => ThemeChoice::System,
        },
        workspace: WorkspaceSettings {
            folder_display: if ui.get_settings_node_mode() {
                FolderDisplayMode::Document
            } else {
                FolderDisplayMode::Tree
            },
            reveal_active_on_tab_switch: ui.get_settings_reveal_on_tab_switch(),
            show_folder_notes: ui.get_settings_show_folder_notes(),
            tab_stacking: ui.get_settings_tab_stacking(),
        },
        editor: chainnote::app::settings::EditorSettings {
            font_family: ui.get_settings_editor_font().to_string(),
            font_size,
            word_wrap: ui.get_settings_word_wrap(),
            center_layout: ui.get_settings_center_layout(),
            source_for_non_markdown: ui.get_settings_source_for_non_markdown(),
            syntax_highlighting: ui.get_settings_syntax_highlighting(),
            indent_width: u8::try_from(ui.get_settings_indent_width())
                .ok()
                .filter(|width| matches!(width, 2 | 4))
                .unwrap_or(settings::DEFAULT_INDENT_WIDTH),
        },
        session: chainnote::app::settings::SessionSettings {
            restore: ui.get_settings_session_restore(),
        },
        recovery: chainnote::app::settings::RecoverySettings {
            enabled: ui.get_settings_recovery_enabled(),
            interval_secs: current.recovery.interval_secs,
        },
        recent: current.recent,
        search: settings::SearchSettings {
            max_results: search_max_results,
        },
    };
    apply_settings(ui, shared, settings, true);
    ui.set_settings_visible(false);
    ui.set_settings_language_menu_visible(false);
    ui.set_settings_error("".into());
    ui.invoke_focus_editor();
}
/// Apply a settings value at runtime and optionally persist it.
///
/// Invalid values are sanitized first. A failed write is shown in the error
/// strip but never blocks editing or reverts the in-memory profile.
pub(crate) fn apply_settings(ui: &AppWindow, shared: &Shared, settings: Settings, persist: bool) {
    let previous = shared.settings.borrow().clone();
    let (settings, warnings) = settings.sanitized();
    let family_changed = previous.editor.font_family != settings.editor.font_family;
    let font_changed =
        family_changed || (previous.editor.font_size - settings.editor.font_size).abs() > 0.001;
    let wrap_changed = previous.editor.word_wrap != settings.editor.word_wrap;
    let syntax_changed = previous.editor.syntax_highlighting != settings.editor.syntax_highlighting;
    let indent_changed = previous.editor.indent_width != settings.editor.indent_width;
    let source_default_changed =
        previous.editor.source_for_non_markdown != settings.editor.source_for_non_markdown;
    let recent_changed = previous.recent.max != settings.recent.max;
    let folder_display_changed =
        previous.workspace.folder_display != settings.workspace.folder_display;
    let folder_notes_changed =
        previous.workspace.show_folder_notes != settings.workspace.show_folder_notes;
    let tab_stacking_changed = previous.workspace.tab_stacking != settings.workspace.tab_stacking;

    let recovery_changed = previous.recovery != settings.recovery;
    let search_changed = previous.search != settings.search;

    apply_settings_to_ui(ui, &settings);
    *shared.settings.borrow_mut() = settings.clone();
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .set_syntax_highlighting(settings.editor.syntax_highlighting);
    shared
        .wysiwyg
        .borrow()
        .rows_model
        .set_indent_width(settings.editor.indent_width);
    if tab_stacking_changed {
        if settings.workspace.tab_stacking {
            // The stacked grid has no horizontal offset; drop any stale
            // scroll position so switching back starts from the first tab.
            ui.set_tabs_scroll_x(0.0);
        } else {
            let active = shared.tabs.borrow().active_index();
            keep_active_tab_visible(ui, shared, active);
        }
    }
    if folder_display_changed {
        shared
            .folder
            .borrow_mut()
            .set_document_mode(settings.workspace.folder_display == FolderDisplayMode::Document);
    }
    if folder_notes_changed {
        shared
            .folder
            .borrow_mut()
            .set_show_folder_notes(settings.workspace.show_folder_notes);
        wysiwyg::hide_inline_link_completion(ui, shared);
        *shared.link_file_candidates.borrow_mut() = None;
    }
    shared
        .tabs
        .borrow_mut()
        .set_recent_limit(settings.recent.max);
    if source_default_changed {
        // The setting is a default, not a retroactive switch: open tabs keep
        // their current mode. New opens and auto modes after a file-type
        // change use the new value.
        shared
            .tabs
            .borrow_mut()
            .set_source_for_non_markdown(settings.editor.source_for_non_markdown);
    }

    if recovery_changed {
        if !settings.recovery.enabled {
            shared
                .recovery_generation
                .set(shared.recovery_generation.get().wrapping_add(1));
            shared.recovery_refresh_scheduled.set(false);
            shared.recovery_entries.borrow_mut().clear();
            refresh_recovery(ui, shared);
            ui.set_recovery_visible(false);
        } else if shared.tabs.borrow().active().is_dirty() {
            schedule_recovery(ui, shared);
        }
    }

    let mut errors = warnings;
    if persist && let Err(error) = settings::save(&settings) {
        errors.push(error.user_message());
    }
    if font_changed {
        if family_changed {
            shared.font_warning_dismissed.set(false);
            shared.font_fallback_applied.set(false);
            ui.global::<Theme>().set_editor_font_fallback("".into());
            ui.set_font_warning_visible(false);
        }
        // Rebuild with the previous measured metrics so a size/theme change is
        // immediate. The hidden probes then report the new font's advances and
        // trigger one more rebuild (even when only the family changed). Both
        // Source and Wysiwyg use the virtualized row layout now. Keep the
        // source line at the viewport top across the height change.
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    } else if wrap_changed {
        // Width is unchanged; only the visual-line model needs recomputing.
        wysiwyg::rewrap_current(ui, shared);
    } else if syntax_changed || indent_changed {
        // Same layout/scroll anchor; only display-layer spans or indent
        // guides change.
        wysiwyg::rebuild_preserving_source_anchor(ui, shared);
    }
    if recent_changed {
        refresh_recent(shared);
    }
    if search_changed && ui.get_folder_search_visible() && !ui.get_folder_search_query().is_empty()
    {
        schedule_folder_search(ui, shared);
    }
    if folder_display_changed || folder_notes_changed {
        schedule_workspace_refresh(ui, shared);
    }
    if !errors.is_empty() {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_error(errors.join("；"));
    }
    refresh_ui_status(ui, shared);
}
pub(crate) fn format_font_size(value: f32) -> String {
    if (value - value.round()).abs() < 0.01 {
        format!("{:.0}", value)
    } else {
        format!("{value:.1}")
    }
}
