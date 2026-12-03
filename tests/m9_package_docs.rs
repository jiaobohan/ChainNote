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
