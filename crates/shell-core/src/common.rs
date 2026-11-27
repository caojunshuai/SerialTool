use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serial_core::record::{RecordingInfo, SessionLogger};
use serial_core::{
    format_ts, now_ms, strip_ansi, Counters, LineSplitter, SessionWaker,
};

/// 后端发给界面的事件。
pub enum Event {
    Data { text: String },
    Closed { message: Option<String>, error: bool },
    /// 仅 SSH 使用：认证或主机密钥需要用户确认
    Ask(Ask),
}

/// 需要界面弹窗确认的 SSH 交互；回复通过通道送回 SSH 线程。
pub enum Ask {
    HostKey {
        host: String,
        fingerprint: String,
        /// true 表示 known_hosts 已有记录但指纹变化
        changed: bool,
        reply: mpsc::Sender<bool>,
    },
    Passphrase {
        path: String,
        reply: mpsc::Sender<String>,
    },
    Password {
        user: String,
        host: String,
        reply: mpsc::Sender<String>,
    },
}

pub type RecordSlot = Arc<Mutex<Option<SessionLogger>>>;

/// 两种后端共用的会话状态；日志句柄由读线程写入，界面只负责启停。
pub struct SharedSession {
    target: String,
    pub counters: Arc<Counters>,
    events: mpsc::Receiver<Event>,
    record: RecordSlot,
    stop: Arc<AtomicBool>,
}

/// 读线程持有的事件发送端，发送后唤醒界面重绘。
#[derive(Clone)]
pub struct EventSender {
    tx: mpsc::Sender<Event>,
    waker: Option<SessionWaker>,
}

impl EventSender {
    pub fn send(&self, event: Event) -> bool {
        if self.tx.send(event).is_err() {
            return false;
        }
        if let Some(wake) = &self.waker {
            wake();
        }
        true
    }

    pub fn data(&self, text: impl Into<String>) {
        let text = text.into();
        if !text.is_empty() {
            self.send(Event::Data { text });
        }
    }

    pub fn closed(&self, message: Option<String>, error: bool) {
        self.send(Event::Closed { message, error });
    }

    pub fn ask(&self, ask: Ask) {
        self.send(Event::Ask(ask));
    }
}

impl SharedSession {
    pub fn new(target: impl Into<String>, waker: Option<SessionWaker>) -> (Self, EventSender) {
        let (tx, rx) = mpsc::channel();
        let session = Self {
            target: target.into(),
            counters: Arc::new(Counters::new()),
            events: rx,
            record: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
        };
        (session, EventSender { tx, waker })
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub fn drain(&self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            out.push(event);
        }
        out
    }

    pub fn record_slot(&self) -> RecordSlot {
        self.record.clone()
    }

    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// 开始保存日志；已保存时直接返回当前文件信息。
    pub fn start_recording(
        &self,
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
        let logger = SessionLogger::create(root, &self.target, mode, timestamps)
            .map_err(|err| format!("创建日志失败: {err}"))?;
        let info = logger.info();
        *slot = Some(logger);
        Ok(info)
    }

    pub fn stop_recording(&self) -> Option<RecordingInfo> {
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

    pub fn recording_info(&self) -> Option<RecordingInfo> {
        self.record
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|logger| logger.info()))
    }
}

/// 后端原始字节写入 raw 日志。
pub fn record_raw(slot: &RecordSlot, bytes: &[u8]) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(logger) = guard.as_mut() {
            logger.write_raw(bytes);
        }
    }
}

/// 切好的行清洗后写入 text 日志。
pub fn record_lines(slot: &RecordSlot, lines: Vec<String>) {
    for raw in lines {
        let clean = strip_ansi(raw.trim_end_matches('\r'));
        if clean.trim().is_empty() {
            continue;
        }
        if let Ok(mut guard) = slot.lock() {
            if let Some(logger) = guard.as_mut() {
                logger.write_line(&format_ts(now_ms()), &clean);
            }
        }
    }
}

/// 推送文本并写出完整的行。
pub fn record_text(slot: &RecordSlot, splitter: &mut LineSplitter, text: &str) {
    let mut lines = Vec::new();
    splitter.push(text, &mut lines);
    record_lines(slot, lines);
}

pub fn flush_record(slot: &RecordSlot) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(logger) = guard.as_mut() {
            logger.flush();
        }
    }
}

/// 冲刷并关闭日志文件。
pub fn close_record(slot: &RecordSlot) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(mut logger) = guard.take() {
            logger.flush();
        }
    }
}

/// 等待读线程结束；超时后放弃等待，避免关闭标签时卡住界面。
pub fn join_with_timeout(handle: JoinHandle<()>, timeout: Duration) {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("join-wait".into())
        .spawn(move || {
            let _ = handle.join();
            let _ = tx.send(());
        });
    if spawned.is_ok() {
        let _ = rx.recv_timeout(timeout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_core::LineSplitter;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "shell-core-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn recording_writes_raw_and_text() {
        let (session, _sender) = SharedSession::new("demo", None);
        let root = temp_dir("common-record");
        let info = session.start_recording(&root, "both", true).unwrap();
        assert!(session.is_recording());

        let logger = session.record_slot();
        record_raw(&logger, &[0x01, 0x03]);
        let mut splitter = LineSplitter::default();
        let mut lines = Vec::new();
        splitter.push("\x1b[31mhello\x1b[0m\n", &mut lines);
        record_lines(&logger, lines);
        let stopped = session.stop_recording().expect("stop_recording");
        assert_eq!(stopped.text_path, info.text_path);
        assert!(!session.is_recording());

        let raw = std::fs::read(info.raw_path.unwrap()).unwrap();
        assert_eq!(raw, vec![0x01, 0x03]);
        let text = std::fs::read_to_string(info.text_path.unwrap()).unwrap();
        assert!(text.contains("hello"), "日志内容: {text:?}");
        assert!(!text.contains('\x1b'), "日志里残留 ANSI: {text:?}");
    }

    #[test]
    fn drain_returns_events_in_order() {
        let (session, sender) = SharedSession::new("demo", None);
        sender.data("one");
        sender.data("two");
        sender.closed(None, false);
        let events = session.drain();
        assert_eq!(events.len(), 3);
        assert!(matches!(&events[0], Event::Data { text } if text == "one"));
        assert!(matches!(
            &events[2],
            Event::Closed {
                message: None,
                error: false
            }
        ));
    }

    #[test]
    fn stop_flag_is_shared() {
        let (session, _sender) = SharedSession::new("demo", None);
        assert!(!session.stopped());
        session.request_stop();
        assert!(session.stopped());
        assert!(session.stop_flag().load(Ordering::Relaxed));
    }

    #[test]
    fn counters_start_at_zero() {
        let (session, _sender) = SharedSession::new("demo", None);
        assert_eq!(session.counters.rx(), 0);
        assert_eq!(session.counters.tx(), 0);
    }
}
