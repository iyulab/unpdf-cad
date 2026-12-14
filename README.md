# unpdf-cad

A permissive PDF reader for the [uncad-model](https://github.com/iyulab/uncad-model) entity model: a page's paths and text in, a drawing out -- and, beside it, what kind of page it is.

Built as a tool to be handed to an agent, like the other parts of the family. It contains no AI and infers nothing.

## What it does

- **Read a page** of a PDF into the model. Every straight segment of a stroked or filled path becomes a `LINE`; every Bezier segment becomes a `SPLINE` (degree 3, or 2 for a quadratic) through its control points. Every text-showing run becomes one `TEXT`, with the characters the font's own tables name, its place, its size and its direction.
- **Say what each page is**: *vector* (no picture covers the page), *image + text layer* (a picture covers the page and text rides on it), *image* (a picture covers the page and nothing else is on it) or *empty*. The kind is a structural fact: only a covering picture makes a page an image page. Invisible text by itself proves nothing about character recognition -- a vector page may draw its letters as outlines and carry its text as an invisible layer.
- **Mark what is not a fact of the drawing**: the text of an *image + text layer* page is entered as `Origin::Raster` with `Confidence::Low`, on its own layer.
- **Not guess**: a glyph whose character the font does not name is kept as U+FFFD, counted in the page's facts, and lowers the run's confidence. Letters drawn as paths leave no text at all.
- **Report every page's facts** -- kind, size, segment count, text runs, glyphs visible / hidden / unknown, pictures and their cover -- in `Reading::pages` and as `PDF_PAGE` lines in the drawing's diagnostics. A file with optional content (layers) says so (`PDF_OPTIONAL_CONTENT`): what is drawn may differ from what a viewer shows.

Coordinates are the page's own, in points, y up, with the crop box's lower-left corner at the origin and the page's rotation applied. The same bytes give the same drawing, byte for byte.

```rust
let reading = unpdf_cad::read(&std::fs::read("sheet.pdf")?, 1)?; // page 1
for page in &reading.pages {
    println!("{}", unpdf_cad::diagnostic(page));
}
let drawing = reading.drawing; // an uncad_model::CadDatabase
```

## What it is not

- Not a renderer, not a writer, and not a form or annotation reader.
- Not an OCR engine: it never reads a picture. The text a recognition engine wrote is reported as what it is.
- Not a dimension reader: a PDF holds paths and text, not the meaning of a dimension.
- Not a guarantee about hostile files: a damaged or encrypted file is an error that says which (`ReadError`), a file with more pages or a page with more entities than the read allows is `TooManyPages` or `PageTooLarge`, naming the limit (`ReadOptions`, by default `MAX_PAGES` and `MAX_ENTITIES`; `read_with` sets others), and a panic inside the interpreter is `Corrupt`. A caller that must bound time runs the read in a process it can stop.

## Status

0.x. Built on [hayro](https://github.com/LaurenzV/hayro)'s syntax and interpreter crates (Apache-2.0 OR MIT). The minimum supported Rust version is 1.92, the interpreter's.

## License

MIT
