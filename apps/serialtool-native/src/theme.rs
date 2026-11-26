//! One Half Dark 配色、控件样式与界面字体。

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Stroke, TextStyle,
};

pub const APP: Color32 = Color32::from_rgb(0x28, 0x2c, 0x34);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x21, 0x25, 0x2b);
pub const PANEL: Color32 = Color32::from_rgb(0x21, 0x25, 0x2b);
pub const ELEVATED: Color32 = Color32::from_rgb(0x2c, 0x31, 0x3a);
pub const TEXT: Color32 = Color32::from_rgb(0xdc, 0xdf, 0xe4);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xab, 0xb2, 0xbf);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x8b, 0x94, 0xa5);
pub const MUTED: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
pub const ACCENT: Color32 = Color32::from_rgb(0x98, 0xc3, 0x79);
pub const ACCENT_FG: Color32 = Color32::from_rgb(0x02, 0x2c, 0x22);
pub const SKY: Color32 = Color32::from_rgb(0x61, 0xaf, 0xef);
pub const RED: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x75);
pub const AMBER: Color32 = Color32::from_rgb(0xe5, 0xc0, 0x7b);

pub const LINE: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
pub const LINE_SOFT: Color32 = Color32::from_rgba_premultiplied(13, 13, 13, 13);
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);
pub const HOVER_STRONG: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
pub const ACCENT_TINT: Color32 = Color32::from_rgba_premultiplied(0x0f, 0x1c, 0x0a, 22);
pub const ACCENT_STROKE: Color32 =
    Color32::from_rgba_premultiplied(0x56, 0x6e, 0x44, 90);
pub const RED_TINT: Color32 = Color32::from_rgba_premultiplied(0x2a, 0x14, 0x16, 30);
pub const RED_STROKE: Color32 = Color32::from_rgba_premultiplied(0x7e, 0x3d, 0x42, 90);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = APP;
    visuals.window_fill = ELEVATED;
    visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.extreme_bg_color = Color32::from_black_alpha(110);
    visuals.faint_bg_color = Color32::from_white_alpha(8);
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = SKY;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x61, 0xaf, 0xef, 0x59);
    visuals.selection.stroke = Stroke::new(1.0_f32, SKY);

    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);

    visuals.widgets.inactive.bg_fill = HOVER;
    visuals.widgets.inactive.weak_bg_fill = HOVER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);

    visuals.widgets.hovered.bg_fill = HOVER_STRONG;
    visuals.widgets.hovered.weak_bg_fill = HOVER_STRONG;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.active.bg_fill = Color32::from_white_alpha(34);
    visuals.widgets.active.weak_bg_fill = Color32::from_white_alpha(34);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.open.bg_fill = HOVER_STRONG;
    visuals.widgets.open.weak_bg_fill = HOVER_STRONG;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(4);
    }

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    style.spacing.interact_size.y = 22.0;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(10.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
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

    ctx.set_fonts(fonts);
}
