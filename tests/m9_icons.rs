//! M9 packaged icon checks.
//!
//! Windows embeds the icon in the executable, but Wayland/X11 panels resolve it
//! through `chainnote.desktop` and the icon theme, so the committed PNG set, the
//! `.ico` and the desktop entry must stay in sync. Everything here is headless
//! and reads committed files only.

use std::fs;
use std::path::{Path, PathBuf};

const SIZES_MANIFEST: &str = "packaging/icons/sizes.txt";

/// Independent reference for the manifest (AGENTS.md §4 allows a deliberately
/// small test-only reimplementation): a typo that drops a size from
/// `sizes.txt` must fail here instead of silently shrinking the shipped set.
const EXPECTED_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn manifest_sizes() -> Vec<u32> {
    read_text(SIZES_MANIFEST)
        .split_whitespace()
        .map(|value| {
            value
                .parse::<u32>()
                .unwrap_or_else(|_| panic!("{SIZES_MANIFEST}: '{value}' is not a size"))
        })
        .collect()
}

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
fn icon_size_manifest_is_the_expected_set() {
    assert_eq!(manifest_sizes(), EXPECTED_SIZES);
}

#[test]
fn theme_pngs_are_rendered_at_their_own_size() {
    for size in manifest_sizes() {
        let path = format!("packaging/icons/{size}.png");
        let (width, height) = png_size(&read(&path));
        assert_eq!((width, height), (size, size), "{path} has the wrong size");
    }
}

#[test]
fn windows_icon_contains_every_size() {
    assert_eq!(
        ico_sizes(&read("packaging/windows/chainnote.ico")),
        manifest_sizes()
    );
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

#[test]
fn linux_package_reads_the_icon_size_manifest() {
    let script = read_text("scripts/package-linux.sh");
    assert!(
        script.contains("packaging/icons/sizes.txt"),
        "package-linux.sh must read the shared icon size manifest"
    );
    assert!(
        !script.contains("icon_sizes=("),
        "icon sizes must come from packaging/icons/sizes.txt, not a second literal list"
    );
    assert!(
        script.contains("hicolor/${size}x${size}/apps"),
        "the staging loop must use a per-size hicolor directory"
    );
}

#[test]
fn linux_package_verifies_the_archive_before_publishing() {
    let script = read_text("scripts/package-linux.sh");
    for path in [
        "chainnote",
        "install-desktop.sh",
        "uninstall-desktop.sh",
        "desktop-integration.sh",
        "share/applications/chainnote.desktop",
        "share/icons/hicolor/scalable/apps/chainnote.svg",
    ] {
        assert!(
            script.contains(&format!("\"$package/{path}\"")),
            "the archive self-check must require {path}"
        );
    }
    // Shipped documents come from packaging/docs.txt (shared with the Windows
    // packager and tests/m9_package_docs.rs), not from a second literal list.
    assert!(
        script.contains("required+=(\"$package/$document\")"),
        "the archive self-check must require every packaging/docs.txt entry"
    );
    assert!(
        script.contains("\"$package/share/icons/hicolor/${size}x${size}/apps/chainnote.png\""),
        "the archive self-check must require every manifest size"
    );
    assert!(
        script.contains("tar tzf \"$archive\""),
        "the archive self-check must read the produced archive"
    );
}

#[test]
fn linux_package_stages_into_a_temporary_directory() {
    let script = read_text("scripts/package-linux.sh");
    assert!(
        script.contains("mktemp -d \"$out/.staging."),
        "staging must happen in a temporary directory so a failed run cannot publish a partial folder"
    );
    assert!(
        script.contains("trap cleanup EXIT"),
        "the temporary staging directory must be removed on failure"
    );
    assert!(
        !script.contains("rm -rf \"$stage\"\n"),
        "the release folder must not be deleted in place any more"
    );
}

#[test]
fn packaged_installer_mirrors_the_shipped_icon_tree() {
    let installer = read_text("packaging/linux/install-desktop.sh");
    assert!(
        !installer.contains("sizes=("),
        "the installer must mirror the shipped tree, not a second literal list"
    );
    assert!(
        installer.contains("find \"$source_icons\""),
        "the installer must walk the icons shipped in the package"
    );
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
        installer.contains("desktop-integration.sh"),
        "the packaged installer must reuse the shared locking/atomic helpers"
    );
    assert!(
        read_text("scripts/package-linux.sh").contains(
            "install -m 0755 packaging/linux/install-desktop.sh \"$stage/install-desktop.sh\""
        ),
        "package-linux.sh must stage the desktop installer"
    );
}

#[test]
fn desktop_installers_share_locking_and_atomic_writes() {
    let helper = read_text("packaging/linux/desktop-integration.sh");
    assert!(
        helper.contains("flock --nonblock"),
        "a second install must fail fast instead of repeating the running install"
    );
    assert!(
        helper.contains("flock --timeout"),
        "--wait must still be able to queue behind the running install"
    );
    assert!(
        helper.contains(".chainnote-desktop.lock"),
        "both installers must use the same lock file"
    );
    assert!(
        helper.contains("mktemp \"$directory/.") && helper.contains("mv -f -- \"$temp\""),
        "installed files must be staged as a temp file and renamed into place"
    );
    assert!(
        helper.contains("chainnote_remove_desktop_files"),
        "the uninstall sweep must live in the shared helper too"
    );
    for installer in [
        "packaging/linux/install-desktop.sh",
        "scripts/install-linux-dev.sh",
    ] {
        let script = read_text(installer);
        assert!(
            script.contains("chainnote_acquire_lock"),
            "{installer} must take the shared lock"
        );
        assert!(
            script.contains("chainnote_atomic_write")
                || script.contains("chainnote_atomic_install"),
            "{installer} must write through the shared atomic helper"
        );
        assert!(
            script.contains("--wait") && script.contains("lock_mode"),
            "{installer} must pass the fail-fast/--wait mode to the shared lock"
        );
    }
    assert!(
        read_text("scripts/package-linux.sh").contains(
            "install -m 0644 packaging/linux/desktop-integration.sh \"$stage/desktop-integration.sh\""
        ),
        "the portable package must ship the shared helper next to the installer"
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
fn dev_installer_uses_the_same_icons_and_desktop_template() {
    let script = read_text("scripts/install-linux-dev.sh");
    assert!(
        script.contains("packaging/icons/sizes.txt"),
        "the dev installer must read the shared icon size manifest"
    );
    assert!(script.contains("packaging/icons/$size.png"));
    assert!(
        script.contains("packaging/linux/chainnote.desktop"),
        "the dev entry must derive from the packaged desktop file"
    );
}
