//! Starts the isolated Linux helper as a child of Falcon's X11 window.

use std::os::raw::c_ulong;
use std::sync::mpsc::TryRecvError;

use falcon_plugin_protocol::{HostMessage, InlineBounds, WindowMessage};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::session::Session;

fn x11_window(handle: RawWindowHandle) -> Option<c_ulong> {
    match handle {
        RawWindowHandle::Xlib(handle) if handle.window != 0 => Some(handle.window),
        _ => None,
    }
}

fn xid(parent: &impl HasWindowHandle) -> Option<c_ulong> {
    x11_window(parent.window_handle().ok()?.as_raw())
}

pub(crate) struct InlineWindow {
    session: Session,
    bounds: Option<InlineBounds>,
}

impl InlineWindow {
    pub(crate) fn supported(parent: &impl HasWindowHandle) -> bool {
        xid(parent).is_some()
    }

    pub(crate) fn new(
        parent: &impl HasWindowHandle,
        init: HostMessage,
        bounds: InlineBounds,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let xid = xid(parent).ok_or("Inline plugins require an X11 window on Linux")?;
        let session = Session::spawn_inline(init, xid, wake).map_err(|error| error.to_string())?;
        let mut window = Self {
            session,
            bounds: None,
        };
        window.set_bounds(Some(bounds))?;
        Ok(window)
    }

    pub(crate) fn set_bounds(&mut self, bounds: Option<InlineBounds>) -> Result<(), String> {
        if self.bounds != bounds {
            self.send(HostMessage::InlineBounds { bounds })?;
            self.bounds = bounds;
        }
        Ok(())
    }

    pub(crate) fn set_theme(&mut self, dark: bool) -> Result<(), String> {
        self.send(HostMessage::ThemeChanged { dark })
    }

    pub(crate) fn send(&self, message: HostMessage) -> Result<(), String> {
        self.session
            .send(message)
            .then_some(())
            .ok_or_else(|| "The plugin helper cannot receive messages".into())
    }

    pub(crate) fn next_message(&mut self) -> Result<Option<WindowMessage>, String> {
        match self.session.incoming.try_recv() {
            Ok(message) => message.map(Some).map_err(|error| error.to_string()),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(self
                .session
                .startup_error()
                .unwrap_or("The plugin helper stopped")
                .into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::{WaylandWindowHandle, XlibWindowHandle};

    #[test]
    fn only_x11_handles_supply_a_parent_id() {
        assert_eq!(x11_window(XlibWindowHandle::new(42).into()), Some(42));
        assert_eq!(x11_window(XlibWindowHandle::new(0).into()), None);
        let wayland = WaylandWindowHandle::new(std::ptr::NonNull::dangling());
        assert_eq!(x11_window(wayland.into()), None);
    }
}
