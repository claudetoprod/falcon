//! The preview for grid drags and the handoff to a native file drag.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, TextureHandle, Vec2, vec2,
};
use falcon_library::Library;
use falcon_library::model::Item;
use image::{Rgba, RgbaImage};

use crate::app::{App, DragItems};
use crate::loader::{Tier, drag_job};
use crate::locale::{tr_n, trf};
use crate::theme::{self as t, font};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use self::linux as native;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "macos")]
use self::macos as native;
#[cfg(target_os = "windows")]
use self::windows as native;

const GHOST_MAX_SIDE: f32 = 84.0;
const GHOST_PAD: f32 = 4.0;
const NATIVE_PAD: u32 = 6;

pub(crate) struct FileDrag {
    files: Vec<PathBuf>,
    image: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct NativeDrag {
    status: Arc<Mutex<DragStatus>>,
    files: HashSet<PathBuf>,
}

#[derive(Default, PartialEq)]
enum DragStatus {
    #[default]
    Idle,
    Active,
    /// The OS accepted a drop back into Falcon. Winit may still owe that batch.
    Returned,
}

impl NativeDrag {
    pub(crate) fn active(&self) -> bool {
        *self.status.lock().unwrap() == DragStatus::Active
    }

    pub(crate) fn filter_incoming(&mut self, drops: &mut Vec<PathBuf>) {
        let mut status = self.status.lock().unwrap();
        match *status {
            DragStatus::Active => drops.retain(|path| !self.files.remove(path)),
            DragStatus::Returned if !drops.is_empty() => {
                // Winit queues all paths in one native drop together. Empty
                // redraws between native completion and that batch are fine.
                drops.retain(|path| !self.files.contains(path));
                self.files.clear();
                *status = DragStatus::Idle;
            }
            DragStatus::Returned => {}
            DragStatus::Idle => self.files.clear(),
        }
    }
}

fn native_drag_supported(frame: &eframe::Frame) -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        native::supported(frame)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = frame;
        false
    }
}

#[cfg(target_os = "linux")]
pub(crate) enum NativeFileDrop {
    Committed { id: u64, position: Pos2 },
    Received { id: u64, paths: Vec<PathBuf> },
}

#[cfg(target_os = "linux")]
pub(crate) fn observe(frame: &eframe::Frame, ctx: &egui::Context) -> Vec<NativeFileDrop> {
    linux::observe(frame, ctx)
}

#[cfg(target_os = "linux")]
pub(crate) fn shutdown() {
    linux::shutdown();
}

#[cfg(target_os = "linux")]
pub(crate) fn drop_position(ctx: &egui::Context) -> Option<Pos2> {
    linux::drop_position(ctx)
}

impl App {
    /// Give the loader a turn before the pointer leaves the window.
    fn prepare_drag_preview(&mut self, lib: &Library, item: &Item) {
        let loader = &mut self.ws.loader;
        if loader.drag_preview(&item.id).is_some() || loader.has_failed(&item.id, Tier::Drag) {
            return;
        }
        let use_thumbnail = !loader.has_failed(&item.id, Tier::Grid);
        if let Some(job) = drag_job(item, lib.root(), use_thumbnail) {
            self.ws.frame_jobs.insert(0, job);
        }
    }

    pub(crate) fn drag_out(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        lib: &Library,
    ) -> Option<FileDrag> {
        let (drag, held) = held_grid_drag(ctx, self.native_drag.active())?;
        if held == HeldPointer::Outside && native_drag_supported(frame) {
            return self.prepare_file_drag(ctx, lib, &drag);
        }
        if let HeldPointer::Inside(pos) = held
            && let Some(item) = lib.item(&drag.grabbed)
            && self.ws.order.contains(&item.id)
        {
            self.prepare_drag_preview(lib, item);
            let texture = self.ws.loader.drag_texture(ctx, &item.id);
            draw_drag_ghost(ctx, item, texture.as_ref(), drag.ids.len(), pos);
        }
        None
    }

    fn prepare_file_drag(
        &mut self,
        ctx: &egui::Context,
        lib: &Library,
        drag: &DragItems,
    ) -> Option<FileDrag> {
        let items = outgoing_items(lib, &drag.ids, &self.ws.org.unlocked);
        egui::DragAndDrop::clear_payload(ctx);
        ctx.stop_dragging();
        let item = items
            .iter()
            .find(|item| item.id == drag.grabbed)
            .or(items.first())?;
        let files = items
            .iter()
            .map(|item| item.original_path(lib.root()))
            .collect();
        let preview = self.ws.loader.drag_preview(&item.id);
        match encode_drag_card(preview, items.len()) {
            Ok(image) => Some(FileDrag { files, image }),
            Err(error) => {
                self.flash_error(trf("Could not drag out: {error}", &[("error", &error)]));
                None
            }
        }
    }

    // Windows runs a native event loop until the drop. The caller releases
    // the library lock before starting a native session on any platform.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(crate) fn start_file_drag(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        drag: FileDrag,
    ) {
        let drag = match absolute_paths(drag.files) {
            Ok(files) => FileDrag { files, ..drag },
            Err(error) => {
                let error = error.to_string();
                self.flash_error(trf("Could not drag out: {error}", &[("error", &error)]));
                return;
            }
        };
        let status = self.native_drag.status.clone();
        self.native_drag.files = drag.files.iter().cloned().collect();
        *status.lock().unwrap() = DragStatus::Active;
        let redraw = ctx.clone();
        if let Err(error) = native::start(frame, drag.files, drag.image, move |returned| {
            *status.lock().unwrap() = if returned {
                DragStatus::Returned
            } else {
                DragStatus::Idle
            };
            redraw.request_repaint();
        }) {
            *self.native_drag.status.lock().unwrap() = DragStatus::Idle;
            self.native_drag.files.clear();
            self.flash_error(trf("Could not drag out: {error}", &[("error", &error)]));
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn absolute_paths(files: Vec<PathBuf>) -> std::io::Result<Vec<PathBuf>> {
    // Export and track the same paths when the library root is relative.
    // Making a path absolute does not open the file.
    files.into_iter().map(std::path::absolute).collect()
}

fn outgoing_items<'a>(
    lib: &'a Library,
    ids: &[String],
    unlocked: &HashSet<String>,
) -> Vec<&'a Item> {
    let hidden = crate::organize::hidden_folders(&lib.metadata.folders, unlocked);
    ids.iter()
        .filter_map(|id| lib.item(id))
        .filter(|item| !crate::organize::in_hidden(item, &hidden))
        .collect()
}

#[derive(Debug, PartialEq)]
enum HeldPointer {
    Inside(Pos2),
    Outside,
}

fn held_grid_drag(ctx: &egui::Context, active: bool) -> Option<(Arc<DragItems>, HeldPointer)> {
    if active || ctx.viewport_id() != egui::ViewportId::ROOT {
        return None;
    }
    let drag = egui::DragAndDrop::payload::<DragItems>(ctx)?;
    if ctx.input(drag_cancelled) {
        egui::DragAndDrop::clear_payload(ctx);
        return None;
    }
    let window = ctx.content_rect();
    ctx.input(|input| held_pointer(input, window))
        .map(|held| (drag, held))
}

fn drag_cancelled(input: &egui::InputState) -> bool {
    !input.focused
        || input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Touch {
                    phase: egui::TouchPhase::Cancel | egui::TouchPhase::End,
                    ..
                }
            )
        })
}

fn held_pointer(input: &egui::InputState, window: Rect) -> Option<HeldPointer> {
    if !input.pointer.primary_down() || input.pointer.primary_released() {
        return None;
    }
    match input.pointer.latest_pos() {
        Some(pos) if window.contains(pos) => Some(HeldPointer::Inside(pos)),
        Some(_) => Some(HeldPointer::Outside),
        // winit reports leaving the client area as CursorLeft on some desktops.
        None if input.events.contains(&egui::Event::PointerGone) => Some(HeldPointer::Outside),
        None => None,
    }
}

fn draw_drag_ghost(
    ctx: &egui::Context,
    item: &Item,
    texture: Option<&TextureHandle>,
    count: usize,
    pos: Pos2,
) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("drag-ghost"),
    ));
    let size = texture.map_or(Vec2::splat(64.0), |tex| {
        let size = tex.size_vec2();
        size * (GHOST_MAX_SIDE / size.x.max(size.y)).min(1.0)
    });
    let card = Rect::from_center_size(pos, size + Vec2::splat(GHOST_PAD * 2.0));
    let rounded = CornerRadius::same(8);
    let edge = Stroke::new(1.0, t::p().card_border);
    if count > 1 {
        let back = card.translate(vec2(5.0, 5.0));
        painter.rect_filled(back, rounded, t::p().field);
        painter.rect_stroke(back, rounded, edge, StrokeKind::Inside);
    }
    painter.rect_filled(card, rounded, t::p().panel);
    painter.rect_stroke(card, rounded, edge, StrokeKind::Inside);
    if let Some(tex) = texture {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(tex.id(), card.shrink(GHOST_PAD), uv, Color32::WHITE);
    } else {
        let label = if item.ext.is_empty() {
            "FILE".to_string()
        } else {
            item.ext.to_uppercase()
        };
        painter.text(
            pos,
            egui::Align2::CENTER_CENTER,
            label,
            font(12.0),
            t::p().text_muted,
        );
    }
    if count > 1 {
        let text = tr_n(count, "{n} item", "{n} items");
        let galley = painter.layout_no_wrap(text, font(11.5), Color32::WHITE);
        let size = galley.size() + vec2(14.0, 6.0);
        let corner = egui::pos2(card.right() + 4.0, card.bottom() + 10.0);
        let pill = Rect::from_min_size(corner - size, size);
        painter.rect_filled(pill, CornerRadius::same(9), t::p().primary);
        painter.galley(pill.min + vec2(7.0, 3.0), galley, Color32::WHITE);
    }
}

/// The front card stays under the pointer, with equal transparent margins
/// to balance the offset backing card in the centered native drag image.
fn encode_drag_card(preview: Option<&RgbaImage>, count: usize) -> image::ImageResult<Vec<u8>> {
    let (w, h) = preview.map_or((64, 64), RgbaImage::dimensions);
    let stack = if count > 1 { 6 } else { 0 };
    let (card_w, card_h) = (w + NATIVE_PAD * 2, h + NATIVE_PAD * 2);
    let mut canvas = RgbaImage::new(card_w + stack * 2, card_h + stack * 2);
    if stack > 0 {
        let back = drag_card(card_w, card_h, Rgba([39, 42, 47, 255]));
        let offset = i64::from(stack * 2);
        image::imageops::overlay(&mut canvas, &back, offset, offset);
    }
    let mut front = drag_card(card_w, card_h, Rgba([56, 59, 66, 255]));
    if let Some(preview) = preview {
        let pad = i64::from(NATIVE_PAD);
        image::imageops::overlay(&mut front, preview, pad, pad);
    } else {
        // A small page outline stands in until the loader has a picture.
        let page = drag_card(24, 32, Rgba([106, 111, 122, 255]));
        image::imageops::overlay(
            &mut front,
            &page,
            i64::from((card_w - page.width()) / 2),
            i64::from((card_h - page.height()) / 2),
        );
    }
    image::imageops::overlay(&mut canvas, &front, i64::from(stack), i64::from(stack));
    let mut out = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new_with_quality(
            &mut out,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::NoFilter,
        ),
        canvas.as_raw(),
        canvas.width(),
        canvas.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(out)
}

fn drag_card(w: u32, h: u32, fill: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let edge_x = x.min(w - 1 - x);
        let edge_y = y.min(h - 1 - y);
        if edge_x + edge_y < 2 {
            Rgba([0, 0, 0, 0])
        } else if edge_x == 0 || edge_y == 0 || edge_x + edge_y == 2 {
            Rgba([126, 130, 139, 255])
        } else {
            fill
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_drag_can_leave_by_coordinate_or_cursor_left() {
        let ctx = egui::Context::default();
        let inside = egui::pos2(100.0, 100.0);
        let window = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let button = |pressed| egui::Event::PointerButton {
            pos: inside,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run = |events, focused, set_payload, expected| {
            let input = egui::RawInput {
                events,
                focused,
                screen_rect: Some(window),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx();
                if set_payload {
                    egui::DragAndDrop::set_payload(
                        ctx,
                        DragItems {
                            ids: vec!["x".into()],
                            grabbed: "x".into(),
                        },
                    );
                }
                let actual = held_grid_drag(ctx, false).map(|(_, held)| held);
                assert_eq!(actual, expected);
                assert!(held_grid_drag(ctx, true).is_none());
            });
            output.textures_delta.clear();
        };
        run(
            vec![button(true)],
            true,
            true,
            Some(HeldPointer::Inside(inside)),
        );
        run(
            vec![egui::Event::PointerMoved(egui::pos2(-1.0, 100.0))],
            true,
            false,
            Some(HeldPointer::Outside),
        );
        run(
            vec![egui::Event::PointerGone],
            true,
            false,
            Some(HeldPointer::Outside),
        );
        run(vec![], true, false, None);
        run(
            vec![button(false), egui::Event::PointerGone],
            true,
            false,
            None,
        );
        run(
            vec![button(true)],
            true,
            true,
            Some(HeldPointer::Inside(inside)),
        );
        run(vec![egui::Event::PointerGone], false, false, None);
        run(vec![egui::Event::PointerGone], true, false, None);
        for phase in [egui::TouchPhase::Cancel, egui::TouchPhase::End] {
            let touch_end = egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(0),
                phase,
                pos: inside,
                force: None,
            };
            run(vec![touch_end, egui::Event::PointerGone], true, true, None);
        }
        run(
            vec![button(true)],
            true,
            true,
            Some(HeldPointer::Inside(inside)),
        );
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        run(vec![escape, egui::Event::PointerGone], true, false, None);
    }

    #[test]
    fn native_picture_keeps_the_front_card_centered() {
        let pixel = Rgba([60, 150, 230, 255]);
        let photo = RgbaImage::from_pixel(48, 24, pixel);
        let png = |preview, count| {
            let bytes = encode_drag_card(preview, count).unwrap();
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                .unwrap()
                .into_rgba8()
        };
        let single = png(Some(&photo), 1);
        assert_eq!(single.dimensions(), (60, 36));
        assert_eq!(*single.get_pixel(30, 18), pixel);
        let stack = png(Some(&photo), 5);
        assert_eq!(stack.dimensions(), (72, 48));
        assert_eq!(*stack.get_pixel(36, 24), pixel);
        assert_eq!(stack.get_pixel(3, 12).0[3], 0);
        assert_eq!(stack.get_pixel(69, 25).0[3], 255);
        let placeholder = png(None, 1);
        assert_ne!(placeholder.get_pixel(38, 38), placeholder.get_pixel(10, 10));
    }

    #[test]
    fn native_drag_omits_items_in_locked_descendant_folders() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::create(dir.path().join("Drag.library")).unwrap();
        let locked = lib.create_folder(None, "Locked").unwrap();
        let child = lib.create_folder(Some(&locked), "Child").unwrap();
        let source = dir.path().join("document.txt");
        std::fs::write(&source, "native drag fixture").unwrap();
        let public = lib.import_file(&source, &Default::default()).unwrap();
        let private = lib
            .import_file(
                &source,
                &falcon_library::import::ImportOptions {
                    folders: vec![child],
                    ..Default::default()
                },
            )
            .unwrap();
        lib.set_folder_password(&locked, Some(("password", "hint")))
            .unwrap();
        let selected = [private.clone(), public.clone()];
        let items = outgoing_items(&lib, &selected, &HashSet::new());
        assert_eq!(
            items.iter().map(|item| &item.id).collect::<Vec<_>>(),
            [&public]
        );
        let items = outgoing_items(&lib, &selected, &HashSet::from([locked]));
        assert_eq!(
            items.iter().map(|item| &item.id).collect::<Vec<_>>(),
            [&private, &public]
        );
    }

    #[test]
    fn a_late_self_drop_does_not_reimport_the_original() {
        let original = PathBuf::from("original.png");
        let early = PathBuf::from("early.png");
        let another = PathBuf::from("another.png");
        let mut native = NativeDrag {
            status: Arc::new(Mutex::new(DragStatus::Active)),
            files: HashSet::from([original.clone(), early.clone()]),
        };
        let mut drops = vec![early];
        native.filter_incoming(&mut drops);
        assert!(drops.is_empty());
        *native.status.lock().unwrap() = DragStatus::Returned;
        native.filter_incoming(&mut Vec::new());
        native.filter_incoming(&mut Vec::new());
        let mut drops = vec![original.clone(), another.clone()];
        native.filter_incoming(&mut drops);
        assert_eq!(drops, [another]);
        let mut later = vec![original.clone()];
        native.filter_incoming(&mut later);
        assert_eq!(later, [original]);
    }

    #[test]
    fn a_drag_which_does_not_return_allows_an_independent_drop_of_the_original() {
        let original = PathBuf::from("original.png");
        let mut native = NativeDrag {
            status: Arc::new(Mutex::new(DragStatus::Idle)),
            files: HashSet::from([original.clone()]),
        };
        let mut later = vec![original.clone()];
        native.filter_incoming(&mut later);
        assert_eq!(later, [original]);
    }
}
