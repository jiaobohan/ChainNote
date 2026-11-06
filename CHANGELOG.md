# Changelog

All notable changes to ChainNote are recorded here. The project is pre-1.0; the
version below describes the M9 code-hardening and W2 soft-wrap scope. Packaging and
three-platform release acceptance are deferred (2026-11-06 scope change).

## [Unreleased] — M9 code hardening + W2 soft wrap (2026-11-06)

### Added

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

### Known limitations

- Soft wrap boundaries use the calibrated monospace cell width; non-monospace
  fonts and CJK fallback glyph widths remain approximate.
- Font-family alignment is calibrated for monospace fonts; CJK fallback glyph
  widths and non-monospace fonts are not guaranteed.
- Packaging, signing, three-platform clean-environment acceptance and the Slint
  licence/third-party notice decision remain release follow-ups.
