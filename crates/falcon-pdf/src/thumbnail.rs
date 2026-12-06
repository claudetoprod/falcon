use std::path::Path;

use crate::{Bitmap, Error, Result};

/// Render the first page for a drag preview on a worker thread. The longest
/// edge is capped at 512 pixels and inputs over 64 MiB return an error.
pub fn first_page_thumbnail(path: &Path, max_px: usize) -> Result<Bitmap> {
    let max_px = max_px.min(512);
    if max_px == 0 {
        return Err(Error("PDF thumbnail needs a positive size".into()));
    }
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    {
        let bytes = crate::reader::read_pdf(path, 64)?;
        crate::Document::open_bytes(bytes, None)?.thumbnail(0, max_px)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    crate::Document::open(path)?.thumbnail(0, max_px)
}
