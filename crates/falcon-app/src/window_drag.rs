//! AppKit starts a window drag from the title bar strip at the top of a
//! full-size content view, also over controls that egui draws there. Falcon
//! places the main toolbar below that strip. `NSWindow.contentLayoutRect`
//! gives its size on macOS.

use eframe::egui::{Context, Id, Rect, Ui, ViewportId};

use crate::theme as t;

/// Half the height of the image viewer slider hit box.
pub(crate) const SLIDER_HALF: f32 = 9.0;

/// Half the height of the search field, the tallest control in the row.
pub(crate) const MAIN_TOOLBAR_ROW_HALF: f32 = 15.0;
const MAIN_TOOLBAR_TOP_SPACE: f32 = 32.0;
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

/// The full toolbar rectangle and the center of its control row. The main
/// toolbar starts at the top of the app content, below any in-window menu.
pub(crate) fn main_toolbar(ctx: &Context, mut bar: Rect, presenting: bool) -> (Rect, f32) {
    // The presentation toolbar already sits above the visible window.
    if presenting || ctx.viewport_id() != ViewportId::ROOT {
        bar.max.y = bar.top() + t::BAR_HEIGHT;
        return (bar, bar.center().y);
    }
    let strip_bottom = ctx.data(|data| data.get_temp(strip_key())).unwrap_or(0.0);
    let top_space_end = (bar.top() + MAIN_TOOLBAR_TOP_SPACE).max(strip_bottom);
    let center = top_space_end + ROW_TOP_GAP + MAIN_TOOLBAR_ROW_HALF;
    bar.max.y = center + MAIN_TOOLBAR_ROW_HALF + ROW_BOTTOM_GAP;
    (bar, center)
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
    fn main_toolbar_uses_the_same_row_across_the_window() {
        let ctx = Context::default();
        for (top, strip, row) in [
            (0.0, 0.0_f32, 48.0),
            (0.0, 24.0, 48.0),
            (0.0, 32.0, 48.0),
            (0.0, 42.0, 58.0),
            (26.0, 0.0, 74.0),
        ] {
            ctx.data_mut(|data| data.insert_temp(strip_key(), strip));
            for (left, right) in [(0.0, 240.0), (240.0, 960.0), (960.0, 1200.0)] {
                let screen = Rect::from_min_max(
                    eframe::egui::pos2(left, top),
                    eframe::egui::pos2(right, 600.0),
                );
                let (bar, center) = main_toolbar(&ctx, screen, false);
                assert_eq!(bar.min, screen.min);
                assert_eq!(bar.right(), screen.right());
                assert_eq!(center, row);
                assert!(center - MAIN_TOOLBAR_ROW_HALF >= strip + ROW_TOP_GAP);
                assert_eq!(
                    bar.bottom() - center,
                    MAIN_TOOLBAR_ROW_HALF + ROW_BOTTOM_GAP
                );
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
        assert_eq!(main_toolbar(&ctx, bar, true), (bar, -height / 2.0));
        ctx.data_mut(|data| data.insert_temp(strip_key(), 36.0_f32));
        assert_eq!(main_toolbar(&ctx, bar, true), (bar, -height / 2.0));
    }

    #[test]
    fn a_separate_viewport_keeps_its_centered_toolbar() {
        let ctx = Context::default();
        ctx.data_mut(|data| data.insert_temp(strip_key(), 36.0_f32));
        let viewport_id = ViewportId::from_hash_of("preview");
        let mut input = eframe::egui::RawInput {
            viewport_id,
            ..Default::default()
        };
        input.viewports.insert(viewport_id, Default::default());
        let screen = Rect::from_min_max(eframe::egui::Pos2::ZERO, eframe::egui::pos2(400.0, 300.0));
        let mut output = ctx.run_ui(input, |ui| {
            let (bar, center) = main_toolbar(ui.ctx(), screen, false);
            assert_eq!(bar.height(), t::BAR_HEIGHT);
            assert_eq!(center, bar.center().y);
        });
        output.textures_delta.clear();
    }
}
