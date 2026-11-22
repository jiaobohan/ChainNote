# ChainNote

[简体中文](README.md) | English

> Chinese is the primary documentation language for this project; this English README is
> a compact reference. Detailed user documentation is currently Chinese only.

ChainNote is a local-first Markdown desktop editor built with Rust + Slint. It edits
UTF-8 source files directly, with no cloud service, no document uploads and no telemetry.

## Status

| Slice | Scope | Status |
| --- | --- | --- |
| v0.1 | M0–M5: single-document editing, document/file layer, Markdown parsing | Complete |
| v0.2 | M5.5–M7: WYSIWYG MVP, navigation and writing aids | Complete |
| v1.0 | M8–M10.9, W2/W3/W4/S1: tabs, folders, tables, read-only, release hardening | In progress; some items await GUI/IME verification on the current platform |

Per-milestone status and evidence are tracked in the Chinese
[roadmap](doc/roadmap.md); P7 local images (stage 1 thumbnails/source editing and
stage 2 pasting image files into `assets/`) are implemented and pending acceptance
under the v0.3+ candidate bucket. Recent changes are in
[CHANGELOG.md](CHANGELOG.md). Three-platform CI and M9 packaging/acceptance are
currently deferred; see [known limitations](doc/known-limitations.md) (Chinese).

## Features

- **Editing**: per-tab `Wysiwyg`/`Source` modes; Markdown markers appear near the caret
  and stay hidden elsewhere; inline formatting, links, headings, lists, tasks, quotes,
  code fences, indent, undo/redo, find/replace and Markdown-source clipboard.
- **Markdown**: CommonMark/GFM subset; tables with in-cell editing, row/column
  insertion and deletion, rectangular selection and whole-table operations; task
  checkboxes, strikethrough, folded front matter and read-only HTML placeholders.
- **Local images**: standalone local images render as thumbnails from the document
  directory or an absolute path; clicking the line edits the source. Pasting image
  files copied in the OS file manager copies them into `assets/` next to the
  Markdown file and inserts a relative destination. Remote/unsupported protocols
  and missing images fall back to placeholders.
- **Workspace**: tabs with drag reordering and batch close, recent folders, session and
  crash recovery; lazy folder tree, node context menus, drag-to-move, hidden folder notes
  and a bottom child-node panel.
- **Writing aids**: outline navigation with current-section highlight, word count and
  reading time, read-only preview, light/dark/system themes, font/size/word-wrap
  settings and a status bar.
- **Large files**: virtualized line models for both WYSIWYG and Source, covering 1 MB and
  10 MB editing/layout paths.

Keyboard shortcuts and UI details: [user guide](doc/user-guide.md) (Chinese).

## Quick start

Requirements:

- Rust **1.99.1** toolchain (pinned by `rust-toolchain.toml`), MSRV 1.92, edition 2024
- `rustfmt` and `clippy` (`rustup component add rustfmt clippy`)
- Access to crates.io, or a configured Cargo mirror/vendor directory

**Windows 10/11 x64**: install the “Desktop development with C++” workload from Visual
Studio Build Tools 2019/2022 (MSVC and Windows SDK). Target: `x86_64-pc-windows-msvc`.

**macOS 13+**: install Xcode Command Line Tools (`xcode-select --install`).

**Ubuntu 22.04/24.04**:

```bash
sudo apt-get update
sudo apt-get install -y \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libfontconfig1-dev libfreetype6-dev \
  libx11-dev libxcb1-dev libxi-dev libxcursor-dev \
  libxrandr-dev libxinerama-dev \
  libgl1-mesa-dev libegl1-mesa-dev libwayland-dev \
  pkg-config
```

Build and run:

```bash
cargo build
cargo run

# Use release for performance checks and manual acceptance
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

## Distribution

Portable packages only: Windows x64 ZIP and Linux x64 tar.gz (optional AppImage). There
is no installer, file association, auto-update or code signing; macOS packages are not
produced yet.

```powershell
# Windows: dist/ChainNote-<version>-win-x64/ + .zip + dist/SHA256SUMS.txt
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
```

```bash
# Linux (build on Ubuntu 22.04 for the stated glibc baseline)
scripts/package-linux.sh
SKIP_APPIMAGE=1 scripts/package-linux.sh
```

Both scripts run `scripts/check.*` first, then package `chainnote(.exe)`, `README.md`,
`LICENSE`, `CHANGELOG.md` and `THIRD_PARTY_NOTICES.md`, and emit SHA-256 checksums.
The Windows package uses the static MSVC CRT and needs no Visual C++ runtime.
`dist/` is a build output and is not committed. Portable packages include only this
README, `LICENSE`, `CHANGELOG.md` and `THIRD_PARTY_NOTICES.md`; the full `doc/` tree is
available from the source repository.

ChainNote is released under **GPL-3.0-only** (see `LICENSE`). Binary distribution must
include the corresponding source and `THIRD_PARTY_NOTICES.md`; Slint is used under its
GPLv3 option.

## Settings and data

`config.json` is stored per platform and contains no document text or full document path:

| Platform | Path |
| --- | --- |
| Windows | `%APPDATA%\ChainNote\config.json` |
| macOS | `~/Library/Application Support/ChainNote/config.json` |
| Linux | `$XDG_CONFIG_HOME/chainnote/config.json` (default `~/.config/chainnote/config.json`) |

Settings cover theme, font/size, word wrap, centered margins, expand-on-tab-switch,
session restore and crash drafts. Invalid or newer data falls back to defaults with a
notice. No telemetry and no automatic network requests; `panic.log` contains only the
panic location and message, never document text.

## Known limitations

- UTF-8 only; invalid UTF-8 returns a byte offset; mixed line endings are saved as LF;
  non-UTF-8 path display may be lossy.
- Accurate caret/selection geometry requires a monospace (grid-compatible) font.
  Proportional fonts still render and edit, but click/drag positions are not guaranteed
  and a dismissible warning is shown. CJK punctuation uses a partial line-breaking table
  (full UAX #14 is deferred).
- Only standalone local images render as thumbnails; inline images remain raw Markdown;
  refresh, natural size, clipboard-bitmap/screenshot and drag-and-drop insertion are not
  implemented; pasted files are always copied into a fixed `assets/` folder.
- No file watcher: external changes are checked on tab switch/reopen/save only; external
  additions/deletions need a manual refresh.
- Symlinks are not listed; hidden folder notes are not shown; the tree has no keyboard
  `F2`/`Delete`, multi-select or undo for file operations.
- HTML entities are not decoded; copy/cut produces Markdown plain text, not rich/HTML
  clipboard data.
- macOS/Linux GUI acceptance is incomplete; installers, signing/notarization and macOS
  packages are deferred.

Full list: [doc/known-limitations.md](doc/known-limitations.md) (Chinese).

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release

# All gates at once
./scripts/check.sh        # Windows: .\scripts\check.ps1
```

For manual UI evidence screenshots on the current development platform
(Debian 13 / KDE Wayland):

```bash
# capture the active window after a 2 s delay
./scripts/capture-window.sh doc/evidence/<milestone>/window.png 2000
```

Windows can still use `spikes/capture-window.ps1`.

CI is currently deferred; gates run locally. See [verification](doc/verification.md) and
[AGENTS.md](AGENTS.md) (both Chinese) for evidence rules and contribution constraints.

Versioning: `Cargo.toml` is the single source of truth. Use
`scripts/bump-version.ps1 <version>` and `scripts/bump-version.ps1 -Check`; before 1.0,
feature/behaviour changes bump MINOR and fixes bump PATCH.

## Repository layout

```text
build.rs                  slint-build entry + Windows icon/version resources
packaging/                Windows ico/rc and Linux desktop files
scripts/                  gates, packaging, versioning, icon and notices
ui/                       Slint window, theme, controls and icons
src/core/                 document, history, search, Markdown and WYSIWYG models
src/app/                  controllers, tabs, file service, folder tree, session, settings
src/ui_bridge/            Slint bridge, WYSIWYG layout and input handling
tests/                    core, controller, file, performance and GUI smoke tests
fixtures/                 byte-exact file and Markdown fixtures
examples/, spikes/       manual acceptance tools and prototypes
doc/                      roadmap, verification, ADRs, user docs and evidence
```

## Documentation

- [Roadmap](doc/roadmap.md)
- [Verification and acceptance](doc/verification.md)
- [User guide](doc/user-guide.md)
- [Known limitations](doc/known-limitations.md)
- [Contribution/agent rules](AGENTS.md)
- [Changelog](CHANGELOG.md)
- [License](LICENSE)
