use std::path::Path;

use crate::{Bitmap, Result};

/// Render the first page for a drag preview. The maximum edge is capped at 512
/// pixels and inputs over 64 MiB return an error. Run this on a worker thread.
pub fn first_page_thumbnail(path: &Path, max_px: usize) -> Result<Bitmap> {
    let max_px = max_px.min(512);
    if max_px == 0 {
        return Err(crate::Error("PDF thumbnail needs a positive size".into()));
    }
    render_input(path, bounded_input(path)?, max_px)
}

#[cfg(target_os = "macos")]
fn render_input(path: &Path, bytes: Vec<u8>, max_px: usize) -> Result<Bitmap> {
    crate::mac::thumbnail_from_bytes(path, &bytes, max_px)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn render_input(_path: &Path, _bytes: Vec<u8>, _max_px: usize) -> Result<Bitmap> {
    Err(crate::Error(
        "PDF thumbnails are unavailable on this platform".into(),
    ))
}

const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

fn bounded_input(path: &Path) -> Result<Vec<u8>> {
    use std::fs::{self, File};
    use std::io::Read;

    let io_error = |error: std::io::Error| crate::Error(error.to_string());
    let too_large = || crate::Error("PDF exceeds the thumbnail input size limit".into());
    let metadata = fs::metadata(path).map_err(io_error)?;
    if !metadata.is_file() {
        return Err(crate::Error("PDF thumbnail input must be a file".into()));
    }
    if metadata.len() > MAX_INPUT_BYTES as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io_error)?
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn render_input(_path: &Path, bytes: Vec<u8>, max_px: usize) -> Result<Bitmap> {
    use craft_pdf::{OpenOptions, interpret::InterpreterSettings, raster, syntax::DecodeLimits};
    use std::sync::Arc;

    use crate::{Error, render_size};

    let options = OpenOptions {
        max_input_bytes: MAX_INPUT_BYTES,
        decode_limits: DecodeLimits::DEFAULT
            .with_max_decoded_stream(32 * 1024 * 1024)
            .with_max_decoded_image(64 * 1024 * 1024)
            .with_max_image_pixels(16 * 1024 * 1024),
    };
    let pdf = craft_pdf::open_with_options(Arc::new(bytes), None, &options)
        .map_err(|error| Error(error.to_string()))?;
    let page = pdf
        .pages()
        .first()
        .ok_or_else(|| Error("PDF has no first page".into()))?;
    let (w, h) = page.render_dimensions();
    let scale = max_px as f32 / w.max(h);
    let (width, height) = render_size((f64::from(w), f64::from(h)), f64::from(scale), max_px);
    let image = raster::render(
        page,
        &raster::RenderCache::new(),
        &InterpreterSettings::default(),
        &raster::Options {
            scale: [scale; 2],
            size: Some([width as u32, height as u32]),
            background: [255; 4],
            max_coverage: Some(16 * 1024 * 1024),
            ..Default::default()
        },
    )
    .map_err(|error| Error(error.to_string()))?;
    if !image.diagnostics.is_empty() {
        return Err(Error("PDF thumbnail render omitted page content".into()));
    }
    Ok(Bitmap {
        width,
        height,
        rgba: image.bytes().to_vec(),
    })
}
