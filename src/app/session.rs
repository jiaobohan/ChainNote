//! Session persistence and restore for M8.
//!
//! `SessionDto` is the external persistence schema; it never serializes the
//! core `Document` directly. Paths are stored as UTF-8 strings, unknown or
//! corrupt sessions degrade to an empty session, and writes go through the
//! atomic file service. Unsaved text is never written here; crash drafts live
//! in `app::recovery`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::app::editor_controller::{EditorController, ViewMode};
use crate::app::file_service::{self, FileError};
use crate::app::folder_tree::folder_node_for_document;
use crate::app::i18n;
use crate::app::platform::paths;
use crate::app::recent_files::{MAX_RECENT_FOLDERS, RecentFiles};
use crate::app::tab_manager::{Tab, TabManager, TabViewState};

/// Current session schema version.
pub const SESSION_VERSION: u32 = 1;

/// Persisted window geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowBounds {
    pub width: f32,
    pub height: f32,
    pub x: Option<i32>,
    pub y: Option<i32>,
}

impl Default for WindowBounds {
    fn default() -> Self {
        Self {
            width: 1200.0,
            height: 800.0,
            x: None,
            y: None,
        }
    }
}

impl WindowBounds {
    /// Clamp sizes and drop invalid/off-screen positions.
    pub fn sanitized(self) -> Self {
        let width = if self.width.is_finite() {
            self.width.clamp(800.0, 10_000.0)
        } else {
            Self::default().width
        };
        let height = if self.height.is_finite() {
            self.height.clamp(600.0, 10_000.0)
        } else {
            Self::default().height
        };
        let position_ok = |value: i32| (-10_000..=10_000).contains(&value);
        Self {
            width,
            height,
            x: self.x.filter(|value| position_ok(*value)),
            y: self.y.filter(|value| position_ok(*value)),
        }
    }
}

/// One persisted tab. The document text always comes from disk on restore;
/// dirty drafts are handled by `app::recovery`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionTabDto {
    pub path: Option<String>,
    pub cursor: usize,
    pub anchor: usize,
    pub editor_scroll: f32,
    pub wysiwyg_scroll: f32,
    pub outline_visible: bool,
    /// `"wysiwyg"` or `"source"`.
    pub view_mode: String,
    /// `true` when the user chose `view_mode` explicitly. Auto modes follow
    /// the file type after a later Save As/rename; older sessions default to
    /// auto.
    pub view_mode_manual: bool,
    /// User-protected tab restored from the previous session.
    pub locked: bool,
}

impl Default for SessionTabDto {
    fn default() -> Self {
        Self {
            path: None,
            cursor: 0,
            anchor: 0,
            editor_scroll: 0.0,
            wysiwyg_scroll: 0.0,
            outline_visible: false,
            view_mode: "wysiwyg".to_owned(),
            view_mode_manual: false,
            locked: false,
        }
    }
}

/// External session schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionDto {
    pub version: u32,
    pub window: WindowBounds,
    pub active_tab: usize,
    pub tabs: Vec<SessionTabDto>,
    pub recent_files: Vec<String>,
    /// Recently opened folder-sidebar roots, newest first.
    pub recent_folders: Vec<String>,
    /// Root of the M10 folder sidebar. `None` means no workspace is open.
    pub workspace_folder: Option<String>,
    pub folder_sidebar_visible: bool,
    /// User preference for the right child nodes panel. The panel is only
    /// shown while this is true and the active document can list children.
    pub children_panel_enabled: bool,
    /// Last folder, kept even after closing the workspace so the sidebar can
    /// offer a one-click reopen after a restart.
    pub last_workspace_folder: Option<String>,
}

impl Default for SessionDto {
    fn default() -> Self {
        Self {
            version: SESSION_VERSION,
            window: WindowBounds::default(),
            active_tab: 0,
            tabs: Vec::new(),
            recent_files: Vec::new(),
            recent_folders: Vec::new(),
            workspace_folder: None,
            folder_sidebar_visible: false,
            children_panel_enabled: false,
            last_workspace_folder: None,
        }
    }
}

/// Session load/write failures. A corrupt session is never deleted by the app.
#[derive(Debug, Error)]
pub enum SessionError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error("session JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported session version {0}")]
    UnsupportedVersion(u32),
}

impl SessionError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::File(error) => error.user_message(),
            Self::Json(_) => {
                i18n::tr("The session file is invalid; defaults are in use.").to_owned()
            }
            Self::UnsupportedVersion(version) => i18n::trf(
                "Session version {version} is newer than this app; defaults are in use.",
                &[("version", version.to_string())],
            ),
        }
    }
}

/// Restored session state ready for the UI bridge.
#[derive(Debug)]
pub struct RestoredSession {
    pub manager: TabManager,
    pub window: Option<WindowBounds>,
    pub warnings: Vec<String>,
    pub workspace_folder: Option<PathBuf>,
    pub folder_sidebar_visible: bool,
    pub children_panel_enabled: bool,
    pub last_workspace_folder: Option<PathBuf>,
}

/// Full path of the session file.
pub fn session_path() -> PathBuf {
    paths::session_file()
}

/// Load the platform session file. A missing file yields `Ok(None)`.
pub fn load() -> Result<Option<SessionDto>, SessionError> {
    load_from(&session_path())
}

/// Testable loader with an explicit path.
pub fn load_from(path: &Path) -> Result<Option<SessionDto>, SessionError> {
    let Some(text) = file_service::read_optional_text(path)? else {
        return Ok(None);
    };
    let dto: SessionDto = serde_json::from_str(&text)?;
    if dto.version > SESSION_VERSION {
        return Err(SessionError::UnsupportedVersion(dto.version));
    }
    Ok(Some(dto))
}

/// Save to the platform session file with an atomic replace.
pub fn save(dto: &SessionDto) -> Result<(), SessionError> {
    save_to(&session_path(), dto)
}

/// Testable writer with an explicit path.
pub fn save_to(path: &Path, dto: &SessionDto) -> Result<(), SessionError> {
    let json = serde_json::to_string_pretty(dto)?;
    file_service::write_text_atomic(path, &json)?;
    Ok(())
}

/// Convert a path to the UTF-8 representation used by session DTOs.
pub fn storage_string(path: &Path) -> Option<String> {
    paths::storage_path(path).to_str().map(str::to_owned)
}

/// Build a DTO snapshot from the current manager and window geometry.
///
/// The folder sidebar and the child nodes panel are not part of the tab
/// manager, so the UI bridge uses [`to_dto_with_workspace`] to include them.
/// This wrapper keeps the existing headless API and tests focused on tabs.
pub fn to_dto(manager: &TabManager, window: WindowBounds) -> SessionDto {
    to_dto_with_workspace(manager, window, None, false, false)
}

/// Build a DTO including the optional workspace folder and shell panel state.
pub fn to_dto_with_workspace(
    manager: &TabManager,
    window: WindowBounds,
    workspace_folder: Option<&Path>,
    folder_sidebar_visible: bool,
    children_panel_enabled: bool,
) -> SessionDto {
    let tabs: Vec<SessionTabDto> = manager
        .tabs()
        .iter()
        .map(|tab| {
            let controller = tab.controller();
            let view = tab.view();
            SessionTabDto {
                path: controller.path().and_then(storage_string),
                cursor: controller.cursor(),
                anchor: controller.anchor(),
                editor_scroll: view.editor_scroll,
                wysiwyg_scroll: view.wysiwyg_scroll,
                outline_visible: view.outline_visible,
                view_mode: match controller.view_mode() {
                    ViewMode::Wysiwyg => "wysiwyg",
                    ViewMode::Source => "source",
                }
                .to_owned(),
                view_mode_manual: controller.view_mode_is_manual(),
                locked: tab.is_locked(),
            }
        })
        .collect();
    let recent_files: Vec<String> = manager
        .recent_files()
        .iter()
        .filter_map(|path| storage_string(path))
        .collect();
    let recent_folders: Vec<String> = manager
        .recent_folders()
        .iter()
        .filter_map(|path| storage_string(path))
        .collect();
    let workspace_folder = workspace_folder.and_then(storage_string);
    SessionDto {
        version: SESSION_VERSION,
        window: window.sanitized(),
        active_tab: manager.active_index(),
        tabs,
        recent_files,
        recent_folders,
        last_workspace_folder: workspace_folder.clone(),
        workspace_folder,
        folder_sidebar_visible,
        children_panel_enabled,
    }
}

/// Rebuild tabs from a session DTO. Missing files and non-UTF-8 paths are
/// skipped with a non-blocking warning. Content always comes from disk.
///
/// The saved per-tab mode and its auto/manual origin win over the current
/// file-type default; `source_for_non_markdown` only configures later opens
/// and path changes.
pub fn restore(dto: &SessionDto) -> RestoredSession {
    restore_with_source_for_non_markdown(dto, true)
}

/// Like [`restore`], with the configured non-Markdown view-mode default.
pub fn restore_with_source_for_non_markdown(
    dto: &SessionDto,
    source_for_non_markdown: bool,
) -> RestoredSession {
    let mut warnings = Vec::new();
    let mut tabs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (index, tab_dto) in dto.tabs.iter().enumerate() {
        let Some(path_text) = tab_dto.path.as_deref() else {
            // A path-less session tab only makes sense as a clean Untitled tab.
            let mut controller = EditorController::new();
            controller.restore_view_mode(
                parse_view_mode(&tab_dto.view_mode),
                tab_dto.view_mode_manual,
            );
            let mut tab = Tab::with_controller(controller, view_from_dto(tab_dto));
            tab.set_locked(tab_dto.locked);
            tabs.push(tab);
            continue;
        };
        let path = PathBuf::from(path_text);
        if !seen.insert(paths::path_key(&path)) {
            warnings.push(i18n::trf(
                "Duplicate path in session skipped: {path}",
                &[("path", path_text.to_owned())],
            ));
            continue;
        }
        let mut controller = EditorController::new();
        let restored = match controller.open_path(&path) {
            Ok(()) => true,
            // A folder note may legitimately not exist yet. Restore it as the
            // same clean, path-bound empty document the folder node opens;
            // saving will create the file. Other missing files still warn.
            Err(FileError::NotFound(_))
                if path.symlink_metadata().is_err()
                    && path.parent().is_some_and(Path::is_dir)
                    && folder_node_for_document(&path).is_some() =>
            {
                controller.open_empty_at(path.clone());
                true
            }
            Err(_) => false,
        };
        if restored {
            controller.restore_view_mode(
                parse_view_mode(&tab_dto.view_mode),
                tab_dto.view_mode_manual,
            );
            controller.jump_to(tab_dto.cursor);
            controller.update_cursor(tab_dto.cursor, tab_dto.anchor);
            let mut tab = Tab::with_controller(controller, view_from_dto(tab_dto));
            tab.set_locked(tab_dto.locked);
            tabs.push(tab);
        } else {
            warnings.push(i18n::trf(
                "Could not restore session tab {index}: {path}",
                &[
                    ("index", (index + 1).to_string()),
                    ("path", path_text.to_owned()),
                ],
            ));
        }
    }
    if tabs.is_empty() && !dto.tabs.is_empty() {
        warnings.push(
            i18n::tr(
                "No tabs from the previous session are available; started with an empty document.",
            )
            .to_owned(),
        );
    }
    let recent_files = RecentFiles::new(
        dto.recent_files
            .iter()
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
    );
    let mut manager =
        TabManager::from_restored(tabs, dto.active_tab, recent_files, source_for_non_markdown);
    manager.set_recent_folders(recent_folders_from(dto));
    let workspace_folder = non_empty_path(dto.workspace_folder.as_deref());
    let last_workspace_folder = non_empty_path(dto.last_workspace_folder.as_deref());
    RestoredSession {
        manager,
        window: Some(dto.window.sanitized()),
        warnings,
        workspace_folder,
        folder_sidebar_visible: dto.folder_sidebar_visible,
        children_panel_enabled: dto.children_panel_enabled,
        last_workspace_folder,
    }
}

/// Recent files from a session that is not fully restored (CLI startup).
pub fn recent_files_from(dto: &SessionDto) -> RecentFiles {
    RecentFiles::new(
        dto.recent_files
            .iter()
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
    )
}

/// Recent workspace folders from a session that is not fully restored.
pub fn recent_folders_from(dto: &SessionDto) -> RecentFiles {
    RecentFiles::with_max(
        dto.recent_folders
            .iter()
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        MAX_RECENT_FOLDERS,
    )
}

fn non_empty_path(value: Option<&str>) -> Option<PathBuf> {
    value
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

fn parse_view_mode(value: &str) -> ViewMode {
    match value {
        "source" => ViewMode::Source,
        _ => ViewMode::Wysiwyg,
    }
}

fn view_from_dto(dto: &SessionTabDto) -> TabViewState {
    TabViewState {
        editor_scroll: dto.editor_scroll,
        wysiwyg_scroll: dto.wysiwyg_scroll,
        outline_visible: dto.outline_visible,
    }
    .sanitized()
}
