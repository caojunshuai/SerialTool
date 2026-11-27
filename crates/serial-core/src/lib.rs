//! SerialTool 核心库：串口会话、流式解码、切行、保存日志、日志缓冲与配置读写。
//!
//! 与 UI 无关。会话数据通过事件通道交给调用方，错误统一以 `String` 返回。

pub mod demo;
pub mod model;
pub mod ports;
pub mod record;
pub mod session;
pub mod storage;
pub mod text;

pub use model::{
    Counters, HighlightRule, Macro, Profile, Settings, ShellOptions, SshOptions,
};
pub use ports::{list_ports, PortInfo};
pub use record::{RecordingInfo, SessionLogger};
pub use session::{Session, SessionEvent, SessionWaker};
pub use text::{
    format_ts, now_ms, parse_hex, strip_ansi, ByteDecoder, LineSplitter, Utf8Stream,
};
