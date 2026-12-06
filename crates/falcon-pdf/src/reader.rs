//! Shared reader backed by PdfCraft's inspection and raster APIs.

use std::cell::RefCell;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use pdfcraft_render::{DocInfo, PageRenderer, PageText, RenderConfig, RenderRequest, Tile};

use crate::{Bitmap, Error, Info, NEEDS_PASSWORD, Rect, Result, WRONG_PASSWORD, render_size};

mod navigation;
pub mod print;
mod text;
pub use print::open_for_print;

/// A document owned by the thread that opened it.
pub struct Document {
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) password: Option<String>,
    pub(crate) info: DocInfo,
    created: Option<f64>,
    modified: Option<f64>,
    pub(crate) config: RefCell<RenderConfig>,
    pub(crate) renderer: RefCell<PageRenderer>,
    pub(crate) base_text_renderer: RefCell<Option<PageRenderer>>,
    pub(crate) text_cache: RefCell<Option<(usize, Arc<PageText>)>>,
}

pub(crate) fn read_pdf(path: &Path, limit_mib: u64) -> Result<Vec<u8>> {
    let limit = limit_mib * 1024 * 1024;
    let io_error = |error: std::io::Error| Error(error.to_string());
    let too_large = || {
        Error(format!(
            "the PDF exceeds the {limit_mib} MiB input size limit"
        ))
    };
    let file = std::fs::File::open(path).map_err(io_error)?;
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file() {
        return Err(Error("PDF input must be a file".into()));
    }
    if metadata.len() > limit {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

impl Document {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_password(path, None)
    }

    pub fn open_with_password(path: &Path, password: Option<&str>) -> Result<Self> {
        // PdfCraft's CLI uses the same 512 MiB bound for a file it opens.
        let bytes = read_pdf(path, 512)?;
        Self::open_bytes(bytes, password)
    }

    pub(crate) fn open_bytes(data: Vec<u8>, password: Option<&str>) -> Result<Self> {
        let bytes = Arc::new(data);
        let info =
            pdfcraft_render::inspect(bytes.clone(), password).map_err(|error| match error {
                pdfcraft_render::OpenError::NeedsPassword => Error(NEEDS_PASSWORD.into()),
                pdfcraft_render::OpenError::WrongPassword => Error(WRONG_PASSWORD.into()),
                other => Error(other.to_string()),
            })?;
        let (created, modified) = document_dates(bytes.clone(), password);
        let config = RenderConfig {
            password: password.map(Arc::from),
            ..RenderConfig::default().on_screen()
        };
        let renderer = PageRenderer::new(bytes.clone(), config.clone());
        Ok(Self {
            bytes,
            password: password.map(str::to_owned),
            info,
            created,
            modified,
            config: RefCell::new(config),
            renderer: RefCell::new(renderer),
            base_text_renderer: RefCell::default(),
            text_cache: RefCell::default(),
        })
    }

    pub(super) fn reset_renderer(&self) {
        *self.renderer.borrow_mut() =
            PageRenderer::new(self.bytes.clone(), self.config.borrow().clone());
    }

    pub fn page_count(&self) -> usize {
        self.info.pages.len()
    }
    pub fn title(&self) -> Option<String> {
        self.info.title.clone()
    }
    pub fn info(&self) -> Info {
        let version = self
            .info
            .pdf_version
            .trim_start_matches("PDF-")
            .split_once('.')
            .and_then(|(major, minor)| Some((major.parse().ok()?, minor.parse().ok()?)))
            .unwrap_or_default();
        Info {
            title: self.info.title.clone(),
            author: self.info.author.clone(),
            subject: self.info.subject.clone(),
            keywords: self.info.keywords.clone(),
            creator: self.info.creator.clone(),
            producer: self.info.producer.clone(),
            created: self.created,
            modified: self.modified,
            version,
            pages: self.page_count(),
            encrypted: self.info.encrypted,
        }
    }
    pub fn page_size(&self, i: usize) -> Option<(f64, f64)> {
        self.info
            .pages
            .get(i)
            .map(|p| (f64::from(p.width), f64::from(p.height)))
    }
    pub fn page_sizes(&self) -> Vec<(f64, f64)> {
        self.info
            .pages
            .iter()
            .map(|p| (f64::from(p.width), f64::from(p.height)))
            .collect()
    }
    pub fn render(&self, i: usize, scale: f64, max_px: usize) -> Result<Bitmap> {
        let size = self
            .page_size(i)
            .ok_or_else(|| Error(format!("no page {}", i + 1)))?;
        let (w, h) = render_size(size, scale, max_px.max(1));
        self.render_part(
            i,
            Rect {
                x: 0.0,
                y: 0.0,
                w: size.0,
                h: size.1,
            },
            w,
            h,
        )
    }
    pub fn thumbnail(&self, i: usize, max_px: usize) -> Result<Bitmap> {
        let size = self
            .page_size(i)
            .ok_or_else(|| Error(format!("no page {}", i + 1)))?;
        self.render(i, max_px as f64 / size.0.max(size.1).max(1.0), max_px)
    }
    pub fn render_part(&self, i: usize, part: Rect, w: usize, h: usize) -> Result<Bitmap> {
        let page_size = self
            .page_size(i)
            .ok_or_else(|| Error(format!("no page {}", i + 1)))?;
        let (w, h) = (w.max(1), h.max(1));
        let len = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(4))
            .filter(|&n| n <= 256_000_000)
            .ok_or_else(|| Error("PDF render exceeds the pixel limit".into()))?;
        let mut rgba = vec![255; len];
        if !(part.x.is_finite() && part.y.is_finite() && part.w.is_finite() && part.h.is_finite()) {
            return Err(Error("invalid PDF render rectangle".into()));
        }
        if part.w <= 0.0 || part.h <= 0.0 {
            return Ok(Bitmap {
                width: w,
                height: h,
                rgba,
            });
        }
        let scale = ((w as f64 / part.w).max(h as f64 / part.h)).clamp(0.01, 400.0);
        let (x0, y0) = (
            (part.x * scale).floor().max(0.0),
            (part.y * scale).floor().max(0.0),
        );
        let (x1, y1) = (
            ((part.x + part.w) * scale)
                .ceil()
                .clamp(0.0, (page_size.0 * scale).ceil()),
            ((part.y + part.h) * scale)
                .ceil()
                .clamp(0.0, (page_size.1 * scale).ceil()),
        );
        if x1 > u32::MAX as f64 || y1 > u32::MAX as f64 {
            return Err(Error("PDF render coordinates exceed the limit".into()));
        }
        let (x0, y0, x1, y1) = (x0 as u32, y0 as u32, x1 as u32, y1 as u32);
        let pixels = u64::from(x1.saturating_sub(x0)) * u64::from(y1.saturating_sub(y0));
        if pixels > pdfcraft_render::MAX_PIXELS as u64 {
            return Err(Error("PDF render exceeds the pixel limit".into()));
        }
        let mut renderer = self.renderer.borrow_mut();
        for ty in (y0..y1).step_by(4096) {
            for tx in (x0..x1).step_by(4096) {
                let tile = Tile {
                    x: tx,
                    y: ty,
                    w: (x1 - tx).min(4096),
                    h: (y1 - ty).min(4096),
                };
                let result = renderer.render(RenderRequest {
                    page: i,
                    tile: Some(tile),
                    scale: scale as f32,
                    ..Default::default()
                });
                if let Some(error) = result.error {
                    return Err(Error(error));
                }
                let range = |start: u32, length: u32, origin: f64, points: f64, pixels: usize| {
                    let map = |source: u32| {
                        (((f64::from(source) / scale - origin) * pixels as f64 / points) - 0.5)
                            .ceil()
                            .clamp(0.0, pixels as f64) as usize
                    };
                    map(start)..map(start + length)
                };
                let rows = range(ty, result.height, part.y, part.h, h);
                let columns = range(tx, result.width, part.x, part.w, w);
                for oy in rows {
                    let sy = ((part.y + (oy as f64 + 0.5) * part.h / h as f64) * scale).floor();
                    if sy < ty as f64 || sy >= (ty + result.height) as f64 {
                        continue;
                    }
                    for ox in columns.clone() {
                        let sx = ((part.x + (ox as f64 + 0.5) * part.w / w as f64) * scale).floor();
                        if sx < tx as f64 || sx >= (tx + result.width) as f64 {
                            continue;
                        }
                        let src =
                            (((sy as u32 - ty) * result.width + (sx as u32 - tx)) as usize) * 4;
                        let dst = (oy * w + ox) * 4;
                        rgba[dst..dst + 4].copy_from_slice(&result.rgba[src..src + 4]);
                    }
                }
            }
        }
        Ok(Bitmap {
            width: w,
            height: h,
            rgba,
        })
    }
}

// Read the Info dictionary once at open. PdfCraft's public DocInfo does not
// expose these two fields; its COS reader resolves and decrypts the strings.
fn document_dates(bytes: Arc<Vec<u8>>, password: Option<&str>) -> (Option<f64>, Option<f64>) {
    let Some(doc) = pdfcraft_cos::Document::open_with_password(bytes, password).ok() else {
        return (None, None);
    };
    let Some(info) = doc.trailer().get(b"Info").map(|value| doc.resolve(value)) else {
        return (None, None);
    };
    let Some(info) = info.as_dict() else {
        return (None, None);
    };
    let date = |key: &[u8]| {
        let object = doc.resolve(info.get(key)?);
        let pdfcraft_cos::Object::String(value) = &*object else {
            return None;
        };
        let text = value.to_text();
        let body = text.trim().strip_prefix("D:").unwrap_or(text.trim());
        let count = body.bytes().take_while(u8::is_ascii_digit).count();
        if !(4..=14).contains(&count) || count % 2 != 0 {
            return None;
        }
        let (digits, zone) = body.split_at(count);
        // PDF date components after the year are optional. PdfCraft uses
        // January, the first day, midnight and UTC for omitted components.
        let mut full = digits.to_string();
        full.push_str(&"0101000000"[count - 4..]);
        full.push_str(if zone.is_empty() { "Z" } else { zone });
        let value = pdf_lopdf::Object::string_literal(full).as_datetime()?;
        let parsed: chrono::DateTime<chrono::FixedOffset> = value.try_into().ok()?;
        Some(parsed.timestamp() as f64)
    };
    (date(b"CreationDate"), date(b"ModDate"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf(info: &str) -> tempfile::NamedTempFile {
        use std::io::Write;
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>".to_string(),
            format!("<< {info} >>"),
        ];
        let mut data = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(data.len());
            data.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, object).as_bytes());
        }
        let xref = data.len();
        data.extend_from_slice(b"xref\n0 5\n0000000000 65535 f \n");
        for offset in offsets {
            data.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        data.extend_from_slice(
            format!("trailer\n<< /Size 5 /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF\n")
                .as_bytes(),
        );
        file.write_all(&data).unwrap();
        file
    }

    #[test]
    fn document_dates_read_pdf_zones_and_absent_values() {
        let file = pdf("/CreationDate (D:20240102030405+02'00') /ModDate (D:20240102010405Z)");
        let info = Document::open(file.path()).unwrap().info();
        assert_eq!(info.created, info.modified);
        assert!(info.created.is_some());
        let unzoned = pdf("/CreationDate (D:20240102010405) /ModDate (D:20240102)");
        let unzoned_info = Document::open(unzoned.path()).unwrap().info();
        assert_eq!(unzoned_info.created, info.created);
        assert!(unzoned_info.modified.is_some());
        let short = pdf("/CreationDate (D:2024) /ModDate (D:20240101000000Z)");
        let short_info = Document::open(short.path()).unwrap().info();
        assert!(short_info.created.is_some());
        assert_eq!(short_info.created, short_info.modified);
        let empty = pdf("");
        let info = Document::open(empty.path()).unwrap().info();
        assert_eq!((info.created, info.modified), (None, None));
    }

    #[test]
    fn rejects_files_over_pdfcraft_input_limit_before_reading() {
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(512 * 1024 * 1024 + 1).unwrap();
        let error = match Document::open(file.path()) {
            Ok(_) => panic!("an oversized PDF must be rejected"),
            Err(error) => error,
        };
        assert!(error.0.contains("512 MiB"));
    }
}
