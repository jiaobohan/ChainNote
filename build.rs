//! Build script: compile the Slint UI, check the committed icon set, and on
//! Windows/MSVC embed the icon and version metadata into the executable.
//!
//! The icon checks keep every platform on the same renders: the Windows `.ico`
//! and `packaging/icons/*.png` must contain exactly the sizes listed in
//! `packaging/icons/sizes.txt` (one shared manifest for `scripts/gen-icon.*`,
//! the packaging scripts and `tests/m9_icons.rs`), and `ui/icon.png` (Slint's
//! window icon) must stay byte-identical to the 256 entry. Missing renders only
//! warn; wrong sizes, stray renders and drift fail the build.
//!
//! Resource embedding is best effort: if `rc.exe` (Windows SDK) is missing or
//! fails, the build continues with a warning instead of breaking. Portable
//! packages are produced by `scripts/package-windows.ps1`, which documents the
//! expected result.

use std::cmp::Ordering;
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

const RESOURCE_SCRIPT: &str = "packaging/windows/chainnote.rc";
const ICON_FILE: &str = "packaging/windows/chainnote.ico";
const ICON_DIR: &str = "packaging/icons";
const WINDOW_ICON: &str = "ui/icon.png";
/// Committed size manifest shared by `scripts/gen-icon.*`,
/// `scripts/package-linux.sh`, `scripts/install-linux-dev.sh` and
/// `tests/m9_icons.rs`. Rendered once per listed size and reused by the Windows
/// `.ico`, the Slint window icon and the Linux hicolor theme.
const ICON_SIZES_FILE: &str = "packaging/icons/sizes.txt";
/// `ui/icon.png` mirrors this entry; Slint has no per-size window icon.
const WINDOW_ICON_SIZE: u32 = 256;

fn main() {
    verify_icon_assets();
    // Slint bundles the `.po` catalogs into the binary. English is the source
    // language and `zh_CN` is the first translation; the app selects the
    // catalog from the persisted language at startup.
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("translations")
        // Keep `.po` msgids context-free. The extractor must be run with
        // `--no-default-translation-context`.
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app-window.slint", config)
        .expect("failed to compile Slint UI");
    embed_windows_resources();
}

/// Check that the committed icon set has not drifted from `ui/icon.svg`.
///
/// Missing files only warn so a source checkout without binary assets still
/// compiles; `tests/m9_icons.rs` makes them a hard test failure.
fn verify_icon_assets() {
    println!("cargo:rerun-if-changed={ICON_DIR}");
    println!("cargo:rerun-if-changed={ICON_SIZES_FILE}");
    println!("cargo:rerun-if-changed={WINDOW_ICON}");

    let sizes = icon_sizes();

    for &size in &sizes {
        let path = format!("{ICON_DIR}/{size}.png");
        let Ok(bytes) = std::fs::read(&path) else {
            println!(
                "cargo:warning={path} missing: the {size}px icon is unavailable to Linux packages"
            );
            continue;
        };
        match png_size(&bytes) {
            Some((width, height)) if width == size && height == size => {}
            Some((width, height)) => {
                panic!("{path}: expected {size}x{size}, found {width}x{height}")
            }
            None => panic!("{path}: not a PNG file"),
        }
    }
    verify_no_stray_renders(&sizes);

    if !sizes.contains(&WINDOW_ICON_SIZE) {
        panic!("{ICON_SIZES_FILE} must list {WINDOW_ICON_SIZE}: {WINDOW_ICON} mirrors that render");
    }
    if let (Ok(window_icon), Ok(packaged)) = (
        std::fs::read(WINDOW_ICON),
        std::fs::read(format!("{ICON_DIR}/{WINDOW_ICON_SIZE}.png")),
    ) && window_icon != packaged
    {
        panic!(
            "{WINDOW_ICON} differs from {ICON_DIR}/{WINDOW_ICON_SIZE}.png: rerun scripts/gen-icon.ps1 or scripts/gen-icon.sh"
        );
    }

    let Ok(icon) = std::fs::read(ICON_FILE) else {
        println!("cargo:warning={ICON_FILE} missing: Windows builds lose the executable icon");
        return;
    };
    let Some(mut found) = ico_sizes(&icon) else {
        panic!("{ICON_FILE}: not a valid icon file");
    };
    found.sort_unstable();
    if found != sizes {
        panic!(
            "{ICON_FILE}: expected sizes {sizes:?}, found {found:?}; rerun scripts/gen-icon.ps1"
        );
    }
}

/// Icon sizes from the committed manifest, ascending.
///
/// Unlike the binary renders, the manifest is a hard build input: a silently
/// shortened list would ship packages whose installer and theme disagree about
/// which sizes exist.
fn icon_sizes() -> Vec<u32> {
    let text = std::fs::read_to_string(ICON_SIZES_FILE)
        .unwrap_or_else(|error| panic!("{ICON_SIZES_FILE}: {error}"));
    let sizes: Vec<u32> = text
        .split_whitespace()
        .map(|value| {
            value
                .parse::<u32>()
                .ok()
                .filter(|size| *size > 0)
                .unwrap_or_else(|| panic!("{ICON_SIZES_FILE}: '{value}' is not a positive size"))
        })
        .collect();
    if sizes.is_empty() {
        panic!("{ICON_SIZES_FILE} lists no icon sizes");
    }
    if sizes.windows(2).any(|pair| pair[0] >= pair[1]) {
        panic!("{ICON_SIZES_FILE}: sizes must be unique and ascending");
    }
    sizes
}

/// Reject `packaging/icons/<n>.png` renders that the manifest does not list, so
/// a stale 512px render cannot sneak into packaged themes.
fn verify_no_stray_renders(sizes: &[u32]) {
    let Ok(entries) = std::fs::read_dir(ICON_DIR) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("png") {
            continue;
        }
        let listed = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse::<u32>().ok())
            .is_some_and(|size| sizes.contains(&size));
        if !listed {
            panic!(
                "{}: not listed in {ICON_SIZES_FILE}; add the size and rerun scripts/gen-icon.sh",
                path.display()
            );
        }
    }
}

/// Dimensions from the PNG IHDR chunk (the first 24 bytes are fixed).
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

/// Sizes in an `.ico` directory; a zero width byte means 256.
fn ico_sizes(bytes: &[u8]) -> Option<Vec<u32>> {
    let header = bytes.get(..6)?;
    if u16::from_le_bytes([header[2], header[3]]) != 1 {
        return None;
    }
    let count = usize::from(u16::from_le_bytes([header[4], header[5]]));
    let directory = bytes.get(6..6 + 16 * count)?;
    for entry in directory.as_chunks::<16>().0 {
        let size = usize::try_from(u32::from_le_bytes(entry[8..12].try_into().ok()?)).ok()?;
        let offset = usize::try_from(u32::from_le_bytes(entry[12..16].try_into().ok()?)).ok()?;
        if offset.checked_add(size)? > bytes.len() {
            return None;
        }
    }
    Some(
        directory
            .as_chunks::<16>()
            .0
            .iter()
            .map(|entry| match entry[0] {
                0 => 256,
                dimension => u32::from(dimension),
            })
            .collect(),
    )
}

fn embed_windows_resources() {
    println!("cargo:rerun-if-changed={RESOURCE_SCRIPT}");
    println!("cargo:rerun-if-changed={ICON_FILE}");
    println!("cargo:rerun-if-env-changed=CHAINNOTE_SKIP_WINDOWS_RESOURCES");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    if env::var_os("CHAINNOTE_SKIP_WINDOWS_RESOURCES").is_some() {
        println!(
            "cargo:warning=CHAINNOTE_SKIP_WINDOWS_RESOURCES set: building without icon/version resources"
        );
        return;
    }
    if !Path::new(ICON_FILE).is_file() {
        println!("cargo:warning={ICON_FILE} missing: building without icon/version resources");
        return;
    }

    let Some(rc) = find_resource_compiler() else {
        println!(
            "cargo:warning=rc.exe not found (Windows SDK): building without icon/version resources"
        );
        return;
    };

    match compile_resources(&rc) {
        Ok(()) => {}
        Err(error) => println!("cargo:warning=resource embedding skipped: {error}"),
    }
}

/// Compile the resource script and pass the resulting `.res` to the linker.
///
/// `rc.exe` is ANSI-based and cannot open paths containing non-ASCII characters,
/// so the script and icon are staged in a temporary directory and referenced
/// relatively. The linker itself receives the UTF-8 path and handles it.
fn compile_resources(rc: &Path) -> Result<(), String> {
    let version = env::var("CARGO_PKG_VERSION").map_err(|error| error.to_string())?;
    // Debug/release and explicit `--target` builds compile this script in
    // parallel, so give each target directory its own staging folder.
    let out_dir = env::var("OUT_DIR").map_err(|error| error.to_string())?;
    let staging = env::temp_dir().join(format!("chainnote-rc-{:08x}", fnv1a(&out_dir)));
    std::fs::create_dir_all(&staging)
        .map_err(|error| format!("cannot create {}: {error}", staging.display()))?;
    std::fs::copy(ICON_FILE, staging.join("chainnote.ico"))
        .map_err(|error| format!("cannot stage {ICON_FILE}: {error}"))?;

    let template = std::fs::read_to_string(RESOURCE_SCRIPT)
        .map_err(|error| format!("cannot read {RESOURCE_SCRIPT}: {error}"))?;
    let script = template
        .replace("@ICON@", "chainnote.ico")
        .replace("@VERSION_COMMA@", &numeric_version(&version))
        .replace("@VERSION@", &version);
    std::fs::write(staging.join("chainnote.rc"), script)
        .map_err(|error| format!("cannot write resource script: {error}"))?;

    let output = Command::new(rc)
        .args(["/nologo", "/fochainnote.res", "chainnote.rc"])
        .current_dir(&staging)
        .output()
        .map_err(|error| format!("cannot run {}: {error}", rc.display()))?;
    if !output.status.success() {
        return Err(format!(
            "rc.exe failed: {}{}",
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let resource_path = staging.join("chainnote.res");
    if !resource_path.is_file() {
        return Err("rc.exe produced no .res file".to_owned());
    }

    println!("cargo:rustc-link-arg={}", resource_path.display());
    Ok(())
}

/// `VERSIONINFO` needs four numeric fields, so `0.2.0-rc.1` becomes `0,2,0,0`.
///
/// The plain `@VERSION@` value keeps the pre-release suffix for the string
/// fields (`FileVersion`, `ProductVersion`).
fn numeric_version(version: &str) -> String {
    let numeric = version.split(['-', '+']).next().unwrap_or(version);
    let mut parts: Vec<u32> = numeric
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    parts.resize(4, 0);
    parts.truncate(4);
    parts
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Stable hash used to keep the staging directory name deterministic.
fn fnv1a(value: &str) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for byte in value.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Locate `rc.exe`: `RC` override, `PATH`, then the newest Windows 10/11 SDK.
fn find_resource_compiler() -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("RC") {
        let candidate = PathBuf::from(explicit);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(from_path) = search_path("rc.exe") {
        return Some(from_path);
    }
    newest_sdk_resource_compiler()
}

fn search_path(exe: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|directory| directory.join(exe))
        .find(|candidate| candidate.is_file())
}

/// Highest `<Kits>\10\bin\<version>\<arch>\rc.exe` (versions sorted numerically).
fn newest_sdk_resource_compiler() -> Option<PathBuf> {
    let kits = env::var_os("ProgramFiles(x86)")
        .or_else(|| env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"))
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let mut versions: Vec<OsString> = std::fs::read_dir(&kits)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().join(arch).join("rc.exe").is_file())
        .map(|entry| entry.file_name())
        .collect();
    versions.sort_by(compare_versions);
    let newest = versions.pop()?;
    Some(kits.join(newest).join(arch).join("rc.exe"))
}

fn compare_versions(left: &OsString, right: &OsString) -> Ordering {
    let parse = |value: &OsString| -> Vec<u64> {
        value
            .to_string_lossy()
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    parse(left).cmp(&parse(right))
}
