//! M9 packaged icon checks.
//!
//! Windows embeds the icon in the executable, but Wayland/X11 panels resolve it
//! through `chainnote.desktop` and the icon theme, so the committed PNG set, the
//! `.ico` and the desktop entry must stay in sync. Everything here is headless
//! and reads committed files only.

use std::fs;
use std::path::{Path, PathBuf};

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read(relative: &str) -> Vec<u8> {
    fs::read(repo_path(relative)).unwrap_or_else(|error| panic!("cannot read {relative}: {error}"))
}

fn read_text(relative: &str) -> String {
    fs::read_to_string(repo_path(relative))
        .unwrap_or_else(|error| panic!("cannot read {relative}: {error}"))
}

/// Width/height from the PNG IHDR chunk.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() >= 24, "PNG is too short");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG file");
    assert_eq!(&bytes[12..16], b"IHDR", "PNG is missing its IHDR chunk");
    (
        u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
        u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
    )
}

fn ico_sizes(bytes: &[u8]) -> Vec<u32> {
    assert!(bytes.len() >= 6, "ICO is too short");
    assert_eq!(
        u16::from_le_bytes([bytes[2], bytes[3]]),
        1,
        "ICO directory type"
    );
    let count = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    (0..count)
        .map(|index| match bytes[6 + 16 * index] {
            0 => 256,
            dimension => u32::from(dimension),
        })
        .collect()
}

#[test]
fn theme_pngs_are_rendered_at_their_own_size() {
    for size in SIZES {
        let path = format!("packaging/icons/{size}.png");
        let (width, height) = png_size(&read(&path));
        assert_eq!((width, height), (size, size), "{path} has the wrong size");
    }
}

#[test]
fn windows_icon_contains_every_size() {
    assert_eq!(ico_sizes(&read("packaging/windows/chainnote.ico")), SIZES);
}

#[test]
fn slint_window_icon_is_the_packaged_256_entry() {
    assert!(
        read_text("ui/app-window.slint").contains("icon: @image-url(\"icon.png\");"),
        "AppWindow must keep using ui/icon.png"
    );
    assert_eq!(
        read("ui/icon.png"),
        read("packaging/icons/256.png"),
        "ui/icon.png and packaging/icons/256.png must be the same bytes"
    );

    let bytes = read("packaging/windows/chainnote.ico");
    let count = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    let mut payload_256 = None;
    for index in 0..count {
        let entry = &bytes[6 + 16 * index..6 + 16 * (index + 1)];
        if entry[0] != 0 {
            continue;
        }
        let size = usize::try_from(u32::from_le_bytes(entry[8..12].try_into().unwrap())).unwrap();
        let offset =
            usize::try_from(u32::from_le_bytes(entry[12..16].try_into().unwrap())).unwrap();
        payload_256 = Some(&bytes[offset..offset + size]);
    }
    assert_eq!(
        payload_256.expect("the .ico must carry a 256px PNG entry"),
        read("packaging/icons/256.png").as_slice()
    );
}

#[test]
fn desktop_entry_resolves_the_theme_icon() {
    let desktop = read_text("packaging/linux/chainnote.desktop");
    assert!(desktop.contains("\nIcon=chainnote\n"), "missing Icon=");
    assert!(
        desktop.contains("\nStartupWMClass=chainnote\n"),
        "X11 panels need StartupWMClass to group the window"
    );
    assert!(desktop.contains("\nExec=chainnote %F\n"));
}

fn declared_sizes(relative: &str, key: &str) -> Vec<u32> {
    let script = read_text(relative);
    let prefix = format!("{key}=(");
    let line = script
        .lines()
        .find_map(|line| line.trim().strip_prefix(prefix.as_str()))
        .and_then(|line| line.strip_suffix(')'))
        .unwrap_or_else(|| panic!("{relative} must declare {key}"));
    line.split_whitespace()
        .map(|value| value.parse().unwrap())
        .collect()
}

#[test]
fn linux_packages_install_every_icon_size() {
    assert_eq!(
        declared_sizes("scripts/package-linux.sh", "icon_sizes"),
        SIZES,
        "icon_sizes must match build.rs"
    );
    assert!(
        read_text("scripts/package-linux.sh").contains("hicolor/${size}x${size}/apps"),
        "the staging loop must use a per-size hicolor directory"
    );
}

#[test]
fn packaged_installer_rewrites_exec_and_installs_every_size() {
    assert_eq!(
        declared_sizes("packaging/linux/install-desktop.sh", "sizes"),
        SIZES,
        "the packaged installer must install every size"
    );
    let installer = read_text("packaging/linux/install-desktop.sh");
    assert!(
        installer.contains("Exec=\"%s\" %%F"),
        "the packaged installer must rewrite Exec to an absolute path"
    );
    assert!(
        installer.contains("TryExec=%s"),
        "the packaged installer must rewrite TryExec to an absolute path"
    );
    assert!(installer.contains("package_dir/chainnote"));
    assert!(installer.contains("share/icons/hicolor"));
    assert!(installer.contains("--uninstall"));
    assert!(
        read_text("scripts/package-linux.sh").contains(
            "install -m 0755 packaging/linux/install-desktop.sh \"$stage/install-desktop.sh\""
        ),
        "package-linux.sh must stage the desktop installer"
    );
}

#[test]
fn packaged_uninstaller_delegates_to_installer() {
    let uninstaller = read_text("packaging/linux/uninstall-desktop.sh");
    assert!(uninstaller.contains("install-desktop.sh"));
    assert!(uninstaller.contains("--uninstall"));
    assert!(
        read_text("scripts/package-linux.sh").contains(
            "install -m 0755 packaging/linux/uninstall-desktop.sh \"$stage/uninstall-desktop.sh\""
        ),
        "package-linux.sh must stage the standalone uninstaller"
    );
}

#[test]
fn dev_installer_uses_the_same_sizes() {
    assert_eq!(
        declared_sizes("scripts/install-linux-dev.sh", "sizes"),
        SIZES,
        "the dev installer must install every size"
    );
    let script = read_text("scripts/install-linux-dev.sh");
    assert!(script.contains("packaging/icons/$size.png"));
    assert!(script.contains("StartupWMClass=chainnote"));
}
