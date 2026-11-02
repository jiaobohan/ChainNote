slint::include_modules!();

mod ui_bridge;

fn main() -> Result<(), slint::PlatformError> {
    let initial_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    ui_bridge::run(initial_path)
}
