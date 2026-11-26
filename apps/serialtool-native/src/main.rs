mod dialogs;
mod highlight;
mod history;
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
    list_ports, PortInfo, Profile, Session, SessionEvent, SessionWaker,
};

use dialogs::ProfileDialog;
use settings_dialog::SettingsDialog;
use shortcut::Shortcut;

const MAX_FEED_BYTES: usize = 256 * 1024;
const TAB_WIDTH: f32 = 176.0;
const TAB_HEIGHT: f32 = 36.0;
const TOOLBAR_HEIGHT: f32 = 36.0;
const SENDBAR_HEIGHT: f32 = 48.0;
const STATUS_HEIGHT: f32 = 28.0;

const SIDEBAR_DEFAULT: f32 = 290.0;
const SIDEBAR_MIN: f32 = 240.0;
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

/// 一个会话标签：连接配置、终端、串口会话与搜索状态都相互独立。
struct Tab {
    id: u64,
    profile: Profile,
    terminal: terminal::TerminalView,
    session: Option<Session>,
    error: Option<String>,
    pending_text: String,
    search: search::SearchState,
    search_open: bool,
    search_focus: bool,
    close_search_after: bool,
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
            session: None,
            error: None,
            pending_text: String::new(),
            search: search::SearchState::new(),
            search_open: false,
            search_focus: false,
            close_search_after: false,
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
        let prefix = if self.terminal.history_len() == 0 {
            ""
        } else {
            "\r\n"
        };
        self.terminal
            .feed(ctx, format!("{prefix}\x1b[90m{text}\x1b[0m\r\n").as_bytes());
    }

    fn connect(&mut self, ctx: &egui::Context) {
        if self.session.is_some() || self.profile.port_name.is_empty() {
            return;
        }
        self.error = None;
        let waker_ctx = ctx.clone();
        let waker: SessionWaker = Arc::new(move || waker_ctx.request_repaint());
        match Session::open_with_waker(self.id, &self.profile, Some(waker)) {
            Ok(session) => {
                self.pending_text.clear();
                self.session = Some(session);
                let text = format!(
                    "· 已连接 {} @ {} 波特",
                    self.profile.port_name, self.profile.baud_rate
                );
                self.marker(ctx, &text);
            }
            Err(err) => {
                self.error = Some(err);
            }
        }
    }

    fn disconnect(&mut self, ctx: &egui::Context) {
        if let Some(mut session) = self.session.take() {
            session.disconnect();
            while let Some(event) = session.try_recv() {
                if let SessionEvent::Data { text } = event {
                    self.pending_text.push_str(&text);
                }
            }
            self.marker(ctx, "· 已断开（端口已关闭，可再次连接）");
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut closed: Option<Option<String>> = None;
        if let Some(session) = &self.session {
            while let Ok(event) = session.events().try_recv() {
                match event {
                    SessionEvent::Data { text } => self.pending_text.push_str(&text),
                    SessionEvent::Closed { message, error } => {
                        closed = Some(message.or_else(|| {
                            if error {
                                Some("连接已断开".into())
                            } else {
                                None
                            }
                        }));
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
            self.error = message;
            self.marker(ctx, "· 连接已断开");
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
                    marker_text = Some(format!("· 已停止录制 → {}", info.dir));
                }
            } else {
                match session.start_recording(dir, mode, timestamps) {
                    Ok(info) => {
                        marker_text = Some(format!("· 开始录制 → {}", info.dir));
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
        let bytes = match self.send_format {
            SendFormat::Text => {
                if text.is_empty() {
                    return;
                }
                let mut bytes = text.clone().into_bytes();
                match self.send_append {
                    AppendMode::None => {}
                    AppendMode::Crlf => bytes.extend_from_slice(b"\r\n"),
                    AppendMode::Cr => bytes.push(b'\r'),
                    AppendMode::Lf => bytes.push(b'\n'),
                }
                bytes
            }
            SendFormat::Hex => match serial_core::parse_hex(&text) {
                Ok(bytes) => bytes,
                Err(err) => {
                    self.error = Some(err);
                    return;
                }
            },
        };
        if bytes.is_empty() {
            return;
        }
        if self.session.is_none() {
            return;
        }
        self.error = None;
        self.send(&bytes);
        self.send_history.retain(|item| item != &text);
        self.send_history.insert(0, text);
        self.send_history.truncate(100);
        self.send_cursor = -1;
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
            self.search_open = true;
            self.search_focus = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
            ctx.request_repaint();
        }

        if !self.search_open {
            return;
        }
        let composing = ctx.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        });
        if !composing && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.close_search_after = true;
        }
    }

    fn close_search(&mut self, focus: bool, ctx: &egui::Context) {
        self.search_open = false;
        self.search_focus = false;
        self.search.reset();
        if focus {
            self.terminal.request_focus();
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
        }
        ctx.request_repaint();
    }

    fn refresh_search(&mut self, ctx: &egui::Context) {
        let near = self.terminal.view_seq().unwrap_or(0);
        self.search.refresh(self.terminal.history(), near);
        if let Some(seq) = self.search.current_match().map(|item| item.seq) {
            self.terminal.focus_seq(seq);
        }
        ctx.request_repaint();
    }

    fn step_search(&mut self, ctx: &egui::Context, backwards: bool) {
        if self.search.needs_refresh() {
            self.refresh_search(ctx);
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
            let input_width = (ui.available_width() - 240.0).max(160.0);
            let response = ui.add_sized(
                [input_width, 28.0],
                egui::TextEdit::singleline(&mut self.send_text)
                    .font(egui::TextStyle::Monospace)
                    .hint_text(if connected {
                        "输入数据…"
                    } else {
                        "连接已关闭"
                    }),
            );
            if std::mem::take(&mut self.send_focus) {
                response.request_focus();
            }
            let focused = response.has_focus();
            let composing = ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Ime(_)))
            });
            if focused && !composing {
                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                let up = ui.input(|input| input.key_pressed(egui::Key::ArrowUp));
                let down = ui.input(|input| input.key_pressed(egui::Key::ArrowDown));
                let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                if enter {
                    self.send_current();
                } else if up {
                    self.history_step(1);
                } else if down {
                    self.history_step(-1);
                } else if escape {
                    self.terminal.request_focus();
                }
            }

            egui::ComboBox::from_id_salt("send-format")
                .width(68.0)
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
                    .width(84.0)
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
                RichText::new("发送").size(12.0).color(theme::ACCENT_FG),
            )
            .fill(theme::ACCENT)
            .corner_radius(4.0)
            .min_size(egui::vec2(64.0, 28.0));
            if ui.add_enabled(can_send, button).clicked() {
                self.send_current();
            }
        });
    }

    fn search_controls(&mut self, ui: &mut egui::Ui) {
        if !self.search_open {
            let text = RichText::new("搜索  Ctrl+F")
                .size(11.0)
                .color(theme::TEXT_FAINT);
            if ui
                .add(
                    egui::Button::new(text)
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                )
                .clicked()
            {
                self.search_open = true;
                self.search_focus = true;
            }
            return;
        }

        let response = ui.add_sized(
            [190.0, 24.0],
            egui::TextEdit::singleline(&mut self.search.query)
                .font(egui::TextStyle::Monospace)
                .hint_text("搜索终端内容…"),
        );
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

        if ui
            .selectable_label(self.search.case_sensitive, "Aa")
            .on_hover_text("区分大小写")
            .clicked()
        {
            self.search.case_sensitive = !self.search.case_sensitive;
            self.search.mark_changed();
        }
        let count = self.search.count_text();
        if !count.is_empty() {
            ui.label(
                RichText::new(count)
                    .size(10.0)
                    .monospace()
                    .color(theme::TEXT_FAINT),
            );
        }
        if ui.button("↑").on_hover_text("上一处").clicked() {
            self.step_search(ui.ctx(), true);
        }
        if ui.button("↓").on_hover_text("下一处").clicked() {
            self.step_search(ui.ctx(), false);
        }
        if ui.button("×").on_hover_text("关闭搜索").clicked() {
            self.close_search_after = true;
        }

        if response.has_focus() {
            let composing = ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Ime(_)))
            });
            if !composing {
                let (enter, shift) = ui.input(|input| {
                    (
                        input.key_pressed(egui::Key::Enter),
                        input.modifiers.shift,
                    )
                });
                if enter {
                    response.request_focus();
                    if self.search.needs_refresh() {
                        self.refresh_search(ui.ctx());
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
    frame_ms: f32,
    mem_mb: f64,
    last_mem: Instant,
    ctx: egui::Context,
    highlighter: highlight::Highlighter,
    settings: serial_core::Settings,
    settings_path: PathBuf,
    settings_dirty: Option<Instant>,
    dialog: ProfileDialog,
    settings_dialog: SettingsDialog,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);

        let paths = serial_core::storage::AppPaths::resolve();
        let settings = serial_core::storage::load_json(
            &paths.settings_file,
            serial_core::Settings::default(),
        );
        let profiles = serial_core::storage::load_json(&paths.profiles_file, Vec::new());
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
            frame_ms: 0.0,
            mem_mb: 0.0,
            last_mem: Instant::now(),
            ctx: cc.egui_ctx.clone(),
            highlighter,
            settings,
            settings_path: paths.settings_file.clone(),
            settings_dirty: None,
            dialog: ProfileDialog::new(),
            settings_dialog: SettingsDialog::new(),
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
        ui.horizontal_centered(|ui| {
            let list_width = (ui.available_width() - 76.0).max(80.0);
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
                    ui.add_space(12.0);
                    let text = if self.tabs.is_empty() {
                        "无会话".to_string()
                    } else {
                        format!("{} 个会话", self.tabs.len())
                    };
                    ui.label(
                        RichText::new(text)
                            .size(10.0)
                            .monospace()
                            .color(theme::TEXT_FAINT),
                    );
                },
            );
        });
        bottom_line(ui);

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
                ("断开", theme::RED_TINT, theme::RED_STROKE, theme::RED)
            } else {
                ("连接", theme::ACCENT_TINT, theme::ACCENT_STROKE, theme::ACCENT)
            };
            let button = egui::Button::new(RichText::new(label).size(11.0).color(color))
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, stroke))
                .corner_radius(6.0)
                .min_size(egui::vec2(64.0, 24.0));
            if ui.add(button).clicked() {
                toggle_connect = true;
            }

            let record_text = if recording { "停止录制" } else { "录制" };
            let record = egui::Button::new(
                RichText::new(record_text).size(11.0).color(theme::TEXT_DIM),
            )
            .fill(theme::HOVER)
            .stroke(Stroke::new(1.0_f32, theme::LINE))
            .corner_radius(6.0)
            .min_size(egui::vec2(72.0, 24.0));
            if ui.add_enabled(connected, record).clicked() {
                toggle_record = true;
            }

            ui.separator();

            self.tabs[index].search_controls(ui);

            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if toolbar_toggle(ui, false, "清空") {
                        clear = true;
                    }
                    if toolbar_toggle(ui, enhance, "高亮") {
                        toggle_enhance = true;
                    }
                    if toolbar_toggle(ui, timestamps, "时间戳") {
                        toggle_timestamps = true;
                    }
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
        let mut open_settings = false;

        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 40.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add_space(12.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 5.0, theme::ACCENT);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "ST",
                    FontId::new(9.0, egui::FontFamily::Proportional),
                    theme::ACCENT_FG,
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("SerialTool")
                        .size(12.0)
                        .color(theme::TEXT),
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.add_space(8.0);
                        let text = RichText::new("设置")
                            .size(11.0)
                            .color(theme::TEXT_FAINT);
                        if ui
                            .add(
                                egui::Button::new(text)
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                            )
                            .on_hover_text("设置")
                            .clicked()
                        {
                            open_settings = true;
                        }
                    },
                );
            },
        );
        if open_settings {
            self.settings_dialog.open(&self.settings);
        }
        let header_rect = ui.min_rect();
        ui.painter().hline(
            header_rect.x_range(),
            header_rect.bottom(),
            Stroke::new(1.0_f32, theme::LINE_SOFT),
        );

        ui.add_space(6.0);
        if section_header(ui, "连接配置", self.profiles.len()) {
            create = true;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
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
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("还没有连接配置")
                                .size(11.0)
                                .color(theme::TEXT_FAINT),
                        );
                    });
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
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        let tab = self.tabs.get(self.active);
        let connected = tab.map(|tab| tab.session.is_some()).unwrap_or(false);
        ui.horizontal_centered(|ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            let color = if connected {
                theme::ACCENT
            } else {
                theme::MUTED
            };
            ui.painter().circle_filled(rect.center(), 3.0, color);

            let text = match tab {
                Some(tab) if !tab.profile.port_name.is_empty() => format!(
                    "{} @ {}{}",
                    tab.profile.port_name,
                    tab.profile.baud_rate,
                    if connected { "" } else { "（已断开）" }
                ),
                _ => "未连接".to_string(),
            };
            let text_color = if connected {
                theme::ACCENT
            } else {
                theme::TEXT_DIM
            };
            ui.label(RichText::new(text).size(10.0).monospace().color(text_color));

            ui.label(
                RichText::new("|")
                    .size(10.0)
                    .monospace()
                    .color(theme::MUTED),
            );
            let (rx, tx) = tab
                .and_then(|tab| tab.session.as_ref())
                .map(|session| (session.counters.rx(), session.counters.tx()))
                .unwrap_or((0, 0));
            ui.label(
                RichText::new(format!(
                    "RX {}  TX {}",
                    format_bytes(rx),
                    format_bytes(tx)
                ))
                .size(10.0)
                .monospace()
                .color(theme::TEXT_FAINT),
            );

            if let Some(tab) = tab {
                ui.label(
                    RichText::new("|")
                        .size(10.0)
                        .monospace()
                        .color(theme::MUTED),
                );
                ui.label(
                    RichText::new(format!(
                        "行数 {} / {}",
                        tab.terminal.history_len(),
                        self.settings.max_lines
                    ))
                    .size(10.0)
                    .monospace()
                    .color(theme::TEXT_FAINT),
                );
                if let Some(error) = &tab.error {
                    ui.label(
                        RichText::new("|")
                            .size(10.0)
                            .monospace()
                            .color(theme::MUTED),
                    );
                    ui.label(RichText::new(error).size(10.0).color(theme::RED));
                }
            }

            if self.tabs.len() > 1 {
                ui.label(
                    RichText::new("|")
                        .size(10.0)
                        .monospace()
                        .color(theme::MUTED),
                );
                ui.label(
                    RichText::new(format!("会话 {}", self.tabs.len()))
                        .size(10.0)
                        .monospace()
                        .color(theme::TEXT_FAINT),
                );
            }

            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!(
                            "内存 {:.0} MB · 帧 {:.0} ms",
                            self.mem_mb, self.frame_ms
                        ))
                        .size(10.0)
                        .monospace()
                        .color(theme::TEXT_FAINT),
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

        let dialog_open = self.dialog.open || self.settings_dialog.open;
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
        if focus_send_pressed && !dialog_open {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.send_focus = true;
            }
        }

        let active = self.active;
        let has_tab = !self.tabs.is_empty();
        if has_tab && !dialog_open {
            self.tabs[active].handle_search_keys(ctx, search_pressed);
            if self.tabs[active].search_open
                && self.tabs[active].search.needs_refresh()
                && self.tabs[active].search.ready()
            {
                self.tabs[active].refresh_search(ctx);
            }
        }

        self.frame_ms = ctx.input(|input| input.stable_dt) * 1000.0;
        if self.last_mem.elapsed() >= Duration::from_millis(500) {
            self.mem_mb = process_memory_mb();
            self.last_mem = Instant::now();
        }

        egui::TopBottomPanel::bottom("status")
            .exact_height(STATUS_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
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
            .frame(egui::Frame::new().fill(theme::SIDEBAR))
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
            .frame(egui::Frame::new().fill(theme::APP))
            .show(ctx, |ui| {
                self.tabs_bar(ui);
            });

        if !self.tabs.is_empty() {
            egui::TopBottomPanel::top("toolbar")
                .exact_height(TOOLBAR_HEIGHT)
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .inner_margin(egui::Margin::symmetric(12, 0)),
                )
                .show(ctx, |ui| {
                    self.toolbar(ui);
                });

            egui::TopBottomPanel::bottom("sendbar")
                .exact_height(SENDBAR_HEIGHT)
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .inner_margin(egui::Margin::symmetric(12, 0)),
                )
                .show(ctx, |ui| {
                    top_line(ui);
                    let index = self.active;
                    self.tabs[index].send_bar(ui);
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::APP))
            .show(ctx, |ui| {
                if self.tabs.is_empty() {
                    let mut create = false;
                    ui.vertical_centered(|ui| {
                        ui.add_space(
                            ((ui.available_height() - 110.0) / 2.0).max(0.0),
                        );
                        ui.label(
                            RichText::new("还没有打开的连接")
                                .size(13.0)
                                .color(theme::TEXT_DIM),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("在左侧选择连接配置，或新建一个")
                                .size(11.0)
                                .color(theme::TEXT_FAINT),
                        );
                        ui.add_space(12.0);
                        if ui.button("＋ 新建连接配置").clicked() {
                            create = true;
                        }
                    });
                    if create {
                        let id = self.new_profile_id();
                        self.dialog.open_new(&self.ports, id);
                    }
                } else {
                    let index = self.active;
                    let modal_open =
                        self.dialog.open || self.settings_dialog.open;
                    let tab = &mut self.tabs[index];
                    let capture = tab.search_open
                        || tab.close_search_after
                        || modal_open
                        || focus_send_pressed;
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
                        timestamps: self.settings.timestamps,
                        highlighter,
                    };
                    let input = tab.terminal.show(ui, &view);
                    tab.send(&input);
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

        let active = self.active;
        for index in 0..self.tabs.len() {
            if std::mem::take(&mut self.tabs[index].close_search_after) {
                self.tabs[index].close_search(index == active, ctx);
            }
        }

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
        if actions.font_size {
            let size = self.settings.font_size.max(6) as f32;
            for tab in &mut self.tabs {
                tab.terminal.set_font_size(size);
            }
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
    if active {
        painter.rect_filled(rect, 0.0, theme::ELEVATED);
    } else if response.hovered() {
        painter.rect_filled(rect, 0.0, theme::HOVER);
    }
    painter.vline(
        rect.right() - 0.5,
        rect.y_range(),
        Stroke::new(1.0_f32, theme::LINE),
    );

    let dot = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::vec2(6.0, 6.0),
    );
    let dot_color = if tab.session.is_some() {
        if active {
            theme::SKY
        } else {
            theme::ACCENT
        }
    } else {
        theme::MUTED
    };
    painter.rect_filled(dot, 1.0, dot_color);

    let text = format!("{}. {}", index + 1, tab.title());
    let clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 26.0, rect.top()),
        egui::pos2(rect.right() - 26.0, rect.bottom()),
    );
    painter.with_clip_rect(clip).text(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::monospace(11.0),
        if active {
            theme::TEXT
        } else {
            theme::TEXT_FAINT
        },
    );

    let close_rect = egui::Rect::from_min_size(
        egui::pos2(rect.right() - 26.0, rect.center().y - 10.0),
        egui::vec2(20.0, 20.0),
    );
    let close = ui.interact(
        close_rect,
        ui.id().with(("tab-close", tab.id)),
        egui::Sense::click(),
    );
    if active || response.hovered() || close.hovered() {
        ui.painter().text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            FontId::proportional(13.0),
            if close.hovered() {
                theme::RED
            } else {
                theme::TEXT_FAINT
            },
        );
    }
    if close.clicked() {
        return (false, true);
    }
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 2.0),
                rect.max,
            ),
            0.0,
            theme::SKY,
        );
    }
    (response.clicked(), false)
}

fn plus_button(ui: &mut egui::Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(36.0, TAB_HEIGHT),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "＋",
        FontId::proportional(14.0),
        theme::TEXT_FAINT,
    );
    response.clicked()
}

fn section_header(ui: &mut egui::Ui, title: &str, count: usize) -> bool {
    let mut add = false;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 32.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new(title)
                    .size(11.0)
                    .color(theme::TEXT_FAINT),
            );
            ui.label(
                RichText::new(count.to_string())
                    .size(10.0)
                    .monospace()
                    .color(theme::TEXT_FAINT),
            );
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(8.0);
                    let text = RichText::new("＋").size(13.0).color(theme::TEXT_FAINT);
                    if ui
                        .add(
                            egui::Button::new(text)
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(egui::vec2(22.0, 22.0)),
                        )
                        .on_hover_text("新增连接配置")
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

fn profile_card(
    ui: &mut egui::Ui,
    profile: &Profile,
    connected: bool,
    opened: bool,
) -> (bool, bool, bool) {
    let mut edit = false;
    let mut delete = false;
    let frame = egui::Frame::new()
        .fill(if opened {
            theme::ACCENT_TINT
        } else {
            Color32::TRANSPARENT
        })
        .stroke(Stroke::new(
            1.0_f32,
            if opened {
                theme::ACCENT_STROKE
            } else {
                Color32::TRANSPARENT
            },
        ))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 7));
    let inner = ui
        .push_id(("profile-card", &profile.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if profile.name.is_empty() {
                            profile.port_name.as_str()
                        } else {
                            profile.name.as_str()
                        })
                        .size(12.0)
                        .color(theme::TEXT),
                    );
                    if connected {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(6.0, 6.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().circle_filled(
                            rect.center(),
                            3.0,
                            theme::ACCENT,
                        );
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("删")
                                            .size(10.0)
                                            .color(theme::TEXT_FAINT),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                                )
                                .on_hover_text("删除配置")
                                .clicked()
                            {
                                delete = true;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("改")
                                            .size(10.0)
                                            .color(theme::TEXT_FAINT),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                                )
                                .on_hover_text("编辑配置")
                                .clicked()
                            {
                                edit = true;
                            }
                        },
                    );
                });
                ui.label(
                    RichText::new(format!(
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
                    ))
                    .size(10.0)
                    .monospace()
                    .color(theme::TEXT_FAINT),
                );
            })
        })
        .inner;

    if !edit && !delete {
        let clicked = inner.response.interact(egui::Sense::click()).clicked();
        return (clicked, false, false);
    }
    (false, edit, delete)
}

fn toolbar_toggle(ui: &mut egui::Ui, on: bool, label: &str) -> bool {
    let text = RichText::new(label)
        .size(11.0)
        .color(if on { theme::ACCENT } else { theme::TEXT_FAINT });
    let fill = if on {
        theme::ACCENT_TINT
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
        .hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::LINE));
}

fn bottom_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, theme::LINE),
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
