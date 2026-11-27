use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// 接收数据编码：utf8（默认）/ gbk
    #[serde(default = "default_encoding")]
    pub encoding: String,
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

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            port_name: String::new(),
            baud_rate: 115_200,
            data_bits: 8,
            stop_bits: "1".into(),
            parity: "none".into(),
            flow_control: "none".into(),
            encoding: "utf8".into(),
            dtr: false,
            rts: false,
            interactive: true,
            created_at: 0,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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

fn default_encoding() -> String {
    "utf8".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub max_lines: usize,
    /// 配色主题：dark / light / mixed
    pub theme: String,
    pub auto_copy: bool,
    /// 保存日志内容：text（默认）/ raw / both
    pub log_mode: String,
    /// 文本日志每行是否带时间戳
    pub record_timestamps: bool,
    /// 日志保存根目录；None / 空 = 启动目录下的 record/
    pub record_dir: Option<String>,
    pub font_size: u32,
    pub font_family: String,
    /// 左侧栏宽度（px）
    pub sidebar_width: u32,
    /// 独立时间戳列
    pub timestamps: bool,
    /// 规则高亮
    pub enhance: bool,
    /// 快捷键：打开搜索
    pub shortcut_search: String,
    /// 快捷键：聚焦发送框
    pub shortcut_focus_send: String,
    /// 快捷键：清屏
    pub shortcut_clear: String,
    /// 终端右键行为：menu（默认）/ copy / paste
    pub right_click: String,
    /// None 表示使用内置默认规则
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
            font_size: 13,
            font_family: String::new(),
            sidebar_width: 290,
            timestamps: true,
            enhance: true,
            shortcut_search: "Ctrl+F".into(),
            shortcut_focus_send: "Alt+S".into(),
            shortcut_clear: "Ctrl+Shift+L".into(),
            right_click: "menu".into(),
            highlight_rules: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Counters {
    pub rx: AtomicU64,
    pub tx: AtomicU64,
}

impl Counters {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rx(&self) -> u64 {
        self.rx.load(Ordering::Relaxed)
    }

    pub fn tx(&self) -> u64 {
        self.tx.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_empty_object_uses_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.max_lines, 200_000);
        assert_eq!(settings.log_mode, "text");
        assert_eq!(settings.shortcut_clear, "Ctrl+Shift+L");
        assert_eq!(settings.right_click, "menu");
        assert!(settings.record_timestamps);
    }

    #[test]
    fn profile_roundtrip_keeps_camel_case() {
        let profile = Profile {
            id: "p1".into(),
            name: "设备".into(),
            port_name: "COM6".into(),
            ..Profile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(json.contains("\"portName\":\"COM6\""));
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.name, "设备");
        assert_eq!(back.baud_rate, 115_200);
        assert_eq!(back.encoding, "utf8");
    }

    #[test]
    fn profile_without_encoding_defaults_to_utf8() {
        let mut value = serde_json::to_value(Profile::default()).unwrap();
        value.as_object_mut().unwrap().remove("encoding");
        let profile: Profile = serde_json::from_value(value).unwrap();
        assert_eq!(profile.encoding, "utf8");
    }
}
