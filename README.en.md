# ChainNote

ChainNote is a local-first Markdown desktop editor that edits UTF-8 Markdown files directly. Each tab offers two modes, Wysiwyg ("Rendered") and Source, with no browser engine and no cloud service.

- Local-first: documents always stay local; no uploads, telemetry, or background network requests.
- Native desktop: Windows 11 (amd64) and Debian 13 (amd64, KDE Plasma 6 / Wayland).
- Safe by default: raw HTML is shown only as editable plain text—nothing is rendered, no scripts run, and no remote images or other resources are loaded.

[简体中文](README.md)

## Screenshots

| Rendered view | Source view |
| --- | --- |
| ![Rendered view](doc/assets/screenshot-wysiwyg.png) | ![Source view](doc/assets/screenshot-source.png) |

## Core features

### Large documents stay usable

- Opening, browsing, and editing large documents remains smooth: both Rendered and Source modes load only content near the current screen, large documents are never truncated, and select-all, copy, find, undo, and redo all work across the whole document.
- Find and replace, outline, and heading-anchor jumps move directly to the target and scroll it into view.
- Documents around 10 MB or 20,000 lines remain usable for opening, editing, and scrolling; larger files can still be opened, but no fixed performance limit is promised.

### Node mode: files and folders are both notes

- Files and folders are expandable nodes in the file tree, keeping the hierarchy clear; turn it off in Settings to browse like a system folder tree.
- Every folder is itself a note: click a folder to edit its content, which is stored in a same-name note inside that folder that is hidden from the file tree by default, so it does not mix with ordinary child files.
- Ordinary Markdown files can also have child nodes: the first time you add one, it is automatically arranged into a folder node; the title, text, tabs, and editing state you see stay the same, with no manual migration.
- The child-node panel lists the current note's direct children with a preview of their opening content; drag the divider to adjust its height.

## Quick start

1. Download the portable package for your platform from Releases and extract it; on Debian, run `./install-desktop.sh` from the package first if you want a Dock/taskbar icon.
2. Launch `chainnote.exe` (Windows) or `chainnote` (Debian), then open or create a Markdown file; `Primary+O` opens a file and `Primary+Shift+K` opens a folder.
3. Use `Primary+Shift+E` to switch between `Wysiwyg` and `Source`; `Primary+F` / `Primary+H` for find and replace; `Primary+,` for Settings.
4. See the [user guide](doc/user-guide.md) for full instructions, shortcuts, and UI details.

## Run from source

Requires Rust **1.99.1** (`rust-toolchain.toml` pins it; MSRV 1.92). Windows 11 needs MSVC Build Tools; Debian 13 needs Slint's system libraries. Build environment, quality gates, and repository layout are in `doc/development.md`; layering rules are in `AGENTS.md`.

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

## Settings and data

Settings are stored in the user configuration directory and contain no document text or full document paths; sessions and crash-recovery drafts also live in the user data directory, never in the program directory.

Available settings include UI language, theme, editor font and size, soft wrap, centered writing column, stacked tabs, node mode, show folder notes, session restore, and crash draft recovery.

See the [user guide](doc/user-guide.md) and [release notes](doc/release.md) for per-platform paths, file formats, and error handling.

## Known limitations

- UTF-8 text files only; no encoding picker or automatic transcoding.
- Line-ending style is preserved when possible; files with mixed line endings are normalized to LF on save.
- Outside changes are not watched; refresh manually after external additions or deletions, and external modifications are checked when switching tabs, reopening a file, or saving.
- Raw HTML is shown as plain text only; it is not rendered, scripts do not run, remote resources are not loaded, and HTML entities are not decoded.
- Mouse clicks and selection positioning require a monospaced font; proportional fonts can display and edit, but interaction positioning is not guaranteed to be accurate.
- Collaboration, accounts, cloud sync, plugins, mobile apps, PDF/Word export, math formulas, Mermaid, Wiki links, explicit anchor IDs, and Git integration are not provided.
- See [known limitations](doc/known-limitations.md) for the full list of behavior boundaries.

## Documentation

User documentation shipped with the portable package (available offline):

- [User guide](doc/user-guide.md): UI, operations, shortcuts, tables, images, sessions, folders, and settings.
- [Known limitations](doc/known-limitations.md): behavior boundaries and unimplemented capabilities.
- [Release notes](doc/release.md): portable packages, packaging, icons, versioning, license, upgrade, and rollback.
- [Changelog](CHANGELOG.md), [third-party notices](THIRD_PARTY_NOTICES.md), [license](LICENSE).

## Feedback and license

Report issues in the source repository's Issues tracker and include your OS version, ChainNote version, reproduction steps, and shareable sample files; do not attach sensitive document contents.

ChainNote is released under **GPL-3.0-only**; see the [license](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).
