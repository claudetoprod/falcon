//! Falcon's item menu for a card in the embedded Home project.

use eframe::egui::{self, Pos2, Rect, Ui};
use falcon_library::{Library, model::Item};

use crate::app::App;

pub(crate) struct ItemMenu {
    pub item: String,
    pub targets: Vec<String>,
    anchor: Pos2,
    ctx: egui::Context,
}

fn popup_id() -> egui::Id {
    egui::Id::unique("falcon-home-item-menu")
}

impl ItemMenu {
    pub fn open(ctx: &egui::Context, anchor: Pos2, item: String, targets: Vec<String>) -> Self {
        egui::Popup::open_id(ctx, popup_id());
        ctx.request_repaint();
        Self {
            item,
            targets,
            anchor,
            ctx: ctx.clone(),
        }
    }

    pub fn show(&self, app: &mut App, ui: &Ui, lib: &Library, item: &Item) -> bool {
        let popup = egui::Popup::new(
            popup_id(),
            self.ctx.clone(),
            Rect::from_min_size(self.anchor, egui::Vec2::ZERO),
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .open_memory(None)
        .show(|ui| app.item_menu(ui, lib, item, &self.targets));
        if popup.is_some_and(|popup| popup.inner) {
            app.ws.viewer = Some(self.item.clone());
            return false;
        }
        egui::Popup::is_id_open(&self.ctx, popup_id())
    }
}

impl Drop for ItemMenu {
    fn drop(&mut self) {
        egui::Popup::close_id(&self.ctx, popup_id());
    }
}
