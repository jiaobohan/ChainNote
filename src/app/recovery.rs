//! Crash-recovery snapshots for dirty tabs (M8).
//!
//! Snapshots contain unsaved text and therefore live only in the platform
//! data directory. They are written atomically, never logged, cleaned after a
//! successful save/close, and pruned after seven days at startup. Restoring a
//! snapshot always opens a dirty tab; it never writes the original file.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::app::editor_controller::ViewMode;
use crate::app::file_service::{self, FileError};
use crate::app::i18n;
use crate::app::platform::paths;
use crate::app::tab_manager::{Tab, TabManager, TabViewState};
use crate::core::document::{Document, LineEnding};

/// Prefix reserved for ChainNote recovery files.
pub const RECOVERY_PREFIX: &str = "recovery-";
/// Current snapshot schema version.
pub const RECOVERY_VERSION: u32 = 1;
/// Snapshots older than this are removed at startup.
pub const RECOVERY_MAX_AGE_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// Text-change debounce before the first snapshot (also used by the bridge).
pub const RECOVERY_DEBOUNCE_MS: u64 = 1_000;
/// While a tab stays dirty, update the snapshot at this interval.
pub const RECOVERY_REFRESH_MS: u64 = 5_000;

/// Serialized recovery snapshot. This is a persistence DTO, not an entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecoverySnapshot {
    pub version: u32,
    pub tab_id: u64,
    pub path: Option<String>,
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    /// `"lf"` or `"crlf"`.
    pub line_ending: String,
    pub has_bom: bool,
    pub mixed_line_endings: bool,
    /// `"wysiwyg"` or `"source"`.
    pub view_mode: String,
    /// `true` when the user chose `view_mode` explicitly; older snapshots
    /// default to an auto mode.
    pub view_mode_manual: bool,
    pub saved_at_ms: u64,
    /// Original file mtime when the snapshot was written; used to warn when
    /// the disk file changed during the crash.
    pub original_modified_ms: Option<u64>,
}

impl Default for RecoverySnapshot {
    fn default() -> Self {
        Self {
            version: RECOVERY_VERSION,
            tab_id: 0,
            path: None,
            text: String::new(),
            cursor: 0,
            anchor: 0,
            line_ending: "lf".to_owned(),
            has_bom: false,
            mixed_line_endings: false,
            view_mode: "wysiwyg".to_owned(),
            view_mode_manual: false,
            saved_at_ms: 0,
            original_modified_ms: None,
        }
    }
}

/// A snapshot read from disk.
#[derive(Debug, Clone)]
pub struct StoredSnapshot {
    pub file: PathBuf,
    pub snapshot: RecoverySnapshot,
    /// The original file's mtime differs from the snapshot time.
    pub disk_conflict: bool,
}

#[derive(Debug, Error)]
pub enum RecoveryError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error("recovery JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
}

impl RecoveryError {
    /// User-facing message in the current UI language.
    pub fn user_message(&self) -> String {
        match self {
            Self::File(error) => error.user_message(),
            Self::Json(_) => i18n::tr("The recovery file is invalid.").to_owned(),
        }
    }
}

/// Directory holding recovery snapshots.
pub fn recovery_dir() -> PathBuf {
    paths::recovery_dir()
}

/// Build the snapshot file name for a tab.
pub fn snapshot_file(tab_id: u64) -> PathBuf {
    recovery_dir().join(format!("{RECOVERY_PREFIX}{tab_id}.json"))
}

/// Write (or overwrite) one dirty tab's snapshot atomically.
pub fn save_for_tab(tab: &Tab) -> Result<(), RecoveryError> {
    save_for_tab_in(&recovery_dir(), tab)
}

/// Build one dirty tab's snapshot without touching the filesystem.
///
/// The UI builds this on its thread and hands serialization/writing to the
/// recovery worker; simple synchronous callers use [`save_for_tab_in`].
pub fn snapshot_for_tab(tab: &Tab) -> Option<RecoverySnapshot> {
    if !tab.controller().is_dirty() {
        return None;
    }
    let controller = tab.controller();
    Some(RecoverySnapshot {
        version: RECOVERY_VERSION,
        tab_id: tab.id().value(),
        path: controller
            .path()
            .map(paths::storage_path)
            .and_then(|path| path.to_str().map(str::to_owned)),
        text: controller.document().text().to_owned(),
        cursor: controller.cursor(),
        anchor: controller.anchor(),
        line_ending: match controller.document().line_ending() {
            LineEnding::Lf => "lf",
            LineEnding::Crlf => "crlf",
        }
        .to_owned(),
        has_bom: controller.document().has_bom(),
        mixed_line_endings: controller.document().mixed_line_endings(),
        view_mode: match controller.view_mode() {
            ViewMode::Wysiwyg => "wysiwyg",
            ViewMode::Source => "source",
        }
        .to_owned(),
        view_mode_manual: controller.view_mode_is_manual(),
        saved_at_ms: now_ms(),
        original_modified_ms: controller.path().and_then(file_service::file_modified_ms),
    })
}

/// Serialize and atomically write one already-built snapshot.
pub fn save_snapshot_in(
    directory: &Path,
    snapshot: &RecoverySnapshot,
) -> Result<(), RecoveryError> {
    let json = serde_json::to_string_pretty(snapshot)?;
    let file = directory.join(format!("{RECOVERY_PREFIX}{}.json", snapshot.tab_id));
    file_service::write_text_atomic(&file, &json)?;
    Ok(())
}

/// Testable variant with an explicit directory.
pub fn save_for_tab_in(directory: &Path, tab: &Tab) -> Result<(), RecoveryError> {
    let Some(snapshot) = snapshot_for_tab(tab) else {
        return Ok(());
    };
    save_snapshot_in(directory, &snapshot)
}

/// Snapshot every dirty tab and return individual failures (best effort).
pub fn save_dirty_tabs(manager: &TabManager) -> Vec<RecoveryError> {
    manager
        .tabs()
        .iter()
        .filter(|tab| tab.controller().is_dirty())
        .filter_map(|tab| save_for_tab(tab).err())
        .collect()
}

/// Delete the snapshot for a saved/closed tab. Missing files are ignored.
pub fn delete_for_tab(tab_id: u64) -> Result<(), RecoveryError> {
    delete_for_tab_in(&recovery_dir(), tab_id)
}

pub fn delete_for_tab_in(directory: &Path, tab_id: u64) -> Result<(), RecoveryError> {
    file_service::delete_file_if_exists(
        &directory.join(format!("{RECOVERY_PREFIX}{tab_id}.json")),
    )?;
    Ok(())
}

/// Delete a snapshot that the user chose to discard or after a restore.
pub fn delete_snapshot(snapshot: &StoredSnapshot) -> Result<(), RecoveryError> {
    file_service::delete_file_if_exists(&snapshot.file)?;
    Ok(())
}

/// Remove all ChainNote recovery files (successful window close). Other files
/// in the directory are never touched.
pub fn clear_all() -> Result<(), RecoveryError> {
    clear_all_in(&recovery_dir())
}

pub fn clear_all_in(directory: &Path) -> Result<(), RecoveryError> {
    for file in file_service::list_files(directory)? {
        if is_recovery_file(&file) {
            file_service::delete_file_if_exists(&file)?;
        }
    }
    Ok(())
}

/// Scan the recovery directory, prune snapshots older than seven days, and
/// return the remaining entries newest-first.
pub fn scan() -> Result<Vec<StoredSnapshot>, RecoveryError> {
    scan_in(&recovery_dir(), now_ms(), RECOVERY_MAX_AGE_MS)
}

/// Testable scan with explicit time and age limit.
pub fn scan_in(
    directory: &Path,
    now: u64,
    max_age_ms: u64,
) -> Result<Vec<StoredSnapshot>, RecoveryError> {
    let mut entries = Vec::new();
    for file in file_service::list_files(directory)? {
        if !is_recovery_file(&file) {
            continue;
        }
        let Some(text) = file_service::read_optional_text(&file)? else {
            continue;
        };
        let snapshot: RecoverySnapshot = match serde_json::from_str(&text) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                // A corrupt snapshot is not deleted automatically; the user
                // can inspect/remove it manually. It is also not offered.
                continue;
            }
        };
        if snapshot.version > RECOVERY_VERSION {
            continue;
        }
        let age = now.saturating_sub(snapshot.saved_at_ms);
        if snapshot.saved_at_ms > 0 && age > max_age_ms {
            file_service::delete_file_if_exists(&file)?;
            continue;
        }
        let disk_conflict = snapshot
            .path
            .as_deref()
            .map(Path::new)
            .filter(|path| path.is_file())
            .is_some_and(|path| {
                snapshot
                    .original_modified_ms
                    .is_some_and(|original| file_service::file_modified_ms(path) != Some(original))
            });
        entries.push(StoredSnapshot {
            file,
            snapshot,
            disk_conflict,
        });
    }
    entries.sort_by(|a, b| {
        b.snapshot
            .saved_at_ms
            .cmp(&a.snapshot.saved_at_ms)
            .then_with(|| a.file.cmp(&b.file))
    });
    Ok(entries)
}

/// Build a dirty document from a snapshot, preserving its save metadata.
pub fn document_from_snapshot(snapshot: &RecoverySnapshot) -> Document {
    Document::from_draft(
        snapshot.path.as_deref().map(PathBuf::from),
        snapshot.text.clone(),
        parse_line_ending(&snapshot.line_ending),
        snapshot.has_bom,
        snapshot.mixed_line_endings,
    )
}

/// View state to use when opening a restored draft.
pub fn view_from_snapshot(snapshot: &RecoverySnapshot) -> (ViewMode, bool, TabViewState) {
    let mode = match snapshot.view_mode.as_str() {
        "source" => ViewMode::Source,
        _ => ViewMode::Wysiwyg,
    };
    (mode, snapshot.view_mode_manual, TabViewState::default())
}

/// Restore a snapshot into a dirty tab and remove the snapshot file.
///
/// A draft whose original path now holds non-UTF-8 or binary content must not
/// bind to that path: it is recovered as an untitled dirty document so the
/// user can still save the text elsewhere without overwriting the locked file.
pub fn restore_into(
    manager: &mut TabManager,
    stored: &StoredSnapshot,
) -> Result<u64, RecoveryError> {
    let snapshot = &stored.snapshot;
    let locked_target = snapshot_target_is_locked(snapshot);
    let document = if locked_target {
        Document::from_draft(
            None,
            snapshot.text.clone(),
            parse_line_ending(&snapshot.line_ending),
            snapshot.has_bom,
            snapshot.mixed_line_endings,
        )
    } else {
        document_from_snapshot(snapshot)
    };
    let (mode, manual, view) = view_from_snapshot(snapshot);
    let tab_id = manager.restore_draft(
        document,
        snapshot.cursor,
        snapshot.anchor,
        mode,
        manual,
        view,
    );
    if locked_target {
        manager.active_mut().set_error(
            i18n::tr(
                "The original file is not UTF-8 and cannot be overwritten; the recovered draft was opened as an untitled document.",
            )
            .to_owned(),
        );
    }
    delete_snapshot(stored)?;
    Ok(tab_id.value())
}

fn snapshot_target_is_locked(snapshot: &RecoverySnapshot) -> bool {
    let Some(path) = snapshot.path.as_deref().map(Path::new) else {
        return false;
    };
    match file_service::read_with_stamp(path) {
        Ok((content, _)) => content.encoding.is_read_only(),
        Err(
            FileError::InvalidUtf8 { .. }
            | FileError::BinaryFile(_)
            | FileError::UnsupportedEncoding { .. }
            | FileError::EncodingErrors { .. },
        ) => true,
        Err(_) => false,
    }
}

fn parse_line_ending(value: &str) -> LineEnding {
    match value {
        "crlf" => LineEnding::Crlf,
        _ => LineEnding::Lf,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Format a snapshot timestamp as a short UTC string (no timezone database
/// dependency). Used by the recovery dialog.
pub fn format_saved_at(ms: u64) -> String {
    let total_seconds = ms / 1000;
    let days = (total_seconds / 86_400) as i64;
    let seconds_of_day = total_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = (month_prime + if month_prime < 10 { 3 } else { -9 }) as u32;
    year += i64::from(month <= 2);
    (year, month, day)
}

fn is_recovery_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    name.starts_with(RECOVERY_PREFIX) && name.ends_with(".json")
}
