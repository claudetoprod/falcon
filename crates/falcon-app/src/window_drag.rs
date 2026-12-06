//! AppKit can start a window drag over controls in a full-size content view.

use eframe::egui::{Context, Id, Rect, Ui, ViewportId};

fn slider_key() -> Id {
    Id::unique("titlebar zoom slider")
}

fn drawing_key() -> Id {
    slider_key().with("drawing")
}

pub(crate) fn register_slider(ui: &Ui, rect: Rect) {
    if ui.ctx().viewport_id() == ViewportId::ROOT {
        ui.ctx()
            .data_mut(|data| data.insert_temp(drawing_key(), Some(rect.intersect(ui.clip_rect()))));
    }
}

pub(crate) fn finish_frame(ctx: &Context) {
    ctx.data_mut(|data| {
        let slider = data.remove_temp::<Option<Rect>>(drawing_key()).flatten();
        data.insert_temp(slider_key(), slider);
    });
}

fn slider(ctx: &Context) -> Option<Rect> {
    ctx.data(|data| data.get_temp(slider_key()).flatten())
}

pub(crate) fn slider_owns_press(ctx: &Context) -> bool {
    ctx.viewport_id() == ViewportId::ROOT
        && slider(ctx).is_some_and(|rect| {
            ctx.input(|input| {
                input
                    .pointer
                    .press_origin()
                    .is_some_and(|p| rect.contains(p))
            })
        })
}

#[cfg(target_os = "macos")]
pub(crate) use macos::Monitor;

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::ptr::NonNull;
    use std::rc::Rc;

    use block2::RcBlock;
    use eframe::egui::pos2;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventType, NSView, NSWindow, NSWindowStyleMask};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub(crate) struct Monitor {
        token: Retained<AnyObject>,
        window: Retained<NSWindow>,
        disabled: Rc<Cell<bool>>,
    }

    impl Monitor {
        pub(crate) fn install(cc: &eframe::CreationContext<'_>) -> Option<Self> {
            let RawWindowHandle::AppKit(handle) = cc.window_handle().ok()?.as_raw() else {
                return None;
            };
            let mtm = MainThreadMarker::new()?;
            // SAFETY: the handle identifies winit's live view on the main thread.
            let view: Retained<NSView> =
                unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }?;
            let window = view.window()?;
            let target = window.clone();
            let ctx = cc.egui_ctx.clone();
            let slider_pressed = Cell::new(false);
            let disabled = Rc::new(Cell::new(false));
            let disabled_for_slider = disabled.clone();
            let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                // SAFETY: AppKit calls local monitors on the main thread with a live event.
                let input = unsafe { event.as_ref() };
                let over_slider = input.window(mtm).as_deref() == Some(&*target)
                    && super::slider(&ctx).is_some_and(|rect| {
                        let point = view.convertPoint_fromView(input.locationInWindow(), None);
                        // Winit uses this flipped view and sends these same coordinates to egui.
                        let scale = target.backingScaleFactor() as f32 / ctx.pixels_per_point();
                        rect.contains(pos2(point.x as f32 * scale, point.y as f32 * scale))
                    });
                match input.r#type() {
                    NSEventType::LeftMouseDown => slider_pressed.set(over_slider),
                    NSEventType::LeftMouseUp => slider_pressed.set(false),
                    _ => {}
                }
                if over_slider || slider_pressed.get() {
                    if target.isMovable() && is_normal_window(&target) {
                        target.setMovable(false);
                        disabled_for_slider.set(true);
                    }
                } else {
                    restore_movement(&target, &disabled_for_slider);
                }
                event.as_ptr()
            });
            // SAFETY: the block returns the original live event to AppKit.
            let token = unsafe {
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    NSEventMask::MouseMoved | NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp,
                    &handler,
                )
            }?;
            Some(Self {
                token,
                window,
                disabled,
            })
        }
    }

    impl Drop for Monitor {
        fn drop(&mut self) {
            // SAFETY: this is the AppKit monitor returned at installation.
            unsafe { NSEvent::removeMonitor(&self.token) };
            restore_movement(&self.window, &self.disabled);
        }
    }

    fn is_normal_window(window: &NSWindow) -> bool {
        let style = window.styleMask();
        // Winit also removes Resizable in its simple fullscreen mode.
        style.contains(NSWindowStyleMask::Resizable)
            && !style.contains(NSWindowStyleMask::FullScreen)
    }

    fn restore_movement(window: &NSWindow, disabled: &Cell<bool>) {
        // Keep the pending restore for the first eligible event after fullscreen.
        if disabled.get() && is_normal_window(window) {
            window.setMovable(true);
            disabled.set(false);
        }
    }
}
