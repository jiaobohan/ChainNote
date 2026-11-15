//! Native window and taskbar icon selection.
//!
//! Slint hands the window icon to winit as a single bitmap. On Windows the
//! shell then resamples that bitmap for the 16 px title bar and never receives
//! an `ICON_BIG` (taskbar/Alt-Tab), which makes both surfaces look blurrier
//! than the icon the SVG describes. The executable already embeds a
//! multi-resolution icon (`packaging/windows/chainnote.ico`), so this module
//! loads the DPI-appropriate entry from that resource and assigns it to the
//! window directly. Other platforms keep using Slint's `Window.icon`.

use raw_window_handle::HasWindowHandle;

/// Apply the executable's icon resources to `window`.
///
/// Returns `false` when the native window does not exist yet, so the caller can
/// retry from the event loop. Platforms without a native icon resource return
/// `true` (nothing to retry). Calling it twice is harmless: the newest icons
/// replace the previous ones.
pub fn apply(window: &impl HasWindowHandle) -> bool {
    imp::apply(window)
}

#[cfg(not(windows))]
mod imp {
    use raw_window_handle::HasWindowHandle;

    pub fn apply(_window: &impl HasWindowHandle) -> bool {
        // Slint's `Window.icon` already covers these platforms.
        true
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, ICON_SMALL2, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SendMessageW,
        WM_SETICON,
    };

    /// Resource id used by `packaging/windows/chainnote.rc` (`1 ICON ...`).
    const ICON_RESOURCE_ID: usize = 1;
    /// Title-bar/Alt-Tab icon size at 100% scaling; other sizes follow the DPI.
    const SMALL_SIZE: f32 = 16.0;
    /// Taskbar icon size at 100% scaling.
    const BIG_SIZE: f32 = 32.0;

    pub fn apply(window: &impl HasWindowHandle) -> bool {
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return false;
        };
        let hwnd = win32.hwnd.get() as *mut c_void;

        // SAFETY: `hwnd` belongs to the live Slint window, and the icon handles
        // are owned by the module's resource section, so neither needs freeing.
        unsafe {
            let module = GetModuleHandleW(ptr::null());
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let small = scaled_size(SMALL_SIZE, scale);
            let big = scaled_size(BIG_SIZE, scale);

            // The shell asks for ICON_SMALL2 when the window is scaled down
            // again, so set all three variants.
            let small_icon = load_icon(module, small);
            let big_icon = load_icon(module, big);
            if small_icon.is_null() && big_icon.is_null() {
                // No icon resource (for example a build without the Windows
                // SDK): keep whatever Slint installed.
                return false;
            }
            set_icon(hwnd, small_icon, ICON_SMALL);
            set_icon(hwnd, small_icon, ICON_SMALL2);
            set_icon(hwnd, big_icon, ICON_BIG);
        }
        true
    }

    fn scaled_size(base: f32, scale: f32) -> i32 {
        (base * scale).round().max(1.0) as i32
    }

    /// Load the icon resource entry closest to `size`.
    ///
    /// SAFETY: `module` must be a valid module handle.
    unsafe fn load_icon(module: *mut c_void, size: i32) -> *mut c_void {
        unsafe {
            LoadImageW(
                module,
                ICON_RESOURCE_ID as *const u16,
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        }
    }

    /// Assign an icon handle to one `WM_SETICON` slot.
    ///
    /// SAFETY: `hwnd` must be a live window; `icon` may be null.
    unsafe fn set_icon(hwnd: *mut c_void, icon: *mut c_void, kind: u32) {
        if icon.is_null() {
            return;
        }
        unsafe {
            SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
        }
    }
}
