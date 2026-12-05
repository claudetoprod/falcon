//! Messages between Falcon and its plugin window process.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Maximum size of a line from the Falcon host, including the newline.
pub const MAX_HOST_MESSAGE: usize = 32 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
pub struct WindowConfig {
    pub entry: PathBuf,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub min_width: Option<u32>,
    pub min_height: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMessage {
    Init {
        root: PathBuf,
        storage_dir: PathBuf,
        config: WindowConfig,
        manifest: Value,
        generation: u64,
        library: Value,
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
