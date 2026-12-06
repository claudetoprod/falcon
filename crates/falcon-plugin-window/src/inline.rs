#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use crate::{
    CLOSE_TIMEOUT, START_TIMEOUT,
    browser::{Bridge, BrowserStart, PageMessage},
    platform::NetworkPolicy,
    storage::Storage,
};
use falcon_plugin_protocol::{HostMessage, InlineBounds, WindowMessage};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    sync::{Arc, mpsc},
    time::Instant,
};
use wry::{WebContext, WebView};

#[cfg(target_os = "macos")]
use macos as native;
#[cfg(target_os = "windows")]
use windows as native;

const EVENT_CAPACITY: usize = 128;

enum Event {
    Policy(Result<(), String>),
    Page(PageMessage),
    ContentProcessStopped,
}

#[derive(Clone, Copy)]
enum State {
    Loading(Instant),
    Ready,
    Closing(Instant),
    Closed,
}

/// A local plugin inside the native Falcon window.
///
/// Create and use this view on the GUI thread. Drop it before its parent.
pub struct InlineWindow {
    view: WebView,
    events: mpsc::Receiver<Event>,
    bridge: Bridge,
    storage: Storage,
    storage_warning: Option<String>,
    library: HostMessage,
    generation: u64,
    last_call: u64,
    bounds: Option<InlineBounds>,
    dark: Option<bool>,
    visible: bool,
    state: State,
    _context: WebContext,
    _profile: tempfile::TempDir,
    _network: NetworkPolicy,
}

impl InlineWindow {
    pub fn supported(parent: &impl HasWindowHandle) -> bool {
        parent.window_handle().is_ok_and(|handle| {
            let handle = handle.as_raw();
            #[cfg(target_os = "macos")]
            return matches!(handle, RawWindowHandle::AppKit(_));
            #[cfg(target_os = "windows")]
            return matches!(handle, RawWindowHandle::Win32(_));
        })
    }

    pub fn new(
        parent: &impl HasWindowHandle,
        init: HostMessage,
        bounds: InlineBounds,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        if !Self::supported(parent) {
            return Err("Falcon cannot embed a plugin in this window".into());
        }
        if bounds.width == 0 || bounds.height == 0 {
            return Err("The plugin content area is empty".into());
        }
        let BrowserStart {
            source,
            storage,
            storage_warning,
            generation,
            library,
            ..
        } = BrowserStart::new(init, true).map_err(|error| error.to_string())?;
        let profile = tempfile::tempdir().map_err(|error| error.to_string())?;
        let network = NetworkPolicy::new().map_err(|error| error.to_string())?;
        let mut context = WebContext::new(Some(profile.path().into()));
        let (send, events) = mpsc::sync_channel(EVENT_CAPACITY);
        let wake = Arc::new(wake);
        let event = move |event| {
            if send.try_send(event).is_ok() {
                wake();
            }
        };
        let page = event.clone();
        let policy = event.clone();
        let (builder, bridge) = source.builder(&mut context, move |message| {
            page(Event::Page(message));
        });
        let view = native::build(
            builder.with_visible(false).with_focused(false),
            parent,
            bounds,
            &network,
            move |result| policy(Event::Policy(result)),
            move || event(Event::ContentProcessStopped),
        )?;
        Ok(Self {
            view,
            events,
            bridge,
            storage,
            storage_warning,
            library,
            generation,
            last_call: 0,
            bounds: Some(bounds),
            dark: None,
            visible: false,
            state: State::Loading(Instant::now() + START_TIMEOUT),
            _context: context,
            _profile: profile,
            _network: network,
        })
    }

    /// Place the plugin in the content area. `None` hides the existing page.
    pub fn set_bounds(&mut self, bounds: Option<InlineBounds>) -> Result<(), String> {
        let bounds = bounds.filter(|bounds| bounds.width > 0 && bounds.height > 0);
        if self.bounds != bounds {
            if let Some(bounds) = bounds {
                native::set_bounds(&self.view, bounds)?;
            }
            self.bounds = bounds;
        }
        self.update_visibility()
    }

    pub fn set_theme(&mut self, dark: bool) -> Result<(), String> {
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            if matches!(self.state, State::Ready) {
                self.deliver(&HostMessage::ThemeChanged { dark })?;
            }
        }
        Ok(())
    }

    pub fn send(&mut self, message: HostMessage) -> Result<(), String> {
        if matches!(self.state, State::Closing(_) | State::Closed) {
            return Ok(());
        }
        match message {
            HostMessage::LibraryChanged { generation, .. } => {
                self.generation = generation;
                self.library = message;
                if matches!(self.state, State::Ready) {
                    self.deliver(&self.library)?;
                }
            }
            HostMessage::Show if matches!(self.state, State::Ready) => self.deliver(&message)?,
            HostMessage::Result { .. } | HostMessage::Error { .. } => self.deliver(&message)?,
            HostMessage::InlineBounds { bounds } => self.set_bounds(bounds)?,
            HostMessage::ThemeChanged { dark } => self.set_theme(dark)?,
            HostMessage::Close => {
                let ready = matches!(self.state, State::Ready);
                self.state = State::Closing(
                    Instant::now()
                        + if ready {
                            CLOSE_TIMEOUT
                        } else {
                            std::time::Duration::ZERO
                        },
                );
                self.update_visibility()?;
                if ready {
                    self.deliver(&HostMessage::Close)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Drain messages from the page. Poll again during startup and close,
    /// when a stalled browser can reach its deadline without sending an event.
    pub fn next_message(&mut self) -> Result<Option<WindowMessage>, String> {
        let now = Instant::now();
        match self.state {
            State::Loading(deadline) if now >= deadline => {
                return Err("The inline plugin page did not start".into());
            }
            State::Closing(deadline) if now >= deadline => {
                self.state = State::Closed;
                return Ok(Some(WindowMessage::Closed));
            }
            State::Closed => return Ok(None),
            _ => {}
        }
        if let Some(message) = self.storage_warning.take() {
            return Ok(Some(WindowMessage::Diagnostic { message }));
        }
        for _ in 0..EVENT_CAPACITY {
            let Ok(event) = self.events.try_recv() else {
                break;
            };
            match event {
                Event::Policy(result) => {
                    result?;
                    if matches!(self.state, State::Loading(_)) {
                        self.bridge
                            .load(&self.view)
                            .map_err(|error| error.to_string())?;
                    }
                }
                Event::ContentProcessStopped => {
                    return Err("The inline plugin browser process stopped".into());
                }
                Event::Page(message) => {
                    if let Some(message) = self.handle_page(message)? {
                        return Ok(Some(message));
                    }
                }
            }
        }
        Ok(None)
    }

    fn handle_page(&mut self, message: PageMessage) -> Result<Option<WindowMessage>, String> {
        match message {
            PageMessage::Ready if matches!(self.state, State::Loading(_)) => {
                self.state = State::Ready;
                self.deliver(&self.library)?;
                if let Some(dark) = self.dark {
                    self.deliver(&HostMessage::ThemeChanged { dark })?;
                }
                self.deliver(&serde_json::json!({"type": "start"}))?;
                self.update_visibility()?;
                Ok(Some(WindowMessage::Ready))
            }
            PageMessage::Call {
                generation,
                id,
                method,
                args,
            } if !matches!(self.state, State::Closing(_) | State::Closed)
                && id > self.last_call =>
            {
                self.last_call = id;
                if generation == self.generation && args.is_array() && method.len() <= 100 {
                    Ok(Some(WindowMessage::Call {
                        generation,
                        id,
                        method,
                        args,
                    }))
                } else {
                    self.deliver(&HostMessage::Error {
                        id,
                        message: "The plugin call is invalid or the active library changed".into(),
                    })?;
                    Ok(None)
                }
            }
            PageMessage::Diagnostic { message } => Ok(Some(WindowMessage::Diagnostic {
                message: message.chars().take(1000).collect(),
            })),
            PageMessage::Store { values } => {
                Ok(self
                    .storage
                    .save(&values)
                    .err()
                    .map(|error| WindowMessage::Diagnostic {
                        message: format!("Cannot write plugin storage: {error}"),
                    }))
            }
            PageMessage::Closed if matches!(self.state, State::Closing(_)) => {
                self.state = State::Closed;
                Ok(Some(WindowMessage::Closed))
            }
            _ => Ok(None),
        }
    }

    fn deliver(&self, message: &impl serde::Serialize) -> Result<(), String> {
        self.bridge
            .deliver(&self.view, message)
            .map_err(|error| error.to_string())
    }

    fn update_visibility(&mut self) -> Result<(), String> {
        let visible = self.bounds.is_some() && matches!(self.state, State::Ready);
        if self.visible != visible {
            if !visible {
                #[cfg(target_os = "macos")]
                native::restore_focus(&self.view);
                #[cfg(target_os = "windows")]
                let _ = self.view.focus_parent();
            }
            self.view
                .set_visible(visible)
                .map_err(|error| error.to_string())?;
            self.visible = visible;
        }
        Ok(())
    }
}

impl Drop for InlineWindow {
    fn drop(&mut self) {
        self.bounds = None;
        let _ = self.update_visibility();
    }
}
