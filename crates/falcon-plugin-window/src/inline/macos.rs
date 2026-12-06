use crate::platform::{NetworkPolicy, configure_macos, install_macos_policy};
use falcon_plugin_protocol::InlineBounds;
use objc2_app_kit::NSView;
use raw_window_handle::HasWindowHandle;
use wry::{
    WebView, WebViewBuilder, WebViewExtMacOS,
    dpi::{PhysicalPosition, PhysicalSize},
};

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
    _network: &NetworkPolicy,
    ready: impl Fn(Result<(), String>) + 'static,
    terminated: impl Fn() + 'static,
) -> Result<WebView, String> {
    let view = configure_macos(builder, terminated)
        .with_bounds(rect(bounds))
        .build_as_child(parent)
        .map_err(|error| error.to_string())?;
    install_macos_policy(&view, ready).map_err(|error| error.to_string())?;
    Ok(view)
}

pub(super) fn set_bounds(view: &WebView, bounds: InlineBounds) -> Result<(), String> {
    view.set_bounds(rect(bounds))
        .map_err(|error| error.to_string())
}

pub(super) fn restore_focus(view: &WebView) {
    let child = view.webview();
    if let Some(window) = child.window()
        && let Some(first) = window.firstResponder()
        && let Ok(first) = first.downcast::<NSView>()
        && first.isDescendantOf(&child)
    {
        let _ = view.focus_parent();
    }
}
