# ChainNote

**A local-first Markdown desktop editor.** It edits UTF-8 files on disk directly,
switches between WYSIWYG and source view per tab, and runs as a single window with
multiple tabs — no cloud sync, no uploads, no telemetry.

[Download](https://gitee.com/jiaobohan/chain-note/releases) ·
[User guide](doc/user-guide.md) · [Build from source](#build-from-source) ｜ GPL-3.0-only

> Chinese is the primary documentation language; this English README is a compact
> reference and the detailed docs are currently Chinese only.

![ChainNote workspace: tabs, WYSIWYG rendering and status bar](doc/evidence/UI-crimson-palette/light-workspace.png)

## Why ChainNote

- **Your files stay plain `.md`**: open and edit the original UTF-8 file; saves use an
  atomic replace in the same directory, with no import/export and no proprietary format.
- **WYSIWYG or source, one click apart**: Markdown markers show near the caret and hide
  elsewhere; switch to source view when you need exact control.
- **Native rendering, not a WebView**: the UI is drawn with native Slint controls and
  does not embed a browser engine.
- **Portable by design**: Windows/Linux builds run straight from the extracted folder;
  settings and session live in your user directory. Deleting the folder uninstalls it,
  except that Linux desktop integration is removed with `./uninstall-desktop.sh`.

## Status

| Version | Scope | Status |
| --- | --- | --- |
| v1.0 | M0–M10.9 (incl. M8.5, W1–W4, S1, P7/P9/P10) plus P1/P2 (pending acceptance): single-document editing, Wysiwyg/tables/read-only, tabs/session, folder workspace, settings and release hardening | Features complete; M9 release wrap-up in progress |

Per-milestone status and evidence live in the Chinese [roadmap](doc/roadmap.md).

## Features

- **Two views**: each tab switches between `Wysiwyg` and `Source`; bold, italic,
  strikethrough, inline code, links, headings, lists, tasks, quotes, code fences,
  Tab indent, undo/redo and find/replace.
- **Markdown**: CommonMark/GFM subset; tables edited as a grid with row/column
  insertion; task checkboxes, strikethrough, folded front matter, read-only HTML
  placeholders. Local links open in-app, including heading anchors and cross-file
  fragments; typing `#` in the link dialog or an inline `[text]` destination suggests headings from the current document or the target Markdown file (`notes/a.md#`), and local files/directories while typing a path; non-Markdown files are selectable and open in Source; binary or invalid UTF-8 files report an error. A `(folder)` target maps to the hidden folder note, matching `(folder/.folder.md)`; a setting can show `.<folder>.md` files.
- **Local images**: standalone local images render as thumbnails and can be edited as
  source; pasting image files from the file manager copies them into an `assets/`
  folder next to the document and inserts a relative path.
- **Workspace**: tabs with drag reordering and batch close, recent folders, session and
  crash recovery; lazy folder tree with context menus, drag-to-move and a bottom
  child-node panel.
- **Writing aids**: outline navigation with current-section highlight, word count and
  reading time, read-only preview, light/dark/system themes, font/size and word-wrap
  settings.
- **Large files**: virtualized line models in both Wysiwyg and Source, covering 1 MB
  and 10 MB documents.
- **UI language**: Simplified Chinese and English; follows the system locale by
  default, switchable in settings and applied after restart.

Keyboard shortcuts and UI details: [user guide](doc/user-guide.md).

![Folder tree next to the WYSIWYG editor](doc/evidence/UI-folder-tree-plain-labels/folder-tree-files-light.png)

## Download and run

Packages are **portable**: a Windows x64 ZIP and a Linux x64 tar.gz (plus an optional
AppImage). There is no installer, file association, auto-update or code signing, and no
macOS package yet.

After downloading from [Releases](https://gitee.com/jiaobohan/chain-note/releases):

- **Windows**: extract and run `chainnote.exe`; pass any `.md` path as an argument.
  Unsigned downloads trigger a SmartScreen prompt on first run
  ("More info → Run anyway").
- **Linux**: extract and run `./chainnote`, or `chmod +x` the AppImage and run it.
  The current package is built on Debian 13 and has a hard glibc floor of 2.35
  (the Ubuntu 22.04 baseline); its `GLIBC_2.39` entries are weak symbols that only
  produce a warning on glibc 2.35. Ubuntu 22.04/24.04 have not had a full GUI run
  yet. The package relies on system fontconfig/freetype libraries (normally present
  on desktop installs). File dialogs use
  xdg-desktop-portal and fail on desktops without a portal. The bundled
  `install-desktop.sh` installs the desktop entry and icons under the user data
  directory and points the launcher at the extracted binary, so the dock and task bar
  can resolve the app icon (`uninstall-desktop.sh` removes them; re-run after moving
  the folder).

Settings, session, recovery drafts and `panic.log` live in your user directory (see
[Settings and data](#settings-and-data)); on Windows uninstalling only means deleting
the program folder, while Linux requires `./uninstall-desktop.sh` first if the
desktop entry was installed.

To upgrade, close the app and replace the program folder with the new package while
keeping the previous folder; back up `config.json` and `session.json` first. To roll
back, restore the previous program folder. See the [release guide's upgrade and
rollback section](doc/release.md#8-升级与回滚) (Chinese).

## Supported systems and versions

| Platform | Version | Status |
| --- | --- | --- |
| Debian Linux | 13 (trixie) x86_64 / KDE Plasma 6 Wayland | Supported (current development and acceptance platform) |
| Windows | 11 x64 (Windows 10 not separately verified) | Historically verified; portable ZIP available, not revalidated on the current platform |
| Ubuntu Linux | 22.04/24.04 x86_64 (glibc >= 2.35) | Best-effort, no full GUI validation |
| Debian Linux | 12 (bookworm) x86_64 | Best-effort, not tested |
| macOS | 13+ | Not supported (no package) |
| Other Linux | glibc < 2.35, non-x86_64 | Not supported |

Formal support follows the current Debian 13 development platform; other platforms are best-effort and do not block releases. See the [platform support strategy](doc/README.md#35-跨平台支持策略).

## Build from source

Requires Rust **1.99.1** (pinned by `rust-toolchain.toml`, MSRV 1.92). Windows needs
MSVC Build Tools; Linux needs the Slint system libraries — see the
[development guide](doc/development.md).

```bash
cargo run --release
cargo run --release -- fixtures/markdown/kitchen-sink.md
```

Gates, offline builds and the repository layout are also in the
[development guide](doc/development.md).

## Settings and data

`config.json` contains settings only — no document text or full document paths:

| Platform | Path |
| --- | --- |
| Windows | `%APPDATA%\ChainNote\config.json` |
| macOS | `~/Library/Application Support/ChainNote/config.json` |
| Linux | `$XDG_CONFIG_HOME/chainnote/config.json` (default `~/.config/chainnote/config.json`) |

Open settings from the toolbar or with `Primary+,` to configure theme, font/size, word
wrap, centered margins, expand-on-tab-switch, session restore, crash drafts and UI
language. Invalid or newer data falls back to defaults with an error-bar notice, and a
failed settings write never blocks editing. The app sends no telemetry and makes no
automatic network requests; a crash writes `panic.log` with the panic location and
message only.

## Known limitations

- UTF-8 only; invalid UTF-8 returns a byte offset; mixed line endings are saved as LF.
- Accurate caret/selection geometry requires a monospace font; proportional fonts render
  and edit but click and drag positions are not guaranteed.
- Only standalone local images render as thumbnails; inline images stay raw Markdown.
- Local links open in-app in Wysiwyg, including GitHub-style heading anchors
  (`#heading`) and cross-file fragments (`notes/a.md#heading`). Markdown files open in
  Wysiwyg; other existing files open in Source (binary/invalid UTF-8 reports an error);
  files are never handed to the OS opener. Explicit `{#id}`/HTML anchors are not
  supported.
- No file watcher: external changes are checked on tab switch, reopen and save only.
- UI language is limited to Simplified Chinese and English; file names, paths and
  document content are never translated.
- The current Linux package has a hard glibc floor of 2.35; Ubuntu 22.04/24.04 have
  not had a full GUI run yet.
- No macOS package yet, and no installer, code signing or notarization.

Full list: [known limitations](doc/known-limitations.md).

## Feedback and contributing

- Questions and issues: [Gitee Issues](https://gitee.com/jiaobohan/chain-note/issues)
- Contribution rules, layering and definition of done: [AGENTS.md](AGENTS.md)
- Change history: [CHANGELOG.md](CHANGELOG.md)

## License

ChainNote is released under **GPL-3.0-only** (see [LICENSE](LICENSE)). Binary
distribution must include the corresponding source and keep
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md); Slint is used under its GPLv3 option.

## Documentation map

| Topic | Document |
| --- | --- |
| Features and shortcuts | [User guide](doc/user-guide.md) |
| Milestones and evidence | [Roadmap](doc/roadmap.md) |
| Known limitations | [Known limitations](doc/known-limitations.md) |
| Build environment, commands, layout | [Development guide](doc/development.md) |
| Packaging, release notes, upgrade/rollback and versioning | [Release guide](doc/release.md) |
| Gates and evidence rules | [Verification](doc/verification.md) |

Portable packages ship the complete `doc/` tree and `AGENTS.md` alongside this
README, `LICENSE`, `CHANGELOG.md` and `THIRD_PARTY_NOTICES.md`, so links and
screenshots work offline.
