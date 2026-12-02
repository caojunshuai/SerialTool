//! 快捷命令编辑弹窗。

use eframe::egui::{self, RichText};
use serial_core::Macro;

use crate::dialogs::form_row;
use crate::theme;

pub struct MacroDialog {
    pub open: bool,
    editing: bool,
    form: Macro,
    loop_enabled: bool,
    focus_name: bool,
}

#[derive(Default)]
pub struct DialogResult {
    pub save: Option<Macro>,
    pub closed: bool,
}

impl MacroDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            editing: false,
            form: Macro {
                id: String::new(),
                name: String::new(),
                payload: String::new(),
                format: "text".into(),
                append: "crlf".into(),
                loop_ms: None,
            },
            loop_enabled: false,
            focus_name: false,
        }
    }

    pub fn open_new(&mut self, id: String) {
        self.form = Macro {
            id,
            name: String::new(),
            payload: String::new(),
            format: "text".into(),
            append: "crlf".into(),
            loop_ms: None,
        };
        self.loop_enabled = false;
        self.editing = false;
        self.open = true;
        self.focus_name = true;
    }

    pub fn open_edit(&mut self, item: &Macro) {
        self.form = item.clone();
        self.loop_enabled = item.loop_ms.is_some();
        self.editing = true;
        self.open = true;
        self.focus_name = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> DialogResult {
        let mut result = DialogResult::default();
        if !self.open {
            return result;
        }
        let mut save_clicked = false;
        let mut cancel_clicked = false;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(26, 22));
        let modal = egui::Modal::new(egui::Id::new("macro-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(560.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.heading(if self.editing {
                    "编辑快捷命令"
                } else {
                    "新建快捷命令"
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new("点击左侧卡片即可发送，支持 Ctrl+数字 快捷触发")
                        .size(12.0)
                        .color(theme::text_faint()),
                );
                ui.add_space(16.0);

                form_row(ui, "命令名称", |ui| {
                    let width = ui.available_width();
                    let response = ui.add_sized(
                        [width, 30.0],
                        egui::TextEdit::singleline(&mut self.form.name)
                            .vertical_align(egui::Align::Center)
                            .hint_text(crate::dialogs::form_hint("例如：重启网络")),
                    );
                    if std::mem::take(&mut self.focus_name) {
                        response.request_focus();
                    }
                });

                form_row(ui, "发送格式", |ui| {
                    egui::ComboBox::from_id_salt("macro-format")
                        .selected_text(if self.form.format == "hex" {
                            "HEX 字节"
                        } else {
                            "文本（UTF-8）"
                        })
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.form.format,
                                "text".to_string(),
                                "文本（UTF-8）",
                            );
                            ui.selectable_value(
                                &mut self.form.format,
                                "hex".to_string(),
                                "HEX 字节",
                            );
                        });
                });

                form_row(ui, "结尾", |ui| {
                    ui.add_enabled_ui(self.form.format != "hex", |ui| {
                        egui::ComboBox::from_id_salt("macro-append")
                            .selected_text(append_text(&self.form.append))
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for (value, label) in [
                                    ("none", "无"),
                                    ("crlf", "CRLF"),
                                    ("cr", "CR"),
                                    ("lf", "LF"),
                                ] {
                                    ui.selectable_value(
                                        &mut self.form.append,
                                        value.to_string(),
                                        label,
                                    );
                                }
                            });
                    });
                });

                let format = self.form.format.clone();
                let payload = &mut self.form.payload;
                let hint = if format == "hex" {
                    "01 03 00 00 00 0A C5 CD"
                } else {
                    "uname -a"
                };
                crate::dialogs::form_block(ui, "命令内容", |ui| {
                    let width = ui.available_width();
                    ui.add_sized(
                        [width, 140.0],
                        egui::TextEdit::multiline(payload)
                            .font(egui::TextStyle::Monospace)
                            .desired_rows(5)
                            .hint_text(crate::dialogs::form_hint(hint)),
                    );
                });

                form_row(ui, "循环", |ui| {
                    if ui
                        .checkbox(&mut self.loop_enabled, "循环发送")
                        .changed()
                        && self.loop_enabled
                        && self.form.loop_ms.is_none()
                    {
                        self.form.loop_ms = Some(1000);
                    }
                    if self.loop_enabled {
                        let mut interval = self.form.loop_ms.unwrap_or(1000);
                        if ui
                            .add(
                                egui::DragValue::new(&mut interval)
                                    .range(50..=600_000)
                                    .speed(10.0),
                            )
                            .changed()
                        {
                            self.form.loop_ms = Some(interval.max(50));
                        }
                        ui.label(
                            RichText::new("毫秒 / 次")
                                .size(11.5)
                                .color(theme::text_faint()),
                        );
                    }
                });

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let save = egui::Button::new(
                                RichText::new("保存")
                                    .size(13.0)
                                    .color(theme::accent_fg()),
                            )
                            .fill(theme::accent())
                            .corner_radius(8.0)
                            .min_size(egui::vec2(88.0, 32.0));
                            if ui
                                .add_enabled(
                                    !self.form.payload.trim().is_empty(),
                                    save,
                                )
                                .clicked()
                            {
                                save_clicked = true;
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
                                cancel_clicked = true;
                            }
                        },
                    );
                });
            },
        );

        if modal.should_close() {
            cancel_clicked = true;
        }
        if save_clicked {
            let mut item = self.form.clone();
            let name = item.name.trim().to_string();
            item.name = if name.is_empty() {
                let preview = item.payload.trim();
                let take: String = preview.chars().take(24).collect();
                if take.is_empty() {
                    "未命名命令".into()
                } else {
                    take
                }
            } else {
                name
            };
            item.loop_ms = if self.loop_enabled {
                Some(item.loop_ms.unwrap_or(1000).max(50))
            } else {
                None
            };
            result.save = Some(item);
            self.open = false;
        }
        if cancel_clicked {
            self.open = false;
            result.closed = true;
        }
        result
    }
}

fn append_text(value: &str) -> &'static str {
    match value {
        "none" => "无",
        "cr" => "CR",
        "lf" => "LF",
        _ => "CRLF",
    }
}
