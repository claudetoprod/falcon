//! A small input-transparent X11 drag preview.

use std::io::Cursor;

use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux,
    ImageFormat, ImageOrder, VisualClass, Visualtype, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use super::{Position, Result};

const MAX_SIDE: u32 = 256;
const OFFSET: i16 = 12;

pub(super) struct Icon {
    pub(super) window: Window,
    mapped: bool,
}

pub(super) fn create(conn: &RustConnection, root: Window, png: &[u8]) -> Result<Icon> {
    let mut reader = image::ImageReader::with_format(Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(u64::from(MAX_SIDE * MAX_SIDE * 4));
    reader.limits(limits);
    let image = reader.decode()?.into_rgba8();
    let (width, height) = (
        u16::try_from(image.width())?,
        u16::try_from(image.height())?,
    );

    let setup = conn.setup();
    let screen = setup
        .roots
        .iter()
        .find(|screen| screen.root == root)
        .ok_or("No preview screen")?;
    let depth = screen.root_depth;
    let format = setup
        .pixmap_formats
        .iter()
        .find(|format| format.depth == depth)
        .ok_or("No X11 pixmap format")?;
    let visual = screen
        .allowed_depths
        .iter()
        .flat_map(|depth| &depth.visuals)
        .find(|visual| visual.visual_id == screen.root_visual)
        .ok_or("No X11 preview visual")?;
    if format.bits_per_pixel != 32 || visual.class != VisualClass::TRUE_COLOR {
        return Err("Unsupported X11 preview visual".into());
    }

    let mut bytes = Vec::with_capacity(image.as_raw().len());
    for pixel in image.pixels() {
        let value = pixel_value(pixel.0, visual);
        let bytes_for_pixel = if setup.image_byte_order == ImageOrder::LSB_FIRST {
            value.to_le_bytes()
        } else {
            value.to_be_bytes()
        };
        bytes.extend_from_slice(&bytes_for_pixel);
    }

    let pixmap = conn.generate_id()?;
    let gc = conn.generate_id()?;
    let window = conn.generate_id()?;
    conn.create_pixmap(depth, pixmap, root, width, height)?
        .check()?;
    conn.create_gc(gc, pixmap, &CreateGCAux::new())?.check()?;
    conn.put_image(
        ImageFormat::Z_PIXMAP,
        pixmap,
        gc,
        width,
        height,
        0,
        0,
        0,
        depth,
        &bytes,
    )?
    .check()?;
    conn.create_window(
        depth,
        window,
        root,
        0,
        0,
        width,
        height,
        0,
        WindowClass::INPUT_OUTPUT,
        visual.visual_id,
        &CreateWindowAux::new()
            .override_redirect(1)
            .save_under(1)
            .background_pixmap(pixmap),
    )?
    .check()?;
    // Keep the preview outside pointer hit testing and the desktop's drop targets.
    conn.shape_rectangles(
        SO::SET,
        SK::INPUT,
        ClipOrdering::UNSORTED,
        window,
        0,
        0,
        &[],
    )?
    .check()?;
    conn.free_gc(gc)?;
    conn.free_pixmap(pixmap)?;
    Ok(Icon {
        window,
        mapped: false,
    })
}

fn pixel_value([red, green, blue, alpha]: [u8; 4], visual: &Visualtype) -> u32 {
    let channel = |value: u8, mask: u32| {
        if mask == 0 {
            return 0;
        }
        let alpha = u32::from(alpha);
        let component = (u32::from(value) * alpha + 30 * (255 - alpha)) / 255;
        let shift = mask.trailing_zeros();
        ((component.saturating_mul(mask >> shift) / 255) << shift) & mask
    };
    channel(red, visual.red_mask)
        | channel(green, visual.green_mask)
        | channel(blue, visual.blue_mask)
}

pub(super) fn move_to(conn: &RustConnection, preview: &mut Option<Icon>, (x, y): Position) {
    if let Some(icon) = preview {
        let _ = conn.configure_window(
            icon.window,
            &ConfigureWindowAux::new()
                .x(i32::from(x.saturating_add(OFFSET)))
                .y(i32::from(y.saturating_add(OFFSET))),
        );
        if !icon.mapped {
            let _ = conn.map_window(icon.window);
            icon.mapped = true;
        }
    }
}

pub(super) fn hide(conn: &RustConnection, preview: Option<Icon>) {
    if let Some(icon) = preview {
        let _ = conn.destroy_window(icon.window);
        let _ = conn.flush();
    }
}
