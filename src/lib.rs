//! A permissive PDF reader for the [`uncad_model`] entity model: a page's paths and text in, a drawing
//! out -- and, beside it, what kind of page it is.
//!
//! What it states is only what the file states. A stroked or filled path becomes `LINE` entities and
//! `SPLINE` entities (one per straight segment and per Bezier segment); a text-showing operator becomes one
//! `TEXT` entity, with the characters the font's own tables name. A glyph whose character the font does not
//! name is not guessed at: it is kept as U+FFFD, counted, and the entity's confidence is lowered. A page
//! whose letters are drawn as paths has no text at all, and says so by having none.
//!
//! The kind of a page is a structural fact, not a judgement of quality: a page covered by a picture is an
//! image page, and the text on it -- if any -- is a text layer riding on the picture (what character
//! recognition writes); a page with no covering picture is vector, whether or not its text is visible.
//! Invisible text alone proves nothing about recognition (a vector page may carry its letters as outlines and
//! its text as an invisible layer), so only the covering picture decides.
//!
//! Coordinates are the page's own, in points, y up, with the crop box's lower-left corner at the origin and
//! the page's rotation applied. The same bytes give the same drawing, byte for byte.
//!
//! [`read`] is the whole of it. The facts of every page -- not only the one read -- are in
//! [`Reading::pages`], and in the drawing's diagnostics as lines named `PDF_PAGE` (see [`diagnostic`]).

#![forbid(unsafe_code)]

use std::fmt;

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point};
use hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, Paint, SoftMask,
};
use hayro_interpret::{RectExt, TransformExt};
use hayro_syntax::{LoadPdfError, Pdf};
use uncad_model::model::{
    Confidence, EntityCommon, EntityId, EntityLinetype, LineEntity, Origin, Point3D, Ref,
    SplineEntity, TextEntity,
};
use uncad_model::tables::{BlockRecord, LayerRecord};
use uncad_model::{CadDatabase, Entity};

pub use uncad_model;

/// Layer of a stroked path.
pub const LAYER_STROKE: &str = "PDF-STROKE";
/// Layer of a filled path (a filled shape's outline, a glyph drawn as an outline).
pub const LAYER_FILL: &str = "PDF-FILL";
/// Layer of visible text.
pub const LAYER_TEXT: &str = "PDF-TEXT";
/// Layer of invisible text on a page that is not an image page.
pub const LAYER_TEXT_HIDDEN: &str = "PDF-TEXT-HIDDEN";
/// Layer of the text layer riding on a covering picture (character recognition's product).
pub const LAYER_TEXT_LAYER: &str = "PDF-TEXT-LAYER";

/// The most pages one file may hold, by default, for this reader to answer for them all
/// ([`ReadOptions::max_pages`]).
pub const MAX_PAGES: usize = 1000;
/// The most entities one page may become, by default ([`ReadOptions::max_entities`]).
pub const MAX_ENTITIES: usize = 400_000;

/// The limits one read stays within. A file past a limit is an error that names the limit
/// ([`ReadError::TooManyPages`], [`ReadError::PageTooLarge`]); a caller that knows its files are large
/// and has the memory raises the limit (an entity costs a few hundred bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadOptions {
    /// The most pages the file may hold.
    pub max_pages: usize,
    /// The most entities the page read may become.
    pub max_entities: usize,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions {
            max_pages: MAX_PAGES,
            max_entities: MAX_ENTITIES,
        }
    }
}

impl ReadOptions {
    /// These options with at most `limit` pages.
    pub fn with_max_pages(mut self, limit: usize) -> Self {
        self.max_pages = limit;
        self
    }

    /// These options with at most `limit` entities on the page read.
    pub fn with_max_entities(mut self, limit: usize) -> Self {
        self.max_entities = limit;
        self
    }
}
const MODEL_SPACE: &str = "*Model_Space";
/// A picture this much of the page or more makes it an image page.
const COVER: f64 = 0.5;

/// What a page is, as a fact of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    /// No covering picture, and something drawn or written.
    Vector,
    /// A picture covers the page, and text rides on it.
    ImageWithTextLayer,
    /// A picture covers the page and nothing else is on it.
    Image,
    /// Nothing is drawn.
    Empty,
}

impl PageKind {
    /// The name the diagnostics use.
    pub fn name(self) -> &'static str {
        match self {
            PageKind::Vector => "vector",
            PageKind::ImageWithTextLayer => "image+text-layer",
            PageKind::Image => "image",
            PageKind::Empty => "empty",
        }
    }
}

/// What the file states about one page.
#[derive(Debug, Clone, PartialEq)]
pub struct PageFacts {
    /// 1-based.
    pub number: usize,
    /// Points, rotation applied.
    pub width: f64,
    /// Points, rotation applied.
    pub height: f64,
    pub kind: PageKind,
    /// Straight segments and Bezier segments, together.
    pub segments: usize,
    /// Text-showing runs.
    pub text_runs: usize,
    /// Glyphs drawn.
    pub glyphs_visible: usize,
    /// Glyphs written but not drawn (render mode 3).
    pub glyphs_hidden: usize,
    /// Glyphs, of either kind, whose character the font does not name.
    pub glyphs_unknown: usize,
    /// Pictures.
    pub images: usize,
    /// The largest single picture's share of the page, 0 to 1 and beyond.
    pub image_cover: f64,
}

/// What a read returns.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The page that was read (1-based).
    pub page: usize,
    /// Every page's facts, in page order.
    pub pages: Vec<PageFacts>,
    /// The page as a drawing.
    pub drawing: CadDatabase,
}

/// A file this reader could not read, and why -- a reason a person can be told.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are not a PDF this reader can parse.
    Corrupt,
    /// The file is encrypted and cannot be opened without a password (or by an unsupported method).
    Encrypted,
    /// The file has no pages.
    NoPages,
    /// The page asked for does not exist.
    PageOutOfRange { page: usize, pages: usize },
    /// The file holds more pages than the read allows ([`ReadOptions::max_pages`]).
    TooManyPages { pages: usize, limit: usize },
    /// The page read would become more entities than the read allows ([`ReadOptions::max_entities`]):
    /// `entities` is how many it would become.
    PageTooLarge {
        page: usize,
        entities: usize,
        limit: usize,
    },
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Corrupt => f.write_str("the file is not a PDF this reader can parse"),
            ReadError::Encrypted => f.write_str("the PDF is encrypted"),
            ReadError::NoPages => f.write_str("the PDF has no pages"),
            ReadError::PageOutOfRange { page, pages } => {
                write!(f, "the PDF has {pages} page(s); page {page} does not exist")
            }
            ReadError::TooManyPages { pages, limit } => write!(
                f,
                "the PDF has {pages} pages, more than the {limit} this read allows"
            ),
            ReadError::PageTooLarge {
                page,
                entities,
                limit,
            } => write!(
                f,
                "page {page} would become {entities} entities, more than the {limit} this read allows"
            ),
        }
    }
}

impl std::error::Error for ReadError {}

/// Whether the bytes begin like a PDF (`%PDF-` within the first 1024 bytes, as the format allows).
pub fn is_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).any(|w| w == b"%PDF-")
}

/// Reads page `page` (1-based) of a PDF as a drawing, with the facts of every page.
///
/// A file the interpreter cannot get through without panicking is [`ReadError::Corrupt`]: a malformed file
/// must end as an answer, never as a crash of the caller.
pub fn read(bytes: &[u8], page: usize) -> Result<Reading, ReadError> {
    read_with(bytes, page, ReadOptions::default())
}

/// [`read`] within the limits `options` sets.
pub fn read_with(bytes: &[u8], page: usize, options: ReadOptions) -> Result<Reading, ReadError> {
    std::panic::catch_unwind(|| read_inner(bytes, page, options)).unwrap_or(Err(ReadError::Corrupt))
}

fn read_inner(bytes: &[u8], page: usize, options: ReadOptions) -> Result<Reading, ReadError> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|e| match e {
        LoadPdfError::Decryption(_) => ReadError::Encrypted,
        LoadPdfError::Invalid => ReadError::Corrupt,
    })?;
    let pages = pdf.pages();
    let count = pages.len();
    if count == 0 {
        return Err(ReadError::NoPages);
    }
    if count > options.max_pages {
        return Err(ReadError::TooManyPages {
            pages: count,
            limit: options.max_pages,
        });
    }
    if page == 0 || page > count {
        return Err(ReadError::PageOutOfRange { page, pages: count });
    }

    let mut facts = Vec::with_capacity(count);
    let mut drawing = None;
    for index in 0..count {
        let wanted = index + 1 == page;
        let collected = collect(&pdf, index, wanted, options.max_entities)?;
        if wanted {
            drawing = Some(collected.entities);
        }
        facts.push(collected.facts);
    }
    let entities = drawing.unwrap_or_default();

    // What model space owns is listed twice, as the model lists it: at the top level and under its block.
    let mut tables = uncad_model::Tables::default();
    tables.block_records.insert(
        MODEL_SPACE.to_string(),
        BlockRecord {
            name: MODEL_SPACE.to_string(),
            entities: entities.clone(),
            base_point: Point3D::default(),
            external_reference: None,
        },
    );
    let mut db = CadDatabase {
        entities,
        tables,
        header: Default::default(),
        read_diagnostics: Default::default(),
    };
    for layer in [
        LAYER_STROKE,
        LAYER_FILL,
        LAYER_TEXT,
        LAYER_TEXT_HIDDEN,
        LAYER_TEXT_LAYER,
    ] {
        db.tables.layers.insert(
            layer.to_string(),
            LayerRecord {
                name: layer.to_string(),
                color_index: 7,
                off: false,
                frozen: false,
                locked: false,
                plot: None,
                lineweight: None,
                linetype: Ref::Absent,
            },
        );
    }
    db.read_diagnostics
        .warnings
        .push(format!("PDF_PAGES: {count}"));
    for f in &facts {
        db.read_diagnostics.warnings.push(diagnostic(f));
    }
    if !ends_with_eof(bytes) {
        db.read_diagnostics.warnings.push(
            "PDF_TRUNCATED: the file does not end with %%EOF; it may have been cut short and what is read may be incomplete".to_string(),
        );
    }
    if has_optional_content(&pdf) {
        db.read_diagnostics.warnings.push(
            "PDF_OPTIONAL_CONTENT: the file has optional content (layers); what is drawn may differ from what a viewer shows"
                .to_string(),
        );
    }
    Ok(Reading {
        page,
        pages: facts,
        drawing: db,
    })
}

/// The diagnostics line of a page: `PDF_PAGE <n>: kind=<kind>; size=<w>x<h>; segments=..; ..`, every number
/// an integer or a decimal with at most three places, in a fixed order.
pub fn diagnostic(f: &PageFacts) -> String {
    format!(
        "PDF_PAGE {}: kind={}; size={}x{}; segments={}; text_runs={}; glyphs_visible={}; glyphs_hidden={}; glyphs_unknown={}; images={}; image_cover={}",
        f.number,
        f.kind.name(),
        number(f.width),
        number(f.height),
        f.segments,
        f.text_runs,
        f.glyphs_visible,
        f.glyphs_hidden,
        f.glyphs_unknown,
        f.images,
        number(f.image_cover),
    )
}

fn number(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Whether the file ends the way a PDF does (`%%EOF`, then at most whitespace): a file cut short does not.
fn ends_with_eof(bytes: &[u8]) -> bool {
    let tail = &bytes[bytes.len().saturating_sub(1024)..];
    let end = tail
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map_or(0, |i| i + 1);
    tail[..end].ends_with(b"%%EOF")
}

/// Whether the catalog carries an optional-content (layer) dictionary.
fn has_optional_content(pdf: &Pdf) -> bool {
    pdf.xref().has_optional_content_groups()
}

struct Collected {
    facts: PageFacts,
    entities: Vec<Entity>,
}

fn collect(
    pdf: &Pdf,
    index: usize,
    build: bool,
    max_entities: usize,
) -> Result<Collected, ReadError> {
    let page = &pdf.pages()[index];
    let initial = page.initial_transform(false).to_kurbo();
    let (width, height) = page.render_dimensions();
    let mut sink = Sink {
        build,
        max_entities,
        made: 0,
        page_area: (f64::from(width) * f64::from(height)).max(1.0),
        facts: PageFacts {
            number: index + 1,
            width: f64::from(width),
            height: f64::from(height),
            kind: PageKind::Empty,
            segments: 0,
            text_runs: 0,
            glyphs_visible: 0,
            glyphs_hidden: 0,
            glyphs_unknown: 0,
            images: 0,
            image_cover: 0.0,
        },
        entities: Vec::new(),
        next: 1,
    };
    let media = page.media_box().to_kurbo();
    let cache = InterpreterCache::new();
    let mut ctx = Context::new(
        initial,
        media,
        &cache,
        pdf.xref(),
        InterpreterSettings::default(),
    );
    interpret_page(page, &mut ctx, &mut sink);
    if sink.made > max_entities {
        return Err(ReadError::PageTooLarge {
            page: index + 1,
            entities: sink.made,
            limit: max_entities,
        });
    }
    let f = &mut sink.facts;
    f.kind = if f.image_cover >= COVER {
        if f.glyphs_visible + f.glyphs_hidden > 0 {
            PageKind::ImageWithTextLayer
        } else {
            PageKind::Image
        }
    } else if f.segments + f.glyphs_visible + f.glyphs_hidden > 0 {
        PageKind::Vector
    } else {
        PageKind::Empty
    };
    let mut entities = sink.entities;
    if sink.facts.kind == PageKind::ImageWithTextLayer {
        // The text on a covering picture is a recognition product, never a fact of a drawing.
        for e in &mut entities {
            if let Entity::Text(t) = e {
                t.common.origin = Origin::Raster;
                t.common.confidence = Confidence::Low;
                // Without the picture the words would stand alone on a blank sheet: they are the picture's, not part of what is drawn.
                t.common.invisible = true;
                t.common.layer = Ref::Resolved(LAYER_TEXT_LAYER.to_string());
            }
        }
    }
    Ok(Collected {
        facts: sink.facts,
        entities,
    })
}

struct Sink {
    build: bool,
    max_entities: usize,
    /// Entities the page has become so far, kept or not: past the limit they are counted, not kept.
    made: usize,
    page_area: f64,
    facts: PageFacts,
    entities: Vec<Entity>,
    next: u64,
}

impl Sink {
    fn common(
        &mut self,
        layer: &str,
        confidence: Confidence,
        invisible: bool,
        color: Option<u32>,
    ) -> EntityCommon {
        let ordinal = self.next;
        self.next += 1;
        EntityCommon {
            id: EntityId::new(ordinal),
            origin: Origin::Vector,
            confidence,
            source_handle: Ref::Resolved(format!("{ordinal:X}")),
            layer: Ref::Resolved(layer.to_string()),
            color_index: 256,
            true_color: color,
            invisible,
            linetype: EntityLinetype::ByLayer,
            linetype_scale: 1.0,
            lineweight: None,
            transparency: None,
        }
    }

    fn push(&mut self, e: Entity) {
        self.made += 1;
        if self.made <= self.max_entities {
            self.entities.push(e);
        }
    }
}

fn p3(p: Point) -> Point3D {
    Point3D {
        x: p.x,
        y: p.y,
        z: 0.0,
    }
}

impl Device<'_> for Sink {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'_>, mode: &DrawMode) {
        let layer = match mode {
            DrawMode::Stroke(_) => LAYER_STROKE,
            _ => LAYER_FILL,
        };
        let t = props.transform;
        let color = paint_color(&props.paint);
        let mut cur = Point::ZERO;
        let mut start = Point::ZERO;
        for el in path.elements() {
            match *el {
                PathEl::MoveTo(p) => {
                    cur = p;
                    start = p;
                }
                PathEl::LineTo(p) => {
                    self.line(layer, color, t * cur, t * p);
                    cur = p;
                }
                PathEl::QuadTo(c, p) => {
                    self.curve(layer, color, 2, &[t * cur, t * c, t * p]);
                    cur = p;
                }
                PathEl::CurveTo(c1, c2, p) => {
                    self.curve(layer, color, 3, &[t * cur, t * c1, t * c2, t * p]);
                    cur = p;
                }
                PathEl::ClosePath => {
                    if cur != start {
                        self.line(layer, color, t * cur, t * start);
                    }
                    cur = start;
                }
            }
        }
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, mode: &DrawMode) {
        let visible = !matches!(mode, DrawMode::Invisible);
        let mut text = String::new();
        let mut unknown = 0usize;
        let mut first: Option<(Point, Affine)> = None;
        let mut glyphs = 0usize;
        for g in run.glyphs() {
            glyphs += 1;
            let at = props.transform * g.transform();
            if first.is_none() {
                first = Some((at * Point::ZERO, at));
            }
            match g.as_unicode() {
                Some(BfString::Char(c)) => text.push(c),
                Some(BfString::String(s)) => text.push_str(&s),
                None => {
                    unknown += 1;
                    text.push('\u{FFFD}');
                }
            }
        }
        if visible {
            self.facts.glyphs_visible += glyphs;
        } else {
            self.facts.glyphs_hidden += glyphs;
        }
        self.facts.glyphs_unknown += unknown;
        self.facts.text_runs += 1;
        if !self.build {
            return;
        }
        let Some((origin, at)) = first else {
            return;
        };
        let (layer, confidence) = match (visible, unknown) {
            (true, 0) => (LAYER_TEXT, Confidence::High),
            (false, 0) => (LAYER_TEXT_HIDDEN, Confidence::High),
            (true, _) => (LAYER_TEXT, Confidence::Low),
            (false, _) => (LAYER_TEXT_HIDDEN, Confidence::Low),
        };
        let coeffs = at.as_coeffs();
        let rotation = coeffs[1].atan2(coeffs[0]);
        let common = self.common(layer, confidence, !visible, paint_color(&props.paint));
        let height = text_height(&at);
        self.push(Entity::Text(TextEntity {
            common,
            start_point: uncad_model::Point2D {
                x: origin.x,
                y: origin.y,
            },
            text_height: height,
            text,
            rotation,
            horizontal_justification: Default::default(),
            vertical_justification: Default::default(),
            alignment_point: None,
            width_factor: 1.0,
            oblique_angle: 0.0,
            style_name: Ref::Absent,
            elevation: 0.0,
            extrusion: Point3D {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        }));
    }

    fn draw_image(&mut self, img: Image<'_, '_>, props: ImageDrawProps<'_>) {
        self.facts.images += 1;
        // The transform maps the picture's pixel grid into page space.
        let cover =
            props.transform.determinant().abs() * f64::from(img.width()) * f64::from(img.height())
                / self.page_area;
        if cover > self.facts.image_cover {
            self.facts.image_cover = cover;
        }
    }
}

impl Sink {
    fn line(&mut self, layer: &str, color: Option<u32>, a: Point, b: Point) {
        self.facts.segments += 1;
        if !self.build {
            return;
        }
        let common = self.common(layer, Confidence::High, false, color);
        self.push(Entity::Line(LineEntity {
            common,
            start_point: p3(a),
            end_point: p3(b),
        }));
    }

    fn curve(&mut self, layer: &str, color: Option<u32>, degree: u32, points: &[Point]) {
        self.facts.segments += 1;
        if !self.build {
            return;
        }
        let common = self.common(layer, Confidence::High, false, color);
        let knots = (0..=degree)
            .map(|_| 0.0)
            .chain((0..=degree).map(|_| 1.0))
            .collect();
        self.push(Entity::Spline(SplineEntity {
            common,
            degree,
            closed: Some(false),
            periodic: Some(false),
            knots,
            weights: Vec::new(),
            fit_points: Vec::new(),
            control_points: points.iter().copied().map(p3).collect(),
            start_tangent: None,
            end_tangent: None,
        }));
    }
}

/// The colour the file paints with, as `0xRRGGBB` -- the model's `true_color`. A pattern or shading has no
/// one colour and stays `None` (by layer).
fn paint_color(paint: &Paint<'_>) -> Option<u32> {
    match paint {
        Paint::Color(c) => {
            let [r, g, b, _] = c.to_rgba().to_rgba8();
            Some((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
        }
        Paint::Pattern(_) => None,
    }
}

/// The height of a capital letter in page space for a glyph placed by `at`, which is what the model's
/// `text_height` means: a PDF states the font size (the em), and a capital letter is [`CAP_HEIGHT`] of it.
fn text_height(at: &Affine) -> f64 {
    let c = at.as_coeffs();
    (c[2] * c[2] + c[3] * c[3]).sqrt() * UNITS_PER_EM * CAP_HEIGHT
}

/// A capital letter's height as a share of the em: the proportion the model's renderers write a font size
/// back from (sans-serif faces measure 0.70 to 0.73).
const CAP_HEIGHT: f64 = 0.7;

/// The glyph space the interpreter places outlines in: one em is this many units.
const UNITS_PER_EM: f64 = 1000.0;
