//! Packaged documentation checks.
//!
//! Portable packages ship `AGENTS.md` and the complete `doc/` tree. Keep the
//! README's relative links inside that set so every link works offline.

use std::fs;
use std::path::{Path, PathBuf};

const PACKAGED_ROOT_DOCS: [&str; 5] = [
    "README.md",
    "LICENSE",
    "CHANGELOG.md",
    "THIRD_PARTY_NOTICES.md",
    "AGENTS.md",
];

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_text(relative: &str) -> String {
    fs::read_to_string(repo_path(relative))
        .unwrap_or_else(|error| panic!("cannot read {relative}: {error}"))
}

/// Relative link targets in a Markdown document, with anchors and external
/// URLs removed.
fn relative_targets(text: &str) -> Vec<&str> {
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find("](") {
        rest = &rest[index + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = &rest[..end];
        rest = &rest[end + 1..];
        if target.is_empty()
            || target.starts_with('#')
            || target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with("mailto:")
        {
            continue;
        }
        targets.push(target.split('#').next().unwrap_or(""));
    }
    targets
}

/// All regular files under `dir`, recursively.
fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else {
            files.push(path);
        }
    }
}

#[test]
fn docs_do_not_reference_paths_outside_the_repository() {
    let mut files = Vec::new();
    collect_files(&repo_path("doc"), &mut files);
    for name in ["README.md", "README.en.md", "CHANGELOG.md", "AGENTS.md"] {
        files.push(repo_path(name));
    }
    // Evidence logs may contain generic placeholders (<repo>, <temp>, <home>),
    // but never a machine-specific absolute path or a user-home path.
    let forbidden = [
        r"D:\",
        r"C:\",
        "/home/",
        "/Users/",
        "/tmp/",
        "/var/tmp/",
        r"\Users\",
        r"AppData\",
    ];
    let text_extensions = [
        "md", "txt", "json", "toml", "yml", "yaml", "sh", "ps1", "slint",
    ];
    for path in files {
        let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
            continue;
        };
        if !text_extensions.contains(&extension) {
            continue;
        }
        let bytes = fs::read(&path).expect("read doc");
        let text = String::from_utf8_lossy(&bytes);
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "{} references a path outside the repository: {needle}",
                path.display()
            );
        }
    }
}

#[test]
fn readme_links_point_to_packaged_docs() {
    let readme = read_text("README.md");
    let mut checked = 0;
    for target in relative_targets(&readme) {
        if target.is_empty() {
            continue;
        }
        assert!(
            PACKAGED_ROOT_DOCS.contains(&target) || target.starts_with("doc/"),
            "README link points outside the packaged documentation: {target}"
        );
        assert!(
            repo_path(target).exists(),
            "README link target does not exist: {target}"
        );
        checked += 1;
    }
    assert!(checked > 0, "expected at least one relative README link");
}

#[test]
fn packagers_stage_the_full_doc_tree() {
    let linux = read_text("scripts/package-linux.sh");
    assert!(linux.contains("cp -a doc \"$stage/\""));
    assert!(linux.contains("install -m 0644 AGENTS.md \"$stage/AGENTS.md\""));

    let windows = read_text("scripts/package-windows.ps1");
    assert!(
        windows
            .contains("Copy-Item -Recurse -Path $docs -Destination (Join-Path $stageDir \"doc\")")
    );
    assert!(windows.contains("Copy-Item $agents (Join-Path $stageDir \"AGENTS.md\")"));
}

/// `Compress-Archive` in Windows PowerShell 5.1 writes `\`-separated entry names,
/// which the archive self-check rejects (APPNOTE 4.4.17 wants `/`). Keep the
/// packager building the zip entry by entry instead of calling it again.
#[test]
fn windows_packager_writes_spec_compliant_zip_entries() {
    let windows = read_text("scripts/package-windows.ps1");
    assert!(
        !windows.contains("Compress-Archive -Path"),
        "Compress-Archive writes '\\' entry separators in Windows PowerShell 5.1"
    );
    assert!(windows.contains("[System.IO.Compression.ZipArchive]::new("));
    assert!(windows.contains(".Replace('\\', '/')"));
    assert!(windows.contains(r"$_.Contains('\')"));
}
