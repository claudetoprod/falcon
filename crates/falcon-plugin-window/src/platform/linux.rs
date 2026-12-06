use std::io;
use std::os::raw::c_ulong;

use falcon_plugin_protocol::InlineBounds;
use gtk::gdk;
use gtk::glib::translate::{ToGlibPtr, from_glib_full};
use gtk::prelude::*;
use tao::event_loop::EventLoopProxy;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtUnix};

use super::{NetworkPolicy, PluginEvent, linux_builder, secure_linux_view};

pub(crate) struct InlineTarget(c_ulong);

pub(crate) struct InlineWindow {
    window: gtk::Window,
    native: gdk::Window,
    _parent: gdk::Window,
}

impl InlineWindow {
    pub(crate) fn set_bounds(&self, bounds: Option<InlineBounds>) {
        if let Some(bounds) = bounds.filter(|bounds| bounds.width > 0 && bounds.height > 0) {
            let scale = f64::from(self.native.scale_factor());
            let (x, y) = PhysicalPosition::new(bounds.x, bounds.y)
                .to_logical::<i32>(scale)
                .into();
            let (width, height) = PhysicalSize::new(bounds.width, bounds.height)
                .to_logical::<i32>(scale)
                .into();
            self.window.resize(width, height);
            self.native.move_resize(x, y, width, height);
            self.window.show_all();
        } else {
            self.window.hide();
        }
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
    target: &InlineTarget,
    proxy: EventLoopProxy<PluginEvent>,
    network: &NetworkPolicy,
) -> Result<(WebView, InlineWindow), Box<dyn std::error::Error>> {
    let display = gdk::Display::default()
        .and_downcast::<gdkx11::X11Display>()
        .ok_or_else(|| io::Error::other("plugin helper has no X11 display"))?;
    // SAFETY: the display is an X11 display. GDK returns an owned reference
    // for a valid XID or null if Falcon has already closed its parent window.
    let parent: Option<gdk::Window> = unsafe {
        from_glib_full(gdkx11::ffi::gdk_x11_window_foreign_new_for_display(
            display.to_glib_none().0,
            target.0,
        ))
    };
    let parent = parent.ok_or_else(|| io::Error::other("plugin X11 parent no longer exists"))?;

    // Host WebKit in a GTK-owned window before reparenting. A GTK wrapper
    // around a foreign XID has no frame clock and cannot paint reliably.
    let window = gtk::Window::new(gtk::WindowType::Popup);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    window.add(&content);
    let view = linux_builder(builder, network).build_gtk(&content)?;
    secure_linux_view(&view, &proxy);
    window.realize();
    let native = window
        .window()
        .ok_or_else(|| io::Error::other("plugin GTK window was not realized"))?;
    native.reparent(&parent, 0, 0);
    let _ = proxy.send_event(PluginEvent::PolicyInstalled(Ok(())));
    Ok((
        view,
        InlineWindow {
            window,
            native,
            _parent: parent,
        },
    ))
}
