//! An item drag that starts in an embedded plugin view.

use std::collections::HashSet;

use eframe::egui::{self, Pos2, Rect};
use falcon_library::Library;

#[derive(Clone)]
struct Drag {
    ids: Vec<String>,
    position: Pos2,
    released: bool,
}

fn key() -> egui::Id {
    egui::Id::unique("inline_plugin_item_drag")
}

/// Start only with live items that are visible to the current plugin.
pub(crate) fn begin(
    ctx: &egui::Context,
    lib: &Library,
    unlocked: &HashSet<String>,
    ids: Vec<String>,
    position: Pos2,
) -> bool {
    cancel(ctx);
    let hidden = crate::organize::hidden_folders(&lib.metadata.folders, unlocked);
    let mut seen = HashSet::new();
    if ids.is_empty()
        || !position.is_finite()
        || !ids.iter().all(|id| {
            seen.insert(id)
                && lib.item(id).is_some_and(|item| {
                    !item.is_deleted && !crate::organize::in_hidden(item, &hidden)
                })
        })
    {
        return false;
    }
    ctx.data_mut(|data| {
        data.insert_temp(
            key(),
            Drag {
                ids,
                position,
                released: false,
            },
        )
    });
    ctx.request_repaint();
    true
}

pub(crate) fn update(ctx: &egui::Context, position: Pos2, released: bool) {
    if !position.is_finite() {
        cancel(ctx);
        return;
    }
    ctx.data_mut(|data| {
        if let Some(mut drag) = data.get_temp::<Drag>(key()) {
            drag.position = position;
            drag.released = released;
            data.insert_temp(key(), drag);
        }
    });
    ctx.request_repaint();
}

pub(crate) fn cancel(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Drag>(key()));
}

/// Clear a released drag after the sidebar has inspected all visible rows.
pub(crate) fn finish_frame(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        if data
            .get_temp::<Drag>(key())
            .is_some_and(|drag| drag.released)
        {
            data.remove::<Drag>(key());
        }
    });
}

/// Get the drop only for the visible row beneath the pointer.
pub(crate) fn over(ctx: &egui::Context, rect: Rect) -> Option<(Vec<String>, bool)> {
    ctx.data(|data| {
        data.get_temp::<Drag>(key())
            .filter(|drag| rect.contains(drag.position))
            .map(|drag| (drag.ids, drag.released))
    })
}

/// Take a drop only if its items are still visible and live.
pub(crate) fn take_drop(
    ctx: &egui::Context,
    lib: &Library,
    unlocked: &HashSet<String>,
    rect: Rect,
) -> Option<Vec<String>> {
    let (ids, released) = over(ctx, rect)?;
    if !released {
        return None;
    }
    cancel(ctx);
    let hidden = crate::organize::hidden_folders(&lib.metadata.folders, unlocked);
    ids.iter()
        .all(|id| {
            lib.item(id)
                .is_some_and(|item| !item.is_deleted && !crate::organize::in_hidden(item, &hidden))
        })
        .then_some(ids)
}

/// Handle a gesture from the current inline view. The caller checks its
/// library generation and cancels the drag when the view hides or closes.
pub(crate) fn handle(
    ctx: &egui::Context,
    lib: &Library,
    unlocked: &HashSet<String>,
    origin: [i32; 2],
    method: &str,
    args: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let args = args.as_array().ok_or("Invalid drag arguments")?;
    if method == "falcon.dragCancel" {
        cancel(ctx);
        return Ok(serde_json::Value::Null);
    }
    let coordinate = |index: usize| {
        args.get(index)
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite() && value.abs() <= f32::MAX as f64)
            .map(|value| value as f32)
            .ok_or_else(|| "Invalid drag position".to_string())
    };
    let point = |index: usize| -> Result<Pos2, String> {
        let x = coordinate(index)?;
        let y = coordinate(index + 1)?;
        let scale = ctx.pixels_per_point();
        Ok(ctx.viewport_rect().min
            + egui::vec2(
                (origin[0] as f32 + x) / scale,
                (origin[1] as f32 + y) / scale,
            ))
    };
    match method {
        "falcon.dragStart" => {
            let ids = args
                .first()
                .and_then(serde_json::Value::as_array)
                .ok_or("Invalid drag items")?
                .iter()
                .map(|value| value.as_str().map(str::to_owned).ok_or("Invalid drag item"))
                .collect::<Result<Vec<_>, _>>()?;
            if !begin(ctx, lib, unlocked, ids, point(1)?) {
                return Err("The drag items are unavailable".into());
            }
        }
        "falcon.dragMove" => update(ctx, point(0)?, false),
        "falcon.dragEnd" => update(ctx, point(0)?, true),
        _ => return Err("Unknown drag action".into()),
    }
    Ok(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use falcon_library::model::{Folder, Item};
    use serde_json::json;

    #[test]
    fn only_live_visible_items_can_be_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::create(dir.path().join("Test.library")).unwrap();
        let mut secret = Folder::new("secret", "Secret", 1);
        secret.password = "c2VjcmV0".into();
        lib.metadata.folders = vec![secret];
        for item in [
            json!({"id": "live", "name": "Live", "ext": "png"}),
            json!({"id": "hidden", "name": "Hidden", "ext": "png", "folders": ["secret"]}),
            json!({"id": "trash", "name": "Trash", "ext": "png", "isDeleted": true}),
        ] {
            lib.items_mut()
                .push(serde_json::from_value::<Item>(item).unwrap());
        }
        let ctx = egui::Context::default();
        let pos = Pos2::new(25.0, 30.0);
        let unlocked = HashSet::new();
        for id in ["hidden", "trash", "missing"] {
            assert!(!begin(&ctx, &lib, &unlocked, vec![id.into()], pos));
        }
        assert!(begin(&ctx, &lib, &unlocked, vec!["live".into()], pos));
        update(&ctx, pos, true);
        let outside = Rect::from_min_max(Pos2::ZERO, Pos2::new(10.0, 10.0));
        let inside = Rect::from_min_max(Pos2::ZERO, Pos2::new(50.0, 50.0));
        assert!(take_drop(&ctx, &lib, &unlocked, outside).is_none());
        assert_eq!(
            take_drop(&ctx, &lib, &unlocked, inside),
            Some(vec!["live".into()])
        );
        assert!(take_drop(&ctx, &lib, &unlocked, inside).is_none());
        assert!(begin(&ctx, &lib, &unlocked, vec!["live".into()], pos));
        update(&ctx, pos, true);
        lib.items_mut()[0].is_deleted = true;
        assert!(take_drop(&ctx, &lib, &unlocked, inside).is_none());
    }
}
