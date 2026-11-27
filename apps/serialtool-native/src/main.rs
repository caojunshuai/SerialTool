// 发布版不弹控制台窗口；调试版保留控制台方便看日志。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth_dialog;
mod dialogs;
mod highlight;
mod history;
mod macros_dialog;
mod palette;
mod search;
mod selection;
mod settings_dialog;
mod shortcut;
mod stamp;
mod terminal;
mod theme;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, RichText, Stroke};
use serial_core::{
    list_ports, Macro, PortInfo, Profile, RecordingInfo, Session, SessionEvent,
    SessionWaker,
};
use shell_core::{Event as ShellEvent, LocalShell, SshSession};

use dialogs::ProfileDialog;
use macros_dialog::MacroDialog;
use settings_dialog::SettingsDialog;
use shortcut::Shortcut;

const MAX_FEED_BYTES: usize = 256 * 1024;
const TAB_WIDTH: f32 = 192.0;
const TAB_HEIGHT: f32 = 40.0;
const TOOLBAR_HEIGHT: f32 = 36.0;
const SENDBAR_HEIGHT: f32 = 52.0;
const STATUS_HEIGHT: f32 = 32.0;

const SIDEBAR_DEFAULT: f32 = 304.0;
const SIDEBAR_MIN: f32 = 260.0;
const SIDEBAR_MAX: f32 = 560.0;

#[derive(Clone, Copy, PartialEq)]
enum SendFormat {
    Text,
    Hex,
}

#[derive(Clone, Copy, PartialEq)]
enum AppendMode {
    None,
    Crlf,
    Cr,
    Lf,
}

impl AppendMode {
    fn label(self) -> &'static str {
        match self {
            Self::None => "无结尾",
            Self::Crlf => "CRLF",
            Self::Cr => "CR",
            Self::Lf => "LF",
        }
    }
}

/// 会话后端；三种类型对界面暴露同一组操作。
enum SessionBackend {
    Serial(Box<Session>),
    Pty(LocalShell),
    Ssh(SshSession),
}

enum BackendEvent {
    Data(String),
    Closed { message: Option<String>, error: bool },
    Ask(shell_core::Ask),
}

impl SessionBackend {
    fn try_recv(&self) -> Option<BackendEvent> {
        match self {
            Self::Serial(session) => session.try_recv().map(serial_event),
            Self::Pty(session) => session.try_recv().map(shell_event),
            Self::Ssh(session) => session.try_recv().map(shell_event),
        }
    }

    fn drain(&self) -> Vec<BackendEvent> {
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

    fn send_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Self::Serial(session) => session.send_bytes(bytes),
            Self::Pty(session) => session.send_bytes(bytes),
            Self::Ssh(session) => session.send_bytes(bytes),
        }
    }

    fn send_text(&mut self, text: &str) -> Result<usize, String> {
        match self {
            Self::Serial(session) => session.send_text(text),
            Self::Pty(session) => session.send_text(text),
            Self::Ssh(session) => session.send_text(text),
        }
    }

    fn send_hex(&mut self, hex: &str) -> Result<usize, String> {
        match self {
            Self::Serial(session) => session.send_hex(hex),
            Self::Pty(session) => session.send_hex(hex),
            Self::Ssh(session) => session.send_hex(hex),
        }
    }

    fn resize(&mut self, columns: u16, lines: u16) {
        match self {
            Self::Serial(_) => {}
            Self::Pty(session) => session.resize(columns, lines),
            Self::Ssh(session) => session.resize(columns, lines),
        }
    }

    fn start_recording(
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

    fn stop_recording(&mut self) -> Option<RecordingInfo> {
        match self {
            Self::Serial(session) => session.stop_recording(),
            Self::Pty(session) => session.stop_recording(),
            Self::Ssh(session) => session.stop_recording(),
        }
    }

    fn is_recording(&self) -> bool {
        match self {
            Self::Serial(session) => session.is_recording(),
            Self::Pty(session) => session.is_recording(),
            Self::Ssh(session) => session.is_recording(),
        }
    }

    fn recording_info(&self) -> Option<RecordingInfo> {
        match self {
            Self::Serial(session) => session.recording_info(),
            Self::Pty(session) => session.recording_info(),
            Self::Ssh(session) => session.recording_info(),
        }
    }

    fn counters(&self) -> (u64, u64) {
        match self {
            Self::Serial(session) => {
                (session.counters.rx(), session.counters.tx())
            }
            Self::Pty(session) => session.counters(),
            Self::Ssh(session) => session.counters(),
        }
    }

    fn disconnect(&mut self) {
        match self {
            Self::Serial(session) => session.disconnect(),
            Self::Pty(session) => session.disconnect(),
            Self::Ssh(session) => session.disconnect(),
        }
    }
}

/// 一个会话标签：连接配置、终端、串口会话与搜索状态都相互独立。
struct Tab {
    id: u64,
    profile: Profile,
    terminal: terminal::TerminalView,
    pending_ask: Option<shell_core::Ask>,
    auth: auth_dialog::AuthDialog,
    session: Option<SessionBackend>,
    last_pty_size: Option<(u16, u16)>,
    error: Option<String>,
    pending_text: String,
    search: search::SearchState,
    search_focus: bool,
    send_text: String,
    send_format: SendFormat,
    send_append: AppendMode,
    send_history: Vec<String>,
    send_cursor: i32,
    send_focus: bool,
}

impl Tab {
    fn new(
        id: u64,
        profile: Profile,
        font_size: f32,
        history_capacity: usize,
        auto_copy: bool,
    ) -> Self {
        let mut terminal = terminal::TerminalView::new(font_size, history_capacity);
        terminal.set_auto_copy(auto_copy);
        Self {
            id,
            profile,
            terminal,
            pending_ask: None,
            auth: auth_dialog::AuthDialog::new(),
            session: None,
            last_pty_size: None,
            error: None,
            pending_text: String::new(),
            search: search::SearchState::new(),
            search_focus: false,
            send_text: String::new(),
            send_format: SendFormat::Text,
            send_append: AppendMode::Crlf,
            send_history: Vec::new(),
            send_cursor: -1,
            send_focus: false,
        }
    }

    fn title(&self) -> &str {
        if !self.profile.name.is_empty() {
            &self.profile.name
        } else if !self.profile.port_name.is_empty() {
            &self.profile.port_name
        } else {
            "新会话"
        }
    }

    fn marker(&mut self, ctx: &egui::Context, text: &str) {
        self.marker_color(ctx, text, 90);
    }

    fn marker_error(&mut self, ctx: &egui::Context, text: &str) {
        self.marker_color(ctx, text, 31);
    }

    fn marker_color(&mut self, ctx: &egui::Context, text: &str, color: u8) {
        let prefix = if self.terminal.history_len() == 0 {
            ""
        } else {
            "\r\n"
        };
        self.terminal
            .feed(ctx, format!("{prefix}\x1b[{color}m{text}\x1b[0m\r\n").as_bytes());
    }

    fn connect(&mut self, ctx: &egui::Context) {
        if self.session.is_some() {
            return;
        }
        self.error = None;
        let waker_ctx = ctx.clone();
        let waker: SessionWaker = Arc::new(move || waker_ctx.request_repaint());
        let kind = self.profile.kind.as_str();
        let result: Result<(SessionBackend, String), String> = match kind {
            "shell" => LocalShell::open(self.id, &self.profile, Some(waker)).map(
                |session| {
                    (
                        SessionBackend::Pty(session),
                        format!("· 已打开 {}", shell_label(&self.profile)),
                    )
                },
            ),
            "ssh" => SshSession::open(self.id, &self.profile, Some(waker)).map(
                |session| {
                    (
                        SessionBackend::Ssh(session),
                        format!("· 已连接 SSH {}", self.profile.port_name),
                    )
                },
            ),
            _ => {
                if self.profile.port_name.is_empty() {
                    return;
                }
                Session::open_with_waker(self.id, &self.profile, Some(waker)).map(
                    |session| {
                        (
                            SessionBackend::Serial(Box::new(session)),
                            format!(
                                "· 已连接 {} @ {} 波特",
                                self.profile.port_name, self.profile.baud_rate
                            ),
                        )
                    },
                )
            }
        };
        match result {
            Ok((session, text)) => {
                self.pending_text.clear();
                self.last_pty_size = None;
                self.session = Some(session);
                self.marker(ctx, &text);
            }
            Err(err) => {
                self.marker_error(ctx, &format!("· {err}"));
                self.error = Some(err);
            }
        }
    }

    fn disconnect(&mut self, ctx: &egui::Context) {
        // 先丢弃待回复的 Ask，等待认证的 SSH 线程才能退出。
        self.pending_ask = None;
        self.auth.reset();
        if let Some(mut session) = self.session.take() {
            session.disconnect();
            for event in session.drain() {
                if let BackendEvent::Data(text) = event {
                    self.pending_text.push_str(&text);
                }
            }
            let text = if self.profile.kind == "serial" {
                "· 已断开（端口已关闭，可再次连接）"
            } else {
                "· 已断开（可再次连接）"
            };
            self.marker(ctx, text);
        }
        self.last_pty_size = None;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut closed: Option<Option<String>> = None;
        if let Some(session) = &self.session {
            while let Some(event) = session.try_recv() {
                match event {
                    BackendEvent::Data(text) => self.pending_text.push_str(&text),
                    BackendEvent::Closed { message, error } => {
                        closed = Some(message.or_else(|| {
                            if error {
                                Some("连接已断开".into())
                            } else {
                                None
                            }
                        }));
                    }
                    BackendEvent::Ask(ask) => {
                        self.auth.reset();
                        self.pending_ask = Some(ask);
                    }
                }
            }
        }

        if !self.pending_text.is_empty() {
            let mut cut = MAX_FEED_BYTES.min(self.pending_text.len());
            while cut > 0 && !self.pending_text.is_char_boundary(cut) {
                cut -= 1;
            }
            let rest = self.pending_text.split_off(cut);
            let chunk = std::mem::replace(&mut self.pending_text, rest);
            self.terminal.feed(ctx, chunk.as_bytes());
            if !self.pending_text.is_empty() {
                ctx.request_repaint();
            }
        }

        if let Some(message) = closed {
            self.session = None;
            self.pending_ask = None;
            self.last_pty_size = None;
            match message {
                Some(text) => {
                    self.marker_error(ctx, &format!("· {text}"));
                    self.error = Some(text);
                }
                None => {
                    self.error = None;
                    self.marker(ctx, "· 连接已断开");
                }
            }
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Some(session) = self.session.as_mut() {
            let _ = session.send_bytes(bytes);
        }
    }

    fn toggle_recording(
        &mut self,
        ctx: &egui::Context,
        dir: &Path,
        mode: &str,
        timestamps: bool,
    ) {
        let mut marker_text = None;
        let mut failure = None;
        if let Some(session) = self.session.as_mut() {
            if session.is_recording() {
                if let Some(info) = session.stop_recording() {
                    marker_text = Some(format!("· 停止保存日志 → {}", info.dir));
                }
            } else {
                match session.start_recording(dir, mode, timestamps) {
                    Ok(info) => {
                        marker_text = Some(format!("· 开始保存日志 → {}", info.dir));
                    }
                    Err(err) => failure = Some(err),
                }
            }
        }
        if let Some(text) = marker_text {
            self.marker(ctx, &text);
        }
        if let Some(err) = failure {
            self.error = Some(err);
        }
    }

    fn send_current(&mut self) {
        let text = self.send_text.clone();
        if text.is_empty() || self.session.is_none() {
            return;
        }
        let result = match self.send_format {
            SendFormat::Text => {
                let mut bytes = text.clone().into_bytes();
                match self.send_append {
                    AppendMode::None => {}
                    AppendMode::Crlf => bytes.extend_from_slice(b"\r\n"),
                    AppendMode::Cr => bytes.push(b'\r'),
                    AppendMode::Lf => bytes.push(b'\n'),
                }
                let session = self.session.as_mut().expect("session checked");
                if self.send_append == AppendMode::None {
                    session.send_text(&text)
                } else {
                    session.send_bytes(&bytes).map(|_| bytes.len())
                }
            }
            SendFormat::Hex => self
                .session
                .as_mut()
                .expect("session checked")
                .send_hex(&text),
        };
        match result {
            Ok(_) => {
                self.error = None;
                self.send_history.retain(|item| item != &text);
                self.send_history.insert(0, text);
                self.send_history.truncate(100);
                self.send_cursor = -1;
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn history_step(&mut self, delta: i32) {
        if self.send_history.is_empty() {
            return;
        }
        let last = self.send_history.len() as i32 - 1;
        let next = (self.send_cursor + delta).clamp(-1, last);
        self.send_cursor = next;
        self.send_text = if next < 0 {
            String::new()
        } else {
            self.send_history[next as usize].clone()
        };
    }

    fn handle_search_keys(&mut self, ctx: &egui::Context, pressed: bool) {
        if pressed {
            self.search_focus = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
            ctx.request_repaint();
        }
    }

    fn refresh_search(&mut self, ctx: &egui::Context, focus: bool) {
        if focus {
            let near = self.terminal.view_seq().unwrap_or(0);
            self.search.refresh(self.terminal.history(), near);
            if let Some(seq) = self.search.current_match().map(|item| item.seq) {
                self.terminal.focus_seq(seq);
            }
        } else {
            self.search.refresh_keep(self.terminal.history());
        }
        ctx.request_repaint();
    }

    fn step_search(&mut self, ctx: &egui::Context, backwards: bool) {
        if self.search.needs_refresh() {
            self.refresh_search(ctx, true);
            return;
        }
        if let Some(seq) = self.search.step(backwards).map(|item| item.seq) {
            self.terminal.focus_seq(seq);
        }
        ctx.request_repaint();
    }

    fn send_bar(&mut self, ui: &mut egui::Ui) {
        let connected = self.session.is_some();
        ui.horizontal_centered(|ui| {
            let input_width = (ui.available_width() - 276.0).max(180.0);
            let hint = RichText::new(if connected {
                "输入数据…"
            } else {
                "连接已关闭"
            })
            .color(theme::text_faint());
            let response = ui.add_sized(
                [input_width, 32.0],
                egui::TextEdit::singleline(&mut self.send_text)
                    .font(egui::TextStyle::Monospace)
                    .vertical_align(egui::Align::Center)
                    .hint_text_font(FontId::new(12.0, egui::FontFamily::Monospace))
                    .hint_text(hint),
            );
            if std::mem::take(&mut self.send_focus) {
                response.request_focus();
            }
            let composing = ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Ime(_)))
            });
            let submit = !composing
                && response.lost_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if submit {
                self.send_current();
                response.request_focus();
            } else if response.has_focus() && !composing {
                let up = ui.input(|input| input.key_pressed(egui::Key::ArrowUp));
                let down = ui.input(|input| input.key_pressed(egui::Key::ArrowDown));
                let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                if up {
                    self.history_step(1);
                } else if down {
                    self.history_step(-1);
                } else if escape {
                    self.terminal.request_focus();
                }
            }

            egui::ComboBox::from_id_salt("send-format")
                .width(76.0)
                .selected_text(match self.send_format {
                    SendFormat::Text => "文本",
                    SendFormat::Hex => "HEX",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.send_format, SendFormat::Text, "文本");
                    ui.selectable_value(&mut self.send_format, SendFormat::Hex, "HEX");
                });

            ui.add_enabled_ui(self.send_format == SendFormat::Text, |ui| {
                egui::ComboBox::from_id_salt("send-append")
                    .width(96.0)
                    .selected_text(self.send_append.label())
                    .show_ui(ui, |ui| {
                        for mode in [
                            AppendMode::None,
                            AppendMode::Crlf,
                            AppendMode::Cr,
                            AppendMode::Lf,
                        ] {
                            ui.selectable_value(&mut self.send_append, mode, mode.label());
                        }
                    });
            });

            let can_send = connected && !self.send_text.trim().is_empty();
            let button = egui::Button::new(
                RichText::new("发送").size(13.0).color(theme::accent_fg()),
            )
            .fill(theme::accent())
            .corner_radius(8.0)
            .min_size(egui::vec2(78.0, 32.0));
            if ui.add_enabled(can_send, button).clicked() {
                self.send_current();
            }
        });
    }

    fn search_controls(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;

        if search_button(ui, "×", false, "清空搜索").clicked() {
            self.search.reset();
        }
        if search_button(ui, "↓", false, "下一处").clicked() {
            self.step_search(ui.ctx(), false);
        }
        if search_button(ui, "↑", false, "上一处").clicked() {
            self.step_search(ui.ctx(), true);
        }

        if search_button(ui, ".*", self.search.use_regex, "正则表达式").clicked()
        {
            self.search.use_regex = !self.search.use_regex;
            self.search.mark_changed();
        }
        if search_button(
            ui,
            "Aa",
            self.search.case_sensitive,
            "区分大小写",
        )
        .clicked()
        {
            self.search.case_sensitive = !self.search.case_sensitive;
            self.search.mark_changed();
        }

        let response = ui.add_sized(
            [200.0, 28.0],
            egui::TextEdit::singleline(&mut self.search.query)
                .id_salt("tab-search-input")
                .font(egui::TextStyle::Monospace)
                .vertical_align(egui::Align::Center)
                .hint_text_font(FontId::new(12.0, egui::FontFamily::Monospace))
                .hint_text(
                    RichText::new("搜索终端内容…").color(theme::text_faint()),
                ),
        );
        let count = self.search.count_text();
        let (count_rect, _) =
            ui.allocate_exact_size(egui::vec2(68.0, 24.0), egui::Sense::hover());
        if !count.is_empty() {
            ui.painter().text(
                count_rect.center(),
                egui::Align2::CENTER_CENTER,
                count,
                FontId::new(11.5, egui::FontFamily::Monospace),
                theme::text_faint(),
            );
        }
        if std::mem::take(&mut self.search_focus) {
            response.request_focus();
        }
        if response.changed() {
            if self.search.query.is_empty() {
                self.search.reset();
            } else {
                self.search.mark_changed();
            }
        }

        let composing = ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        });
        let search_rect = ui.min_rect().expand(2.0);
        let pressed_outside = ui.input(|input| {
            input.pointer.any_pressed()
                && input
                    .pointer
                    .latest_pos()
                    .is_none_or(|pos| !search_rect.contains(pos))
        });
        if response.has_focus() {
            let escape =
                !composing && ui.input(|input| input.key_pressed(egui::Key::Escape));
            if escape {
                ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
                });
                response.surrender_focus();
                self.terminal.request_focus();
            } else if pressed_outside {
                response.surrender_focus();
            } else {
                let (enter, shift) = ui.input(|input| {
                    (
                        input.key_pressed(egui::Key::Enter),
                        input.modifiers.shift,
                    )
                });
                if enter && !composing {
                    response.request_focus();
                    if self.search.needs_refresh() {
                        self.refresh_search(ui.ctx(), true);
                    } else {
                        self.step_search(ui.ctx(), shift);
                    }
                }
            }
        }
    }
}

struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    next_profile_seq: u64,
    profiles: Vec<Profile>,
    profiles_path: PathBuf,
    ports: Vec<PortInfo>,
    sidebar_width: f32,
    default_record_dir: PathBuf,
    mem_mb: f64,
    last_mem: Instant,
    ctx: egui::Context,
    highlighter: highlight::Highlighter,
    settings: serial_core::Settings,
    settings_path: PathBuf,
    settings_dirty: Option<Instant>,
    dialog: ProfileDialog,
    settings_dialog: SettingsDialog,
    macros: Vec<Macro>,
    macros_path: PathBuf,
    macro_dialog: MacroDialog,
    next_macro_seq: u64,
    looping_macro: Option<String>,
    loop_last: Instant,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let paths = serial_core::storage::AppPaths::resolve();
        let mut settings = serial_core::storage::load_json(
            &paths.settings_file,
            serial_core::Settings::default(),
        );
        normalize_font_family(&mut settings.font_family);
        theme::set_terminal_font(&settings.font_family);
        theme::install_fonts(&cc.egui_ctx);
        // 系统字体列表在后台预热，避免首次打开设置时卡住
        std::thread::spawn(|| {
            theme::system_fonts();
        });
        theme::set_mode(theme::Mode::from_setting(&settings.theme));
        theme::apply(&cc.egui_ctx);
        let profiles = serial_core::storage::load_json(&paths.profiles_file, Vec::new());
        let macros = serial_core::storage::load_json(&paths.macros_file, Vec::new());
        let rules = match settings.highlight_rules.as_deref() {
            Some(rules) => rules.to_vec(),
            None => highlight::default_rules(),
        };
        let highlighter = highlight::Highlighter::new(&rules);

        let mut app = Self {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            next_profile_seq: 0,
            profiles,
            profiles_path: paths.profiles_file.clone(),
            ports: Vec::new(),
            sidebar_width: if settings.sidebar_width == 0 {
                SIDEBAR_DEFAULT
            } else {
                settings.sidebar_width as f32
            },
            default_record_dir: paths.record_dir.clone(),
            mem_mb: 0.0,
            last_mem: Instant::now(),
            ctx: cc.egui_ctx.clone(),
            highlighter,
            settings,
            settings_path: paths.settings_file.clone(),
            settings_dirty: None,
            dialog: ProfileDialog::new(),
            settings_dialog: SettingsDialog::new(),
            macros,
            macros_path: paths.macros_file.clone(),
            macro_dialog: MacroDialog::new(),
            next_macro_seq: 0,
            looping_macro: None,
            loop_last: Instant::now(),
        };
        app.sidebar_width = app.sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        app.refresh_ports();

        if auto_demo() {
            let profile = Profile {
                id: "demo".into(),
                name: "演示".into(),
                port_name: serial_core::demo::DEMO_PORT.to_string(),
                dtr: true,
                rts: true,
                ..Default::default()
            };
            if !app.profiles.iter().any(|item| item.id == profile.id) {
                app.profiles.push(profile.clone());
            }
            app.open_profile(profile);
        }
        app
    }

    fn refresh_ports(&mut self) {
        self.ports = list_ports();
    }

    fn save_settings(&self) {
        let _ = serial_core::storage::save_json(
            &self.settings_path,
            &self.settings,
        );
    }

    fn record_dir(&self) -> PathBuf {
        self.settings
            .record_dir
            .as_ref()
            .filter(|dir| !dir.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_record_dir.clone())
    }

    fn save_profile(&mut self, profile: Profile) {
        match self.profiles.iter_mut().find(|item| item.id == profile.id) {
            Some(existing) => {
                *existing = profile.clone();
            }
            None => {
                self.profiles.push(profile.clone());
            }
        }
        let _ = serial_core::storage::save_json(&self.profiles_path, &self.profiles);
        for tab in &mut self.tabs {
            if tab.profile.id == profile.id {
                tab.profile = profile.clone();
            }
        }
    }

    fn delete_profile(&mut self, id: &str) {
        self.profiles.retain(|item| item.id != id);
        let _ = serial_core::storage::save_json(&self.profiles_path, &self.profiles);
    }

    fn new_profile_id(&mut self) -> String {
        self.next_profile_seq += 1;
        format!(
            "profile-{}-{}",
            serial_core::now_ms(),
            self.next_profile_seq
        )
    }

    fn save_macro(&mut self, item: Macro) {
        match self.macros.iter_mut().find(|macro_item| macro_item.id == item.id) {
            Some(existing) => {
                *existing = item.clone();
            }
            None => {
                self.macros.push(item.clone());
            }
        }
        let _ = serial_core::storage::save_json(&self.macros_path, &self.macros);
    }

    fn delete_macro(&mut self, id: &str) {
        self.macros.retain(|item| item.id != id);
        if self.looping_macro.as_deref() == Some(id) {
            self.looping_macro = None;
        }
        let _ = serial_core::storage::save_json(&self.macros_path, &self.macros);
    }

    fn new_macro_id(&mut self) -> String {
        self.next_macro_seq += 1;
        format!(
            "macro-{}-{}",
            serial_core::now_ms(),
            self.next_macro_seq
        )
    }

    fn send_macro(&mut self, index: usize) {
        let Some(item) = self.macros.get(index).cloned() else {
            return;
        };
        let bytes = match macro_bytes(&item) {
            Ok(bytes) => bytes,
            Err(err) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.error = Some(err);
                }
                return;
            }
        };
        if bytes.is_empty() {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if tab.session.is_some() {
                tab.error = None;
                tab.send(&bytes);
            }
        }
    }

    fn send_macro_by_id(&mut self, id: &str) {
        if let Some(index) = self
            .macros
            .iter()
            .position(|item| item.id == id)
        {
            self.send_macro(index);
        }
    }

    fn start_loop(&mut self, id: &str) {
        self.looping_macro = Some(id.to_string());
        self.loop_last = Instant::now();
        self.send_macro_by_id(id);
        self.ctx.request_repaint();
    }

    fn stop_loop(&mut self) {
        self.looping_macro = None;
    }

    fn tick_loop(&mut self, ctx: &egui::Context) {
        let Some(id) = self.looping_macro.clone() else {
            return;
        };
        if self.tabs.is_empty() {
            self.looping_macro = None;
            return;
        }
        let Some(ms) = self
            .macros
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.loop_ms)
        else {
            self.looping_macro = None;
            return;
        };
        let interval = Duration::from_millis(ms.max(50));
        if self.loop_last.elapsed() >= interval {
            self.loop_last = Instant::now();
            self.send_macro_by_id(&id);
        }
        ctx.request_repaint_after(interval.saturating_sub(self.loop_last.elapsed()));
    }

    fn open_profile(&mut self, profile: Profile) {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.profile.id == profile.id)
        {
            self.switch_tab(index);
            return;
        }
        let tab = Tab::new(
            self.next_id,
            profile,
            self.settings.font_size.max(6) as f32,
            self.settings.max_lines,
            self.settings.auto_copy,
        );
        self.next_id += 1;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.tabs[self.active].connect(&self.ctx);
    }

    fn switch_tab(&mut self, index: usize) {
        if index == self.active || index >= self.tabs.len() {
            return;
        }
        self.active = index;
        self.tabs[index].terminal.request_focus();
        self.ctx.request_repaint();
    }

    fn close_tab(&mut self, index: usize, ctx: &egui::Context) {
        if index >= self.tabs.len() {
            return;
        }
        let mut tab = self.tabs.remove(index);
        tab.disconnect(ctx);
        if self.tabs.is_empty() {
            self.active = 0;
        } else if index < self.active {
            self.active -= 1;
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.terminal.request_focus();
        }
        ctx.request_repaint();
    }

    fn tabs_bar(&mut self, ui: &mut egui::Ui) {
        let mut select = None;
        let mut close = None;
        let mut create = false;
        let mut open_settings = false;
        ui.horizontal_centered(|ui| {
            let list_width = (ui.available_width() - 44.0).max(80.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            egui::ScrollArea::horizontal()
                .id_salt("session-tabs")
                .max_width(list_width)
                .max_height(TAB_HEIGHT)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for index in 0..self.tabs.len() {
                            let active = index == self.active;
                            let (tab_clicked, tab_close) =
                                tab_item(ui, index, &self.tabs[index], active);
                            if tab_close {
                                close = Some(index);
                            } else if tab_clicked {
                                select = Some(index);
                            }
                        }
                        if plus_button(ui) {
                            create = true;
                        }
                    });
                });
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(10.0);
                    if settings_button(ui, "设置") {
                        open_settings = true;
                    }
                },
            );
        });
        bottom_line(ui);

        if open_settings {
            self.settings_dialog
                .open(&self.settings, &self.default_record_dir);
        }

        if let Some(index) = select {
            self.switch_tab(index);
        }
        if let Some(index) = close {
            self.close_tab(index, ui.ctx());
        }
        if create {
            let id = self.new_profile_id();
            self.dialog.open_new(&self.ports, id);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let index = self.active;
        let connected = self.tabs[index].session.is_some();
        let recording = self.tabs[index]
            .session
            .as_ref()
            .map(|session| session.is_recording())
            .unwrap_or(false);
        let timestamps = self.settings.timestamps;
        let enhance = self.settings.enhance;
        let mut toggle_connect = false;
        let mut toggle_record = false;
        let mut clear = false;
        let mut toggle_enhance = false;
        let mut toggle_timestamps = false;

        ui.horizontal_centered(|ui| {
            let (label, fill, stroke, color) = if connected {
                ("断开", theme::red_tint(), theme::red_stroke(), theme::red())
            } else {
                ("连接", theme::accent_tint(), theme::accent_stroke(), theme::accent())
            };
            let button = egui::Button::new(RichText::new(label).size(12.5).color(color))
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, stroke))
                .corner_radius(8.0)
                .min_size(egui::vec2(72.0, 26.0));
            if ui.add(button).clicked() {
                toggle_connect = true;
            }

            let record_text = if recording { "停止保存" } else { "保存日志" };
            let record = egui::Button::new(
                RichText::new(record_text).size(12.5).color(theme::text_dim()),
            )
            .fill(theme::card())
            .stroke(Stroke::new(1.0_f32, theme::line()))
            .corner_radius(8.0)
            .min_size(egui::vec2(84.0, 26.0));
            if ui.add_enabled(connected, record).clicked() {
                toggle_record = true;
            }

            ui.separator();

            if toolbar_toggle(ui, timestamps, "时间戳") {
                toggle_timestamps = true;
            }
            if toolbar_toggle(ui, enhance, "高亮") {
                toggle_enhance = true;
            }
            if toolbar_toggle(ui, false, "清屏") {
                clear = true;
            }

            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    self.tabs[index].search_controls(ui);
                },
            );
        });
        bottom_line(ui);

        if clear {
            self.tabs[index].pending_text.clear();
            self.tabs[index].terminal.clear(ui.ctx());
        }
        if toggle_enhance {
            self.settings.enhance = !enhance;
            for tab in &mut self.tabs {
                tab.terminal.clear_galley_cache();
            }
            self.save_settings();
            ui.ctx().request_repaint();
        }
        if toggle_timestamps {
            self.settings.timestamps = !timestamps;
            self.save_settings();
            ui.ctx().request_repaint();
        }
        if toggle_connect {
            if connected {
                self.tabs[index].disconnect(ui.ctx());
            } else {
                self.tabs[index].connect(ui.ctx());
            }
        }
        if toggle_record {
            let mode = self.settings.log_mode.clone();
            let dir = self.record_dir();
            let record_timestamps = self.settings.record_timestamps;
            self.tabs[index].toggle_recording(
                ui.ctx(),
                &dir,
                &mode,
                record_timestamps,
            );
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let mut open = None;
        let mut edit = None;
        let mut delete = None;
        let mut create = false;
        let mut macro_create = false;
        let mut macro_edit = None;
        let mut macro_delete = None;
        let mut macro_send = None;
        let mut macro_loop = None;

        ui.add_space(12.0);
        let list_height = ((ui.available_height() - 104.0) / 2.0).max(100.0);
        if section_header(ui, "连接配置", self.profiles.len()) {
            create = true;
        }

        egui::ScrollArea::vertical()
            .id_salt("profile-list")
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(2.0);
                for profile in &self.profiles {
                    let tab = self
                        .tabs
                        .iter()
                        .find(|tab| tab.profile.id == profile.id);
                    let connected = tab
                        .map(|tab| tab.session.is_some())
                        .unwrap_or(false);
                    let opened = tab.is_some();
                    let (clicked, edit_clicked, delete_clicked) =
                        profile_card(ui, profile, connected, opened);
                    if edit_clicked {
                        edit = Some(profile.id.clone());
                    } else if delete_clicked {
                        delete = Some(profile.id.clone());
                    } else if clicked {
                        open = Some(profile.id.clone());
                    }
                }
                if self.profiles.is_empty() {
                    empty_hint(ui, "还没有连接配置");
                }
            });

        if section_header(ui, "快捷发送", self.macros.len()) {
            macro_create = true;
        }
        egui::ScrollArea::vertical()
            .id_salt("macro-list")
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(2.0);
                for (index, item) in self.macros.iter().enumerate() {
                    let looping = self.looping_macro.as_deref() == Some(item.id.as_str());
                    let (send, edit_clicked, delete_clicked, loop_clicked) =
                        macro_card(ui, item, looping);
                    if edit_clicked {
                        macro_edit = Some(item.id.clone());
                    } else if delete_clicked {
                        macro_delete = Some(item.id.clone());
                    } else if loop_clicked {
                        macro_loop = Some(item.id.clone());
                    } else if send {
                        macro_send = Some(index);
                    }
                }
                if self.macros.is_empty() {
                    empty_hint(ui, "还没有快捷命令");
                }
            });

        if create {
            let id = self.new_profile_id();
            self.dialog.open_new(&self.ports, id);
        }
        if let Some(id) = edit {
            if let Some(profile) =
                self.profiles.iter().find(|item| item.id == id).cloned()
            {
                self.dialog.open_edit(&profile);
            }
        }
        if let Some(id) = delete {
            self.delete_profile(&id);
        }
        if let Some(id) = open {
            if let Some(profile) =
                self.profiles.iter().find(|item| item.id == id).cloned()
            {
                self.open_profile(profile);
            }
        }
        if macro_create {
            let id = self.new_macro_id();
            self.macro_dialog.open_new(id);
        }
        if let Some(id) = macro_edit {
            if let Some(item) =
                self.macros.iter().find(|item| item.id == id).cloned()
            {
                self.macro_dialog.open_edit(&item);
            }
        }
        if let Some(id) = macro_delete {
            self.delete_macro(&id);
        }
        if let Some(id) = macro_loop {
            if self.looping_macro.as_deref() == Some(id.as_str()) {
                self.stop_loop();
            } else {
                self.start_loop(&id);
            }
        }
        if let Some(index) = macro_send {
            self.send_macro(index);
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        let tab = self.tabs.get(self.active);
        let connected = tab.map(|tab| tab.session.is_some()).unwrap_or(false);
        ui.horizontal_centered(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            let color = if connected {
                theme::accent()
            } else {
                theme::muted()
            };
            ui.painter().circle_filled(rect.center(), 3.0, color);

            let text = match tab {
                Some(tab) if !tab.profile.port_name.is_empty() => format!(
                    "{}{}",
                    status_target(&tab.profile),
                    if connected { "" } else { "（已断开）" }
                ),
                _ => "未连接".to_string(),
            };
            let text_color = if connected {
                theme::accent()
            } else {
                theme::text_dim()
            };
            ui.label(
                RichText::new(text)
                    .size(11.5)
                    .monospace()
                    .color(text_color),
            );

            ui.label(
                RichText::new("|")
                    .size(11.5)
                    .monospace()
                    .color(theme::muted()),
            );
            let (rx, tx) = tab
                .and_then(|tab| tab.session.as_ref())
                .map(|session| session.counters())
                .unwrap_or((0, 0));
            ui.label(
                RichText::new(format!(
                    "RX {}  TX {}",
                    format_bytes(rx),
                    format_bytes(tx)
                ))
                .size(11.5)
                .monospace()
                .color(theme::text_faint()),
            );

            if let Some(tab) = tab {
                ui.label(
                    RichText::new("|")
                        .size(11.5)
                        .monospace()
                        .color(theme::muted()),
                );
                ui.label(
                    RichText::new(format!(
                        "行数 {} / {}",
                        tab.terminal.history_len(),
                        self.settings.max_lines
                    ))
                    .size(11.5)
                    .monospace()
                    .color(theme::text_faint()),
                );
                let saving_log = tab
                    .session
                    .as_ref()
                    .map(|session| session.is_recording())
                    .unwrap_or(false);
                if saving_log {
                    ui.label(
                        RichText::new("|")
                            .size(11.5)
                            .monospace()
                            .color(theme::muted()),
                    );
                    ui.label(
                        RichText::new("● 正在保存日志...")
                            .size(11.5)
                            .monospace()
                            .color(theme::amber()),
                    );
                }
                if let Some(error) = &tab.error {
                    ui.label(
                        RichText::new("|")
                            .size(11.5)
                            .monospace()
                            .color(theme::muted()),
                    );
                    ui.label(RichText::new(error).size(11.5).color(theme::red()));
                }
            }

            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!("{} 个会话", self.tabs.len()))
                            .size(11.5)
                            .monospace()
                            .color(theme::text_faint()),
                    );
                    ui.label(
                        RichText::new("|")
                            .size(11.5)
                            .monospace()
                            .color(theme::muted()),
                    );
                    ui.label(
                        RichText::new(format!("内存 {:.0} MB", self.mem_mb))
                            .size(11.5)
                            .monospace()
                            .color(theme::text_faint()),
                    );
                },
            );
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for tab in &mut self.tabs {
            tab.poll(ctx);
        }

        let auth_open = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.pending_ask.is_some());
        let dialog_open = self.dialog.open
            || self.settings_dialog.open
            || self.macro_dialog.open
            || auth_open;
        let search_pressed = shortcut_pressed(
            ctx,
            &self.settings.shortcut_search,
            "Ctrl+F",
        );
        let focus_send_pressed = shortcut_pressed(
            ctx,
            &self.settings.shortcut_focus_send,
            "Alt+S",
        );
        let clear_pressed = shortcut_pressed(
            ctx,
            &self.settings.shortcut_clear,
            "Ctrl+Shift+L",
        );
        if focus_send_pressed && !dialog_open {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.send_focus = true;
            }
        }
        if clear_pressed && !dialog_open {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.pending_text.clear();
                tab.terminal.clear(ctx);
            }
        }
        if !dialog_open {
            if let Some(index) = macro_shortcut(ctx) {
                if index < self.macros.len() {
                    self.send_macro(index);
                }
            }
        }
        self.tick_loop(ctx);

        let active = self.active;
        let has_tab = !self.tabs.is_empty();
        if has_tab && !dialog_open {
            self.tabs[active].handle_search_keys(ctx, search_pressed);
            if !self.tabs[active].search.query.is_empty()
                && !self.tabs[active].search.needs_refresh()
                && self.tabs[active].search.growth_ready()
                && self.tabs[active]
                    .search
                    .out_of_date(self.tabs[active].terminal.history())
            {
                self.tabs[active].refresh_search(ctx, false);
            }
            if self.tabs[active].search.needs_refresh()
                && self.tabs[active].search.ready()
            {
                self.tabs[active].refresh_search(ctx, true);
            }
        }

        if self.last_mem.elapsed() >= Duration::from_millis(500) {
            self.mem_mb = process_memory_mb();
            self.last_mem = Instant::now();
        }

        egui::TopBottomPanel::bottom("status")
            .exact_height(STATUS_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(theme::panel())
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ctx, |ui| {
                top_line(ui);
                self.status_bar(ui);
            });

        let sidebar = egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(self.sidebar_width)
            .min_width(SIDEBAR_MIN)
            .max_width(SIDEBAR_MAX)
            .frame(egui::Frame::new().fill(theme::sidebar()))
            .show(ctx, |ui| {
                self.sidebar(ui);
            });
        let width = sidebar.response.rect.width();
        if (width - self.sidebar_width).abs() > 0.5 {
            self.sidebar_width = width;
            self.settings.sidebar_width = width.round() as u32;
            if !ctx.input(|input| input.pointer.any_down()) {
                self.save_settings();
            }
        }

        egui::TopBottomPanel::top("tabs")
            .exact_height(TAB_HEIGHT)
            .frame(egui::Frame::new().fill(theme::app()))
            .show(ctx, |ui| {
                self.tabs_bar(ui);
            });

        if !self.tabs.is_empty() {
            egui::TopBottomPanel::top("toolbar")
                .exact_height(TOOLBAR_HEIGHT)
                .frame(
                    egui::Frame::new()
                        .fill(theme::panel())
                        .inner_margin(egui::Margin::symmetric(12, 0)),
                )
                .show(ctx, |ui| {
                    self.toolbar(ui);
                });

            egui::TopBottomPanel::bottom("sendbar")
                .exact_height(SENDBAR_HEIGHT)
                .frame(
                    egui::Frame::new()
                        .fill(theme::panel())
                        .inner_margin(egui::Margin::symmetric(10, 0)),
                )
                .show(ctx, |ui| {
                    top_line(ui);
                    let index = self.active;
                    self.tabs[index].send_bar(ui);
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::app()))
            .show(ctx, |ui| {
                if self.tabs.is_empty() {
                    let mut create = false;
                    ui.vertical_centered(|ui| {
                        ui.add_space(
                            ((ui.available_height() - 150.0) / 2.0).max(0.0),
                        );
                        ui.label(
                            RichText::new("还没有打开的连接")
                                .size(16.0)
                                .color(theme::text()),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("在左侧选择连接配置，或新建一个")
                                .size(13.0)
                                .color(theme::text_faint()),
                        );
                        ui.add_space(18.0);
                        let button = egui::Button::new(
                            RichText::new("+ 新建连接配置")
                                .size(13.5)
                                .color(theme::accent_fg()),
                        )
                        .fill(theme::accent())
                        .corner_radius(8.0)
                        .min_size(egui::vec2(168.0, 36.0));
                        if ui.add(button).clicked() {
                            create = true;
                        }
                    });
                    if create {
                        let id = self.new_profile_id();
                        self.dialog.open_new(&self.ports, id);
                    }
                } else {
                    let index = self.active;
                    let modal_open = dialog_open;
                    let record_root = self.record_dir();
                    let tab = &mut self.tabs[index];
                    let log_dir = tab.session.as_ref().map(|session| {
                        session
                            .recording_info()
                            .map(|info| PathBuf::from(info.dir))
                            .unwrap_or_else(|| record_root.clone())
                    });
                    let capture = modal_open || focus_send_pressed || clear_pressed;
                    let clear_shortcut =
                        if self.settings.shortcut_clear.trim().is_empty() {
                            "Ctrl+Shift+L"
                        } else {
                            self.settings.shortcut_clear.as_str()
                        };
                    let highlighter = if self.settings.enhance
                        && !self.highlighter.is_empty()
                    {
                        Some(&self.highlighter)
                    } else {
                        None
                    };
                    let view = terminal::View {
                        capture_keys: capture,
                        blocked: egui::Rect::NOTHING,
                        matches: &tab.search.matches,
                        current_match: tab.search.current_index(),
                        search_query: &tab.search.query,
                        case_sensitive: tab.search.case_sensitive,
                        use_regex: tab.search.use_regex,
                        timestamps: self.settings.timestamps,
                        right_click: terminal::RightClick::from_setting(
                            &self.settings.right_click,
                        ),
                        clear_shortcut,
                        log_dir: log_dir.as_deref(),
                        highlighter,
                    };
                    let input = tab.terminal.show(ui, &view);
                    tab.send(&input);
                    let (columns, lines) = tab.terminal.term_size();
                    if tab.last_pty_size != Some((columns, lines)) {
                        tab.last_pty_size = Some((columns, lines));
                        if let Some(session) = tab.session.as_mut() {
                            session.resize(columns, lines);
                        }
                    }
                }
            });

        let result = self.dialog.show(ctx, &self.ports);
        if result.refresh_ports {
            self.refresh_ports();
        }
        if let Some(profile) = result.save {
            self.save_profile(profile);
        }

        let settings_actions = self.settings_dialog.show(ctx, &mut self.settings);
        self.apply_settings_actions(settings_actions, ctx);

        let macro_result = self.macro_dialog.show(ctx);
        if let Some(item) = macro_result.save {
            self.save_macro(item);
        }

        self.show_auth(ctx);

        if let Some(changed_at) = self.settings_dirty {
            let delay = Duration::from_millis(300);
            if changed_at.elapsed() >= delay {
                self.save_settings();
                self.settings_dirty = None;
            } else {
                ctx.request_repaint_after(delay - changed_at.elapsed());
            }
        }
    }
}

impl App {
    fn show_auth(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(ask) = tab.pending_ask.as_ref() else {
            return;
        };
        let Some(reply) = tab.auth.show(ctx, ask) else {
            return;
        };
        let Some(ask) = tab.pending_ask.take() else {
            return;
        };
        reply_ask(ask, reply);
    }

    fn apply_settings_actions(
        &mut self,
        actions: settings_dialog::Actions,
        ctx: &egui::Context,
    ) {
        if actions.save {
            self.settings_dirty = Some(Instant::now());
        }
        if actions.closed {
            self.save_settings();
            self.settings_dirty = None;
        }
        if actions.theme {
            theme::set_mode(theme::Mode::from_setting(&self.settings.theme));
            theme::apply(ctx);
            for tab in &mut self.tabs {
                tab.terminal.refresh_theme();
            }
            ctx.request_repaint();
        }
        if actions.font_size {
            let size = self.settings.font_size.max(6) as f32;
            for tab in &mut self.tabs {
                tab.terminal.set_font_size(size);
            }
        }
        if actions.font_family {
            theme::set_terminal_font(&self.settings.font_family);
            theme::install_fonts(ctx);
            for tab in &mut self.tabs {
                tab.terminal.refresh_fonts();
            }
            ctx.request_repaint();
        }
        if actions.history_capacity {
            let capacity = self.settings.max_lines;
            for tab in &mut self.tabs {
                tab.terminal.set_history_capacity(capacity);
            }
        }
        if actions.auto_copy {
            let auto_copy = self.settings.auto_copy;
            for tab in &mut self.tabs {
                tab.terminal.set_auto_copy(auto_copy);
            }
        }
        if actions.highlight_rules {
            let rules = match self.settings.highlight_rules.as_deref() {
                Some(rules) => rules.to_vec(),
                None => highlight::default_rules(),
            };
            self.highlighter = highlight::Highlighter::new(&rules);
            for tab in &mut self.tabs {
                tab.terminal.clear_galley_cache();
            }
            ctx.request_repaint();
        }
    }
}

/// 旧版字体取值：maple 为内置字体，system 为 Consolas
fn normalize_font_family(value: &mut String) {
    match value.as_str() {
        "maple" => value.clear(),
        "system" => *value = "Consolas".to_string(),
        _ => {}
    }
}

fn reply_ask(ask: shell_core::Ask, reply: auth_dialog::Reply) {
    use auth_dialog::Reply;
    use shell_core::Ask;

    match (ask, reply) {
        (Ask::HostKey { reply: tx, .. }, Reply::HostKey(value)) => {
            let _ = tx.send(value);
        }
        (Ask::Passphrase { reply: tx, .. }, Reply::Passphrase(Some(value))) => {
            let _ = tx.send(value);
        }
        (Ask::Password { reply: tx, .. }, Reply::Password(Some(value))) => {
            let _ = tx.send(value);
        }
        _ => {}
    }
}

fn shortcut_pressed(ctx: &egui::Context, text: &str, default: &str) -> bool {
    let Some(shortcut) =
        Shortcut::parse(text).or_else(|| Shortcut::parse(default))
    else {
        return false;
    };
    ctx.input(|input| {
        input
            .events
            .iter()
            .any(|event| shortcut.matches_event(event))
    })
}

fn tab_item(
    ui: &mut egui::Ui,
    index: usize,
    tab: &Tab,
    active: bool,
) -> (bool, bool) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(TAB_WIDTH, TAB_HEIGHT),
        egui::Sense::click(),
    );
    let painter = ui.painter();
    let top_round = egui::CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    if active {
        painter.rect_filled(rect, top_round, theme::elevated());
    } else if response.hovered() {
        painter.rect_filled(rect, top_round, theme::hover());
    }
    painter.vline(
        rect.right() - 0.5,
        rect.y_range(),
        Stroke::new(1.0_f32, theme::line()),
    );

    let dot = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::vec2(7.0, 7.0),
    );
    let dot_color = if tab.session.is_some() {
        if active {
            theme::sky()
        } else {
            theme::accent()
        }
    } else {
        theme::muted()
    };
    painter.circle_filled(dot.center(), 3.5, dot_color);

    let text = format!("{}. {}", index + 1, tab.title());
    let clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 30.0, rect.top()),
        egui::pos2(rect.right() - 30.0, rect.bottom()),
    );
    painter.with_clip_rect(clip).text(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::monospace(12.5),
        if active {
            theme::text()
        } else {
            theme::text_faint()
        },
    );

    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 18.0, rect.center().y),
        egui::vec2(22.0, 22.0),
    );
    let close = ui.interact(
        close_rect,
        ui.id().with(("tab-close", tab.id)),
        egui::Sense::click(),
    );
    if close.hovered() {
        ui.painter()
            .rect_filled(close_rect, 5.0, theme::hover_strong());
    }
    if active || response.hovered() || close.hovered() {
        ui.painter().text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            FontId::proportional(14.5),
            if close.hovered() {
                theme::red()
            } else {
                theme::text_faint()
            },
        );
    }
    if close.clicked() {
        return (false, true);
    }
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 2.5),
                rect.max,
            ),
            0.0,
            theme::sky(),
        );
    }
    (response.clicked(), false)
}

fn plus_button(ui: &mut egui::Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(44.0, TAB_HEIGHT),
        egui::Sense::click(),
    );
    let button = rect.shrink(5.0);
    if response.hovered() {
        ui.painter().rect_filled(button, 6.0, theme::hover());
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "+",
        FontId::proportional(17.0),
        theme::text_faint(),
    );
    response.clicked()
}

fn section_header(ui: &mut egui::Ui, title: &str, count: usize) -> bool {
    let mut add = false;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 38.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(14.0);
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .color(theme::text_dim()),
            );
            let pill = egui::Frame::new()
                .fill(theme::card())
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(6, 1));
            pill.show(ui, |ui| {
                ui.label(
                    RichText::new(count.to_string())
                        .size(11.0)
                        .monospace()
                        .color(theme::text_faint()),
                );
            });
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(10.0);
                    let text = RichText::new("+").size(16.0).color(theme::text_faint());
                    if ui
                        .add(
                            egui::Button::new(text)
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(egui::vec2(26.0, 26.0)),
                        )
                        .on_hover_text("新增")
                        .clicked()
                    {
                        add = true;
                    }
                },
            );
        },
    );
    add
}

fn settings_button(ui: &mut egui::Ui, hint: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::hover());
    }
    let color = if response.hovered() {
        theme::text()
    } else {
        theme::text_faint()
    };
    let stroke = Stroke::new(1.4_f32, color);
    let center = rect.center();
    for (index, knob) in [-3.4_f32, 2.6, -0.6].into_iter().enumerate() {
        let y = center.y - 4.4 + index as f32 * 4.4;
        ui.painter().line_segment(
            [
                egui::pos2(center.x - 6.0, y),
                egui::pos2(center.x + 6.0, y),
            ],
            stroke,
        );
        ui.painter()
            .circle_filled(egui::pos2(center.x + knob, y), 1.9, color);
    }
    response.on_hover_text(hint).clicked()
}

const CARD_ICON: f32 = 18.0;

#[derive(Clone, Copy)]
enum CardAction {
    Edit,
    Delete,
}

fn card_icon_button(ui: &mut egui::Ui, action: CardAction, hint: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(CARD_ICON, CARD_ICON),
        egui::Sense::click(),
    );
    let color = if response.hovered() {
        theme::text()
    } else {
        theme::muted()
    };
    let stroke = Stroke::new(1.2_f32, color);
    let painter = ui.painter();
    let center = rect.center();
    match action {
        CardAction::Edit => {
            let tip = egui::pos2(center.x - 4.4, center.y + 4.4);
            let start = egui::pos2(center.x - 2.4, center.y + 2.4);
            let end = egui::pos2(center.x + 3.8, center.y - 3.8);
            let offset = egui::vec2(1.5, 1.5);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    start + offset,
                    end + offset,
                    end - offset,
                    start - offset,
                ],
                color,
                Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![tip, start + offset, start - offset],
                color,
                Stroke::NONE,
            ));
        }
        CardAction::Delete => {
            let top = center.y - 4.2;
            painter.line_segment(
                [
                    egui::pos2(center.x - 4.2, top),
                    egui::pos2(center.x + 4.2, top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 1.6, top - 1.6),
                    egui::pos2(center.x + 1.6, top - 1.6),
                ],
                stroke,
            );
            painter.rect_stroke(
                egui::Rect::from_min_max(
                    egui::pos2(center.x - 3.2, top + 1.2),
                    egui::pos2(center.x + 3.2, center.y + 4.6),
                ),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 1.2, top + 2.6),
                    egui::pos2(center.x - 1.2, center.y + 3.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x + 1.2, top + 2.6),
                    egui::pos2(center.x + 1.2, center.y + 3.0),
                ],
                stroke,
            );
        }
    }
    response.on_hover_text(hint).clicked()
}

fn profile_card(
    ui: &mut egui::Ui,
    profile: &Profile,
    connected: bool,
    opened: bool,
) -> (bool, bool, bool) {
    let mut open = false;
    let mut edit = false;
    let mut delete = false;
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(12, 4));
    let bg = ui.painter().add(egui::Shape::Noop);
    let frame_response = ui
        .push_id(("profile-card", &profile.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    let (badge, badge_color) = kind_badge(profile);
                    ui.label(
                        RichText::new(badge)
                            .size(9.0)
                            .monospace()
                            .color(badge_color),
                    );
                    let name = ui.add(
                        egui::Label::new(
                            RichText::new(if profile.name.is_empty() {
                                profile.port_name.as_str()
                            } else {
                                profile.name.as_str()
                            })
                            .size(13.0)
                            .color(theme::text()),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if name.clicked() {
                        open = true;
                    }
                    if connected {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(8.0, 8.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().circle_filled(
                            rect.center(),
                            3.5,
                            theme::accent(),
                        );
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if card_icon_button(ui, CardAction::Delete, "删除配置") {
                                delete = true;
                            }
                            if card_icon_button(ui, CardAction::Edit, "编辑配置") {
                                edit = true;
                            }
                        },
                    );
                });
                let details = ui.add(
                    egui::Label::new(
                        RichText::new(profile_subtitle(profile))
                            .size(11.0)
                            .monospace()
                            .color(theme::text_faint()),
                    )
                    .truncate()
                    .sense(egui::Sense::click()),
                );
                if details.clicked() {
                    open = true;
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;

    let (fill, stroke_color) = if opened {
        (theme::accent_tint(), theme::accent_stroke())
    } else if frame_response.hovered() {
        (theme::card_hover(), theme::line())
    } else {
        (theme::card(), theme::line_soft())
    };
    ui.painter().set(
        bg,
        egui::epaint::RectShape::new(
            frame_response.rect,
            8.0,
            fill,
            Stroke::new(1.0_f32, stroke_color),
            egui::StrokeKind::Inside,
        ),
    );

    if !edit && !delete {
        let clicked = open
            || (frame_response.hovered()
                && ui.input(|input| input.pointer.primary_clicked()));
        return (clicked, false, false);
    }
    (false, edit, delete)
}

fn macro_card(
    ui: &mut egui::Ui,
    item: &Macro,
    looping: bool,
) -> (bool, bool, bool, bool) {
    let mut send = false;
    let mut edit = false;
    let mut delete = false;
    let mut toggle_loop = false;
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(12, 4));
    let bg = ui.painter().add(egui::Shape::Noop);
    let frame_response = ui
        .push_id(("macro-card", &item.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    let name = ui.add(
                        egui::Label::new(
                            RichText::new(&item.name)
                                .size(13.0)
                                .color(theme::text()),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if name.clicked() {
                        send = true;
                    }
                    let (label, color) = if item.format == "hex" {
                        ("HEX", theme::amber())
                    } else {
                        ("TEXT", theme::muted())
                    };
                    ui.label(RichText::new(label).size(10.5).color(color));
                    if let Some(ms) = item.loop_ms {
                        ui.label(
                            RichText::new(format!("{ms}ms"))
                                .size(10.5)
                                .color(theme::sky()),
                        );
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if card_icon_button(ui, CardAction::Delete, "删除命令") {
                                delete = true;
                            }
                            if card_icon_button(ui, CardAction::Edit, "编辑命令") {
                                edit = true;
                            }
                            if item.loop_ms.is_some()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(if looping {
                                                "停止"
                                            } else {
                                                "循环"
                                            })
                                            .size(11.5)
                                            .color(if looping {
                                                theme::sky()
                                            } else {
                                                theme::text_faint()
                                            }),
                                        )
                                        .small()
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                    )
                                    .on_hover_text(if looping {
                                        "停止循环"
                                    } else {
                                        "循环发送"
                                    })
                                    .clicked()
                            {
                                toggle_loop = true;
                            }
                        },
                    );
                });
                let preview: String = item
                    .payload
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let preview: String = preview.chars().take(60).collect();
                let preview = ui.add(
                    egui::Label::new(
                        RichText::new(preview)
                            .size(11.0)
                            .monospace()
                            .color(theme::text_faint()),
                    )
                    .truncate()
                    .sense(egui::Sense::click()),
                );
                if preview.clicked() {
                    send = true;
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;

    let (fill, stroke_color) = if looping {
        (theme::sky_tint(), theme::sky_stroke())
    } else if frame_response.hovered() {
        (theme::card_hover(), theme::line())
    } else {
        (theme::card(), theme::line_soft())
    };
    ui.painter().set(
        bg,
        egui::epaint::RectShape::new(
            frame_response.rect,
            8.0,
            fill,
            Stroke::new(1.0_f32, stroke_color),
            egui::StrokeKind::Inside,
        ),
    );

    if !edit && !delete && !toggle_loop {
        let clicked = send
            || (frame_response.hovered()
                && ui.input(|input| input.pointer.primary_clicked()));
        return (clicked, false, false, false);
    }
    (false, edit, delete, toggle_loop)
}

fn empty_hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).size(12.5).color(theme::text_faint()));
    });
}

fn macro_bytes(item: &Macro) -> Result<Vec<u8>, String> {
    if item.format == "hex" {
        return serial_core::parse_hex(&item.payload);
    }
    let mut bytes = item.payload.as_bytes().to_vec();
    match item.append.as_str() {
        "crlf" => bytes.extend_from_slice(b"\r\n"),
        "cr" => bytes.push(b'\r'),
        "lf" => bytes.push(b'\n'),
        _ => {}
    }
    Ok(bytes)
}

fn macro_shortcut(ctx: &egui::Context) -> Option<usize> {
    ctx.input(|input| {
        input.events.iter().find_map(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return None;
            };
            if !modifiers.ctrl || modifiers.alt || modifiers.shift {
                return None;
            }
            match key {
                egui::Key::Num1 => Some(0),
                egui::Key::Num2 => Some(1),
                egui::Key::Num3 => Some(2),
                egui::Key::Num4 => Some(3),
                egui::Key::Num5 => Some(4),
                egui::Key::Num6 => Some(5),
                egui::Key::Num7 => Some(6),
                egui::Key::Num8 => Some(7),
                egui::Key::Num9 => Some(8),
                _ => None,
            }
        })
    })
}

fn search_button(
    ui: &mut egui::Ui,
    symbol: &str,
    active: bool,
    hint: &str,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let fill = if active {
        theme::accent_tint()
    } else if response.hovered() {
        theme::hover()
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 6.0, fill);
    }
    let color = if active {
        theme::accent()
    } else {
        theme::text_faint()
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        symbol,
        FontId::new(12.5, egui::FontFamily::Proportional),
        color,
    );
    response.on_hover_text(hint)
}

fn toolbar_toggle(ui: &mut egui::Ui, on: bool, label: &str) -> bool {
    let text = RichText::new(label)
        .size(12.5)
        .color(if on { theme::accent() } else { theme::text_faint() });
    let fill = if on {
        theme::accent_tint()
    } else {
        Color32::TRANSPARENT
    };
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(4.0),
    )
    .clicked()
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

fn shell_label(profile: &Profile) -> String {
    let options = profile.shell.clone().unwrap_or_default();
    match options.program.as_str() {
        "powershell" => "Windows PowerShell".into(),
        "wsl" => {
            let distro = options.distro.trim();
            if distro.is_empty() {
                "WSL".into()
            } else {
                format!("WSL {distro}")
            }
        }
        _ => "PowerShell 7".into(),
    }
}

fn status_target(profile: &Profile) -> String {
    match profile.kind.as_str() {
        "shell" => format!("本地终端 · {}", shell_label(profile)),
        "ssh" => format!("SSH · {}", profile.port_name),
        _ => format!("{} @ {}", profile.port_name, profile.baud_rate),
    }
}

fn profile_subtitle(profile: &Profile) -> String {
    match profile.kind.as_str() {
        "shell" => format!("本地终端 · {}", shell_label(profile)),
        "ssh" => format!("SSH · {}", profile.port_name),
        _ => format!(
            "{} · {} · {}{}{}",
            if profile.port_name.is_empty() {
                "未选择端口"
            } else {
                profile.port_name.as_str()
            },
            profile.baud_rate,
            profile.data_bits,
            parity_letter(&profile.parity),
            profile.stop_bits
        ),
    }
}

fn kind_badge(profile: &Profile) -> (&'static str, egui::Color32) {
    match profile.kind.as_str() {
        "shell" => ("SH", theme::amber()),
        "ssh" => ("SSH", theme::sky()),
        _ => ("COM", theme::accent()),
    }
}

fn parity_letter(value: &str) -> &'static str {
    match value {
        "odd" => "O",
        "even" => "E",
        _ => "N",
    }
}

fn format_bytes(value: u64) -> String {
    if value >= 1_048_576 {
        format!("{:.1} MB", value as f64 / 1_048_576.0)
    } else if value >= 1024 {
        format!("{:.1} KB", value as f64 / 1024.0)
    } else {
        format!("{value} B")
    }
}

fn top_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter()
        .hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::line()));
}

fn bottom_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, theme::line()),
    );
}

fn auto_demo() -> bool {
    std::env::args().any(|arg| arg == "--demo")
}

#[cfg(windows)]
fn process_memory_mb() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        ) != 0
        {
            counters.PrivateWorkingSetSize as f64 / 1048576.0
        } else {
            0.0
        }
    }
}

#[cfg(not(windows))]
fn process_memory_mb() -> f64 {
    0.0
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_title("SerialTool"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "serialtool-native",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
