#![cfg(any(target_os = "macos", target_os = "linux", windows))]

use std::path::Path;

use falcon_pdf::{Document, SearchOptions};
use lopdf::{Stream, dictionary};

fn open_fixture(path: &Path) -> Document {
    let mut pdf = lopdf::Document::with_version("1.7");
    let pages_id = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let mut kids = Vec::new();
    for (rotate, contents) in [
        (
            0,
            r"BT /F1 10 Tf 30 80 Td (Caf\351 Stra\337e cat_ cat catapult) Tj 0 -16 Td (Cross line) Tj ET",
        ),
        (90, "BT /F1 12 Tf 30 70 Td (Turned) Tj ET"),
        (0, "0 0 0 rg 30 70 50 12 re f"),
    ] {
        let contents = pdf.add_object(Stream::new(dictionary! {}, contents.as_bytes().to_vec()));
        let page = pdf.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Rotate" => rotate,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => contents,
        });
        kids.push(page.into());
    }
    pdf.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Count" => kids.len() as i64,
            "Kids" => kids,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 130.into()],
            "CropBox" => vec![10.into(), 20.into(), 190.into(), 120.into()],
        }
        .into(),
    );
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
    Document::open(path).unwrap()
}

#[test]
fn search_preserves_unicode_options_and_highlights_each_line() {
    let dir = tempfile::tempdir().unwrap();
    let doc = open_fixture(&dir.path().join("search.pdf"));
    let defaults = SearchOptions::default();
    let strict = SearchOptions {
        match_case: true,
        match_diacritics: true,
        ..defaults
    };
    assert!(doc.text(0).contains("Café Straße"));
    assert_eq!(doc.search("CAFE STRASSE", defaults).len(), 1);
    assert!(doc.search("cafe", strict).is_empty());
    assert!(doc.search("Cafe", strict).is_empty());
    assert_eq!(doc.search("Cafe\u{301}", strict).len(), 1);
    assert!(doc.search("café", strict).is_empty());
    assert_eq!(doc.search("cat", defaults).len(), 3);
    assert_eq!(
        doc.search(
            "cat",
            SearchOptions {
                whole_words: true,
                ..defaults
            },
        )
        .len(),
        1
    );
    let hits = doc.search("catapult Cross", defaults);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].page, 0);
    assert_eq!(hits[0].rects.len(), 2);
    assert!(hits[0].rects[0].y < hits[0].rects[1].y);
}

#[test]
fn search_and_drag_use_rotated_crop_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let doc = open_fixture(&dir.path().join("turned.pdf"));
    let hits = doc.search("turned", SearchOptions::default());
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 1);
    let bounds = hits[0].rects[0];
    assert!(bounds.h > bounds.w, "{bounds:?}");
    let bitmap = doc.render(1, 1.0, 256).unwrap();
    let contains_dark_pixel = (bounds.y as usize..(bounds.y + bounds.h) as usize).any(|y| {
        (bounds.x as usize..(bounds.x + bounds.w) as usize)
            .any(|x| x < bitmap.width && y < bitmap.height && bitmap.pixel(x, y)[0] < 100)
    });
    assert!(contains_dark_pixel, "{bounds:?}");

    let x = bounds.x + bounds.w / 2.0;
    let start = (x, bounds.y - 1.0);
    let end = (x, bounds.y + bounds.h + 1.0);
    let selection = doc.selection(1, start, end);
    assert_eq!(selection.text, "Turned");
    assert_eq!(selection.rects, hits[0].rects);
    assert_eq!(doc.selection(1, end, start), selection);
    assert!(doc.selection(1, (3.0, 160.0), (8.0, 162.0)).text.is_empty());
    assert!(
        doc.selection(0, (20.0, 90.0), (170.0, 90.0))
            .text
            .is_empty()
    );
    assert!(doc.text(2).is_empty());
    assert!(doc.selection(2, start, end).text.is_empty());
}
