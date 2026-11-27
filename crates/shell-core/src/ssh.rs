use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use tokio::sync::mpsc::UnboundedReceiver;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::{
    self, load_secret_key, HashAlg, PrivateKeyWithHashAlg, PublicKey,
    PublicKeyOrCertificate,
};
use russh::{
    ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect,
};
use serial_core::{
    parse_hex, ByteDecoder, Counters, LineSplitter, Profile, SessionWaker,
};

use crate::common::{
    close_record, flush_record, join_with_timeout, record_raw, record_text, Ask,
    Event, EventSender, RecordSlot, SharedSession,
};
use crate::ssh_config::{self, ResolvedTarget, SshConfigFile};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const JOIN_TIMEOUT: Duration = Duration::from_secs(2);
const INITIAL_COLUMNS: u16 = 80;
const INITIAL_LINES: u16 = 24;
const KEEPALIVE_SECONDS: u64 = 30;
const TERM: &str = "xterm-256color";

enum Cmd {
    Data(Vec<u8>),
    Resize(u16, u16),
    Close,
}

enum SessionError {
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostKeyStatus {
    Match,
    Unknown,
    Changed,
}

pub struct SshSession {
    shared: SharedSession,
    cmd_tx: Option<tokio::sync::mpsc::UnboundedSender<Cmd>>,
    handle: Option<JoinHandle<()>>,
}

impl SshSession {
    pub fn open(
        session_id: u64,
        profile: &Profile,
        waker: Option<SessionWaker>,
    ) -> Result<Self, String> {
        let options = profile.ssh.clone().unwrap_or_default();
        let password = options.password.clone();
        let config = SshConfigFile::load_default();
        let target = ssh_config::resolve_target(
            &options,
            config.as_ref(),
            &ssh_config::current_user(),
        )?;
        let known_hosts = known_hosts_path()
            .ok_or_else(|| "无法定位 known_hosts 文件".to_string())?;
        let log_target = if profile.port_name.trim().is_empty() {
            target.identifier()
        } else {
            profile.port_name.trim().to_string()
        };

        let (shared, sender) = SharedSession::new(log_target, waker);
        let record = shared.record_slot();
        let stop = shared.stop_flag();
        let counters = shared.counters.clone();
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = thread::Builder::new()
            .name(format!("ssh-{session_id}"))
            .spawn(move || {
                run_session(
                    target,
                    known_hosts,
                    record,
                    stop,
                    counters,
                    sender,
                    cmd_rx,
                    password,
                );
            })
            .map_err(|err| format!("启动 SSH 线程失败: {err}"))?;

        Ok(Self {
            shared,
            cmd_tx: Some(cmd_tx),
            handle: Some(handle),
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
        let tx = self.cmd_tx.as_ref().ok_or("SSH 会话已关闭")?;
        tx.send(Cmd::Data(bytes.to_vec()))
            .map_err(|_| "SSH 会话已关闭".to_string())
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
        if let Some(tx) = self.cmd_tx.as_ref() {
            let _ = tx.send(Cmd::Resize(columns, lines));
        }
    }

    pub fn start_recording(
        &mut self,
        root: &Path,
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
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(Cmd::Close);
        }
        if let Some(handle) = self.handle.take() {
            join_with_timeout(handle, JOIN_TIMEOUT);
        }
        close_record(&self.shared.record_slot());
    }
}

impl Drop for SshSession {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn run_session(
    target: ResolvedTarget,
    known_hosts: PathBuf,
    record: RecordSlot,
    stop: Arc<AtomicBool>,
    counters: Arc<Counters>,
    sender: EventSender,
    cmd_rx: UnboundedReceiver<Cmd>,
    password: String,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            sender.closed(Some(format!("创建 SSH 运行时失败: {err}")), true);
            close_record(&record);
            return;
        }
    };

    let failure = runtime.block_on(async {
        match connect_session(&target, &known_hosts, &sender, &stop, &password).await {
            Ok((mut read_half, write_half, handle)) => {
                let result = pump(
                    &mut read_half,
                    &write_half,
                    &stop,
                    &counters,
                    &record,
                    &sender,
                    cmd_rx,
                )
                .await;
                let _ = write_half.close().await;
                if !stop.load(Ordering::Relaxed) {
                    let _ =
                        handle.disconnect(Disconnect::ByApplication, "", "en").await;
                }
                match result {
                    Ok(()) => None,
                    Err(SessionError::Failed(message)) => Some(message),
                    Err(SessionError::Cancelled) => None,
                }
            }
            Err(SessionError::Failed(message)) => Some(message),
            Err(SessionError::Cancelled) => None,
        }
    });

    close_record(&record);
    if stop.load(Ordering::Relaxed) {
        sender.closed(None, false);
    } else if let Some(message) = failure {
        sender.closed(Some(message), true);
    } else {
        sender.closed(None, false);
    }
}

async fn connect_session(
    target: &ResolvedTarget,
    known_hosts: &Path,
    sender: &EventSender,
    stop: &Arc<AtomicBool>,
    password: &str,
) -> Result<
    (
        ChannelReadHalf,
        ChannelWriteHalf<client::Msg>,
        Handle<ClientHandler>,
    ),
    SessionError,
> {
    let failure: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let handler = ClientHandler {
        host: target.host.clone(),
        port: target.port,
        known_hosts: known_hosts.to_path_buf(),
        events: sender.clone(),
        failure: failure.clone(),
    };
    let config = Arc::new(client::Config {
        keepalive_interval: Some(Duration::from_secs(KEEPALIVE_SECONDS)),
        inactivity_timeout: None,
        ..Default::default()
    });
    // 只对 TCP 建连计时；主机密钥弹窗由用户决定，不应计入连接超时。
    let connect = tokio::net::TcpStream::connect((
        target.host.clone(),
        target.port,
    ));
    let stream = match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
        Err(_) => {
            return Err(SessionError::Failed(format!(
                "连接 {} 超时",
                target.host
            )))
        }
        Ok(Err(err)) => {
            return Err(SessionError::Failed(format!(
                "无法连接 {}:{}: {err}",
                target.host, target.port
            )))
        }
        Ok(Ok(stream)) => stream,
    };
    // 交互式 SSH 关闭 Nagle，避免按键小包被延迟确认拖慢。
    let _ = stream.set_nodelay(true);
    let mut handle = match client::connect_stream(config, stream, handler).await {
        Ok(handle) => handle,
        Err(err) => {
            let reason = failure.lock().ok().and_then(|slot| slot.clone());
            return Err(SessionError::Failed(reason.unwrap_or_else(|| {
                format!("无法连接 {}:{}: {err}", target.host, target.port)
            })));
        }
    };
    if stop.load(Ordering::Relaxed) {
        return Err(SessionError::Cancelled);
    }

    authenticate(&mut handle, target, sender, password).await?;
    if stop.load(Ordering::Relaxed) {
        return Err(SessionError::Cancelled);
    }

    let channel = handle
        .channel_open_session()
        .await
        .map_err(|err| SessionError::Failed(format!("打开 SSH 会话失败: {err}")))?;
    channel
        .request_pty(
            true,
            TERM,
            INITIAL_COLUMNS as u32,
            INITIAL_LINES as u32,
            0,
            0,
            &[],
        )
        .await
        .map_err(|err| SessionError::Failed(format!("申请伪终端失败: {err}")))?;
    channel
        .request_shell(true)
        .await
        .map_err(|err| SessionError::Failed(format!("启动远程 shell 失败: {err}")))?;
    let (read_half, write_half) = channel.split();
    Ok((read_half, write_half, handle))
}

async fn authenticate(
    handle: &mut Handle<ClientHandler>,
    target: &ResolvedTarget,
    events: &EventSender,
    password: &str,
) -> Result<(), SessionError> {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    for path in identity_candidates(&home, target.identity_file.as_deref()) {
        match load_secret_key(&path, None) {
            Ok(key) => {
                if try_publickey(handle, target, key).await? {
                    return Ok(());
                }
            }
            Err(keys::Error::KeyIsEncrypted) => {
                let Some(passphrase) = ask_passphrase(events, &path).await else {
                    continue;
                };
                match load_secret_key(&path, Some(&passphrase)) {
                    Ok(key) => {
                        if try_publickey(handle, target, key).await? {
                            return Ok(());
                        }
                    }
                    Err(err) => report_key_error(events, &path, &err),
                }
            }
            Err(err) => report_key_error(events, &path, &err),
        }
    }

    if !password.is_empty() {
        if try_password(handle, target, password).await? {
            return Ok(());
        }
        return Err(SessionError::Failed(
            "认证失败: 用户名或密码错误".into(),
        ));
    }

    let Some(password) = ask_password(events, target).await else {
        return Err(SessionError::Cancelled);
    };
    if try_password(handle, target, &password).await? {
        Ok(())
    } else {
        Err(SessionError::Failed(
            "认证失败: 用户名或密码错误".into(),
        ))
    }
}

async fn try_password(
    handle: &mut Handle<ClientHandler>,
    target: &ResolvedTarget,
    password: &str,
) -> Result<bool, SessionError> {
    match handle.authenticate_password(&target.user, password).await {
        Ok(result) => Ok(result.success()),
        Err(err) => Err(SessionError::Failed(format!("认证失败: {err}"))),
    }
}

async fn try_publickey(
    handle: &mut Handle<ClientHandler>,
    target: &ResolvedTarget,
    key: keys::PrivateKey,
) -> Result<bool, SessionError> {
    let hash = if key.algorithm().is_rsa() {
        handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten()
    } else {
        None
    };
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
    match handle.authenticate_publickey(&target.user, key).await {
        Ok(result) => Ok(result.success()),
        Err(err) => Err(SessionError::Failed(format!("认证失败: {err}"))),
    }
}

async fn ask_passphrase(events: &EventSender, path: &Path) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    events.ask(Ask::Passphrase {
        path: path.display().to_string(),
        reply: tx,
    });
    wait_reply(rx).await
}

async fn ask_password(events: &EventSender, target: &ResolvedTarget) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    events.ask(Ask::Password {
        user: target.user.clone(),
        host: target.host.clone(),
        reply: tx,
    });
    wait_reply(rx).await
}

async fn wait_reply<T: Send + 'static>(rx: mpsc::Receiver<T>) -> Option<T> {
    tokio::task::spawn_blocking(move || rx.recv().ok())
        .await
        .ok()
        .flatten()
}

fn report_key_error(events: &EventSender, path: &Path, err: &keys::Error) {
    events.data(format!(
        "\r\n\x1b[31m· 无法加载私钥 {}: {err}\x1b[0m\r\n",
        path.display()
    ));
}

async fn pump(
    read_half: &mut ChannelReadHalf,
    write_half: &ChannelWriteHalf<client::Msg>,
    stop: &Arc<AtomicBool>,
    counters: &Arc<Counters>,
    record: &RecordSlot,
    sender: &EventSender,
    mut cmd_rx: UnboundedReceiver<Cmd>,
) -> Result<(), SessionError> {
    let mut decoder = ByteDecoder::new("utf8");
    let mut splitter = LineSplitter::default();
    let mut failure = None;

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        tokio::select! {
            msg = read_half.wait() => {
                match msg {
                    Some(ChannelMsg::Data { data }) => {
                        consume(
                            &data,
                            counters,
                            record,
                            &mut decoder,
                            &mut splitter,
                            sender,
                        );
                    }
                    Some(ChannelMsg::ExtendedData { data, .. }) => {
                        consume(
                            &data,
                            counters,
                            record,
                            &mut decoder,
                            &mut splitter,
                            sender,
                        );
                    }
                    Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) => break,
                    Some(_) => {}
                    None => break,
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(Cmd::Data(bytes)) => {
                        let len = bytes.len();
                        if let Err(err) = write_half.data_bytes(bytes).await {
                            failure = Some(format!("发送 SSH 数据失败: {err}"));
                            break;
                        }
                        counters.tx.fetch_add(len as u64, Ordering::Relaxed);
                    }
                    Some(Cmd::Resize(columns, lines)) => {
                        let _ = write_half
                            .window_change(columns as u32, lines as u32, 0, 0)
                            .await;
                    }
                    Some(Cmd::Close) | None => break,
                }
            }
        }
    }

    let rest = decoder.flush();
    if !rest.is_empty() {
        record_text(record, &mut splitter, &rest);
        sender.data(rest);
    }
    flush_record(record);
    match failure {
        Some(message) => Err(SessionError::Failed(message)),
        None => Ok(()),
    }
}

fn consume(
    bytes: &[u8],
    counters: &Arc<Counters>,
    record: &RecordSlot,
    decoder: &mut ByteDecoder,
    splitter: &mut LineSplitter,
    sender: &EventSender,
) {
    counters.rx.fetch_add(bytes.len() as u64, Ordering::Relaxed);
    record_raw(record, bytes);
    let text = decoder.push(bytes);
    if !text.is_empty() {
        record_text(record, splitter, &text);
        sender.data(text);
    }
    flush_record(record);
}

struct ClientHandler {
    host: String,
    port: u16,
    known_hosts: PathBuf,
    events: EventSender,
    failure: Arc<Mutex<Option<String>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = server_public_key.public_key();
        match check_host_key(&self.host, self.port, &key, &self.known_hosts) {
            HostKeyStatus::Match => Ok(true),
            HostKeyStatus::Changed => {
                let message = format!(
                    "主机 {} 的主机密钥与 known_hosts 记录不一致",
                    self.host
                );
                if let Ok(mut slot) = self.failure.lock() {
                    *slot = Some(message);
                }
                let (tx, _rx) = mpsc::channel();
                self.events.ask(Ask::HostKey {
                    host: self.host.clone(),
                    fingerprint: fingerprint(&key),
                    changed: true,
                    reply: tx,
                });
                Ok(false)
            }
            HostKeyStatus::Unknown => {
                let (tx, rx) = mpsc::channel();
                self.events.ask(Ask::HostKey {
                    host: self.host.clone(),
                    fingerprint: fingerprint(&key),
                    changed: false,
                    reply: tx,
                });
                if wait_reply(rx).await.unwrap_or(false) {
                    remember_host_key(&self.host, self.port, &key, &self.known_hosts);
                    Ok(true)
                } else {
                    if let Ok(mut slot) = self.failure.lock() {
                        *slot = Some("已取消主机密钥确认".into());
                    }
                    Ok(false)
                }
            }
        }
    }
}

fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

fn known_hosts_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".ssh").join("known_hosts"))
}

fn check_host_key(
    host: &str,
    port: u16,
    key: &PublicKey,
    path: &Path,
) -> HostKeyStatus {
    match keys::check_known_hosts_path(host, port, key, path) {
        Ok(true) => HostKeyStatus::Match,
        Ok(false) => HostKeyStatus::Unknown,
        Err(keys::Error::KeyChanged { .. }) => HostKeyStatus::Changed,
        Err(_) => HostKeyStatus::Unknown,
    }
}

fn remember_host_key(host: &str, port: u16, key: &PublicKey, path: &Path) {
    let _ = keys::known_hosts::learn_known_hosts_path(host, port, key, path);
}

fn identity_candidates(home: &Path, explicit: Option<&Path>) -> Vec<PathBuf> {
    if let Some(path) = explicit {
        return vec![path.to_path_buf()];
    }
    ["id_ed25519", "id_rsa", "id_ecdsa"]
        .iter()
        .map(|name| home.join(".ssh").join(name))
        .filter(|path| path.is_file())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::keys::PublicKey;
    use std::path::PathBuf;

    const PLAIN_KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const OTHER_KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G2sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";
    const HASHED_KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";
    const HASHED_LINE: &str = "|1|O33ESRMWPVkMYIwJ1Uw+n877jTo=|nuuC5vEqXlEZ/8BXQR7m619W6Ak= ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";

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
    fn known_hosts_plaintext_and_hashed_entries_match() {
        let path = temp_dir("known-hosts").join("known_hosts");
        std::fs::write(
            &path,
            format!("[localhost]:13265 {PLAIN_KEY}\n{HASHED_LINE}\n"),
        )
        .unwrap();

        let plain = PublicKey::from_openssh(PLAIN_KEY).unwrap();
        let hashed = PublicKey::from_openssh(HASHED_KEY).unwrap();
        let other = PublicKey::from_openssh(OTHER_KEY).unwrap();

        assert_eq!(
            check_host_key("localhost", 13265, &plain, &path),
            HostKeyStatus::Match
        );
        assert_eq!(
            check_host_key("example.com", 22, &hashed, &path),
            HostKeyStatus::Match
        );
        assert_eq!(
            check_host_key("unknown", 22, &plain, &path),
            HostKeyStatus::Unknown
        );
        assert_eq!(
            check_host_key("localhost", 13265, &other, &path),
            HostKeyStatus::Changed
        );
    }

    #[test]
    fn learned_host_key_is_recognized() {
        let path = temp_dir("known-hosts-learn").join("known_hosts");
        let key = PublicKey::from_openssh(PLAIN_KEY).unwrap();
        remember_host_key("host.example", 2222, &key, &path);
        assert_eq!(
            check_host_key("host.example", 2222, &key, &path),
            HostKeyStatus::Match
        );
    }

    #[test]
    fn open_rejects_empty_host() {
        let profile = Profile {
            kind: "ssh".into(),
            ..Default::default()
        };
        let result = SshSession::open(1, &profile, None);
        assert!(result.is_err());
    }

    #[test]
    fn connect_to_closed_port_reports_failure() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let (session, sender) = SharedSession::new("test", None);
        let stop = session.stop_flag();
        let target = ResolvedTarget {
            host: "127.0.0.1".into(),
            port,
            user: "tester".into(),
            identity_file: None,
        };
        let path = temp_dir("ssh-refused").join("known_hosts");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .unwrap();
        let result = runtime.block_on(connect_session(
            &target, &path, &sender, &stop, "",
        ));
        match result {
            Err(SessionError::Failed(message)) => {
                assert!(message.contains("无法连接"), "message: {message}");
            }
            _ => panic!("expected connection failure"),
        }
    }

    #[test]
    fn identity_candidates_use_existing_default_keys() {
        let home = temp_dir("ssh-home");
        let ssh_dir = home.join(".ssh");
        std::fs::create_dir_all(&ssh_dir).unwrap();
        std::fs::write(ssh_dir.join("id_rsa"), b"x").unwrap();

        assert_eq!(
            identity_candidates(&home, None),
            vec![ssh_dir.join("id_rsa")]
        );
        let explicit = PathBuf::from("C:/keys/custom");
        assert_eq!(
            identity_candidates(&home, Some(&explicit)),
            vec![explicit]
        );
    }
}
