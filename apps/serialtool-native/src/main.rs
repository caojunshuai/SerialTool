mod highlight;
mod history;
mod palette;
mod search;
mod selection;
mod stamp;
mod terminal;

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui::{Color32, FontData, FontDefinitions, FontFamily};
use serial_core::{
    list_ports, PortInfo, Profile, Session, SessionEvent, SessionWaker,
};

const MAX_FEED_BYTES: usize = 256 * 1024;

const PANEL: Color32 = Color32::from_rgb(0x21, 0x25, 0x2b);
const ERROR: Color32 = Color32::from_rgb(0xf9, 0x26, 0x72);
const OK: Color32 = Color32::from_rgb(0x98, 0xc3, 0x79);
const WARN: Color32 = Color32::from_rgb(0xe6, 0xdb, 0x74);

const BAUD_RATES: [u32; 9] = [
    9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
    1_500_000,
];

struct App {
    terminal: terminal::TerminalView,
    session: Option<Session>,
    error: Option<String>,
    ports: Vec<PortInfo>,
    port_name: String,
    baud_rate: u32,
    data_bits: u8,
    stop_bits: String,
    parity: String,
    flow_control: String,
    dtr: bool,
    rts: bool,
    frame_ms: f32,
    mem_mb: f64,
    last_mem: Instant,
    ctx: egui::Context,
    pending_text: String,
    search: search::SearchState,
    search_open: bool,
    search_focus: bool,
    search_rect: egui::Rect,
    close_search_after: bool,
    timestamps: bool,
    enhance: bool,
    highlighter: highlight::Highlighter,
    settings: serial_core::Settings,
    settings_path: std::path::PathBuf,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let (settings, settings_path) = load_settings();
        let rules = match settings.highlight_rules.as_deref() {
            Some(rules) => rules.to_vec(),
            None => highlight::default_rules(),
        };
        let highlighter = highlight::Highlighter::new(&rules);
        let mut terminal = terminal::TerminalView::new(
            settings.font_size.max(6) as f32,
            settings.max_lines,
        );
        terminal.set_auto_copy(settings.auto_copy);

        let mut app = Self {
            terminal,
            session: None,
            error: None,
            ports: Vec::new(),
            port_name: String::new(),
            baud_rate: 115_200,
            data_bits: 8,
            stop_bits: "1".into(),
            parity: "none".into(),
            flow_control: "none".into(),
            dtr: false,
            rts: false,
            frame_ms: 0.0,
            mem_mb: 0.0,
            last_mem: Instant::now(),
            ctx: cc.egui_ctx.clone(),
            pending_text: String::new(),
            search: search::SearchState::new(),
            search_open: false,
            search_focus: false,
            search_rect: egui::Rect::NOTHING,
            close_search_after: false,
            timestamps: settings.timestamps,
            enhance: settings.enhance,
            highlighter,
            settings,
            settings_path,
        };
        app.refresh_ports();
        if auto_demo() {
            app.port_name = serial_core::demo::DEMO_PORT.to_string();
            app.connect();
        }
        app
    }

    fn refresh_ports(&mut self) {
        self.ports = list_ports();
        if !self
            .ports
            .iter()
            .any(|port| port.port_name == self.port_name)
        {
            self.port_name = self
                .ports
                .first()
                .map(|port| port.port_name.clone())
                .unwrap_or_default();
        }
    }

    fn save_settings(&self) {
        let _ = serial_core::storage::save_json(
            &self.settings_path,
            &self.settings,
        );
    }

    fn profile(&self) -> Profile {
        Profile {
            name: self.port_name.clone(),
            port_name: self.port_name.clone(),
            baud_rate: self.baud_rate,
            data_bits: self.data_bits,
            stop_bits: self.stop_bits.clone(),
            parity: self.parity.clone(),
            flow_control: self.flow_control.clone(),
            dtr: self.dtr,
            rts: self.rts,
            ..Default::default()
        }
    }

    fn connect(&mut self) {
        if self.session.is_some() || self.port_name.is_empty() {
            return;
        }
        self.error = None;
        let profile = self.profile();
        let ctx = self.ctx.clone();
        let waker: SessionWaker = Arc::new(move || ctx.request_repaint());
        match Session::open_with_waker(1, &profile, Some(waker)) {
            Ok(session) => {
                self.pending_text.clear();
                self.terminal.clear(&self.ctx);
                self.session = Some(session);
            }
            Err(err) => {
                self.error = Some(err);
            }
        }
    }

    fn disconnect(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.disconnect();
            while let Some(event) = session.try_recv() {
                if let SessionEvent::Data { text } = event {
                    self.pending_text.push_str(&text);
                }
            }
        }
    }

    fn poll_session(&mut self, ctx: &egui::Context) {
        let mut closed: Option<Option<String>> = None;
        if let Some(session) = &self.session {
            while let Ok(event) = session.events().try_recv() {
                match event {
                    SessionEvent::Data { text } => self.pending_text.push_str(&text),
                    SessionEvent::Closed { message, error } => {
                        closed = Some(message.or_else(|| {
                            if error {
                                Some("连接已断开".into())
                            } else {
                                None
                            }
                        }));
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

        if let Some(message) = closed {
            self.session = None;
            self.error = message;
        }
    }

    fn connection_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("SerialTool");
            ui.separator();
            match &self.session {
                Some(session) => {
                    ui.label(format!(
                        "{} · {} · {}{}{}",
                        session.profile.port_name,
                        session.profile.baud_rate,
                        session.profile.data_bits,
                        parity_label(&session.profile.parity),
                        session.profile.stop_bits
                    ));
                    ui.colored_label(OK, "已连接");
                }
                None => {
                    ui.label("未连接");
                }
            }
            if self.terminal.is_scrolled() {
                ui.colored_label(WARN, "回滚");
            }
            if ui.checkbox(&mut self.timestamps, "时间戳").changed() {
                self.settings.timestamps = self.timestamps;
                self.save_settings();
                ui.ctx().request_repaint();
            }
            let mut enhance = self.enhance;
            if ui.checkbox(&mut enhance, "高亮").changed() {
                self.enhance = enhance;
                self.settings.enhance = enhance;
                self.terminal.clear_galley_cache();
                self.save_settings();
                ui.ctx().request_repaint();
            }
            if ui.button("清屏").clicked() {
                self.pending_text.clear();
                self.terminal.clear(ui.ctx());
            }
            if let Some(error) = &self.error {
                ui.separator();
                ui.colored_label(ERROR, error);
            }
        });
        ui.horizontal(|ui| {
            ui.label(format!("内存 {:.0} MB", self.mem_mb));
            ui.separator();
            ui.label(format!("帧 {:.0} ms", self.frame_ms));
            ui.separator();
            match &self.session {
                Some(session) => {
                    ui.label(format!(
                        "RX {} B · TX {} B",
                        session.counters.rx(),
                        session.counters.tx()
                    ));
                }
                None => {
                    ui.label("空闲");
                }
            }
            ui.separator();
            ui.label(format!("历史 {} 行", self.terminal.history_len()));
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("连接");
        let connected = self.session.is_some();
        ui.add_enabled_ui(!connected, |ui| {
            egui::Grid::new("serial-params")
                .num_columns(2)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label("端口");
                    egui::ComboBox::from_id_salt("port")
                        .selected_text(if self.port_name.is_empty() {
                            "无可用端口".to_string()
                        } else {
                            self.port_name.clone()
                        })
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for port in &self.ports {
                                ui.selectable_value(
                                    &mut self.port_name,
                                    port.port_name.clone(),
                                    &port.label,
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("波特率");
                    egui::ComboBox::from_id_salt("baud")
                        .selected_text(self.baud_rate.to_string())
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for rate in BAUD_RATES {
                                ui.selectable_value(
                                    &mut self.baud_rate,
                                    rate,
                                    rate.to_string(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("数据位");
                    egui::ComboBox::from_id_salt("data-bits")
                        .selected_text(self.data_bits.to_string())
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for bits in 5..=8u8 {
                                ui.selectable_value(
                                    &mut self.data_bits,
                                    bits,
                                    bits.to_string(),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("停止位");
                    egui::ComboBox::from_id_salt("stop-bits")
                        .selected_text(self.stop_bits.clone())
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.stop_bits, "1".into(), "1");
                            ui.selectable_value(&mut self.stop_bits, "2".into(), "2");
                        });
                    ui.end_row();

                    ui.label("校验");
                    egui::ComboBox::from_id_salt("parity")
                        .selected_text(parity_text(&self.parity))
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.parity,
                                "none".into(),
                                "无",
                            );
                            ui.selectable_value(
                                &mut self.parity,
                                "odd".into(),
                                "奇校验",
                            );
                            ui.selectable_value(
                                &mut self.parity,
                                "even".into(),
                                "偶校验",
                            );
                        });
                    ui.end_row();

                    ui.label("流控");
                    egui::ComboBox::from_id_salt("flow")
                        .selected_text(flow_text(&self.flow_control))
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.flow_control,
                                "none".into(),
                                "无",
                            );
                            ui.selectable_value(
                                &mut self.flow_control,
                                "software".into(),
                                "软件",
                            );
                            ui.selectable_value(
                                &mut self.flow_control,
                                "hardware".into(),
                                "硬件",
                            );
                        });
                    ui.end_row();
                });
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if connected {
                if ui.button("断开").clicked() {
                    self.disconnect();
                }
            } else if ui.button("连接").clicked() {
                self.connect();
            }
            if ui.button("刷新端口").clicked() {
                self.refresh_ports();
            }
        });

        ui.add_space(12.0);
        ui.heading("线路电平");
        if ui.checkbox(&mut self.dtr, "DTR").changed() {
            if let Some(session) = self.session.as_mut() {
                let _ = session.set_dtr(self.dtr);
            }
        }
        if ui.checkbox(&mut self.rts, "RTS").changed() {
            if let Some(session) = self.session.as_mut() {
                let _ = session.set_rts(self.rts);
            }
        }

        ui.add_space(12.0);
        ui.separator();
        ui.label("串口连接后可直接在右侧终端输入命令。");
    }

    fn handle_search_keys(&mut self, ctx: &egui::Context) {
        let ctrl_f = ctx.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::F,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.ctrl && !modifiers.alt && !modifiers.shift
                )
            })
        });
        if ctrl_f {
            self.search_open = true;
            self.search_focus = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
            ctx.request_repaint();
        }

        if !self.search_open {
            return;
        }
        let composing = ctx.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        });
        if !composing && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.close_search_after = true;
            return;
        }
        let clicked_outside = ctx.input(|input| {
            input.pointer.primary_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .map(|pos| !self.search_rect.contains(pos))
                    .unwrap_or(false)
        });
        if clicked_outside {
            self.close_search_after = true;
        }
    }

    fn close_search(&mut self) {
        self.search_open = false;
        self.search_focus = false;
        self.search_rect = egui::Rect::NOTHING;
        self.search.reset();
        self.terminal.request_focus(&self.ctx);
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
        self.ctx.request_repaint();
    }

    fn refresh_search(&mut self) {
        let near = self.terminal.view_seq().unwrap_or(0);
        self.search.refresh(self.terminal.history(), near);
        if let Some(seq) = self.search.current_match().map(|item| item.seq) {
            self.terminal.focus_seq(seq);
        }
        self.ctx.request_repaint();
    }

    fn step_search(&mut self, backwards: bool) {
        if self.search.needs_refresh() {
            self.refresh_search();
            return;
        }
        if let Some(seq) = self.search.step(backwards).map(|item| item.seq) {
            self.terminal.focus_seq(seq);
        }
        self.ctx.request_repaint();
    }

    fn search_overlay(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let width = 340.0;
        let left = (rect.right() - width - 16.0).max(rect.left() + 8.0);
        let area = egui::Area::new(egui::Id::new("terminal-search"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(left, rect.top() + 10.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(&ui.ctx().style()).show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        let response = ui.add_sized(
                            [150.0, 22.0],
                            egui::TextEdit::singleline(&mut self.search.query)
                                .hint_text("搜索历史"),
                        );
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
                        let enter = ui.input(|input| {
                            input.events.iter().find_map(|event| {
                                if let egui::Event::Key {
                                    key: egui::Key::Enter,
                                    pressed: true,
                                    modifiers,
                                    ..
                                } = event
                                {
                                    Some(modifiers.shift)
                                } else {
                                    None
                                }
                            })
                        });
                        let ime = ui.input(|input| {
                            input
                                .events
                                .iter()
                                .any(|event| matches!(event, egui::Event::Ime(_)))
                        });
                        if let Some(backwards) = enter {
                            response.request_focus();
                            if !ime {
                                if self.search.needs_refresh() {
                                    self.refresh_search();
                                } else {
                                    self.step_search(backwards);
                                }
                            }
                        }
                        let count = self.search.count_text();
                        if !count.is_empty() {
                            ui.label(count);
                        }
                        if ui
                            .selectable_label(self.search.case_sensitive, "Aa")
                            .on_hover_text("区分大小写")
                            .clicked()
                        {
                            self.search.case_sensitive =
                                !self.search.case_sensitive;
                            self.search.mark_changed();
                        }
                        if ui.button("↑").on_hover_text("上一处").clicked() {
                            self.step_search(true);
                        }
                        if ui.button("↓").on_hover_text("下一处").clicked() {
                            self.step_search(false);
                        }
                        if ui.button("×").on_hover_text("关闭").clicked() {
                            self.close_search_after = true;
                        }
                    });
                });
            });
        self.search_rect = area.response.rect;
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_session(ctx);
        self.handle_search_keys(ctx);
        if self.search_open && self.search.needs_refresh() && self.search.ready() {
            self.refresh_search();
        }
        self.frame_ms = ctx.input(|input| input.stable_dt) * 1000.0;
        if self.last_mem.elapsed() >= Duration::from_millis(500) {
            self.mem_mb = process_memory_mb();
            self.last_mem = Instant::now();
        }

        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::side_top_panel(&ctx.style()).fill(PANEL))
            .show(ctx, |ui| {
                self.connection_bar(ui);
            });

        egui::SidePanel::left("side")
            .default_width(260.0)
            .frame(egui::Frame::side_top_panel(&ctx.style()).fill(PANEL))
            .show(ctx, |ui| {
                self.side_panel(ui);
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let rect = ui.max_rect();
            let capture = self.search_open || self.close_search_after;
            let blocked = if self.search_open {
                self.search_rect
            } else {
                egui::Rect::NOTHING
            };
            let highlighter = if self.enhance && !self.highlighter.is_empty() {
                Some(&self.highlighter)
            } else {
                None
            };
            let view = terminal::View {
                capture_keys: capture,
                blocked,
                matches: &self.search.matches,
                current_match: self.search.current_index(),
                timestamps: self.timestamps,
                highlighter,
            };
            let input = self.terminal.show(ui, &view);
            if !input.is_empty() {
                if let Some(session) = self.session.as_mut() {
                    let _ = session.send_bytes(&input);
                }
            }
            if self.search_open {
                self.search_overlay(ui, rect);
            }
        });

        if self.close_search_after {
            self.close_search_after = false;
            self.close_search();
        }
    }
}

fn parity_label(value: &str) -> &'static str {
    match value {
        "odd" => "O",
        "even" => "E",
        _ => "N",
    }
}

fn parity_text(value: &str) -> &'static str {
    match value {
        "odd" => "奇校验",
        "even" => "偶校验",
        _ => "无",
    }
}

fn flow_text(value: &str) -> &'static str {
    match value {
        "software" => "软件",
        "hardware" => "硬件",
        _ => "无",
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let cjk_loaded = if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\msyh.ttc") {
        fonts
            .font_data
            .insert("cjk".to_owned(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "cjk".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("cjk".to_owned());
        true
    } else {
        false
    };

    for (family, file) in [
        ("term", "consola.ttf"),
        ("term_bold", "consolab.ttf"),
        ("term_italic", "consolai.ttf"),
        ("term_bold_italic", "consolaz.ttf"),
    ] {
        let path = format!(r"C:\Windows\Fonts\{file}");
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts
            .font_data
            .insert(family.to_owned(), std::sync::Arc::new(FontData::from_owned(bytes)));
        let mut chain = vec![family.to_owned()];
        if cjk_loaded {
            chain.push("cjk".to_owned());
        }
        fonts
            .families
            .insert(FontFamily::Name(family.into()), chain);
    }

    ctx.set_fonts(fonts);
}

fn load_settings() -> (serial_core::Settings, std::path::PathBuf) {
    let paths = serial_core::storage::AppPaths::resolve();
    let settings = serial_core::storage::load_json(
        &paths.settings_file,
        serial_core::Settings::default(),
    );
    (settings, paths.settings_file)
}

fn auto_demo() -> bool {
    std::env::args().any(|arg| arg == "--demo")
}

#[cfg(windows)]
fn process_memory_mb() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        PROCESS_MEMORY_COUNTERS_EX2,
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

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_title("SerialTool"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "serialtool-native",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
