//! Repository hygiene guards for source comments.
//!
//! `AGENTS.md` forbids documentation, evidence and code comments from pointing
//! at files outside the repository or at machine-specific absolute paths.
//! `m9_package_docs` already guards `doc/`, README, CHANGELOG and AGENTS; this
//! suite covers Rust comments so a build recipe or debugging note cannot
//! silently regain a local path. Synthetic drive examples and platform
//! descriptions such as `~/.Trash` remain valid: only machine/user-specific
//! roots are rejected.

use std::fs;
use std::path::{Path, PathBuf};

/// Whether a source line starts a Rust line/block comment.
fn is_comment_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with("*/")
        || trimmed.starts_with('*')
}

/// Whether `line` contains `needle`, ignoring Unix-root suffixes that are part
/// of a Windows drive example.
fn references_machine_path(line: &str, needle: &str) -> bool {
    if !needle.starts_with('/') {
        return line.contains(needle);
    }
    let mut search = 0;
    while let Some(offset) = line[search..].find(needle) {
        let at = search + offset;
        let is_drive_subpath = at >= 2
            && line.as_bytes()[at - 1] == b':'
            && line.as_bytes()[at - 2].is_ascii_alphabetic();
        if !is_drive_subpath {
            return true;
        }
        search = at + needle.len();
    }
    false
}

fn collect_rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn source_comments_do_not_reference_machine_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for directory in ["src", "tests", "examples"] {
        collect_rust_files(&root.join(directory), &mut files);
    }
    files.push(root.join("build.rs"));

    // Machine/user-specific roots only. Generic examples (`C:\tmp`), Unix
    // binaries (`/bin/false`) and platform descriptions (`~/.Trash`) are not
    // references to files outside this repository.
    let forbidden = [
        "C:\\Users\\",
        "C:/Users/",
        "D:\\Code\\",
        "D:/Code/",
        "AppData\\",
        "AppData/",
        "%USERPROFILE%",
        "/home/",
        "/Users/",
        "/root/",
        "/tmp/",
        "/var/tmp/",
    ];

    for path in files {
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let relative = path.strip_prefix(root).unwrap_or(&path);
        for (index, line) in text.lines().enumerate() {
            if !is_comment_line(line) {
                continue;
            }
            for needle in forbidden {
                assert!(
                    !references_machine_path(line, needle),
                    "{}:{} comment references a machine path: {needle}",
                    relative.display(),
                    index + 1
                );
            }
        }
    }
}
