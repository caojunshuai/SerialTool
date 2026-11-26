//! One Half 深/浅配色、控件样式与界面字体。

use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Stroke, TextStyle,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
    Mixed,
}

impl Mode {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "mixed" => Self::Mixed,
            _ => Self::Dark,
        }
    }

    /// 终端是否用浅色配色（只有纯浅色主题）。
    pub fn terminal_light(self) -> bool {
        matches!(self, Self::Light)
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);
static TERMINAL_FONT: AtomicU8 = AtomicU8::new(0);

const MAPLE_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/MapleMonoNormal-NF-CN-Regular.ttf");
const MAPLE_BOLD: &[u8] =
    include_bytes!("../assets/fonts/MapleMonoNormal-NF-CN-Medium.ttf");
const MAPLE_ITALIC: &[u8] = include_bytes!("../assets/fonts/MapleMono-NF-Italic.ttf");

/// 终端字体：0 = 内置 Maple Mono Normal NF CN，1 = 系统等宽字体。
pub fn set_terminal_font(value: &str) {
    TERMINAL_FONT.store(if value == "system" { 1 } else { 0 }, Ordering::Relaxed);
}

/// 界面里中英数混排的小字号文本：中文、拉丁、数字同字体同基线。
pub fn ui_mono() -> FontFamily {
    FontFamily::Name("ui_mono".into())
}

pub fn set_mode(mode: Mode) {
    CURRENT.store(mode as u8, Ordering::Relaxed);
}

pub fn mode() -> Mode {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Mode::Light,
        2 => Mode::Mixed,
        _ => Mode::Dark,
    }
}

pub fn terminal_light() -> bool {
    mode().terminal_light()
}

fn light_ui() -> bool {
    matches!(mode(), Mode::Light | Mode::Mixed)
}

pub fn app() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0xf6, 0xf7, 0xf9)
    } else {
        Color32::from_rgb(0x28, 0x2c, 0x34)
    }
}

pub fn sidebar() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0xe9, 0xec, 0xf0)
    } else {
        Color32::from_rgb(0x21, 0x25, 0x2b)
    }
}

pub fn panel() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0xee, 0xf1, 0xf4)
    } else {
        Color32::from_rgb(0x21, 0x25, 0x2b)
    }
}

pub fn elevated() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0xff, 0xff, 0xff)
    } else {
        Color32::from_rgb(0x2c, 0x31, 0x3a)
    }
}

pub fn text() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0x33, 0x37, 0x40)
    } else {
        Color32::from_rgb(0xdc, 0xdf, 0xe4)
    }
}

pub fn text_dim() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0x5f, 0x66, 0x72)
    } else {
        Color32::from_rgb(0xab, 0xb2, 0xbf)
    }
}

pub fn text_faint() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0x6b, 0x72, 0x80)
    } else {
        Color32::from_rgb(0x8b, 0x94, 0xa5)
    }
}

pub fn muted() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0x8a, 0x91, 0x9c)
    } else {
        Color32::from_rgb(0x6b, 0x72, 0x80)
    }
}

pub fn accent() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0x2f, 0x7d, 0x42)
    } else {
        Color32::from_rgb(0x98, 0xc3, 0x79)
    }
}

pub fn accent_fg() -> Color32 {
    if light_ui() {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x02, 0x2c, 0x22)
    }
}

pub fn sky() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0x01, 0x84, 0xbc)
    } else {
        Color32::from_rgb(0x61, 0xaf, 0xef)
    }
}

pub fn red() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0xd0, 0x44, 0x3f)
    } else {
        Color32::from_rgb(0xe0, 0x6c, 0x75)
    }
}

pub fn amber() -> Color32 {
    if light_ui() {
        Color32::from_rgb(0xc1, 0x84, 0x01)
    } else {
        Color32::from_rgb(0xe5, 0xc0, 0x7b)
    }
}

pub fn line() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 31)
    } else {
        Color32::from_rgba_premultiplied(26, 26, 26, 26)
    }
}

pub fn line_soft() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 15)
    } else {
        Color32::from_rgba_premultiplied(13, 13, 13, 13)
    }
}

pub fn card() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 7)
    } else {
        Color32::from_white_alpha(5)
    }
}

pub fn card_hover() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 14)
    } else {
        Color32::from_white_alpha(11)
    }
}

pub fn hover() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 13)
    } else {
        Color32::from_rgba_premultiplied(15, 15, 15, 15)
    }
}

pub fn hover_strong() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 20)
    } else {
        Color32::from_rgba_premultiplied(26, 26, 26, 26)
    }
}

pub fn press() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(15, 23, 42, 30)
    } else {
        Color32::from_rgba_premultiplied(34, 34, 34, 34)
    }
}

pub fn accent_tint() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(47, 125, 66, 22)
    } else {
        Color32::from_rgba_premultiplied(0x0f, 0x1c, 0x0a, 22)
    }
}

pub fn accent_stroke() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(47, 125, 66, 90)
    } else {
        Color32::from_rgba_premultiplied(0x56, 0x6e, 0x44, 90)
    }
}

pub fn sky_tint() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(1, 132, 188, 20)
    } else {
        Color32::from_rgba_premultiplied(0x0d, 0x1c, 0x24, 26)
    }
}

pub fn sky_stroke() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(1, 132, 188, 90)
    } else {
        Color32::from_rgba_premultiplied(0x3d, 0x56, 0x6b, 90)
    }
}

pub fn red_tint() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(208, 68, 63, 26)
    } else {
        Color32::from_rgba_premultiplied(0x2a, 0x14, 0x16, 30)
    }
}

pub fn red_stroke() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(208, 68, 63, 90)
    } else {
        Color32::from_rgba_premultiplied(0x7e, 0x3d, 0x42, 90)
    }
}

pub fn apply(ctx: &egui::Context) {
    let light = light_ui();
    ctx.set_theme(if light {
        egui::ThemePreference::Light
    } else {
        egui::ThemePreference::Dark
    });
    let mut style = (*ctx.style()).clone();
    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };

    visuals.panel_fill = app();
    visuals.window_fill = elevated();
    visuals.window_stroke = Stroke::new(1.0_f32, line());
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if light { 48 } else { 110 }),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if light { 32 } else { 80 }),
    };
    visuals.extreme_bg_color = if light {
        Color32::WHITE
    } else {
        Color32::from_black_alpha(110)
    };
    visuals.faint_bg_color = hover();
    visuals.override_text_color = Some(text());
    visuals.hyperlink_color = sky();
    visuals.selection.bg_fill = if light {
        Color32::from_rgba_unmultiplied(1, 132, 188, 60)
    } else {
        Color32::from_rgba_unmultiplied(97, 175, 239, 89)
    };
    visuals.selection.stroke = Stroke::new(1.0_f32, sky());

    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text_dim());

    visuals.widgets.inactive.bg_fill = hover();
    visuals.widgets.inactive.weak_bg_fill = hover();
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, line());
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text_dim());

    visuals.widgets.hovered.bg_fill = hover_strong();
    visuals.widgets.hovered.weak_bg_fill = hover_strong();
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, line());
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, text());

    visuals.widgets.active.bg_fill = press();
    visuals.widgets.active.weak_bg_fill = press();
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, line());
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, text());

    visuals.widgets.open.bg_fill = hover_strong();
    visuals.widgets.open.weak_bg_fill = hover_strong();
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, line());
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, text());

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(6);
    }

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 5.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.menu_margin = egui::Margin::same(8);
    style.text_styles = [
        (TextStyle::Heading, FontId::new(18.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    ctx.set_style(style);
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, file) in [("ui", "segoeui.ttf"), ("cjk", "msyh.ttc")] {
        let path = format!(r"C:\Windows\Fonts\{file}");
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), std::sync::Arc::new(FontData::from_owned(bytes)));
        }
    }
    let mut proportional = Vec::new();
    for name in ["ui", "cjk"] {
        if fonts.font_data.contains_key(name) {
            proportional.push(name.to_owned());
        }
    }
    proportional.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);

    let cjk_loaded = fonts.font_data.contains_key("cjk");
    if cjk_loaded {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("cjk".to_owned());
    }
    fonts.font_data.insert(
        "maple_regular".to_owned(),
        std::sync::Arc::new(FontData::from_static(MAPLE_REGULAR)),
    );
    let mut ui_mono = vec!["maple_regular".to_owned()];
    if cjk_loaded {
        ui_mono.push("cjk".to_owned());
    }
    fonts
        .families
        .insert(FontFamily::Name("ui_mono".into()), ui_mono);
    if TERMINAL_FONT.load(Ordering::Relaxed) == 0 {
        install_maple_terminal(&mut fonts);
    } else {
        install_system_terminal(&mut fonts, cjk_loaded);
    }

    ctx.set_fonts(fonts);
}

/// 内置 Maple Mono Normal NF CN：中英文同一字体、同一基线，中文宽度恰为两格。
fn install_maple_terminal(fonts: &mut FontDefinitions) {
    for (name, bytes) in [
        ("maple_regular", MAPLE_REGULAR),
        ("maple_bold", MAPLE_BOLD),
        ("maple_italic", MAPLE_ITALIC),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), std::sync::Arc::new(FontData::from_static(bytes)));
    }
    for (family, chain) in [
        ("term", vec!["maple_regular"]),
        ("term_bold", vec!["maple_bold", "maple_regular"]),
        ("term_italic", vec!["maple_italic", "maple_regular"]),
        ("term_bold_italic", vec!["maple_italic", "maple_bold"]),
    ] {
        fonts.families.insert(
            FontFamily::Name(family.into()),
            chain.into_iter().map(str::to_owned).collect(),
        );
    }
}

fn install_system_terminal(fonts: &mut FontDefinitions, cjk_loaded: bool) {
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
        fonts.font_data.insert(
            family.to_owned(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        let mut chain = vec![family.to_owned()];
        if cjk_loaded {
            chain.push("cjk".to_owned());
        }
        fonts
            .families
            .insert(FontFamily::Name(family.into()), chain);
    }
}
