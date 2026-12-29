//! Versioned application settings (M9).
//!
//! `SettingsDto` is the external persistence schema; runtime code uses the
//! typed [`Settings`] value. Settings never contain document text or full
//! document paths, writes go through the atomic file service, and every field
//! is clamped/validated so a hand-edited or partially corrupt file can never
//! block startup.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::app::file_service::{self, FileError};
use crate::app::i18n::{self, Language};
use crate::app::platform::paths;

/// Current settings schema version.
pub const SETTINGS_VERSION: u32 = 2;

/// Default editor font family. Maple Mono Normal NL NF CN is a monospaced
/// family with CJK coverage; Slint falls back to the platform font when it is
/// missing.
pub const DEFAULT_FONT_FAMILY: &str = "Maple Mono Normal NL NF CN";
/// Default editor font size in logical pixels.
pub const DEFAULT_FONT_SIZE: f32 = 16.0;
/// Default indent width in spaces for Tab in ordinary text and code.
pub const DEFAULT_INDENT_WIDTH: u8 = 4;
/// Wysiwyg layout design baseline in logical pixels.
///
/// Row metrics, indents and the painted caret/strike geometry are calibrated
/// at 14 px. Keep this independent of [`DEFAULT_FONT_SIZE`] so changing the
/// default font size never silently rescales every layout constant.
pub const DESIGN_FONT_SIZE: f32 = 14.0;
/// Smallest accepted editor font size.
pub const MIN_FONT_SIZE: f32 = 10.0;
/// Largest accepted editor font size.
pub const MAX_FONT_SIZE: f32 = 32.0;
/// Default crash-recovery refresh interval.
pub const DEFAULT_RECOVERY_INTERVAL_SECS: u64 = 5;
/// Smallest accepted crash-recovery refresh interval.
pub const MIN_RECOVERY_INTERVAL_SECS: u64 = 1;
/// Largest accepted crash-recovery refresh interval.
pub const MAX_RECOVERY_INTERVAL_SECS: u64 = 60;
/// Default/maximum recent-file count.
pub const DEFAULT_RECENT_MAX: usize = 10;
/// Largest accepted recent-file count.
pub const MAX_RECENT_MAX: usize = 50;
/// Default folder-search result limit.
pub const DEFAULT_SEARCH_MAX_RESULTS: usize = 1_000;
/// Smallest accepted folder-search result limit.
pub const MIN_SEARCH_MAX_RESULTS: usize = 50;
/// Largest accepted folder-search result limit.
pub const MAX_SEARCH_MAX_RESULTS: usize = 5_000;

/// Theme selection persisted in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    Light,
    Dark,
    /// Follow the platform colour scheme; the Slint palette reports it.
    #[default]
    System,
}

impl ThemeChoice {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    /// Numeric value consumed by the Slint `Theme.mode` property.
    pub const fn as_slint_mode(self) -> i32 {
        match self {
            Self::Light => 0,
            Self::Dark => 1,
            Self::System => 2,
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

/// How folder nodes are presented in the workspace tree.
///
/// `Tree` preserves the M10 file/folder browser. `Document` treats a folder as
/// a document whose content is `<folder>/.<folder>.md`; the tree keeps its
/// hierarchy/disclosure controls, but a main-row click opens that note. The
/// folder's own reserved note is hidden by default; `show_folder_notes` can
/// expose it. Other dot-prefixed entries remain visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderDisplayMode {
    Tree,
    /// Default since 2026-11-30: a folder row opens its folder note.
    #[default]
    Document,
}

impl FolderDisplayMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Document => "document",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tree" => Some(Self::Tree),
            "document" | "documents" | "notes" => Some(Self::Document),
            _ => None,
        }
    }
}

/// Workspace navigation settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkspaceSettings {
    pub folder_display: FolderDisplayMode,
    /// Expand the active file's ancestor folders after switching tabs and
    /// scroll the workspace tree to the active row.
    ///
    /// Off by default so the workspace tree keeps its visible content and
    /// scroll position during tab navigation. Explicit opens always reveal the
    /// target ancestors.
    pub reveal_active_on_tab_switch: bool,
    /// Show the reserved folder note (`.<folder>.md`) in the workspace tree and
    /// link-file suggestions. Off by default; document-node mode still opens
    /// folders through their folder row.
    pub show_folder_notes: bool,
    /// Wrap overflowing tabs into multiple rows instead of scrolling them
    /// horizontally. Off by default so the existing single-row tab strip is
    /// unchanged for existing users.
    pub tab_stacking: bool,
}

/// Editor typography and wrapping.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorSettings {
    pub font_family: String,
    pub font_size: f32,
    pub word_wrap: bool,
    /// Center the writing column at a readable width instead of stretching it
    /// across the pane. Shared by Source and Wysiwyg. On by default.
    pub center_layout: bool,
    /// Open non-Markdown text files in Source mode by default.
    ///
    /// This is a default for future opens and auto modes whose path changes
    /// between Markdown and non-Markdown; it never switches an open tab.
    pub source_for_non_markdown: bool,
    /// Enable syntax highlighting for non-Markdown code files in Source mode
    /// and fenced code block content in Wysiwyg. On by default; toggling it
    /// only affects display-layer spans.
    pub syntax_highlighting: bool,
    /// Number of spaces inserted by one Tab indent level (2 or 4).
    pub indent_width: u8,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_family: DEFAULT_FONT_FAMILY.to_owned(),
            font_size: DEFAULT_FONT_SIZE,
            word_wrap: true,
            center_layout: true,
            source_for_non_markdown: true,
            syntax_highlighting: true,
            indent_width: DEFAULT_INDENT_WIDTH,
        }
    }
}

/// Session restore behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionSettings {
    pub restore: bool,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self { restore: true }
    }
}

/// Crash-recovery behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoverySettings {
    pub enabled: bool,
    pub interval_secs: u64,
}

impl Default for RecoverySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: DEFAULT_RECOVERY_INTERVAL_SECS,
        }
    }
}

impl RecoverySettings {
    /// Refresh interval in milliseconds, already validated.
    pub fn interval_ms(self) -> u64 {
        self.interval_secs
            .clamp(MIN_RECOVERY_INTERVAL_SECS, MAX_RECOVERY_INTERVAL_SECS)
            * 1_000
    }
}

/// Recent-file list limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentSettings {
    pub max: usize,
}

impl Default for RecentSettings {
    fn default() -> Self {
        Self {
            max: DEFAULT_RECENT_MAX,
        }
    }
}

/// Folder search limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchSettings {
    /// Maximum collected matches before a search stops and reports truncation.
    pub max_results: usize,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            max_results: DEFAULT_SEARCH_MAX_RESULTS,
        }
    }
}

/// Validated runtime settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// UI and Rust-message language. Applied at startup; changing it requires
    /// a restart so every dynamic string is rebuilt in one language.
    pub language: Language,
    pub theme: ThemeChoice,
    pub workspace: WorkspaceSettings,
    pub editor: EditorSettings,
    pub session: SessionSettings,
    pub recovery: RecoverySettings,
    pub recent: RecentSettings,
    pub search: SearchSettings,
}

impl Settings {
    /// Validate every field, replacing invalid values with defaults.
    ///
    /// Returns the sanitized settings plus human-readable warnings. Warnings
    /// never contain document text or paths.
    pub fn sanitized(self) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let default = Self::default();

        let font_family = sanitize_font_family(&self.editor.font_family);
        if font_family.is_empty() {
            warnings.push(i18n::trf(
                "Settings field editor.font_family is invalid; restored default {default}",
                &[("default", DEFAULT_FONT_FAMILY.to_owned())],
            ));
        }
        let font_family = if font_family.is_empty() {
            default.editor.font_family.clone()
        } else {
            font_family
        };

        let font_size = if self.editor.font_size.is_finite()
            && (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&self.editor.font_size)
        {
            self.editor.font_size
        } else {
            warnings.push(i18n::trf(
                "Settings field editor.font_size is outside {min}–{max}; restored default {default}",
                &[
                    ("min", MIN_FONT_SIZE.to_string()),
                    ("max", MAX_FONT_SIZE.to_string()),
                    ("default", DEFAULT_FONT_SIZE.to_string()),
                ],
            ));
            DEFAULT_FONT_SIZE
        };

        let interval_secs = if (MIN_RECOVERY_INTERVAL_SECS..=MAX_RECOVERY_INTERVAL_SECS)
            .contains(&self.recovery.interval_secs)
        {
            self.recovery.interval_secs
        } else {
            warnings.push(i18n::trf(
                "Settings field recovery.interval_secs is outside {min}–{max}; restored default {default}",
                &[
                    ("min", MIN_RECOVERY_INTERVAL_SECS.to_string()),
                    ("max", MAX_RECOVERY_INTERVAL_SECS.to_string()),
                    ("default", DEFAULT_RECOVERY_INTERVAL_SECS.to_string()),
                ],
            ));
            DEFAULT_RECOVERY_INTERVAL_SECS
        };

        let indent_width = if matches!(self.editor.indent_width, 2 | 4) {
            self.editor.indent_width
        } else {
            warnings.push(i18n::trf(
                "Settings field editor.indent_width is invalid; restored default {default}",
                &[("default", DEFAULT_INDENT_WIDTH.to_string())],
            ));
            DEFAULT_INDENT_WIDTH
        };

        let recent_max = if self.recent.max == 0 || self.recent.max > MAX_RECENT_MAX {
            warnings.push(i18n::trf(
                "Settings field recent.max is outside 1–{max}; restored default {default}",
                &[
                    ("max", MAX_RECENT_MAX.to_string()),
                    ("default", DEFAULT_RECENT_MAX.to_string()),
                ],
            ));
            DEFAULT_RECENT_MAX
        } else {
            self.recent.max
        };

        let search_max_results = if (MIN_SEARCH_MAX_RESULTS..=MAX_SEARCH_MAX_RESULTS)
            .contains(&self.search.max_results)
        {
            self.search.max_results
        } else {
            warnings.push(i18n::trf(
                "Settings field search.max_results is outside {min}–{max}; restored default {default}",
                &[
                    ("min", MIN_SEARCH_MAX_RESULTS.to_string()),
                    ("max", MAX_SEARCH_MAX_RESULTS.to_string()),
                    ("default", DEFAULT_SEARCH_MAX_RESULTS.to_string()),
                ],
            ));
            DEFAULT_SEARCH_MAX_RESULTS
        };

        (
            Self {
                language: self.language,
                theme: self.theme,
                workspace: self.workspace,
                editor: EditorSettings {
                    font_family,
                    font_size,
                    word_wrap: self.editor.word_wrap,
                    center_layout: self.editor.center_layout,
                    source_for_non_markdown: self.editor.source_for_non_markdown,
                    syntax_highlighting: self.editor.syntax_highlighting,
                    indent_width,
                },
                session: self.session,
                recovery: RecoverySettings {
                    enabled: self.recovery.enabled,
                    interval_secs,
                },
                recent: RecentSettings { max: recent_max },
                search: SearchSettings {
                    max_results: search_max_results,
                },
            },
            warnings,
        )
    }
}

/// Loaded settings plus non-fatal warnings.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub warnings: Vec<String>,
}

/// Settings load/write failures. A corrupt file is never deleted.
#[derive(Debug, Error)]
pub enum SettingsError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error("settings JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported settings version {0}")]
    UnsupportedVersion(u32),
}

impl SettingsError {
    /// Short user-facing warning without dumping the full file contents.
    pub fn user_message(&self) -> String {
        match self {
            Self::File(error) => i18n::trf(
                "Could not read or write settings: {error}",
                &[("error", error.user_message())],
            ),
            Self::Json(_) => {
                i18n::tr("The settings file is invalid; defaults are in use.").to_owned()
            }
            Self::UnsupportedVersion(version) => i18n::trf(
                "Settings version {version} is newer than this app; defaults are in use.",
                &[("version", version.to_string())],
            ),
        }
    }
}

/// Full path of the platform settings file.
pub fn settings_path() -> PathBuf {
    paths::settings_file()
}

/// Load the platform settings file. A missing file yields `Ok(None)`.
pub fn load() -> Result<Option<LoadedSettings>, SettingsError> {
    load_from(&settings_path())
}

/// Testable loader with an explicit path.
pub fn load_from(path: &Path) -> Result<Option<LoadedSettings>, SettingsError> {
    let Some(text) = file_service::read_optional_text(path)? else {
        return Ok(None);
    };
    let dto: SettingsDto = serde_json::from_str(&text)?;
    if dto.version > SETTINGS_VERSION {
        return Err(SettingsError::UnsupportedVersion(dto.version));
    }
    // Resolve the persisted language before generating sanitized warnings.
    let language = Language::parse(&dto.language).unwrap_or_default().resolve();
    i18n::set_language(language);
    Ok(Some(dto.into_settings()))
}

/// Save to the platform settings file with an atomic replace.
pub fn save(settings: &Settings) -> Result<(), SettingsError> {
    save_to(&settings_path(), settings)
}

/// Testable writer with an explicit path.
pub fn save_to(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
    // Never persist out-of-range values, even if a programmatic caller skipped
    // `sanitized()`.
    let (settings, _) = settings.clone().sanitized();
    let dto = SettingsDto::from(&settings);
    let json = serde_json::to_string_pretty(&dto)?;
    file_service::write_text_atomic(path, &json)?;
    Ok(())
}

/// External persistence schema. Fields are owned and versioned; unknown
/// values degrade to defaults instead of failing the whole application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SettingsDto {
    version: u32,
    language: String,
    theme: String,
    workspace: WorkspaceDto,
    editor: EditorDto,
    session: SessionDto,
    recovery: RecoveryDto,
    recent: RecentDto,
    search: SearchDto,
}

impl Default for SettingsDto {
    fn default() -> Self {
        let settings = Settings::default();
        Self::from(&settings)
    }
}

impl From<&Settings> for SettingsDto {
    fn from(settings: &Settings) -> Self {
        Self {
            version: SETTINGS_VERSION,
            language: settings.language.as_str().to_owned(),
            theme: settings.theme.as_str().to_owned(),
            workspace: WorkspaceDto {
                folder_display: settings.workspace.folder_display.as_str().to_owned(),
                reveal_active_on_tab_switch: settings.workspace.reveal_active_on_tab_switch,
                show_folder_notes: settings.workspace.show_folder_notes,
                tab_stacking: settings.workspace.tab_stacking,
            },
            editor: EditorDto {
                font_family: settings.editor.font_family.clone(),
                font_size: settings.editor.font_size,
                word_wrap: settings.editor.word_wrap,
                center_layout: settings.editor.center_layout,
                source_for_non_markdown: settings.editor.source_for_non_markdown,
                syntax_highlighting: settings.editor.syntax_highlighting,
                indent_width: settings.editor.indent_width,
            },
            session: SessionDto {
                restore: settings.session.restore,
            },
            recovery: RecoveryDto {
                enabled: settings.recovery.enabled,
                interval_secs: settings.recovery.interval_secs,
            },
            recent: RecentDto {
                max: settings.recent.max,
            },
            search: SearchDto {
                max_results: settings.search.max_results,
            },
        }
    }
}

impl SettingsDto {
    fn into_settings(self) -> LoadedSettings {
        let defaults = Settings::default();
        let mut warnings = Vec::new();
        let language = Language::parse(&self.language).unwrap_or_else(|| {
            warnings.push(i18n::trf(
                "Settings field language is not recognized ({value}); restored default system",
                &[("value", printable(&self.language))],
            ));
            defaults.language
        });
        let theme = ThemeChoice::parse(&self.theme).unwrap_or_else(|| {
            warnings.push(i18n::trf(
                "Settings field theme is not recognized ({value}); restored default system",
                &[("value", printable(&self.theme))],
            ));
            defaults.theme
        });
        let folder_display = FolderDisplayMode::parse(&self.workspace.folder_display)
            .unwrap_or_else(|| {
                warnings.push(i18n::trf(
                    "Settings field workspace.folder_display is not recognized ({value}); restored default document",
                    &[("value", printable(&self.workspace.folder_display))],
                ));
                defaults.workspace.folder_display
            });
        let settings = Settings {
            language,
            theme,
            workspace: WorkspaceSettings {
                folder_display,
                reveal_active_on_tab_switch: self.workspace.reveal_active_on_tab_switch,
                show_folder_notes: self.workspace.show_folder_notes,
                tab_stacking: self.workspace.tab_stacking,
            },
            editor: EditorSettings {
                font_family: self.editor.font_family,
                font_size: self.editor.font_size,
                word_wrap: self.editor.word_wrap,
                center_layout: self.editor.center_layout,
                source_for_non_markdown: self.editor.source_for_non_markdown,
                syntax_highlighting: self.editor.syntax_highlighting,
                indent_width: self.editor.indent_width,
            },
            session: SessionSettings {
                restore: self.session.restore,
            },
            recovery: RecoverySettings {
                enabled: self.recovery.enabled,
                interval_secs: self.recovery.interval_secs,
            },
            recent: RecentSettings {
                max: self.recent.max,
            },
            search: SearchSettings {
                max_results: self.search.max_results,
            },
        };
        let (settings, mut field_warnings) = settings.sanitized();
        warnings.append(&mut field_warnings);
        LoadedSettings { settings, warnings }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct WorkspaceDto {
    folder_display: String,
    reveal_active_on_tab_switch: bool,
    show_folder_notes: bool,
    tab_stacking: bool,
}

impl Default for WorkspaceDto {
    fn default() -> Self {
        let workspace = WorkspaceSettings::default();
        Self {
            folder_display: workspace.folder_display.as_str().to_owned(),
            reveal_active_on_tab_switch: workspace.reveal_active_on_tab_switch,
            show_folder_notes: workspace.show_folder_notes,
            tab_stacking: workspace.tab_stacking,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct EditorDto {
    font_family: String,
    font_size: f32,
    word_wrap: bool,
    center_layout: bool,
    source_for_non_markdown: bool,
    syntax_highlighting: bool,
    indent_width: u8,
}

impl Default for EditorDto {
    fn default() -> Self {
        let editor = EditorSettings::default();
        Self {
            font_family: editor.font_family,
            font_size: editor.font_size,
            word_wrap: editor.word_wrap,
            center_layout: editor.center_layout,
            source_for_non_markdown: editor.source_for_non_markdown,
            syntax_highlighting: editor.syntax_highlighting,
            indent_width: editor.indent_width,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SessionDto {
    restore: bool,
}

impl Default for SessionDto {
    fn default() -> Self {
        let session = SessionSettings::default();
        Self {
            restore: session.restore,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct RecoveryDto {
    enabled: bool,
    interval_secs: u64,
}

impl Default for RecoveryDto {
    fn default() -> Self {
        let recovery = RecoverySettings::default();
        Self {
            enabled: recovery.enabled,
            interval_secs: recovery.interval_secs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct RecentDto {
    max: usize,
}

impl Default for RecentDto {
    fn default() -> Self {
        Self {
            max: RecentSettings::default().max,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SearchDto {
    max_results: usize,
}

impl Default for SearchDto {
    fn default() -> Self {
        Self {
            max_results: SearchSettings::default().max_results,
        }
    }
}

/// Trim a configured font family and reject control characters / oversized
/// values. An empty result means "invalid".
fn sanitize_font_family(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 128 || trimmed.chars().any(char::is_control)
    {
        return String::new();
    }
    trimmed.to_owned()
}

/// Render a persisted string for a warning without echoing arbitrary control
/// characters or unbounded content.
fn printable(value: &str) -> String {
    let mut text: String = value
        .chars()
        .take(32)
        .map(|character| {
            if character.is_control() {
                '?'
            } else {
                character
            }
        })
        .collect();
    if value.chars().count() > 32 {
        text.push('…');
    }
    if text.is_empty() {
        i18n::tr("(empty)").to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.theme, ThemeChoice::System);
        assert_eq!(
            settings.workspace.folder_display,
            FolderDisplayMode::Document
        );
        assert!(!settings.workspace.reveal_active_on_tab_switch);
        assert!(!settings.workspace.show_folder_notes);
        assert!(!settings.workspace.tab_stacking);
        assert_eq!(settings.editor.font_family, DEFAULT_FONT_FAMILY);
        assert_eq!(settings.editor.font_size, DEFAULT_FONT_SIZE);
        assert!(settings.editor.word_wrap);
        assert!(settings.editor.center_layout);
        assert!(settings.editor.source_for_non_markdown);
        assert!(settings.editor.syntax_highlighting);
        assert_eq!(settings.editor.indent_width, DEFAULT_INDENT_WIDTH);
        assert!(settings.session.restore);
        assert!(settings.recovery.enabled);
        assert_eq!(settings.recovery.interval_ms(), 5_000);
        assert_eq!(settings.recent.max, DEFAULT_RECENT_MAX);
        assert_eq!(settings.search.max_results, DEFAULT_SEARCH_MAX_RESULTS);
    }

    #[test]
    fn invalid_values_fall_back_with_warnings() {
        let settings = Settings {
            language: Language::ZhCn,
            theme: ThemeChoice::Dark,
            workspace: WorkspaceSettings {
                folder_display: FolderDisplayMode::Document,
                reveal_active_on_tab_switch: true,
                show_folder_notes: true,
                tab_stacking: true,
            },
            editor: EditorSettings {
                font_family: "   ".to_owned(),
                font_size: 200.0,
                word_wrap: false,
                center_layout: true,
                source_for_non_markdown: false,
                syntax_highlighting: false,
                indent_width: 3,
            },
            session: SessionSettings { restore: false },
            recovery: RecoverySettings {
                enabled: false,
                interval_secs: 0,
            },
            recent: RecentSettings { max: 0 },
            search: SearchSettings { max_results: 1 },
        };
        let (settings, warnings) = settings.sanitized();
        assert_eq!(settings.language, Language::ZhCn);
        assert_eq!(settings.theme, ThemeChoice::Dark);
        assert!(settings.workspace.reveal_active_on_tab_switch);
        assert!(settings.workspace.show_folder_notes);
        assert!(settings.workspace.tab_stacking);
        assert_eq!(settings.editor.font_family, DEFAULT_FONT_FAMILY);
        assert_eq!(settings.editor.font_size, DEFAULT_FONT_SIZE);
        assert!(!settings.editor.word_wrap);
        assert!(settings.editor.center_layout);
        assert!(!settings.editor.source_for_non_markdown);
        assert!(!settings.editor.syntax_highlighting);
        assert_eq!(settings.editor.indent_width, DEFAULT_INDENT_WIDTH);
        assert!(!settings.session.restore);
        assert!(!settings.recovery.enabled);
        assert_eq!(
            settings.recovery.interval_secs,
            DEFAULT_RECOVERY_INTERVAL_SECS
        );
        assert_eq!(settings.recent.max, DEFAULT_RECENT_MAX);
        assert_eq!(settings.search.max_results, DEFAULT_SEARCH_MAX_RESULTS);
        assert_eq!(warnings.len(), 6);
    }

    #[test]
    fn non_finite_font_size_is_rejected() {
        let (settings, warnings) = Settings {
            editor: EditorSettings {
                font_size: f32::NAN,
                ..EditorSettings::default()
            },
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(settings.editor.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn dto_roundtrip_preserves_values() {
        let settings = Settings {
            language: Language::En,
            theme: ThemeChoice::Dark,
            workspace: WorkspaceSettings {
                folder_display: FolderDisplayMode::Document,
                reveal_active_on_tab_switch: true,
                show_folder_notes: true,
                tab_stacking: true,
            },
            editor: EditorSettings {
                font_family: "Consolas".to_owned(),
                font_size: 18.0,
                word_wrap: false,
                center_layout: true,
                source_for_non_markdown: false,
                syntax_highlighting: false,
                indent_width: 2,
            },
            session: SessionSettings { restore: false },
            recovery: RecoverySettings {
                enabled: false,
                interval_secs: 8,
            },
            recent: RecentSettings { max: 5 },
            search: SearchSettings { max_results: 2_500 },
        };
        let json = serde_json::to_string(&SettingsDto::from(&settings)).unwrap();
        let dto: SettingsDto = serde_json::from_str(&json).unwrap();
        assert_eq!(dto.into_settings().settings, settings);
    }

    #[test]
    fn unknown_theme_and_version_are_handled() {
        let dto: SettingsDto = serde_json::from_str(
            r#"{"version":1,"theme":"neon","workspace":{"folder_display":"unknown"}}"#,
        )
        .unwrap();
        let loaded = dto.into_settings();
        assert_eq!(loaded.settings.theme, ThemeChoice::System);
        assert_eq!(
            loaded.settings.workspace.folder_display,
            FolderDisplayMode::Document
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.contains("theme"))
        );
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.contains("folder_display"))
        );

        let dto: SettingsDto = serde_json::from_str(r#"{"version":99}"#).unwrap();
        assert!(dto.version > SETTINGS_VERSION);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let dto: SettingsDto = serde_json::from_str("{}").unwrap();
        assert_eq!(dto.into_settings().settings, Settings::default());
    }

    #[test]
    fn printable_does_not_echo_control_characters() {
        i18n::set_language(crate::app::i18n::ResolvedLanguage::ZhCn);
        assert_eq!(printable("a\nb"), "a?b");
        assert_eq!(printable(""), "(空)");
        assert_eq!(printable(&"x".repeat(40)).chars().count(), 33);
    }
}
