# Changelog

All notable changes to ChainNote are recorded here. The project is pre-1.0; the
version below describes the M9 code-hardening scope. Packaging and three-platform
release acceptance are deferred (2026-11-06 scope change).

## [Unreleased] — M9 code hardening (2026-11-06)

### Added

- Versioned `config.json` settings with atomic writes, corrupt/future-version
  fallback, invalid-value clamping and user-visible warnings.
- Minimal settings dialog (`Primary+,` or the toolbar **设置** button):
  light/dark/system theme, editor font family/size (10–32), word wrap for Source,
  session restore and crash-recovery toggles.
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

- Removed the remaining production `expect` calls in Wysiwyg marker handling.
- Settings/recovery/session failures degrade to defaults or a warning instead of
  blocking startup.

### Known limitations

- Wysiwyg soft wrapping is not implemented; the word-wrap setting applies to
  Source mode.
- Font-family alignment is calibrated for monospace fonts; CJK fallback glyph
  widths and non-monospace fonts are not guaranteed.
- Packaging, signing, three-platform clean-environment acceptance and the Slint
  licence/third-party notice decision remain release follow-ups.
