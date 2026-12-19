//! Packaged documentation checks.
//!
//! Portable packages ship only the user-facing documents listed in
//! `packaging/docs.txt`; the manifest is the single source shared with both
//! packagers. Every relative link in a shipped document must resolve inside
//! that set, so links keep working offline. Developer docs stay in the
//! repository and are referenced by repository path; shipped README links
//! only to files in the manifest.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Manifest of the documents shipped inside the portable package.
const DOC_MANIFEST: &str = include_str!("../packaging/docs.txt");

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_text(relative: &str) -> String {
    fs::read_to_string(repo_path(relative))
        .unwrap_or_else(|error| panic!("cannot read {relative}: {error}"))
}

/// Repository-relative paths listed in `packaging/docs.txt`.
fn shipped_docs() -> Vec<&'static str> {
    DOC_MANIFEST
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// `line` with inline code spans removed: the guides quote
/// `![alt](assets/name.png)` as an example, which is not a link to resolve.
fn without_inline_code(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut index = 0;
    while index < line.len() {
        if line.as_bytes()[index] != b'`' {
            let character = line[index..].chars().next().expect("char boundary");
            out.push(character);
            index += character.len_utf8();
            continue;
        }
        let run = line[index..].chars().take_while(|c| *c == '`').count();
        let delimiter = "`".repeat(run);
        match line[index + run..].find(&delimiter) {
            Some(close) => {
                out.push(' ');
                index += run + close + run;
            }
            None => {
                out.push_str(&delimiter);
                index += run;
            }
        }
    }
    out
}

/// Markdown with fenced code blocks and inline code spans removed, so examples
/// that look like links do not count as links.
fn prose(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        // A fence is a run of one delimiter character; a line that starts with
        // inline code (`` `~~` ``) must not open a block and swallow the rest.
        let marker: String = match trimmed.chars().next() {
            Some(c @ ('`' | '~')) => trimmed.chars().take_while(|ch| *ch == c).collect(),
            _ => String::new(),
        };
        if let Some(open) = &fence {
            if trimmed.starts_with(open.as_str()) {
                fence = None;
            }
            out.push('\n');
            continue;
        }
        if marker.len() >= 3 {
            fence = Some(marker);
            out.push('\n');
            continue;
        }
        out.push_str(&without_inline_code(line));
        out.push('\n');
    }
    out
}

/// Relative link targets in `text`, with anchors and external URLs removed.
fn relative_targets(text: &str) -> Vec<String> {
    let text = prose(text);
    let mut targets = Vec::new();
    let mut rest = text.as_str();
    while let Some(index) = rest.find("](") {
        rest = &rest[index + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].trim();
        rest = &rest[end + 1..];
        if target.is_empty()
            || target.starts_with('#')
            || target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with("mailto:")
        {
            continue;
        }
        let path = target.split('#').next().unwrap_or("");
        if !path.is_empty() {
            targets.push(path.to_string());
        }
    }
    targets
}

/// Normalises `./` and `../` components, or returns `None` when the path is
/// absolute or leaves the repository.
fn normalize(path: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.join("/"))
}

/// Resolves `target` relative to the directory containing `document`.
fn resolve(document: &str, target: &str) -> Option<String> {
    let base = Path::new(document).parent().unwrap_or(Path::new(""));
    normalize(&base.join(target))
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
fn manifest_lists_existing_unique_documents() {
    let documents = shipped_docs();
    assert!(
        !documents.is_empty(),
        "packaging/docs.txt lists no documents"
    );
    assert!(
        documents.is_sorted(),
        "packaging/docs.txt must stay sorted by path"
    );
    for pair in documents.windows(2) {
        assert_ne!(pair[0], pair[1], "packaging/docs.txt repeats {}", pair[0]);
    }
    for document in documents {
        assert!(
            !document.starts_with('/') && !document.contains('\\'),
            "packaging/docs.txt paths must be repository-relative: {document}"
        );
        assert!(
            !document.split('/').any(|part| part == ".."),
            "packaging/docs.txt paths must stay inside the repository: {document}"
        );
        assert!(
            repo_path(document).is_file(),
            "packaging/docs.txt lists a missing file: {document}"
        );
    }
}

#[test]
fn shipped_documents_link_only_to_shipped_documents() {
    let documents = shipped_docs();
    let mut checked = 0;
    for document in &documents {
        if !document.ends_with(".md") {
            continue;
        }
        for target in relative_targets(&read_text(document)) {
            let resolved = resolve(document, &target)
                .unwrap_or_else(|| panic!("{document}: link leaves the repository: {target}"));
            assert!(
                documents.contains(&resolved.as_str()),
                "{document}: link target is not shipped: {target} (resolved {resolved})"
            );
            assert!(
                repo_path(&resolved).is_file(),
                "{document}: link target does not exist: {target}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "expected at least one relative document link");
}

#[test]
fn packagers_stage_the_manifest_documents() {
    let linux = read_text("scripts/package-linux.sh");
    assert!(
        linux.contains("docs_manifest=packaging/docs.txt"),
        "the Linux packager must read packaging/docs.txt"
    );
    assert!(
        linux.contains(r#"install -D -m 0644 "$document" "$stage/$document""#),
        "the Linux packager must stage each manifest document"
    );
    assert!(
        !linux.contains("cp -a doc"),
        "the Linux packager must not copy the whole doc/ tree"
    );
    assert!(
        !linux.contains("$stage/AGENTS.md"),
        "AGENTS.md is a developer document and must not be staged"
    );

    let windows = read_text("scripts/package-windows.ps1");
    assert!(
        windows.contains(r#"Join-Path $repoRoot "packaging/docs.txt""#),
        "the Windows packager must read packaging/docs.txt"
    );
    assert!(
        windows.contains(
            "New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination)"
        ),
        "the Windows packager must stage each manifest document with its directory"
    );
    assert!(
        !windows.contains("Copy-Item -Recurse -Path $docs"),
        "the Windows packager must not copy the whole doc/ tree"
    );
    assert!(
        !windows.contains(r#"$stageDir "AGENTS.md""#),
        "AGENTS.md is a developer document and must not be staged"
    );
}

/// Archives follow HEAD's committer date instead of a hard-coded timestamp.
/// Both packagers must warn about a dirty tree and fall back to the current
/// time when Git is missing or the commit date cannot be read.
#[test]
fn packagers_timestamp_from_head_with_current_time_fallback() {
    let linux = read_text("scripts/package-linux.sh");
    assert!(linux.contains("git log -1 --format=%ct"));
    assert!(linux.contains(r#"--mtime="@$archive_epoch""#));
    assert!(linux.contains("git status --porcelain"));
    assert!(linux.contains("date +%s"));
    assert!(!linux.contains("--mtime='2000-01-01"));

    let windows = read_text("scripts/package-windows.ps1");
    assert!(windows.contains("git log -1 --format=%cI"));
    assert!(windows.contains("-EntryTime $entryTime"));
    assert!(windows.contains("git status --porcelain"));
    assert!(windows.contains("[DateTimeOffset]::Now"));
    assert!(!windows.contains("[datetime]::new(2000, 1, 1"));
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
