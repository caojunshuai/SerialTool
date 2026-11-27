//! SSH 认证与主机密钥确认弹窗。

use eframe::egui::{self, RichText};
use shell_core::Ask;

use crate::theme;

pub enum Reply {
    HostKey(bool),
    Passphrase(Option<String>),
    Password(Option<String>),
}

pub struct AuthDialog {
    input: String,
    focus: bool,
}

impl AuthDialog {
    pub fn new() -> Self {
        Self {
            input: String::new(),
            focus: true,
        }
    }

    pub fn reset(&mut self) {
        self.input.clear();
        self.focus = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, ask: &Ask) -> Option<Reply> {
        let mut reply = None;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(26, 22));
        let modal = egui::Modal::new(egui::Id::new("ssh-auth-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(400.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                match ask {
                    Ask::HostKey {
                        host,
                        fingerprint,
                        changed,
                        ..
                    } => {
                        ui.heading("确认主机密钥");
                        ui.label(
                            RichText::new(format!("主机 {host}"))
                                .size(13.0)
                                .color(theme::text_dim()),
                        );
                        ui.label(
                            RichText::new(fingerprint)
                                .size(12.0)
                                .monospace()
                                .color(theme::text_faint()),
                        );
                        if *changed {
                            ui.label(
                                RichText::new(
                                    "主机密钥与 known_hosts 记录不一致，连接已拒绝",
                                )
                                .size(12.5)
                                .color(theme::red()),
                            );
                            if ui
                                .add_sized(
                                    [96.0, 32.0],
                                    egui::Button::new(
                                        RichText::new("关闭").size(13.0),
                                    ),
                                )
                                .clicked()
                            {
                                reply = Some(Reply::HostKey(false));
                            }
                        } else {
                            ui.label(
                                RichText::new(
                                    "首次连接该主机，确认指纹无误后写入 known_hosts",
                                )
                                .size(12.5)
                                .color(theme::text_faint()),
                            );
                            ui.horizontal(|ui| {
                                let trust = egui::Button::new(
                                    RichText::new("信任并连接")
                                        .size(13.0)
                                        .color(theme::accent_fg()),
                                )
                                .fill(theme::accent())
                                .corner_radius(8.0)
                                .min_size(egui::vec2(112.0, 32.0));
                                if ui.add(trust).clicked() {
                                    reply = Some(Reply::HostKey(true));
                                }
                                if ui
                                    .add_sized(
                                        [88.0, 32.0],
                                        egui::Button::new(
                                            RichText::new("取消").size(13.0),
                                        ),
                                    )
                                    .clicked()
                                {
                                    reply = Some(Reply::HostKey(false));
                                }
                            });
                        }
                    }
                    Ask::Passphrase { path, .. } => {
                        ui.heading("私钥口令");
                        ui.label(
                            RichText::new(path)
                                .size(12.0)
                                .monospace()
                                .color(theme::text_faint()),
                        );
                        let response = ui.add_sized(
                            [ui.available_width(), 32.0],
                            egui::TextEdit::singleline(&mut self.input)
                                .password(true)
                                .vertical_align(egui::Align::Center)
                                .hint_text("输入私钥口令"),
                        );
                        if std::mem::take(&mut self.focus) {
                            response.request_focus();
                        }
                        if submit_pressed(ui, &response) {
                            reply = Some(Reply::Passphrase(Some(std::mem::take(
                                &mut self.input,
                            ))));
                        }
                        if cancel_row(ui) {
                            reply = Some(Reply::Passphrase(None));
                        }
                    }
                    Ask::Password { user, host, .. } => {
                        ui.heading("SSH 密码");
                        ui.label(
                            RichText::new(format!("{user}@{host}"))
                                .size(13.0)
                                .color(theme::text_dim()),
                        );
                        let response = ui.add_sized(
                            [ui.available_width(), 32.0],
                            egui::TextEdit::singleline(&mut self.input)
                                .password(true)
                                .vertical_align(egui::Align::Center)
                                .hint_text("输入密码"),
                        );
                        if std::mem::take(&mut self.focus) {
                            response.request_focus();
                        }
                        if submit_pressed(ui, &response) {
                            reply = Some(Reply::Password(Some(std::mem::take(
                                &mut self.input,
                            ))));
                        }
                        if cancel_row(ui) {
                            reply = Some(Reply::Password(None));
                        }
                    }
                }
            });
        if reply.is_none() && modal.should_close() {
            reply = Some(match ask {
                Ask::HostKey { .. } => Reply::HostKey(false),
                Ask::Passphrase { .. } => Reply::Passphrase(None),
                Ask::Password { .. } => Reply::Password(None),
            });
        }
        reply
    }
}

fn submit_pressed(ui: &egui::Ui, response: &egui::Response) -> bool {
    let composing = ui.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Ime(_)))
    });
    !composing
        && response.lost_focus()
        && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

fn cancel_row(ui: &mut egui::Ui) -> bool {
    let mut cancel = false;
    ui.horizontal(|ui| {
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if ui
                    .add_sized(
                        [88.0, 32.0],
                        egui::Button::new(RichText::new("取消").size(13.0)),
                    )
                    .clicked()
                {
                    cancel = true;
                }
            },
        );
    });
    cancel
}
