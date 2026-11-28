use std::path::Path;

use serial_core::{RecordingInfo, Session, SessionEvent};
use shell_core::{Event as ShellEvent, LocalShell, SshSession};

/// 会话后端；三种类型对界面暴露同一组操作。
pub(crate) enum SessionBackend {
    Serial(Box<Session>),
    Pty(LocalShell),
    Ssh(SshSession),
}

pub(crate) enum BackendEvent {
    Data(String),
    Closed { message: Option<String>, error: bool },
    Ask(shell_core::Ask),
}

impl SessionBackend {
    pub(crate) fn try_recv(&self) -> Option<BackendEvent> {
        match self {
            Self::Serial(session) => session.try_recv().map(serial_event),
            Self::Pty(session) => session.try_recv().map(shell_event),
            Self::Ssh(session) => session.try_recv().map(shell_event),
        }
    }

    pub(crate) fn drain(&self) -> Vec<BackendEvent> {
        match self {
            Self::Serial(session) => {
                session.drain().into_iter().map(serial_event).collect()
            }
            Self::Pty(session) => {
                session.drain().into_iter().map(shell_event).collect()
            }
            Self::Ssh(session) => {
                session.drain().into_iter().map(shell_event).collect()
            }
        }
    }

    pub(crate) fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::Serial(session) => session.send_bytes(bytes),
            Self::Pty(session) => session.send_bytes(bytes),
            Self::Ssh(session) => session.send_bytes(bytes),
        }
    }

    pub(crate) fn send_text(&mut self, text: &str) -> Result<usize, String> {
        match self {
            Self::Serial(session) => session.send_text(text),
            Self::Pty(session) => session.send_text(text),
            Self::Ssh(session) => session.send_text(text),
        }
    }

    pub(crate) fn send_hex(&mut self, hex: &str) -> Result<usize, String> {
        match self {
            Self::Serial(session) => session.send_hex(hex),
            Self::Pty(session) => session.send_hex(hex),
            Self::Ssh(session) => session.send_hex(hex),
        }
    }

    pub(crate) fn resize(&mut self, columns: u16, lines: u16) {
        match self {
            Self::Serial(_) => {}
            Self::Pty(session) => session.resize(columns, lines),
            Self::Ssh(session) => session.resize(columns, lines),
        }
    }

    pub(crate) fn start_recording(
        &mut self,
        root: &Path,
        mode: &str,
        timestamps: bool,
    ) -> Result<RecordingInfo, String> {
        match self {
            Self::Serial(session) => session.start_recording(root, mode, timestamps),
            Self::Pty(session) => session.start_recording(root, mode, timestamps),
            Self::Ssh(session) => session.start_recording(root, mode, timestamps),
        }
    }

    pub(crate) fn stop_recording(&mut self) -> Option<RecordingInfo> {
        match self {
            Self::Serial(session) => session.stop_recording(),
            Self::Pty(session) => session.stop_recording(),
            Self::Ssh(session) => session.stop_recording(),
        }
    }

    pub(crate) fn is_recording(&self) -> bool {
        match self {
            Self::Serial(session) => session.is_recording(),
            Self::Pty(session) => session.is_recording(),
            Self::Ssh(session) => session.is_recording(),
        }
    }

    pub(crate) fn recording_info(&self) -> Option<RecordingInfo> {
        match self {
            Self::Serial(session) => session.recording_info(),
            Self::Pty(session) => session.recording_info(),
            Self::Ssh(session) => session.recording_info(),
        }
    }

    pub(crate) fn counters(&self) -> (u64, u64) {
        match self {
            Self::Serial(session) => {
                (session.counters.rx(), session.counters.tx())
            }
            Self::Pty(session) => session.counters(),
            Self::Ssh(session) => session.counters(),
        }
    }

    pub(crate) fn disconnect(&mut self) {
        match self {
            Self::Serial(session) => session.disconnect(),
            Self::Pty(session) => session.disconnect(),
            Self::Ssh(session) => session.disconnect(),
        }
    }
}

fn serial_event(event: SessionEvent) -> BackendEvent {
    match event {
        SessionEvent::Data { text } => BackendEvent::Data(text),
        SessionEvent::Closed { message, error } => {
            BackendEvent::Closed { message, error }
        }
    }
}

fn shell_event(event: ShellEvent) -> BackendEvent {
    match event {
        ShellEvent::Data { text } => BackendEvent::Data(text),
        ShellEvent::Closed { message, error } => {
            BackendEvent::Closed { message, error }
        }
        ShellEvent::Ask(ask) => BackendEvent::Ask(ask),
    }
}

