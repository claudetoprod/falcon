use eframe::egui::{self, Rect, Ui};
use falcon_library::Library;
use falcon_plugin_protocol::{HostMessage, InlineBounds, WindowMessage};
use std::time::Duration;

#[cfg(target_os = "linux")]
use super::inline_linux::InlineWindow;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use falcon_plugin_window::InlineWindow;

use crate::app::{App, Workspace};
use crate::locale::tr;
use crate::logic::Scope;

#[derive(Default)]
pub(super) struct Home {
    pub supported: bool,
    pub selected: Option<String>,
    pub pane: Option<Pane>,
    pub rect: Option<Rect>,
}

impl Home {
    pub fn close(&mut self) {
        self.pane = None;
        self.rect = None;
    }

    pub fn remove(&mut self, id: &str) {
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        }
        if self.pane.as_ref().is_some_and(|pane| pane.project_id == id) {
            self.close();
        }
    }
}

pub(super) struct Pane {
    pub project_id: String,
    pub name: String,
    pub window: InlineWindow,
    pub ready: bool,
    bounds: Option<InlineBounds>,
    dark: bool,
}

impl Pane {
    pub fn mount(
        frame: &eframe::Frame,
        project_id: String,
        name: String,
        init: HostMessage,
        bounds: InlineBounds,
        ctx: &egui::Context,
    ) -> Result<Self, String> {
        let wake = ctx.clone();
        let mut window = InlineWindow::new(frame, init, bounds, move || wake.request_repaint())?;
        let dark = ctx.theme() == egui::Theme::Dark;
        window.set_theme(dark)?;
        ctx.request_repaint_after(Duration::from_millis(100));
        Ok(Self {
            project_id,
            name,
            window,
            ready: false,
            bounds: Some(bounds),
            dark,
        })
    }

    pub fn show(&mut self, bounds: Option<InlineBounds>, dark: bool) -> Result<(), String> {
        if self.bounds != bounds {
            self.window.set_bounds(bounds)?;
            self.bounds = bounds;
        }
        if self.dark != dark {
            self.window.set_theme(dark)?;
            self.dark = dark;
        }
        Ok(())
    }
}

pub(super) fn supported(frame: &eframe::Frame) -> bool {
    InlineWindow::supported(frame)
}

pub(super) fn bounds(ctx: &egui::Context, rect: Rect) -> Option<InlineBounds> {
    let rect = rect.intersect(ctx.content_rect());
    let (modal, overlays) = crate::webview::overlays(ctx);
    if egui::Popup::is_any_open(ctx) || crate::webview::covered(rect, modal, overlays) {
        return None;
    }
    let scale = ctx.pixels_per_point();
    let origin = ctx.viewport_rect().min;
    let point = |p| (p - origin) * scale;
    let min = point(rect.min);
    let max = point(rect.max);
    let x = min.x.round() as i32;
    let y = min.y.round() as i32;
    let width = ((max.x.round() as i32).saturating_sub(x)).max(0) as u32;
    let height = ((max.y.round() as i32).saturating_sub(y)).max(0) as u32;
    (width > 0 && height > 0).then_some(InlineBounds {
        x,
        y,
        width,
        height,
    })
}

impl App {
    pub(super) fn show_plugin_home(&self) -> bool {
        self.ws.scope == Scope::Home && self.ws.viewer.is_none()
    }

    pub(crate) fn plugin_home_pane(&mut self, ui: &mut Ui) {
        self.plugins.home.rect = Some(ui.max_rect().intersect(ui.clip_rect()));
        if !self
            .plugins
            .home
            .pane
            .as_ref()
            .is_some_and(|pane| pane.ready)
        {
            ui.centered_and_justified(|ui| ui.label(tr("Loading…")));
        }
    }

    pub(crate) fn keep_plugin_home_above(&mut self, toast: Rect) {
        if let Some(pane) = &mut self.plugins.home.rect
            && pane.intersects(toast)
        {
            pane.max.y = toast.top().max(pane.top());
        }
    }

    pub(super) fn poll_plugin_home(&mut self, lib: &Library, generation: u64) {
        let Some(mut pane) = self.plugins.home.pane.take() else {
            return;
        };
        for _ in 0..8 {
            if !self.show_plugin_home() {
                return;
            }
            let message = match pane.window.next_message() {
                Ok(Some(message)) => message,
                Ok(None) => {
                    if !pane.ready {
                        self.ctx.request_repaint_after(Duration::from_millis(100));
                    }
                    self.plugins.home.pane = Some(pane);
                    return;
                }
                Err(error) => {
                    self.plugin_home_failed(&pane.name, &error);
                    return;
                }
            };
            match message {
                WindowMessage::Ready => pane.ready = true,
                WindowMessage::Closed => {
                    self.go(Scope::All);
                    self.ctx.request_repaint();
                    return;
                }
                WindowMessage::Diagnostic { message } => self.plugin_error(&pane.name, &message),
                WindowMessage::Call {
                    id,
                    generation: requested,
                    method,
                    args,
                } => {
                    let result = if requested == generation {
                        self.plugin_call(lib, &method, &args, true)
                    } else {
                        Err(tr("The active library changed").into())
                    };
                    let response = match result {
                        Ok(result) => HostMessage::Result { id, result },
                        Err(message) => HostMessage::Error { id, message },
                    };
                    if let Err(error) = pane.window.send(response) {
                        self.plugin_home_failed(&pane.name, &error);
                        return;
                    }
                }
            }
        }
        if self.show_plugin_home() {
            self.plugins.home.pane = Some(pane);
            self.ctx.request_repaint();
        }
    }

    pub(super) fn sync_plugin_home(
        &mut self,
        frame: &eframe::Frame,
        bounds: Option<InlineBounds>,
        start: Option<Result<(String, String, HostMessage), String>>,
    ) {
        if !self.show_plugin_home() {
            self.plugins.home.close();
            return;
        }
        if let (Some(start), Some(bounds)) = (start, bounds) {
            let pane = start
                .and_then(|(id, name, init)| Pane::mount(frame, id, name, init, bounds, &self.ctx));
            match pane {
                Ok(pane) => self.plugins.home.pane = Some(pane),
                Err(error) => self.plugin_home_failed(tr("Could not open plugin"), &error),
            }
        } else if let Some(pane) = &mut self.plugins.home.pane
            && let Err(error) = pane.show(bounds, self.ctx.theme() == egui::Theme::Dark)
        {
            let name = pane.name.clone();
            self.plugin_home_failed(&name, &error);
        }
    }

    fn plugin_home_failed(&mut self, plugin: &str, error: &str) {
        self.plugins.home.close();
        self.go(Scope::All);
        self.plugin_error(plugin, error);
    }

    pub(crate) fn clear_plugin_home(&mut self) {
        self.plugins.home.close();
        for workspace in std::iter::once(&mut self.ws).chain(self.others.parked_mut()) {
            clear_workspace(workspace);
        }
    }
}

fn clear_workspace(workspace: &mut Workspace) {
    if workspace.scope == Scope::Home {
        workspace.scope = Scope::All;
        workspace.viewer = None;
        workspace.order.clear();
        workspace.selected.clear();
        workspace.anchor = None;
        workspace.scroll_to = None;
    }
    workspace.back.retain(|scope| *scope != Scope::Home);
    workspace.forward.retain(|scope| *scope != Scope::Home);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_or_modal_hides_the_native_bounds() {
        use egui::{Id, RawInput, pos2};

        let ctx = egui::Context::default();
        let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
        let pane = Rect::from_min_max(pos2(200.0, 48.0), pos2(900.0, 600.0));
        let input = || RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        ctx.run_ui(input(), |ui| {
            let ctx = ui.ctx();
            assert_eq!(
                bounds(ctx, pane),
                Some(InlineBounds {
                    x: 200,
                    y: 48,
                    width: 600,
                    height: 552
                })
            );
            let popup = Id::unique("home-popup-test");
            egui::Popup::open_id(ctx, popup);
            assert!(bounds(ctx, pane).is_none());
            egui::Popup::close_id(ctx, popup);
        })
        .textures_delta
        .clear();
        let dialog = |ui: &mut Ui| {
            egui::Modal::new(Id::unique("home-modal-test")).show(ui.ctx(), |ui| ui.label("Dialog"));
        };
        ctx.run_ui(input(), dialog).textures_delta.clear();
        ctx.run_ui(input(), |ui| {
            dialog(ui);
            assert!(bounds(ui.ctx(), pane).is_none());
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn removal_clears_home_from_current_view_and_history() {
        let mut ws = Workspace::new(&egui::Context::default(), None);
        ws.scope = Scope::Home;
        ws.viewer = Some("item".into());
        ws.back = vec![Scope::All, Scope::Home, Scope::Untagged];
        ws.forward = vec![Scope::Trash, Scope::Home];

        clear_workspace(&mut ws);

        assert_eq!(ws.scope, Scope::All);
        assert_eq!(ws.viewer, None);
        assert_eq!(ws.back, [Scope::All, Scope::Untagged]);
        assert_eq!(ws.forward, [Scope::Trash]);
    }
}
