//! Native drag sources for the Linux window backends.

use std::path::PathBuf;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

mod x11;

fn x11_window(frame: &eframe::Frame) -> Option<u32> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok().filter(|id| *id != 0),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

pub(super) fn supported(frame: &eframe::Frame) -> bool {
    x11_window(frame).is_some()
}

pub(super) fn start(
    frame: &eframe::Frame,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn() + Send + 'static,
) -> Result<(), String> {
    let origin = x11_window(frame).ok_or("File drag-out needs an X11 window")?;
    x11::start(origin, files, image, completed)
}
