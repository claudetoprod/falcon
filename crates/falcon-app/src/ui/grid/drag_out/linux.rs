//! Native drag sources for the Linux window backends.

use std::path::PathBuf;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::NativeFileDrop;

mod wayland;
mod x11;

fn x11_window(frame: &eframe::Frame) -> Option<u32> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok().filter(|id| *id != 0),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

pub(super) fn supported(frame: &eframe::Frame) -> bool {
    if x11_window(frame).is_some() {
        x11::supported()
    } else {
        wayland::supported(frame)
    }
}

pub(super) fn start(
    frame: &eframe::Frame,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn(bool) + Send + 'static,
) -> Result<(), String> {
    if let Some(origin) = x11_window(frame) {
        x11::start(origin, files, image, completed)
    } else {
        wayland::start(frame, files, image, completed)
    }
}

pub(super) fn observe(frame: &eframe::Frame, ctx: &eframe::egui::Context) -> Vec<NativeFileDrop> {
    wayland::observe(frame, ctx)
}

pub(super) fn shutdown() {
    wayland::shutdown();
}

pub(super) fn drop_position(ctx: &eframe::egui::Context) -> Option<eframe::egui::Pos2> {
    wayland::drop_position(ctx)
}
