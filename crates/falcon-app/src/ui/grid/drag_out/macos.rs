use std::path::PathBuf;

pub(super) fn supported(_: &eframe::Frame) -> bool {
    true
}

pub(super) fn start(
    frame: &eframe::Frame,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn() + Send + 'static,
) -> Result<(), String> {
    // drag-rs centers the provided image at AppKit's current mouse position.
    drag::start_drag(
        frame,
        drag::DragItem::Files(files),
        drag::Image::Raw(image),
        move |_, _| completed(),
        drag::Options::default(),
    )
    .map_err(|error| error.to_string())
}
