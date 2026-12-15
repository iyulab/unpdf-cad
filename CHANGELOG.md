# Changelog

Notable changes to this project are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versioning follows
[Semantic Versioning](https://semver.org/). While the version is 0.x, a breaking change
bumps the minor version.

## [Unreleased]

## [0.2.0] - 2026-12-15

### Added

- `read_with(bytes, page, ReadOptions)`: the same read within limits the caller sets -- `ReadOptions::max_pages` and
  `max_entities`, by default `MAX_PAGES` and `MAX_ENTITIES` (`read` uses the defaults).

### Changed

- `ReadError::TooLarge` is replaced by two errors that say which limit a file passed and by how much:
  `TooManyPages { pages, limit }` and `PageTooLarge { page, entities, limit }` (`entities` is how many the page would
  become). Migration: match the two variants where `TooLarge` was matched.

### Fixed

- Lines, curves and text carry the colour the file paints them with, as `true_color` (`0xRRGGBB`); a pattern or
  shading paint stays by layer. Every entity was by layer before, whatever its colour on the page.

## [0.1.0] - 2026-12-02

### Added

- `read(bytes, page)`: a PDF page as an `uncad_model` drawing -- `LINE` and `SPLINE` for paths, `TEXT` for text-showing runs -- with the facts of every page (`PageFacts`, `PageKind`) and `PDF_PAGE` / `PDF_PAGES` / `PDF_OPTIONAL_CONTENT` diagnostics.
- The text on a page covered by a picture is entered as `Origin::Raster`, `Confidence::Low`, on its own layer.
- A glyph whose character the font does not name is U+FFFD, counted, and lowers the run's confidence.
- `ReadError`: corrupt, encrypted, no pages, page out of range, too large; a panic in the interpreter is `Corrupt`.
- A file that does not end with `%%EOF` is reported (`PDF_TRUNCATED`): it may have been cut short.
- The text of a page covered by a picture is entered invisible whether or not the file shows it: without the picture it would stand alone.
- A page may become at most 400,000 entities (`MAX_ENTITIES`); more is `TooLarge`.

### Changed

- Built on `uncad-model` 0.13.0.
