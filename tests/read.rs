mod common;

use uncad_model::model::{Confidence, Entity, Origin};
use unpdf_cad::{read, read_with, PageKind, ReadError, ReadOptions};

fn lines(db: &uncad_model::CadDatabase) -> Vec<[f64; 4]> {
    db.entities
        .iter()
        .filter_map(|e| match e {
            Entity::Line(l) => Some([
                l.start_point.x,
                l.start_point.y,
                l.end_point.x,
                l.end_point.y,
            ]),
            _ => None,
        })
        .collect()
}

#[test]
fn a_stroked_line_is_a_line_at_its_page_coordinates_y_up() {
    let pdf = common::page("1 w 100 50 m 300 250 l S");
    let r = read(&pdf, 1).unwrap();
    assert_eq!(lines(&r.drawing), vec![[100.0, 50.0, 300.0, 250.0]]);
    assert_eq!(r.pages.len(), 1);
    assert_eq!(r.pages[0].kind, PageKind::Vector);
    assert_eq!((r.pages[0].width, r.pages[0].height), (600.0, 400.0));
}

#[test]
fn text_is_read_with_the_characters_the_font_names_and_its_place() {
    let pdf = common::page("BT /F1 12 Tf 72 300 Td (SS400 A-10.20) Tj ET");
    let r = read(&pdf, 1).unwrap();
    let texts: Vec<_> = r
        .drawing
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 1);
    let t = texts[0];
    assert_eq!(t.text, "SS400 A-10.20");
    assert!(
        (t.start_point.x - 72.0).abs() < 0.01 && (t.start_point.y - 300.0).abs() < 0.01,
        "{:?}",
        t.start_point
    );
    assert!(
        (t.text_height - 8.4).abs() < 0.01, // a capital letter is 0.7 of the em (font size 12)
        "height {}",
        t.text_height
    );
    assert_eq!(t.common.confidence, Confidence::High);
    assert_eq!(t.common.origin, Origin::Vector);
    assert!(!t.common.invisible);
}

#[test]
fn a_garbage_file_is_corrupt_and_a_page_beyond_the_end_says_so() {
    assert_eq!(
        read(b"not a pdf at all", 1).unwrap_err(),
        ReadError::Corrupt
    );
    let pdf = common::page("0 0 m 1 1 l S");
    assert_eq!(
        read(&pdf, 2).unwrap_err(),
        ReadError::PageOutOfRange { page: 2, pages: 1 }
    );
}

fn texts(db: &uncad_model::CadDatabase) -> Vec<&uncad_model::model::TextEntity> {
    db.entities
        .iter()
        .filter_map(|e| match e {
            Entity::Text(t) => Some(t),
            _ => None,
        })
        .collect()
}

#[test]
fn a_bezier_segment_is_a_cubic_spline_through_its_four_points() {
    let pdf = common::page("10 10 m 50 90 90 90 130 10 c S");
    let r = read(&pdf, 1).unwrap();
    let splines: Vec<_> = r
        .drawing
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Spline(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(splines.len(), 1);
    assert_eq!(splines[0].degree, 3);
    assert_eq!(
        splines[0].knots,
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]
    );
    let xs: Vec<f64> = splines[0].control_points.iter().map(|p| p.x).collect();
    assert_eq!(xs, vec![10.0, 50.0, 90.0, 130.0]);
    assert_eq!(r.pages[0].segments, 1);
}

#[test]
fn a_page_covered_by_a_picture_with_text_on_it_is_an_image_page_and_the_text_is_a_low_trust_layer()
{
    // The picture covers the page; the text is invisible (render mode 3), as character recognition writes it.
    let pdf = common::page_with_picture(
        "q 600 0 0 400 0 0 cm /Im1 Do Q BT /F1 12 Tf 3 Tr 72 300 Td (SS400) Tj ET",
    );
    let r = read(&pdf, 1).unwrap();
    assert_eq!(r.pages[0].kind, PageKind::ImageWithTextLayer);
    let t = texts(&r.drawing);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].text, "SS400");
    assert_eq!(t[0].common.confidence, Confidence::Low);
    assert_eq!(t[0].common.origin, Origin::Raster);
    assert_eq!(
        t[0].common.layer,
        uncad_model::model::Ref::Resolved(unpdf_cad::LAYER_TEXT_LAYER.to_string())
    );
}

#[test]
fn a_picture_alone_is_an_image_page_with_no_entities() {
    let pdf = common::page_with_picture("q 600 0 0 400 0 0 cm /Im1 Do Q");
    let r = read(&pdf, 1).unwrap();
    assert_eq!(r.pages[0].kind, PageKind::Image);
    assert!(r.drawing.entities.is_empty());
}

#[test]
fn invisible_text_without_a_covering_picture_does_not_make_a_page_an_image_page() {
    // A vector page may carry its letters as outlines and its text as an invisible layer.
    let pdf = common::page("1 w 10 10 m 200 10 l S BT /F1 12 Tf 3 Tr 72 300 Td (A-10.20) Tj ET");
    let r = read(&pdf, 1).unwrap();
    assert_eq!(r.pages[0].kind, PageKind::Vector);
    let t = texts(&r.drawing);
    assert_eq!(t.len(), 1);
    assert!(t[0].common.invisible);
    assert_eq!(t[0].common.confidence, Confidence::High);
    assert_eq!(t[0].common.origin, Origin::Vector);
}

#[test]
fn letters_drawn_as_strokes_leave_no_text_at_all() {
    let pdf = common::page("0.4 w 100 100 m 108 90 l 116 100 l S 120 100 m 128 90 l S");
    let r = read(&pdf, 1).unwrap();
    assert_eq!(r.pages[0].kind, PageKind::Vector);
    assert!(texts(&r.drawing).is_empty());
    assert_eq!(r.pages[0].glyphs_visible + r.pages[0].glyphs_hidden, 0);
}

#[test]
fn a_glyph_the_font_does_not_name_is_unknown_and_never_guessed() {
    // Codes 65 and 67 name glyphs no table maps to a character; 66 is a plain `A`.
    let pdf = common::page_with_picture("BT /F2 12 Tf 72 300 Td (ABC) Tj ET");
    let r = read(&pdf, 1).unwrap();
    let t = texts(&r.drawing);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].text, "\u{FFFD}A\u{FFFD}");
    assert_eq!(t[0].common.confidence, Confidence::Low);
    assert_eq!(r.pages[0].glyphs_unknown, 2);
}

#[test]
fn a_file_with_optional_content_says_so() {
    let mut b = common::Builder::new();
    b.object(1, "<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [6 0 R] /D << /Order [6 0 R] >> >> >>")
        .object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
        .object(3, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>")
        .stream(4, "", b"0 0 m 50 50 l S")
        .object(6, "<< /Type /OCG /Name (Hidden) >>");
    let r = read(&b.finish(1), 1).unwrap();
    assert!(r
        .drawing
        .read_diagnostics
        .warnings
        .iter()
        .any(|w| w.starts_with("PDF_OPTIONAL_CONTENT")));
    // and a file without it does not
    let plain = read(&common::page("0 0 m 1 1 l S"), 1).unwrap();
    assert!(!plain
        .drawing
        .read_diagnostics
        .warnings
        .iter()
        .any(|w| w.starts_with("PDF_OPTIONAL_CONTENT")));
}

#[test]
fn a_page_rotated_a_quarter_turn_is_read_in_its_rotated_frame() {
    let mut b = common::Builder::new();
    b.object(1, "<< /Type /Catalog /Pages 2 0 R >>")
        .object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
        .object(
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Rotate 90 /Contents 4 0 R >>",
        )
        .stream(4, "", b"1 w 0 0 m 600 0 l S");
    let r = read(&b.finish(1), 1).unwrap();
    // The 600-pt edge along the bottom of the unrotated page becomes a vertical edge of a 400 x 600 page.
    assert_eq!((r.pages[0].width, r.pages[0].height), (400.0, 600.0));
    let l = lines(&r.drawing);
    assert_eq!(l.len(), 1);
    assert!(
        (l[0][0] - l[0][2]).abs() < 1e-6,
        "vertical after rotation: {l:?}"
    );
    assert!(((l[0][1] - l[0][3]).abs() - 600.0).abs() < 1e-6);
}

#[test]
fn damaged_files_end_as_an_answer_never_a_panic_or_a_hang() {
    let whole = common::page_with_picture(
        "1 w 100 50 m 300 250 l S 10 10 m 50 90 90 90 130 10 c S q 600 0 0 400 0 0 cm /Im1 Do Q BT /F1 12 Tf 72 300 Td (SS400) Tj ET",
    );
    let started = std::time::Instant::now();
    // Every prefix cut at a step, and every byte flipped at a step: each must return, ok or error.
    for cut in (0..whole.len()).step_by(13) {
        let _ = read(&whole[..cut], 1);
    }
    for at in (0..whole.len()).step_by(7) {
        let mut damaged = whole.clone();
        damaged[at] ^= 0xFF;
        let _ = read(&damaged, 1);
    }
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

#[test]
fn the_page_is_the_model_space_block_too_as_the_model_lists_what_model_space_owns_twice() {
    let pdf = common::page("1 w 100 50 m 300 250 l S BT /F1 12 Tf 72 300 Td (SS400) Tj ET");
    let r = read(&pdf, 1).unwrap();
    let block = r
        .drawing
        .tables
        .block_records
        .get("*Model_Space")
        .expect("model space is a block of the drawing");
    assert_eq!(block.entities, r.drawing.entities);
    assert_eq!(block.entities.len(), 2);
}

#[test]
fn text_that_rides_on_a_covering_picture_is_not_drawn_even_when_the_file_shows_it() {
    // A print driver can write the words of a scan as visible text under the picture; without the picture they would stand alone.
    let pdf = common::page_with_picture(
        "q 600 0 0 400 0 0 cm /Im1 Do Q BT /F2 12 Tf 72 300 Td (ABC) Tj ET",
    );
    let r = read(&pdf, 1).unwrap();
    assert_eq!(r.pages[0].kind, PageKind::ImageWithTextLayer);
    assert_eq!(r.pages[0].glyphs_visible, 3);
    let t = texts(&r.drawing);
    assert_eq!(t.len(), 1);
    assert!(
        t[0].common.invisible,
        "the text layer of a scan is not part of what is drawn"
    );
    // The model space block holds the same entities as the top level.
    let block = &r.drawing.tables.block_records["*Model_Space"];
    assert_eq!(block.entities, r.drawing.entities);
}

#[test]
fn a_file_cut_short_says_so() {
    let whole = common::page("1 w 100 50 m 300 250 l S");
    let ok = read(&whole, 1).unwrap();
    assert!(!ok
        .drawing
        .read_diagnostics
        .warnings
        .iter()
        .any(|w| w.starts_with("PDF_TRUNCATED")));
    let cut = &whole[..whole.len() - 40];
    let r = read(cut, 1).unwrap();
    assert!(
        r.drawing
            .read_diagnostics
            .warnings
            .iter()
            .any(|w| w.starts_with("PDF_TRUNCATED")),
        "{:?}",
        r.drawing.read_diagnostics.warnings
    );
}

#[test]
fn a_page_past_the_entity_limit_names_the_page_how_many_and_the_limit() {
    let pdf = common::page("1 w 0 0 m 10 0 l 10 10 l 0 10 l S");
    assert_eq!(
        read_with(&pdf, 1, ReadOptions::default().with_max_entities(2)),
        Err(ReadError::PageTooLarge {
            page: 1,
            entities: 3,
            limit: 2
        })
    );
    let r = read_with(&pdf, 1, ReadOptions::default().with_max_entities(3)).unwrap();
    assert_eq!(lines(&r.drawing).len(), 3);
    assert_eq!(
        ReadError::PageTooLarge {
            page: 1,
            entities: 3,
            limit: 2
        }
        .to_string(),
        "page 1 would become 3 entities, more than the 2 this read allows"
    );
}

#[test]
fn a_file_past_the_page_limit_says_how_many_pages_and_the_limit() {
    let pdf = common::page("1 w 0 0 m 10 0 l S");
    assert_eq!(
        read_with(&pdf, 1, ReadOptions::default().with_max_pages(0)),
        Err(ReadError::TooManyPages { pages: 1, limit: 0 })
    );
    assert_eq!(ReadOptions::default().max_entities, unpdf_cad::MAX_ENTITIES);
}

#[test]
fn a_line_and_text_carry_the_colour_the_file_paints_them_with() {
    let pdf = common::page(
        "1 0 0 RG 1 w 0 0 m 10 0 l S 0 0.5 0 rg BT /F1 12 Tf 72 300 Td (R) Tj ET 0 G 0 10 m 10 10 l S",
    );
    let r = read(&pdf, 1).unwrap();
    let colours: Vec<_> = r
        .drawing
        .entities
        .iter()
        .map(|e| (e.type_name().to_string(), e.common().true_color))
        .collect();
    assert_eq!(
        colours,
        vec![
            ("LINE".to_string(), Some(0xFF_00_00)),
            ("TEXT".to_string(), Some(0x00_80_00)),
            ("LINE".to_string(), Some(0x00_00_00)),
        ]
    );
}
