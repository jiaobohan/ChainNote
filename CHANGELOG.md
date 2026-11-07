# Changelog

All notable changes to ChainNote are recorded here. The project is pre-1.0; the
version below describes the M9 code-hardening and W2 soft-wrap scope. Packaging and
three-platform release acceptance are deferred (2026-11-06 scope change).

## [Unreleased] — M9 code hardening + W2 soft wrap (2026-11-06)

### Added

- A dismissible warning when the configured editor font is proportional. Hidden
  `Text` probes now measure a narrow `i` run alongside space/`M`, and
  `FontMetrics::looks_monospace()` compares them with the ASCII cell; Source
  mode remains usable with a proportional font.
- Wysiwyg soft wrapping driven by the editor viewport width and the
  `editor.word_wrap` setting. Each source row becomes one or more visual lines;
  caret/selection/hit-test/IME geometry stays byte-exact and Up/Down move across
  visual lines while Home/End stay on the logical source line.
- Resize rewrap without re-parsing Markdown (100 ms debounce); the parsed
  document is not rebuilt when the window or outline width changes. The
  viewport top is re-anchored to its source line after the model reset, so a
  mouse-wheel or session scroll position does not jump back to the caret/top
  (extreme cases may drift by up to one visual line).
- Versioned `config.json` settings with atomic writes, corrupt/future-version
  fallback, invalid-value clamping and user-visible warnings.
- Minimal settings dialog (`Primary+,` or the toolbar **设置** button):
  light/dark/system theme, editor font family/size (10–32), word wrap for Source
  and Wysiwyg, session restore and crash-recovery toggles.
- Light and dark semantic palettes; `system` follows the Slint platform colour
  scheme. Theme switching never edits the document or marks it dirty.
- `tests/m9_settings.rs`, `tests/m9_theme.rs`, `tests/m9_reliability.rs` and
  `tests/m9_performance.rs`.
- Panic log (`panic.log`) in the platform data directory; it records the panic
  location/message only and never document text.
- Static WCAG AA contrast checks for the light/dark palettes.

### Changed

- Wysiwyg plain-text typing/deletion now updates only the edited row and
  notifies the affected Slint rows. It no longer reparses Markdown, rebuilds the
  whole `WysiwygLayout`, or resets the `ListView` model on every keystroke.
  Structural edits (newlines, marker characters, multiline selections,
  formatting commands, undo/redo) keep the full-rebuild path. Release
  benchmark: 1 MB incremental layout p95 0.08 ms (was ~44 ms full rebuild);
  10 MB incremental layout p95 1.9–3.7 ms. Remaining structural/meta/rewrap/
  recovery bottlenecks are recorded in `doc/performance-bottlenecks.md`.
- `Document::replace_range` updates the cached line index and Unicode char count
  incrementally; the status bar no longer rescans the whole document per
  keystroke. Formatting/link commands reuse the layout's cached read-only ranges
  instead of building a second full layout, and the tab model is only reset
  when its visible title/dirty/active state changes.
- Wysiwyg rows use a lazy Slint `Model`; only visible rows are materialized.
- `WysiwygLayout` collects lightweight block/inline spans, releases the parsed
  Markdown document before building rows, and stores exact-size span slices.
  On Windows, a 10 MB document's working-set peak dropped from ~414 MB to
  ~265 MB (release, measured by `tests/m9_performance.rs`).
- `StyledRun` link destinations are shared (`Arc<str>`); recent-file limits are
  configurable (`recent.max`, 1–50).
- `AppButton` participates in Tab focus navigation for keyboard access.
- `Primary+,` opens settings in both Wysiwyg and Source modes.

### Fixed

- Modifier and named keys are no longer inserted as text when a Wysiwyg
  selection is active. Slint reports Shift/ShiftR/CapsLock as control characters
  and function keys as private-use key codes; the fallback replaced the selection
  with `U+0010` (a tofu box) when Shift was tapped. Only committed text now
  replaces a selection.
- Plain Left/Right now collapse a Wysiwyg selection to its edges: Left moves to
  the first selected character and Right to the right of the last one, whether
  the mouse or Shift+arrow created the selection. Previously the arrow moved one
  character from the focus end, so both selection directions collapsed
  differently.
- Wysiwyg mouse selections now highlight every source row they cover. The
  selection segment builder compared global document offsets with row-local
  visual-line bounds, so only the first row of a cross-line selection (and a
  single later row) received a highlight. Bounds are converted to row-local
  once, with regression tests for cross-row, later-row and wrapped selections.
- Wysiwyg font metrics are measured from the configured font instead of a fixed
  monospace cell: ASCII/space/CJK/emoji/ZWJ/flag/VS16 advances come from hidden
  Slint `Text` probes, span widths use Slint's ceiling rule, and the `/28` space
  fudge is removed. This fixes multi-pixel caret/selection drift on emoji/ZWJ
  and CJK lines; Windows screenshots at 14/20 px are in `doc/evidence/W2/`.
- Wysiwyg row text is top-aligned with a fixed `font-size * 0.15` offset
  instead of vertical centering. Slint's centered line box followed the CJK
  fallback ascent, so adding Chinese to a pure-English line moved it down 1 px
  and deleting the Chinese moved it back. Default Cascadia Mono is stable at
  14/20/28 px; fonts with larger fallback metric differences (for example
  Consolas mixed CJK) may still shift and remain part of roadmap P5.
- Wysiwyg edits no longer reset the viewport top: every edit rebuild captures the
  top pixel, restores it after the lazy row model reset, and runs the caret
  visibility pass again after Slint recomputes `content-height`. This removes the
  visible line jump when a wrapped CJK line grows/shrinks under the caret.
- The hidden IME input is only re-focused when it lost focus, so a commit or
  Backspace no longer resets the active composition context on every edit.
- Wysiwyg span and preedit `Text` elements use the row height as their layout
  box, keeping mixed CJK/Latin span baselines stable across commits/deletes.
- Removed the remaining production `expect` calls in Wysiwyg marker handling.
- Settings/recovery/session failures degrade to defaults or a warning instead of
  blocking startup.

### Removed

- The M5 split Markdown preview panel, `PreviewRow` UI model, `preview_model`
  bridge, preview timers/search auto-hide, controller preview cache and
  session `preview_*` fields. The `core::markdown` parser/model remains shared
  with WYSIWYG and document statistics; link confirmation tests moved to
  `tests/link_confirmation.rs`. Old session JSON preview fields are ignored.

### Known limitations

- Soft wrap boundaries use measured glyph-class advances (ASCII/space/CJK/
  emoji/ZWJ/flag/VS16); arbitrary ZWJ variants, non-monospace fonts and
  bold/italic runs still use representative widths.
- Font-family alignment is calibrated for monospace fonts. A proportional font
  shows a dismissible warning and remains approximate in Wysiwyg; Source mode is
  still usable. Full proportional-font layout is tracked as roadmap P5 (unscheduled).
  CJK/emoji widths are measured (see W2 evidence).
- Packaging, signing, three-platform clean-environment acceptance and the Slint
  licence/third-party notice decision remain release follow-ups.
