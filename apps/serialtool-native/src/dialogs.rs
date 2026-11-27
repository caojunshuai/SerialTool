//! 连接配置编辑弹窗。

use eframe::egui::{self, RichText};
use serial_core::{Profile, PortInfo, ShellOptions, SshOptions};
use shell_core::{ShellProgram, SshAlias, SshConfigFile};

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
    choose_kind: bool,
    form: Profile,
    focus_name: bool,
    wsl_distros: Vec<String>,
    ssh_aliases: Vec<SshAlias>,
    ssh_port_text: String,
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
            choose_kind: false,
            form: Profile::default(),
            focus_name: false,
            wsl_distros: Vec::new(),
            ssh_aliases: Vec::new(),
            ssh_port_text: String::new(),
        }
    }

    pub fn open_new(&mut self, _ports: &[PortInfo], id: String) {
        self.form = Profile {
            id,
            dtr: true,
            rts: true,
            ..Default::default()
        };
        self.editing = false;
        self.choose_kind = true;
        self.open = true;
        self.focus_name = false;
    }

    pub fn open_edit(&mut self, profile: &Profile) {
        self.form = profile.clone();
        self.editing = true;
        self.choose_kind = false;
        self.open = true;
        self.focus_name = true;
        if self.form.kind == "shell" {
            self.load_wsl_distros();
        } else if self.form.kind == "ssh" {
            self.load_ssh_aliases();
            self.ssh_port_text = self
                .form
                .ssh
                .as_ref()
                .map(|ssh| ssh.port)
                .filter(|port| *port != 0)
                .map(|port| port.to_string())
                .unwrap_or_default();
        }
    }

    fn load_wsl_distros(&mut self) {
        self.wsl_distros = shell_core::wsl_distros().unwrap_or_default();
    }

    fn load_ssh_aliases(&mut self) {
        self.ssh_aliases = SshConfigFile::load_default()
            .map(|config| config.aliases())
            .unwrap_or_default();
    }

    fn start_kind(&mut self, kind: &str, ports: &[PortInfo]) {
        self.form.kind = kind.into();
        match kind {
            "serial" => {
                self.form.port_name = ports
                    .first()
                    .map(|port| port.port_name.clone())
                    .unwrap_or_default();
                self.form.shell = None;
            }
            "shell" => {
                self.form.shell = Some(ShellOptions {
                    program: "pwsh".into(),
                    distro: String::new(),
                });
                self.form.port_name = "pwsh".into();
                self.load_wsl_distros();
            }
            "ssh" => {
                self.form.ssh = Some(SshOptions::default());
                self.form.port_name.clear();
                self.ssh_port_text.clear();
                self.load_ssh_aliases();
            }
            _ => {}
        }
        self.choose_kind = false;
        self.focus_name = true;
    }

    fn kind_chooser(
        &mut self,
        ctx: &egui::Context,
        ports: &[PortInfo],
        result: &mut DialogResult,
    ) {
        let mut chosen: Option<&'static str> = None;
        let mut cancel = false;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(26, 22));
        let modal = egui::Modal::new(egui::Id::new("profile-kind-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.heading("新建连接");
                ui.label(
                    RichText::new("选择要创建的会话类型")
                        .size(12.0)
                        .color(theme::text_faint()),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    for (kind, title, hint) in [
                        ("serial", "串口", "COM 端口调试"),
                        ("ssh", "SSH", "远程主机终端"),
                        ("shell", "本地终端", "PowerShell / WSL"),
                    ] {
                        let button = egui::Button::new(
                            RichText::new(format!("{title}\n{hint}"))
                                .size(13.0)
                                .color(theme::text()),
                        )
                        .fill(theme::card())
                        .stroke(egui::Stroke::new(1.0_f32, theme::line()))
                        .corner_radius(8.0)
                        .min_size(egui::vec2(140.0, 64.0));
                        if ui.add(button).clicked() {
                            chosen = Some(kind);
                        }
                    }
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if let Some(kind) = chosen {
            self.start_kind(kind, ports);
            return;
        }
        if cancel {
            self.open = false;
            result.closed = true;
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, ports: &[PortInfo]) -> DialogResult {
        let mut result = DialogResult::default();
        if !self.open {
            return result;
        }
        if self.choose_kind {
            self.kind_chooser(ctx, ports, &mut result);
            return result;
        }
        let mut save_clicked = false;
        let mut cancel_clicked = false;
        let mut need_wsl = false;
        let kind = self.form.kind.clone();
        let ready = match kind.as_str() {
            "shell" => true,
            "ssh" => {
                self.form
                    .ssh
                    .as_ref()
                    .is_some_and(|ssh| !ssh.host.trim().is_empty())
                    && parse_port(&self.ssh_port_text).is_some()
            }
            _ => !self.form.port_name.is_empty(),
        };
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

                if kind == "serial" {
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
                } else if kind == "shell" {
                    let options = self
                        .form
                        .shell
                        .get_or_insert_with(ShellOptions::default);
                    form_row(ui, "Shell", |ui| {
                        let width = ui.available_width();
                        egui::ComboBox::from_id_salt("profile-shell-program")
                            .selected_text(program_text(&options.program))
                            .width(width)
                            .show_ui(ui, |ui| {
                                for (value, label) in [
                                    ("pwsh", "PowerShell 7"),
                                    ("powershell", "Windows PowerShell"),
                                    ("wsl", "WSL"),
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut options.program,
                                            value.to_string(),
                                            label,
                                        )
                                        .clicked()
                                        && value == "wsl"
                                    {
                                        need_wsl = true;
                                    }
                                }
                            });
                    });
                    if options.program == "wsl" {
                        form_row(ui, "发行版", |ui| {
                            let width = (ui.available_width() - 76.0).max(140.0);
                            let current = if options.distro.trim().is_empty() {
                                "默认发行版".to_string()
                            } else {
                                options.distro.clone()
                            };
                            egui::ComboBox::from_id_salt("profile-wsl-distro")
                                .selected_text(current)
                                .width(width)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut options.distro,
                                        String::new(),
                                        "默认发行版",
                                    );
                                    for distro in &self.wsl_distros {
                                        ui.selectable_value(
                                            &mut options.distro,
                                            distro.clone(),
                                            distro,
                                        );
                                    }
                                });
                            if self.wsl_distros.is_empty() {
                                ui.label(
                                    RichText::new("未检测到发行版")
                                        .size(11.5)
                                        .color(theme::amber()),
                                );
                            }
                        });
                    }
                    ui.label(
                        RichText::new("本地终端固定使用 UTF-8")
                            .size(11.5)
                            .color(theme::text_faint()),
                    );
                } else if kind == "ssh" {
                    let options = self.form.ssh.get_or_insert_with(|| SshOptions {
                        port: 22,
                        ..Default::default()
                    });
                    form_row(ui, "别名", |ui| {
                        let width = (ui.available_width() - 76.0).max(140.0);
                        let current = if options.host.is_empty() {
                            "从 ssh config 选择".to_string()
                        } else {
                            options.host.clone()
                        };
                        let mut choose: Option<SshAlias> = None;
                        egui::ComboBox::from_id_salt("profile-ssh-alias")
                            .selected_text(current)
                            .width(width)
                            .show_ui(ui, |ui| {
                                if self.ssh_aliases.is_empty() {
                                    ui.label(
                                        RichText::new("未发现 ssh config 别名")
                                            .size(11.5)
                                            .color(theme::text_faint()),
                                    );
                                }
                                for alias in &self.ssh_aliases {
                                    if ui
                                        .selectable_label(
                                            options.host == alias.alias,
                                            &alias.alias,
                                        )
                                        .clicked()
                                    {
                                        choose = Some(alias.clone());
                                    }
                                }
                            });
                        if let Some(alias) = choose {
                            options.host = alias.host;
                            options.port = alias.port;
                            options.user = alias.user;
                            options.identity_file = alias.identity_file;
                            self.ssh_port_text = alias.port.to_string();
                        }
                    });
                    form_row(ui, "主机", |ui| {
                        let width = ui.available_width();
                        ui.add_sized(
                            [width, 30.0],
                            egui::TextEdit::singleline(&mut options.host)
                                .vertical_align(egui::Align::Center)
                                .hint_text("主机名或 IP"),
                        );
                    });
                    form_row(ui, "端口", |ui| {
                        ui.add_sized(
                            [110.0, 30.0],
                            egui::TextEdit::singleline(&mut self.ssh_port_text)
                                .vertical_align(egui::Align::Center)
                                .hint_text("默认 22"),
                        );
                        ui.label(
                            RichText::new("留空使用别名或默认 22")
                                .size(11.5)
                                .color(theme::text_faint()),
                        );
                    });
                    form_row(ui, "用户", |ui| {
                        let width = ui.available_width();
                        ui.add_sized(
                            [width, 30.0],
                            egui::TextEdit::singleline(&mut options.user)
                                .vertical_align(egui::Align::Center)
                                .hint_text("留空使用当前用户"),
                        );
                    });
                    form_row(ui, "私钥", |ui| {
                        let button_width = 64.0;
                        let width = (ui.available_width() - button_width - 8.0)
                            .max(120.0);
                        ui.add_sized(
                            [width, 30.0],
                            egui::TextEdit::singleline(&mut options.identity_file)
                                .vertical_align(egui::Align::Center)
                                .hint_text("留空自动查找 ~/.ssh/id_*"),
                        );
                        if ui
                            .add_sized(
                                [button_width, 30.0],
                                egui::Button::new(RichText::new("浏览…").size(12.5)),
                            )
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new().pick_file() {
                                options.identity_file =
                                    path.to_string_lossy().into_owned();
                            }
                        }
                    });
                    ui.label(
                        RichText::new(
                            "认证使用私钥或密码，连接时弹窗询问；会话固定使用 UTF-8",
                        )
                        .size(11.5)
                        .color(theme::text_faint()),
                    );
                }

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
                            if ui.add_enabled(ready, save).clicked() {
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

        if need_wsl {
            self.load_wsl_distros();
        }
        if modal.should_close() {
            cancel_clicked = true;
        }
        if save_clicked {
            let mut profile = self.form.clone();
            if profile.kind == "shell" {
                let options = profile.shell.clone().unwrap_or_default();
                let program = ShellProgram::parse(&options.program);
                profile.port_name = program.target(&options.distro);
            } else if profile.kind == "ssh" {
                let options = profile.ssh.get_or_insert_with(SshOptions::default);
                options.port = parse_port(&self.ssh_port_text).unwrap_or(0);
                let host = options.host.trim();
                let user = options.user.trim();
                profile.port_name = if user.is_empty() {
                    host.to_string()
                } else {
                    format!("{user}@{host}")
                };
            }
            let name = profile.name.trim().to_string();
            profile.name = if name.is_empty() {
                if profile.kind == "shell" {
                    shell_default_name(profile.shell.as_ref())
                } else if profile.port_name.is_empty() {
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

fn parse_port(text: &str) -> Option<u16> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    text.parse::<u16>().ok().filter(|port| *port > 0)
}

fn program_text(value: &str) -> &'static str {
    match value {
        "powershell" => "Windows PowerShell",
        "wsl" => "WSL",
        _ => "PowerShell 7",
    }
}

fn shell_default_name(options: Option<&ShellOptions>) -> String {
    let options = options.cloned().unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_port_accepts_blank_and_valid_ports() {
        assert_eq!(parse_port(""), Some(0));
        assert_eq!(parse_port("  22 "), Some(22));
        assert_eq!(parse_port("0"), None);
        assert_eq!(parse_port("70000"), None);
        assert_eq!(parse_port("abc"), None);
    }

    #[test]
    fn shell_default_name_matches_program() {
        assert_eq!(
            shell_default_name(Some(&ShellOptions {
                program: "powershell".into(),
                distro: String::new(),
            })),
            "Windows PowerShell"
        );
        assert_eq!(
            shell_default_name(Some(&ShellOptions {
                program: "wsl".into(),
                distro: "Ubuntu".into(),
            })),
            "WSL Ubuntu"
        );
    }
}
