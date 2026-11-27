use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use portable_pty::{
    native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize,
};
use serial_core::{
    parse_hex, ByteDecoder, Counters, LineSplitter, Profile, SessionWaker,
};

use crate::common::{
    close_record, flush_record, join_with_timeout, record_raw, record_text, Event,
    RecordSlot, SharedSession,
};

const READ_BUF_BYTES: usize = 16 * 1024;
const DEFAULT_COLUMNS: u16 = 80;
const DEFAULT_LINES: u16 = 24;
/// 子进程退出后留给读线程排空 ConPTY 输出的时间。
const EXIT_GRACE_MS: u64 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellProgram {
    Pwsh,
    PowerShell,
    Wsl,
}

impl ShellProgram {
    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "powershell" => Self::PowerShell,
            "wsl" => Self::Wsl,
            _ => Self::Pwsh,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pwsh => "PowerShell 7",
            Self::PowerShell => "Windows PowerShell",
            Self::Wsl => "WSL",
        }
    }

    pub fn target(self, distro: &str) -> String {
        match self {
            Self::Pwsh => "pwsh".into(),
            Self::PowerShell => "powershell".into(),
            Self::Wsl => {
                let distro = distro.trim();
                if distro.is_empty() {
                    "wsl".into()
                } else {
                    format!("wsl:{distro}")
                }
            }
        }
    }
}

pub fn build_command(program: ShellProgram, distro: &str) -> CommandBuilder {
    match program {
        ShellProgram::Pwsh => {
            let mut cmd = CommandBuilder::new("pwsh.exe");
            cmd.arg("-NoLogo");
            cmd
        }
        ShellProgram::PowerShell => {
            let mut cmd = CommandBuilder::new("powershell.exe");
            cmd.arg("-NoLogo");
            cmd
        }
        ShellProgram::Wsl => {
            let mut cmd = CommandBuilder::new("wsl.exe");
            let distro = distro.trim();
            if !distro.is_empty() {
                cmd.args(["-d", distro, "--cd", "~"]);
            }
            cmd
        }
    }
}

/// WSL 发行版列表输出为 UTF-16LE；按行切分并过滤 BOM 与空行。
pub fn parse_wsl_list(bytes: &[u8]) -> Vec<String> {
    let text = if looks_utf16le(bytes) {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    text.split(['\r', '\n'])
        .map(|line| {
            line.trim()
                .trim_start_matches('\u{feff}')
                .trim_matches('\0')
                .trim()
        })
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn looks_utf16le(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xFE])
        || (bytes.len() >= 2 && bytes[1] == 0 && bytes[0] != 0)
}

pub fn wsl_distros() -> Result<Vec<String>, String> {
    let output = hidden_command("wsl.exe")
        .args(["-l", "-q"])
        .output()
        .map_err(|err| format!("无法运行 wsl.exe: {err}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if message.is_empty() {
            "wsl.exe 返回错误".into()
        } else {
            message
        });
    }
    Ok(parse_wsl_list(&output.stdout))
}

type PtyWriter = Arc<Mutex<Box<dyn Write + Send>>>;

pub struct LocalShell {
    shared: SharedSession,
    master: Option<Box<dyn MasterPty + Send>>,
    writer: Option<PtyWriter>,
    killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    #[cfg(windows)]
    job: Option<JobObject>,
    reader: Option<JoinHandle<()>>,
}

impl LocalShell {
    pub fn open(
        session_id: u64,
        profile: &Profile,
        waker: Option<SessionWaker>,
    ) -> Result<Self, String> {
        let options = profile.shell.clone().unwrap_or_default();
        let program = ShellProgram::parse(&options.program);
        if program == ShellProgram::Wsl {
            let distro = options.distro.trim();
            if !distro.is_empty() {
                let distros = wsl_distros()
                    .map_err(|err| format!("无法启动 WSL: {err}"))?;
                if !distros.iter().any(|item| item == distro) {
                    return Err(format!("未找到 WSL 发行版: {distro}"));
                }
            }
        }
        let mut cmd = build_command(program, &options.distro);
        if program == ShellProgram::Pwsh {
            if let Some(path) = pwsh_path() {
                cmd.get_argv_mut()[0] = path.into_os_string();
            }
        }
        let target = program.target(&options.distro);
        Self::open_command(session_id, cmd, &target, waker)
            .map_err(|err| format!("无法启动 {}: {err}", program.label()))
    }

    pub fn open_command(
        session_id: u64,
        mut cmd: CommandBuilder,
        target: &str,
        waker: Option<SessionWaker>,
    ) -> Result<Self, String> {
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: DEFAULT_LINES,
                cols: DEFAULT_COLUMNS,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| format!("创建伪终端失败: {err}"))?;
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|err| format!("启动进程失败: {err}"))?;
        drop(pair.slave);

        let pid = child.process_id();
        let killer = child.clone_killer();
        #[cfg(windows)]
        let job = pid.and_then(|pid| {
            let job = JobObject::create()?;
            job.assign(pid);
            Some(job)
        });

        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| format!("读取伪终端失败: {err}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| format!("写入伪终端失败: {err}"))?;

        let writer: PtyWriter = Arc::new(Mutex::new(writer));
        let (shared, sender) = SharedSession::new(target, waker);
        let record = shared.record_slot();
        let stop = shared.stop_flag();
        let counters = shared.counters.clone();
        let reply_writer = writer.clone();

        // ConPTY 的子进程退出后输出管道不会立刻 EOF，需要单独等待进程。
        let exit_sender = sender.clone();
        let mut waiter = child;
        let _ = thread::Builder::new()
            .name(format!("pty-wait-{session_id}"))
            .spawn(move || {
                let _ = waiter.wait();
                thread::sleep(Duration::from_millis(EXIT_GRACE_MS));
                exit_sender.closed(None, false);
            });
        let handle = thread::Builder::new()
            .name(format!("pty-rx-{session_id}"))
            .spawn(move || {
                read_loop(reader, record, stop, counters, sender, reply_writer);
            })
            .map_err(|err| format!("启动读取线程失败: {err}"))?;

        Ok(Self {
            shared,
            master: Some(pair.master),
            writer: Some(writer),
            killer: Some(killer),
            #[cfg(windows)]
            job,
            reader: Some(handle),
        })
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.shared.try_recv()
    }

    pub fn drain(&self) -> Vec<Event> {
        self.shared.drain()
    }

    pub fn counters(&self) -> (u64, u64) {
        (self.shared.counters.rx(), self.shared.counters.tx())
    }

    pub fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let writer = self.writer.as_ref().ok_or("会话已关闭")?;
        let mut guard = writer.lock().map_err(|_| "写入句柄不可用")?;
        guard
            .write_all(bytes)
            .and_then(|_| guard.flush())
            .map_err(|err| format!("写入本地终端失败: {err}"))?;
        self.shared
            .counters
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

    pub fn resize(&mut self, columns: u16, lines: u16) {
        if let Some(master) = self.master.as_ref() {
            let _ = master.resize(PtySize {
                rows: lines.max(1),
                cols: columns.max(1),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    pub fn start_recording(
        &mut self,
        root: &std::path::Path,
        mode: &str,
        timestamps: bool,
    ) -> Result<serial_core::RecordingInfo, String> {
        self.shared.start_recording(root, mode, timestamps)
    }

    pub fn stop_recording(&mut self) -> Option<serial_core::RecordingInfo> {
        self.shared.stop_recording()
    }

    pub fn is_recording(&self) -> bool {
        self.shared.is_recording()
    }

    pub fn recording_info(&self) -> Option<serial_core::RecordingInfo> {
        self.shared.recording_info()
    }

    pub fn disconnect(&mut self) {
        self.shared.request_stop();
        self.writer.take();
        #[cfg(windows)]
        self.job.take();
        if let Some(mut killer) = self.killer.take() {
            let _ = killer.kill();
        }
        self.master.take();
        if let Some(handle) = self.reader.take() {
            join_with_timeout(handle, Duration::from_secs(2));
        }
        close_record(&self.shared.record_slot());
    }
}

impl Drop for LocalShell {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn read_loop(
    mut reader: Box<dyn Read + Send>,
    record: RecordSlot,
    stop: Arc<std::sync::atomic::AtomicBool>,
    counters: Arc<Counters>,
    sender: crate::common::EventSender,
    writer: PtyWriter,
) {
    let mut decoder = ByteDecoder::new("utf8");
    let mut splitter = LineSplitter::default();
    let mut dsr_tail = Vec::new();
    let mut buf = vec![0u8; READ_BUF_BYTES];
    let mut failure: Option<String> = None;

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                counters.rx.fetch_add(n as u64, Ordering::Relaxed);
                record_raw(&record, &buf[..n]);
                answer_dsr(&mut dsr_tail, &buf[..n], &writer);
                let text = decoder.push(&buf[..n]);
                if !text.is_empty() {
                    record_text(&record, &mut splitter, &text);
                    sender.data(text);
                }
                flush_record(&record);
            }
            Err(ref err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(ref err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::UnexpectedEof
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionAborted
                ) =>
            {
                break;
            }
            Err(err) => {
                failure = Some(format!("读取本地终端失败: {err}"));
                break;
            }
        }
    }

    let rest = decoder.flush();
    if !rest.is_empty() {
        record_text(&record, &mut splitter, &rest);
        sender.data(rest);
    }
    close_record(&record);
    let stopped = stop.load(Ordering::Relaxed);
    match failure {
        Some(message) if !stopped => sender.closed(Some(message), true),
        _ => sender.closed(None, false),
    }
}

/// ConPTY 启动时发送 `ESC[6n` 询问光标位置；不回 `ESC[1;1R` 会卡住不输出。
fn answer_dsr(tail: &mut Vec<u8>, bytes: &[u8], writer: &PtyWriter) {
    const QUERY: &[u8] = b"\x1b[6n";
    const REPLY: &[u8] = b"\x1b[1;1R";

    let mut data = std::mem::take(tail);
    data.extend_from_slice(bytes);
    let mut answered = false;
    let mut start = 0;
    while start + QUERY.len() <= data.len() {
        let Some(pos) = data[start..]
            .windows(QUERY.len())
            .position(|window| window == QUERY)
        else {
            break;
        };
        let at = start + pos;
        if !answered {
            if let Ok(mut guard) = writer.lock() {
                let _ = guard.write_all(REPLY);
                let _ = guard.flush();
            }
            answered = true;
        }
        start = at + QUERY.len();
    }
    let keep = data.len().saturating_sub(QUERY.len() - 1);
    tail.extend_from_slice(&data[keep..]);
}

fn pwsh_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let output = hidden_command("where.exe").arg("pwsh").output().ok()?;
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(first) = text.lines().next() {
                let first = first.trim();
                if !first.is_empty() {
                    return Some(PathBuf::from(first));
                }
            }
        }
        let program_files = std::env::var_os("ProgramFiles")?;
        let path = PathBuf::from(program_files)
            .join("PowerShell")
            .join("7")
            .join("pwsh.exe");
        if path.is_file() {
            return Some(path);
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn hidden_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(windows)]
struct JobObject(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobObject {}

#[cfg(windows)]
impl JobObject {
    fn create() -> Option<Self> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
            unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self(handle))
    }

    fn assign(&self, pid: u32) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        };

        let process =
            unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if process.is_null() {
            return;
        }
        unsafe {
            AssignProcessToJobObject(self.0, process);
            CloseHandle(process);
        }
    }
}

#[cfg(windows)]
impl Drop for JobObject {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn build_command_for_pwsh_and_powershell() {
        let args = build_command(ShellProgram::Pwsh, "").get_argv().clone();
        assert_eq!(args, vec!["pwsh.exe", "-NoLogo"]);
        let args = build_command(ShellProgram::PowerShell, "").get_argv().clone();
        assert_eq!(args, vec!["powershell.exe", "-NoLogo"]);
    }

    #[test]
    fn build_command_for_wsl_uses_distro() {
        let args = build_command(ShellProgram::Wsl, "Ubuntu").get_argv().clone();
        assert_eq!(args, vec!["wsl.exe", "-d", "Ubuntu", "--cd", "~"]);
        let args = build_command(ShellProgram::Wsl, "").get_argv().clone();
        assert_eq!(args, vec!["wsl.exe"]);
    }

    #[test]
    fn wsl_list_decodes_utf16le_and_drops_blank_lines() {
        let text = "\u{feff}Ubuntu\r\nDebian\r\n\r\n";
        let mut bytes = Vec::new();
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(parse_wsl_list(&bytes), vec!["Ubuntu", "Debian"]);
    }

    #[test]
    fn program_labels_are_human_readable() {
        assert_eq!(ShellProgram::Pwsh.label(), "PowerShell 7");
        assert_eq!(ShellProgram::PowerShell.label(), "Windows PowerShell");
        assert_eq!(ShellProgram::Wsl.label(), "WSL");
    }

    #[cfg(windows)]
    #[test]
    fn conpty_normal_exit_is_not_an_error() {
        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.args(["/c", "exit"]);
        let shell = LocalShell::open_command(10, cmd, "cmd-exit", None)
            .expect("ConPTY 启动失败");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if Instant::now() >= deadline {
                panic!("未收到关闭事件");
            }
            match shell.try_recv() {
                Some(Event::Closed { error, .. }) => {
                    assert!(!error, "正常退出被当成错误");
                    break;
                }
                Some(_) => {}
                None => thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn conpty_runs_cmd_and_reads_output() {
        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.args(["/c", "echo hello"]);
        let shell = LocalShell::open_command(9, cmd, "cmd-test", None);
        let shell = shell.expect("ConPTY 启动失败");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = String::new();
        while Instant::now() < deadline {
            match shell.try_recv() {
                Some(Event::Data { text }) => {
                    seen.push_str(&text);
                    if seen.contains("hello") {
                        break;
                    }
                }
                Some(Event::Closed { .. }) => break,
                _ => thread::sleep(Duration::from_millis(5)),
            }
        }
        assert!(seen.contains("hello"), "未读到输出: {seen:?}");
    }
}
