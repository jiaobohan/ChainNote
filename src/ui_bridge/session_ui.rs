//! Window bounds, session persistence and view capture.

use super::*;
pub(crate) fn save_session(ui: &AppWindow, shared: &Shared) {
    capture_view(ui, shared);
    let bounds = current_window_bounds(ui);
    let workspace_folder = shared.folder.borrow().root().map(Path::to_path_buf);
    let mut dto = session::to_dto_with_workspace(
        &shared.tabs.borrow(),
        bounds,
        workspace_folder.as_deref(),
        ui.get_folder_sidebar_visible(),
        shared.children_panel_enabled.get(),
    );
    dto.last_workspace_folder = shared
        .last_folder
        .borrow()
        .as_deref()
        .and_then(session::storage_string);
    let _ = session::save(&dto);
}
pub(crate) fn current_window_bounds(ui: &AppWindow) -> WindowBounds {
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
pub(crate) fn apply_window_bounds(ui: &AppWindow, bounds: WindowBounds) {
    let bounds = bounds.sanitized();
    ui.window()
        .set_size(LogicalSize::new(bounds.width, bounds.height));
    if let (Some(x), Some(y)) = (bounds.x, bounds.y) {
        ui.window()
            .set_position(LogicalPosition::new(x as f32, y as f32));
    }
}
pub(crate) fn capture_view(ui: &AppWindow, shared: &Shared) {
    // Both modes now paint through the same `ListView`; the old
    // `ScrollView` source offset is kept only for session compatibility.
    let scroll = normalize_scroll(ui.get_wysiwyg_scroll_y());
    let view = TabViewState {
        editor_scroll: scroll,
        wysiwyg_scroll: scroll,
        outline_visible: ui.get_outline_visible(),
    };
    shared.tabs.borrow_mut().update_active_view(view);
}
pub(crate) fn normalize_scroll(value: f32) -> f32 {
    if value.is_finite() {
        value.min(0.0)
    } else {
        0.0
    }
}
