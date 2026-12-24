//! Standalone image tabs and image status presentation.

use super::*;
/// One decoded image shown by a standalone image tab.
///
/// Only the active image is kept: switching tabs drops the previous decoded
/// surface, while the encoded file stays on disk. `disk` is part of the cache
/// key so a metadata change forces a fresh decode instead of showing stale
/// pixels.
#[derive(Clone)]
pub(crate) struct ActiveImage {
    path: PathBuf,
    disk: DiskVersion,
    image: Option<slint::Image>,
    error: Option<String>,
    width: u32,
    height: u32,
    bytes: u64,
}
/// Decode and show the active standalone image tab.
pub(crate) fn load_image_tab(ui: &AppWindow, shared: &Shared) {
    let Some(path) = shared.tabs.borrow().path().map(Path::to_path_buf) else {
        return;
    };
    let disk = file_service::disk_version(&path);
    if let Some(cached) = shared.active_image.borrow().as_ref()
        && cached.path == path
        && cached.disk == disk
    {
        apply_image_tab(ui, shared);
        return;
    }

    let image = decode_active_image(path, disk);
    *shared.active_image.borrow_mut() = Some(image);
    apply_image_tab(ui, shared);
}
pub(crate) fn decode_active_image(path: PathBuf, disk: DiskVersion) -> ActiveImage {
    let resolved = match image_service::validate_image_path(&path) {
        Ok(resolved) => resolved,
        Err(error) => {
            return ActiveImage {
                path,
                disk,
                image: None,
                error: Some(error.user_message()),
                width: 0,
                height: 0,
                bytes: 0,
            };
        }
    };
    let bytes = match std::fs::read(&resolved.path) {
        Ok(bytes) if bytes.len() as u64 <= image_service::MAX_IMAGE_FILE_BYTES => bytes,
        Ok(_) => {
            return ActiveImage {
                path: resolved.path,
                disk,
                image: None,
                error: Some(i18n::tr("Image file exceeds the 16 MB limit").to_owned()),
                width: 0,
                height: 0,
                bytes: resolved.bytes,
            };
        }
        Err(error) => {
            return ActiveImage {
                path: resolved.path,
                disk,
                image: None,
                error: Some(i18n::trf(
                    "Could not read image file: {error}",
                    &[("error", error.to_string())],
                )),
                width: 0,
                height: 0,
                bytes: resolved.bytes,
            };
        }
    };
    let format = resolved
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    // Decode from bytes with an explicit lowercase format so uppercase
    // extensions (for example `.SVG`) behave like their lowercase spelling.
    let decoded = slint::Image::load_from_data(&bytes, format.as_deref())
        .or_else(|_| slint::Image::load_from_path(&resolved.path));
    let image = match decoded {
        Ok(image) => image,
        Err(_) => {
            return ActiveImage {
                path: resolved.path,
                disk,
                image: None,
                error: Some(
                    i18n::tr(
                        "Could not decode image (PNG, JPEG, GIF, WebP, BMP, ICO, and SVG are supported)",
                    )
                    .to_owned(),
                ),
                width: 0,
                height: 0,
                bytes: resolved.bytes,
            };
        }
    };
    let size = image.size();
    let pixels = u64::from(size.width) * u64::from(size.height);
    if pixels > image_service::MAX_IMAGE_PIXELS {
        return ActiveImage {
            path: resolved.path,
            disk,
            image: None,
            error: Some(
                i18n::tr("Image pixel dimensions are too large; display was skipped").to_owned(),
            ),
            width: size.width,
            height: size.height,
            bytes: resolved.bytes,
        };
    }
    ActiveImage {
        path: resolved.path,
        disk,
        image: Some(image),
        error: None,
        width: size.width,
        height: size.height,
        bytes: resolved.bytes,
    }
}
pub(crate) fn apply_image_tab(ui: &AppWindow, shared: &Shared) {
    let image = shared.active_image.borrow();
    let Some(image) = image.as_ref() else {
        ui.set_image_tab(false);
        return;
    };
    ui.set_image_tab(true);
    ui.set_image_tab_picture(image.image.clone().unwrap_or_default());
    let name = image
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let info = if image.width > 0 && image.height > 0 {
        format!(
            "{} × {} px · {}",
            image.width,
            image.height,
            human_bytes(image.bytes)
        )
    } else if image.bytes > 0 {
        human_bytes(image.bytes)
    } else {
        String::new()
    };
    ui.set_image_tab_name(name.into());
    ui.set_image_tab_info(info.into());
    ui.set_image_tab_error(image.error.clone().unwrap_or_default().into());
}
pub(crate) fn human_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes / KB)
    } else {
        format!("{bytes:.0} B")
    }
}
/// Keyboard commands that stay available while a read-only image tab is active.
///
/// Editing, search, save, mode and formatting shortcuts are intentionally
/// omitted: the hidden input keeps focus for tab/window navigation, but an
/// image must never reach a text edit path.
pub(crate) fn handle_image_tab_key(
    ui: &AppWindow,
    shared: &Shared,
    text: &str,
    control: bool,
    shift: bool,
) -> bool {
    if text == "\u{1b}" && ui.get_more_visible() {
        ui.set_more_visible(false);
        ui.invoke_focus_editor();
        return true;
    }
    if text == "\u{9}" && control {
        switch_tab(ui, shared, shift);
        return true;
    }
    if !shortcut::is_primary(control) {
        return false;
    }
    match text.to_lowercase().as_str() {
        "," if !shift => {
            open_settings(ui, shared);
            true
        }
        "n" if !shift => {
            new_tab(ui, shared);
            true
        }
        "o" if shift => {
            toggle_outline(ui);
            true
        }
        "o" => {
            request_action(ui, shared, PendingAction::Open);
            true
        }
        "k" if shift => {
            choose_workspace_folder(ui, shared);
            true
        }
        "b" if shift => {
            toggle_folder_sidebar(ui, shared);
            true
        }
        "w" if !shift => {
            request_close_active_tab(ui, shared);
            true
        }
        "q" if !shift => {
            request_window_close(ui, shared);
            true
        }
        _ => false,
    }
}
/// Status bar and window title for a standalone image tab.
pub(crate) fn refresh_image_status(ui: &AppWindow, shared: &Shared, transient_error: Option<&str>) {
    ui.set_context_menu_visible(false);
    let (title, path, controller_error) = {
        let tabs = shared.tabs.borrow();
        (
            tabs.active().title(),
            tabs.active()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            tabs.active().error_message().map(str::to_owned),
        )
    };
    let (position, chars, encoding, image_error) = {
        let active = shared.active_image.borrow();
        let Some(image) = active.as_ref() else {
            return finish_image_status(
                ui,
                title,
                path,
                String::new(),
                String::new(),
                String::new(),
                controller_error.or_else(|| transient_error.map(str::to_owned)),
            );
        };
        let position = if image.width > 0 && image.height > 0 {
            format!("{} × {} px", image.width, image.height)
        } else {
            String::new()
        };
        let encoding = image
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_uppercase())
            .unwrap_or_default();
        (
            position,
            human_bytes(image.bytes),
            encoding,
            image.error.clone(),
        )
    };
    finish_image_status(
        ui,
        title,
        path,
        position,
        chars,
        encoding,
        controller_error
            .or(image_error)
            .or_else(|| transient_error.map(str::to_owned)),
    );
}
pub(crate) fn finish_image_status(
    ui: &AppWindow,
    title: String,
    path: String,
    position: String,
    chars: String,
    encoding: String,
    error: Option<String>,
) {
    ui.set_window_title(title.into());
    ui.set_status_path(path.into());
    ui.set_status_position(position.into());
    ui.set_status_selection("".into());
    ui.set_status_chars(chars.into());
    ui.set_status_encoding(encoding.into());
    ui.set_encoding_switchable(false);
    ui.set_encoding_manual(false);
    ui.set_encoding_detected("".into());
    ui.set_encoding_current(0);
    ui.set_encoding_menu_visible(false);
    ui.set_status_line_ending("—".into());
    ui.set_can_undo(false);
    ui.set_can_redo(false);
    ui.set_can_refresh_document(false);
    ui.set_read_only(true);
    ui.set_encoding_read_only(false);
    ui.set_search_count("".into());
    ui.set_status_words("".into());
    ui.set_status_dirty(i18n::tr("Read-only").into());
    match error {
        Some(message) => {
            ui.set_error_message(message.into());
            ui.set_error_visible(true);
        }
        None => {
            ui.set_error_message("".into());
            ui.set_error_visible(false);
        }
    }
}
