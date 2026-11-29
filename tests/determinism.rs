//! The same bytes give the same drawing, byte for byte: the property every part of the family keeps.

mod common;

use unpdf_cad::read;

#[test]
fn the_same_bytes_give_the_same_drawing_and_the_facts_are_in_the_diagnostics() {
    let pdf = common::page("1 w 100 50 m 300 250 l S BT /F1 12 Tf 72 300 Td (SS400) Tj ET");
    let a = read(&pdf, 1).unwrap();
    let b = read(&pdf, 1).unwrap();
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_string(&a.drawing).unwrap(),
        serde_json::to_string(&b.drawing).unwrap()
    );
    assert_eq!(
        a.drawing.read_diagnostics.warnings,
        vec![
            "PDF_PAGES: 1".to_string(),
            "PDF_PAGE 1: kind=vector; size=600x400; segments=1; text_runs=1; glyphs_visible=5; glyphs_hidden=0; glyphs_unknown=0; images=0; image_cover=0"
                .to_string()
        ]
    );
}

#[test]
fn reading_in_threads_at_once_gives_the_same_bytes_as_reading_alone() {
    let pdf = common::page_with_picture(
        "1 w 100 50 m 300 250 l S 10 10 m 50 90 90 90 130 10 c S BT /F1 12 Tf 72 300 Td (SS400) Tj ET BT /F2 12 Tf 72 280 Td (ABC) Tj ET",
    );
    let alone = serde_json::to_string(&read(&pdf, 1).unwrap().drawing).unwrap();
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let pdf = pdf.clone();
            std::thread::spawn(move || {
                serde_json::to_string(&read(&pdf, 1).unwrap().drawing).unwrap()
            })
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap(), alone);
    }
}
