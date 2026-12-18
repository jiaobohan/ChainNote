//! Version metadata checks shared by local gates and CI.
//!
//! `Cargo.toml` is the single source of truth for the package version. The
//! lockfile entry and the newest released `CHANGELOG.md` heading must agree
//! with it; version bumps update those via `scripts/bump-version.ps1`.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_text(relative: &str) -> String {
    fs::read_to_string(repo_path(relative))
        .unwrap_or_else(|error| panic!("cannot read {relative}: {error}"))
}

fn quoted_value(line: &str, key: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(key)?.trim_start();
    let value = rest.strip_prefix('=')?.trim();
    let value = value.strip_prefix('"')?.strip_suffix('"')?;
    Some(value.to_string())
}

fn package_version() -> String {
    let manifest = read_text("Cargo.toml");
    let mut in_package = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            continue;
        }
        if in_package && let Some(version) = quoted_value(trimmed, "version") {
            return version;
        }
    }
    panic!("Cargo.toml has no [package] version");
}

fn lock_version() -> Option<String> {
    let lock = read_text("Cargo.lock");
    for block in lock.split("[[package]]").skip(1) {
        let mut name = None;
        let mut version = None;
        for line in block.lines() {
            if let Some(value) = quoted_value(line, "name") {
                name = Some(value);
            } else if let Some(value) = quoted_value(line, "version") {
                version = Some(value);
            }
        }
        if name.as_deref() == Some("chainnote") {
            return version;
        }
    }
    None
}

fn changelog_released_versions() -> Vec<String> {
    let changelog = read_text("CHANGELOG.md");
    let mut versions = Vec::new();
    for line in changelog.lines() {
        let Some(rest) = line.strip_prefix("## [") else {
            continue;
        };
        let Some(end) = rest.find(']') else {
            continue;
        };
        let version = &rest[..end];
        if version
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
        {
            versions.push(version.to_string());
        }
    }
    versions
}

#[test]
fn version_metadata_matches_cargo_and_changelog() {
    let manifest = package_version();
    assert_eq!(
        lock_version().as_deref(),
        Some(manifest.as_str()),
        "Cargo.lock must match Cargo.toml version {manifest}"
    );
    let released = changelog_released_versions();
    assert_eq!(
        released.first().map(String::as_str),
        Some(manifest.as_str()),
        "CHANGELOG.md newest released section must match Cargo.toml version {manifest}; add '## [Unreleased]' and run scripts/bump-version.ps1"
    );
}
