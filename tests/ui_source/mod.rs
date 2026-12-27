//! Shared test view over the Slint UI sources.

#![allow(dead_code)] // shared by every static UI test crate; not each one uses both helpers.
//!
//! UI static checks used to read only `ui/app-window.slint`. The window is
//! split into region and overlay files, so these tests aggregate every UI
//! source except the dedicated theme and control libraries. Keeping the file
//! set here means moving markup between UI files does not silently weaken a
//! static assertion.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const ROOT: &str = "ui";

/// Aggregate text of all application UI `.slint` files, excluding
/// `theme.slint` and `controls.slint`.
pub fn window() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    SOURCE.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(ROOT);
        let mut files = Vec::new();
        collect(&root, &mut files);
        files.sort();
        files
            .iter()
            .map(|path| {
                let text = fs::read_to_string(path)
                    .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
                let relative = path.strip_prefix(&root).unwrap_or(path);
                let label = relative.to_string_lossy().replace('\\', "/");
                format!("// ui/{label}\n{text}")
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("UI directory entry").path();
        if path.is_dir() {
            collect(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "slint")
        {
            let name = path.file_name().and_then(|name| name.to_str());
            if name != Some("controls.slint") && name != Some("theme.slint") {
                files.push(path);
            }
        }
    }
}

/// Source of one `.slint` file under `ui/` (relative path).
pub fn file(relative: &str) -> &'static str {
    static FILES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let cache = FILES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(source) = map.get(relative) {
        return source;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(ROOT)
        .join(relative);
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let source: &'static str = Box::leak(text.into_boxed_str());
    map.insert(relative.to_owned(), source);
    source
}
