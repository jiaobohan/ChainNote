# ChainNote

[简体中文](README.md) | English

> Chinese is the primary documentation language for this project; this English README is secondary.

ChainNote is a local-first Markdown desktop editor built with Rust and Slint.

Current implementation status:

- **M0** project baseline: static Slint shell, quality gates and local verification scripts.
- **M1** document core and file service: UTF-8 reading, BOM/line-ending handling, dirty
  revisions, line/column indexing and atomic saves. Headless tests pass on the current
  Windows development machine.
- **M0-M5** are complete on Windows. The M5 split preview panel was removed on
  2026-11-07; `core::markdown` remains shared with WYSIWYG and document statistics.
  **M5.5 WYSIWYG prototype** is complete, including
  manual Microsoft Pinyin candidate-window/composition verification; see
  `doc/evidence/M5.5/`.
- **W1 WYSIWYG MVP** is complete and accepted: per-page `Wysiwyg`/`Source`
  switching, caret-near marker visibility, formatting/link transactions, read-only
  HTML placeholders, hidden IME input bridge, search, undo and 1 MB
  performance path. Automated gates, Windows GUI smoke and real Microsoft Pinyin
  verification pass. Later Wysiwyg interaction enhancements add clickable task
  checkboxes, Markdown-source copy/cut, quote continuation/exit and per-level quote bars.
  See `doc/evidence/W1/`;
  M7 navigation/formatting is also complete and accepted.
- **S1 Source virtualization (implemented, pending acceptance)**: Source now reuses
  the Wysiwyg `ListView`/lazy row model/hidden IME bridge, removes the 500-line
  window notice, and supports full-document selection/copy, cross-row drag,
  soft wrap, search, undo and mode switching. Real Microsoft Pinyin verification
  remains pending. See `doc/evidence/S1-virtual-source/`.
- **P7 local image display (first stage implemented, pending acceptance)**: a
  standalone `![alt](local.png)` block and image-only lines folded into an
  adjacent paragraph render a thumbnail at a fixed 180 px row height, resolved
  against the Markdown file's directory or an absolute local path (Windows
  backslash paths keep their raw source spelling when CommonMark decoding would
  eat a separator). Image rows use the editor background without a readonly
  warning bar; clicking one reveals its raw Markdown source until the caret
  leaves, and that line is directly editable in Wysiwyg. Remote,
  `data:`, `file:`, UNC and device paths are rejected; missing/undecodable images
  fall back to an alt placeholder. Inline images, natural sizing, refresh and
  insertion remain future work. See `doc/evidence/P7-local-images/`.
- **W3 Wysiwyg table rendering** is implemented (pending acceptance): GFM tables
  render as a light grid with a transparent header, 30 px rows, alignment and
  inline styles. With word wrap on, each overflowing table owns a bottom
  horizontal scrollbar and offset; dragging the bar or a horizontal/Shift+wheel
  pans only that table. Hovering the right edge shows `+` (add column) and
  hovering the blank line below shows `+` (add row); both are one undoable
  transaction and preserve quote/list prefixes. Cells are directly editable in
  Wysiwyg with
  caret/selection/IME, Tab/Enter/arrow navigation and automatic `|` escaping;
  Source still edits the raw Markdown.
  See `doc/evidence/W3-table-rendering/`.
- **W4 read-only preview** is implemented and awaits Windows GUI acceptance:
  a per-tab lock button in the breadcrumb bar. In Wysiwyg, clicking or selecting
  Markdown syntax no longer reveals raw source; images keep their thumbnail/
  placeholder, table cells keep rendered inline styles, and the add-row/add-column
  `+` strips are hidden. Typing, formatting, links, tasks, table structure commands,
  undo and redo are rejected. Turning read-only off restores editing, caret-near
  marker reveal and the existing undo history; the status bar shows “只读”. See
  `doc/evidence/W4-read-only-preview/`.
- **M8** tabs, recent files and session/crash recovery are complete: independent
  per-tab document/history/cursor/mode/scroll, tab strip and shortcuts, recent
  files, atomic session restore, dirty-tab recovery snapshots with restore/discard
  and 7-day cleanup, and multi-file CLI opening. Windows smoke includes forced-kill
  recovery without overwriting the original file; see `doc/evidence/M8/`.
- **M8.5** UI polish and mouse cursors are complete: `ui/theme.slint` and
  `ui/controls.slint` centralize colors, typography, spacing, control states, tooltips
  and cursors; tab drag reordering was added for the cursor matrix; 800×600,
  150%/200% screenshots, cursor probes and 1 MB performance records are in
  `doc/evidence/M8.5/`.
- **M8.6** tab close context menus are implemented and await Windows GUI
  acceptance: right-clicking a tab or its close button offers Close, Close Others,
  Close to the Left, Close to the Right, and Close All. All five commands stay
  visible even when a direction or the single tab makes them no-ops. Right-click keeps the active document
  unchanged. Batch closes reuse the Save/Discard/Cancel flow and remove tabs only
  after every decision; Close All keeps the window open with one blank Untitled
  tab. See `doc/evidence/M8.6-tab-close-menu/`.
- **M9** settings/theme/performance/reliability/docs are complete (non-release scope):
  versioned `config.json`, light/dark/system themes, configurable font/size/wrap,
  session/recovery toggles, lazy Wysiwyg row model, 10 MB memory optimization,
  proptest invariants and settings fault drills. Evidence: `doc/evidence/M9/`.
  Performance phase 1 (2026-11-15) fixed a quadratic layout scan: 10 MB core
  open (read + parse + layout) is about 0.63 s, a full in-app rebuild about
  0.8 s, and the headless m9 working-set peak is ~250 MB (meets the 300 MB
  target);
  see `doc/evidence/PERF-phase1/`. Phase 2 adds local layout paths for plain
  table-cell text, the first character on a top-level blank line, single-run
  selection replacement and plain paragraph Enter (1 MB table cells ~0.03-0.04 ms,
  10 MB ~0.07-0.08 ms; 1 MB Enter ~2.4-2.8 ms, 10 MB ~26 ms); see
  `doc/evidence/PERF-phase2/`. Phase 3 (2026-11-15) lowers the 10 MB
  working-set peak to ~250 MB, moves recovery serialization off the UI thread,
  caches the find regex, and budgets image cache by decoded bytes; see
  `doc/evidence/PERF-phase3/`. Packaging, CI and three-platform release
  acceptance are deferred per the 2026-11-06 scope change.
- **Obsidian-style UI refresh (2026-11-08)**: persistent activity rail, quieter
  tabs, breadcrumb/action row, contextual formatting bar, overflow menu, a
  writing surface and retuned light/dark palettes; the sidebar uses white raised
  selection cards (tree rows no longer draw folder/file glyphs as of
  2026-11-16), while active tabs, rail buttons and
  format toggles use the same neutral raised treatment. The rail find button
  toggles the find bar open/closed, the find/replace panel only occupies the
  center editor region, the editor scrollbar sits next to the outline pane, and
  dirty tabs use a dot. Evidence:
  `doc/evidence/UI-obsidian-refresh/`.
- **M10** folder sidebar is implemented and awaits Windows GUI acceptance:
  the rail's **Open Folder** button (or `Primary+Shift+K`) opens a local folder,
  while the separate **File Structure** button toggles the left pane and stays
  disabled until a folder is open; the left pane lazily lists
  all visible files (not just Markdown/TXT) using the outline's row height,
  disclosure column, indentation and `+`/`−` markers. Clicking a file opens it as
  UTF-8 text or activates its tab; the active file is highlighted, switching tabs
  keeps the tree's expansion state and scroll position unchanged by default (the
  “Expand tree on tab switch” setting restores ancestor reveal and scrolls to the
  active row), and explicitly opening a file (recent files or the file dialog)
  always reveals its ancestor folders. A locate button next to the tree refresh
  action reveals the active file's ancestors and scrolls to its row regardless of
  the tab-switch setting; if the tab has no node in the current tree, the error
  strip explains why. Tree rows use node titles: lowercase
  `.md`/`.markdown` suffixes are hidden and colliding files fall back to their full
  physical names (ADR-0011). Closing the folder keeps the last root behind a
  one-click
  **Reopen** toolbar button, including after a restart, and the root/visibility are
  restored with the session. Evidence: `doc/evidence/M10/`.
- **M10.5** folder context menus and file operations are implemented and await
  Windows GUI acceptance: file, folder and blank-area menus expose open/open with
  the default app/reveal in the file manager/copy absolute or relative path; folders
  also support new note/folder, rename, and moving the target to the system trash.
  Right-click only sets a context highlight and never opens a file or switches tabs.
  Rename rebases affected tabs and recent files; delete blocks dirty tabs and closes
  clean affected tabs. Evidence: `doc/evidence/M10.5-folder-context-menu/`.
- **M10.6** folder drag-to-move is implemented and awaits Windows GUI acceptance:
  dragging a file or folder row onto a directory, then releasing, opens a move
  confirmation dialog. The source row dims, a floating label follows the pointer,
  and legal folder/root targets are highlighted. Cancel/`Esc` leaves the filesystem
  untouched; confirming moves the item with `fs::rename`. Self/descendant targets,
  the current parent and case-insensitive collisions are rejected. Tabs, recent
  files, session paths and expansion state follow the move while text, history and
  dirty state are preserved. Evidence: `doc/evidence/M10.6-folder-drag-move/`.
- **M6** source highlighting is cancelled.
- Cross-platform CI gating is temporarily deferred (scope change 2026-11-02). Run the
  quality gates locally during development; packaging/CI and three-platform build/test
  verification are deferred (scope change 2026-11-06), reusing `scripts/check.*` when restored.

## Requirements

Common:

- Rust **1.99.1** (pinned in `rust-toolchain.toml`)
- `rustfmt` and `clippy` components (`rustup component add rustfmt clippy`)
- Cargo network access to crates.io, or a configured mirror/vendored registry

### Windows 10/11 x64

- Visual Studio Build Tools 2019/2022 with the **Desktop development with C++** workload
  (MSVC toolchain and Windows SDK).
- The repository targets `x86_64-pc-windows-msvc`.

### macOS 13+

- Xcode Command Line Tools: `xcode-select --install`.
- Any supported Rust target for Intel or Apple Silicon.

### Ubuntu 22.04/24.04

Install the native libraries used by the Slint backend:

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

## Build and run

```bash
cargo build
cargo run
```

The M0 shell opens a static 1200x800 window (minimum 800x600) with toolbar, source
placeholder and a status bar (the M5 preview placeholder was later removed). All controls are intentionally inactive until M3.

## Settings and themes

Settings live in the platform config directory and never contain document text or
full document paths:

- Windows: `%APPDATA%\ChainNote\config.json`
- macOS: `~/Library/Application Support/ChainNote/config.json`
- Linux: `$XDG_CONFIG_HOME/chainnote/config.json` (or `~/.config/chainnote/config.json`)

Open settings from the toolbar or `Primary+,`. Available: light/dark/system theme,
editor font family and size (10–32, default Maple Mono Normal NL NF CN 16),
word wrap for Source and Wysiwyg, a shared “center with original margins” option
(off by default; when word wrap is on it centers an 860 px column inside the
28 px margins), “expand tree on tab switch” (off by default; reveals ancestors and
scrolls to the active row), session restore and crash-recovery toggles;
`recent.max` (1–50) is config-file only. Invalid values and corrupt/unsupported
files fall back to defaults with a warning. Wysiwyg wraps at the
editor viewport width; wrap points use measured glyph-class advances (ASCII/space/
CJK/emoji/ZWJ/flag/VS16). CJK closing punctuation never starts a wrapped line and
opening punctuation never ends one (local 避头尾; full UAX #14 is deferred because
it would add breaks in URLs, ASCII symbols and Markdown markers). Wrap width follows
the markers currently visible: inactive rows treat hidden markers as zero-width,
while the caret row counts revealed source; a link label stays atomic and a visible
destination may break at the viewport edge. A proportional
editor font shows a dismissible warning;
Source mode remains usable, while arbitrary ZWJ variants, non-monospace fonts and
bold/italic runs remain approximate in Wysiwyg. CJK text without an italic face
uses a muted tint rather than a true oblique; true CJK oblique is tracked as
roadmap P6 (unscheduled). Inline images stay as raw Markdown; standalone local
image blocks render thumbnails (P7 first stage, pending acceptance) whose source
is editable after the caret enters the row; missing/remote images fall back to
placeholders. GFM tables render as a grid with quick row/column
insertion, and cells are editable in Wysiwyg; Source still edits raw Markdown.
HTML entities are not decoded. Wysiwyg copy/cut returns the selected Markdown
source as plain text, completing marker runs around whole visible runs;
partial selections keep their exact source bytes, Source mode keeps exact
source, and rich/HTML clipboard output is not implemented. The row context menu
provides cut/copy/copy-as-plain-text/paste, undo/redo, select-all (table-aware),
find-selected, **Format** (inline/paragraph/list/quote commands) and
**Insert** (link, code block and a new 2×2 table; headings remain in the format
bar and `Primary+1…6`). Links add open/edit/copy-address/remove, rendered tables add
insert-row-below/insert-column-right/delete-row/delete-column/select-table, and
task rows add a checked toggle. Right-clicking outside a selection moves the
caret to the click point first; a click inside the selection preserves it. Plain
text strips Markdown markers, and tables become tab-separated cell text without
the delimiter row.

## Tests and quality gates

Run from the repository root:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

M1-specific checks:

```bash
cargo test --test file_service
cargo test document
cargo test --release --test large_file
```

Convenience scripts run the full gate:

```powershell
# Windows PowerShell
.\scripts\check.ps1
```

```bash
# macOS / Linux
./scripts/check.sh
```

## Offline or mirrored registries

If crates.io is unreachable, configure a Cargo mirror in `~/.cargo/config.toml` (for
example a sparse mirror) or vendor dependencies with `cargo vendor`. Cargo's `http.proxy`
setting can also inherit a stale system proxy; in that case run Cargo with an explicit
proxy or clear the Cargo proxy setting. Do not commit local mirror configuration.

## Versioning

`Cargo.toml` holds the only version number. It feeds the executable's
`VERSIONINFO`, the portable package names and the packaging script's
`ProductVersion` assertion. Bump it with:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 0.2.0
powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 -Check
```

The script rewrites `Cargo.toml`, refreshes `Cargo.lock`, and prints the release
steps (CHANGELOG section, gates, packaging, `vX.Y.Z` tag). Pre-release suffixes
such as `0.2.0-rc.1` are supported: `VERSIONINFO` keeps the suffix in the string
fields and uses `0,2,0,0` numerically. Before 1.0, feature changes bump MINOR and
fixes bump PATCH.

## Distribution (portable packages)

ChainNote is licensed under **GPL-3.0-only**; distributing a binary requires making
the corresponding source available and shipping `THIRD_PARTY_NOTICES.md`. Only
portable packages are produced: a Windows x64 ZIP and a Linux x64 tar.gz (plus an
AppImage when `appimagetool` is available). There is no installer, file
association, code signing, auto-update or macOS package yet; see
[ADR-0009](doc/decisions/ADR-0009-license-and-portable-packages.md).

```powershell
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
```

```bash
scripts/package-linux.sh
```

Both scripts run the quality gates first, stage the executable with
`README.md`, `LICENSE`, `CHANGELOG.md` and `THIRD_PARTY_NOTICES.md`, then write
`dist/ChainNote-<version>-…` archives plus `dist/SHA256SUMS.txt`. The Windows
build uses the static MSVC CRT (no Visual C++ redistributable needed), the GUI
subsystem (no console window) and embeds the icon and version metadata through
`build.rs`. `dist/` is generated output and is not committed.

## Repository layout

```text
build.rs                  slint-build entry point + Windows icon/version resources
packaging/windows/        chainnote.ico and chainnote.rc (icon, VERSIONINFO)
packaging/linux/          chainnote.desktop (icons come from ui/icon.png/.svg)
scripts/package-windows.ps1   Windows x64 portable ZIP + SHA-256
scripts/package-linux.sh      Linux x64 tar.gz/AppImage + SHA-256
scripts/gen-notices.ps1       regenerate THIRD_PARTY_NOTICES.md
scripts/bump-version.ps1      bump the version and refresh Cargo.lock
scripts/gen-icon.ps1          ui/icon.svg -> .ico (exe) and ui/icon.png (window icon)
ui/app-window.slint       M0 static application shell
ui/icon.svg               application icon source (ico/png are generated)
ui/icon.png               256 px bitmap (Slint window icon, Linux icon)
src/main.rs               Slint window bootstrap
src/lib.rs                library surface for headless tests
src/core/                 document model, line index, typed errors (no filesystem/Slint)
src/app/file_service.rs   UTF-8 read, newline/BOM policy, atomic save
src/app/platform/fs.rs    platform-specific atomic replace
tests/                    file-service, document/file and 1 MB round-trip tests
fixtures/files/           byte-exact LF/CRLF/BOM/mixed/invalid-UTF-8 fixtures
doc/                      roadmap, milestone specs, verification and evidence
```

## Platform policy

- Development-time manual UI checks are performed on Windows.
- The `scripts/check.*` gates are portable and can be run on Windows, macOS and Ubuntu.
- Atomic replacement is implemented with `MoveFileExW` on Windows and same-directory
  `rename` plus directory sync on Unix.
- Mixed line endings are normalized to LF on save; this is intentional and recorded in
  the M1 behaviour specification.
- Only UTF-8 input is supported in v0.1. Invalid UTF-8 is rejected with a byte offset and
  never replaced with lossy text.

## Known limitations (M1)

- Mixed or lone-CR files are saved as LF.
- Non-UTF-8 paths are passed through as `PathBuf`/`OsStr`; UI display may be lossy (M3).
- Symlink-specific save behaviour is not guaranteed in v0.1.
- External file modification watching, encoding selection and undo history are out of M1
  scope (M4/M9).
