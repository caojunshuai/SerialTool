mod cards;
pub(crate) mod icons;
pub(crate) mod widgets;

use eframe::egui::{self, RichText};

use crate::app::App;
use crate::labels::{format_bytes, status_target};
use crate::theme;
use crate::{ACTIONS_HEIGHT, TAB_HEIGHT};

use cards::{macro_card, profile_card};
use icons::Icon;
use widgets::{
    bottom_line, connect_button, empty_hint, icon_button, plus_button, section_header, tab_item,
    vsep,
};

const TAB_STRIP_HEIGHT: f32 = 30.0;

impl App {
    /// 顶栏两行：标签行 + 图标行。侧栏先于顶栏布局，所以这两行从终端左边缘开始。
    pub(crate) fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let index = self.active;
        let has_tab = !self.tabs.is_empty();
        let (connected, recording, alt_screen, search_open) = match self.tabs.get(index) {
            Some(tab) => (
                tab.session.is_some(),
                tab.session
                    .as_ref()
                    .map(|session| session.is_recording())
                    .unwrap_or(false),
                tab.terminal.alt_screen(),
                tab.search.open,
            ),
            None => (false, false, false, false),
        };
        let timestamps = self.settings.timestamps;
        let enhance = self.settings.enhance;
        let sidebar_visible = !self.settings.sidebar_hidden;
        let composer_open = self.composer_open;

        let mut select = None;
        let mut close = None;
        let mut create = false;
        let mut open_settings = false;
        let mut toggle_sidebar = false;
        let mut search_clicked = false;
        let mut toggle_connect = false;
        let mut toggle_record = false;
        let mut toggle_timestamps = false;
        let mut toggle_enhance = false;
        let mut toggle_composer = false;
        let mut clear = false;

        let width = ui.available_width();
        // 两行之间不要默认的纵向 item spacing，否则图标行会被顶到面板外裁掉。
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.allocate_ui_with_layout(
            egui::vec2(width, TAB_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let list_width = (ui.available_width() - 36.0).max(80.0);
                    // ScrollArea 总是从可用区域顶部开始占位，不会跟随 horizontal_centered
                    // 垂直居中；这里先按标签条高度显式居中分配，再在里面做横向滚动。
                    let (list_rect, _) = ui.allocate_exact_size(
                        egui::vec2(list_width, TAB_STRIP_HEIGHT),
                        egui::Sense::hover(),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(list_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("session-tabs")
                                .max_width(list_width)
                                .max_height(TAB_STRIP_HEIGHT)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        for index in 0..self.tabs.len() {
                                            let (tab_clicked, tab_close) = tab_item(
                                                ui,
                                                &self.tabs[index],
                                                index == self.active,
                                            );
                                            if tab_close {
                                                close = Some(index);
                                            } else if tab_clicked {
                                                select = Some(index);
                                            }
                                        }
                                    });
                                });
                        },
                    );
                    if plus_button(ui) {
                        create = true;
                    }
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(width, ACTIONS_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // 左：连接 │ 侧栏 / 时间戳 / 高亮 / 日志 / 清屏
                    if connect_button(ui, connected, has_tab) {
                        toggle_connect = true;
                    }
                    vsep(ui);
                    if icon_button(
                        ui,
                        Icon::Sidebar,
                        sidebar_visible,
                        false,
                        false,
                        true,
                        if sidebar_visible {
                            "隐藏侧栏"
                        } else {
                            "显示侧栏"
                        },
                    ) {
                        toggle_sidebar = true;
                    }
                    if icon_button(
                        ui,
                        Icon::Clock,
                        timestamps,
                        false,
                        false,
                        has_tab,
                        "显示时间戳",
                    ) {
                        toggle_timestamps = true;
                    }
                    if icon_button(
                        ui,
                        Icon::Highlight,
                        enhance,
                        false,
                        false,
                        has_tab && connected,
                        "日志高亮",
                    ) {
                        toggle_enhance = true;
                    }
                    if icon_button(
                        ui,
                        Icon::Record,
                        recording,
                        true,
                        recording,
                        has_tab && connected,
                        if recording {
                            "停止保存"
                        } else {
                            "保存日志"
                        },
                    ) {
                        toggle_record = true;
                    }
                    if icon_button(
                        ui,
                        Icon::Clear,
                        false,
                        false,
                        false,
                        has_tab && !alt_screen,
                        "清屏（Ctrl+Shift+L）",
                    ) {
                        clear = true;
                    }
                    // 右：搜索 / 输入条 │ 设置
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Settings, false, false, false, true, "设置") {
                            open_settings = true;
                        }
                        vsep(ui);
                        if icon_button(
                            ui,
                            Icon::Compose,
                            composer_open,
                            false,
                            false,
                            has_tab,
                            "发送栏（Alt+S）",
                        ) {
                            toggle_composer = true;
                        }
                        if icon_button(
                            ui,
                            Icon::Search,
                            search_open,
                            false,
                            false,
                            has_tab,
                            "搜索终端内容（Ctrl+F）",
                        ) {
                            search_clicked = true;
                        }
                    });
                });
            },
        );
        bottom_line(ui);

        if let Some(index) = select {
            self.switch_tab(index);
        }
        if let Some(index) = close {
            self.close_tab(index, &ctx);
        }

        if toggle_sidebar {
            self.settings.sidebar_hidden = !self.settings.sidebar_hidden;
            self.save_settings();
        }
        if open_settings {
            self.settings_dialog
                .open(&self.settings, &self.default_record_dir);
        }
        if create {
            let id = self.new_profile_id();
            self.dialog.open_new(&self.ports, id);
        }
        if toggle_composer {
            self.composer_open = !composer_open;
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.send_focus = self.composer_open;
                if !self.composer_open {
                    tab.terminal.request_focus();
                }
            }
            ctx.request_repaint();
        }

        let index = self.active;
        if !self.tabs.is_empty() {
            if search_clicked {
                let tab = &mut self.tabs[index];
                if tab.search.open {
                    tab.search.open = false;
                    tab.search_focus = false;
                    tab.search.reset();
                    tab.terminal.request_focus();
                } else {
                    tab.search.open = true;
                    tab.search_focus = true;
                }
                ctx.request_repaint();
            }
            if toggle_timestamps {
                self.settings.timestamps = !timestamps;
                self.save_settings();
                ctx.request_repaint();
            }
            if toggle_enhance {
                self.settings.enhance = !enhance;
                for tab in &mut self.tabs {
                    tab.terminal.clear_galley_cache();
                }
                self.save_settings();
                ctx.request_repaint();
            }
            if clear {
                self.tabs[index].pending_text.clear();
                self.tabs[index].terminal.clear(&ctx);
            }
            if toggle_connect {
                if connected {
                    self.tabs[index].disconnect(&ctx);
                } else {
                    self.tabs[index].connect(&ctx);
                }
            }
            if toggle_record {
                let mode = self.settings.log_mode.clone();
                let dir = self.record_dir();
                let record_timestamps = self.settings.record_timestamps;
                self.tabs[index].toggle_recording(&ctx, &dir, &mode, record_timestamps);
            }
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

        // 侧栏顶到窗口最上面：分组头和标签行同为 34px，中心自然对齐。
        let profile_max = (ui.available_height() * 0.6).max(140.0);
        let active_id = self
            .tabs
            .get(self.active)
            .map(|tab| tab.profile.id.clone());
        if section_header(ui, "连接配置", self.profiles.len()) {
            create = true;
        }

        egui::ScrollArea::vertical()
            .id_salt("profile-list")
            .max_height(profile_max)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(2.0);
                for profile in &self.profiles {
                    let tab = self.tabs.iter().find(|tab| tab.profile.id == profile.id);
                    let connected = tab.map(|tab| tab.session.is_some()).unwrap_or(false);
                    let opened = tab.is_some();
                    let active = active_id.as_deref() == Some(profile.id.as_str());
                    let (clicked, edit_clicked, delete_clicked) =
                        profile_card(ui, profile, connected, active, opened);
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

        ui.add_space(12.0);
        if section_header(ui, "快捷发送", self.macros.len()) {
            macro_create = true;
        }
        let macro_max = (ui.available_height() - 4.0).max(60.0);
        egui::ScrollArea::vertical()
            .id_salt("macro-list")
            .max_height(macro_max)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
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
            if let Some(profile) = self.profiles.iter().find(|item| item.id == id).cloned() {
                self.dialog.open_edit(&profile);
            }
        }
        if let Some(id) = delete {
            self.delete_profile(&id);
        }
        if let Some(id) = open {
            if let Some(profile) = self.profiles.iter().find(|item| item.id == id).cloned() {
                self.open_profile(profile);
            }
        }
        if macro_create {
            let id = self.new_macro_id();
            self.macro_dialog.open_new(id);
        }
        if let Some(id) = macro_edit {
            if let Some(item) = self.macros.iter().find(|item| item.id == id).cloned() {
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
            ui.spacing_mut().item_spacing.x = 8.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
            let color = if connected {
                theme::accent()
            } else {
                theme::muted()
            };
            ui.painter().circle_filled(rect.center(), 3.0, color);

            let text = match tab {
                Some(tab) if !tab.profile.port_name.is_empty() => status_target(&tab.profile),
                _ => "未连接".to_string(),
            };
            ui.label(
                RichText::new(text)
                    .size(10.5)
                    .monospace()
                    .color(if connected {
                        theme::accent()
                    } else {
                        theme::text_dim()
                    }),
            );

            ui.label(
                RichText::new("|")
                    .size(10.5)
                    .monospace()
                    .color(theme::muted()),
            );
            let (rx, tx) = tab
                .and_then(|tab| tab.session.as_ref())
                .map(|session| session.counters())
                .unwrap_or((0, 0));
            ui.label(
                RichText::new(format!("RX {}  TX {}", format_bytes(rx), format_bytes(tx)))
                    .size(10.5)
                    .monospace()
                    .color(theme::text_faint()),
            );

            if let Some(tab) = tab {
                ui.label(
                    RichText::new("|")
                        .size(10.5)
                        .monospace()
                        .color(theme::muted()),
                );
                ui.label(
                    RichText::new(format!(
                        "行 {} / {}",
                        tab.terminal.history_len(),
                        self.settings.max_lines
                    ))
                    .size(10.5)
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
                            .size(10.5)
                            .monospace()
                            .color(theme::muted()),
                    );
                    ui.label(
                        RichText::new("● 保存中")
                            .size(10.5)
                            .monospace()
                            .color(theme::amber()),
                    );
                }
                if let Some(error) = &tab.error {
                    ui.label(
                        RichText::new("|")
                            .size(10.5)
                            .monospace()
                            .color(theme::muted()),
                    );
                    ui.label(RichText::new(error).size(10.5).color(theme::red()));
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!("{} 个会话", self.tabs.len()))
                        .size(10.5)
                        .monospace()
                        .color(theme::text_faint()),
                );
                ui.label(
                    RichText::new("|")
                        .size(10.5)
                        .monospace()
                        .color(theme::muted()),
                );
                ui.label(
                    RichText::new(format!("内存 {:.0} MB", self.mem_mb))
                        .size(10.5)
                        .monospace()
                        .color(theme::text_faint()),
                );
            });
        });
    }
}
