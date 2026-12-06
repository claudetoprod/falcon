#![cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]

use std::fmt::Write;
use std::fs;
use std::path::Path;

use falcon_pdf::first_page_thumbnail;

fn write_pdf(path: &Path, rotation: u32) {
    let first = "1 0 0 rg 0 0 60 60 re f";
    let second = "0 0 1 rg 0 0 120 60 re f";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 120 60] /Rotate {rotation} /Resources << >> /Contents 4 0 R >>"
        ),
        format!("<< /Length {} >>\nstream\n{first}\nendstream", first.len()),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 120 60] /Resources << >> /Contents 6 0 R >>"
            .to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{second}\nendstream",
            second.len()
        ),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 7\n0000000000 65535 f \n");
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )
    .unwrap();
    fs::write(path, pdf).unwrap();
}

#[test]
fn first_page_preserves_color_rotation_and_white_background() {
    let dir = tempfile::tempdir().unwrap();
    // PDF-compatible Illustrator originals can also use this helper.
    let path = dir.path().join("art.ai");
    for (rotation, dimensions, white) in [(0, (48, 24), (36, 12)), (90, (24, 48), (12, 36))] {
        write_pdf(&path, rotation);
        let picture = first_page_thumbnail(&path, 48).unwrap();
        assert_eq!((picture.width, picture.height), dimensions);
        assert_eq!(picture.rgba.len(), dimensions.0 * dimensions.1 * 4);
        let [r, g, b, a] = picture.pixel(12, 12);
        assert!(r > 240 && g < 20 && b < 20, "{r}, {g}, {b} at {rotation}°");
        assert_eq!(a, 255);
        assert_eq!(picture.pixel(white.0, white.1), [255; 4]);
    }
    let picture = first_page_thumbnail(&path, usize::MAX).unwrap();
    assert_eq!(picture.height, 512);
}

#[test]
fn damaged_unsupported_and_oversized_inputs_fail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.pdf");
    for content in [b"%PDF-1.4\n1 0 obj\n".as_slice(), b"%!PS-Adobe-3.0\n"] {
        fs::write(&path, content).unwrap();
        assert!(first_page_thumbnail(&path, 48).is_err());
    }
    fs::File::create(&path)
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(
        first_page_thumbnail(&path, 48)
            .unwrap_err()
            .0
            .contains("size limit")
    );
    assert!(first_page_thumbnail(dir.path(), 48).is_err());
    assert!(first_page_thumbnail(&path, 0).is_err());
}
