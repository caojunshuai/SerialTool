use std::collections::HashMap;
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
    /// 交互式终端：开启时键盘输入会发给设备；纯日志设备可关闭
    #[serde(default = "default_true")]
    pub interactive: bool,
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
    /// 配色主题：dark / light（浅色 UI + 深色终端为 mixed）
    pub theme: String,
    pub auto_copy: bool,
    /// 会话录制内容：text（默认）/ raw / both
    pub log_mode: String,
    /// 文本日志每行是否带时间戳
    pub record_timestamps: bool,
    /// 录制保存根目录；None / 空 = 启动目录下的 record/
    pub record_dir: Option<String>,
    pub local_echo: bool,
    pub font_size: u32,
    /// 终端字体（CSS font-family）；空 = 内置默认
    pub font_family: String,
    /// 左侧栏宽度（px）
    pub sidebar_width: u32,
    /// 独立时间戳列
    pub timestamps: bool,
    /// 规则高亮
    pub enhance: bool,
    /// 快捷键：打开搜索（如 Ctrl+F）
    pub shortcut_search: String,
    /// 快捷键：聚焦发送框（如 Alt+S）
    pub shortcut_focus_send: String,
    pub last_profile_id: Option<String>,
    /// None 表示"使用前端内置默认规则"
    pub highlight_rules: Option<Vec<HighlightRule>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_lines: 200_000,
            theme: "dark".into(),
            auto_copy: true,
            log_mode: "text".into(),
            record_timestamps: true,
            record_dir: None,
            local_echo: false,
            font_size: 13,
            font_family: String::new(),
            sidebar_width: 290,
            timestamps: true,
            enhance: true,
            shortcut_search: "Ctrl+F".into(),
            shortcut_focus_send: "Alt+S".into(),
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
    /// 会话表：每个会话保留配置与日志目录，live 为空表示"已断开但标签还开着"
    pub sessions: HashMap<u64, SessionRecord>,
    pub next_session_id: u64,
}

pub struct SessionRecord {
    pub profile: Profile,
    pub live: Option<Connection>,
    pub session_dir: Option<String>,
}

pub struct AppState {
    pub inner: Mutex<Inner>,
    pub paths: AppPaths,
}

impl AppState {
    pub fn shutdown(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            for (_, record) in inner.sessions.drain() {
                if let Some(live) = record.live {
                    live.stop.store(true, std::sync::atomic::Ordering::SeqCst);
                    if let Ok(mut slot) = live.session.lock() {
                        if let Some(logger) = slot.as_mut() {
                            logger.flush();
                        }
                    }
                }
            }
        }
    }
}
