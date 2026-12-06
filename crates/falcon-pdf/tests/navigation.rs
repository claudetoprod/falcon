#![cfg(any(target_os = "macos", target_os = "linux", windows))]

use falcon_pdf::{Attachment, Document, Layer, LayerNode, Link, LinkTarget, OutlineEntry, Rect};

fn pdf(objects: &[&str]) -> Vec<u8> {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = bytes.len();
    let count = objects.len() + 1;
    bytes.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    bytes
}

fn navigable_pdf() -> Vec<u8> {
    pdf(&[
        "<< /Type /Catalog /Pages 2 0 R /Outlines 11 0 R /URI << /Base (https://example.org/docs/) >> /Names << /Dests 10 0 R /EmbeddedFiles 14 0 R >> >>",
        "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] /MediaBox [0 0 500 500] /Rotate 90 >>",
        "<< /Type /Page /Parent 2 0 R /CropBox [10 20 110 220] /UserUnit 2 /Resources << >> /Annots [5 0 R 6 0 R 7 0 R 8 0 R 9 0 R 17 0 R 21 0 R 23 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /CropBox [40 50 190 250] /UserUnit 3 /Rotate -90 /Resources << >> >>",
        "<< /Type /Annot /Subtype /Link /Rect [20 200 50 210] /Dest [4 0 R /XYZ 80 180 null] >>",
        "<< /Type /Annot /Subtype /Link /Rect [60 200 80 210] /A << /S /GoTo /D (section) >> >>",
        "<< /Type /Annot /Subtype /Link /Rect [20 120 50 130] /A << /S /URI /URI (help.html) >> >>",
        "<< /Type /Annot /Subtype /Link /Rect [20 90 50 100] /Dest [4 0 R /FitR 60 80 110 180] >>",
        "<< /Type /Annot /Subtype /Link /Rect [20 50 50 60] /A << /S /JavaScript /JS (void 0) >> >>",
        "<< /Names [(section) [4 0 R /FitH 160]] >>",
        "<< /Type /Outlines /First 12 0 R /Last 20 0 R /Count 3 >>",
        "<< /Title (Start) /Parent 11 0 R /First 13 0 R /Last 13 0 R /Count 1 /Next 20 0 R /Dest [3 0 R /Fit] >>",
        "<< /Title (Section) /Parent 12 0 R /Dest (section) >>",
        "<< /Kids [22 0 R] >>",
        "<< /Type /Filespec /F (readme.txt) /Desc (Reference) /EF << /F 16 0 R >> >>",
        "<< /Type /EmbeddedFile /Filter /ASCIIHexDecode /Params << /Size 7 >> /Length 15 >>\nstream\n48656C6C6F210A>\nendstream",
        "<< /Type /Annot /Subtype /FileAttachment /Rect [60 60 70 70] /FS 18 0 R >>",
        "<< /Type /Filespec /UF (note.txt) /EF << /UF 19 0 R >> >>",
        "<< /Type /EmbeddedFile /Params << /Size 5 >> /Length 5 >>\nstream\nnote!\nendstream",
        "<< /Title (External) /Parent 11 0 R /Prev 12 0 R /A << /S /URI /URI (https://example.org) >> >>",
        "<< /Type /Annot /Subtype /Link /Rect [20 30 50 40] /Dest [900 0 R /Fit] >>",
        "<< /Limits [(Readme) (Readme)] /Names [(Readme) 15 0 R] >>",
        "<< /Type /Annot /Subtype /FileAttachment /Rect [75 60 85 70] /FS << /Type /Filespec /F (external.txt) >> >>",
    ])
}

fn point(link: &Link, expected: (f64, f64)) {
    let LinkTarget::Page {
        page: 1,
        point: Some(actual),
    } = link.target
    else {
        panic!("expected a point on the second page, got {:?}", link.target);
    };
    assert!((actual.0 - expected.0).abs() < 0.001, "{actual:?}");
    assert!((actual.1 - expected.1).abs() < 0.001, "{actual:?}");
}

#[test]
fn outline_links_and_attachments_use_the_document_structure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("navigation.pdf");
    std::fs::write(&path, navigable_pdf()).unwrap();
    let doc = Document::open(&path).unwrap();

    assert_eq!(doc.page_size(0), Some((400.0, 200.0)));
    assert_eq!(doc.page_size(1), Some((600.0, 450.0)));
    assert_eq!(
        doc.outline(),
        [
            OutlineEntry {
                title: "Start".into(),
                depth: 0,
                page: Some(0),
            },
            OutlineEntry {
                title: "Section".into(),
                depth: 1,
                page: Some(1),
            },
            OutlineEntry {
                title: "External".into(),
                depth: 0,
                page: None,
            },
        ],
    );

    let links = doc.links(0);
    assert_eq!(links.len(), 4, "{links:?}");
    assert!((links[0].rect.x - 360.0).abs() < 0.001);
    assert!((links[0].rect.y - 20.0).abs() < 0.001);
    assert!((links[0].rect.w - 20.0).abs() < 0.001);
    assert!((links[0].rect.h - 60.0).abs() < 0.001);
    point(&links[0], (210.0, 330.0));
    point(&links[1], (270.0, 0.0));
    assert_eq!(
        links[2].target,
        LinkTarget::Url("https://example.org/docs/help.html".into()),
    );
    point(&links[3], (210.0, 240.0));
    assert!(doc.links(1).is_empty());
    assert!(doc.links(100).is_empty());

    assert_eq!(
        doc.attachments(),
        [
            Attachment {
                name: "readme.txt".into(),
                size: Some(7),
                description: Some("Reference".into()),
            },
            Attachment {
                name: "note.txt".into(),
                size: Some(5),
                description: None,
            },
        ],
    );
    assert_eq!(doc.attachment_data(0).unwrap(), b"Hello!\n");
    assert_eq!(doc.attachment_data(1).unwrap(), b"note!");
    assert!(doc.attachment_data(2).is_err());
    assert_eq!(doc.layer_tree(), None);
}

fn layered_pdf() -> Vec<u8> {
    let content = concat!(
        "/OC /A BDC 1 0 0 rg 50 50 100 100 re f 0 g BT /F 10 Tf 10 15 Td (Red text) Tj ET EMC ",
        "/OC /B BDC 0 0 1 rg 250 50 100 100 re f 0 g BT /F 10 Tf 210 15 Td (Blue text) Tj ET EMC",
    );
    pdf(&[
        "<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [4 0 R 5 0 R 6 0 R 7 0 R] /D << /BaseState /OFF /ON [4 0 R] /Order [4 0 R [5 0 R] [(Guide) 6 0 R]] >> >> >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Resources << /Properties << /A 4 0 R /B 5 0 R >> /Font << /F 9 0 R >> >> /Contents 8 0 R >>",
        "<< /Type /OCG /Name (Red) >>",
        "<< /Type /OCG /Name (Blue) >>",
        "<< /Type /OCG /Name (Notes) >>",
        "<< /Type /OCG /Name (Unlisted) >>",
        &format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ])
}

fn layer(index: usize) -> LayerNode {
    LayerNode::Layer {
        index,
        children: Vec::new(),
    }
}

#[test]
fn layer_choices_reach_pages_tiles_thumbnails_and_print_preview() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layers.pdf");
    let source = layered_pdf();
    std::fs::write(&path, &source).unwrap();

    let mut doc = Document::open(&path).unwrap();
    let defaults = [
        ("Red", true),
        ("Blue", false),
        ("Notes", false),
        ("Unlisted", false),
    ]
    .map(|(name, visible)| Layer {
        name: name.into(),
        visible,
    });
    assert_eq!(doc.layers(), defaults);
    assert_eq!(
        doc.layer_tree().unwrap(),
        [
            LayerNode::Layer {
                index: 0,
                children: vec![layer(1)],
            },
            LayerNode::Label {
                text: "Guide".into(),
                children: vec![layer(2)],
            },
            LayerNode::Additional(vec![layer(3)]),
        ],
    );

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    let squares = |doc: &Document| {
        let page = doc.render(0, 1.0, 1000).unwrap();
        [page.pixel(100, 100), page.pixel(300, 100)]
    };

    assert_eq!(squares(&doc), [RED, WHITE]);
    let original_text = doc.text(0);
    assert!(original_text.contains("Red text"));
    let original_hits = doc.search("Red text", Default::default());
    assert_eq!(original_hits.len(), 1);
    let chosen = [false, true, false, false];
    doc.set_layers(&chosen).unwrap();
    assert_eq!(squares(&doc), [WHITE, BLUE]);
    assert_eq!(doc.text(0), original_text);
    assert_eq!(doc.search("Red text", Default::default()), original_hits);
    assert_eq!(doc.thumbnail(0, 400).unwrap().pixel(300, 100), BLUE);
    let part = Rect {
        x: 275.0,
        y: 75.0,
        w: 50.0,
        h: 50.0,
    };
    assert_eq!(
        doc.render_part(0, part, 50, 50).unwrap().pixel(25, 25),
        BLUE
    );
    assert!(doc.set_layers(&[true]).is_err());
    assert_eq!(squares(&doc), [WHITE, BLUE]);
    assert_eq!(doc.layers(), defaults);

    let preview = falcon_pdf::open_for_print(&path, None, Some(&chosen)).unwrap();
    assert_eq!(squares(&preview), [WHITE, BLUE]);
    doc.set_layers(&[true, false, false, false]).unwrap();
    assert_eq!(squares(&doc), [RED, WHITE]);
    assert_eq!(std::fs::read(&path).unwrap(), source);
}
