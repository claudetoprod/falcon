use std::io;
use std::os::raw::c_ulong;

use falcon_plugin_protocol::InlineBounds;
use tao::event_loop::EventLoopProxy;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle,
};
use wry::{Rect, WebView, WebViewBuilder};

use super::{NetworkPolicy, PluginEvent, linux_builder, secure_linux_view};

pub(crate) struct InlineTarget(c_ulong);

impl HasWindowHandle for InlineTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // Falcon keeps the X11 parent alive for the helper's session. If the
        // display or the parent is lost, only this helper process can fail.
        let handle = RawWindowHandle::Xlib(XlibWindowHandle::new(self.0));
        // SAFETY: the handle contains an XID and no borrowed pointers. Wry
        // uses it on the same X11 display inherited from the parent process.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

pub(crate) fn inline_target() -> io::Result<Option<InlineTarget>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--inline-x11")) {
        return Ok(None);
    }
    let xid = args
        .next()
        .and_then(|arg| arg.to_str()?.parse::<c_ulong>().ok())
        .filter(|&id| id != 0 && id <= c_ulong::from(u32::MAX))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid X11 parent window"))?;
    Ok(Some(InlineTarget(xid)))
}

pub(crate) fn build_inline<'a>(
    builder: WebViewBuilder<'a>,
    target: &'a InlineTarget,
    proxy: EventLoopProxy<PluginEvent>,
    network: &NetworkPolicy,
) -> Result<WebView, Box<dyn std::error::Error>> {
    let view = linux_builder(builder, network)
        .with_visible(false)
        .with_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(1, 1).into(),
        })
        .build_as_child(target)?;
    secure_linux_view(&view, &proxy);
    let _ = proxy.send_event(PluginEvent::PolicyInstalled(Ok(())));
    Ok(view)
}

pub(crate) fn set_inline_bounds(view: &WebView, bounds: Option<InlineBounds>) -> wry::Result<()> {
    if let Some(bounds) = bounds.filter(|bounds| bounds.width > 0 && bounds.height > 0) {
        view.set_bounds(Rect {
            position: PhysicalPosition::new(bounds.x, bounds.y).into(),
            size: PhysicalSize::new(bounds.width, bounds.height).into(),
        })?;
        view.set_visible(true)?;
    } else {
        view.set_visible(false)?;
    }
    Ok(())
}
