//! Native window process for a local HTML plugin.

mod assets;
mod platform;
mod storage;

use assets::{Assets, SCHEME, is_entry};
use falcon_plugin_protocol::{HostMessage, MAX_HOST_MESSAGE, WindowMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cell::Cell,
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    time::{Duration, Instant},
};
use storage::{MAX_STORAGE_BYTES, Storage};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::run_return::EventLoopExtRunReturn,
    window::{Window, WindowBuilder},
};
use wry::{NewWindowResponse, PermissionResponse, WebContext, WebView, WebViewBuilder};

const START_TIMEOUT: Duration = Duration::from_secs(15);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_PAGE_MESSAGE: usize = 512 * 1024;

#[derive(Deserialize)]
struct PageEnvelope {
    token: String,
    #[serde(flatten)]
    message: PageMessage,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PageMessage {
    Ready,
    Call {
        generation: u64,
        id: u64,
        method: String,
        args: Value,
    },
    Diagnostic {
        message: String,
    },
    Store {
        values: BTreeMap<String, String>,
    },
    Closed,
}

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
    let Some(HostMessage::Init {
        root,
        storage_dir,
        config,
        manifest,
        generation,
        library,
    }) = read_host(&mut input)?
    else {
        return Err(io::Error::other("missing plugin window initialization").into());
    };

    platform::initialize()?;
    let (assets, entry) = Assets::open(&root, &config.entry)?;
    let storage = Storage::new(storage_dir);
    let mut output = io::stdout();
    let storage_values = match storage.load() {
        Ok(values) => values,
        Err(error) => {
            send(
                &mut output,
                &WindowMessage::Diagnostic {
                    message: format!("Cannot read plugin storage: {error}"),
                },
            )?;
            BTreeMap::new()
        }
    };
    let mut random = [0_u8; 24];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let source = serde_json::to_string(&(
        entry.as_str(),
        &token,
        storage_values.into_iter().collect::<Vec<_>>(),
        MAX_STORAGE_BYTES,
        manifest,
        generation,
        &library,
    ))?;
    let script = include_str!("bridge.js").replace("FALCON_PLUGIN_WINDOW_CONFIG", &source);

    let mut event_loop = platform::event_loop(EventLoopBuilder::with_user_event());
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title(config.title)
        .with_visible(false)
        .with_inner_size(LogicalSize::new(config.width, config.height))
        .with_min_inner_size(LogicalSize::new(
            config.min_width.unwrap_or(1),
            config.min_height.unwrap_or(1),
        ))
        .build(&event_loop)?;

    // WebView2 requires a user data folder even in private mode.
    let profile = tempfile::tempdir()?;
    let network = platform::NetworkPolicy::new()?;
    let mut context = WebContext::new(Some(profile.path().into()));
    let navigation_entry = entry.clone();
    let navigated = Cell::new(false);
    let page_entry = entry.clone();
    let ipc_token = token.clone();
    let page_proxy = proxy.clone();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_incognito(true)
        .with_devtools(false)
        .with_general_autofill_enabled(false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_drag_drop_handler(|_| true)
        .with_navigation_handler(move |url| {
            is_entry(&url, &navigation_entry) && (url.contains('#') || !navigated.replace(true))
        })
        .with_custom_protocol(SCHEME.into(), move |_, request| assets.respond(request))
        .with_initialization_script(script)
        .with_ipc_handler(move |request| {
            let body = request.body();
            if body.len() <= MAX_PAGE_MESSAGE
                && is_entry(&request.uri().to_string(), &page_entry)
                && let Ok(envelope) = serde_json::from_str::<PageEnvelope>(body)
                && envelope.token == ipc_token
            {
                let _ = page_proxy.send_event(PluginEvent::Page(envelope.message));
            }
        });
    let webview = platform::build(builder, &window, proxy.clone(), &network)?;
    let mut session = Session {
        webview,
        window,
        output,
        storage,
        token,
        phase: Phase::Loading(Instant::now() + START_TIMEOUT),
        library: HostMessage::LibraryChanged {
            generation,
            library,
        },
        generation,
        last_call: 0,
    };
    std::thread::Builder::new()
        .name("plugin-window-host".into())
        .spawn(move || receive_host(input, proxy))?;
    let mut failure = None;
    let status = event_loop.run_return(|event, _, control| {
        let result = session.handle(event, entry.as_str());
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
    window: Window,
    output: io::Stdout,
    storage: Storage,
    token: String,
    phase: Phase,
    library: HostMessage,
    generation: u64,
    last_call: u64,
}

impl Session {
    fn handle(
        &mut self,
        event: Event<'_, PluginEvent>,
        entry: &str,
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
                self.webview.load_url(entry)?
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
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    fn deliver(&self, message: &impl Serialize) -> Result<(), Box<dyn std::error::Error>> {
        let message = serde_json::to_string(message)?;
        self.webview.evaluate_script(&format!(
            "window.__falconReceive(\"{}\",{message});",
            self.token
        ))?;
        Ok(())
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
