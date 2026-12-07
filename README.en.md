# ChainNote

**A local-first Markdown desktop editor — your files stay plain `.md` on disk.**
Switch between rendered and source view per tab, drawn with native controls instead of a
browser engine; no cloud sync, no uploads, no telemetry.

[Download](https://gitee.com/jiaobohan/chain-note/releases) ·
[User guide](doc/user-guide.md) · [Build from source](#build-from-source) ｜ GPL-3.0-only

> Chinese is the primary documentation language; this English README is a compact
> reference and the detailed docs are currently Chinese only.

| Rendered view | Source view |
| --- | --- |
| ![Rendered view](doc/assets/screenshot-wysiwyg.png) | ![Source view](doc/assets/screenshot-source.png) |

## Why ChainNote

- **Your files stay plain `.md`**: open and edit the original UTF-8 file; saves are an
  atomic replace in the same directory, with no import/export and no proprietary format.
- **Rendered or source, one click apart**: Markdown markers show near the caret and hide
  elsewhere; switch to source view when you need exact control.
- **Native rendering, not a WebView**: the UI is drawn with native Slint controls and
  does not embed a browser engine.
- **Portable by design**: run it straight from the extracted folder; settings and session
  live in your user directory, so deleting the folder uninstalls it.

## Quick start

1. Extract and run: `chainnote.exe` on Windows 11, `./chainnote` on Debian 13. You can
   pass `.md` paths as arguments.
2. Start typing: Markdown markers appear on the line with the caret and render once you
   move away.
3. `Ctrl+Shift+E` toggles rendered/source view; each tab keeps its own view.
4. `Ctrl+S` saves atomically, keeps the original line endings and never touches the file
   on failure.

Full shortcut list: [user guide §4](doc/user-guide.md#4-快捷键) (Chinese).

## Features

- **Two views**: each tab switches independently; bold, italic, strikethrough, inline
  code, links, headings, lists, tasks, quotes, code fences, Tab indent, undo/redo and
  find/replace.
- **Tables**: edited as a grid with row/column insertion.
  See [tables](doc/user-guide.md#5-表格) (Chinese).
- **Local links**: relative paths, in-document anchors and cross-file `a.md#heading`
  jump in-app, with heading and path completion while typing a target.
- **Local images**: standalone local images render as thumbnails; pasting image files
  from the file manager copies them into an `assets/` folder next to the document.
  See [images](doc/user-guide.md#6-图片) (Chinese).
- **Workspace**: tabs with drag reordering, batch close, a pinned lock group and optional
  multi-row stacking; lazy folder tree with context menus and drag-to-move; recent
  folders, session and crash recovery.
- **Writing aids**: outline navigation with current-section highlight, word count and
  reading time, read-only preview, light/dark/system themes, font/size and word wrap.
- **Large files**: virtualized line models in both views, covering 1 MB and 10 MB
  documents.
- **UI language**: Simplified Chinese and English; follows the system locale by default
  and applies after restart when switched in settings.

Markdown coverage is a CommonMark/GFM subset with task checkboxes, strikethrough, folded
front matter and `.<folder>.md` folder notes; raw HTML renders as a read-only placeholder
and never executes scripts.

## Download and run

Portable packages, no installation; there is no installer, file association, auto-update
or code signing.

- **Windows 11 amd64**: download the ZIP from
  [Releases](https://gitee.com/jiaobohan/chain-note/releases), extract and run
  `chainnote.exe`. Unsigned downloads trigger a SmartScreen prompt on first run
  ("More info → Run anyway").
- **Debian 13 amd64**: extract the tar.gz and run `./chainnote`, or `chmod +x` the
  AppImage and run it.

The Debian package requires glibc 2.35+ and relies on the system fontconfig/freetype
libraries; file dialogs use xdg-desktop-portal and fail on desktops without a portal.
Run `./install-desktop.sh` once so the dock and task bar can resolve the app icon (re-run
after moving the folder; `./uninstall-desktop.sh` removes it) — see
[user guide §12](doc/user-guide.md#12-debian-13-桌面集成) (Chinese).

Settings, session, recovery drafts and `panic.log` live in your user directory (see
[Settings and data](#settings-and-data)); on Windows 11 uninstalling only means deleting
the program folder. To upgrade, close the app and replace the program folder while
keeping the previous one; see the
[release guide's upgrade and rollback section](doc/release.md#8-升级与回滚) (Chinese).

## Supported systems and versions

| Platform | Version | Status |
| --- | --- | --- |
| Debian Linux | 13 (trixie) x86_64 (amd64) / KDE Plasma 6 Wayland | Supported (current development and acceptance platform) |
| Windows | 11 x86_64 (amd64) | Supported (portable ZIP) |

v1.0 supports only Windows 11 amd64 and Debian 13 amd64
([ADR-0017](doc/decisions/ADR-0017-supported-platforms.md)); other platforms get no
package. The v1.0 feature scope is complete and release wrap-up is in progress — see the
[roadmap](doc/roadmap.md) (Chinese) for per-item status and evidence.

## Settings and data

`config.json` stores settings only — no document text or full document paths:

| Platform | Path |
| --- | --- |
| Windows | `%APPDATA%\ChainNote\config.json` |
| Debian 13 | `$XDG_CONFIG_HOME/chainnote/config.json` (default `~/.config/chainnote/config.json`) |

Open settings from the toolbar or with `Ctrl+,` to configure theme, font/size, word wrap,
centered margins, expand-on-tab-switch, tab stacking, session restore, crash drafts and UI
language. Invalid or newer data falls back to defaults with an error-bar notice, and a
failed settings write never blocks editing. The app sends no telemetry and makes no
automatic network requests; a crash writes `panic.log` with the panic location and
message only.

## Known limitations

- UTF-8 only; invalid UTF-8 reports a byte offset; mixed line endings are saved as LF.
- Accurate caret/selection geometry requires a monospace font; proportional fonts render
  and edit but click and drag positions are not guaranteed.
- No file watcher: external changes are checked on tab switch, reopen and save only.
- Links open in-app and are never handed to the OS opener; explicit `{#id}` and HTML
  anchors are not supported, only heading-generated anchors.
- Only standalone local images render as thumbnails; inline images stay raw Markdown.
- UI language is limited to Simplified Chinese and English.
- No installer, file association, auto-update or code signing.

Full list: [known limitations](doc/known-limitations.md).

## Build from source

Requires Rust **1.99.1** (pinned by `rust-toolchain.toml`, MSRV 1.92). Windows 11 needs
MSVC Build Tools; Debian 13 needs the Slint system libraries — see the
[development guide](doc/development.md).

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

Gates, offline builds, the repository layout and the layering rules live in the
[development guide](doc/development.md) and [AGENTS.md](AGENTS.md).

## Feedback and contributing

- Questions and issues: [Gitee Issues](https://gitee.com/jiaobohan/chain-note/issues)
- Change history: [CHANGELOG.md](CHANGELOG.md)
- Contribution rules, layering and definition of done: [AGENTS.md](AGENTS.md)

## License

ChainNote is released under **GPL-3.0-only** (see [LICENSE](LICENSE)). Binary
distribution must include the corresponding source and keep
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md); Slint is used under its GPLv3 option.

## Documentation map

| Topic | Document |
| --- | --- |
| Features and shortcuts | [User guide](doc/user-guide.md) |
| Known limitations | [Known limitations](doc/known-limitations.md) |
| Packaging, desktop integration, upgrade/rollback | [Release guide](doc/release.md) |

For developers: [ADR index](doc/decisions/README.md) ｜ [roadmap](doc/roadmap.md) and
[evidence index](doc/evidence/README.md) ｜ [delivered milestones](doc/history/delivered.md) ｜
[verification](doc/verification.md)

Portable packages ship the complete `doc/` tree and `AGENTS.md` alongside this README,
`LICENSE`, `CHANGELOG.md` and `THIRD_PARTY_NOTICES.md`, so links work offline.
