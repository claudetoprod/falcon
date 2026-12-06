use crate::PluginEvent;
use tao::{
    event_loop::{EventLoop, EventLoopBuilder, EventLoopProxy},
    window::Window,
};
use wry::{WebView, WebViewBuilder};

pub(crate) struct NetworkPolicy {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    port: u16,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    _socket: socket2::Socket,
}

impl NetworkPolicy {
    pub(crate) fn new() -> std::io::Result<Self> {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            use socket2::{Domain, Protocol, Socket, Type};
            use std::net::{Ipv4Addr, SocketAddrV4};

            // Reserve a TCP port on loopback without listening on it. Proxy
            // connections fail immediately and cannot reach a local service.
            let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
            socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into())?;
            let port = socket
                .local_addr()?
                .as_socket_ipv4()
                .expect("IPv4 socket")
                .port();
            Ok(Self {
                port,
                _socket: socket,
            })
        }
        #[cfg(target_os = "macos")]
        Ok(Self {})
    }
}

pub(crate) fn initialize() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    gtk::init()?;
    Ok(())
}

pub(crate) fn event_loop(mut builder: EventLoopBuilder<PluginEvent>) -> EventLoop<PluginEvent> {
    #[allow(unused_mut)]
    let mut events = builder.build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        events.set_activation_policy(ActivationPolicy::Accessory);
    }
    events
}

#[cfg(target_os = "linux")]
pub(crate) fn build(
    builder: WebViewBuilder<'_>,
    window: &Window,
    proxy: EventLoopProxy<PluginEvent>,
    network: &NetworkPolicy,
) -> Result<WebView, Box<dyn std::error::Error>> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;

    let content = window
        .default_vbox()
        .ok_or_else(|| std::io::Error::other("plugin window has no GTK content box"))?;
    let view = linux_builder(builder, network).build_gtk(content)?;
    secure_linux_view(&view, &proxy);
    gtk::prelude::WidgetExt::show_all(content);
    let _ = proxy.send_event(PluginEvent::PolicyInstalled(Ok(())));
    Ok(view)
}

#[cfg(target_os = "linux")]
fn linux_builder<'a>(builder: WebViewBuilder<'a>, network: &NetworkPolicy) -> WebViewBuilder<'a> {
    builder.with_proxy_config(wry::ProxyConfig::Http(wry::ProxyEndpoint {
        host: "127.0.0.1".into(),
        port: network.port.to_string(),
    }))
}

#[cfg(target_os = "linux")]
fn secure_linux_view(view: &WebView, proxy: &EventLoopProxy<PluginEvent>) {
    use webkit2gtk::{
        FileChooserRequestExt, SecurityManagerExt, SettingsExt, WebContextExt, WebViewExt,
    };
    use wry::WebViewExtUnix;

    let native = view.webview();
    if let Some(manager) = native
        .context()
        .and_then(|context| context.security_manager())
    {
        manager.register_uri_scheme_as_cors_enabled(crate::assets::SCHEME);
    }
    if let Some(settings) = native.settings() {
        settings.set_enable_webrtc(false);
        settings.set_enable_media_stream(false);
        settings.set_enable_dns_prefetching(false);
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
    }
    native.connect_run_file_chooser(|_, request| {
        request.cancel();
        true
    });
    let process_proxy = proxy.clone();
    native.connect_web_process_terminated(move |_, _| {
        let _ = process_proxy.send_event(PluginEvent::WebProcessTerminated);
    });
}

#[cfg(target_os = "linux")]
#[path = "platform/linux.rs"]
mod linux;

#[cfg(target_os = "linux")]
pub(crate) use linux::{build_inline, inline_target, set_inline_bounds};

#[cfg(target_os = "linux")]
pub(crate) fn initialize_inline() -> Result<(), Box<dyn std::error::Error>> {
    gtk::gdk::set_allowed_backends("x11");
    initialize()
}

#[cfg(target_os = "windows")]
pub(crate) fn configure_windows<'a>(
    builder: WebViewBuilder<'a>,
    network: &NetworkPolicy,
) -> WebViewBuilder<'a> {
    use wry::WebViewBuilderExtWindows;

    builder
        .with_https_scheme(true)
        .with_browser_accelerator_keys(false)
        .with_additional_browser_args(format!(
            "--proxy-server=http://127.0.0.1:{} --proxy-bypass-list=<-loopback> \
             --disable-background-networking --force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            network.port,
        ))
}

#[cfg(target_os = "windows")]
pub(crate) fn watch_windows_process(
    view: &WebView,
    terminated: impl Fn() + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PROCESS_FAILED_KIND,
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
        },
        ProcessFailedEventHandler,
    };
    use wry::WebViewExtWindows;

    let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: The callback owns the event arguments and kind is writable.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            if matches!(
                kind,
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                    | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
            ) {
                terminated();
            }
        }
        Ok(())
    }));
    // SAFETY: The view owns the live COM controller and retains the handler.
    unsafe {
        view.controller()
            .CoreWebView2()?
            .add_ProcessFailed(&handler, &mut 0)?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn build(
    builder: WebViewBuilder<'_>,
    window: &Window,
    proxy: EventLoopProxy<PluginEvent>,
    network: &NetworkPolicy,
) -> Result<WebView, Box<dyn std::error::Error>> {
    let view = configure_windows(builder, network).build(window)?;
    let process_proxy = proxy.clone();
    watch_windows_process(&view, move || {
        let _ = process_proxy.send_event(PluginEvent::WebProcessTerminated);
    })?;
    let _ = proxy.send_event(PluginEvent::PolicyInstalled(Ok(())));
    Ok(view)
}

#[cfg(target_os = "macos")]
pub(crate) fn build(
    builder: WebViewBuilder<'_>,
    window: &Window,
    proxy: EventLoopProxy<PluginEvent>,
    _network: &NetworkPolicy,
) -> Result<WebView, Box<dyn std::error::Error>> {
    let process_proxy = proxy.clone();
    let view = configure_macos(builder, move || {
        let _ = process_proxy.send_event(PluginEvent::WebProcessTerminated);
    })
    .build(window)?;
    install_macos_policy(&view, move |result| {
        let _ = proxy.send_event(PluginEvent::PolicyInstalled(result));
    })?;
    Ok(view)
}

#[cfg(target_os = "macos")]
pub(crate) fn configure_macos(
    builder: WebViewBuilder<'_>,
    terminated: impl Fn() + 'static,
) -> WebViewBuilder<'_> {
    use wry::WebViewBuilderExtDarwin;

    builder
        .with_allow_link_preview(false)
        .with_on_web_content_process_terminate_handler(terminated)
}

#[cfg(target_os = "macos")]
pub(crate) fn install_macos_policy(
    view: &WebView,
    ready: impl Fn(Result<(), String>) + 'static,
) -> std::io::Result<()> {
    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSError, NSString};
    use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
    use wry::WebViewExtMacOS;

    let content = view.manager();
    let main = MainThreadMarker::new().expect("plugin window runs on the main thread");
    // SAFETY: WebKit's rule store is accessed on the main thread.
    let store = unsafe { WKContentRuleListStore::defaultStore(main) }
        .ok_or_else(|| std::io::Error::other("plugin content rule store is unavailable"))?;
    let identifier = NSString::from_str("FalconPluginOffline");
    let rules = NSString::from_str(
        r#"[
            {"trigger":{"url-filter":".*"},"action":{"type":"block"}},
            {"trigger":{"url-filter":"^falcon-plugin://content\\.invalid/"},"action":{"type":"ignore-previous-rules"}},
            {"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}},
            {"trigger":{"url-filter":"^blob:"},"action":{"type":"ignore-previous-rules"}}
        ]"#,
    );
    let completion = RcBlock::new(move |rules: *mut WKContentRuleList, error: *mut NSError| {
        // SAFETY: WebKit returns live objects for the duration of this completion block.
        let result = unsafe {
            if let Some(rules) = rules.as_ref() {
                content.addContentRuleList(rules);
                Ok(())
            } else {
                Err(error.as_ref().map_or_else(
                    || "cannot load the plugin content rules".into(),
                    |error| error.localizedDescription().to_string(),
                ))
            }
        };
        ready(result);
    });
    // SAFETY: All arguments are non-null, and WebKit copies the block for later invocation.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&identifier),
            Some(&rules),
            Some(&completion),
        );
    }
    Ok(())
}
