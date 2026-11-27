//! 连接配置编辑弹窗。

use eframe::egui::{self, RichText};
use serial_core::{Profile, PortInfo};

use crate::theme;

pub const BAUD_RATES: [u32; 9] = [
    9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
    1_500_000,
];

const LABEL_WIDTH: f32 = 76.0;
const ROW_HEIGHT: f32 = 32.0;

fn form_label(ui: &mut egui::Ui, label: &str, height: f32) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(LABEL_WIDTH, height),
        egui::Sense::hover(),
    );
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(13.0, egui::FontFamily::Proportional),
        theme::text_dim(),
    );
}

/// 表单行：左侧固定宽度标签，右侧控件从同一列开始。
pub fn form_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        form_label(ui, label, ROW_HEIGHT);
        add(ui);
    });
}

/// 多行控件行：标签与控件首行对齐。
pub fn form_block(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        form_label(ui, label, 24.0);
        add(ui);
    });
}

pub struct ProfileDialog {
    pub open: bool,
    editing: bool,
    form: Profile,
    focus_name: bool,
}

#[derive(Default)]
pub struct DialogResult {
    pub save: Option<Profile>,
    pub refresh_ports: bool,
    pub closed: bool,
}

impl ProfileDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            editing: false,
            form: Profile::default(),
            focus_name: false,
        }
    }

    pub fn open_new(&mut self, ports: &[PortInfo], id: String) {
        self.form = Profile {
            id,
            port_name: ports
                .first()
                .map(|port| port.port_name.clone())
                .unwrap_or_default(),
            dtr: true,
            rts: true,
            ..Default::default()
        };
        self.editing = false;
        self.open = true;
        self.focus_name = true;
    }

    pub fn open_edit(&mut self, profile: &Profile) {
        self.form = profile.clone();
        self.editing = true;
        self.open = true;
        self.focus_name = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, ports: &[PortInfo]) -> DialogResult {
        let mut result = DialogResult::default();
        if !self.open {
            return result;
        }
        let mut save_clicked = false;
        let mut cancel_clicked = false;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(26, 22));
        let modal = egui::Modal::new(egui::Id::new("profile-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.heading(if self.editing {
                    "编辑连接配置"
                } else {
                    "新建连接配置"
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new("参数保存在本机，打开配置即可连接")
                        .size(12.0)
                        .color(theme::text_faint()),
                );
                ui.add_space(16.0);

                form_row(ui, "配置名称", |ui| {
                    let width = ui.available_width();
                    let response = ui.add_sized(
                        [width, 30.0],
                        egui::TextEdit::singleline(&mut self.form.name)
                            .vertical_align(egui::Align::Center)
                            .hint_text("例如：开发板 debug 口"),
                    );
                    if std::mem::take(&mut self.focus_name) {
                        response.request_focus();
                    }
                });

                form_row(ui, "串口", |ui| {
                    let current = if self.form.port_name.is_empty() {
                        "未发现串口".to_string()
                    } else {
                        self.form.port_name.clone()
                    };
                    let width = (ui.available_width() - 76.0).max(140.0);
                    let mut choose = None;
                    egui::ComboBox::from_id_salt("profile-port")
                        .selected_text(current)
                        .width(width)
                        .show_ui(ui, |ui| {
                            let mut found = false;
                            for port in ports {
                                if port.port_name == self.form.port_name {
                                    found = true;
                                }
                                if ui
                                    .selectable_label(
                                        port.port_name == self.form.port_name,
                                        &port.label,
                                    )
                                    .clicked()
                                {
                                    choose = Some(port.port_name.clone());
                                }
                            }
                            if !found && !self.form.port_name.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "{}（不可用）",
                                        self.form.port_name
                                    ))
                                    .color(theme::amber()),
                                );
                            }
                        });
                    if let Some(name) = choose {
                        self.form.port_name = name;
                    }
                    if ui
                        .add_sized(
                            [64.0, 30.0],
                            egui::Button::new(RichText::new("刷新").size(12.5)),
                        )
                        .clicked()
                    {
                        result.refresh_ports = true;
                    }
                });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                form_row(ui, "波特率", |ui| {
                    let width = ui.available_width();
                    egui::ComboBox::from_id_salt("profile-baud")
                        .selected_text(self.form.baud_rate.to_string())
                        .width(width)
                        .show_ui(ui, |ui| {
                            for rate in BAUD_RATES {
                                ui.selectable_value(
                                    &mut self.form.baud_rate,
                                    rate,
                                    rate.to_string(),
                                );
                            }
                        });
                });

                form_row(ui, "数据位", |ui| {
                    let width = ui.available_width();
                    egui::ComboBox::from_id_salt("profile-data-bits")
                        .selected_text(self.form.data_bits.to_string())
                        .width(width)
                        .show_ui(ui, |ui| {
                            for bits in 5..=8u8 {
                                ui.selectable_value(
                                    &mut self.form.data_bits,
                                    bits,
                                    bits.to_string(),
                                );
                            }
                        });
                });

                form_row(ui, "校验位", |ui| {
                    let width = ui.available_width();
                    egui::ComboBox::from_id_salt("profile-parity")
                        .selected_text(parity_text(&self.form.parity))
                        .width(width)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.form.parity,
                                "none".into(),
                                "None（无）",
                            );
                            ui.selectable_value(
                                &mut self.form.parity,
                                "even".into(),
                                "Even（偶）",
                            );
                            ui.selectable_value(
                                &mut self.form.parity,
                                "odd".into(),
                                "Odd（奇）",
                            );
                        });
                });

                form_row(ui, "停止位", |ui| {
                    let width = ui.available_width();
                    egui::ComboBox::from_id_salt("profile-stop-bits")
                        .selected_text(self.form.stop_bits.clone())
                        .width(width)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.form.stop_bits,
                                "1".into(),
                                "1",
                            );
                            ui.selectable_value(
                                &mut self.form.stop_bits,
                                "2".into(),
                                "2",
                            );
                        });
                });

                form_row(ui, "流控", |ui| {
                    let width = ui.available_width();
                    egui::ComboBox::from_id_salt("profile-flow")
                        .selected_text(flow_text(&self.form.flow_control))
                        .width(width)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.form.flow_control,
                                "none".into(),
                                "无",
                            );
                            ui.selectable_value(
                                &mut self.form.flow_control,
                                "hardware".into(),
                                "硬件 RTS/CTS",
                            );
                            ui.selectable_value(
                                &mut self.form.flow_control,
                                "software".into(),
                                "软件 XON/XOFF",
                            );
                        });
                });

                form_row(ui, "编码", |ui| {
                    let width = ui.available_width();
                    egui::ComboBox::from_id_salt("profile-encoding")
                        .selected_text(encoding_text(&self.form.encoding))
                        .width(width)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.form.encoding,
                                "utf8".into(),
                                "UTF-8",
                            );
                            ui.selectable_value(
                                &mut self.form.encoding,
                                "gbk".into(),
                                "GBK",
                            );
                        });
                });

                form_row(ui, "选项", |ui| {
                    ui.checkbox(&mut self.form.dtr, "DTR");
                    ui.checkbox(&mut self.form.rts, "RTS");
                    ui.checkbox(&mut self.form.interactive, "交互式终端");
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
                                    !self.form.port_name.is_empty(),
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
            });

        if modal.should_close() {
            cancel_clicked = true;
        }
        if save_clicked {
            let mut profile = self.form.clone();
            let name = profile.name.trim().to_string();
            profile.name = if name.is_empty() {
                if profile.port_name.is_empty() {
                    "未命名配置".into()
                } else {
                    profile.port_name.clone()
                }
            } else {
                name
            };
            profile.updated_at = serial_core::now_ms();
            if profile.created_at == 0 {
                profile.created_at = profile.updated_at;
            }
            result.save = Some(profile);
            self.open = false;
        }
        if cancel_clicked {
            self.open = false;
            result.closed = true;
        }
        result
    }
}

fn parity_text(value: &str) -> &'static str {
    match value {
        "odd" => "Odd（奇）",
        "even" => "Even（偶）",
        _ => "None（无）",
    }
}

fn encoding_text(value: &str) -> &'static str {
    if value.eq_ignore_ascii_case("gbk") {
        "GBK"
    } else {
        "UTF-8"
    }
}

fn flow_text(value: &str) -> &'static str {
    match value {
        "software" => "软件 XON/XOFF",
        "hardware" => "硬件 RTS/CTS",
        _ => "无",
    }
}
