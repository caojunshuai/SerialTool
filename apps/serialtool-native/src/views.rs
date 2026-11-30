mod cards;
pub(crate) mod widgets;

use eframe::egui::{self, RichText, Stroke};

use crate::app::App;
use crate::labels::{format_bytes, status_target};
use crate::theme;
use crate::TAB_HEIGHT;

use cards::{macro_card, profile_card};
use widgets::{
    bottom_line, empty_hint, plus_button, section_header, settings_button, tab_item,
    toolbar_toggle,
};

impl App {

    pub(crate) fn tabs_bar(&mut self, ui: &mut egui::Ui) {
        let mut select = None;
        let mut close = None;
        let mut create = false;
        let mut open_settings = false;
        let mut toggle_sidebar = false;
        let sidebar_visible = !self.settings.sidebar_hidden;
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
                    let label = if sidebar_visible {
                        "隐藏侧栏"
                    } else {
                        "显示侧栏"
                    };
                    let button = egui::Button::new(
                        RichText::new(label)
                            .size(12.5)
                            .color(theme::text_faint()),
                    )
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(Stroke::NONE);
                    if ui.add(button).clicked() {
                        toggle_sidebar = true;
                    }
                },
            );
        });
        bottom_line(ui);

        if toggle_sidebar {
            self.settings.sidebar_hidden = !self.settings.sidebar_hidden;
            self.save_settings();
        }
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

    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let index = self.active;
        let connected = self.tabs[index].session.is_some();
        let recording = self.tabs[index]
            .session
            .as_ref()
            .map(|session| session.is_recording())
            .unwrap_or(false);
        let timestamps = self.settings.timestamps;
        let enhance = self.settings.enhance;
        let alt_screen = self.tabs[index].terminal.alt_screen();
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
            if ui
                .add_enabled_ui(!alt_screen, |ui| toolbar_toggle(ui, false, "清屏"))
                .inner
            {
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

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) {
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

    pub(crate) fn status_bar(&self, ui: &mut egui::Ui) {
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

