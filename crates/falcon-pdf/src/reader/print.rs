//! Prepare print sheets with PdfCraft and send them to the system spooler.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use craft_pdf::write_raster::print as raster_pdf;
use pdfcraft_cos::{Dict, ObjRef, Object, SaveOptions};
use pdfcraft_print::{Layout, Settings, Subset, spool};
use pdfcraft_render::{PRINT_TAG, PageRenderer, RenderRequest, effective_scale};

use super::Document;
use crate::{Error, Result};

pub use pdfcraft_print::spool::Printer;
pub use pdfcraft_print::{Orientation, PAPERS, SizeMode, matching_paper};

pub enum Pages {
    All,
    Current(usize),
    Range(String),
}

impl Pages {
    pub fn select(&self, count: usize) -> Result<Vec<usize>> {
        match self {
            Self::All => pdfcraft_print::select_pages(count, None, &[], Subset::All, false),
            Self::Current(page) => {
                pdfcraft_print::select_listed(count, &[*page], Subset::All, false)
            }
            Self::Range(range) if range.trim().is_empty() => {
                return Err(Error("Enter a page range.".into()));
            }
            Self::Range(range) => {
                pdfcraft_print::select_pages(count, Some(range), &[], Subset::All, false)
            }
        }
        .map_err(error)
    }
}

pub struct Options {
    pub pages: Pages,
    pub paper: usize,
    pub orientation: Orientation,
    pub size: SizeMode,
}

pub enum Destination {
    Pdf(PathBuf),
    Printer { name: String, copies: u32 },
}

pub fn printers() -> Vec<Printer> {
    spool::printers()
}

/// Opens the document with the layer choices for this print job.
pub fn open_for_print(
    path: &Path,
    password: Option<&str>,
    layers: Option<&[bool]>,
) -> Result<Document> {
    let mut doc = Document::open_with_password(path, password)?;
    if let Some(visible) = layers {
        doc.set_layers(visible)?;
    }
    Ok(doc)
}

/// Prepares the selected sheets and writes the PDF or submits a print job.
pub fn print(
    path: &Path,
    password: Option<&str>,
    title: &str,
    layers: Option<&[bool]>,
    options: &Options,
    destination: Destination,
) -> Result<()> {
    let doc = open_for_print(path, password, layers)?;
    let mut source =
        pdfcraft_cos::Document::open_with_password(doc.bytes.clone(), password).map_err(error)?;
    let permissions = source.permissions();
    if permissions.is_some_and(|permission| !permission.print()) {
        return Err(Error("this PDF does not allow printing".into()));
    }
    if let Some(visible) = layers {
        set_print_layers(&mut source, &doc.info.layers, visible)?;
    }

    let paper = PAPERS
        .get(options.paper)
        .ok_or_else(|| Error("invalid paper size".into()))?;
    let settings = Settings {
        pages: options.pages.select(doc.page_count())?,
        paper: paper.1,
        orientation: options.orientation,
        layout: Layout::Size(options.size),
        ..Settings::default()
    };
    let bytes = if permissions.is_some_and(|permission| !permission.print_high_quality()) {
        low_resolution_print(&doc, &mut source, &settings)?
    } else {
        pdfcraft_print::impose(&source, &settings).map_err(error)?
    };

    match destination {
        Destination::Pdf(destination) => save_pdf(path, &destination, &bytes),
        Destination::Printer { name, copies } => {
            if name.is_empty() || (cfg!(unix) && name.starts_with('-')) {
                return Err(Error("invalid printer name".into()));
            }
            let job = spool::Job {
                printer: Some(name),
                copies,
                title: title.to_owned(),
                ..Default::default()
            };
            #[cfg(unix)]
            let job = {
                let mut job = job;
                job.options
                    .push(pdfcraft_print::paper_media_option(Some(paper.0), paper.1));
                let sheets = pdfcraft_print::layout(&doc.page_sizes(), &settings).map_err(error)?;
                pdfcraft_print::add_cups_orientation(&mut job.options, &sheets);
                job
            };
            spool::submit(&bytes, &job).map_err(error)?;
            Ok(())
        }
    }
}

// Match PdfCraft's DPI cap for the PDF permission that allows low-resolution printing only.
const LOW_RESOLUTION_PRINT_SCALE: f32 = 150.0 / 72.0;

fn low_resolution_print(
    doc: &Document,
    source: &mut pdfcraft_cos::Document,
    settings: &Settings,
) -> Result<Vec<u8>> {
    if settings.pages.len() > raster_pdf::MAX_PAGES {
        return Err(Error(
            "too many pages for a low-resolution print job".into(),
        ));
    }
    pdfcraft_print::keep_printed(source, settings.content);
    let filtered =
        pdfcraft_cos::write_incremental(source, &SaveOptions::default()).map_err(error)?;
    let mut config = doc.config.borrow().clone();
    config.hide_comments = false;
    config.for_print = true;
    let mut renderer = PageRenderer::new(Arc::new(filtered), config);
    let mut pages = Vec::with_capacity(settings.pages.len());
    let mut bytes_left = raster_pdf::Limits::default().input_bytes;
    for &page in &settings.pages {
        let (width, height) = doc
            .page_size(page)
            .ok_or_else(|| Error(format!("page {} does not exist", page + 1)))?;
        let scale = effective_scale(width as f32, height as f32, LOW_RESOLUTION_PRINT_SCALE);
        let rendered = renderer.render(RenderRequest {
            page,
            scale,
            tag: PRINT_TAG,
            ..Default::default()
        });
        if let Some(message) = rendered.error {
            return Err(Error(format!("page {}: {message}", page + 1)));
        }
        let samples = rendered
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let white = 255 - p[3];
                [
                    p[0].saturating_add(white),
                    p[1].saturating_add(white),
                    p[2].saturating_add(white),
                ]
            })
            .collect();
        let image = raster_pdf::PdfImage {
            width: rendered.width,
            height: rendered.height,
            channels: 3,
            data: raster_pdf::ImageData::Raw { bits: 8, samples },
            icc: None,
        }
        .deflated()
        .map_err(error)?;
        let image_len = match &image.data {
            raster_pdf::ImageData::Raw { samples, .. } => samples.len(),
            raster_pdf::ImageData::Jpeg(data) | raster_pdf::ImageData::Flate { data, .. } => {
                data.len()
            }
        };
        bytes_left = bytes_left
            .checked_sub(image_len)
            .ok_or_else(|| Error("low-resolution print job exceeds the PDF input limit".into()))?;
        pages.push(raster_pdf::PdfPage {
            width,
            height,
            images: vec![(
                image,
                raster_pdf::Placement {
                    x: 0.0,
                    y: 0.0,
                    width,
                    height,
                },
            )],
        });
    }

    let pictures = raster_pdf::write(&pages, &raster_pdf::PdfInfo::default()).map_err(error)?;
    let pictures = pdfcraft_cos::Document::open(Arc::new(pictures)).map_err(error)?;
    let settings = Settings {
        pages: (0..pages.len()).collect(),
        ..settings.clone()
    };
    pdfcraft_print::impose(&pictures, &settings).map_err(error)
}

/// Write the viewer's explicit layer choices into the print copy's default configuration.
fn set_print_layers(
    pdf: &mut pdfcraft_cos::Document,
    layers: &[pdfcraft_render::Layer],
    visible: &[bool],
) -> Result<()> {
    if layers.is_empty() {
        return Ok(());
    }
    let missing_layers = || Error("the PDF layer configuration could not be read".into());
    let root_id = pdf
        .trailer()
        .get(b"Root")
        .and_then(Object::as_ref)
        .ok_or_else(missing_layers)?;
    let mut root = pdf
        .get(root_id)
        .as_dict()
        .cloned()
        .ok_or_else(missing_layers)?;
    let mut properties = root
        .get(b"OCProperties")
        .and_then(|p| pdf.resolve(p).as_dict().cloned())
        .ok_or_else(missing_layers)?;
    let mut config = properties
        .get(b"D")
        .and_then(|d| pdf.resolve(d).as_dict().cloned())
        .unwrap_or_else(Dict::new);
    let (mut on, mut off) = (Vec::new(), Vec::new());
    for (layer, &shown) in layers.iter().zip(visible) {
        let id = ObjRef::new(layer.id.0, layer.id.1);
        let mut group = pdf.get(id).as_dict().cloned().ok_or_else(missing_layers)?;
        // The print copy uses the viewer's switches for these groups.
        if group.remove(b"Usage").is_some() {
            pdf.set(id, Object::Dict(group));
        }
        if shown {
            on.push(Object::Ref(id));
        } else {
            off.push(Object::Ref(id));
        }
    }
    config.set(b"BaseState".to_vec(), Object::name("ON"));
    config.set(b"ON".to_vec(), Object::Array(on));
    config.set(b"OFF".to_vec(), Object::Array(off));
    config.remove(b"AS");
    properties.set(b"D".to_vec(), Object::Dict(config));
    root.set(b"OCProperties".to_vec(), Object::Dict(properties));
    pdf.set(root_id, Object::Dict(root));
    Ok(())
}

fn save_pdf(source: &Path, destination: &Path, bytes: &[u8]) -> Result<()> {
    if destination.canonicalize().ok() == Some(source.canonicalize().map_err(error)?) {
        return Err(Error(
            "choose a different filename for the print copy".into(),
        ));
    }
    let dir = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(error)?;
    temp.write_all(bytes).map_err(error)?;
    temp.persist(destination).map_err(error)?;
    Ok(())
}

fn error(error: impl std::fmt::Display) -> Error {
    Error(error.to_string())
}
