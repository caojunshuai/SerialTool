use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};
use serial_core::{list_ports, Macro, PortInfo, Profile};

use crate::auth_dialog;
use crate::dialogs::ProfileDialog;
use crate::highlight;
use crate::macros_dialog::MacroDialog;
use crate::settings_dialog::{self, SettingsDialog};
use crate::shortcut::Shortcut;
use crate::tab::Tab;
use crate::terminal;
use crate::theme;
use crate::views::widgets::top_line;
use crate::{
    ACTIONS_HEIGHT, FIND_HEIGHT, FIND_WIDTH, SENDBAR_HEIGHT, SIDEBAR_DEFAULT, SIDEBAR_MAX,
    SIDEBAR_MIN, STATUS_HEIGHT, TAB_HEIGHT,
};

const FONT_SIZE_MIN: u32 = 10;
const FONT_SIZE_MAX: u32 = 24;

pub(crate) struct App {
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: usize,
    pub(crate) composer_open: bool,
    pub(crate) next_id: u64,
    pub(crate) next_profile_seq: u64,
    pub(crate) profiles: Vec<Profile>,
    pub(crate) profiles_path: PathBuf,
    pub(crate) ports: Vec<PortInfo>,
    pub(crate) sidebar_width: f32,
    pub(crate) default_record_dir: PathBuf,
    pub(crate) mem_mb: f64,
    pub(crate) last_mem: Instant,
    pub(crate) ctx: egui::Context,
    pub(crate) highlighter: highlight::Highlighter,
    pub(crate) settings: serial_core::Settings,
    pub(crate) settings_path: PathBuf,
    pub(crate) settings_dirty: Option<Instant>,
    pub(crate) dialog: ProfileDialog,
    pub(crate) settings_dialog: SettingsDialog,
    pub(crate) macros: Vec<Macro>,
    pub(crate) macros_path: PathBuf,
    pub(crate) macro_dialog: MacroDialog,
    pub(crate) next_macro_seq: u64,
    pub(crate) looping_macro: Option<String>,
    pub(crate) loop_last: Instant,
}

impl App {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Ctrl+= / Ctrl+- 用于调整终端字号，关闭 egui 自带的整体缩放。
        cc.egui_ctx
            .options_mut(|options| options.zoom_with_keyboard = false);
        let paths = serial_core::storage::AppPaths::resolve();
        let mut settings =
            serial_core::storage::load_json(&paths.settings_file, serial_core::Settings::default());
        normalize_font_family(&mut settings.font_family);
        theme::set_terminal_font(&settings.font_family);
        theme::install_fonts(&cc.egui_ctx);
        // 系统字体列表在后台预热，避免首次打开设置时卡住
        std::thread::spawn(|| {
            theme::system_fonts();
        });
        theme::set_mode(theme::Mode::from_setting(&settings.theme));
        theme::apply(&cc.egui_ctx);
        let profiles = serial_core::storage::load_json(&paths.profiles_file, Vec::new());
        let macros = serial_core::storage::load_json(&paths.macros_file, Vec::new());
        let rules = match settings.highlight_rules.as_deref() {
            Some(rules) => rules.to_vec(),
            None => highlight::default_rules(),
        };
        let highlighter = highlight::Highlighter::new(&rules);

        let mut app = Self {
            tabs: Vec::new(),
            active: 0,
            composer_open: false,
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
            mem_mb: 0.0,
            last_mem: Instant::now(),
            ctx: cc.egui_ctx.clone(),
            highlighter,
            settings,
            settings_path: paths.settings_file.clone(),
            settings_dirty: None,
            dialog: ProfileDialog::new(),
            settings_dialog: SettingsDialog::new(),
            macros,
            macros_path: paths.macros_file.clone(),
            macro_dialog: MacroDialog::new(),
            next_macro_seq: 0,
            looping_macro: None,
            loop_last: Instant::now(),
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

    pub(crate) fn refresh_ports(&mut self) {
        self.ports = list_ports();
    }

    pub(crate) fn save_settings(&self) {
        let _ = serial_core::storage::save_json(&self.settings_path, &self.settings);
    }

    pub(crate) fn record_dir(&self) -> PathBuf {
        self.settings
            .record_dir
            .as_ref()
            .filter(|dir| !dir.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_record_dir.clone())
    }

    pub(crate) fn save_profile(&mut self, profile: Profile) {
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

    pub(crate) fn delete_profile(&mut self, id: &str) {
        self.profiles.retain(|item| item.id != id);
        let _ = serial_core::storage::save_json(&self.profiles_path, &self.profiles);
    }

    pub(crate) fn new_profile_id(&mut self) -> String {
        self.next_profile_seq += 1;
        format!(
            "profile-{}-{}",
            serial_core::now_ms(),
            self.next_profile_seq
        )
    }

    pub(crate) fn save_macro(&mut self, item: Macro) {
        match self
            .macros
            .iter_mut()
            .find(|macro_item| macro_item.id == item.id)
        {
            Some(existing) => {
                *existing = item.clone();
            }
            None => {
                self.macros.push(item.clone());
            }
        }
        let _ = serial_core::storage::save_json(&self.macros_path, &self.macros);
    }

    pub(crate) fn delete_macro(&mut self, id: &str) {
        self.macros.retain(|item| item.id != id);
        if self.looping_macro.as_deref() == Some(id) {
            self.looping_macro = None;
        }
        let _ = serial_core::storage::save_json(&self.macros_path, &self.macros);
    }

    pub(crate) fn new_macro_id(&mut self) -> String {
        self.next_macro_seq += 1;
        format!("macro-{}-{}", serial_core::now_ms(), self.next_macro_seq)
    }

    pub(crate) fn send_macro(&mut self, index: usize) {
        let Some(item) = self.macros.get(index).cloned() else {
            return;
        };
        let bytes = match macro_bytes(&item) {
            Ok(bytes) => bytes,
            Err(err) => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.error = Some(err);
                }
                return;
            }
        };
        if bytes.is_empty() {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if tab.session.is_some() {
                tab.error = None;
                tab.send(&bytes);
            }
        }
    }

    pub(crate) fn send_macro_by_id(&mut self, id: &str) {
        if let Some(index) = self.macros.iter().position(|item| item.id == id) {
            self.send_macro(index);
        }
    }

    pub(crate) fn start_loop(&mut self, id: &str) {
        self.looping_macro = Some(id.to_string());
        self.loop_last = Instant::now();
        self.send_macro_by_id(id);
        self.ctx.request_repaint();
    }

    pub(crate) fn stop_loop(&mut self) {
        self.looping_macro = None;
    }

    pub(crate) fn tick_loop(&mut self, ctx: &egui::Context) {
        let Some(id) = self.looping_macro.clone() else {
            return;
        };
        if self.tabs.is_empty() {
            self.looping_macro = None;
            return;
        }
        let Some(ms) = self
            .macros
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.loop_ms)
        else {
            self.looping_macro = None;
            return;
        };
        let interval = Duration::from_millis(ms.max(50));
        if self.loop_last.elapsed() >= interval {
            self.loop_last = Instant::now();
            self.send_macro_by_id(&id);
        }
        ctx.request_repaint_after(interval.saturating_sub(self.loop_last.elapsed()));
    }

    pub(crate) fn open_profile(&mut self, profile: Profile) {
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

    pub(crate) fn switch_tab(&mut self, index: usize) {
        if index == self.active || index >= self.tabs.len() {
            return;
        }
        self.active = index;
        self.tabs[index].terminal.request_focus();
        self.ctx.request_repaint();
    }

    pub(crate) fn close_tab(&mut self, index: usize, ctx: &egui::Context) {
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
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for tab in &mut self.tabs {
            tab.poll(ctx);
        }

        let auth_open = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.pending_ask.is_some());
        let dialog_open =
            self.dialog.open || self.settings_dialog.open || self.macro_dialog.open || auth_open;
        let search_pressed = shortcut_pressed(ctx, &self.settings.shortcut_search, "Ctrl+F");
        let focus_send_pressed = shortcut_pressed(ctx, &self.settings.shortcut_focus_send, "Alt+S");
        let clear_pressed = shortcut_pressed(ctx, &self.settings.shortcut_clear, "Ctrl+Shift+L");
        if focus_send_pressed && !dialog_open && !self.tabs.is_empty() {
            self.composer_open = true;
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.send_focus = true;
            }
        }
        if clear_pressed && !dialog_open {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.pending_text.clear();
                tab.terminal.clear(ctx);
            }
        }
        if !dialog_open {
            let delta = font_size_delta(ctx);
            if delta != 0 {
                let size = next_font_size(self.settings.font_size, delta);
                if size != self.settings.font_size {
                    self.settings.font_size = size;
                    for tab in &mut self.tabs {
                        tab.terminal.set_font_size(size as f32);
                    }
                    self.settings_dirty = Some(Instant::now());
                    ctx.request_repaint();
                }
            }
        }
        if !dialog_open {
            if let Some(index) = macro_shortcut(ctx) {
                if index < self.macros.len() {
                    self.send_macro(index);
                }
            }
        }
        self.tick_loop(ctx);

        let active = self.active;
        let has_tab = !self.tabs.is_empty();
        if has_tab && !dialog_open {
            self.tabs[active].handle_search_keys(ctx, search_pressed);
            if !self.tabs[active].search.query.is_empty()
                && !self.tabs[active].search.needs_refresh()
                && self.tabs[active].search.growth_ready()
                && self.tabs[active]
                    .search
                    .out_of_date(self.tabs[active].terminal.history())
            {
                self.tabs[active].refresh_search(ctx, false);
            }
            if self.tabs[active].search.needs_refresh() && self.tabs[active].search.ready() {
                self.tabs[active].refresh_search(ctx, true);
            }
        }

        if self.last_mem.elapsed() >= Duration::from_millis(500) {
            self.mem_mb = process_memory_mb();
            self.last_mem = Instant::now();
        }

        egui::TopBottomPanel::bottom("status")
            .exact_height(STATUS_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(theme::panel())
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ctx, |ui| {
                top_line(ui);
                self.status_bar(ui);
            });

        // 侧栏先于顶栏布局：侧栏顶到窗口最上面，标签行/图标行只占终端上方的宽度，
        // 这样标签的左边缘和终端面板对齐。
        if !self.settings.sidebar_hidden {
            let panel = if self.settings.sidebar_side == "right" {
                egui::SidePanel::right("sidebar")
            } else {
                egui::SidePanel::left("sidebar")
            };
            let sidebar = panel
                .resizable(true)
                .default_width(self.sidebar_width)
                .min_width(SIDEBAR_MIN)
                .max_width(SIDEBAR_MAX)
                .frame(
                    egui::Frame::new()
                        .fill(theme::sidebar())
                        .inner_margin(egui::Margin::symmetric(8, 0)),
                )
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
        }

        egui::TopBottomPanel::top("tabs")
            .exact_height(TAB_HEIGHT + ACTIONS_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(theme::app())
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ctx, |ui| {
                self.header(ui);
            });

        if !self.tabs.is_empty() && self.composer_open {
            egui::TopBottomPanel::bottom("sendbar")
                .exact_height(SENDBAR_HEIGHT)
                .frame(
                    egui::Frame::new()
                        .fill(theme::panel())
                        .inner_margin(egui::Margin::symmetric(10, 0)),
                )
                .show(ctx, |ui| {
                    top_line(ui);
                    let index = self.active;
                    self.tabs[index].send_bar(ui);
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::app()))
            .show(ctx, |ui| {
                if self.tabs.is_empty() {
                    let mut create = false;
                    ui.vertical_centered(|ui| {
                        ui.add_space(((ui.available_height() - 150.0) / 2.0).max(0.0));
                        ui.label(
                            RichText::new("还没有打开的连接")
                                .size(16.0)
                                .color(theme::text()),
                        );
                        ui.add_space(6.0);
                        let hint = if self.settings.sidebar_hidden {
                            "侧栏已隐藏，点击顶栏右侧的侧栏图标显示"
                        } else {
                            "在侧栏选择连接配置，或新建一个"
                        };
                        ui.label(RichText::new(hint).size(13.0).color(theme::text_faint()));
                        ui.add_space(18.0);
                        let button = egui::Button::new(
                            RichText::new("+ 新建连接配置")
                                .size(13.5)
                                .color(theme::accent_fg()),
                        )
                        .fill(theme::accent())
                        .corner_radius(8.0)
                        .min_size(egui::vec2(168.0, 36.0));
                        if ui.add(button).clicked() {
                            create = true;
                        }
                    });
                    if create {
                        let id = self.new_profile_id();
                        self.dialog.open_new(&self.ports, id);
                    }
                } else {
                    let index = self.active;
                    let modal_open = dialog_open;
                    let record_root = self.record_dir();
                    let tab = &mut self.tabs[index];
                    let log_dir = tab.session.as_ref().map(|session| {
                        session
                            .recording_info()
                            .map(|info| PathBuf::from(info.dir))
                            .unwrap_or_else(|| record_root.clone())
                    });
                    let capture =
                        modal_open || focus_send_pressed || clear_pressed || tab.search_focus;
                    let clear_shortcut = if self.settings.shortcut_clear.trim().is_empty() {
                        "Ctrl+Shift+L"
                    } else {
                        self.settings.shortcut_clear.as_str()
                    };
                    let highlighter = if self.settings.enhance && !self.highlighter.is_empty() {
                        Some(&self.highlighter)
                    } else {
                        None
                    };
                    let find_rect = if tab.search.open {
                        Some(find_panel_rect(ui.max_rect()))
                    } else {
                        None
                    };
                    let input = {
                        let view = terminal::View {
                            capture_keys: capture,
                            blocked: find_rect.unwrap_or(egui::Rect::NOTHING),
                            matches: &tab.search.matches,
                            current_match: tab.search.current_index(),
                            search_query: &tab.search.query,
                            case_sensitive: tab.search.case_sensitive,
                            use_regex: tab.search.use_regex,
                            timestamps: self.settings.timestamps,
                            alt_screen: tab.terminal.alt_screen(),
                            right_click: terminal::RightClick::from_setting(
                                &self.settings.right_click,
                            ),
                            clear_shortcut,
                            log_dir: log_dir.as_deref(),
                            highlighter,
                        };
                        tab.terminal.show(ui, &view)
                    };
                    tab.send(&input);
                    let (columns, lines) = tab.terminal.term_size();
                    if tab.last_pty_size != Some((columns, lines)) {
                        tab.last_pty_size = Some((columns, lines));
                        if let Some(session) = tab.session.as_mut() {
                            session.resize(columns, lines);
                        }
                    }
                    if let Some(rect) = find_rect {
                        tab.search_overlay(&ctx, rect);
                    }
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

        let macro_result = self.macro_dialog.show(ctx);
        if let Some(item) = macro_result.save {
            self.save_macro(item);
        }

        self.show_auth(ctx);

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
    pub(crate) fn show_auth(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(ask) = tab.pending_ask.as_ref() else {
            return;
        };
        let Some(reply) = tab.auth.show(ctx, ask) else {
            return;
        };
        let Some(ask) = tab.pending_ask.take() else {
            return;
        };
        reply_ask(ask, reply);
    }

    pub(crate) fn apply_settings_actions(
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
        if actions.theme {
            theme::set_mode(theme::Mode::from_setting(&self.settings.theme));
            theme::apply(ctx);
            for tab in &mut self.tabs {
                tab.terminal.refresh_theme();
            }
            ctx.request_repaint();
        }
        if actions.font_size {
            let size = self.settings.font_size.max(6) as f32;
            for tab in &mut self.tabs {
                tab.terminal.set_font_size(size);
            }
        }
        if actions.font_family {
            theme::set_terminal_font(&self.settings.font_family);
            theme::install_fonts(ctx);
            for tab in &mut self.tabs {
                tab.terminal.refresh_fonts();
            }
            ctx.request_repaint();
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

/// 旧版字体取值：maple 映射为系统默认，system 映射为 Consolas
fn normalize_font_family(value: &mut String) {
    match value.as_str() {
        "maple" => value.clear(),
        "system" => *value = "Consolas".to_string(),
        _ => {}
    }
}

fn reply_ask(ask: shell_core::Ask, reply: auth_dialog::Reply) {
    use auth_dialog::Reply;
    use shell_core::Ask;

    match (ask, reply) {
        (Ask::HostKey { reply: tx, .. }, Reply::HostKey(value)) => {
            let _ = tx.send(value);
        }
        (Ask::Passphrase { reply: tx, .. }, Reply::Passphrase(Some(value))) => {
            let _ = tx.send(value);
        }
        (Ask::Password { reply: tx, .. }, Reply::Password(Some(value))) => {
            let _ = tx.send(value);
        }
        _ => {}
    }
}

/// 搜索浮层固定在终端右上角；窗口过窄时向左收，避免越界。
fn find_panel_rect(panel: egui::Rect) -> egui::Rect {
    let x = (panel.right() - 14.0 - FIND_WIDTH).max(panel.left() + 10.0);
    egui::Rect::from_min_size(
        egui::pos2(x, panel.top() + 10.0),
        egui::vec2(FIND_WIDTH, FIND_HEIGHT),
    )
}

/// 终端字号快捷键：Ctrl+= / Ctrl++ 放大，Ctrl+- 缩小。
fn font_size_delta(ctx: &egui::Context) -> i32 {
    ctx.input(|input| {
        let mut delta = 0;
        for event in &input.events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if !modifiers.ctrl || modifiers.alt {
                continue;
            }
            match key {
                egui::Key::Plus | egui::Key::Equals => {
                    delta += 1;
                }
                egui::Key::Minus => {
                    delta -= 1;
                }
                _ => {}
            }
        }
        delta
    })
}

/// 按快捷键调整后的字号，限制在设置页允许的范围内。
fn next_font_size(current: u32, delta: i32) -> u32 {
    let current = current.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX) as i32;
    (current + delta).clamp(FONT_SIZE_MIN as i32, FONT_SIZE_MAX as i32) as u32
}

fn shortcut_pressed(ctx: &egui::Context, text: &str, default: &str) -> bool {
    let Some(shortcut) = Shortcut::parse(text).or_else(|| Shortcut::parse(default)) else {
        return false;
    };
    ctx.input(|input| {
        input
            .events
            .iter()
            .any(|event| shortcut.matches_event(event))
    })
}

fn macro_bytes(item: &Macro) -> Result<Vec<u8>, String> {
    if item.format == "hex" {
        return serial_core::parse_hex(&item.payload);
    }
    let mut bytes = item.payload.as_bytes().to_vec();
    match item.append.as_str() {
        "crlf" => bytes.extend_from_slice(b"\r\n"),
        "cr" => bytes.push(b'\r'),
        "lf" => bytes.push(b'\n'),
        _ => {}
    }
    Ok(bytes)
}

fn macro_shortcut(ctx: &egui::Context) -> Option<usize> {
    ctx.input(|input| {
        input.events.iter().find_map(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return None;
            };
            if !modifiers.ctrl || modifiers.alt || modifiers.shift {
                return None;
            }
            match key {
                egui::Key::Num1 => Some(0),
                egui::Key::Num2 => Some(1),
                egui::Key::Num3 => Some(2),
                egui::Key::Num4 => Some(3),
                egui::Key::Num5 => Some(4),
                egui::Key::Num6 => Some(5),
                egui::Key::Num7 => Some(6),
                egui::Key::Num8 => Some(7),
                egui::Key::Num9 => Some(8),
                _ => None,
            }
        })
    })
}

fn auto_demo() -> bool {
    std::env::args().any(|arg| arg == "--demo")
}

#[cfg(windows)]
fn process_memory_mb() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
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

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Key, Modifiers};

    fn key_event(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn delta(events: Vec<egui::Event>) -> i32 {
        let ctx = egui::Context::default();
        let mut delta = 0;
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                delta = font_size_delta(ctx);
            },
        );
        delta
    }

    #[test]
    fn ctrl_plus_minus_change_font_size() {
        assert_eq!(delta(vec![key_event(Key::Equals, Modifiers::CTRL)]), 1);
        assert_eq!(
            delta(vec![key_event(Key::Plus, Modifiers::CTRL | Modifiers::SHIFT)]),
            1
        );
        assert_eq!(delta(vec![key_event(Key::Minus, Modifiers::CTRL)]), -1);
    }

    #[test]
    fn font_size_shortcut_requires_ctrl_only() {
        assert_eq!(delta(vec![key_event(Key::Equals, Modifiers::NONE)]), 0);
        assert_eq!(delta(vec![key_event(Key::Minus, Modifiers::ALT)]), 0);
        assert_eq!(
            delta(vec![key_event(Key::Minus, Modifiers::CTRL | Modifiers::ALT)]),
            0
        );
    }

    #[test]
    fn font_size_stays_in_range() {
        assert_eq!(next_font_size(13, 1), 14);
        assert_eq!(next_font_size(13, -1), 12);
        assert_eq!(next_font_size(FONT_SIZE_MAX, 1), FONT_SIZE_MAX);
        assert_eq!(next_font_size(FONT_SIZE_MIN, -1), FONT_SIZE_MIN);
    }
}
