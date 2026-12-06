//! PDF preview fallback for platforms outside the shared reader.

use std::path::Path;

use crate::{
    Attachment, Bitmap, Error, Hit, Info, Layer, LayerNode, Link, OutlineEntry, Rect, Result,
    SearchOptions, Selection,
};

const READER_UNAVAILABLE: &str = "the PDF reader is available on macOS, Linux, and Windows";

/// PDF printing requires the shared reader.
pub fn print(
    _path: &Path,
    _password: Option<&str>,
    _title: &str,
    _layers: Option<&[bool]>,
) -> Result<bool> {
    Err(Error(
        "PDF printing is available on macOS, Linux, and Windows".into(),
    ))
}

/// PDF printing requires the shared reader.
pub fn open_for_print(
    _path: &Path,
    _password: Option<&str>,
    _layers: Option<&[bool]>,
) -> Result<Document> {
    Err(Error(
        "PDF printing is available on macOS, Linux, and Windows".into(),
    ))
}

/// A placeholder for the preview fallback.
pub struct Document {
    _private: (),
}

impl Document {
    pub fn open(_path: &Path) -> Result<Document> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
    pub fn open_with_password(_path: &Path, _password: Option<&str>) -> Result<Document> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
    pub fn info(&self) -> Info {
        Info::default()
    }
    pub fn page_count(&self) -> usize {
        0
    }
    pub fn title(&self) -> Option<String> {
        None
    }
    pub fn page_size(&self, _i: usize) -> Option<(f64, f64)> {
        None
    }
    pub fn page_sizes(&self) -> Vec<(f64, f64)> {
        Vec::new()
    }
    pub fn render(&self, _i: usize, _scale: f64, _max_px: usize) -> Result<Bitmap> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
    pub fn render_part(&self, _i: usize, _part: Rect, _w: usize, _h: usize) -> Result<Bitmap> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
    pub fn thumbnail(&self, _i: usize, _max_px: usize) -> Result<Bitmap> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
    pub fn text(&self, _i: usize) -> String {
        String::new()
    }
    pub fn search(&self, _text: &str, _options: SearchOptions) -> Vec<Hit> {
        Vec::new()
    }
    pub fn selection(&self, _page: usize, _from: (f64, f64), _to: (f64, f64)) -> Selection {
        Selection::default()
    }
    pub fn outline(&self) -> Vec<OutlineEntry> {
        Vec::new()
    }
    pub fn links(&self, _i: usize) -> Vec<Link> {
        Vec::new()
    }
    pub fn attachments(&self) -> Vec<Attachment> {
        Vec::new()
    }
    pub fn attachment_data(&self, _i: usize) -> Result<Vec<u8>> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
    pub fn layers(&self) -> Vec<Layer> {
        Vec::new()
    }
    pub fn layer_tree(&self) -> Option<Vec<LayerNode>> {
        None
    }
    pub fn set_layers(&mut self, _visible: &[bool]) -> Result<()> {
        Err(Error(READER_UNAVAILABLE.into()))
    }
}
