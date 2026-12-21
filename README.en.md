# ChainNote

[简体中文](README.md) | **English**

ChainNote is a local-first Markdown desktop editor that edits UTF-8 Markdown files directly. Each tab offers two modes, Wysiwyg ("Rendered") and Source, with no browser engine and no cloud service.

- Local-first: documents always stay local; no uploads, telemetry, or background network requests.
- Native desktop: Windows 11 (amd64) and Debian 13 (amd64, KDE Plasma 6 / Wayland).
- Safe by default: raw HTML is shown only as editable plain text—nothing is rendered, no scripts run, and no remote images or other resources are loaded.

## Screenshots

| Rendered view | Source view |
| --- | --- |
| ![Rendered view](doc/assets/screenshot-wysiwyg.png) | ![Source view](doc/assets/screenshot-source.png) |

## Core features

- Local-first, native rendering: edit Markdown directly with Wysiwyg/Source switching per tab; raw HTML stays editable plain text and is never rendered, executed, or used to load remote resources.
- Large documents stay usable: both modes load only content near the viewport, long documents are never truncated, and find, copy, undo, and redo act on the whole document.
- Legacy-encoding read-only view: UTF-16, GBK/GB18030, Big5, Shift_JIS, and other legacy text encodings are detected and shown read-only in Source, with a manual display-encoding switch that never changes the original file bytes.
- Node mode: files and folders are expandable nodes and folders can be notes themselves; adding the first child to a file arranges it into a folder node, and the child panel lists direct children with opening summaries.

See the [user guide](doc/user-guide.md) for features and operations, and [known limitations](doc/known-limitations.md) for behavior boundaries.

## Quick start

1. Download the portable package for your platform from Releases and extract it; on Debian, run `./install-desktop.sh` from the package first if you want a Dock/taskbar icon.
2. Launch `chainnote.exe` (Windows) or `chainnote` (Debian), then open or create a Markdown file or open a local folder.
3. Switch between `Wysiwyg` and `Source` in a tab and use find/replace, formatting shortcuts, or Settings; see the [user guide](doc/user-guide.md) for full instructions, shortcuts, and UI details.

## Run from source

Requires the Rust toolchain pinned by `rust-toolchain.toml` (MSRV in `Cargo.toml`). Windows 11 needs MSVC Build Tools; Debian 13 needs Slint's system libraries. Build environment, quality gates, and repository layout are in `doc/development.md`; layering rules are in `AGENTS.md`.

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

## Settings and data

Settings live in the user configuration directory and contain no document text or full document paths; sessions and crash-recovery drafts also live in the user data directory, never in the program directory. See section 10 of the [user guide](doc/user-guide.md) for available settings, per-platform paths, and error handling.

## Known limitations

See [known limitations](doc/known-limitations.md) for the full list of behavior boundaries.

## Documentation

User documentation shipped with the portable package (available offline):

- [User guide](doc/user-guide.md): UI, operations, shortcuts, tables, images, sessions, folders, and settings.
- [Known limitations](doc/known-limitations.md): behavior boundaries and unimplemented capabilities.
- [Release notes](doc/release.md): portable packages, packaging, icons, versioning, license, upgrade, and rollback.
- [Changelog](CHANGELOG.md), [third-party notices](THIRD_PARTY_NOTICES.md), [license](LICENSE).

## Feedback and license

Report issues in the source repository's Issues tracker and include your OS version, ChainNote version, reproduction steps, and shareable sample files; do not attach sensitive document contents.

ChainNote is released under **GPL-3.0-only**; see the [license](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).
