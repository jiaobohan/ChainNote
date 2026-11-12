//! Slint bridge for the multi-document editor.
//!
//! This module is part of the binary crate, so it may use the generated
//! `AppWindow` type. The controller/tab state stays in the Slint-free library.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::{
    CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc,
    SharedString, Timer, VecModel,
};

use chainnote::app::editor_controller::{
    ActionDecision, EditorController, PendingAction, UnsavedChoice, UnsavedResolution, ViewMode,
};
use chainnote::app::folder_tree::{FolderActivation, FolderRow, FolderTree};
use chainnote::app::platform::{file_dialog, opener, paths, shortcut};
use chainnote::app::recovery;
use chainnote::app::session::{self, WindowBounds};
use chainnote::app::settings::{self, Settings, ThemeChoice};
use chainnote::app::tab_manager::{CloseScope, CloseStep, TabId, TabManager, TabViewState};
use chainnote::core::analysis::{self, OutlineItem};
use chainnote::core::wysiwyg::{BlockStyle, FontMetrics, InlineStyle};

use crate::{
    AppWindow, EditorFontMetrics, FolderEntry, OutlineEntry, RecoveryEntry, TabEntry, Theme,
};

mod wysiwyg;

/// Rewrap the Wysiwyg layout after the editor width settles.
const WYSIWYG_RESIZE_DEBOUNCE_MS: u64 = 100;
/// M7: outline and word statistics refresh after typing settles.
const DOCUMENT_META_DEBOUNCE_MS: u64 = 200;

#[derive(Clone)]
pub(crate) struct Shared {
    tabs: Rc<RefCell<TabManager>>,
    wysiwyg: Rc<RefCell<wysiwyg::WysiwygState>>,
    suppress: Rc<Cell<bool>>,
    load_generation: Rc<Cell<u64>>,
    edge_swap_scheduled: Rc<Cell<bool>>,
    rebalance_scheduled: Rc<Cell<bool>>,
    last_scroll_y: Rc<Cell<f32>>,
    outline: Rc<RefCell<Vec<OutlineItem>>>,
    outline_collapsed: Rc<RefCell<HashSet<usize>>>,
    outline_model: Rc<VecModel<OutlineEntry>>,
    folder: Rc<RefCell<FolderTree>>,
    /// Root of the last closed folder, used by the Reopen toolbar action.
    last_folder: Rc<RefCell<Option<PathBuf>>>,
    folder_model: Rc<VecModel<FolderEntry>>,
    /// Last active file key used to avoid rebuilding the folder model on every
    /// cursor-only status refresh.
    folder_active_key: Rc<RefCell<Option<PathBuf>>>,
    meta_generation: Rc<Cell<u64>>,
    meta_key: Rc<Cell<Option<(u64, u64)>>>,
    top_scroll_generation: Rc<Cell<u64>>,
    tab_model: Rc<VecModel<TabEntry>>,
    /// Last rendered tab title/dirty/active key. Avoids resetting the tab
    /// `VecModel` on every keystroke when nothing visible changed.
    tab_entries_key: Rc<RefCell<Vec<(String, bool, bool)>>>,
    recent_model: Rc<VecModel<SharedString>>,
    recovery_model: Rc<VecModel<RecoveryEntry>>,
    recovery_entries: Rc<RefCell<Vec<recovery::StoredSnapshot>>>,
    recovery_generation: Rc<Cell<u64>>,
    recovery_refresh_scheduled: Rc<Cell<bool>>,
    settings: Rc<RefCell<Settings>>,
    /// Measured advances (em ratios) of the configured editor font.
    font_metrics: Rc<Cell<FontMetrics>>,
    /// Whether the user dismissed the non-monospace font warning.
    font_warning_dismissed: Rc<Cell<bool>>,
    /// Last reported Wysiwyg editor viewport width.
    wysiwyg_viewport_width: Rc<Cell<f32>>,
    wysiwyg_resize_generation: Rc<Cell<u64>>,
    /// Cancels deferred scroll-anchor restores after rewrap.
    wysiwyg_scroll_generation: Rc<Cell<u64>>,
}

impl Shared {
    fn new(
        tabs: TabManager,
        settings: Settings,
        folder: FolderTree,
        last_folder: Option<PathBuf>,
    ) -> Self {
        Self {
            tabs: Rc::new(RefCell::new(tabs)),
            wysiwyg: Rc::new(RefCell::new(wysiwyg::WysiwygState::new())),
            suppress: Rc::new(Cell::new(false)),
            load_generation: Rc::new(Cell::new(0)),
            edge_swap_scheduled: Rc::new(Cell::new(false)),
            rebalance_scheduled: Rc::new(Cell::new(false)),
            last_scroll_y: Rc::new(Cell::new(0.0)),
            outline: Rc::new(RefCell::new(Vec::new())),
            outline_collapsed: Rc::new(RefCell::new(HashSet::new())),
            outline_model: Rc::new(VecModel::<OutlineEntry>::default()),
            folder: Rc::new(RefCell::new(folder)),
            last_folder: Rc::new(RefCell::new(last_folder)),
            folder_model: Rc::new(VecModel::<FolderEntry>::default()),
            folder_active_key: Rc::new(RefCell::new(None)),
            meta_generation: Rc::new(Cell::new(0)),
            meta_key: Rc::new(Cell::new(None)),
            top_scroll_generation: Rc::new(Cell::new(0)),
            tab_model: Rc::new(VecModel::<TabEntry>::default()),
            tab_entries_key: Rc::new(RefCell::new(Vec::new())),
            recent_model: Rc::new(VecModel::<SharedString>::default()),
            recovery_model: Rc::new(VecModel::<RecoveryEntry>::default()),
            recovery_entries: Rc::new(RefCell::new(Vec::new())),
            recovery_generation: Rc::new(Cell::new(0)),
            recovery_refresh_scheduled: Rc::new(Cell::new(false)),
            settings: Rc::new(RefCell::new(settings)),
            font_metrics: Rc::new(Cell::new(FontMetrics::default())),
            font_warning_dismissed: Rc::new(Cell::new(false)),
            wysiwyg_viewport_width: Rc::new(Cell::new(0.0)),
            wysiwyg_resize_generation: Rc::new(Cell::new(0)),
            wysiwyg_scroll_generation: Rc::new(Cell::new(0)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollTarget {
    Top,
    Bottom,
    Caret,
}

pub fn run(initial_paths: Vec<PathBuf>) -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let (profile, settings_warnings) = match settings::load() {
        Ok(Some(loaded)) => (loaded.settings, loaded.warnings),
        Ok(None) => (Settings::default(), Vec::new()),
        Err(error) => (Settings::default(), vec![error.user_message()]),
    };
    apply_settings_to_ui(&ui, &profile);

    // Session restore is user-controlled. Disabling it never deletes the
    // session file; the next close simply overwrites it.
    let loaded_session = if profile.session.restore {
        session::load()
    } else {
        Ok(None)
    };
    let (
        mut manager,
        window,
        session_warnings,
        workspace_folder,
        folder_sidebar_visible,
        last_workspace_folder,
    ) = if initial_paths.is_empty() {
        match loaded_session {
            Ok(Some(dto)) => {
                let restored = session::restore(&dto);
                let session::RestoredSession {
                    manager,
                    window,
                    warnings,
                    workspace_folder,
                    folder_sidebar_visible,
                    last_workspace_folder,
                } = restored;
                (
                    manager,
                    window,
                    warnings,
                    workspace_folder,
                    folder_sidebar_visible,
                    last_workspace_folder,
                )
            }
            Ok(None) => (TabManager::new(), None, Vec::new(), None, false, None),
            Err(error) => (
                TabManager::new(),
                None,
                vec![format!("无法读取上次会话，已从空文档启动：{error}")],
                None,
                false,
                None,
            ),
        }
    } else {
        let mut manager = TabManager::new();
        let mut last_folder = None;
        if let Ok(Some(dto)) = &loaded_session {
            manager.set_recent_files(session::recent_files_from(dto));
            last_folder = dto.last_workspace_folder.as_deref().map(PathBuf::from);
        }
        let report = manager.open_paths(&initial_paths);
        let mut warnings = report
            .failures
            .iter()
            .map(|(path, error)| format!("无法打开 {}：{error}", path.display()))
            .collect::<Vec<_>>();
        if report.opened.is_empty() && !initial_paths.is_empty() {
            warnings.push("命令行文件都不可用，已从空文档启动。".to_owned());
        }
        (manager, None, warnings, None, false, last_folder)
    };
    let mut warnings = settings_warnings;
    warnings.extend(session_warnings);

    let mut folder = FolderTree::default();
    let mut folder_restore_warning = None;
    if let Some(path) = workspace_folder
        && let Err(error) = folder.open(&path)
    {
        folder_restore_warning = Some(format!(
            "无法恢复文件夹侧边栏（{}）：{error}",
            path.display()
        ));
    }
    if let Some(path) = manager.active().path() {
        folder.reveal(path);
    }
    let last_folder = folder
        .root()
        .map(Path::to_path_buf)
        .or(last_workspace_folder);
    let folder_open = folder.is_open();
    warnings.extend(folder.take_warnings());
    if let Some(warning) = folder_restore_warning {
        warnings.push(warning);
    }
    manager.set_recent_limit(profile.recent.max);
    let missing_recent = manager.remove_missing_recent();
    if !missing_recent.is_empty() {
        warnings.push(format!(
            "已从最近文件移除 {} 个不存在的路径。",
            missing_recent.len()
        ));
    }
    let shared = Shared::new(manager, profile, folder, last_folder);
    if let Some(window) = window {
        apply_window_bounds(&ui, window);
    }

    ui.set_wysiwyg_rows(ModelRc::new(shared.wysiwyg.borrow().rows_model.clone()));
    ui.set_outline_items(ModelRc::new(shared.outline_model.clone()));
    ui.set_folder_items(ModelRc::new(shared.folder_model.clone()));
    ui.set_folder_sidebar_visible(folder_open && folder_sidebar_visible);
    ui.set_tab_items(ModelRc::new(shared.tab_model.clone()));
    ui.set_recent_files(ModelRc::new(shared.recent_model.clone()));
    ui.set_recovery_items(ModelRc::new(shared.recovery_model.clone()));

    install_callbacks(&ui, &shared);
    install_close_handler(&ui, &shared);

    // The font measurement is evaluated after the first layout pass. Apply it
    // once so the initial Wysiwyg geometry uses the measured advances (the
    // design fallbacks keep the UI usable until then).
    {
        let weak = ui.as_weak();
        let shared = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let measured = ui.get_measured_editor_metrics();
            apply_measured_metrics(&ui, &shared, measured);
            // The first layout pass reports the real editor width; rewrap the
            // initial single-line layout without re-parsing the document.
            // `rewrap` is a no-op when the metrics rebuild already used this
            // width, but it repairs the initial layout when the measurement
            // arrived before the width did.
            let width = ui.get_wysiwyg_viewport_width();
            if width.is_finite() && width > 1.0 {
                shared.wysiwyg_viewport_width.set(width);
            }
            if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
                wysiwyg::rewrap_current(&ui, &shared);
            }
        });
    }
    if let Ok(preview) = std::env::var("CHAINNOTE_WYSIWYG_PREEDIT") {
        ui.set_preedit_preview(preview.into());
    }

    if !warnings.is_empty() {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_error(warnings.join("；"));
    }
    refresh_tabs(&ui, &shared);
    refresh_recent(&ui, &shared);
    refresh_folder(&ui, &shared);
    load_active_tab(&ui, &shared);
    show_recovery_if_needed(&ui, &shared);

    ui.run()
}

fn install_callbacks(ui: &AppWindow, shared: &Shared) {
    ui.on_new_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                new_tab(&ui, &shared);
            }
        }
    });

    ui.on_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_action(&ui, &shared, PendingAction::Open);
            }
        }
    });

    ui.on_open_folder_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                choose_workspace_folder(&ui, &shared);
            }
        }
    });

    ui.on_reopen_folder_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                reopen_workspace_folder(&ui, &shared);
            }
        }
    });

    ui.on_folder_row_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                activate_folder_row(&ui, &shared, index);
            }
        }
    });

    ui.on_folder_refresh_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                refresh_workspace_folder(&ui, &shared);
            }
        }
    });

    ui.on_folder_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                close_workspace_folder(&ui, &shared);
            }
        }
    });

    ui.on_save_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_current(&ui, &shared);
            }
        }
    });

    ui.on_save_as_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_as_current(&ui, &shared);
            }
        }
    });

    ui.on_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_close_active_tab(&ui, &shared);
            }
        }
    });

    ui.on_tab_selected({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                select_tab(&ui, &shared, index);
            }
        }
    });

    ui.on_tabs_viewport_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            keep_active_tab_visible(&ui, shared.tabs.borrow().active_index());
        }
    });

    ui.on_tabs_wheel_scrolled({
        let weak = ui.as_weak();
        move |delta| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let Some(scroll_x) = tab_wheel_target(
                delta,
                ui.get_tabs_scroll_x(),
                ui.get_tabs_visible_width(),
                ui.get_tabs_content_width(),
            ) else {
                return;
            };
            ui.set_tabs_scroll_x(scroll_x);
        }
    });

    ui.on_tab_reorder({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |from, to| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else {
                return;
            };
            if shared.tabs.borrow_mut().move_tab(from, to) {
                refresh_tabs(&ui, &shared);
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_tab_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                request_close_tab_index(&ui, &shared, index);
            }
        }
    });

    ui.on_recent_selected({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                open_recent(&ui, &shared, index);
            }
        }
    });

    ui.on_recent_clear_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shared.tabs.borrow_mut().clear_recent();
                refresh_recent(&ui, &shared);
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_recovery_restore({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                restore_recovery(&ui, &shared, index);
            }
        }
    });

    ui.on_recovery_discard({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                discard_recovery(&ui, &shared, index);
            }
        }
    });

    ui.on_settings_open_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                open_settings(&ui, &shared);
            }
        }
    });

    ui.on_settings_apply_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                apply_settings_from_ui(&ui, &shared);
            }
        }
    });

    ui.on_settings_cancel_requested({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_settings_visible(false);
                ui.set_settings_error("".into());
                ui.invoke_focus_editor();
            }
        }
    });

    ui.on_settings_reset_requested({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                reset_settings_dialog(&ui);
            }
        }
    });

    ui.on_editor_metrics_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |measured| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            apply_measured_metrics(&ui, &shared, measured);
        }
    });

    ui.on_font_warning_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            shared.font_warning_dismissed.set(true);
            ui.set_font_warning_visible(false);
            ui.invoke_focus_editor();
        }
    });

    ui.on_undo_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                undo(&ui, &shared);
            }
        }
    });

    ui.on_redo_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                redo(&ui, &shared);
            }
        }
    });

    ui.on_find_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |replace_mode| {
            if let Some(ui) = weak.upgrade() {
                open_search(&ui, &shared, replace_mode);
            }
        }
    });

    ui.on_search_query_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_text| {
            if let Some(ui) = weak.upgrade() {
                apply_search_query(&ui, &shared);
            }
        }
    });

    ui.on_search_options_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |_case_sensitive, _whole_word| {
            if let Some(ui) = weak.upgrade() {
                apply_search_query(&ui, &shared);
                ui.invoke_focus_search_input();
            }
        }
    });

    ui.on_search_next_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |backwards| {
            if let Some(ui) = weak.upgrade() {
                step_search(&ui, &shared, backwards);
                ui.invoke_focus_search_input();
            }
        }
    });

    ui.on_search_close_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                close_search(&ui, &shared);
            }
        }
    });

    ui.on_replace_current_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                replace_current(&ui, &shared);
            }
        }
    });

    ui.on_replace_all_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                replace_all(&ui, &shared);
            }
        }
    });

    ui.on_link_open_confirmed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_link_visible(false);
            let url = shared.tabs.borrow_mut().take_pending_link();
            if let Some(url) = url
                && let Err(error) = opener::open_external(&url)
            {
                shared.tabs.borrow_mut().set_error(error.to_string());
            }
            ui.invoke_focus_editor();
            refresh_ui_status(&ui, &shared);
        }
    });

    ui.on_wysiwyg_resized({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |width| {
            let Some(_ui) = weak.upgrade() else {
                return;
            };
            let width = width.max(0.0);
            if !width.is_finite() || width <= 1.0 {
                return;
            }
            let previous = shared.wysiwyg_viewport_width.replace(width);
            if shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
                return;
            }
            if !shared.settings.borrow().editor.word_wrap {
                return;
            }
            if (previous - width).abs() < 0.5 {
                return;
            }
            let generation = shared.wysiwyg_resize_generation.get().wrapping_add(1);
            shared.wysiwyg_resize_generation.set(generation);
            let weak = weak.clone();
            let shared = shared.clone();
            Timer::single_shot(
                Duration::from_millis(WYSIWYG_RESIZE_DEBOUNCE_MS),
                move || {
                    if shared.wysiwyg_resize_generation.get() != generation {
                        return;
                    }
                    let Some(ui) = weak.upgrade() else {
                        return;
                    };
                    if shared.tabs.borrow().view_mode() != ViewMode::Wysiwyg {
                        return;
                    }
                    let width = shared.wysiwyg_viewport_width.get();
                    wysiwyg::rewrap(&ui, &shared, Some(width));
                },
            );
        }
    });

    ui.on_link_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            shared.tabs.borrow_mut().cancel_pending_link();
            ui.set_link_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(&ui, &shared);
        }
    });

    ui.on_search_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            search_key(&ui, &shared, text.as_str(), control, shift)
        }
    });

    ui.on_replace_key_pressed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            replace_key(&ui, &shared, text.as_str(), control, shift)
        }
    });

    ui.on_error_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                shared.tabs.borrow_mut().dismiss_error();
                ui.invoke_focus_editor();
                refresh_ui_status(&ui, &shared);
            }
        }
    });

    ui.on_notice_dismissed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_notice_suppressed(true);
                ui.invoke_focus_editor();
                refresh_ui_status(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_save({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_save(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_discard({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_discard(&ui, &shared);
            }
        }
    });

    ui.on_unsaved_cancel({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                resolve_cancel(&ui, &shared);
            }
        }
    });

    ui.on_shortcut({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            if text == "\u{9}" && control {
                switch_tab(&ui, &shared, shift);
                return true;
            }
            if shared.tabs.borrow().is_closing() {
                return true;
            }
            if text == "\u{9}" && !control {
                apply_indent(&ui, &shared, shift);
                return true;
            }
            if shortcut::is_primary(control) {
                let lowered = text.to_lowercase();
                if let Some(style) = block_shortcut(&lowered, shift) {
                    apply_block_style(&ui, &shared, style);
                    return true;
                }
                match lowered.as_str() {
                    "," if !shift => {
                        open_settings(&ui, &shared);
                        true
                    }
                    "n" if !shift => {
                        new_tab(&ui, &shared);
                        true
                    }
                    "o" if shift => {
                        toggle_outline(&ui);
                        true
                    }
                    "o" => {
                        request_action(&ui, &shared, PendingAction::Open);
                        true
                    }
                    "k" if shift => {
                        choose_workspace_folder(&ui, &shared);
                        true
                    }
                    "b" if shift => {
                        toggle_folder_sidebar(&ui, &shared);
                        true
                    }
                    "s" if shift => {
                        save_as_current(&ui, &shared);
                        true
                    }
                    "s" => {
                        save_current(&ui, &shared);
                        true
                    }
                    "w" if !shift => {
                        request_close_active_tab(&ui, &shared);
                        true
                    }
                    "q" if !shift => {
                        request_window_close(&ui, &shared);
                        true
                    }
                    "e" if shift => {
                        toggle_mode(&ui, &shared);
                        true
                    }
                    "e" => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Code);
                        true
                    }
                    "`" if !shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Code);
                        true
                    }
                    "b" if !shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Bold);
                        true
                    }
                    "i" if !shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Italic);
                        true
                    }
                    "x" if shift => {
                        wysiwyg::toggle_format(&ui, &shared, InlineStyle::Strikethrough);
                        true
                    }
                    "k" if !shift => {
                        wysiwyg::prepare_link_edit(&ui, &shared);
                        true
                    }
                    "z" if shift => {
                        redo(&ui, &shared);
                        true
                    }
                    "z" => {
                        undo(&ui, &shared);
                        true
                    }
                    "y" => {
                        redo(&ui, &shared);
                        true
                    }
                    "f" if !shift => {
                        open_search(&ui, &shared, false);
                        true
                    }
                    "h" if !shift => {
                        open_search(&ui, &shared, true);
                        true
                    }
                    _ => false,
                }
            } else if text.as_str() == "\u{F706}" {
                if ui.get_search_visible() {
                    step_search(&ui, &shared, shift);
                    true
                } else {
                    false
                }
            } else {
                close_search_on_escape(&ui, &shared, text.as_str())
            }
        }
    });

    ui.on_mode_toggled({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                toggle_mode(&ui, &shared);
            }
        }
    });

    ui.on_format_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |style| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            use chainnote::core::wysiwyg::InlineStyle;
            let style = match style.as_str() {
                "bold" => InlineStyle::Bold,
                "italic" => InlineStyle::Italic,
                "strike" => InlineStyle::Strikethrough,
                "code" => InlineStyle::Code,
                _ => return,
            };
            wysiwyg::toggle_format(&ui, &shared, style);
        }
    });

    ui.on_outline_item_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |index| {
            if let Some(ui) = weak.upgrade() {
                jump_to_outline(&ui, &shared, index);
            }
        }
    });

    ui.on_outline_toggle_child({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |source_index| {
            if let Some(ui) = weak.upgrade() {
                toggle_outline_item(&ui, &shared, source_index);
            }
        }
    });

    ui.on_block_format_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |style| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let style = match style.as_str() {
                "ul" => BlockStyle::UnorderedList,
                "ol" => BlockStyle::OrderedList,
                "task" => BlockStyle::TaskList,
                "quote" => BlockStyle::Quote,
                "fence" => BlockStyle::CodeFence,
                "h1" => BlockStyle::Heading(1),
                "h2" => BlockStyle::Heading(2),
                "h3" => BlockStyle::Heading(3),
                "h4" => BlockStyle::Heading(4),
                "h5" => BlockStyle::Heading(5),
                "h6" => BlockStyle::Heading(6),
                "indent" => {
                    apply_indent(&ui, &shared, false);
                    return;
                }
                "outdent" => {
                    apply_indent(&ui, &shared, true);
                    return;
                }
                _ => return,
            };
            apply_block_style(&ui, &shared, style);
        }
    });

    ui.on_link_edit_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::prepare_link_edit(&ui, &shared);
            }
        }
    });

    ui.on_link_edit_confirm({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::confirm_link_edit(&ui, &shared);
            }
        }
    });

    ui.on_link_edit_cancel({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::cancel_link_edit(&ui);
            }
        }
    });

    ui.on_row_pointer({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y, shift, control| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_pointer(&ui, &shared, row, x, y, shift, control);
            }
        }
    });

    ui.on_task_toggle_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::toggle_task_at_visual(&ui, &shared, row);
            }
        }
    });

    ui.on_row_drag({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_drag(&ui, &shared, row, x, y);
            }
        }
    });

    ui.on_row_hover({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_hover(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_hover_exit({
        let weak = ui.as_weak();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_hover_exit(&ui, row);
            }
        }
    });

    ui.on_row_release({
        let shared = shared.clone();
        move || wysiwyg::handle_row_release(&shared)
    });

    ui.on_row_double_clicked({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_double_click(&ui, &shared, row, x);
            }
        }
    });

    ui.on_row_context_menu_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row, x, window_x, window_y| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::handle_row_context_menu(&ui, &shared, row, x, window_x, window_y);
            }
        }
    });

    ui.on_copy_markdown_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_markdown_from_menu(&ui, &shared);
            }
        }
    });

    ui.on_copy_plain_text_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::copy_plain_text(&ui, &shared);
            }
        }
    });

    ui.on_table_add_row_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::add_table_row(&ui, &shared, row);
            }
        }
    });

    ui.on_table_add_column_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |row| {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::add_table_column(&ui, &shared, row);
            }
        }
    });

    ui.on_table_delete_row_at_cursor_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_row_at_cursor(&ui, &shared);
            }
        }
    });

    ui.on_table_delete_column_at_cursor_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                wysiwyg::delete_table_column_at_cursor(&ui, &shared);
            }
        }
    });

    ui.on_editor_key({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text, control, shift, alt| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            if shared.tabs.borrow().is_closing() {
                return true;
            }
            wysiwyg::handle_key(&ui, &shared, text.as_str(), control, shift, alt)
        }
    });

    ui.on_hidden_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() {
                return;
            }
            wysiwyg::handle_hidden_edited(&ui, &shared, text.as_str());
        }
    });

    ui.on_hidden_preedit_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() {
                return;
            }
            wysiwyg::handle_hidden_preedit(&ui, &shared, text.as_str());
        }
    });

    ui.on_edited({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |text| {
            if shared.suppress.get() {
                return;
            }
            if shared.tabs.borrow().view_mode() != ViewMode::Source {
                return;
            }
            let text = text.to_string();
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().is_closing() || ui.get_unsaved_visible() {
                return;
            }
            let (cursor, anchor) = (
                ui.get_editor_cursor().max(0) as usize,
                ui.get_editor_anchor().max(0) as usize,
            );
            let (changed, oversized, needs_reload) = {
                let mut controller = shared.tabs.borrow_mut();
                let changed = controller.on_text_edited_with_cursor(text.clone(), cursor, anchor);
                let oversized =
                    changed && controller.window_line_count() > controller.window_capacity();
                // `on_text_edited` normalizes CRLF/CR to LF; if the UI text
                // still contains carriage returns, reload so offsets and the
                // displayed text stay in sync even when the normalized text is
                // otherwise unchanged.
                let needs_reload = controller.window_text() != text;
                (changed, oversized, needs_reload)
            };
            if !changed {
                if needs_reload {
                    load_window(&ui, &shared, ScrollTarget::Caret);
                }
                return;
            }
            if oversized {
                refresh_ui_status(&ui, &shared);
                schedule_rebalance(&ui, &shared);
            } else if needs_reload {
                load_window(&ui, &shared, ScrollTarget::Caret);
            } else {
                refresh_ui_status(&ui, &shared);
                schedule_edge_swap(&ui, &shared);
            }
            schedule_document_meta(&ui, &shared);
            schedule_recovery(&ui, &shared);
        }
    });

    ui.on_cursor_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            if shared.suppress.get()
                || shared.tabs.borrow().pending_action().is_some()
                || shared.tabs.borrow().view_mode() != ViewMode::Source
            {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let cursor = ui.get_editor_cursor().max(0) as usize;
            let anchor = ui.get_editor_anchor().max(0) as usize;
            shared
                .tabs
                .borrow_mut()
                .update_cursor_from_window(cursor, anchor);
            refresh_ui_status(&ui, &shared);
            refresh_outline_active(&ui, &shared);
            if shared.tabs.borrow().window_line_count() > shared.tabs.borrow().window_capacity() {
                schedule_rebalance(&ui, &shared);
            } else {
                schedule_edge_swap(&ui, &shared);
            }
        }
    });

    ui.on_scroll_changed({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move |scroll_y, content_height, visible_height| {
            let previous = shared.last_scroll_y.replace(scroll_y);
            if shared.suppress.get() || shared.tabs.borrow().view_mode() != ViewMode::Source {
                return;
            }
            if content_height <= visible_height + 0.5 {
                return;
            }

            // `ScrollView.content-y` is zero at the top and becomes more
            // negative when scrolling down. Keep that direction explicit:
            // down = decreasing content-y; up = increasing content-y.
            let at_top = scroll_y >= -0.5;
            let at_bottom = scroll_y <= visible_height - content_height + 0.5;
            let target = {
                let mut controller = shared.tabs.borrow_mut();
                if !controller.selection().is_empty() {
                    None
                } else if scroll_y > previous + 0.01 && at_top && controller.can_previous_window() {
                    controller.previous_window().then_some(ScrollTarget::Bottom)
                } else if scroll_y < previous - 0.01 && at_bottom && controller.can_next_window() {
                    controller.next_window().then_some(ScrollTarget::Top)
                } else {
                    None
                }
            };

            if let Some(target) = target
                && let Some(ui) = weak.upgrade()
            {
                load_window(&ui, &shared, target);
                shared.last_scroll_y.set(match target {
                    ScrollTarget::Top | ScrollTarget::Caret => 0.0,
                    ScrollTarget::Bottom => f32::NEG_INFINITY,
                });
            }
        }
    });

    ui.on_previous_window_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().view_mode() != ViewMode::Source {
                return;
            }
            if shared.tabs.borrow_mut().previous_window() {
                load_window(&ui, &shared, ScrollTarget::Bottom);
                shared.last_scroll_y.set(f32::NEG_INFINITY);
            }
        }
    });

    ui.on_next_window_requested({
        let weak = ui.as_weak();
        let shared = shared.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().view_mode() != ViewMode::Source {
                return;
            }
            if shared.tabs.borrow_mut().next_window() {
                load_window(&ui, &shared, ScrollTarget::Top);
                shared.last_scroll_y.set(0.0);
            }
        }
    });

    ui.invoke_scroll_top();
    refresh_ui_status(ui, shared);
}

fn install_close_handler(ui: &AppWindow, shared: &Shared) {
    let weak = ui.as_weak();
    let shared = shared.clone();
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else {
            return CloseRequestResponse::KeepWindowShown;
        };
        if request_window_close(&ui, &shared) {
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
}

fn request_window_close(ui: &AppWindow, shared: &Shared) -> bool {
    if shared.tabs.borrow().is_closing() {
        return false;
    }
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close(CloseScope::Window);
    handle_close_step(ui, shared, step)
}

fn request_close_active_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let id = shared.tabs.borrow().active_id();
    request_close_tab_id(ui, shared, id);
}

fn request_close_tab_id(ui: &AppWindow, shared: &Shared, id: TabId) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let step = shared.tabs.borrow_mut().begin_close(CloseScope::Tab(id));
    handle_close_step(ui, shared, step);
}

/// Apply a close-flow step. Returns `true` only when the window should hide.
fn handle_close_step(ui: &AppWindow, shared: &Shared, step: CloseStep) -> bool {
    cleanup_clean_tab_snapshots(shared);
    match step {
        CloseStep::Prompt(_) => {
            load_active_tab_keep_layout(ui, shared);
            show_unsaved(ui, shared, PendingAction::Close);
            false
        }
        CloseStep::NeedsSaveAs(_) => {
            let Some(path) = choose_save_path(ui, shared) else {
                let step = shared.tabs.borrow_mut().close_cancel();
                return handle_close_step(ui, shared, step);
            };
            let step = shared.tabs.borrow_mut().close_save_as(&path);
            handle_close_step(ui, shared, step)
        }
        CloseStep::Done(scope) => {
            ui.set_unsaved_visible(false);
            match scope {
                CloseScope::Tab(id) => {
                    let _ = recovery::delete_for_tab(id.value());
                    load_active_tab_keep_layout(ui, shared);
                    refresh_ui_status(ui, shared);
                    ui.invoke_focus_editor();
                    false
                }
                CloseScope::Window => {
                    save_session(ui, shared);
                    let _ = recovery::clear_all();
                    shared.recovery_entries.borrow_mut().clear();
                    refresh_recovery(ui, shared);
                    ui.set_recovery_visible(false);
                    let _ = ui.hide();
                    true
                }
            }
        }
        CloseStep::SaveFailed | CloseStep::Conflict(_) | CloseStep::Cancelled => {
            ui.set_unsaved_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
            false
        }
        CloseStep::Busy => false,
    }
}

fn cleanup_clean_tab_snapshots(shared: &Shared) {
    let clean_ids: Vec<u64> = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .filter(|tab| !tab.controller().is_dirty())
        .map(|tab| tab.id().value())
        .collect();
    for id in clean_ids {
        let _ = recovery::delete_for_tab(id);
    }
}

/// Apply a measurement reported by the hidden Slint `Text` probes.
///
/// Returns true when the advances changed and the Wysiwyg layout was rebuilt.
/// Measurements that are still zero/unsettled are ignored so the design
/// fallbacks stay in place until Slint has laid out the probe texts.
fn apply_measured_metrics(ui: &AppWindow, shared: &Shared, measured: EditorFontMetrics) -> bool {
    if !measured.size.is_finite()
        || measured.size <= 1.0
        || !measured.advance.is_finite()
        || measured.advance <= 1.0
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
            measured.emoji,
            measured.zwj,
            measured.flag,
            measured.vs16,
        ],
    );
    metrics.ascent = measured.ascent / measured.size;
    metrics.x_height = measured.x_height / measured.size;
    metrics.cap_height = measured.cap_height / measured.size;
    let metrics = metrics.sanitized();
    // Opt-in probe used by the W2 GUI font-metric evidence script.
    if std::env::var_os("CHAINNOTE_FONT_TRACE").is_some() {
        eprintln!(
            "font_metrics size={:.3} ascent={:.3} x_height={:.3} cap_height={:.3} advance={:.3} space={:.3} narrow={:.3} wide={:.3} emoji={:.3} zwj={:.3} flag={:.3} vs16={:.3} -> {:?}",
            measured.size,
            measured.ascent,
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
    refresh_font_warning(ui, shared, &metrics);
    if metrics.differs(&previous) && shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        wysiwyg::rebuild(ui, shared);
        true
    } else {
        false
    }
}

/// Show or hide the dismissible non-monospace font warning.
fn refresh_font_warning(ui: &AppWindow, shared: &Shared, metrics: &FontMetrics) {
    let monospace = metrics.looks_monospace();
    if monospace || shared.font_warning_dismissed.get() {
        ui.set_font_warning_visible(false);
        if monospace {
            ui.set_font_warning("".into());
        }
        return;
    }
    ui.set_font_warning(
        "当前字体不是等宽字体，Wysiwyg 光标/选区可能错位；建议改用 Cascadia Mono 或 Consolas。"
            .into(),
    );
    ui.set_font_warning_visible(true);
}

/// Push the persisted profile into the Slint theme global.
fn apply_settings_to_ui(ui: &AppWindow, settings: &Settings) {
    let theme = ui.global::<Theme>();
    theme.set_mode(settings.theme.as_slint_mode());
    theme.set_configured_font_family(settings.editor.font_family.as_str().into());
    theme.set_configured_font_size(settings.editor.font_size);
    theme.set_word_wrap(settings.editor.word_wrap);
    theme.set_center_layout(settings.editor.center_layout);
}

pub(crate) fn open_settings(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let settings = shared.settings.borrow().clone();
    ui.set_settings_theme_mode(settings.theme.as_slint_mode());
    ui.set_settings_editor_font(settings.editor.font_family.as_str().into());
    ui.set_settings_editor_size(format_font_size(settings.editor.font_size).into());
    ui.set_settings_word_wrap(settings.editor.word_wrap);
    ui.set_settings_center_layout(settings.editor.center_layout);
    ui.set_settings_session_restore(settings.session.restore);
    ui.set_settings_recovery_enabled(settings.recovery.enabled);
    ui.set_settings_error("".into());
    ui.set_settings_visible(true);
    ui.invoke_focus_settings();
}

fn reset_settings_dialog(ui: &AppWindow) {
    let defaults = Settings::default();
    ui.set_settings_theme_mode(defaults.theme.as_slint_mode());
    ui.set_settings_editor_font(defaults.editor.font_family.as_str().into());
    ui.set_settings_editor_size(format_font_size(defaults.editor.font_size).into());
    ui.set_settings_word_wrap(defaults.editor.word_wrap);
    ui.set_settings_center_layout(defaults.editor.center_layout);
    ui.set_settings_session_restore(defaults.session.restore);
    ui.set_settings_recovery_enabled(defaults.recovery.enabled);
    ui.set_settings_error("".into());
}

fn apply_settings_from_ui(ui: &AppWindow, shared: &Shared) {
    let raw_size = ui.get_settings_editor_size();
    let Ok(font_size) = raw_size.as_str().trim().parse::<f32>() else {
        ui.set_settings_error(
            format!(
                "字号必须是 {:.0}–{:.0} 的数字",
                settings::MIN_FONT_SIZE,
                settings::MAX_FONT_SIZE
            )
            .into(),
        );
        return;
    };
    if !font_size.is_finite()
        || !(settings::MIN_FONT_SIZE..=settings::MAX_FONT_SIZE).contains(&font_size)
    {
        ui.set_settings_error(
            format!(
                "字号必须在 {:.0}–{:.0} 之间",
                settings::MIN_FONT_SIZE,
                settings::MAX_FONT_SIZE
            )
            .into(),
        );
        return;
    }

    let current = shared.settings.borrow().clone();
    let settings = Settings {
        theme: match ui.get_settings_theme_mode() {
            0 => ThemeChoice::Light,
            1 => ThemeChoice::Dark,
            _ => ThemeChoice::System,
        },
        editor: chainnote::app::settings::EditorSettings {
            font_family: ui.get_settings_editor_font().to_string(),
            font_size,
            word_wrap: ui.get_settings_word_wrap(),
            center_layout: ui.get_settings_center_layout(),
        },
        session: chainnote::app::settings::SessionSettings {
            restore: ui.get_settings_session_restore(),
        },
        recovery: chainnote::app::settings::RecoverySettings {
            enabled: ui.get_settings_recovery_enabled(),
            interval_secs: current.recovery.interval_secs,
        },
        recent: current.recent,
    };
    apply_settings(ui, shared, settings, true);
    ui.set_settings_visible(false);
    ui.set_settings_error("".into());
    ui.invoke_focus_editor();
}

/// Apply a settings value at runtime and optionally persist it.
///
/// Invalid values are sanitized first. A failed write is shown in the error
/// strip but never blocks editing or reverts the in-memory profile.
fn apply_settings(ui: &AppWindow, shared: &Shared, settings: Settings, persist: bool) {
    let previous = shared.settings.borrow().clone();
    let (settings, warnings) = settings.sanitized();
    let family_changed = previous.editor.font_family != settings.editor.font_family;
    let font_changed =
        family_changed || (previous.editor.font_size - settings.editor.font_size).abs() > 0.001;
    let wrap_changed = previous.editor.word_wrap != settings.editor.word_wrap;
    let recent_changed = previous.recent.max != settings.recent.max;

    let recovery_changed = previous.recovery != settings.recovery;

    apply_settings_to_ui(ui, &settings);
    *shared.settings.borrow_mut() = settings.clone();
    shared
        .tabs
        .borrow_mut()
        .set_recent_limit(settings.recent.max);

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
            ui.set_font_warning_visible(false);
        }
        // Rebuild with the previous measured metrics so a size/theme change is
        // immediate. The hidden probes then report the new font's advances and
        // trigger one more rebuild (even when only the family changed).
        if !ui.get_source_mode() {
            wysiwyg::rebuild(ui, shared);
        }
    } else if wrap_changed && !ui.get_source_mode() {
        // Width is unchanged; only the visual-line model needs recomputing.
        wysiwyg::rewrap_current(ui, shared);
    }
    if recent_changed {
        refresh_recent(ui, shared);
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

fn format_font_size(value: f32) -> String {
    if (value - value.round()).abs() < 0.01 {
        format!("{:.0}", value)
    } else {
        format!("{value:.1}")
    }
}

fn save_session(ui: &AppWindow, shared: &Shared) {
    capture_view(ui, shared);
    let bounds = current_window_bounds(ui);
    let workspace_folder = shared.folder.borrow().root().map(Path::to_path_buf);
    let mut dto = session::to_dto_with_workspace(
        &shared.tabs.borrow(),
        bounds,
        workspace_folder.as_deref(),
        ui.get_folder_sidebar_visible(),
    );
    dto.last_workspace_folder = shared
        .last_folder
        .borrow()
        .as_deref()
        .and_then(session::storage_string);
    let _ = session::save(&dto);
}

fn current_window_bounds(ui: &AppWindow) -> WindowBounds {
    let scale = ui.window().scale_factor().max(0.5);
    let size = ui.window().size();
    let position = ui.window().position();
    WindowBounds {
        width: size.width as f32 / scale,
        height: size.height as f32 / scale,
        x: Some((position.x as f32 / scale).round() as i32),
        y: Some((position.y as f32 / scale).round() as i32),
    }
    .sanitized()
}

fn apply_window_bounds(ui: &AppWindow, bounds: WindowBounds) {
    let bounds = bounds.sanitized();
    ui.window()
        .set_size(LogicalSize::new(bounds.width, bounds.height));
    if let (Some(x), Some(y)) = (bounds.x, bounds.y) {
        ui.window()
            .set_position(LogicalPosition::new(x as f32, y as f32));
    }
}

fn capture_view(ui: &AppWindow, shared: &Shared) {
    let view = TabViewState {
        editor_scroll: normalize_scroll(ui.get_source_scroll_y()),
        wysiwyg_scroll: normalize_scroll(ui.get_wysiwyg_scroll_y()),
        outline_visible: ui.get_outline_visible(),
    };
    shared.tabs.borrow_mut().update_active_view(view);
}

fn normalize_scroll(value: f32) -> f32 {
    if value.is_finite() {
        value.min(0.0)
    } else {
        0.0
    }
}

/// Reload the active tab without letting its per-tab layout snapshot change
/// the window-level sidebar controls. Folder and outline visibility are
/// toggles owned by the shell; switching, opening or closing a tab must keep
/// their rail buttons in the same state.
fn load_active_tab_keep_layout(ui: &AppWindow, shared: &Shared) {
    let outline_visible = ui.get_outline_visible();
    let folder_sidebar_visible = ui.get_folder_sidebar_visible();
    load_active_tab(ui, shared);
    ui.set_outline_visible(outline_visible);
    ui.set_folder_sidebar_visible(folder_sidebar_visible);
}

fn new_tab(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    shared.tabs.borrow_mut().new_tab();
    reset_search_ui(ui, shared);
    ui.set_notice_suppressed(false);
    load_active_tab_keep_layout(ui, shared);
    refresh_recent(ui, shared);
    ui.invoke_focus_editor();
}

fn select_tab(ui: &AppWindow, shared: &Shared, index: i32) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    if index == shared.tabs.borrow().active_index() {
        return;
    }
    capture_view(ui, shared);
    if !shared.tabs.borrow_mut().activate(index) {
        return;
    }
    reset_search_ui(ui, shared);
    ui.set_notice_suppressed(false);
    load_active_tab_keep_layout(ui, shared);
    ui.invoke_focus_editor();
}

fn switch_tab(ui: &AppWindow, shared: &Shared, backwards: bool) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    capture_view(ui, shared);
    let changed = if backwards {
        shared.tabs.borrow_mut().previous_tab()
    } else {
        shared.tabs.borrow_mut().next_tab()
    };
    if changed {
        reset_search_ui(ui, shared);
        ui.set_notice_suppressed(false);
        load_active_tab_keep_layout(ui, shared);
        ui.invoke_focus_editor();
    }
}

fn load_active_tab(ui: &AppWindow, shared: &Shared) {
    reset_search_ui(ui, shared);
    // Per-table scroll offsets belong to the previous document.
    wysiwyg::reset_table_scroll_offsets(ui);
    shared.meta_key.set(None);
    shared.outline_collapsed.borrow_mut().clear();
    let (mode, view) = {
        let tabs = shared.tabs.borrow();
        (tabs.active().view_mode(), tabs.active_view())
    };
    ui.set_source_mode(mode == ViewMode::Source);
    ui.set_outline_visible(view.outline_visible);
    refresh_folder_active(shared);
    load_window(ui, shared, ScrollTarget::Top);
    let weak = ui.as_weak();
    let source_scroll = view.editor_scroll;
    let wysiwyg_scroll = view.wysiwyg_scroll;
    Timer::single_shot(Duration::from_millis(0), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.set_source_scroll_y(source_scroll);
        ui.set_wysiwyg_scroll_y(wysiwyg_scroll);
    });
    refresh_tabs(ui, shared);
    refresh_ui_status(ui, shared);
}

fn open_recent(ui: &AppWindow, shared: &Shared, index: i32) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let Some(path) = shared
        .tabs
        .borrow()
        .recent_path(index)
        .map(Path::to_path_buf)
    else {
        return;
    };
    capture_view(ui, shared);
    if !path.is_file() {
        shared.tabs.borrow_mut().remove_recent(&path);
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_error(format!("最近文件不存在：{}", path.display()));
        refresh_recent(ui, shared);
        refresh_ui_status(ui, shared);
        return;
    }
    match shared.tabs.borrow_mut().open_in_new_tab(&path) {
        Ok(_) => {
            reset_search_ui(ui, shared);
            ui.set_notice_suppressed(false);
            load_active_tab_keep_layout(ui, shared);
            refresh_recent(ui, shared);
            ui.invoke_focus_editor();
        }
        Err(_) => {
            refresh_recent(ui, shared);
            refresh_ui_status(ui, shared);
        }
    }
}

pub(crate) fn request_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let decision = shared.tabs.borrow_mut().request_action(action);
    match decision {
        ActionDecision::Proceed => perform_action(ui, shared, action),
        ActionDecision::NeedsDecision => show_unsaved(ui, shared, action),
    }
}

fn perform_action(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    match action {
        PendingAction::New => new_tab(ui, shared),
        PendingAction::Open => {
            let window_handle = ui.window().window_handle();
            match file_dialog::open_file(Some(&window_handle)) {
                Ok(Some(path)) => open_path(ui, shared, &path),
                Ok(None) => ui.invoke_focus_editor(),
                Err(error) => {
                    shared.tabs.borrow_mut().set_error(error.to_string());
                    ui.invoke_focus_editor();
                    refresh_ui_status(ui, shared);
                }
            }
        }
        PendingAction::Close => {
            let id = shared.tabs.borrow().active_id();
            request_close_tab_id(ui, shared, id);
        }
        PendingAction::Quit => {
            let _ = request_window_close(ui, shared);
        }
    }
}

fn open_path(ui: &AppWindow, shared: &Shared, path: &Path) {
    capture_view(ui, shared);
    let result = shared.tabs.borrow_mut().open_in_active(path);
    match result {
        Ok(_) => {
            reset_search_ui(ui, shared);
            ui.set_notice_suppressed(false);
            load_active_tab_keep_layout(ui, shared);
            refresh_recent(ui, shared);
            ui.invoke_focus_editor();
        }
        Err(_) => {
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
        }
    }
}

pub(crate) fn save_current(ui: &AppWindow, shared: &Shared) {
    let has_path = shared.tabs.borrow().path().is_some();
    if !has_path {
        save_as_current(ui, shared);
        return;
    }
    let id = shared.tabs.borrow().active_id();
    let result = shared.tabs.borrow_mut().save_active();
    if result.is_ok() {
        let _ = recovery::delete_for_tab(id.value());
    }
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
    refresh_recent(ui, shared);
}

pub(crate) fn save_as_current(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let id = shared.tabs.borrow().active_id();
    let Some(path) = choose_save_path(ui, shared) else {
        ui.invoke_focus_editor();
        return;
    };
    let result = shared.tabs.borrow_mut().save_active_as(&path);
    if result.is_ok() {
        let _ = recovery::delete_for_tab(id.value());
    }
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
    refresh_folder_active(shared);
    refresh_recent(ui, shared);
    if result.is_err() {
        return;
    }
    // Save As changes the document path, so relative image destinations may
    // resolve against a new directory. Rebuild rows before any pending action
    // so the Wysiwyg pane does not keep the previous document's thumbnails.
    let wysiwyg_active = shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg;
    if wysiwyg_active {
        wysiwyg::rebuild(ui, shared);
    }
    if let Some(action) = shared.tabs.borrow_mut().take_pending_action() {
        ui.set_unsaved_visible(false);
        perform_action(ui, shared, action);
    }
}

fn choose_save_path(ui: &AppWindow, shared: &Shared) -> Option<PathBuf> {
    let default_name = shared.tabs.borrow().save_default_name();
    let window_handle = ui.window().window_handle();
    match file_dialog::save_file(&default_name, Some(&window_handle)) {
        Ok(path) => path,
        Err(error) => {
            shared.tabs.borrow_mut().set_error(error.to_string());
            refresh_ui_status(ui, shared);
            None
        }
    }
}

fn show_unsaved(ui: &AppWindow, shared: &Shared, action: PendingAction) {
    let label = match action {
        PendingAction::New => "新建",
        PendingAction::Open => "打开",
        PendingAction::Close => "关闭",
        PendingAction::Quit => "退出",
    };
    ui.set_unsaved_action(label.into());
    ui.set_unsaved_visible(true);
    ui.invoke_focus_unsaved();
    refresh_ui_status(ui, shared);
}

fn resolve_save(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        let step = shared.tabs.borrow_mut().close_save();
        handle_close_step(ui, shared, step);
        return;
    }
    let resolution = shared
        .tabs
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Save);
    match resolution {
        UnsavedResolution::Continue(action) => {
            ui.set_unsaved_visible(false);
            perform_action(ui, shared, action);
        }
        UnsavedResolution::NeedsSaveAs => {
            ui.set_unsaved_visible(false);
            let Some(path) = choose_save_path(ui, shared) else {
                shared.tabs.borrow_mut().cancel_pending();
                ui.invoke_focus_editor();
                refresh_ui_status(ui, shared);
                return;
            };
            let result = shared.tabs.borrow_mut().save_active_as(&path);
            if result.is_ok() {
                let id = shared.tabs.borrow().active_id();
                let _ = recovery::delete_for_tab(id.value());
                if let Some(action) = shared.tabs.borrow_mut().take_pending_action() {
                    perform_action(ui, shared, action);
                    return;
                }
            }
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
            refresh_recent(ui, shared);
        }
        UnsavedResolution::SaveFailed | UnsavedResolution::Cancelled => {
            ui.set_unsaved_visible(false);
            ui.invoke_focus_editor();
            refresh_ui_status(ui, shared);
        }
    }
}

fn resolve_discard(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        let step = shared.tabs.borrow_mut().close_discard();
        handle_close_step(ui, shared, step);
        return;
    }
    let resolution = shared
        .tabs
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Discard);
    if let UnsavedResolution::Continue(action) = resolution {
        ui.set_unsaved_visible(false);
        perform_action(ui, shared, action);
    }
}

fn resolve_cancel(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        let step = shared.tabs.borrow_mut().close_cancel();
        handle_close_step(ui, shared, step);
        return;
    }
    shared
        .tabs
        .borrow_mut()
        .resolve_unsaved(UnsavedChoice::Cancel);
    ui.set_unsaved_visible(false);
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
}

fn undo(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow_mut().undo() {
        load_window(ui, shared, ScrollTarget::Caret);
        schedule_recovery(ui, shared);
    } else {
        ui.invoke_focus_editor();
        refresh_ui_status(ui, shared);
    }
}

fn redo(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow_mut().redo() {
        load_window(ui, shared, ScrollTarget::Caret);
        schedule_recovery(ui, shared);
    } else {
        ui.invoke_focus_editor();
        refresh_ui_status(ui, shared);
    }
}

pub(crate) fn open_search(ui: &AppWindow, shared: &Shared, replace_mode: bool) {
    let was_visible = ui.get_search_visible();
    if !was_visible {
        let selected = wysiwyg::selected_display_text(shared);
        if let Some(selected) = selected {
            ui.set_search_query(to_single_line_search_display(&selected).into());
        }
    }
    ui.set_search_visible(true);
    ui.set_search_replace_mode(replace_mode);
    if !was_visible {
        apply_search_query(ui, shared);
    }
    ui.invoke_focus_search();
    if !was_visible {
        // Showing the find bar changes the editor's layout. Re-apply the
        // selection after that layout pass; otherwise a prefilled match can be
        // present in the controller but not painted until the next F3/Enter.
        let weak = ui.as_weak();
        let shared = shared.clone();
        Timer::single_shot(Duration::from_millis(0), move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if shared.tabs.borrow().view_mode() == ViewMode::Source {
                let (cursor, anchor) = {
                    let controller = shared.tabs.borrow();
                    (
                        controller.global_to_window_local(controller.cursor()),
                        controller.global_to_window_local(controller.anchor()),
                    )
                };
                ui.invoke_apply_selection(cursor as i32, anchor as i32);
            }
            ui.invoke_scroll_to_caret();
        });
    }
}

fn apply_search_query(ui: &AppWindow, shared: &Shared) {
    let needle = search_needle_from_display(&ui.get_search_query());
    let selection_changed = {
        let mut controller = shared.tabs.borrow_mut();
        let before = controller.selection();
        controller.set_search_query(
            needle.clone(),
            ui.get_search_case_sensitive(),
            ui.get_search_whole_word(),
        );
        controller.selection() != before
    };
    if selection_changed {
        // Reload only when the controller actually moved/collapsed the
        // selection. When the prefilled match is already selected, reloading
        // would clear the visible highlight until the next F3.
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    } else {
        refresh_ui_status(ui, shared);
    }
}

fn step_search(ui: &AppWindow, shared: &Shared, backwards: bool) {
    let status = {
        let mut controller = shared.tabs.borrow_mut();
        if backwards {
            controller.find_previous()
        } else {
            controller.find_next()
        }
    };
    if status.total > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
    } else {
        refresh_ui_status(ui, shared);
    }
}

fn close_search(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    shared.tabs.borrow_mut().clear_search();
    ui.invoke_focus_editor();
    refresh_ui_status(ui, shared);
}

/// Esc closes the find/replace bar from any editor focus owner, not only while
/// the find or replace input itself has focus.
pub(crate) fn close_search_on_escape(ui: &AppWindow, shared: &Shared, text: &str) -> bool {
    if is_search_escape(text, ui.get_search_visible()) {
        close_search(ui, shared);
        true
    } else {
        false
    }
}

fn is_search_escape(text: &str, search_visible: bool) -> bool {
    text == "\u{001b}" && search_visible
}

/// A single-line `LineEdit` cannot render a raw line break. Multi-line
/// selections are shown with a visible marker while the controller still
/// receives the original newline, so a prefilled search keeps matching
/// multi-line source text.
const SEARCH_LINE_BREAK_MARKER: char = '↵';

fn to_single_line_search_display(text: &str) -> String {
    let mut display = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                display.push(SEARCH_LINE_BREAK_MARKER);
            }
            '\n' => display.push(SEARCH_LINE_BREAK_MARKER),
            other => display.push(other),
        }
    }
    display
}

fn search_needle_from_display(display: &str) -> String {
    let mut needle = String::with_capacity(display.len());
    let mut chars = display.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            SEARCH_LINE_BREAK_MARKER | '\n' => needle.push('\n'),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                needle.push('\n');
            }
            other => needle.push(other),
        }
    }
    needle
}

fn reset_search_ui(ui: &AppWindow, shared: &Shared) {
    ui.set_search_visible(false);
    ui.set_search_replace_mode(false);
    ui.set_search_query("".into());
    ui.set_search_replacement("".into());
    shared.tabs.borrow_mut().clear_search();
}

fn replace_current(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.tabs.borrow_mut().replace_current(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        schedule_recovery(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_search_input();
}

fn replace_all(ui: &AppWindow, shared: &Shared) {
    let replacement = ui.get_search_replacement().to_string();
    let count = shared.tabs.borrow_mut().replace_all(&replacement);
    if count > 0 {
        load_window_with_focus(ui, shared, ScrollTarget::Caret, false);
        schedule_recovery(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
    }
    ui.invoke_focus_search_input();
}

fn search_key(ui: &AppWindow, shared: &Shared, text: &str, control: bool, shift: bool) -> bool {
    if close_search_on_escape(ui, shared, text) {
        return true;
    }
    if text == "\n" || text == "\u{F706}" {
        step_search(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        match text.to_lowercase().as_str() {
            "f" => {
                ui.set_search_replace_mode(false);
                ui.invoke_focus_search();
                return true;
            }
            "h" => {
                ui.set_search_replace_mode(true);
                ui.invoke_focus_search();
                return true;
            }
            _ => {}
        }
    }
    false
}

fn replace_key(ui: &AppWindow, shared: &Shared, text: &str, control: bool, shift: bool) -> bool {
    if close_search_on_escape(ui, shared, text) {
        return true;
    }
    if text == "\n" {
        replace_current(ui, shared);
        return true;
    }
    if text == "\u{F706}" {
        step_search(ui, shared, shift);
        return true;
    }
    if shortcut::is_primary(control) {
        match text.to_lowercase().as_str() {
            "f" => {
                ui.set_search_replace_mode(false);
                ui.invoke_focus_search();
                return true;
            }
            "h" => {
                ui.set_search_replace_mode(true);
                ui.invoke_focus_search();
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Recompute the outline and word count for the current document revision.
fn refresh_document_meta(ui: &AppWindow, shared: &Shared) {
    let (key, document_analysis) = {
        let controller = shared.tabs.borrow();
        let key = (
            controller.document_serial(),
            controller.document().revision(),
        );
        if shared.meta_key.get() == Some(key) {
            drop(controller);
            refresh_outline_active(ui, shared);
            return;
        }
        (key, controller.analysis())
    };

    if shared
        .meta_key
        .get()
        .is_some_and(|(serial, _)| serial != key.0)
    {
        shared.outline_collapsed.borrow_mut().clear();
    }
    *shared.outline.borrow_mut() = document_analysis.outline;
    shared.meta_key.set(Some(key));
    ui.set_status_words(
        format!(
            "{} 词 · 约 {} 分钟",
            document_analysis.stats.words, document_analysis.stats.reading_minutes
        )
        .into(),
    );
    refresh_outline_model(ui, shared);
}

/// Rebuild the visible outline rows from the current collapse state.
fn refresh_outline_model(ui: &AppWindow, shared: &Shared) {
    let collapsed_flags = {
        let outline = shared.outline.borrow();
        let collapsed = shared.outline_collapsed.borrow();
        outline
            .iter()
            .map(|item| collapsed.contains(&item.source_range.start))
            .collect::<Vec<_>>()
    };
    let outline = shared.outline.borrow();
    let visible = analysis::visible_outline_indices(&outline, &collapsed_flags);
    let entries: Vec<OutlineEntry> = visible
        .iter()
        .map(|&index| {
            let item = &outline[index];
            OutlineEntry {
                level: i32::from(item.level),
                text: item.text.as_str().into(),
                source_index: index as i32,
                has_children: analysis::heading_has_children(&outline, index),
                collapsed: collapsed_flags[index],
            }
        })
        .collect();
    drop(outline);
    shared.outline_model.set_vec(entries);
    refresh_outline_active(ui, shared);
}

pub(crate) fn toggle_outline_item(ui: &AppWindow, shared: &Shared, source_index: i32) {
    let Some(index) = usize::try_from(source_index).ok() else {
        return;
    };
    let Some(start) = shared
        .outline
        .borrow()
        .get(index)
        .map(|item| item.source_range.start)
    else {
        return;
    };
    if !analysis::heading_has_children(&shared.outline.borrow(), index) {
        return;
    }
    {
        let mut collapsed = shared.outline_collapsed.borrow_mut();
        if !collapsed.remove(&start) {
            collapsed.insert(start);
        }
    }
    refresh_outline_model(ui, shared);
}

pub(crate) fn toggle_outline(ui: &AppWindow) {
    let visible = !ui.get_outline_visible();
    ui.set_outline_visible(visible);
}

pub(crate) fn refresh_outline_active(ui: &AppWindow, shared: &Shared) {
    let cursor = shared.tabs.borrow().cursor();
    let outline = shared.outline.borrow();
    let Some(active) = analysis::active_outline_index(&outline, cursor) else {
        ui.set_outline_active_index(-1);
        return;
    };
    let collapsed_flags = {
        let collapsed = shared.outline_collapsed.borrow();
        outline
            .iter()
            .map(|item| collapsed.contains(&item.source_range.start))
            .collect::<Vec<_>>()
    };
    let visible = analysis::visible_outline_indices(&outline, &collapsed_flags);
    let selected = if visible.contains(&active) {
        Some(active)
    } else {
        visible
            .iter()
            .rev()
            .copied()
            .find(|&index| index < active && outline[index].level < outline[active].level)
    };
    ui.set_outline_active_index(selected.map_or(-1, |index| index as i32));
}

fn schedule_document_meta(ui: &AppWindow, shared: &Shared) {
    let generation = shared.meta_generation.get().wrapping_add(1);
    shared.meta_generation.set(generation);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(
        Duration::from_millis(DOCUMENT_META_DEBOUNCE_MS),
        move || {
            if shared.meta_generation.get() != generation {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            refresh_document_meta(&ui, &shared);
        },
    );
}

pub(crate) fn jump_to_outline(ui: &AppWindow, shared: &Shared, index: i32) {
    let Some(item) = shared.outline.borrow().get(index.max(0) as usize).cloned() else {
        return;
    };
    // Cancel a top-scroll animation from a previous click before moving.
    shared
        .top_scroll_generation
        .set(shared.top_scroll_generation.get().wrapping_add(1));
    shared.tabs.borrow_mut().jump_to(item.source_range.start);
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        ui.set_suppress_caret_scroll(true);
        // Jumping changes only the cursor. Rebuilding every row would reset
        // the ListView model and make the jump a two-step scroll; update the
        // selection/caret rows in place instead.
        if shared.wysiwyg.borrow().layout.is_some() {
            wysiwyg::update_selection(shared);
            wysiwyg::sync_caret(ui, shared);
        } else {
            wysiwyg::rebuild(ui, shared);
        }
        let scroll = {
            let state = shared.wysiwyg.borrow();
            state.layout.as_ref().map(|layout| {
                let target_row = layout.row_for_offset(item.source_range.start);
                (
                    target_row,
                    wysiwyg::scroll_top_for_row(ui, layout, target_row, 120.0),
                )
            })
        };
        match scroll {
            Some((0, _)) => {
                // A single programmatic scroll to content-y 0 leaves the top
                // rows above the viewport because ListView clamps positive
                // content-y. Step towards the top like a wheel scroll so its
                // prepend path reaches offset 0 and the first heading is
                // actually visible.
                start_top_scroll(ui, shared);
            }
            Some((_, scroll_top)) => {
                ui.invoke_scroll_wysiwyg_to(scroll_top);
            }
            None => {}
        }
        // Clicking the outline row can leave Slint focus on the list.
        // Restore the editor's hidden IME input after the jump so arrows and
        // Enter immediately work at the destination.
        ui.invoke_focus_hidden();
        if !matches!(scroll, Some((0, _))) {
            ui.set_suppress_caret_scroll(false);
        }
    } else {
        load_window(ui, shared, ScrollTarget::Caret);
    }
    refresh_outline_active(ui, shared);
    refresh_ui_status(ui, shared);
}

fn start_top_scroll(ui: &AppWindow, shared: &Shared) {
    let generation = shared.top_scroll_generation.get().wrapping_add(1);
    shared.top_scroll_generation.set(generation);
    step_top_scroll(ui.as_weak(), shared.clone(), generation, 0);
}

fn step_top_scroll(weak: slint::Weak<AppWindow>, shared: Shared, generation: u64, attempt: u8) {
    let Some(ui) = weak.upgrade() else {
        return;
    };
    if shared.top_scroll_generation.get() != generation {
        return;
    }
    let current = ui.get_editor_scroll_y();
    if current < -1.0 && attempt < 200 {
        // Halve the remaining distance so long documents converge quickly,
        // but keep wheel-sized steps near the top where ListView's prepend
        // path needs several layout passes to settle at offset 0.
        let step = (-current * 0.5).max(120.0);
        let next = (current + step).min(0.0);
        ui.invoke_scroll_wysiwyg_to(-next);
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(16), move || {
            step_top_scroll(weak, shared, generation, attempt + 1);
        });
        return;
    }
    ui.invoke_scroll_wysiwyg_to(0.0);
    ui.invoke_focus_hidden();
    ui.set_suppress_caret_scroll(false);
}

/// Shared block-format keyboard mapping for Wysiwyg and Source.
pub(crate) fn block_shortcut(text: &str, shift: bool) -> Option<BlockStyle> {
    match (text, shift) {
        ("1", false) => Some(BlockStyle::Heading(1)),
        ("2", false) => Some(BlockStyle::Heading(2)),
        ("3", false) => Some(BlockStyle::Heading(3)),
        ("4", false) => Some(BlockStyle::Heading(4)),
        ("5", false) => Some(BlockStyle::Heading(5)),
        ("6", false) => Some(BlockStyle::Heading(6)),
        ("8", true) | ("*", true) => Some(BlockStyle::UnorderedList),
        ("7", true) | ("&", true) => Some(BlockStyle::OrderedList),
        ("9", true) | ("(", true) => Some(BlockStyle::Quote),
        ("t", true) => Some(BlockStyle::TaskList),
        ("`", true) => Some(BlockStyle::CodeFence),
        _ => None,
    }
}

pub(crate) fn apply_block_style(ui: &AppWindow, shared: &Shared, style: BlockStyle) {
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg && wysiwyg::selection_in_table(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error("表格单元格内不能应用块级格式；请用 Tab 在单元格间移动，或切换到 Source。");
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg
        && wysiwyg::selection_touches_code_block(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error("代码块内不能应用列表/引用等块级格式；请先退出代码块。");
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    let changed = shared.tabs.borrow_mut().toggle_block_style(style);
    if changed {
        after_edit(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}

pub(crate) fn apply_indent(ui: &AppWindow, shared: &Shared, outdent: bool) {
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg && wysiwyg::selection_in_table(shared)
    {
        shared
            .tabs
            .borrow_mut()
            .set_error("表格单元格内不能缩进；请用 Tab 在单元格间移动。");
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
        return;
    }
    let changed = shared.tabs.borrow_mut().indent_selection(outdent);
    if changed {
        after_edit(ui, shared);
    } else {
        refresh_ui_status(ui, shared);
        ui.invoke_focus_editor();
    }
}

pub(crate) fn after_edit(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        wysiwyg::after_document_change(ui, shared);
    } else {
        load_window(ui, shared, ScrollTarget::Caret);
    }
    schedule_recovery(ui, shared);
}

pub(crate) fn refresh_ui_status(ui: &AppWindow, shared: &Shared) {
    refresh_status(ui, &shared.tabs.borrow());
    refresh_tabs(ui, shared);
}

fn refresh_tabs(ui: &AppWindow, shared: &Shared) {
    let tabs = shared.tabs.borrow();
    let active = tabs.active_index();
    let entries: Vec<TabEntry> = tabs
        .tabs()
        .iter()
        .enumerate()
        .map(|(index, tab)| TabEntry {
            index: index as i32,
            title: tab.controller().tab_title().into(),
            dirty: tab.controller().is_dirty(),
            active: index == active,
        })
        .collect();
    drop(tabs);
    let key = entries
        .iter()
        .map(|entry| (entry.title.to_string(), entry.dirty, entry.active))
        .collect::<Vec<_>>();
    if *shared.tab_entries_key.borrow() == key {
        return;
    }
    *shared.tab_entries_key.borrow_mut() = key;
    shared.tab_model.set_vec(entries);
    keep_active_tab_visible(ui, active);
}

fn keep_active_tab_visible(ui: &AppWindow, active: usize) {
    let Some(scroll_x) = tab_scroll_target(
        active,
        ui.get_tab_width(),
        ui.get_tab_pitch(),
        ui.get_tabs_visible_width(),
        ui.get_tabs_scroll_x(),
    ) else {
        return;
    };
    ui.set_tabs_scroll_x(scroll_x);
}

/// Scroll offset that brings `active` into the tab viewport.
///
/// Returns `None` before the first layout pass: a zero/tiny viewport must not
/// be treated as 1 px, otherwise the initial multi-tab strip scrolls right and
/// hides the first active tab. `tabs-viewport-changed` retries after layout.
fn tab_scroll_target(
    active: usize,
    tab_width: f32,
    tab_pitch: f32,
    viewport: f32,
    current_scroll_x: f32,
) -> Option<f32> {
    if !viewport.is_finite() || viewport <= 1.0 {
        return None;
    }
    let tab_width = tab_width.max(1.0);
    let tab_pitch = tab_pitch.max(tab_width);
    let left = active as f32 * tab_pitch;
    let right = left + tab_width;
    let mut offset = (-current_scroll_x).max(0.0);
    if left < offset {
        offset = left;
    } else if right > offset + viewport {
        offset = right - viewport;
    }
    Some(-offset.max(0.0))
}

/// Horizontal tab-strip offset after one mouse-wheel step.
///
/// A vertical wheel over the strip is translated to horizontal movement by
/// the UI. `None` means the strip fits (or the values are not usable yet), so
/// the event should not move the viewport.
fn tab_wheel_target(delta: f32, current_scroll_x: f32, viewport: f32, content: f32) -> Option<f32> {
    if !delta.is_finite() || delta == 0.0 {
        return None;
    }
    if !viewport.is_finite()
        || viewport <= 1.0
        || !content.is_finite()
        || !current_scroll_x.is_finite()
    {
        return None;
    }
    let max_scroll = (content - viewport).max(0.0);
    if max_scroll <= 0.0 {
        return None;
    }
    let next = (current_scroll_x + delta).clamp(-max_scroll, 0.0);
    (next != current_scroll_x).then_some(next)
}

fn refresh_recent(ui: &AppWindow, shared: &Shared) {
    let entries: Vec<SharedString> = shared
        .tabs
        .borrow()
        .recent_files()
        .iter()
        .map(|path| SharedString::from(path.display().to_string()))
        .collect();
    shared.recent_model.set_vec(entries);
    ui.set_recent_index(-1);
}

fn choose_workspace_folder(ui: &AppWindow, shared: &Shared) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let window_handle = ui.window().window_handle();
    match file_dialog::open_folder(Some(&window_handle)) {
        Ok(Some(path)) => open_workspace_folder(ui, shared, &path),
        Ok(None) => ui.invoke_focus_editor(),
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(error.to_string());
            refresh_ui_status(ui, shared);
            ui.invoke_focus_editor();
        }
    }
}

fn open_workspace_folder(ui: &AppWindow, shared: &Shared, path: &Path) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let result = shared.folder.borrow_mut().open(path);
    match result {
        Ok(()) => {
            // Opening an explicit folder always reveals the sidebar; a
            // restored workspace keeps the visibility saved in the session.
            *shared.last_folder.borrow_mut() = shared.folder.borrow().root().map(Path::to_path_buf);
            reveal_active_file(shared);
            ui.set_folder_sidebar_visible(true);
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(format!("无法打开文件夹：{error}"));
            refresh_ui_status(ui, shared);
        }
    }
    ui.invoke_focus_editor();
}

fn refresh_workspace_folder(ui: &AppWindow, shared: &Shared) {
    let result = shared.folder.borrow_mut().refresh();
    match result {
        Ok(()) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
        }
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(format!("无法刷新文件夹：{error}"));
            refresh_ui_status(ui, shared);
        }
    }
    ui.invoke_focus_editor();
}

fn close_workspace_folder(ui: &AppWindow, shared: &Shared) {
    // Keep the root for the Reopen action and the next session.
    *shared.last_folder.borrow_mut() = shared.folder.borrow().root().map(Path::to_path_buf);
    shared.folder.borrow_mut().close();
    ui.set_folder_sidebar_visible(false);
    refresh_folder(ui, shared);
    ui.invoke_focus_editor();
}

fn reopen_workspace_folder(ui: &AppWindow, shared: &Shared) {
    let path = shared.last_folder.borrow().clone();
    let Some(path) = path else {
        return;
    };
    open_workspace_folder(ui, shared, &path);
}

fn toggle_folder_sidebar(ui: &AppWindow, shared: &Shared) {
    if !shared.folder.borrow().is_open() {
        return;
    }
    ui.set_folder_sidebar_visible(!ui.get_folder_sidebar_visible());
    ui.invoke_focus_editor();
}

fn activate_folder_row(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let result = shared.folder.borrow_mut().activate(index);
    match result {
        Ok(Some(FolderActivation::Expanded | FolderActivation::Collapsed)) => {
            refresh_folder(ui, shared);
            show_folder_warnings(ui, shared);
            ui.invoke_focus_editor();
        }
        Ok(Some(FolderActivation::File(path))) => open_folder_file(ui, shared, &path),
        Ok(None) => {}
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(format!("无法展开文件夹：{error}"));
            refresh_ui_status(ui, shared);
            ui.invoke_focus_editor();
        }
    }
}

fn open_folder_file(ui: &AppWindow, shared: &Shared, path: &Path) {
    if shared.tabs.borrow().is_closing() {
        return;
    }
    let already_active = shared
        .tabs
        .borrow()
        .active()
        .path()
        .is_some_and(|active| paths::path_key(active) == paths::path_key(path));
    if already_active {
        ui.invoke_focus_editor();
        return;
    }
    capture_view(ui, shared);
    let result = shared.tabs.borrow_mut().open_in_new_tab(path);
    match result {
        Ok(_) => {
            reset_search_ui(ui, shared);
            ui.set_notice_suppressed(false);
            load_active_tab_keep_layout(ui, shared);
            refresh_recent(ui, shared);
            ui.invoke_focus_editor();
        }
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(format!("无法打开 {}：{error}", path.display()));
            refresh_ui_status(ui, shared);
            ui.invoke_focus_editor();
        }
    }
}

fn reveal_active_file(shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    if let Some(path) = active_path {
        shared.folder.borrow_mut().reveal(&path);
    }
}

fn show_folder_warnings(ui: &AppWindow, shared: &Shared) {
    let warnings = shared.folder.borrow_mut().take_warnings();
    if warnings.is_empty() {
        return;
    }
    shared
        .tabs
        .borrow_mut()
        .active_mut()
        .set_error(warnings.join("；"));
    refresh_ui_status(ui, shared);
}

/// Rebuild the Slint folder rows from the app-level tree. The active file is
/// compared by platform path identity so casing/separator differences do not
/// hide the highlight.
fn refresh_folder(ui: &AppWindow, shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    let (entries, root_name, root_path, open) = {
        let folder = shared.folder.borrow();
        (
            build_folder_entries(&folder, active_path.as_deref(), active_key.as_ref()),
            folder.root_name().to_owned(),
            folder
                .root()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            folder.is_open(),
        )
    };
    *shared.folder_active_key.borrow_mut() = active_key;
    shared.folder_model.set_vec(entries);
    let last_folder = shared.last_folder.borrow().clone();
    ui.set_folder_visible(open);
    ui.set_folder_root_name(root_name.into());
    ui.set_folder_root_path(root_path.into());
    ui.set_folder_can_reopen(!open && last_folder.is_some());
    ui.set_folder_last_path(
        last_folder
            .map(|path| path.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    if !open {
        ui.set_folder_sidebar_visible(false);
    }
}

/// Build the Slint DTO rows. The active file is compared by platform path
/// identity so casing/separator differences do not hide the highlight.
fn build_folder_entries(
    folder: &FolderTree,
    active_path: Option<&Path>,
    active_key: Option<&PathBuf>,
) -> Vec<FolderEntry> {
    folder
        .rows()
        .into_iter()
        .map(|row| folder_entry(row, active_path, active_key))
        .collect()
}

fn folder_entry(
    row: FolderRow,
    active_path: Option<&Path>,
    active_key: Option<&PathBuf>,
) -> FolderEntry {
    let active = match (active_path, active_key) {
        (Some(active_path), Some(active_key)) => {
            !row.is_dir
                && (row.path.as_path() == active_path
                    || (row.path.file_name() == active_path.file_name()
                        && paths::path_key(&row.path) == *active_key))
        }
        _ => false,
    };
    FolderEntry {
        name: row.name.into(),
        path: row.path.to_string_lossy().into_owned().into(),
        depth: i32::try_from(row.depth).unwrap_or(i32::MAX),
        is_dir: row.is_dir,
        expanded: row.expanded,
        active,
    }
}

/// Refresh only when the active tab's file identity changed. `load_active_tab`
/// runs on tab switches; update just the `active` flags so the tree's scroll
/// position is not reset by a full model rebuild.
fn refresh_folder_active(shared: &Shared) {
    let active_path = shared.tabs.borrow().active().path().map(Path::to_path_buf);
    let active_key = active_path.as_deref().map(paths::path_key);
    if *shared.folder_active_key.borrow() == active_key {
        return;
    }
    if !shared.folder.borrow().is_open() {
        *shared.folder_active_key.borrow_mut() = active_key;
        return;
    }
    if let Some(path) = active_path.as_deref() {
        // Mirror the outline's current-section behaviour: switching to a file
        // expands its ancestor folders so the active row is visible.
        shared.folder.borrow_mut().reveal(path);
    }
    let entries = {
        let folder = shared.folder.borrow();
        build_folder_entries(&folder, active_path.as_deref(), active_key.as_ref())
    };
    if shared.folder_model.row_count() == entries.len() {
        for (index, entry) in entries.into_iter().enumerate() {
            if shared
                .folder_model
                .row_data(index)
                .is_none_or(|old| old.active != entry.active)
            {
                shared.folder_model.set_row_data(index, entry);
            }
        }
    } else {
        shared.folder_model.set_vec(entries);
    }
    *shared.folder_active_key.borrow_mut() = active_key;
}

fn request_close_tab_index(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let id = shared.tabs.borrow().tabs().get(index).map(|tab| tab.id());
    if let Some(id) = id {
        request_close_tab_id(ui, shared, id);
    }
}

fn show_recovery_if_needed(ui: &AppWindow, shared: &Shared) {
    if !shared.settings.borrow().recovery.enabled {
        return;
    }
    let entries = match recovery::scan() {
        Ok(entries) => entries,
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(format!("无法扫描恢复草稿：{error}"));
            return;
        }
    };
    if entries.is_empty() {
        return;
    }
    *shared.recovery_entries.borrow_mut() = entries;
    refresh_recovery(ui, shared);
    ui.set_recovery_visible(true);
    refresh_ui_status(ui, shared);
}

fn refresh_recovery(ui: &AppWindow, shared: &Shared) {
    let entries: Vec<RecoveryEntry> = shared
        .recovery_entries
        .borrow()
        .iter()
        .map(|stored| {
            let path = stored.snapshot.path.as_deref().unwrap_or("Untitled");
            let preview = stored
                .snapshot
                .text
                .replace('\n', " ")
                .chars()
                .take(120)
                .collect::<String>();
            RecoveryEntry {
                title: path.to_owned().into(),
                saved_at: recovery::format_saved_at(stored.snapshot.saved_at_ms).into(),
                preview: preview.into(),
                conflict: stored.disk_conflict,
            }
        })
        .collect();
    shared.recovery_model.set_vec(entries);
    let _ = ui;
}

fn remove_recovery_entry(ui: &AppWindow, shared: &Shared, index: usize) {
    let mut entries = shared.recovery_entries.borrow_mut();
    if index < entries.len() {
        entries.remove(index);
    }
    drop(entries);
    refresh_recovery(ui, shared);
    if shared.recovery_entries.borrow().is_empty() {
        ui.set_recovery_visible(false);
        ui.invoke_focus_editor();
    }
}

fn restore_recovery(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let stored = shared.recovery_entries.borrow().get(index).cloned();
    let Some(stored) = stored else {
        return;
    };
    let conflict = stored.disk_conflict;
    let restored = {
        let mut tabs = shared.tabs.borrow_mut();
        recovery::restore_into(&mut tabs, &stored)
    };
    match restored {
        Ok(_) => {
            if conflict {
                shared.tabs.borrow_mut().active_mut().set_error(
                    "已恢复草稿，但磁盘上的原文件在崩溃后发生了变化；保存会覆盖该文件，请先确认。"
                        .to_owned(),
                );
            }
            remove_recovery_entry(ui, shared, index);
            reset_search_ui(ui, shared);
            ui.set_notice_suppressed(false);
            load_active_tab_keep_layout(ui, shared);
            refresh_recent(ui, shared);
            schedule_recovery(ui, shared);
            ui.invoke_focus_editor();
        }
        Err(error) => {
            shared
                .tabs
                .borrow_mut()
                .active_mut()
                .set_error(format!("恢复草稿失败：{error}"));
            refresh_ui_status(ui, shared);
        }
    }
}

fn discard_recovery(ui: &AppWindow, shared: &Shared, index: i32) {
    let Ok(index) = usize::try_from(index) else {
        return;
    };
    let stored = shared.recovery_entries.borrow().get(index).cloned();
    let Some(stored) = stored else {
        return;
    };
    if let Err(error) = recovery::delete_snapshot(&stored) {
        shared
            .tabs
            .borrow_mut()
            .active_mut()
            .set_error(format!("删除恢复快照失败：{error}"));
        refresh_ui_status(ui, shared);
        return;
    }
    remove_recovery_entry(ui, shared, index);
    refresh_ui_status(ui, shared);
}

fn schedule_recovery(ui: &AppWindow, shared: &Shared) {
    if !shared.settings.borrow().recovery.enabled {
        return;
    }
    if !shared.tabs.borrow().active().is_dirty() {
        return;
    }
    let generation = shared.recovery_generation.get().wrapping_add(1);
    shared.recovery_generation.set(generation);
    shared.recovery_refresh_scheduled.set(true);
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(
        Duration::from_millis(recovery::RECOVERY_DEBOUNCE_MS),
        move || {
            repeat_recovery(weak, shared, generation);
        },
    );
}

fn repeat_recovery(weak: slint::Weak<AppWindow>, shared: Shared, generation: u64) {
    if shared.recovery_generation.get() != generation {
        return;
    }
    let Some(_ui) = weak.upgrade() else {
        return;
    };
    if !shared.settings.borrow().recovery.enabled {
        shared.recovery_refresh_scheduled.set(false);
        return;
    }
    let interval = shared.settings.borrow().recovery.interval_ms();
    let _ = recovery::save_dirty_tabs(&shared.tabs.borrow());
    let dirty = shared
        .tabs
        .borrow()
        .tabs()
        .iter()
        .any(|tab| tab.controller().is_dirty());
    if !dirty {
        shared.recovery_refresh_scheduled.set(false);
        return;
    }
    Timer::single_shot(Duration::from_millis(interval), move || {
        repeat_recovery(weak, shared, generation);
    });
}

pub(crate) fn refresh_status(ui: &AppWindow, controller: &EditorController) {
    if controller.selection().is_empty() || controller.view_mode() != ViewMode::Wysiwyg {
        ui.set_context_menu_visible(false);
    }
    let status = controller.status();
    ui.set_window_title(controller.title().into());
    ui.set_status_path(status.path_label.into());
    ui.set_status_position(format!("Ln {}, Col {}", status.line, status.column).into());
    ui.set_status_selection(format!("Sel {}", status.selection_chars).into());
    ui.set_status_chars(format!("{} chars", status.char_count).into());
    ui.set_status_encoding(status.encoding.into());
    ui.set_status_line_ending(status.line_ending.into());
    ui.set_can_previous_window(controller.can_previous_window());
    ui.set_can_next_window(controller.can_next_window());
    ui.set_can_undo(controller.can_undo());
    ui.set_can_redo(controller.can_redo());
    ui.set_search_count(controller.search_status().label().into());
    ui.set_status_dirty(
        if status.dirty {
            "已修改"
        } else {
            "已保存"
        }
        .into(),
    );
    match controller.error_message() {
        Some(message) => {
            ui.set_error_message(message.into());
            ui.set_error_visible(true);
        }
        None => {
            ui.set_error_message("".into());
            ui.set_error_visible(false);
        }
    }

    if controller.view_mode() == ViewMode::Source
        && !ui.get_notice_suppressed()
        && controller.line_count() > controller.window_line_count()
    {
        ui.set_notice_message(
            format!(
                "窗口化编辑：当前显示第 {}–{} 行，共 {} 行；全选/复制仅作用于当前窗口；撤销/重做由编辑器历史处理。",
                controller.window_start_line(),
                controller.window_last_line(),
                controller.line_count()
            )
            .into(),
        );
        ui.set_notice_visible(true);
    } else {
        ui.set_notice_message("".into());
        ui.set_notice_visible(false);
    }
}

pub(crate) fn toggle_mode(ui: &AppWindow, shared: &Shared) {
    let mode = {
        let mut controller = shared.tabs.borrow_mut();
        let mode = controller.toggle_view_mode();
        if mode == ViewMode::Source {
            let line = controller.line_col().line;
            controller.relocate_window_to_line(line);
        }
        mode
    };
    ui.set_source_mode(mode == ViewMode::Source);
    match mode {
        ViewMode::Source => load_window(ui, shared, ScrollTarget::Caret),
        ViewMode::Wysiwyg => {
            wysiwyg::rebuild(ui, shared);
            ui.invoke_focus_hidden();
        }
    }
}

fn load_window(ui: &AppWindow, shared: &Shared, target: ScrollTarget) {
    load_window_with_focus(ui, shared, target, true);
}

fn load_window_with_focus(
    ui: &AppWindow,
    shared: &Shared,
    target: ScrollTarget,
    focus_editor: bool,
) {
    if shared.tabs.borrow().view_mode() == ViewMode::Wysiwyg {
        let generation = shared.load_generation.get().wrapping_add(1);
        shared.load_generation.set(generation);
        shared.suppress.set(false);
        ui.set_source_mode(false);
        wysiwyg::rebuild(ui, shared);
        match target {
            ScrollTarget::Top => ui.invoke_reset_wysiwyg_scroll(),
            ScrollTarget::Bottom => ui.invoke_scroll_bottom(),
            ScrollTarget::Caret => ui.invoke_scroll_to_caret(),
        }
        if focus_editor {
            ui.invoke_focus_hidden();
        }
        refresh_document_meta(ui, shared);
        return;
    }

    let generation = shared.load_generation.get().wrapping_add(1);
    shared.load_generation.set(generation);
    shared.suppress.set(true);

    let (text, cursor, anchor) = {
        let controller = shared.tabs.borrow();
        (
            controller.window_text().to_owned(),
            controller.global_to_window_local(controller.cursor()),
            controller.global_to_window_local(controller.anchor()),
        )
    };
    ui.set_editor_text(text.into());
    ui.invoke_apply_selection(cursor as i32, anchor as i32);
    if focus_editor {
        ui.invoke_focus_editor();
    }
    refresh_ui_status(ui, shared);
    refresh_document_meta(ui, shared);

    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        if shared.load_generation.get() != generation {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            match target {
                ScrollTarget::Top => ui.invoke_scroll_top(),
                ScrollTarget::Bottom => ui.invoke_scroll_bottom(),
                ScrollTarget::Caret => {}
            }
            if target == ScrollTarget::Caret {
                ui.invoke_scroll_to_caret();
            }
        }
        shared.suppress.set(false);
    });
}

fn schedule_rebalance(ui: &AppWindow, shared: &Shared) {
    if shared.suppress.get() || shared.rebalance_scheduled.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        shared.rebalance_scheduled.set(false);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.suppress.get() {
            return;
        }
        let (cursor, anchor) = (
            ui.get_editor_cursor().max(0) as usize,
            ui.get_editor_anchor().max(0) as usize,
        );
        let rebalanced = {
            let mut controller = shared.tabs.borrow_mut();
            controller.update_cursor_from_window(cursor, anchor);
            controller.rebalance_window()
        };
        if rebalanced {
            load_window(&ui, &shared, ScrollTarget::Caret);
        } else {
            refresh_ui_status(&ui, &shared);
        }
    });
}

fn schedule_edge_swap(ui: &AppWindow, shared: &Shared) {
    if shared.suppress.get() || shared.edge_swap_scheduled.replace(true) {
        return;
    }
    let weak = ui.as_weak();
    let shared = shared.clone();
    Timer::single_shot(Duration::from_millis(0), move || {
        shared.edge_swap_scheduled.set(false);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.suppress.get() || shared.tabs.borrow().pending_action().is_some() {
            return;
        }

        let (line, start, last, can_previous, can_next, has_selection) = {
            let controller = shared.tabs.borrow();
            (
                controller.line_col().line,
                controller.window_start_line(),
                controller.window_last_line(),
                controller.can_previous_window(),
                controller.can_next_window(),
                !controller.selection().is_empty(),
            )
        };
        if has_selection {
            return;
        }

        if line >= last && can_next {
            if shared.tabs.borrow_mut().next_window() {
                load_window(&ui, &shared, ScrollTarget::Top);
                shared.last_scroll_y.set(0.0);
            }
        } else if line <= start && can_previous && shared.tabs.borrow_mut().previous_window() {
            load_window(&ui, &shared, ScrollTarget::Bottom);
        }
    });
}

#[cfg(test)]
mod search_escape_tests {
    use super::is_search_escape;

    #[test]
    fn escape_closes_only_an_open_find_bar() {
        assert!(is_search_escape("\u{001b}", true));
        assert!(!is_search_escape("\u{001b}", false));
        assert!(!is_search_escape("f", true));
    }
}

#[cfg(test)]
mod search_prefill_tests {
    use super::{search_needle_from_display, to_single_line_search_display};

    #[test]
    fn multiline_selection_is_shown_on_one_line() {
        assert_eq!(to_single_line_search_display("a\nb"), "a↵b");
        assert_eq!(to_single_line_search_display("a\r\nb\rc"), "a↵b↵c");
        assert_eq!(to_single_line_search_display("single line"), "single line");
    }

    #[test]
    fn display_markers_decode_back_to_literal_newlines() {
        assert_eq!(search_needle_from_display("a↵b"), "a\nb");
        assert_eq!(
            search_needle_from_display(&to_single_line_search_display("😀\n你好")),
            "😀\n你好"
        );
    }
}

#[cfg(test)]
mod tab_strip_tests {
    use super::{tab_scroll_target, tab_wheel_target};

    #[test]
    fn zero_viewport_is_ignored_before_the_first_layout() {
        assert_eq!(tab_scroll_target(0, 154.0, 156.0, 0.0, 0.0), None);
        assert_eq!(tab_scroll_target(0, 154.0, 156.0, 1.0, -153.0), None);
    }

    #[test]
    fn first_tab_resets_a_stale_initial_scroll() {
        assert_eq!(tab_scroll_target(0, 154.0, 156.0, 800.0, -153.0), Some(0.0));
    }

    #[test]
    fn active_tab_is_scrolled_into_view() {
        let scroll = tab_scroll_target(7, 154.0, 156.0, 600.0, 0.0).unwrap();
        let left = 7.0 * 156.0;
        assert!(scroll < 0.0);
        assert!(left + 154.0 <= -scroll + 600.0 + 0.01);
        assert!(left >= -scroll - 0.01);
    }

    #[test]
    fn wheel_ignores_a_tab_strip_that_fits() {
        assert_eq!(tab_wheel_target(-60.0, 0.0, 800.0, 400.0), None);
        assert_eq!(tab_wheel_target(-60.0, 0.0, 0.0, 400.0), None);
        assert_eq!(tab_wheel_target(0.0, 0.0, 600.0, 1000.0), None);
    }

    #[test]
    fn wheel_scrolls_the_overflowing_tab_strip_horizontally() {
        assert_eq!(tab_wheel_target(-60.0, 0.0, 600.0, 1000.0), Some(-60.0));
        assert_eq!(tab_wheel_target(60.0, -60.0, 600.0, 1000.0), Some(0.0));
    }

    #[test]
    fn wheel_clamps_to_the_tab_strip_bounds() {
        assert_eq!(
            tab_wheel_target(-100.0, -350.0, 600.0, 1000.0),
            Some(-400.0)
        );
        assert_eq!(tab_wheel_target(-60.0, -400.0, 600.0, 1000.0), None);
        assert_eq!(tab_wheel_target(100.0, -20.0, 600.0, 1000.0), Some(0.0));
    }
}
