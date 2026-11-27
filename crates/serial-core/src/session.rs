use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serialport::{DataBits, FlowControl, Parity, SerialPort, StopBits};

use crate::demo::{self, DemoReader, DemoWriter, DEMO_PORT};
use crate::model::{Counters, Profile};
use crate::record::{RecordingInfo, SessionLogger};
use crate::text::{format_ts, now_ms, parse_hex, strip_ansi, ByteDecoder, LineSplitter};

/// 终端文本合批窗口。从这批数据的第一个字节开始计时（不是从上次推送之后），
/// 这样一次读到的回显和紧随其后的输出能落进同一个事件。
const BATCH_MS: u64 = 8;
/// 数据正好停在行尾时多等一会儿，让回车回显和随后的输出一起送达。
const BATCH_LINE_MS: u64 = 30;
const READ_TIMEOUT_MS: u64 = 8;
const READ_BUF_BYTES: usize = 16 * 1024;
const LOG_FLUSH_MS: u64 = 8;
const IDLE_SLEEP_MS: u64 = 5;

/// 有新数据时通知界面重绘
pub type SessionWaker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug)]
pub enum SessionEvent {
    /// 合批后的原始解码文本，交给终端
    Data { text: String },
    /// 接收线程结束；error 为 true 时 message 是断开原因
    Closed { message: Option<String>, error: bool },
}

enum ReaderHandle {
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

enum WriterHandle {
    Serial(Box<dyn SerialPort>),
    Demo(DemoWriter),
}

impl WriterHandle {
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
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

    fn set_dtr(&mut self, value: bool) -> Result<(), String> {
        match self {
            WriterHandle::Serial(port) => port
                .write_data_terminal_ready(value)
                .map_err(|e| format!("设置 DTR 失败: {e}")),
            WriterHandle::Demo(_) => Ok(()),
        }
    }

    fn set_rts(&mut self, value: bool) -> Result<(), String> {
        match self {
            WriterHandle::Serial(port) => port
                .write_request_to_send(value)
                .map_err(|e| format!("设置 RTS 失败: {e}")),
            WriterHandle::Demo(_) => Ok(()),
        }
    }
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

/// 一个打开的串口会话：接收线程、写句柄、计数器与日志句柄。
pub struct Session {
    pub session_id: u64,
    pub profile: Profile,
    pub counters: Arc<Counters>,
    writer: WriterHandle,
    stop: Arc<AtomicBool>,
    record: Arc<Mutex<Option<SessionLogger>>>,
    events: mpsc::Receiver<SessionEvent>,
    handle: Option<JoinHandle<()>>,
}

impl Session {
    pub fn open(session_id: u64, profile: &Profile) -> Result<Self, String> {
        Self::open_with_waker(session_id, profile, None)
    }

    pub fn open_with_waker(
        session_id: u64,
        profile: &Profile,
        waker: Option<SessionWaker>,
    ) -> Result<Self, String> {
        let counters = Arc::new(Counters::new());
        let stop = Arc::new(AtomicBool::new(false));
        let record: Arc<Mutex<Option<SessionLogger>>> = Arc::new(Mutex::new(None));

        let (reader, writer) = if profile.port_name == DEMO_PORT {
            let (reader, writer) = demo::create();
            (ReaderHandle::Demo(reader), WriterHandle::Demo(writer))
        } else {
            let port = serialport::new(&profile.port_name, profile.baud_rate)
                .data_bits(data_bits(profile.data_bits))
                .stop_bits(stop_bits(&profile.stop_bits))
                .parity(parity(&profile.parity))
                .flow_control(flow_control(&profile.flow_control))
                .timeout(Duration::from_millis(READ_TIMEOUT_MS))
                .open()
                .map_err(|err| format!("无法打开 {}: {err}", profile.port_name))?;

            let mut writer = port
                .try_clone()
                .map_err(|err| format!("初始化串口写句柄失败: {err}"))?;
            // 显式设置初始电平，避免打开瞬间设备复位
            let _ = writer.write_data_terminal_ready(profile.dtr);
            let _ = writer.write_request_to_send(profile.rts);
            (ReaderHandle::Serial(port), WriterHandle::Serial(writer))
        };

        let (event_tx, event_rx) = mpsc::channel();
        let handle = spawn_reader(
            session_id,
            reader,
            profile.encoding.clone(),
            event_tx,
            stop.clone(),
            counters.clone(),
            record.clone(),
            waker,
        )?;

        Ok(Self {
            session_id,
            profile: profile.clone(),
            counters,
            writer,
            stop,
            record,
            events: event_rx,
            handle: Some(handle),
        })
    }

    pub fn events(&self) -> &mpsc::Receiver<SessionEvent> {
        &self.events
    }

    pub fn try_recv(&self) -> Option<SessionEvent> {
        self.events.try_recv().ok()
    }

    pub fn drain(&self) -> Vec<SessionEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            out.push(event);
        }
        out
    }

    pub fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.writer.write_bytes(bytes)?;
        self.counters
            .tx
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    pub fn send_text(&mut self, text: &str) -> Result<usize, String> {
        self.send_bytes(text.as_bytes())?;
        Ok(text.len())
    }

    pub fn send_hex(&mut self, hex: &str) -> Result<usize, String> {
        let bytes = parse_hex(hex)?;
        self.send_bytes(&bytes)?;
        Ok(bytes.len())
    }

    pub fn set_dtr(&mut self, value: bool) -> Result<(), String> {
        self.writer.set_dtr(value)
    }

    pub fn set_rts(&mut self, value: bool) -> Result<(), String> {
        self.writer.set_rts(value)
    }

    /// 开始保存日志；已保存时直接返回当前文件信息。
    pub fn start_recording(
        &mut self,
        root: &Path,
        mode: &str,
        timestamps: bool,
    ) -> Result<RecordingInfo, String> {
        let mut slot = self
            .record
            .lock()
            .map_err(|_| "日志句柄不可用".to_string())?;
        if let Some(logger) = slot.as_ref() {
            return Ok(logger.info());
        }
        let logger = SessionLogger::create(root, &self.profile.port_name, mode, timestamps)
            .map_err(|err| format!("创建日志失败: {err}"))?;
        let info = logger.info();
        *slot = Some(logger);
        Ok(info)
    }

    pub fn stop_recording(&mut self) -> Option<RecordingInfo> {
        let mut slot = self.record.lock().ok()?;
        let mut logger = slot.take()?;
        logger.flush();
        Some(logger.info())
    }

    pub fn is_recording(&self) -> bool {
        self.record
            .lock()
            .map(|slot| slot.is_some())
            .unwrap_or(false)
    }

    /// 当前日志文件信息；未保存日志时为 None
    pub fn recording_info(&self) -> Option<RecordingInfo> {
        self.record
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|logger| logger.info()))
    }

    /// 停止接收线程，冲刷并关闭日志文件。
    pub fn disconnect(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = self.record.lock() {
            if let Some(mut logger) = slot.take() {
                logger.flush();
            }
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn spawn_reader(
    session_id: u64,
    mut reader: ReaderHandle,
    encoding: String,
    events: mpsc::Sender<SessionEvent>,
    stop: Arc<AtomicBool>,
    counters: Arc<Counters>,
    record: Arc<Mutex<Option<SessionLogger>>>,
    waker: Option<SessionWaker>,
) -> Result<JoinHandle<()>, String> {
    thread::Builder::new()
        .name(format!("serial-rx-{session_id}"))
        .spawn(move || {
            let mut decoder = ByteDecoder::new(&encoding);
            let mut splitter = LineSplitter::default();
            let mut terminal_text = String::new();
            let mut pending_since: Option<Instant> = None;
            let mut last_flush = Instant::now();
            let mut buf = vec![0u8; READ_BUF_BYTES];
            let mut failure: Option<String> = None;

            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match reader.read(&mut buf) {
                    Ok(0) => {
                        thread::sleep(Duration::from_millis(IDLE_SLEEP_MS));
                    }
                    Ok(n) => {
                        let bytes = &buf[..n];
                        counters.rx.fetch_add(n as u64, Ordering::Relaxed);
                        if let Ok(mut slot) = record.lock() {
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
                            // 切行只为保存日志服务，终端拿完整原始文本
                            let mut raw_lines = Vec::with_capacity(4);
                            splitter.push(&text, &mut raw_lines);
                            record_lines(&record, raw_lines);
                        }
                    }
                    Err(ref err) if err.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(err) => {
                        failure = Some(format!("连接中断: {err}"));
                        break;
                    }
                }

                if let Some(since) = pending_since {
                    let hold = if terminal_text.ends_with('\n')
                        || terminal_text.ends_with('\r')
                    {
                        Duration::from_millis(BATCH_LINE_MS)
                    } else {
                        Duration::from_millis(BATCH_MS)
                    };
                    if since.elapsed() >= hold {
                        let text = std::mem::take(&mut terminal_text);
                        if events.send(SessionEvent::Data { text }).is_ok() {
                            if let Some(wake) = &waker {
                                wake();
                            }
                        }
                        pending_since = None;
                    }
                }

                if last_flush.elapsed() >= Duration::from_millis(LOG_FLUSH_MS) {
                    if let Ok(mut slot) = record.lock() {
                        if let Some(logger) = slot.as_mut() {
                            logger.flush();
                        }
                    }
                    last_flush = Instant::now();
                }
            }

            // 收尾：解码残余、未换行的尾巴都吐给终端和日志
            let mut rest = decoder.flush();
            rest.push_str(&splitter.flush());
            if !rest.is_empty() {
                terminal_text.push_str(&rest);
                let raw_lines: Vec<String> =
                    rest.split('\n').map(|line| line.to_string()).collect();
                record_lines(&record, raw_lines);
            }
            // 读线程结束（拔线/断开）：收尾并关闭日志文件
            if let Ok(mut slot) = record.lock() {
                if let Some(mut logger) = slot.take() {
                    logger.flush();
                }
            }
            if !terminal_text.is_empty() {
                let text = std::mem::take(&mut terminal_text);
                if events.send(SessionEvent::Data { text }).is_ok() {
                    if let Some(wake) = &waker {
                        wake();
                    }
                }
            }
            let stopped = stop.load(Ordering::Relaxed);
            let event = match failure {
                Some(message) if !stopped => SessionEvent::Closed {
                    message: Some(message),
                    error: true,
                },
                _ => SessionEvent::Closed {
                    message: None,
                    error: false,
                },
            };
            if events.send(event).is_ok() {
                if let Some(wake) = &waker {
                    wake();
                }
            }
        })
        .map_err(|err| format!("启动接收线程失败: {err}"))
}

/// 清洗并写入日志文件
fn record_lines(record: &Arc<Mutex<Option<SessionLogger>>>, raw_lines: Vec<String>) {
    for raw in raw_lines {
        let clean = strip_ansi(raw.trim_end_matches('\r'));
        if clean.trim().is_empty() {
            continue;
        }
        let ts_ms = now_ms();
        if let Ok(mut slot) = record.lock() {
            if let Some(logger) = slot.as_mut() {
                logger.write_line(&format_ts(ts_ms), &clean);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn demo_profile() -> Profile {
        Profile {
            port_name: DEMO_PORT.into(),
            ..Profile::default()
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "serial-core-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn collect_data(
        session: &Session,
        timeout: Duration,
        predicate: impl Fn(&str) -> bool,
    ) -> Option<String> {
        let deadline = Instant::now() + timeout;
        let mut seen = String::new();
        while Instant::now() < deadline {
            match session.try_recv() {
                Some(SessionEvent::Data { text }) => {
                    seen.push_str(&text);
                    if predicate(&seen) {
                        return Some(seen);
                    }
                }
                Some(SessionEvent::Closed { .. }) => {
                    break;
                }
                None => {
                    thread::sleep(Duration::from_millis(3));
                }
            }
        }
        None
    }

    #[test]
    fn demo_session_emits_banner() {
        let session = Session::open(1, &demo_profile()).unwrap();
        let banner = collect_data(&session, Duration::from_secs(2), |text| {
            text.contains("root@demo:~#")
        })
        .expect("未收到演示设备横幅");
        assert!(banner.contains("SerialTool demo device"));
    }

    #[test]
    fn demo_session_echoes_command() {
        let mut session = Session::open(2, &demo_profile()).unwrap();
        collect_data(&session, Duration::from_secs(2), |text| {
            text.contains("root@demo:~#")
        });
        session.send_text("help\r").unwrap();
        let output = collect_data(&session, Duration::from_secs(2), |text| {
            text.contains("help | uname -a")
        })
        .expect("未收到 help 输出");
        assert!(output.contains("help"));
    }

    #[test]
    fn waker_fires_on_incoming_data() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let tick = calls.clone();
        let waker: SessionWaker = Arc::new(move || {
            tick.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        let _session =
            Session::open_with_waker(6, &demo_profile(), Some(waker)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while calls.load(std::sync::atomic::Ordering::Relaxed) == 0
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            calls.load(std::sync::atomic::Ordering::Relaxed) > 0,
            "接收数据后未唤醒界面"
        );
    }

    #[test]
    fn demo_session_closes_on_disconnect() {
        let mut session = Session::open(4, &demo_profile()).unwrap();
        session.disconnect();
        let closed = session.drain().into_iter().any(|event| {
            matches!(
                event,
                SessionEvent::Closed {
                    error: false,
                    ..
                }
            )
        });
        assert!(closed, "未收到关闭事件");
    }

    #[test]
    fn recording_streams_demo_output_to_text_log() {
        let mut session = Session::open(5, &demo_profile()).unwrap();
        let root = temp_dir("session-record");
        let info = session.start_recording(&root, "text", true).unwrap();
        assert!(session.is_recording());
        session.send_text("help\r").unwrap();

        let text_path = PathBuf::from(info.text_path.clone().unwrap());
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut content = String::new();
        while Instant::now() < deadline {
            content = std::fs::read_to_string(&text_path).unwrap_or_default();
            if content.contains("help | uname -a") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(content.contains("help | uname -a"), "日志内容: {content:?}");

        let stopped = session.stop_recording().expect("停止保存日志失败");
        assert_eq!(stopped.text_path, info.text_path);
        assert!(!session.is_recording());
    }
}
