//! 设置弹窗：外观、终端、快捷键、高亮规则、日志保存。

use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};
use eframe::egui::{self, Color32, RichText, Stroke};
use serial_core::{HighlightRule, Settings};

use crate::dialogs::form_row;
use crate::highlight;
use crate::shortcut::Shortcut;
use crate::theme;
use crate::views::widgets::tooltip;

const SECTIONS: [(Section, &str); 6] = [
    (Section::Appearance, "外观"),
    (Section::Terminal, "终端"),
    (Section::Shortcuts, "快捷键"),
    (Section::Highlight, "高亮规则"),
    (Section::Recording, "日志保存"),
    (Section::About, "关于"),
];

const DEFAULT_SEARCH_SHORTCUT: &str = "Ctrl+F";
const DEFAULT_FOCUS_SEND_SHORTCUT: &str = "Alt+S";
const DEFAULT_CLEAR_SHORTCUT: &str = "Ctrl+Shift+L";
const RIGHT_CLICK_MODES: [(&str, &str); 3] = [
    ("copy", "复制"),
    ("paste", "粘贴"),
    ("menu", "菜单"),
];
const MAX_LINES: usize = 1_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Appearance,
    Terminal,
    Shortcuts,
    Highlight,
    Recording,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShortcutTarget {
    Search,
    FocusSend,
    Clear,
}

#[derive(Default)]
pub struct Actions {
    pub save: bool,
    pub closed: bool,
    pub font_size: bool,
    pub history_capacity: bool,
    pub auto_copy: bool,
    pub highlight_rules: bool,
    pub theme: bool,
    pub font_family: bool,
}

pub struct SettingsDialog {
    pub open: bool,
    section: Section,
    rules: Vec<HighlightRule>,
    capture: Option<ShortcutTarget>,
    error: Option<String>,
    default_record_dir: PathBuf,
}

impl SettingsDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            section: Section::Appearance,
            rules: Vec::new(),
            capture: None,
            error: None,
            default_record_dir: PathBuf::new(),
        }
    }

    pub fn open(&mut self, settings: &Settings, default_record_dir: &Path) {
        self.rules = match settings.highlight_rules.as_deref() {
            Some(rules) => rules.to_vec(),
            None => highlight::default_rules(),
        };
        self.default_record_dir = default_record_dir.to_path_buf();
        self.capture = None;
        self.error = None;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, settings: &mut Settings) -> Actions {
        let mut actions = Actions::default();
        if !self.open {
            return actions;
        }
        let was_capturing = self.capture.is_some();
        let mut done = false;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(26, 22));
        let modal = egui::Modal::new(egui::Id::new("settings-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(860.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    ui.heading("设置");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("所有修改自动保存")
                            .size(12.5)
                            .color(theme::text_faint()),
                    );
                });
                ui.add_space(12.0);

                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        for (section, label) in SECTIONS {
                            if ui
                                .selectable_label(self.section == section, label)
                                .clicked()
                            {
                                self.section = section;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    egui::ScrollArea::vertical()
                        .id_salt("settings-body")
                        .max_height(400.0)
                        .min_scrolled_height(400.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(680.0);
                            ui.with_layout(
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    match self.section {
                                        Section::Appearance => {
                                            self.appearance(
                                                ui,
                                                settings,
                                                &mut actions,
                                            );
                                        }
                                        Section::Terminal => {
                                            self.terminal(
                                                ui,
                                                settings,
                                                &mut actions,
                                            );
                                        }
                                        Section::Shortcuts => {
                                            self.shortcuts(
                                                ui,
                                                settings,
                                                &mut actions,
                                            );
                                        }
                                        Section::Highlight => {
                                            self.highlight_rules(
                                                ui,
                                                settings,
                                                &mut actions,
                                            );
                                        }
                                        Section::Recording => {
                                            self.recording(
                                                ui,
                                                settings,
                                                &mut actions,
                                            );
                                        }
                                        Section::About => {
                                            self.about(ui);
                                        }
                                    }
                                },
                            );
                        });
                });

                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let done_button = egui::Button::new(
                                RichText::new("完成")
                                    .size(13.0)
                                    .color(theme::accent_fg()),
                            )
                            .fill(theme::accent())
                            .corner_radius(8.0)
                            .min_size(egui::vec2(88.0, 32.0));
                            if ui.add(done_button).clicked() {
                                done = true;
                            }
                        },
                    );
                });
            },
        );

        if was_capturing {
            self.handle_capture(ctx, settings, &mut actions);
            if modal.backdrop_response.clicked() {
                done = true;
            }
        } else if modal.should_close() {
            done = true;
        }
        if done {
            self.open = false;
            self.capture = None;
            actions.closed = true;
            actions.save = true;
        }
        actions
    }

    fn appearance(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        section_title(ui, "外观");
        form_row(ui, "主题", |ui| {
            egui::ComboBox::from_id_salt("settings-theme")
                .selected_text(theme_text(&settings.theme))
                .width(240.0)
                .show_ui(ui, |ui| {
                    for (value, label) in [
                        ("dark", "深色"),
                        ("light", "浅色"),
                        ("mixed", "浅色 + 深色终端"),
                    ] {
                        if ui
                            .selectable_value(
                                &mut settings.theme,
                                value.to_string(),
                                label,
                            )
                            .changed()
                        {
                            actions.theme = true;
                            actions.save = true;
                        }
                    }
                });
        });
        form_row(ui, "侧栏位置", |ui| {
            egui::ComboBox::from_id_salt("settings-sidebar-side")
                .selected_text(sidebar_side_text(&settings.sidebar_side))
                .width(240.0)
                .show_ui(ui, |ui| {
                    for (value, label) in [("left", "左侧"), ("right", "右侧")] {
                        if ui
                            .selectable_value(
                                &mut settings.sidebar_side,
                                value.to_string(),
                                label,
                            )
                            .changed()
                        {
                            actions.save = true;
                        }
                    }
                });
        });
        form_row(ui, "日志字号", |ui| {
            let mut size = settings.font_size;
            if ui
                .add(egui::DragValue::new(&mut size).range(10..=24).speed(0.2))
                .changed()
            {
                settings.font_size = size;
                actions.font_size = true;
                actions.save = true;
            }
            ui.label(RichText::new("px").size(11.5).color(theme::text_faint()));
        });
        form_row(ui, "终端字体", |ui| {
            egui::ComboBox::from_id_salt("settings-font-family")
                .selected_text(font_family_text(&settings.font_family))
                .width(240.0)
                .show_ui(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .show(ui, |ui| {
                            ui.set_min_width(240.0);
                            if ui
                                .selectable_value(
                                    &mut settings.font_family,
                                    String::new(),
                                    "默认",
                                )
                                .changed()
                            {
                                actions.font_family = true;
                                actions.save = true;
                            }
                            for name in theme::system_fonts() {
                                if ui
                                    .selectable_value(
                                        &mut settings.font_family,
                                        name.clone(),
                                        name.as_str(),
                                    )
                                    .changed()
                                {
                                    actions.font_family = true;
                                    actions.save = true;
                                }
                            }
                        });
                });
        });
        ui.add_space(4.0);
        if ui.checkbox(&mut settings.timestamps, "左侧时间戳列").changed() {
            actions.save = true;
        }
        if ui.checkbox(&mut settings.sidebar_hidden, "隐藏侧栏").changed() {
            actions.save = true;
        }
    }

    fn terminal(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        section_title(ui, "终端");
        form_row(ui, "回滚行数", |ui| {
            let mut lines = settings.max_lines;
            if ui
                .add(
                    egui::DragValue::new(&mut lines)
                        .range(1_000..=MAX_LINES)
                        .speed(1_000.0),
                )
                .changed()
            {
                settings.max_lines = lines;
                actions.history_capacity = true;
                actions.save = true;
            }
        });
        ui.label(
            RichText::new(format!(
                "超出则覆盖最旧行；上限 {} 行。",
                format_count(MAX_LINES)
            ))
            .size(11.5)
            .color(theme::text_faint()),
        );
        ui.add_space(8.0);
        if ui.checkbox(&mut settings.auto_copy, "选中自动复制").changed() {
            actions.auto_copy = true;
            actions.save = true;
        }
    }

    fn shortcuts(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        section_title(ui, "快捷键");
        ui.label(
            RichText::new("点击快捷键框后直接按下组合键，Esc 取消")
                .size(11.5)
                .color(theme::text_faint()),
        );
        ui.add_space(8.0);
        self.shortcut_row(
            ui,
            "打开搜索",
            DEFAULT_SEARCH_SHORTCUT,
            ShortcutTarget::Search,
            settings,
            actions,
        );
        self.shortcut_row(
            ui,
            "聚焦发送框",
            DEFAULT_FOCUS_SEND_SHORTCUT,
            ShortcutTarget::FocusSend,
            settings,
            actions,
        );
        self.shortcut_row(
            ui,
            "清屏",
            DEFAULT_CLEAR_SHORTCUT,
            ShortcutTarget::Clear,
            settings,
            actions,
        );
        ui.add_space(10.0);
        self.right_click_row(ui, settings, actions);
        if let Some(error) = &self.error {
            ui.add_space(4.0);
            ui.label(RichText::new(error).size(12.5).color(theme::red()));
        }
    }

    fn shortcut_row(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        default: &str,
        target: ShortcutTarget,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        let capturing = self.capture == Some(target);
        let value = match target {
            ShortcutTarget::Search => settings.shortcut_search.clone(),
            ShortcutTarget::FocusSend => settings.shortcut_focus_send.clone(),
            ShortcutTarget::Clear => settings.shortcut_clear.clone(),
        };
        form_row(ui, label, |ui| {
            let text = RichText::new(if capturing {
                "按下快捷键…".to_string()
            } else {
                value.clone()
            })
            .monospace()
            .size(12.5)
            .color(if capturing {
                theme::accent()
            } else {
                theme::text()
            });
            if ui
                .add_sized([180.0, 30.0], egui::Button::new(text))
                .clicked()
            {
                self.capture = Some(target);
                self.error = None;
            }
            if value != default
                && ui
                    .add_sized(
                        [88.0, 30.0],
                        egui::Button::new(RichText::new("恢复默认").size(12.5)),
                    )
                    .clicked()
            {
                match target {
                    ShortcutTarget::Search => {
                        settings.shortcut_search = default.to_string();
                    }
                    ShortcutTarget::FocusSend => {
                        settings.shortcut_focus_send = default.to_string();
                    }
                    ShortcutTarget::Clear => {
                        settings.shortcut_clear = default.to_string();
                    }
                }
                actions.save = true;
            }
        });
    }

    fn right_click_row(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        let mut value = settings.right_click.clone();
        form_row(ui, "右键单击", |ui| {
            egui::ComboBox::from_id_salt("settings-right-click")
                .width(180.0)
                .selected_text(right_click_label(&value))
                .show_ui(ui, |ui| {
                    for (name, label) in RIGHT_CLICK_MODES {
                        ui.selectable_value(&mut value, name.to_string(), label);
                    }
                });
        });
        if value != settings.right_click {
            settings.right_click = value;
            actions.save = true;
        }
    }

    fn handle_capture(
        &mut self,
        ctx: &egui::Context,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        let Some(target) = self.capture else {
            return;
        };
        let mut captured: Option<Option<String>> = None;
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    if *key == egui::Key::Escape {
                        captured = Some(None);
                        break;
                    }
                    if let Some(shortcut) = Shortcut::from_event(*key, *modifiers) {
                        captured = Some(Some(shortcut.label()));
                        break;
                    }
                }
            }
        });
        let Some(value) = captured else {
            return;
        };
        self.capture = None;
        let Some(label) = value else {
            self.error = None;
            return;
        };
        let others: [&String; 2] = match target {
            ShortcutTarget::Search => {
                [&settings.shortcut_focus_send, &settings.shortcut_clear]
            }
            ShortcutTarget::FocusSend => {
                [&settings.shortcut_search, &settings.shortcut_clear]
            }
            ShortcutTarget::Clear => {
                [&settings.shortcut_search, &settings.shortcut_focus_send]
            }
        };
        if others.iter().any(|other| label == **other) {
            self.error = Some("与另一个快捷键重复".into());
            return;
        }
        match target {
            ShortcutTarget::Search => settings.shortcut_search = label,
            ShortcutTarget::FocusSend => settings.shortcut_focus_send = label,
            ShortcutTarget::Clear => settings.shortcut_clear = label,
        }
        self.error = None;
        actions.save = true;
    }

    fn highlight_rules(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        section_title(ui, "高亮规则");
        let mut changed = false;
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut settings.enhance, "启用规则高亮")
                .changed()
            {
                actions.save = true;
            }
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if ui.button("新增").clicked() {
                        self.rules.push(new_rule(self.rules.len()));
                        changed = true;
                    }
                    if ui.button("恢复默认").clicked() {
                        self.rules = highlight::default_rules();
                        changed = true;
                    }
                },
            );
        });
        ui.label(
            RichText::new("按列表顺序优先匹配，命中后跳过重叠的后续规则")
                .size(11.5)
                .color(theme::text_faint()),
        );
        ui.add_space(8.0);

        if self.rules.is_empty() {
            ui.label(
                RichText::new("还没有高亮规则")
                    .size(12.5)
                    .color(theme::text_faint()),
            );
        }
        let mut remove = None;
        let count = self.rules.len();
        for (index, rule) in self.rules.iter_mut().enumerate() {
            egui::Frame::new()
                .fill(theme::card())
                .stroke(Stroke::new(1.0_f32, theme::line_soft()))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let enabled = ui.checkbox(&mut rule.enabled, "");
                        if tooltip(enabled, "启用").changed() {
                            changed = true;
                        }
                        let mut color = color_from_hex(&rule.color);
                        let color_button = ui.color_edit_button_srgba(&mut color);
                        if tooltip(color_button, "颜色").changed() {
                            rule.color = color_to_hex(color);
                            changed = true;
                        }
                        if ui
                            .add_sized(
                                [150.0, 26.0],
                                egui::TextEdit::singleline(&mut rule.name)
                                    .font(egui::TextStyle::Monospace),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        if ui.checkbox(&mut rule.bold, "加粗").changed() {
                            changed = true;
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.button("删除").clicked() {
                                    remove = Some(index);
                                }
                                ui.label(
                                    RichText::new(format!("#{}", index + 1))
                                        .size(11.5)
                                        .monospace()
                                        .color(theme::text_faint()),
                                );
                            },
                        );
                    });
                    let width = ui.available_width();
                    let response = ui.add_sized(
                        [width, 26.0],
                        egui::TextEdit::singleline(&mut rule.pattern)
                            .font(egui::TextStyle::Monospace)
                            .hint_text("正则表达式"),
                    );
                    if response.changed() {
                        changed = true;
                    }
                    if !highlight::is_valid_pattern(&rule.pattern) {
                        ui.label(
                            RichText::new("正则语法错误，保存后该条会被跳过")
                                .size(11.5)
                                .color(theme::red()),
                        );
                    }
                });
        }
        if let Some(index) = remove {
            if index < count {
                self.rules.remove(index);
                changed = true;
            }
        }
        if changed {
            settings.highlight_rules = Some(self.rules.clone());
            actions.highlight_rules = true;
            actions.save = true;
        }
    }

    fn recording(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        actions: &mut Actions,
    ) {
        section_title(ui, "日志保存");
        let default_dir = self.default_record_dir.display().to_string();
        let mut dir = settings.record_dir.clone().unwrap_or_default();
        form_row(ui, "保存位置", |ui| {
            let width = (ui.available_width() - 182.0).max(140.0);
            if ui
                .add_sized(
                    [width, 30.0],
                    egui::TextEdit::singleline(&mut dir)
                        .font(egui::TextStyle::Monospace)
                        .vertical_align(egui::Align::Center)
                        .hint_text(default_dir.as_str()),
                )
                .changed()
            {
                settings.record_dir = if dir.trim().is_empty() {
                    None
                } else {
                    Some(dir.clone())
                };
                actions.save = true;
            }
            let browse = ui.add_sized(
                [72.0, 30.0],
                egui::Button::new(RichText::new("浏览…").size(12.5)),
            );
            if tooltip(browse, "选择保存目录").clicked() {
                let mut picker = rfd::FileDialog::new();
                let current = std::path::PathBuf::from(dir.trim());
                if current.is_dir() {
                    picker = picker.set_directory(current);
                }
                if let Some(path) = picker.pick_folder() {
                    dir = path.display().to_string();
                    settings.record_dir = Some(dir.clone());
                    actions.save = true;
                }
            }
            if ui
                .add_sized(
                    [88.0, 30.0],
                    egui::Button::new(RichText::new("恢复默认").size(12.5)),
                )
                .clicked()
            {
                settings.record_dir = None;
                actions.save = true;
            }
        });
        form_row(ui, "保存内容", |ui| {
            egui::ComboBox::from_id_salt("settings-log-mode")
                .selected_text(log_mode_text(&settings.log_mode))
                .width(240.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.log_mode,
                        "text".to_string(),
                        "文本日志（.log）",
                    );
                    ui.selectable_value(
                        &mut settings.log_mode,
                        "raw".to_string(),
                        "原始字节（.bin）",
                    );
                    ui.selectable_value(
                        &mut settings.log_mode,
                        "both".to_string(),
                        "文本 + 原始字节",
                    );
                });
        });
        ui.add_space(4.0);
        if ui
            .checkbox(&mut settings.record_timestamps, "文本日志保存时间戳")
            .changed()
        {
            actions.save = true;
        }
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "关于");
        form_row(ui, "版本", |ui| {
            ui.label(
                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .monospace()
                    .size(12.5)
                    .color(theme::text()),
            );
        });
        form_row(ui, "构建时间", |ui| {
            ui.label(
                RichText::new(build_time_text())
                    .monospace()
                    .size(12.5)
                    .color(theme::text()),
            );
        });
    }
}

fn build_time_text() -> String {
    let seconds = env!("BUILD_TIME_UNIX").parse::<i64>().unwrap_or(0);
    match Local.timestamp_opt(seconds, 0).single() {
        Some(value) => value.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => "-".to_string(),
    }
}

fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(14.0).color(theme::text()));
    ui.add_space(8.0);
}

fn new_rule(index: usize) -> HighlightRule {
    HighlightRule {
        id: format!("rule-{}-{}", serial_core::now_ms(), index),
        name: "新规则".into(),
        pattern: r"\bREPLACE_ME\b".into(),
        color: "#f472b6".into(),
        bold: false,
        enabled: true,
        custom: true,
    }
}

fn font_family_text(value: &str) -> &str {
    if value.is_empty() {
        "默认"
    } else {
        value
    }
}

fn sidebar_side_text(value: &str) -> &'static str {
    if value == "right" {
        "右侧"
    } else {
        "左侧"
    }
}

fn theme_text(value: &str) -> &'static str {
    match value {
        "light" => "浅色",
        "mixed" => "浅色 + 深色终端",
        _ => "深色",
    }
}

fn log_mode_text(value: &str) -> &'static str {
    match value {
        "raw" => "原始字节（.bin）",
        "both" => "文本 + 原始字节",
        _ => "文本日志（.log）",
    }
}

fn color_from_hex(value: &str) -> Color32 {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return theme::text_faint();
    }
    let Ok(value) = u32::from_str_radix(hex, 16) else {
        return theme::text_faint();
    };
    Color32::from_rgb(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    )
}

fn right_click_label(value: &str) -> &'static str {
    RIGHT_CLICK_MODES
        .iter()
        .find(|(name, _)| *name == value)
        .map_or("菜单", |(_, label)| *label)
}

fn color_to_hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

fn format_count(value: usize) -> String {
    let text = value.to_string();
    let mut out = String::new();
    for (index, ch) in text.chars().enumerate() {
        if index > 0 && (text.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
