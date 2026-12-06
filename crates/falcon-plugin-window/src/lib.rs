//! Native window process for a local HTML plugin.

mod assets;
mod browser;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod inline;
mod platform;
mod storage;

use browser::{Bridge, BrowserStart, PageMessage};

use falcon_plugin_protocol::{HostMessage, MAX_HOST_MESSAGE, WindowMessage};
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use inline::InlineWindow;
use serde::Serialize;
use std::{
    io::{self, BufRead, Read, Write},
    time::{Duration, Instant},
};
use storage::Storage;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::run_return::EventLoopExtRunReturn,
    window::{Window, WindowBuilder},
};
use wry::{WebContext, WebView};

const START_TIMEOUT: Duration = Duration::from_secs(15);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
enum PluginEvent {
    Host(HostMessage),
    HostDisconnected,
    Page(PageMessage),
    PolicyInstalled(Result<(), String>),
    WebProcessTerminated,
}

#[derive(Clone, Copy)]
enum Phase {
    Loading(Instant),
    Running,
    Closing(Instant),
}

/// Run the plugin window on the main thread of a new Falcon process.
///
/// Read a [HostMessage::Init] on stdin before the window opens. Subsequent
/// messages use one JSON record per line on stdin and stdout.
pub fn run_child() -> u8 {
    match run() {
        Ok(()) => 0,
        Err(error) => {
            let _ = send(
                &mut io::stdout(),
                &WindowMessage::Diagnostic {
                    message: error.to_string(),
                },
            );
            1
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = io::BufReader::new(io::stdin());
    let Some(init @ HostMessage::Init { .. }) = read_host(&mut input)? else {
        return Err(io::Error::other("missing plugin window initialization").into());
    };
    #[cfg(target_os = "linux")]
    let inline = platform::inline_target()?;
    #[cfg(target_os = "linux")]
    let standalone = inline.is_none();
    #[cfg(not(target_os = "linux"))]
    let standalone = true;
    #[cfg(target_os = "linux")]
    if !standalone {
        platform::initialize_inline()?;
    } else {
        platform::initialize()?;
    }
    #[cfg(not(target_os = "linux"))]
    platform::initialize()?;
    let BrowserStart {
        source,
        config,
        storage,
        storage_warning,
        generation,
        library,
    } = BrowserStart::new(init, !standalone)?;
    let mut output = io::stdout();
    if let Some(message) = storage_warning {
        send(&mut output, &WindowMessage::Diagnostic { message })?;
    }

    let mut event_loop = platform::event_loop(EventLoopBuilder::with_user_event());
    let proxy = event_loop.create_proxy();
    let window = standalone
        .then(|| {
            WindowBuilder::new()
                .with_title(config.title)
                .with_visible(false)
                .with_inner_size(LogicalSize::new(config.width, config.height))
                .with_min_inner_size(LogicalSize::new(
                    config.min_width.unwrap_or(1),
                    config.min_height.unwrap_or(1),
                ))
                .build(&event_loop)
        })
        .transpose()?;

    // WebView2 requires a user data folder even in private mode.
    let profile = tempfile::tempdir()?;
    let network = platform::NetworkPolicy::new()?;
    let mut context = WebContext::new(Some(profile.path().into()));
    let page_proxy = proxy.clone();
    let (builder, bridge) = source.builder(&mut context, move |message| {
        let _ = page_proxy.send_event(PluginEvent::Page(message));
    });
    #[cfg(target_os = "linux")]
    let mut inline_window = None;
    let webview = match &window {
        Some(window) => platform::build(builder, window, proxy.clone(), &network)?,
        #[cfg(target_os = "linux")]
        None => {
            let (webview, surface) = platform::build_inline(
                builder,
                inline.as_ref().expect("inline target selected"),
                proxy.clone(),
                &network,
            )?;
            inline_window = Some(surface);
            webview
        }
        #[cfg(not(target_os = "linux"))]
        None => unreachable!("standalone plugin requires a window"),
    };
    let mut session = Session {
        webview,
        window,
        #[cfg(target_os = "linux")]
        inline_window,
        #[cfg(target_os = "linux")]
        inline_bounds: None,
        #[cfg(target_os = "linux")]
        inline_theme: None,
        output,
        storage,
        bridge,
        phase: Phase::Loading(Instant::now() + START_TIMEOUT),
        library,
        generation,
        last_call: 0,
    };
    std::thread::Builder::new()
        .name("plugin-window-host".into())
        .spawn(move || receive_host(input, proxy))?;
    let mut failure = None;
    let status = event_loop.run_return(|event, _, control| {
        let result = session.handle(event);
        if matches!(result, Ok(true)) {
            *control = ControlFlow::Exit;
        } else if let Err(error) = result {
            failure = Some(error);
            *control = ControlFlow::Exit;
        } else {
            *control = match session.phase {
                Phase::Loading(deadline) | Phase::Closing(deadline) => {
                    ControlFlow::WaitUntil(deadline)
                }
                Phase::Running => ControlFlow::Wait,
            };
        }
    });
    if let Some(error) = failure {
        return Err(error);
    }
    if status != 0 {
        return Err(io::Error::other("plugin display disconnected").into());
    }
    let _ = session.send(&WindowMessage::Closed);
    Ok(())
}

struct Session {
    webview: WebView,
    window: Option<Window>,
    #[cfg(target_os = "linux")]
    inline_window: Option<platform::InlineWindow>,
    #[cfg(target_os = "linux")]
    inline_bounds: Option<falcon_plugin_protocol::InlineBounds>,
    #[cfg(target_os = "linux")]
    inline_theme: Option<bool>,
    output: io::Stdout,
    storage: Storage,
    bridge: Bridge,
    phase: Phase,
    library: HostMessage,
    generation: u64,
    last_call: u64,
}

impl Session {
    fn handle(
        &mut self,
        event: Event<'_, PluginEvent>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let now = Instant::now();
        if matches!(self.phase, Phase::Closing(deadline) if now >= deadline) {
            return Ok(true);
        }
        if matches!(self.phase, Phase::Loading(deadline) if now >= deadline) {
            return Err(io::Error::other("plugin page did not start").into());
        }
        match event {
            Event::UserEvent(PluginEvent::PolicyInstalled(Ok(()))) => {
                self.bridge.load(&self.webview)?
            }
            Event::UserEvent(PluginEvent::PolicyInstalled(Err(message))) => {
                return Err(io::Error::other(message).into());
            }
            Event::UserEvent(PluginEvent::WebProcessTerminated) => {
                return Err(io::Error::other("plugin browser process terminated").into());
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(
                PluginEvent::Host(HostMessage::Close) | PluginEvent::HostDisconnected,
            ) => {
                return self.close();
            }
            Event::WindowEvent {
                event: WindowEvent::Destroyed,
                ..
            } => return Ok(true),
            Event::UserEvent(PluginEvent::Host(message)) => self.handle_host(message)?,
            Event::UserEvent(PluginEvent::Page(PageMessage::Closed))
                if matches!(self.phase, Phase::Closing(_)) =>
            {
                return Ok(true);
            }
            Event::UserEvent(PluginEvent::Page(message)) => self.handle_page(message)?,
            _ => {}
        }
        Ok(false)
    }

    fn handle_host(&mut self, message: HostMessage) -> Result<(), Box<dyn std::error::Error>> {
        if matches!(self.phase, Phase::Closing(_)) {
            return Ok(());
        }
        match message {
            HostMessage::LibraryChanged { generation, .. } => {
                self.generation = generation;
                self.library = message;
                if matches!(self.phase, Phase::Running) {
                    self.deliver(&self.library)?;
                }
            }
            HostMessage::Show if matches!(self.phase, Phase::Running) => {
                self.show();
                self.deliver(&message)?;
            }
            #[cfg(target_os = "linux")]
            HostMessage::InlineBounds { bounds } if self.window.is_none() => {
                self.inline_bounds = bounds;
                if matches!(self.phase, Phase::Running)
                    && let Some(window) = &self.inline_window
                {
                    window.set_bounds(bounds);
                }
            }
            #[cfg(target_os = "linux")]
            HostMessage::ThemeChanged { dark } if self.window.is_none() => {
                self.inline_theme = Some(dark);
                if matches!(self.phase, Phase::Running) {
                    self.deliver(&message)?;
                }
            }
            HostMessage::Result { .. } | HostMessage::Error { .. } => self.deliver(&message)?,
            _ => {}
        }
        Ok(())
    }

    fn handle_page(&mut self, message: PageMessage) -> Result<(), Box<dyn std::error::Error>> {
        match message {
            PageMessage::Ready if matches!(self.phase, Phase::Loading(_)) => {
                self.phase = Phase::Running;
                self.deliver(&self.library)?;
                #[cfg(target_os = "linux")]
                if let Some(dark) = self.inline_theme {
                    self.deliver(&HostMessage::ThemeChanged { dark })?;
                }
                self.deliver(&serde_json::json!({"type": "start"}))?;
                self.show();
                self.send(&WindowMessage::Ready)?;
            }
            PageMessage::Call {
                generation,
                id,
                method,
                args,
            } if !matches!(self.phase, Phase::Closing(_)) && id > self.last_call => {
                self.last_call = id;
                if generation == self.generation && args.is_array() && method.len() <= 100 {
                    self.send(&WindowMessage::Call {
                        generation,
                        id,
                        method,
                        args,
                    })?;
                } else {
                    self.deliver(&HostMessage::Error {
                        id,
                        message: "The plugin call is invalid or the active library changed".into(),
                    })?;
                }
            }
            PageMessage::Diagnostic { message } => {
                self.diagnostic(message.chars().take(1000).collect());
            }
            PageMessage::Store { values } => {
                if let Err(error) = self.storage.save(&values) {
                    self.diagnostic(format!("Cannot write plugin storage: {error}"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        match self.phase {
            Phase::Loading(_) => Ok(true),
            Phase::Running => {
                self.phase = Phase::Closing(Instant::now() + CLOSE_TIMEOUT);
                self.deliver(&HostMessage::Close)?;
                Ok(false)
            }
            Phase::Closing(_) => Ok(false),
        }
    }

    fn show(&self) {
        if let Some(window) = &self.window {
            window.set_visible(true);
            window.set_minimized(false);
            window.set_focus();
        }
        #[cfg(target_os = "linux")]
        if let Some(window) = &self.inline_window {
            window.set_bounds(self.inline_bounds);
        }
    }

    fn deliver(&self, message: &impl Serialize) -> Result<(), Box<dyn std::error::Error>> {
        self.bridge.deliver(&self.webview, message)
    }

    fn send(&mut self, message: &WindowMessage) -> io::Result<()> {
        send(&mut self.output, message)
    }

    fn diagnostic(&mut self, message: String) {
        let _ = self.send(&WindowMessage::Diagnostic { message });
    }
}

fn send(output: &mut impl Write, message: &WindowMessage) -> io::Result<()> {
    serde_json::to_writer(&mut *output, message)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn read_host(input: &mut impl BufRead) -> io::Result<Option<HostMessage>> {
    let mut line = Vec::new();
    if input
        .take(MAX_HOST_MESSAGE as u64 + 1)
        .read_until(b'\n', &mut line)?
        == 0
    {
        return Ok(None);
    }
    if line.len() > MAX_HOST_MESSAGE {
        return Err(io::Error::other(
            "plugin host message exceeds the size limit",
        ));
    }
    Ok(Some(serde_json::from_slice(&line)?))
}

fn receive_host(mut input: impl BufRead, proxy: EventLoopProxy<PluginEvent>) {
    loop {
        let event = match read_host(&mut input) {
            Ok(Some(message)) => PluginEvent::Host(message),
            Ok(None) | Err(_) => {
                let _ = proxy.send_event(PluginEvent::HostDisconnected);
                return;
            }
        };
        if proxy.send_event(event).is_err() {
            return;
        }
    }
}
