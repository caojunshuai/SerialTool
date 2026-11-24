use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::serial::{SessionLogger, WriterHandle};
use crate::storage::AppPaths;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: u8,
    pub stop_bits: String,
    pub parity: String,
    pub flow_control: String,
    pub dtr: bool,
    pub rts: bool,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Macro {
    pub id: String,
    pub name: String,
    pub payload: String,
    #[serde(default = "default_macro_format")]
    pub format: String,
    #[serde(default = "default_append")]
    pub append: String,
    #[serde(default)]
    pub loop_ms: Option<u64>,
}

fn default_macro_format() -> String {
    "text".into()
}

fn default_append() -> String {
    "crlf".into()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightRule {
    pub id: String,
    pub name: String,
    pub pattern: String,
    pub color: String,
    #[serde(default)]
    pub bold: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub custom: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub max_lines: usize,
    pub show_timestamps: bool,
    pub auto_copy: bool,
    pub save_session: bool,
    pub local_echo: bool,
    pub font_size: u32,
    pub active_view: String,
    pub last_profile_id: Option<String>,
    /// None 表示"使用前端内置默认规则"
    pub highlight_rules: Option<Vec<HighlightRule>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_lines: 200_000,
            show_timestamps: true,
            auto_copy: true,
            save_session: true,
            local_echo: false,
            font_size: 13,
            active_view: "log".into(),
            last_profile_id: None,
            highlight_rules: None,
        }
    }
}

pub struct Counters {
    pub rx: AtomicU64,
    pub tx: AtomicU64,
}

impl Counters {
    pub fn new() -> Self {
        Self {
            rx: AtomicU64::new(0),
            tx: AtomicU64::new(0),
        }
    }
}

pub struct Connection {
    pub session_id: u64,
    pub profile_name: String,
    pub port_name: String,
    pub baud_rate: u32,
    pub writer: WriterHandle,
    pub stop: Arc<AtomicBool>,
    pub counters: Arc<Counters>,
    pub session: Arc<Mutex<Option<SessionLogger>>>,
    pub session_dir: Option<String>,
}

pub struct Inner {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub macros: Vec<Macro>,
    pub connection: Option<Connection>,
    pub next_session_id: u64,
}

pub struct AppState {
    pub inner: Mutex<Inner>,
    pub paths: AppPaths,
}

impl AppState {
    pub fn shutdown(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(conn) = inner.connection.take() {
                conn.stop.store(true, std::sync::atomic::Ordering::SeqCst);
                if let Ok(mut slot) = conn.session.lock() {
                    if let Some(logger) = slot.as_mut() {
                        logger.flush();
                    }
                }
            }
        }
    }
}
