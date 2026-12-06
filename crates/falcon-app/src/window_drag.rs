//! AppKit starts a window drag from the title bar strip at the top of a
//! full-size content view, also over controls that egui draws there. Thus
//! the zoom sliders stay below that strip, which `NSWindow.contentLayoutRect`
//! gives on macOS. Other systems have no such strip.

use eframe::egui::{Context, Id, Rect, Ui, ViewportId};

use crate::theme as t;

/// Half the height of the image viewer slider hit box.
pub(crate) const SLIDER_HALF: f32 = 9.0;

fn slider_key() -> Id {
    Id::unique("titlebar zoom slider")
}

fn drawing_key() -> Id {
    slider_key().with("drawing")
}

fn strip_key() -> Id {
    Id::unique("native titlebar strip")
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

/// The bottom of the native drag strip in the main window, in egui points
/// from the top of the window. It is zero when there is no visible strip.
fn strip_bottom(ctx: &Context, presenting: bool) -> f32 {
    // The presentation toolbar already sits above the visible window.
    if presenting || ctx.viewport_id() != ViewportId::ROOT {
        return 0.0;
    }
    ctx.data(|data| data.get_temp(strip_key())).unwrap_or(0.0)
}

/// The center of the zoom controls, clear of any native drag strip.
pub(crate) fn slider_y(ctx: &Context, bar: Rect, half: f32, presenting: bool) -> f32 {
    clear_y(bar.center().y, strip_bottom(ctx, presenting), half)
}

/// The height of a bar that fits the zoom controls below the native strip.
pub(crate) fn slider_bar_height(ctx: &Context, top: f32, half: f32, presenting: bool) -> f32 {
    bar_height(top, strip_bottom(ctx, presenting), half)
}

fn clear_y(center: f32, strip: f32, half: f32) -> f32 {
    if strip > 0.0 {
        center.max(strip + half)
    } else {
        center
    }
}

fn bar_height(top: f32, strip: f32, half: f32) -> f32 {
    if strip > 0.0 {
        t::BAR_HEIGHT.max(strip - top + 2.0 * half)
    } else {
        t::BAR_HEIGHT
    }
}

#[cfg(target_os = "macos")]
pub(crate) use macos::Titlebar;

#[cfg(target_os = "macos")]
mod macos {
    use eframe::egui::{Context, ViewportId};
    use objc2::rc::Retained;
    use objc2_app_kit::{NSView, NSWindow};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// The main window, to read the area under its title bar each frame.
    pub(crate) struct Titlebar {
        view: Retained<NSView>,
        window: Retained<NSWindow>,
    }

    impl Titlebar {
        pub(crate) fn install(cc: &eframe::CreationContext<'_>) -> Option<Self> {
            let RawWindowHandle::AppKit(handle) = cc.window_handle().ok()?.as_raw() else {
                return None;
            };
            // SAFETY: the handle identifies winit's live view on the main thread.
            let view: Retained<NSView> =
                unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }?;
            let window = view.window()?;
            Some(Self { view, window })
        }

        /// Records where the native drag strip ends for this frame.
        pub(crate) fn publish(&self, ctx: &Context) {
            if ctx.viewport_id() != ViewportId::ROOT {
                return;
            }
            // The unobscured area, in window coordinates, converted to the
            // view that winit sends to egui.
            let layout = self
                .view
                .convertRect_fromView(self.window.contentLayoutRect(), None);
            let top = if self.view.isFlipped() {
                layout.origin.y
            } else {
                self.view.bounds().size.height - layout.origin.y - layout.size.height
            };
            let scale = self.window.backingScaleFactor() as f32 / ctx.pixels_per_point();
            let bottom = (top as f32 * scale).max(0.0);
            ctx.data_mut(|data| data.insert_temp(super::strip_key(), bottom));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_move_below_the_native_strip_only_when_it_covers_them() {
        assert_eq!(clear_y(24.0, 0.0, 8.0), 24.0, "no strip");
        assert_eq!(clear_y(24.0, 16.0, 8.0), 24.0, "a short strip");
        assert_eq!(clear_y(24.0, 28.0, 8.0), 36.0);
        assert_eq!(bar_height(0.0, 0.0, SLIDER_HALF), t::BAR_HEIGHT);
        assert_eq!(bar_height(0.0, 28.0, SLIDER_HALF), t::BAR_HEIGHT);
        assert_eq!(bar_height(0.0, 40.0, SLIDER_HALF), 58.0);

        let grid_half = crate::ui::toolbar::GRID_ZOOM_CONTROLS_HALF;
        let grid_height = bar_height(0.0, 28.0, grid_half);
        let grid_center = clear_y(grid_height / 2.0, 28.0, grid_half);
        assert_eq!(grid_center - grid_half, 28.0);
        assert_eq!(grid_center + grid_half, grid_height);

        let viewer_half = crate::ui::viewer::image::ZOOM_BUTTON_HEIGHT / 2.0;
        let viewer_height = bar_height(0.0, 32.0, viewer_half);
        let viewer_center = clear_y(viewer_height / 2.0, 32.0, viewer_half);
        assert_eq!(viewer_center - viewer_half, 32.0);
        assert_eq!(viewer_center + viewer_half, viewer_height);
    }

    #[test]
    fn the_presentation_toolbar_stays_above_the_window() {
        let ctx = Context::default();
        let height = t::BAR_HEIGHT;
        let bar = Rect::from_min_max(
            eframe::egui::pos2(0.0, -height),
            eframe::egui::pos2(400.0, 0.0),
        );
        assert_eq!(slider_y(&ctx, bar, SLIDER_HALF, true), -height / 2.0);
        assert_eq!(
            slider_bar_height(&ctx, bar.top(), SLIDER_HALF, true),
            height
        );
        ctx.data_mut(|data| data.insert_temp(strip_key(), 36.0_f32));
        assert_eq!(slider_y(&ctx, bar, SLIDER_HALF, true), -height / 2.0);
        assert_eq!(
            slider_bar_height(&ctx, bar.top(), SLIDER_HALF, true),
            height
        );
    }
}
