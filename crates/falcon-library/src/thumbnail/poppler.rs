//! Linux PDF grid previews through the system's Poppler tools.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, absolute};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use image::{DynamicImage, ImageFormat, ImageReader, Limits};

use super::{QUICKLOOK_SIZE, QUICKLOOK_TIMEOUT, run_renderer};

pub(crate) fn pdf_preview(path: &Path) -> Option<DynamicImage> {
    // An absolute input path cannot be interpreted as an option or stdin.
    let path = absolute(path).ok()?;
    let out = tempfile::tempdir().ok()?;
    let prefix = out.path().join("page");
    let mut cmd = Command::new("pdftoppm");
    cmd.args([
        "-f",
        "1",
        "-l",
        "1",
        "-singlefile",
        "-cropbox",
        "-png",
        "-scale-to",
    ])
    .arg(QUICKLOOK_SIZE.to_string())
    .arg(path)
    .arg(&prefix);
    if !run_renderer(cmd, QUICKLOOK_TIMEOUT, &AtomicBool::new(false))
        .ok()?
        .success()
    {
        return None;
    }
    let file = File::open(prefix.with_extension("png")).ok()?;
    let max_bytes = 8 * u64::from(QUICKLOOK_SIZE).pow(2);
    if file.metadata().ok()?.len() > max_bytes {
        return None;
    }
    let mut reader = ImageReader::with_format(BufReader::new(file), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(QUICKLOOK_SIZE);
    limits.max_image_height = Some(QUICKLOOK_SIZE);
    limits.max_alloc = Some(max_bytes);
    reader.limits(limits);
    reader.decode().ok()
}
