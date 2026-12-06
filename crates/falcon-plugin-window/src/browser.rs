//! Browser configuration and IPC setup for a local plugin.

use crate::{
    assets::{Assets, SCHEME, is_entry},
    storage::{MAX_STORAGE_BYTES, Storage},
};
use falcon_plugin_protocol::{HostMessage, WindowConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::Cell, collections::BTreeMap, io};
use url::Url;
use wry::{NewWindowResponse, PermissionResponse, WebContext, WebView, WebViewBuilder};

const MAX_PAGE_MESSAGE: usize = 512 * 1024;

#[derive(Deserialize)]
struct PageEnvelope {
    token: String,
    #[serde(flatten)]
    message: PageMessage,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum PageMessage {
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

pub(crate) struct BrowserStart {
    pub(crate) source: BrowserSource,
    pub(crate) config: WindowConfig,
    pub(crate) storage: Storage,
    pub(crate) storage_warning: Option<String>,
    pub(crate) generation: u64,
    pub(crate) library: HostMessage,
}

impl BrowserStart {
    pub(crate) fn new(init: HostMessage, inline: bool) -> io::Result<Self> {
        let HostMessage::Init {
            root,
            storage_dir,
            config,
            manifest,
            generation,
            library,
            image_handoff,
        } = init
        else {
            return Err(io::Error::other("missing plugin window initialization"));
        };
        let (assets, entry) = Assets::open(&root, &config.entry)?;
        let storage = Storage::new(storage_dir);
        let (values, storage_warning) = match storage.load() {
            Ok(values) => (values, None),
            Err(error) => (
                BTreeMap::new(),
                Some(format!("Cannot read plugin storage: {error}")),
            ),
        };
        let mut random = [0_u8; 24];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let source = serde_json::to_string(&(
            entry.as_str(),
            &token,
            values.into_iter().collect::<Vec<_>>(),
            MAX_STORAGE_BYTES,
            manifest,
            generation,
            &library,
            inline,
            image_handoff,
        ))?;
        Ok(Self {
            source: BrowserSource {
                assets,
                script: include_str!("bridge.js").replace("FALCON_PLUGIN_WINDOW_CONFIG", &source),
                bridge: Bridge { entry, token },
            },
            config: *config,
            storage,
            storage_warning,
            generation,
            library: HostMessage::LibraryChanged {
                generation,
                library,
            },
        })
    }
}

pub(crate) struct BrowserSource {
    assets: Assets,
    script: String,
    bridge: Bridge,
}

impl BrowserSource {
    pub(crate) fn builder<'a>(
        self,
        context: &'a mut WebContext,
        on_message: impl Fn(PageMessage) + 'static,
    ) -> (WebViewBuilder<'a>, Bridge) {
        let navigation_entry = self.bridge.entry.clone();
        let navigated = Cell::new(false);
        let page_entry = self.bridge.entry.clone();
        let ipc_token = self.bridge.token.clone();
        let assets = self.assets;
        let builder = WebViewBuilder::new_with_web_context(context)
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
            .with_initialization_script(self.script)
            .with_ipc_handler(move |request| {
                let body = request.body();
                if body.len() <= MAX_PAGE_MESSAGE
                    && is_entry(&request.uri().to_string(), &page_entry)
                    && let Ok(envelope) = serde_json::from_str::<PageEnvelope>(body)
                    && envelope.token == ipc_token
                {
                    on_message(envelope.message);
                }
            });
        (builder, self.bridge)
    }
}

pub(crate) struct Bridge {
    entry: Url,
    token: String,
}

impl Bridge {
    pub(crate) fn load(&self, view: &WebView) -> wry::Result<()> {
        view.load_url(self.entry.as_str())
    }

    pub(crate) fn deliver(
        &self,
        view: &WebView,
        message: &impl Serialize,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let message = serde_json::to_string(message)?;
        view.evaluate_script(&format!(
            "window.__falconReceive(\"{}\",{message});",
            self.token
        ))?;
        Ok(())
    }
}
