use std::path::PathBuf;

use core_graphics::display::CGDisplay;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSView, NSWindow};
use objc2_foundation::NSPoint;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(super) fn supported(_: &eframe::Frame) -> bool {
    true
}

pub(super) fn start(
    frame: &eframe::Frame,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn(bool) + Send + 'static,
) -> Result<(), String> {
    let handle = frame.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("The macOS window handle is unavailable".into());
    };
    // SAFETY: the borrowed AppKit handle points to the live view on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let origin = view
        .window()
        .ok_or("The AppKit view is outside a window")?
        .windowNumber();
    // drag-rs centers the provided image at AppKit's current mouse position.
    drag::start_drag(
        frame,
        drag::DragItem::Files(files),
        drag::Image::Raw(image),
        move |result, cursor| {
            let returned = matches!(result, drag::DragResult::Dropped)
                && MainThreadMarker::new().is_some_and(|mtm| {
                    // Reverse the y-axis conversion in drag-rs to get AppKit's
                    // release point, independently of later pointer movement.
                    let top = CGDisplay::main().pixels_high() as f64;
                    let point = NSPoint::new(f64::from(cursor.x), top - f64::from(cursor.y));
                    NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(point, 0, mtm)
                        == origin
                });
            completed(returned);
        },
        drag::Options::default(),
    )
    .map_err(|error| error.to_string())
}
