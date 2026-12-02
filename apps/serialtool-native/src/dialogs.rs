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
const CELL_LABEL_WIDTH: f32 = 46.0;
const ROW_HEIGHT: f32 = 32.0;
const FORM_HEIGHT: f32 = 360.0;

fn form_label_sized(ui: &mut egui::Ui, label: &str, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width, height),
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

fn form_label(ui: &mut egui::Ui, label: &str, height: f32) {
    form_label_sized(ui, label, LABEL_WIDTH, height);
}

/// 表单行：左侧固定宽度标签，右侧控件从同一列开始。
pub fn form_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        form_label(ui, label, ROW_HEIGHT);
        add(ui);
    });
}

/// 紧凑单元格：窄标签 + 控件，多个单元格可排在同一行。
fn form_cell(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        form_label_sized(ui, label, CELL_LABEL_WIDTH, ROW_HEIGHT);
        add(ui);
    });
}

pub(crate) fn form_hint(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(theme::muted())
}

/// 多行控件行：标签与控件首行对齐。
pub fn form_block(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        form_label(ui, label, 24.0);
        add(ui);
    });
}

const TAB_TITLES: [&str; 3] = ["串口", "SSH", "本地终端"];

pub struct ProfileDialog {
    pub open: bool,
    editing: bool,
    active: usize,
    parked: [Profile; 3],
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

fn kind_index(kind: &str) -> usize {
    match kind {
        "ssh" => 1,
        "shell" => 2,
        _ => 0,
    }
}

fn new_draft(kind: &str, id: &str, ports: &[PortInfo]) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        kind: kind.into(),
        ..Default::default()
    };
    match kind {
        "ssh" => {
            profile.ssh = Some(SshOptions::default());
        }
        "shell" => {
            profile.shell = Some(ShellOptions {
                program: "pwsh".into(),
                distro: String::new(),
            });
            profile.port_name = "pwsh".into();
        }
        _ => {
            profile.port_name = ports
                .first()
                .map(|port| port.port_name.clone())
                .unwrap_or_default();
            profile.dtr = true;
            profile.rts = true;
        }
    }
    profile
}

impl ProfileDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            editing: false,
            active: 0,
            parked: [Profile::default(), Profile::default(), Profile::default()],
            form: Profile::default(),
            focus_name: false,
            wsl_distros: Vec::new(),
            ssh_aliases: Vec::new(),
            ssh_port_text: String::new(),
        }
    }

    pub fn open_new(&mut self, ports: &[PortInfo], id: String) {
        self.form = new_draft("serial", &id, ports);
        self.parked = [
            Profile::default(),
            new_draft("ssh", &id, ports),
            new_draft("shell", &id, ports),
        ];
        self.active = 0;
        self.editing = false;
        self.open = true;
        self.focus_name = false;
        self.ssh_port_text.clear();
        self.load_ssh_aliases();
    }

    pub fn open_edit(&mut self, profile: &Profile) {
        self.form = profile.clone();
        self.active = kind_index(&self.form.kind);
        self.editing = true;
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

    fn switch_tab(&mut self, index: usize) {
        if index == self.active {
            return;
        }
        let current = self.active;
        std::mem::swap(&mut self.parked[current], &mut self.form);
        self.active = index;
        std::mem::swap(&mut self.parked[index], &mut self.form);
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (index, title) in TAB_TITLES.iter().enumerate() {
                let selected = self.active == index;
                let text = RichText::new(*title)
                    .size(13.0)
                    .color(if selected {
                        theme::text()
                    } else {
                        theme::text_dim()
                    });
                let button = egui::Button::new(text)
                    .fill(if selected {
                        theme::card()
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        egui::Stroke::new(1.0_f32, theme::line())
                    } else {
                        egui::Stroke::NONE
                    })
                    .corner_radius(7.0)
                    .min_size(egui::vec2(100.0, 30.0));
                if ui.add(button).clicked() {
                    self.switch_tab(index);
                }
            }
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, ports: &[PortInfo]) -> DialogResult {
        let mut result = DialogResult::default();
        if !self.open {
            return result;
        }
        let mut save_clicked = false;
        let mut cancel_clicked = false;
        let mut need_wsl = false;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(26, 22));
        let modal = egui::Modal::new(egui::Id::new("profile-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(if self.editing { 540.0 } else { 640.0 });
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.heading(if self.editing {
                    "编辑连接配置"
                } else {
                    "新建连接"
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new("参数保存在本机，打开配置即可连接")
                        .size(12.0)
                        .color(theme::text_faint()),
                );
                if self.editing {
                    ui.add_space(16.0);
                } else {
                    ui.add_space(12.0);
                    self.tab_bar(ui);
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);
                }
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

                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), FORM_HEIGHT),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_min_height(FORM_HEIGHT);
                        form_row(ui, "配置名称", |ui| {
                            let width = ui.available_width();
                            let response = ui.add_sized(
                                [width, 30.0],
                                egui::TextEdit::singleline(&mut self.form.name)
                                    .vertical_align(egui::Align::Center)
                                    .hint_text(form_hint("例如：开发板 debug 口")),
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

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                form_cell(ui, "波特率", |ui| {
                                    egui::ComboBox::from_id_salt("profile-baud")
                                        .selected_text(self.form.baud_rate.to_string())
                                        .width(110.0)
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
                                form_cell(ui, "数据位", |ui| {
                                    egui::ComboBox::from_id_salt("profile-data-bits")
                                        .selected_text(self.form.data_bits.to_string())
                                        .width(70.0)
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
                                form_cell(ui, "校验位", |ui| {
                                    egui::ComboBox::from_id_salt("profile-parity")
                                        .selected_text(parity_text(&self.form.parity))
                                        .width(110.0)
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
                            });

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                form_cell(ui, "停止位", |ui| {
                                    egui::ComboBox::from_id_salt("profile-stop-bits")
                                        .selected_text(self.form.stop_bits.clone())
                                        .width(70.0)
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
                                form_cell(ui, "流控", |ui| {
                                    egui::ComboBox::from_id_salt("profile-flow")
                                        .selected_text(flow_text(&self.form.flow_control))
                                        .width(110.0)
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
                                form_cell(ui, "编码", |ui| {
                                    egui::ComboBox::from_id_salt("profile-encoding")
                                        .selected_text(encoding_text(&self.form.encoding))
                                        .width(90.0)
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
                                        .hint_text(form_hint("主机名或 IP")),
                                );
                            });
                            form_row(ui, "端口", |ui| {
                                ui.add_sized(
                                    [110.0, 30.0],
                                    egui::TextEdit::singleline(&mut self.ssh_port_text)
                                        .vertical_align(egui::Align::Center)
                                        .hint_text(form_hint("默认 22")),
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
                                        .hint_text(form_hint("留空使用当前用户")),
                                );
                            });
                            form_row(ui, "私钥", |ui| {
                                let button_width = 64.0;
                                let gap = ui.spacing().item_spacing.x;
                                let width = (ui.available_width()
                                    - button_width
                                    - gap)
                                    .max(120.0);
                                ui.add_sized(
                                    [width, 30.0],
                                    egui::TextEdit::singleline(&mut options.identity_file)
                                        .vertical_align(egui::Align::Center)
                                        .hint_text(form_hint("留空自动查找 ~/.ssh/id_*")),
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
                            form_row(ui, "密码", |ui| {
                                let width = ui.available_width();
                                ui.add_sized(
                                    [width, 30.0],
                                    egui::TextEdit::singleline(&mut options.password)
                                        .password(true)
                                        .vertical_align(egui::Align::Center)
                                        .hint_text(form_hint("留空则连接时弹窗询问")),
                                );
                            });
                            ui.label(
                                RichText::new("会话固定使用 UTF-8")
                                    .size(11.5)
                                    .color(theme::text_faint()),
                            );
                        }
                    },
                );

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

    fn demo_port() -> PortInfo {
        PortInfo {
            port_name: "COM7".into(),
            label: "COM7".into(),
            kind: "serial".into(),
            detail: None,
        }
    }

    #[test]
    fn new_draft_sets_kind_defaults() {
        let ports = vec![demo_port()];
        let serial = new_draft("serial", "p1", &ports);
        assert_eq!(serial.kind, "serial");
        assert_eq!(serial.port_name, "COM7");
        assert!(serial.dtr);
        assert!(serial.rts);
        assert!(serial.ssh.is_none());

        let ssh = new_draft("ssh", "p1", &ports);
        assert_eq!(ssh.kind, "ssh");
        assert!(ssh.ssh.is_some());

        let shell = new_draft("shell", "p1", &ports);
        assert_eq!(shell.kind, "shell");
        assert_eq!(shell.shell.unwrap().program, "pwsh");
    }

    #[test]
    fn switch_tab_keeps_each_draft() {
        let mut dialog = ProfileDialog::new();
        dialog.open_new(&[], "p1".into());
        dialog.form.name = "串口配置".into();

        dialog.switch_tab(1);
        assert_eq!(dialog.form.kind, "ssh");
        dialog.form.name = "SSH 配置".into();

        dialog.switch_tab(2);
        assert_eq!(dialog.form.kind, "shell");

        dialog.switch_tab(0);
        assert_eq!(dialog.form.name, "串口配置");

        dialog.switch_tab(1);
        assert_eq!(dialog.form.name, "SSH 配置");
    }

    #[test]
    fn dialog_size_is_stable_across_tabs() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        crate::theme::install_fonts(&ctx);
        ctx.set_pixels_per_point(1.5);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600.0, 1000.0),
            )),
            ..Default::default()
        };
        let mut dialog = ProfileDialog::new();
        dialog.open_new(&[], "p1".into());
        let mut sizes = Vec::new();
        for tab in 0..3 {
            dialog.switch_tab(tab);
            for _ in 0..2 {
                let _ = ctx.run(input(), |ctx| {
                    dialog.show(ctx, &[]);
                });
            }
            let rect = ctx
                .memory(|memory| memory.area_rect(egui::Id::new("profile-dialog")))
                .expect("dialog area missing");
            sizes.push(rect.size());
        }
        for pair in sizes.windows(2) {
            assert!(
                (pair[0].x - pair[1].x).abs() < 0.5,
                "width changed: {sizes:?}"
            );
            assert!(
                (pair[0].y - pair[1].y).abs() < 0.5,
                "height changed: {sizes:?}"
            );
        }
    }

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
