//! Draws a registered footer below the grid or the item viewer.

use eframe::egui::{self, Pos2, Rect, Role, Sense, Stroke, Ui, WidgetInfo, vec2};

use crate::icons as ic;
use crate::logic::Scope;
use crate::plugins::footer::{Definition, Segment, Separator};
use crate::theme::{self as t, font};
use crate::ui::widgets::{galley, icon};

pub(crate) fn draw(
    ui: &mut Ui,
    id: &str,
    definition: &Definition,
    segments: Vec<Segment>,
    interactive: bool,
) -> Option<Scope> {
    let height = f32::from(definition.height);
    if segments.is_empty() || ui.available_height() <= height || ui.available_width() <= 16.0 {
        return None;
    }
    let separator = match definition.separator {
        Separator::Chevron => ic::CARET_RIGHT,
        Separator::Slash => "/",
    };
    let full_path = segments
        .iter()
        .map(|segment| segment.label.as_str())
        .collect::<Vec<_>>()
        .join(match definition.separator {
            Separator::Chevron => " > ",
            Separator::Slash => " / ",
        });
    let last = segments.len() - 1;
    egui::Panel::bottom(("plugin_footer", id))
        .exact_size(height)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t::p().panel))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            ui.painter().hline(
                rect.x_range(),
                rect.top() + 0.5,
                Stroke::new(1.0, t::p().divider),
            );
            // Keep the floating scrollbar's hit area below the buttons.
            let bar_height = 4.0;
            let content = Rect::from_min_max(rect.min + vec2(8.0, 2.0), rect.max - vec2(8.0, 0.0));
            let button_height = content.height() - bar_height;
            let label_width = f32::from(definition.max_label_width);
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(content));
            row.set_clip_rect(content.intersect(ui.clip_rect()));
            let spacing = row.spacing_mut();
            spacing.scroll.bar_width = bar_height;
            spacing.interact_size.y = button_height;
            egui::ScrollArea::horizontal()
                .auto_shrink([false, false])
                .max_height(content.height())
                .show(&mut row, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
                        let mut clicked = None;
                        for (index, segment) in segments.into_iter().enumerate() {
                            if index > 0 {
                                let (rect, _) = ui
                                    .allocate_exact_size(vec2(10.0, button_height), Sense::hover());
                                icon(ui, rect.center(), separator, 10.0, t::p().text_muted);
                            }
                            if let Some(target) = draw_segment(
                                ui,
                                segment,
                                index == last,
                                button_height,
                                label_width,
                                &full_path,
                                interactive,
                            ) {
                                clicked = Some(target);
                            }
                        }
                        clicked
                    })
                    .inner
                })
                .inner
        })
        .inner
}

fn draw_segment(
    ui: &mut Ui,
    segment: Segment,
    current: bool,
    height: f32,
    label_width: f32,
    full_path: &str,
    interactive: bool,
) -> Option<Scope> {
    let target = segment.target.filter(|_| interactive);
    let clickable = target.is_some();
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let text_color = if current {
        t::p().text
    } else {
        t::p().text_muted
    };
    let icon_color = if current {
        t::p().primary
    } else {
        t::p().text_muted
    };
    let label = galley(ui, &segment.label, font(11.5), text_color, label_width);
    let (rect, response) = ui.allocate_exact_size(vec2(24.0 + label.size().x, height), sense);
    response.widget_info(|| {
        let kind = if clickable { Role::Button } else { Role::Label };
        WidgetInfo::labeled(kind, interactive, &segment.label)
    });
    if clickable && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 4.0, t::p().row_hover);
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    icon(
        ui,
        Pos2::new(rect.left() + 10.0, rect.center().y),
        segment.icon,
        12.0,
        icon_color,
    );
    let origin = Pos2::new(rect.left() + 20.0, rect.center().y - label.size().y / 2.0);
    ui.painter().galley(origin, label, text_color);
    let response = response.on_hover_text(full_path);
    if !clickable {
        return None;
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        response.surrender_focus();
        target
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use egui::{
        Event, MouseWheelSource, MouseWheelUnit, PointerButton, TouchPhase, accesskit::TreeUpdate,
        pos2,
    };
    use serde_json::json;

    use super::*;

    #[test]
    fn pointer_clicks_reach_footer_targets_without_crossing_into_content() {
        let definition: Definition = serde_json::from_value(json!({
            "segments": [{"source": "scopePath", "navigate": true}, {"source": "viewerItem"}],
            "separator": "chevron", "height": 24, "maxLabelWidth": 400
        }))
        .unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(480.0, 200.0));
        let parent = Scope::Folder("parent".into());
        let child = Scope::Folder("child".into());
        let frame = |events, interactive| {
            let mut intent = None;
            let mut grid_clicked = false;
            let input = egui::RawInput {
                events,
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let segments = vec![
                    Segment {
                        label: "Parent".into(),
                        icon: ic::FOLDER,
                        target: Some(parent.clone()),
                    },
                    Segment {
                        label: "Long Folder ".repeat(20),
                        icon: ic::FOLDER,
                        target: None,
                    },
                    Segment {
                        label: "Child".into(),
                        icon: ic::FOLDER,
                        target: Some(child.clone()),
                    },
                    Segment {
                        label: "Current Item".into(),
                        icon: ic::FILE,
                        target: None,
                    },
                ];
                let bottom = ui.available_rect_before_wrap().bottom();
                intent = draw(ui, "test", &definition, segments, interactive);
                assert_eq!(ui.available_rect_before_wrap().bottom(), bottom - 24.0);
                egui::CentralPanel::default().show(ui, |ui| {
                    grid_clicked = ui
                        .interact(ui.max_rect(), ui.scope_id().with("grid"), Sense::click())
                        .clicked();
                });
            });
            assert!(!grid_clicked);
            output.textures_delta.clear();
            (intent, output.platform_output.accesskit_update.unwrap())
        };
        frame(vec![], true);
        let (_, tree) = frame(vec![], true);
        let center = |tree: &TreeUpdate, label| {
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.label().or_else(|| node.value()) == Some(label))
                .unwrap();
            let rect = node.bounds().unwrap();
            pos2(
                ((rect.x0 + rect.x1) / 2.0) as f32,
                ((rect.y0 + rect.y1) / 2.0) as f32,
            )
        };
        let click = |pos, interactive| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            assert!(
                frame(vec![Event::PointerMoved(pos), button(true)], interactive)
                    .0
                    .is_none()
            );
            frame(vec![button(false)], interactive).0
        };
        assert_eq!(click(center(&tree, "Parent"), true), Some(parent.clone()));
        frame(
            vec![
                Event::PointerMoved(pos2(200.0, 188.0)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(-1000.0, 0.0),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Wheel,
                    modifiers: Default::default(),
                },
            ],
            true,
        );
        for _ in 0..6 {
            frame(vec![], true);
        }
        let (_, tree) = frame(vec![], true);
        assert_eq!(click(center(&tree, "Child"), true), Some(child.clone()));
        assert_eq!(click(center(&tree, "Current Item"), true), None);
        frame(vec![], false);
        assert_eq!(click(center(&tree, "Child"), false), None);
    }
}
