use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

fn default_kind() -> String {
    "serial".into()
}

/// SSH 连接参数；`host` 可以是主机名，也可以是 `~/.ssh/config` 里的别名。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SshOptions {
    pub host: String,
    /// 0 表示使用 22 或 ssh config 里的端口
    pub port: u16,
    /// 空表示当前用户
    pub user: String,
    /// 空表示自动查找
    pub identity_file: String,
    /// 明文保存在 profiles.json；空表示连接时弹窗询问
    pub password: String,
}

/// 本地 shell 启动参数。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShellOptions {
    /// pwsh | powershell | wsl
    pub program: String,
    /// 仅 wsl 使用，空表示默认发行版
    pub distro: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// serial（默认）| ssh | shell
    #[serde(default = "default_kind")]
    pub kind: String,
    /// 目标标识：串口名 / user@host / pwsh、powershell、wsl:<发行版>
    pub port_name: String,
    #[serde(default)]
    pub ssh: Option<SshOptions>,
    #[serde(default)]
    pub shell: Option<ShellOptions>,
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
            kind: default_kind(),
            port_name: String::new(),
            ssh: None,
            shell: None,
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
    /// 侧栏位置：left（默认）/ right
    pub sidebar_side: String,
    /// 侧栏是否隐藏
    pub sidebar_hidden: bool,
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
            sidebar_side: "left".into(),
            sidebar_hidden: false,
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

    #[test]
    fn old_profile_without_kind_parses_as_serial() {
        let value = serde_json::json!({
            "id": "p1",
            "name": "设备",
            "portName": "COM6",
            "baudRate": 115200,
            "dataBits": 8,
            "stopBits": "1",
            "parity": "none",
            "flowControl": "none",
            "dtr": false,
            "rts": false
        });
        let profile: Profile = serde_json::from_value(value).unwrap();
        assert_eq!(profile.kind, "serial");
        assert!(profile.ssh.is_none());
        assert!(profile.shell.is_none());
    }

    #[test]
    fn profile_roundtrip_keeps_ssh_options() {
        let profile = Profile {
            kind: "ssh".into(),
            port_name: "root@10.0.0.5".into(),
            ssh: Some(SshOptions {
                host: "10.0.0.5".into(),
                port: 2222,
                user: "root".into(),
                identity_file: "C:/Users/me/.ssh/id_ed25519".into(),
                ..Default::default()
            }),
            ..Profile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(json.contains("\"kind\":\"ssh\""));
        assert!(json.contains("\"identityFile\""));
        let back: Profile = serde_json::from_str(&json).unwrap();
        let ssh = back.ssh.expect("ssh options missing");
        assert_eq!(ssh.host, "10.0.0.5");
        assert_eq!(ssh.port, 2222);
        assert_eq!(ssh.user, "root");
    }

    #[test]
    fn ssh_options_roundtrip_keeps_password() {
        let profile = Profile {
            kind: "ssh".into(),
            ssh: Some(SshOptions {
                host: "10.0.0.5".into(),
                password: "secret".into(),
                ..Default::default()
            }),
            ..Profile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(json.contains("\"password\":\"secret\""));
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.ssh.unwrap().password, "secret");
    }

    #[test]
    fn profile_roundtrip_keeps_shell_options() {
        let profile = Profile {
            kind: "shell".into(),
            port_name: "wsl:Ubuntu".into(),
            shell: Some(ShellOptions {
                program: "wsl".into(),
                distro: "Ubuntu".into(),
            }),
            ..Profile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(json.contains("\"distro\":\"Ubuntu\""));
        let back: Profile = serde_json::from_str(&json).unwrap();
        let shell = back.shell.expect("shell options missing");
        assert_eq!(shell.program, "wsl");
        assert_eq!(shell.distro, "Ubuntu");
    }
}
