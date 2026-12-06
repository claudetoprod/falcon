//! AppKit starts a window drag from the title bar strip at the top of a
//! full-size content view, also over controls that egui draws there. The
//! grid and image toolbar rows with zoom controls stay below that strip.
//! `NSWindow.contentLayoutRect` gives its size on macOS.

use eframe::egui::{Context, Id, Rect, Ui, ViewportId};

use crate::theme as t;

/// Half the height of the image viewer slider hit box.
pub(crate) const SLIDER_HALF: f32 = 9.0;

const ROW_TOP_GAP: f32 = 1.0;
const ROW_BOTTOM_GAP: f32 = 3.0;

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

/// The full toolbar rectangle and the center of its control row.
pub(crate) fn toolbar_layout(
    ctx: &Context,
    mut bar: Rect,
    control_half: f32,
    presenting: bool,
) -> (Rect, f32) {
    let (height, center) = toolbar_row(bar.top(), strip_bottom(ctx, presenting), control_half);
    bar.max.y = bar.top() + height;
    (bar, center)
}

fn toolbar_row(top: f32, strip: f32, half: f32) -> (f32, f32) {
    let center = top + t::BAR_HEIGHT / 2.0;
    if strip > 0.0 {
        let center = center.max(strip + ROW_TOP_GAP + half);
        let height = t::BAR_HEIGHT.max(center + half + ROW_BOTTOM_GAP - top);
        (height, center)
    } else {
        (t::BAR_HEIGHT, center)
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
    fn toolbar_rows_clear_the_native_strip_and_the_bottom_edge() {
        let ctx = Context::default();
        let screen = Rect::from_min_max(eframe::egui::Pos2::ZERO, eframe::egui::pos2(800.0, 600.0));
        for half in [
            crate::ui::toolbar::GRID_TOOLBAR_HALF,
            crate::ui::viewer::IMAGE_TOOLBAR_HALF,
        ] {
            for strip in [0.0_f32, 6.0, 24.0, 32.0, 42.0] {
                ctx.data_mut(|data| data.insert_temp(strip_key(), strip));
                let (bar, center) = toolbar_layout(&ctx, screen, half, false);
                assert_eq!(bar.min, screen.min);
                assert_eq!(bar.right(), screen.right());
                assert!(center - half >= strip + ROW_TOP_GAP);
                assert!(center + half <= bar.bottom() - ROW_BOTTOM_GAP);
                if strip <= 6.0 {
                    assert_eq!(bar.height(), t::BAR_HEIGHT);
                    assert_eq!(center, bar.center().y);
                } else {
                    assert_eq!(center - half, strip + ROW_TOP_GAP);
                }
            }
        }
    }

    #[test]
    fn the_presentation_toolbar_stays_above_the_window() {
        let ctx = Context::default();
        let height = t::BAR_HEIGHT;
        let bar = Rect::from_min_max(
            eframe::egui::pos2(0.0, -height),
            eframe::egui::pos2(400.0, 0.0),
        );
        let half = crate::ui::viewer::IMAGE_TOOLBAR_HALF;
        assert_eq!(toolbar_layout(&ctx, bar, half, true), (bar, -height / 2.0));
        ctx.data_mut(|data| data.insert_temp(strip_key(), 36.0_f32));
        assert_eq!(toolbar_layout(&ctx, bar, half, true), (bar, -height / 2.0));
    }
}
