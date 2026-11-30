//! One Half 深/浅配色、控件样式与界面字体。

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use fontdb::{Database, FaceInfo, Source, Style};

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
static TERMINAL_FONT: Mutex<String> = Mutex::new(String::new());
static FONT_DB: OnceLock<Database> = OnceLock::new();

const MAPLE_REGULAR: &[u8] = include_bytes!("../assets/fonts/MapleMonoNormal-NF-CN-Regular.ttf");
const SYMBOL_FONT: &str = "term_symbol";
const SYMBOL_FAMILY: &str = "Segoe UI Symbol";

/// 终端字体：空字符串 = 内置字体，其他为系统字体族名。
pub fn set_terminal_font(value: &str) {
    let mut slot = TERMINAL_FONT.lock().unwrap_or_else(|err| err.into_inner());
    slot.clear();
    slot.push_str(value.trim());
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

/// 发送输入框底色：比面板略深/略浅，和终端底色区分。
pub fn field() -> Color32 {
    if light_ui() {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x1c, 0x20, 0x26)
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

pub fn amber_tint() -> Color32 {
    if light_ui() {
        Color32::from_rgba_unmultiplied(193, 132, 1, 22)
    } else {
        Color32::from_rgba_premultiplied(0x28, 0x21, 0x0b, 22)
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
        (
            TextStyle::Heading,
            FontId::new(18.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        ),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    ctx.set_style(style);
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "maple_regular".to_owned(),
        std::sync::Arc::new(FontData::from_static(MAPLE_REGULAR)),
    );
    let chain = vec![
        "maple_regular".to_owned(),
        "NotoEmoji-Regular".to_owned(),
        "emoji-icon-font".to_owned(),
    ];
    fonts
        .families
        .insert(FontFamily::Proportional, chain.clone());
    fonts.families.insert(FontFamily::Monospace, chain);
    let family = terminal_font();
    if family.is_empty() {
        install_builtin_terminal(&mut fonts);
    } else {
        install_system_terminal(&mut fonts, &family);
    }
    install_symbol_fallback(&mut fonts);

    ctx.set_fonts(fonts);
}

fn terminal_font() -> String {
    TERMINAL_FONT
        .lock()
        .map(|slot| slot.clone())
        .unwrap_or_default()
}

/// 内置 Maple Mono Normal NF CN：中英文同一字体、同一基线，中文宽度恰为两格。
fn install_builtin_terminal(fonts: &mut FontDefinitions) {
    fonts.families.insert(
        FontFamily::Name("term".into()),
        vec!["maple_regular".to_owned()],
    );
}

/// 系统字体只取常规字面，缺字回落到内置 Maple。
fn install_system_terminal(fonts: &mut FontDefinitions, family: &str) {
    let bytes = pick_system_face(font_db(), family).and_then(face_bytes);
    let Some((bytes, index)) = bytes else {
        install_builtin_terminal(fonts);
        return;
    };
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    fonts
        .font_data
        .insert("term_custom".to_owned(), Arc::new(data));
    fonts.families.insert(
        FontFamily::Name("term".into()),
        vec!["term_custom".to_owned(), "maple_regular".to_owned()],
    );
}

/// 终端字体缺字时回落到系统符号字体，覆盖 ⏵ ⏸ ⏺ ✻ ✳ 等 Maple 没有的符号。
fn install_symbol_fallback(fonts: &mut FontDefinitions) {
    let Some(face) = pick_system_face(font_db(), SYMBOL_FAMILY) else {
        return;
    };
    let Some((bytes, index)) = face_bytes(face) else {
        return;
    };
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    fonts
        .font_data
        .insert(SYMBOL_FONT.to_owned(), Arc::new(data));
    if let Some(chain) = fonts.families.get_mut(&FontFamily::Name("term".into())) {
        chain.push(SYMBOL_FONT.to_owned());
    }
}

fn font_db() -> &'static Database {
    FONT_DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

/// 系统字体族名（英文名优先），去重后按字母序排列。
pub fn system_fonts() -> &'static [String] {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut names: Vec<String> = Vec::new();
        for face in font_db().faces() {
            let Some((name, _)) = face.families.first() else {
                continue;
            };
            if name.starts_with('@') {
                continue;
            }
            if names.iter().any(|item| item.eq_ignore_ascii_case(name)) {
                continue;
            }
            names.push(name.clone());
        }
        names.sort_by_key(|name| name.to_lowercase());
        names
    })
}

/// 同一族里优先常规字面，其次取字重最接近常规的。
fn pick_system_face<'a>(db: &'a Database, family: &str) -> Option<&'a FaceInfo> {
    db.faces()
        .filter(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(family))
        })
        .min_by_key(|face| {
            let style_rank = if face.style == Style::Normal { 0 } else { 1 };
            style_rank * 10_000 + face.weight.0.abs_diff(400)
        })
}

fn face_bytes(face: &FaceInfo) -> Option<(Vec<u8>, u32)> {
    let bytes = match &face.source {
        Source::File(path) => std::fs::read(path).ok()?,
        Source::Binary(data) => data.as_ref().as_ref().to_vec(),
    };
    Some((bytes, face.index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_fonts_lists_installed_families() {
        let names = system_fonts();
        assert!(!names.is_empty(), "未读到系统字体");
        assert!(
            names
                .iter()
                .any(|name| name.eq_ignore_ascii_case("Consolas")),
            "未找到 Consolas"
        );
    }

    #[test]
    fn terminal_font_covers_status_symbols() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |_| {});
        let font = FontId::new(15.0, FontFamily::Name("term".into()));
        ctx.fonts(|fonts| {
            for symbol in ['⏵', '⏸', '⏺', '✻', '✳', '✢'] {
                assert!(fonts.has_glyph(&font, symbol), "终端字体缺符号 {symbol:?}");
            }
        });
    }

    #[test]
    fn picks_regular_face_and_reads_bytes() {
        let face = pick_system_face(font_db(), "Consolas").expect("未找到 Consolas");
        assert_eq!(face.style, Style::Normal);
        let (bytes, _) = face_bytes(face).expect("读取字体文件失败");
        assert!(bytes.len() > 1024);
    }
}
