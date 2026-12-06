//! Adapt PdfCraft's document structure and coordinates to the viewer API.

use std::collections::HashMap;
use std::sync::Arc;

use pdfcraft_cos::{Document as PdfObjects, ObjRef, Object};
use pdfcraft_render::{AttachmentSource, DestView, OutlineItem, PageInfo};

use super::Document;
use crate::{Attachment, Error, Layer, LayerNode, Link, LinkTarget, OrderItem, OutlineEntry, Rect};

impl Document {
    /// The table of contents in depth-first order.
    pub fn outline(&self) -> Vec<OutlineEntry> {
        let mut entries = Vec::new();
        outline_entries(&self.info.outline, 0, self.info.pages.len(), &mut entries);
        entries
    }

    /// Internal and URL link annotations in displayed page coordinates.
    pub fn links(&self, page: usize) -> Vec<Link> {
        let Some(source) = self.info.pages.get(page) else {
            return Vec::new();
        };
        self.info
            .links
            .iter()
            .filter(|link| link.page == page)
            .filter_map(|link| {
                let rect = link_rect(source, link.rect)?;
                let target = match &link.target {
                    pdfcraft_render::LinkTarget::Page(page, view) => LinkTarget::Page {
                        page: *page,
                        point: destination_point(self.info.pages.get(*page)?, *view),
                    },
                    pdfcraft_render::LinkTarget::Uri(uri) if !uri.trim().is_empty() => {
                        LinkTarget::Url(uri.clone())
                    }
                    _ => return None,
                };
                Some(Link { rect, target })
            })
            .collect()
    }

    /// Embedded files in catalog order, followed by page attachments.
    pub fn attachments(&self) -> Vec<Attachment> {
        self.embedded_attachments()
            .map(|attachment| Attachment {
                name: attachment.name.clone(),
                size: attachment.size.map(|size| size as u64),
                description: attachment.description.clone(),
            })
            .collect()
    }

    /// The decoded bytes of an entry in [Self::attachments].
    pub fn attachment_data(&self, index: usize) -> crate::Result<Vec<u8>> {
        let attachment = self
            .embedded_attachments()
            .nth(index)
            .ok_or_else(|| Error("the attachment can't be read".into()))?;
        pdfcraft_render::attachment_data(&self.bytes, self.password.as_deref(), attachment)
            .map_err(Error)
    }

    fn embedded_attachments(&self) -> impl Iterator<Item = &pdfcraft_render::Attachment> {
        // Only an embedded stream has a size in PdfCraft's inspection. The
        // viewer lists the document name tree before page annotations.
        let embedded = self
            .info
            .attachments
            .iter()
            .filter(|entry| entry.size.is_some());
        embedded
            .clone()
            .filter(|entry| matches!(entry.source, AttachmentSource::Document { .. }))
            .chain(
                embedded
                    .filter(|entry| matches!(entry.source, AttachmentSource::Annotation { .. })),
            )
    }

    /// The document's layers and their default visibility.
    pub fn layers(&self) -> Vec<Layer> {
        self.info
            .layers
            .iter()
            .map(|layer| Layer {
                name: layer.name.clone(),
                visible: layer.initial,
            })
            .collect()
    }

    /// The default configuration's order, or None when it has no order array.
    pub fn layer_tree(&self) -> Option<Vec<LayerNode>> {
        let layers = &self.info.layers;
        if layers.is_empty() {
            return None;
        }
        // PdfCraft's flattened rows omit unlisted layers and cannot distinguish
        // an empty /Order array from a missing one.
        let doc =
            PdfObjects::open_with_password(self.bytes.clone(), self.password.as_deref()).ok()?;
        let catalog = doc.resolve(doc.trailer().get(b"Root")?);
        let properties = doc.resolve(catalog.as_dict()?.get(b"OCProperties")?);
        let config = doc.resolve(properties.as_dict()?.get(b"D")?);
        let order = doc.resolve(config.as_dict()?.get(b"Order")?);
        let indices = layers
            .iter()
            .enumerate()
            .map(|(i, layer)| (ObjRef::new(layer.id.0, layer.id.1), i))
            .collect();
        let mut budget = MAX_ORDER_ITEMS;
        let items = order_items(&doc, order.as_array()?, &indices, 0, &mut budget);
        Some(crate::layer_tree(&items, layers.len()))
    }

    /// Applies one visibility flag per layer without writing to the source PDF.
    pub fn set_layers(&mut self, visible: &[bool]) -> crate::Result<()> {
        if visible.len() != self.info.layers.len() {
            return Err(Error(
                "the list of layers doesn't match the document".into(),
            ));
        }
        let defaults = self.info.layers.iter().map(|layer| layer.initial);
        let layers = if defaults.eq(visible.iter().copied()) {
            Vec::new()
        } else {
            self.info
                .layers
                .iter()
                .zip(visible)
                .map(|(layer, &visible)| {
                    let id = i32::try_from(layer.id.0)
                        .map_err(|_| Error("the PDF's layers can't be switched".into()))?;
                    Ok((id, i32::from(layer.id.1), visible))
                })
                .collect::<crate::Result<Vec<_>>>()?
        };
        let mut config = self.config.borrow_mut();
        if *config.layers == layers {
            return Ok(());
        }
        config.layers = Arc::new(layers);
        drop(config);
        self.reset_renderer();
        Ok(())
    }
}

fn outline_entries(
    items: &[OutlineItem],
    depth: usize,
    pages: usize,
    entries: &mut Vec<OutlineEntry>,
) {
    for item in items {
        entries.push(OutlineEntry {
            title: item.title.clone(),
            depth,
            page: item.page.filter(|&page| page < pages),
        });
        outline_entries(&item.children, depth + 1, pages, entries);
    }
}

fn link_rect(page: &PageInfo, bounds: [f32; 4]) -> Option<Rect> {
    let [x0, y0, x1, y1] = bounds.map(f64::from);
    if ![x0, y0, x1, y1].into_iter().all(f64::is_finite) {
        return None;
    }
    let [ax, ay] = page.user_to_view_f64(x0, y0);
    let [bx, by] = page.user_to_view_f64(x1, y1);
    let (w, h) = ((ax - bx).abs(), (ay - by).abs());
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some(Rect {
        x: ax.min(bx),
        y: ay.min(by),
        w,
        h,
    })
}

fn destination_point(page: &PageInfo, view: DestView) -> Option<(f64, f64)> {
    // A partial destination uses the displayed page edge for the unspecified
    // coordinate. Falcon's link type carries a point or a page, without zoom.
    let point = |left, top| {
        let [x, y] = page.dest_fraction(left, top, 0);
        (x.is_some() || y.is_some()).then(|| {
            (
                f64::from(x.unwrap_or(0.0)) * f64::from(page.width),
                f64::from(y.unwrap_or(0.0)) * f64::from(page.height),
            )
        })
    };
    match view {
        DestView::Xyz { left, top, .. } => point(left, top),
        DestView::FitH { top } => point(None, top),
        DestView::FitV { left } => point(left, None),
        DestView::FitR {
            rect: [left, bottom, right, top],
        } => {
            let (ax, ay) = point(Some(left), Some(top))?;
            let (bx, by) = point(Some(right), Some(bottom))?;
            Some((ax.min(bx), ay.min(by)))
        }
        DestView::Fit | DestView::Top => None,
    }
}

// Bound the raw traversal at Falcon's /Order depth and item limits.
const MAX_ORDER_DEPTH: usize = 10;
const MAX_ORDER_ITEMS: usize = 10_000;
const MAX_LABEL_CHARS: usize = 256;

fn order_items(
    doc: &PdfObjects,
    objects: &[Object],
    indices: &HashMap<ObjRef, usize>,
    depth: usize,
    budget: &mut usize,
) -> Vec<OrderItem> {
    let mut items = Vec::new();
    if depth > MAX_ORDER_DEPTH {
        return items;
    }
    for object in objects {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let reference = object.as_ref();
        if let Some(&index) = reference.as_ref().and_then(|id| indices.get(id)) {
            items.push(OrderItem::Group(index));
            continue;
        }
        let resolved = reference.map(|_| doc.resolve(object));
        let item = match resolved.as_deref().unwrap_or(object) {
            Object::Array(children) => {
                OrderItem::Array(order_items(doc, children, indices, depth + 1, budget))
            }
            Object::String(label) => {
                OrderItem::Text(label.text_chars().take(MAX_LABEL_CHARS).collect())
            }
            _ => OrderItem::Other,
        };
        items.push(item);
    }
    items
}
