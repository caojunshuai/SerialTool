use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, FontId, RichText};
use serial_core::{Profile, Session, SessionWaker};
use shell_core::{LocalShell, SshSession};

use crate::auth_dialog;
use crate::backend::{BackendEvent, SessionBackend};
use crate::labels::shell_label;
use crate::search;
use crate::terminal;
use crate::theme;
use crate::views::widgets::search_button;
use crate::MAX_FEED_BYTES;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SendFormat {
    Text,
    Hex,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum AppendMode {
    None,
    Crlf,
    Cr,
    Lf,
}

impl AppendMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::None => "无结尾",
            Self::Crlf => "CRLF",
            Self::Cr => "CR",
            Self::Lf => "LF",
        }
    }
}


/// 一个会话标签：连接配置、终端、串口会话与搜索状态都相互独立。
pub(crate) struct Tab {
    pub(crate) id: u64,
    pub(crate) profile: Profile,
    pub(crate) terminal: terminal::TerminalView,
    pub(crate) pending_ask: Option<shell_core::Ask>,
    pub(crate) auth: auth_dialog::AuthDialog,
    pub(crate) session: Option<SessionBackend>,
    pub(crate) last_pty_size: Option<(u16, u16)>,
    pub(crate) error: Option<String>,
    pub(crate) pending_text: String,
    pub(crate) search: search::SearchState,
    pub(crate) search_focus: bool,
    pub(crate) send_text: String,
    pub(crate) send_format: SendFormat,
    pub(crate) send_append: AppendMode,
    pub(crate) send_history: Vec<String>,
    pub(crate) send_cursor: i32,
    pub(crate) send_focus: bool,
}

impl Tab {
    pub(crate) fn new(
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

    pub(crate) fn title(&self) -> &str {
        if !self.profile.name.is_empty() {
            &self.profile.name
        } else if !self.profile.port_name.is_empty() {
            &self.profile.port_name
        } else {
            "新会话"
        }
    }

    pub(crate) fn marker(&mut self, ctx: &egui::Context, text: &str) {
        self.marker_color(ctx, text, 90);
    }

    pub(crate) fn marker_error(&mut self, ctx: &egui::Context, text: &str) {
        self.marker_color(ctx, text, 31);
    }

    pub(crate) fn marker_color(&mut self, ctx: &egui::Context, text: &str, color: u8) {
        let prefix = if self.terminal.history_len() == 0 {
            ""
        } else {
            "\r\n"
        };
        self.terminal
            .feed(ctx, format!("{prefix}\x1b[{color}m{text}\x1b[0m\r\n").as_bytes());
    }

    pub(crate) fn connect(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn disconnect(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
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
        let replies = self.terminal.take_replies();
        self.send(&replies);
        if let Some(text) = self.terminal.take_clipboard() {
            ctx.copy_text(text);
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

    pub(crate) fn send(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Some(session) = self.session.as_mut() {
            let _ = session.send_bytes(bytes);
        }
    }

    pub(crate) fn toggle_recording(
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

    pub(crate) fn send_current(&mut self) {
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

    pub(crate) fn history_step(&mut self, delta: i32) {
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

    pub(crate) fn handle_search_keys(&mut self, ctx: &egui::Context, pressed: bool) {
        if pressed {
            self.search_focus = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
            ctx.request_repaint();
        }
    }

    pub(crate) fn refresh_search(&mut self, ctx: &egui::Context, focus: bool) {
        self.terminal.flush_history();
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

    pub(crate) fn step_search(&mut self, ctx: &egui::Context, backwards: bool) {
        if self.search.needs_refresh() {
            self.refresh_search(ctx, true);
            return;
        }
        if let Some(seq) = self.search.step(backwards).map(|item| item.seq) {
            self.terminal.focus_seq(seq);
        }
        ctx.request_repaint();
    }

    pub(crate) fn send_bar(&mut self, ui: &mut egui::Ui) {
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

    pub(crate) fn search_controls(&mut self, ui: &mut egui::Ui) {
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

