// Portable release builds have no console to attach to; debug builds keep it so
// `cargo run` still shows diagnostics.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

slint::include_modules!();

mod ui_bridge;

fn main() -> Result<(), slint::PlatformError> {
    chainnote::app::diagnostics::install_panic_hook();
    let paths = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect();
    ui_bridge::run(paths)
}
