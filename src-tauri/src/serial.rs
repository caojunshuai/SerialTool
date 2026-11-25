use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Local;
use serde::Serialize;
use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};
use tauri::{AppHandle, Emitter};

use crate::demo::{DemoReader, DemoWriter, DEMO_PORT};
use crate::model::{Connection, Counters, Profile};

/// 终端文本合批窗口。从这批数据的第一个字节开始计时（不是从上次推送之后），
/// 这样一次读到的回显和紧随其后的输出能落进同一个事件，前端只渲染一次。
const BATCH_MS: u64 = 8;
/// 数据正好停在行尾（\r / \n）时多等一会儿：串口终端经常把回车回显和
/// 命令输出/提示符分成两次写，立刻推送只含 \r\n 的事件会让光标先在下一行
/// 行首单独渲染一帧（看起来闪一下），等输出到齐再一起推就没有这一帧。
const BATCH_LINE_MS: u64 = 30;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub ts: String,
    pub dir: String,
    pub text: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ChunkPayload {
    pub session_id: u64,
    /// 原始解码文本（终端按原样渲染，时间戳/高亮由前端注入）
    pub text: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TxPayload {
    pub session_id: u64,
    pub line: LogLine,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StatusEvent {
    pub session_id: u64,
    pub state: String,
    pub message: Option<String>,
}

pub fn now_ts() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

pub enum ReaderHandle {
    Serial(Box<dyn SerialPort>),
    Demo(DemoReader),
}

impl ReaderHandle {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            ReaderHandle::Serial(port) => port.read(buf),
            ReaderHandle::Demo(demo) => demo.read(buf),
        }
    }
}

pub enum WriterHandle {
    Serial(Box<dyn SerialPort>),
    Demo(DemoWriter),
}

impl WriterHandle {
    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self {
            WriterHandle::Serial(port) => port
                .write_all(bytes)
                .and_then(|_| port.flush())
                .map_err(|e| format!("写入串口失败: {e}")),
            WriterHandle::Demo(demo) => {
                demo.write(bytes);
                Ok(())
            }
        }
    }

    pub fn set_dtr(&mut self, value: bool) -> Result<(), String> {
        match self {
            WriterHandle::Serial(port) => port
                .write_data_terminal_ready(value)
                .map_err(|e| format!("设置 DTR 失败: {e}")),
            WriterHandle::Demo(_) => Ok(()),
        }
    }

    pub fn set_rts(&mut self, value: bool) -> Result<(), String> {
        match self {
            WriterHandle::Serial(port) => port
                .write_request_to_send(value)
                .map_err(|e| format!("设置 RTS 失败: {e}")),
            WriterHandle::Demo(_) => Ok(()),
        }
    }
}

pub struct SessionLogger {
    raw: Option<BufWriter<File>>,
    text: Option<BufWriter<File>>,
    /// 文本日志每行是否带「时间戳 」前缀
    timestamps: bool,
    pub dir: String,
    pub text_path: Option<String>,
    pub raw_path: Option<String>,
}

/// 端口名做目录名：COM6 -> COM6，demo://live -> demo_live
fn safe_component(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "port".into()
    } else {
        cleaned
    }
}

impl SessionLogger {
    /// 按端口聚合目录（<root>/COM6/），文件名用本次开始时间。
    /// mode: text / raw / both；文本日志只写「时间戳 + 收到的一行」，
    /// timestamps 为 false 时只写收到的一行。
    pub fn create(
        root: &Path,
        port: &str,
        mode: &str,
        timestamps: bool,
    ) -> std::io::Result<Self> {
        let dir_path = root.join(safe_component(port));
        std::fs::create_dir_all(&dir_path)?;
        let base = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let want_text = mode != "raw";
        let want_raw = mode != "text";
        let mut stem = base.clone();
        let mut suffix = 0u32;
        loop {
            let text_path = dir_path.join(format!("{stem}.log"));
            let raw_path = dir_path.join(format!("{stem}.bin"));
            let clash =
                (want_text && text_path.exists()) || (want_raw && raw_path.exists());
            if !clash {
                let mut logger = Self {
                    raw: None,
                    text: None,
                    timestamps,
                    dir: dir_path.to_string_lossy().to_string(),
                    text_path: None,
                    raw_path: None,
                };
                if want_raw {
                    logger.raw = Some(BufWriter::new(File::create(&raw_path)?));
                    logger.raw_path = Some(raw_path.to_string_lossy().to_string());
                }
                if want_text {
                    logger.text = Some(BufWriter::new(File::create(&text_path)?));
                    logger.text_path = Some(text_path.to_string_lossy().to_string());
                }
                return Ok(logger);
            }
            suffix += 1;
            stem = format!("{base}-{suffix}");
        }
    }

    pub fn write_raw(&mut self, bytes: &[u8]) {
        if let Some(raw) = self.raw.as_mut() {
            let _ = raw.write_all(bytes);
        }
    }

    /// 一行一条：`2026-11-24 21:01:25.000 <设备输出>`
    /// 关闭时间戳时只写 `<设备输出>`。
    pub fn write_line(&mut self, ts: &str, text: &str) {
        if let Some(writer) = self.text.as_mut() {
            let _ = if self.timestamps {
                writeln!(writer, "{ts} {text}")
            } else {
                writeln!(writer, "{text}")
            };
        }
    }

    pub fn flush(&mut self) {
        if let Some(raw) = self.raw.as_mut() {
            let _ = raw.flush();
        }
        if let Some(text) = self.text.as_mut() {
            let _ = text.flush();
        }
    }
}

/// UTF-8 流式解码：跨包保留不完整的多字节序列
#[derive(Default)]
pub struct Utf8Stream {
    carry: Vec<u8>,
}

impl Utf8Stream {
    pub fn push(&mut self, input: &[u8]) -> String {
        if input.is_empty() && self.carry.is_empty() {
            return String::new();
        }
        let mut buf = Vec::with_capacity(self.carry.len() + input.len());
        buf.extend_from_slice(&self.carry);
        buf.extend_from_slice(input);
        self.carry.clear();

        let mut cut = buf.len();
        for back in 1..=3.min(buf.len()) {
            let idx = buf.len() - back;
            let byte = buf[idx];
            if byte & 0xC0 == 0x80 {
                continue; // 续字节，继续往前找起始字节
            }
            let need = match byte {
                0x00..=0x7F => 1,
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                0xF0..=0xF7 => 4,
                _ => 1,
            };
            if need > back {
                cut = idx;
            }
            break;
        }
        self.carry.extend_from_slice(&buf[cut..]);
        String::from_utf8_lossy(&buf[..cut]).into_owned()
    }

    pub fn flush(&mut self) -> String {
        if self.carry.is_empty() {
            return String::new();
        }
        let rest = std::mem::take(&mut self.carry);
        String::from_utf8_lossy(&rest).into_owned()
    }
}

/// 按 \n 切行，兼容 \r\n；单行过长时强制切出，避免内存堆积
#[derive(Default)]
pub struct LineSplitter {
    buf: String,
}

impl LineSplitter {
    pub fn push(&mut self, text: &str, out: &mut Vec<String>) {
        self.buf.push_str(text);
        while let Some(idx) = self.buf.find('\n') {
            let mut line: String = self.buf.drain(..=idx).collect();
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
            out.push(line);
        }
        if self.buf.len() > 16 * 1024 {
            out.push(std::mem::take(&mut self.buf));
        }
    }

    pub fn flush(&mut self) -> String {
        std::mem::take(&mut self.buf)
    }
}

/// 去掉 ANSI 转义与不可见控制字符，日志视图只保留可读文本
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    for c2 in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c2) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c2) = chars.next() {
                        if c2 == '\x07' {
                            break;
                        }
                        if c2 == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            },
            '\t' => out.push('\t'),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn parse_hex(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != '_')
        .collect();
    let cleaned = cleaned.replace("0x", "").replace("0X", "");
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if cleaned.len() % 2 != 0 {
        return Err("HEX 数据长度必须为偶数".into());
    }
    let raw = cleaned.as_bytes();
    let mut out = Vec::with_capacity(raw.len() / 2);
    let mut i = 0;
    while i < raw.len() {
        let pair = std::str::from_utf8(&raw[i..i + 2])
            .map_err(|_| "无效的 HEX 字符".to_string())?;
        let byte = u8::from_str_radix(pair, 16).map_err(|_| format!("无效的 HEX 字节: {pair}"))?;
        out.push(byte);
        i += 2;
    }
    Ok(out)
}

fn data_bits(bits: u8) -> DataBits {
    match bits {
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        _ => DataBits::Eight,
    }
}

fn stop_bits(value: &str) -> StopBits {
    if value == "2" {
        StopBits::Two
    } else {
        StopBits::One
    }
}

fn parity(value: &str) -> Parity {
    // serialport 4.x 只支持 None / Odd / Even，mark/space 暂不支持
    match value {
        "odd" => Parity::Odd,
        "even" => Parity::Even,
        _ => Parity::None,
    }
}

fn flow_control(value: &str) -> FlowControl {
    match value {
        "software" => FlowControl::Software,
        "hardware" => FlowControl::Hardware,
        _ => FlowControl::None,
    }
}

pub fn open_connection(
    app: AppHandle,
    session_id: u64,
    profile: &Profile,
) -> Result<Connection, String> {
    let counters = Arc::new(Counters::new());
    let stop = Arc::new(AtomicBool::new(false));
    // 录制由用户点「录制」后通过 start_recording 挂上
    let session: Arc<Mutex<Option<SessionLogger>>> = Arc::new(Mutex::new(None));

    if profile.port_name == DEMO_PORT {
        let (reader, writer) = crate::demo::create();
        spawn_reader(
            app,
            session_id,
            ReaderHandle::Demo(reader),
            stop.clone(),
            counters.clone(),
            session.clone(),
        );
        return Ok(Connection {
            port_name: profile.port_name.clone(),
            baud_rate: profile.baud_rate,
            writer: WriterHandle::Demo(writer),
            stop,
            counters,
            session,
            session_dir: None,
        });
    }

    let port = serialport::new(&profile.port_name, profile.baud_rate)
        .data_bits(data_bits(profile.data_bits))
        .stop_bits(stop_bits(&profile.stop_bits))
        .parity(parity(&profile.parity))
        .flow_control(flow_control(&profile.flow_control))
        .timeout(Duration::from_millis(8))
        .open()
        .map_err(|err| format!("无法打开 {}: {err}", profile.port_name))?;

    let mut writer = port
        .try_clone()
        .map_err(|err| format!("初始化串口写句柄失败: {err}"))?;
    // 显式设置初始电平，避免打开瞬间设备复位
    let _ = writer.write_data_terminal_ready(profile.dtr);
    let _ = writer.write_request_to_send(profile.rts);

    spawn_reader(
        app,
        session_id,
        ReaderHandle::Serial(port),
        stop.clone(),
        counters.clone(),
        session.clone(),
    );

    Ok(Connection {
        port_name: profile.port_name.clone(),
        baud_rate: profile.baud_rate,
        writer: WriterHandle::Serial(writer),
        stop,
        counters,
        session,
        session_dir: None,
    })
}

fn spawn_reader(
    app: AppHandle,
    session_id: u64,
    mut reader: ReaderHandle,
    stop: Arc<AtomicBool>,
    counters: Arc<Counters>,
    session: Arc<Mutex<Option<SessionLogger>>>,
) {
    let spawned = std::thread::Builder::new()
        .name(format!("serial-rx-{session_id}"))
        .spawn(move || {
            let mut decoder = Utf8Stream::default();
            let mut splitter = LineSplitter::default();
            let mut terminal_text = String::new();
            let mut last_emit = Instant::now();
            let mut pending_since: Option<Instant> = None;
            let mut buf = [0u8; 16 * 1024];

            let flush = |terminal_text: &mut String| {
                if terminal_text.is_empty() {
                    return;
                }
                let payload = ChunkPayload {
                    session_id,
                    text: std::mem::take(terminal_text),
                };
                let _ = app.emit("serial://chunk", payload);
            };

            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let read = reader.read(&mut buf);
                match read {
                    Ok(0) => std::thread::sleep(Duration::from_millis(5)),
                    Ok(n) => {
                        let bytes = &buf[..n];
                        counters.rx.fetch_add(n as u64, Ordering::Relaxed);
                        if let Ok(mut slot) = session.lock() {
                            if let Some(logger) = slot.as_mut() {
                                logger.write_raw(bytes);
                            }
                        }
                        let text = decoder.push(bytes);
                        if !text.is_empty() {
                            if pending_since.is_none() {
                                pending_since = Some(Instant::now());
                            }
                            terminal_text.push_str(&text);
                            // 行切分只为会话日志服务，终端拿完整原始文本
                            let mut raw_lines = Vec::with_capacity(4);
                            splitter.push(&text, &mut raw_lines);
                            for raw in raw_lines {
                                let clean = strip_ansi(&raw);
                                if clean.trim().is_empty() {
                                    continue;
                                }
                                let ts = now_ts();
                                if let Ok(mut slot) = session.lock() {
                                    if let Some(logger) = slot.as_mut() {
                                        logger.write_line(&ts, &clean);
                                    }
                                }
                            }
                        }
                    }
                    Err(ref err) if err.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(err) => {
                        if !stop.load(Ordering::Relaxed) {
                            flush(&mut terminal_text);
                            let _ = app.emit(
                                "serial://status",
                                StatusEvent {
                                    session_id,
                                    state: "error".into(),
                                    message: Some(format!("连接中断: {err}")),
                                },
                            );
                        }
                        break;
                    }
                }

                // 合批：窗口从这批的第一个字节算起；停在行尾时多等一会儿，
                // 让回车回显和随后的命令输出/提示符一起送给前端
                if let Some(since) = pending_since {
                    let hold = if terminal_text.ends_with('\n')
                        || terminal_text.ends_with('\r')
                    {
                        Duration::from_millis(BATCH_LINE_MS)
                    } else {
                        Duration::from_millis(BATCH_MS)
                    };
                    if since.elapsed() >= hold {
                        flush(&mut terminal_text);
                        pending_since = None;
                    }
                }

                if last_emit.elapsed() >= Duration::from_millis(8) {
                    if let Ok(mut slot) = session.lock() {
                        if let Some(logger) = slot.as_mut() {
                            logger.flush();
                        }
                    }
                    last_emit = Instant::now();
                }
            }

            // 收尾：把解码残余、未换行的尾巴都吐给终端和日志
            let mut rest = decoder.flush();
            rest.push_str(&splitter.flush());
            if !rest.is_empty() {
                terminal_text.push_str(&rest);
                for raw in rest.split('\n') {
                    let clean = strip_ansi(raw.trim_end_matches('\r'));
                    if clean.trim().is_empty() {
                        continue;
                    }
                    if let Ok(mut slot) = session.lock() {
                        if let Some(logger) = slot.as_mut() {
                            logger.write_line(&now_ts(), &clean);
                        }
                    }
                }
            }
            // 读线程结束（拔线/断开）：收尾并关闭日志文件，避免"看起来还在录制"
            if let Ok(mut slot) = session.lock() {
                if let Some(mut logger) = slot.take() {
                    logger.flush();
                }
            }
            flush(&mut terminal_text);
            if !stop.load(Ordering::Relaxed) {
                let _ = app.emit(
                    "serial://status",
                    StatusEvent {
                        session_id,
                        state: "closed".into(),
                        message: None,
                    },
                );
            }
        });

    if let Err(err) = spawned {
        eprintln!("启动串口接收线程失败: {err}");
    }
}

