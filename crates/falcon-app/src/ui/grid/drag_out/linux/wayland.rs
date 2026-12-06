//! Native COPY file drags on the window's existing Wayland connection.

use std::{cell::RefCell, collections::HashSet, path::PathBuf};

use eframe::egui::{self, Context, Pos2};
use guth_wayland_dnd::{DndEvent, DragIcon, DropAction, FILE_TRANSFER_PATH_LIMIT, FileDnd};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};

use super::NativeFileDrop;

type Completion = Box<dyn Fn(bool) + Send>;

#[derive(Default)]
enum Driver {
    #[default]
    Unattached,
    Attached(Session),
    Unavailable,
}

struct Session {
    dnd: FileDnd,
    outgoing: Option<Outgoing>,
    hover: Option<Pos2>,
    hovering: bool,
    own_offer: bool,
    surface_size: (f64, f64),
    primary_down: bool,
}

struct Outgoing {
    completed: Completion,
    started: bool,
}

thread_local! {
    static DRIVER: RefCell<Driver> = const { RefCell::new(Driver::Unattached) };
}

fn is_wayland(frame: &eframe::Frame) -> bool {
    frame
        .display_handle()
        .is_ok_and(|handle| matches!(handle.as_raw(), RawDisplayHandle::Wayland(_)))
        && frame
            .window_handle()
            .is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Wayland(_)))
}

pub(super) fn supported(frame: &eframe::Frame) -> bool {
    is_wayland(frame) && DRIVER.with_borrow(|d| matches!(d, Driver::Attached(_)))
}

pub(super) fn observe(frame: &eframe::Frame, ctx: &Context) -> Vec<NativeFileDrop> {
    if ctx.viewport_id() != egui::ViewportId::ROOT || !is_wayland(frame) {
        return Vec::new();
    }
    let (finished, drops) = DRIVER.with_borrow_mut(|driver| {
        if matches!(driver, Driver::Unattached) {
            let wake = ctx.clone();
            // SAFETY: These handles are from eframe's Linux root window, which
            // Falcon keeps for the life of the app. eframe calls on_exit
            // before teardown and drops App before its windows on unwind.
            // Both paths join the worker, and Falcon keeps no other clones.
            let dnd = unsafe { FileDnd::attach(frame, move || wake.request_repaint()) };
            *driver = dnd
                .map(|dnd| {
                    dnd.set_outgoing_drag_action(Some(DropAction::Copy));
                    Driver::Attached(Session {
                        dnd,
                        outgoing: None,
                        hover: None,
                        hovering: false,
                        own_offer: false,
                        surface_size: (0.0, 0.0),
                        primary_down: false,
                    })
                })
                .unwrap_or(Driver::Unavailable);
        }
        let Driver::Attached(session) = driver else {
            return (None, Vec::new());
        };
        let size = ctx.viewport_rect().size() * ctx.zoom_factor();
        session.surface_size = (f64::from(size.x), f64::from(size.y));
        session.primary_down = ctx.input(|i| i.pointer.primary_down());

        let mut finished = None;
        let mut drops = Vec::new();
        let mut own_paths = Vec::new();
        for event in session.dnd.poll() {
            match event {
                DndEvent::DragStarted => {
                    if let Some(outgoing) = &mut session.outgoing {
                        outgoing.started = true;
                        // The compositor takes the pointer grab and sends the
                        // release to the native drag, so egui never sees it.
                        ctx.input_mut(|input| input.pointer = egui::PointerState::default());
                        ctx.stop_dragging();
                        session.primary_down = false;
                    }
                }
                DndEvent::DragEnded { .. } | DndEvent::ArmedDragCancelled => {
                    finished = session
                        .outgoing
                        .take()
                        .map(|drag| drag.completed)
                        .or(finished);
                }
                DndEvent::DragStartFailed { reason } => {
                    crate::errlog::error(&reason);
                    finished = session
                        .outgoing
                        .take()
                        .map(|drag| drag.completed)
                        .or(finished);
                }
                DndEvent::WorkerUnavailable { reason } => {
                    crate::errlog::error(&reason);
                    finished = session
                        .outgoing
                        .take()
                        .map(|drag| drag.completed)
                        .or(finished);
                    *driver = Driver::Unavailable;
                    set_position(ctx, None);
                    return (finished, drops);
                }
                DndEvent::Hovered { x, y } => {
                    if !session.hovering {
                        session.own_offer =
                            session.outgoing.as_ref().is_some_and(|drag| drag.started);
                        session.hovering = true;
                    }
                    if !session.own_offer {
                        session.hover =
                            Some(egui::pos2(x / ctx.zoom_factor(), y / ctx.zoom_factor()));
                    }
                }
                DndEvent::Left => {
                    session.hover = None;
                    session.hovering = false;
                }
                DndEvent::DropCommitted { id, x, y } => {
                    drops.push(NativeFileDrop::Committed {
                        id,
                        position: egui::pos2(x / ctx.zoom_factor(), y / ctx.zoom_factor()),
                    });
                }
                DndEvent::Dropped {
                    id,
                    paths,
                    local,
                    action,
                    completion_id,
                    ..
                } => {
                    if let Some(id) = completion_id {
                        session.dnd.complete_drop(id, false);
                    }
                    if local {
                        own_paths.extend(paths);
                    } else if action == DropAction::Copy {
                        drops.push(NativeFileDrop::Received { id, paths });
                    }
                }
                _ => {}
            }
        }
        // A native drag takes the compositor's grab. Winit still reports
        // a real release if the gesture stopped before that handoff.
        if session.outgoing.as_ref().is_some_and(|drag| !drag.started)
            && ctx.input(|i| {
                i.pointer.button_released(egui::PointerButton::Primary)
                    || i.key_pressed(egui::Key::Escape)
            })
        {
            // The worker may have started the drag after poll. Keep its
            // session until the worker reports cancellation or native completion.
            session.dnd.cancel_armed_drag();
        }
        set_position(ctx, session.hover);
        if session.hover.is_some() || !drops.is_empty() || !own_paths.is_empty() {
            let native_paths: HashSet<_> = own_paths
                .iter()
                .chain(
                    drops
                        .iter()
                        .filter_map(|drop| match drop {
                            NativeFileDrop::Received { paths, .. } => Some(paths),
                            NativeFileDrop::Committed { .. } => None,
                        })
                        .flatten(),
                )
                .map(PathBuf::as_path)
                .collect();
            ctx.input_mut(|input| {
                input
                    .raw
                    .dropped_files
                    .retain(|file| !native_paths.contains(file.path()));
                if session.hover.is_some() && input.raw.hovered_files.is_empty() {
                    input.raw.hovered_files.push(egui::HoveredFile::default());
                }
            });
        }
        (finished, drops)
    });
    if let Some(completed) = finished {
        completed(false);
    }
    drops
}

fn set_position(ctx: &Context, position: Option<Pos2>) {
    let id = egui::Id::unique("wayland-file-drop-position");
    ctx.data_mut(|data| {
        if let Some(position) = position {
            data.insert_temp(id, position);
        } else {
            data.remove::<Pos2>(id);
        }
    });
}

pub(super) fn drop_position(ctx: &Context) -> Option<Pos2> {
    ctx.data(|data| data.get_temp(egui::Id::unique("wayland-file-drop-position")))
}

pub(super) fn start(
    frame: &eframe::Frame,
    files: Vec<PathBuf>,
    image: Vec<u8>,
    completed: impl Fn(bool) + Send + 'static,
) -> Result<(), String> {
    if !is_wayland(frame) {
        return Err("the window is not on Wayland".into());
    }
    if files.is_empty()
        || files.len() > FILE_TRANSFER_PATH_LIMIT
        || files.iter().any(|file| !file.is_absolute())
    {
        return Err("invalid paths for a Wayland file drag".into());
    }
    let icon = image::load_from_memory_with_format(&image, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    let width = u16::try_from(icon.width()).map_err(|e| e.to_string())?;
    let height = u16::try_from(icon.height()).map_err(|e| e.to_string())?;
    let icon = DragIcon::new(width, height, icon.into_raw())
        .ok_or_else(|| "invalid Wayland drag image".to_string())?;
    DRIVER.with_borrow_mut(|driver| {
        let Driver::Attached(session) = driver else {
            return Err("the Wayland file drag connection is unavailable".into());
        };
        if session.outgoing.is_some() || !session.primary_down {
            return Err("no new active Wayland file drag is available".into());
        }
        session.outgoing = Some(Outgoing {
            started: false,
            completed: Box::new(completed),
        });
        session
            .dnd
            .arm_drag(files, Some(icon), session.surface_size);
        Ok(())
    })
}

pub(super) fn shutdown() {
    DRIVER.with_borrow_mut(|driver| *driver = Driver::Unattached);
}
