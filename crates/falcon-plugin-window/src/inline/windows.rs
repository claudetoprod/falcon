use falcon_plugin_protocol::InlineBounds;
use raw_window_handle::HasWindowHandle;
use wry::{
    WebView, WebViewBuilder,
    dpi::{PhysicalPosition, PhysicalSize},
};

use crate::platform::{NetworkPolicy, configure_windows, watch_windows_process};

fn rect(bounds: InlineBounds) -> wry::Rect {
    wry::Rect {
        position: PhysicalPosition::new(bounds.x, bounds.y).into(),
        size: PhysicalSize::new(bounds.width, bounds.height).into(),
    }
}

pub(super) fn build<'a>(
    builder: WebViewBuilder<'a>,
    parent: &'a impl HasWindowHandle,
    bounds: InlineBounds,
    network: &NetworkPolicy,
    ready: impl Fn(Result<(), String>) + 'static,
    terminated: impl Fn() + 'static,
) -> Result<WebView, String> {
    let view = configure_windows(builder, network)
        .with_bounds(rect(bounds))
        .build_as_child(parent)
        .map_err(|error| error.to_string())?;
    watch_windows_process(&view, terminated).map_err(|error| error.to_string())?;
    ready(Ok(()));
    Ok(view)
}

pub(super) fn set_bounds(view: &WebView, bounds: InlineBounds) -> Result<(), String> {
    view.set_bounds(rect(bounds))
        .map_err(|error| error.to_string())
}
