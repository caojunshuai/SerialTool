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
use crate::model::{Connection, Counters, Profile, Settings};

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
    pub lines: Vec<LogLine>,
    /// 原始解码文本（供终端视图逐字节还原 ANSI 流）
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
    Local::now().format("%H:%M:%S%.3f").to_string()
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
    raw: BufWriter<File>,
    text: BufWriter<File>,
    pub dir: String,
}

impl SessionLogger {
    pub fn create(root: &Path, profile: &str, port: &str, baud: u32) -> std::io::Result<Self> {
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let safe: String = profile
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let stem = if safe.trim_matches('_').is_empty() {
            "session"
        } else {
            safe.as_str()
        };
        let dir = root.join(format!("{stem}_{stamp}"));
        std::fs::create_dir_all(&dir)?;
        let raw = BufWriter::new(File::create(dir.join("raw-rx.bin"))?);
        let mut text = BufWriter::new(File::create(dir.join("session.log"))?);
        writeln!(text, "=== SerialTool session ===")?;
        writeln!(text, "profile: {profile}")?;
        writeln!(text, "port   : {port} @ {baud}")?;
        writeln!(text, "started: {}", Local::now().format("%Y-%m-%d %H:%M:%S"))?;
        writeln!(text, "==========================")?;
        Ok(Self {
            raw,
            text,
            dir: dir.to_string_lossy().to_string(),
        })
    }

    pub fn write_raw(&mut self, bytes: &[u8]) {
        let _ = self.raw.write_all(bytes);
    }

    pub fn write_line(&mut self, ts: &str, dir: &str, text: &str) {
        let _ = writeln!(self.text, "[{ts}] {dir} {text}");
    }

    pub fn flush(&mut self) {
        let _ = self.raw.flush();
        let _ = self.text.flush();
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
    settings: &Settings,
    sessions_dir: &Path,
) -> Result<Connection, String> {
    let counters = Arc::new(Counters::new());
    let stop = Arc::new(AtomicBool::new(false));

    let (session, session_dir) = if settings.save_session {
        match SessionLogger::create(
            sessions_dir,
            &profile.name,
            &profile.port_name,
            profile.baud_rate,
        ) {
            Ok(logger) => {
                let dir = Some(logger.dir.clone());
                (Arc::new(Mutex::new(Some(logger))), dir)
            }
            Err(err) => {
                eprintln!("创建会话日志失败: {err}");
                (Arc::new(Mutex::new(None)), None)
            }
        }
    } else {
        (Arc::new(Mutex::new(None)), None)
    };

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
            session_id,
            profile_name: profile.name.clone(),
            port_name: profile.port_name.clone(),
            baud_rate: profile.baud_rate,
            writer: WriterHandle::Demo(writer),
            stop,
            counters,
            session,
            session_dir,
        });
    }

    let port = serialport::new(&profile.port_name, profile.baud_rate)
        .data_bits(data_bits(profile.data_bits))
        .stop_bits(stop_bits(&profile.stop_bits))
        .parity(parity(&profile.parity))
        .flow_control(flow_control(&profile.flow_control))
        .timeout(Duration::from_millis(50))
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
        session_id,
        profile_name: profile.name.clone(),
        port_name: profile.port_name.clone(),
        baud_rate: profile.baud_rate,
        writer: WriterHandle::Serial(writer),
        stop,
        counters,
        session,
        session_dir,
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
            let mut pending: Vec<LogLine> = Vec::new();
            let mut terminal_text = String::new();
            let mut last_emit = Instant::now();
            let mut buf = [0u8; 16 * 1024];

            let flush = |pending: &mut Vec<LogLine>, terminal_text: &mut String| {
                if pending.is_empty() && terminal_text.is_empty() {
                    return;
                }
                let payload = ChunkPayload {
                    session_id,
                    lines: std::mem::take(pending),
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
                    Ok(0) => std::thread::sleep(Duration::from_millis(15)),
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
                            terminal_text.push_str(&text);
                            let mut raw_lines = Vec::with_capacity(4);
                            splitter.push(&text, &mut raw_lines);
                            for raw in raw_lines {
                                let clean = strip_ansi(&raw);
                                let ts = now_ts();
                                if let Ok(mut slot) = session.lock() {
                                    if let Some(logger) = slot.as_mut() {
                                        logger.write_line(&ts, "RX", &clean);
                                    }
                                }
                                pending.push(LogLine {
                                    ts,
                                    dir: "rx".into(),
                                    text: clean,
                                });
                            }
                        }
                    }
                    Err(ref err) if err.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(err) => {
                        if !stop.load(Ordering::Relaxed) {
                            flush(&mut pending, &mut terminal_text);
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

                if last_emit.elapsed() >= Duration::from_millis(40) {
                    flush(&mut pending, &mut terminal_text);
                    if let Ok(mut slot) = session.lock() {
                        if let Some(logger) = slot.as_mut() {
                            logger.flush();
                        }
                    }
                    last_emit = Instant::now();
                }
            }

            // 收尾：把解码残余、未换行的尾巴都吐出来
            let mut rest = decoder.flush();
            rest.push_str(&splitter.flush());
            for raw in rest.split('\n') {
                let clean = strip_ansi(raw.trim_end_matches('\r'));
                if clean.is_empty() {
                    continue;
                }
                let ts = now_ts();
                if let Ok(mut slot) = session.lock() {
                    if let Some(logger) = slot.as_mut() {
                        logger.write_line(&ts, "RX", &clean);
                    }
                }
                pending.push(LogLine {
                    ts,
                    dir: "rx".into(),
                    text: clean,
                });
            }
            if let Ok(mut slot) = session.lock() {
                if let Some(logger) = slot.as_mut() {
                    logger.write_line(&now_ts(), "SYS", "--- 连接关闭 ---");
                    logger.flush();
                }
            }
            flush(&mut pending, &mut terminal_text);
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
