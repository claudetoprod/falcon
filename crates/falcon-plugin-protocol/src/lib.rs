//! Messages between Falcon and its plugin window process.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Maximum size of a line from the Falcon host, including the newline.
pub const MAX_HOST_MESSAGE: usize = 32 * 1024 * 1024;

/// Physical pixels relative to the Falcon window's content area.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InlineBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WindowConfig {
    pub entry: PathBuf,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub min_width: Option<u32>,
    pub min_height: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct HandoffItem {
    pub id: String,
    pub name: String,
    pub ext: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ImageHandoff {
    pub item: Option<HandoffItem>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMessage {
    Init {
        root: PathBuf,
        storage_dir: PathBuf,
        config: Box<WindowConfig>,
        manifest: Value,
        generation: u64,
        library: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_handoff: Option<Box<ImageHandoff>>,
    },
    LibraryChanged {
        generation: u64,
        library: Value,
    },
    Result {
        id: u64,
        result: Value,
    },
    Error {
        id: u64,
        message: String,
    },
    InlineBounds {
        bounds: Option<InlineBounds>,
    },
    ThemeChanged {
        dark: bool,
    },
    Close,
    Show,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WindowMessage {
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
    Closed,
}
