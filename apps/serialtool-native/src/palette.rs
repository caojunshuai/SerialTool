use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor};
use eframe::egui::Color32;

use crate::theme;

const DARK_BG: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x24);
const DARK_FG: Color32 = Color32::from_rgb(0xdc, 0xdf, 0xe4);
const DARK_CURSOR: Color32 = Color32::from_rgb(0x61, 0xaf, 0xef);
const LIGHT_BG: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xfa);
const LIGHT_FG: Color32 = Color32::from_rgb(0x38, 0x3a, 0x42);
const LIGHT_CURSOR: Color32 = Color32::from_rgb(0x01, 0x84, 0xbc);
const DARK_GUTTER: Color32 = Color32::from_rgb(0x18, 0x1b, 0x21);
const LIGHT_GUTTER: Color32 = Color32::from_rgb(0xf2, 0xf3, 0xf5);

/// One Dark ANSI 16 色
const DARK_ANSI: [Color32; 16] = [
    Color32::from_rgb(0x28, 0x2c, 0x34),
    Color32::from_rgb(0xe0, 0x6c, 0x75),
    Color32::from_rgb(0x98, 0xc3, 0x79),
    Color32::from_rgb(0xe5, 0xc0, 0x7b),
    Color32::from_rgb(0x61, 0xaf, 0xef),
    Color32::from_rgb(0xc6, 0x78, 0xdd),
    Color32::from_rgb(0x56, 0xb6, 0xc2),
    Color32::from_rgb(0xdc, 0xdf, 0xe4),
    Color32::from_rgb(0x5c, 0x63, 0x70),
    Color32::from_rgb(0xe0, 0x6c, 0x75),
    Color32::from_rgb(0x98, 0xc3, 0x79),
    Color32::from_rgb(0xe5, 0xc0, 0x7b),
    Color32::from_rgb(0x61, 0xaf, 0xef),
    Color32::from_rgb(0xc6, 0x78, 0xdd),
    Color32::from_rgb(0x56, 0xb6, 0xc2),
    Color32::from_rgb(0xff, 0xff, 0xff),
];

/// One Half Light ANSI 16 色；白色映射成深灰，避免浅底上不可见
const LIGHT_ANSI: [Color32; 16] = [
    Color32::from_rgb(0x1f, 0x23, 0x28),
    Color32::from_rgb(0xc2, 0x3b, 0x3f),
    Color32::from_rgb(0x3f, 0x8f, 0x4f),
    Color32::from_rgb(0x8a, 0x64, 0x00),
    Color32::from_rgb(0x0b, 0x6e, 0x99),
    Color32::from_rgb(0x8a, 0x3d, 0x99),
    Color32::from_rgb(0x0b, 0x7d, 0x8f),
    Color32::from_rgb(0x5f, 0x66, 0x72),
    Color32::from_rgb(0x5f, 0x66, 0x72),
    Color32::from_rgb(0xe4, 0x56, 0x49),
    Color32::from_rgb(0x50, 0xa1, 0x4f),
    Color32::from_rgb(0xc1, 0x84, 0x01),
    Color32::from_rgb(0x01, 0x84, 0xbc),
    Color32::from_rgb(0xa6, 0x26, 0xa4),
    Color32::from_rgb(0x09, 0x97, 0xb3),
    Color32::from_rgb(0x24, 0x27, 0x2e),
];

pub fn bg() -> Color32 {
    if theme::terminal_light() {
        LIGHT_BG
    } else {
        DARK_BG
    }
}

pub fn fg() -> Color32 {
    if theme::terminal_light() {
        LIGHT_FG
    } else {
        DARK_FG
    }
}

/// 时间戳列底色：比终端底略深/略浅，形成独立窄轨但不抢内容。
pub fn gutter_bg() -> Color32 {
    if theme::terminal_light() {
        LIGHT_GUTTER
    } else {
        DARK_GUTTER
    }
}

pub fn cursor_color() -> Color32 {
    if theme::terminal_light() {
        LIGHT_CURSOR
    } else {
        DARK_CURSOR
    }
}

pub fn scrollbar_track() -> Color32 {
    let color = fg();
    let alpha = if theme::terminal_light() { 16 } else { 22 };
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn scrollbar_thumb(hovered: bool) -> Color32 {
    let color = fg();
    let alpha = if theme::terminal_light() {
        if hovered {
            110
        } else {
            70
        }
    } else if hovered {
        130
    } else {
        85
    };
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn ansi() -> &'static [Color32; 16] {
    if theme::terminal_light() {
        &LIGHT_ANSI
    } else {
        &DARK_ANSI
    }
}

pub fn ansi_color(color: AnsiColor) -> Color32 {
    match color {
        AnsiColor::Named(named) => named_color(named),
        AnsiColor::Spec(rgb) => Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        AnsiColor::Indexed(index) => indexed_color(index),
    }
}

pub fn named_color(named: NamedColor) -> Color32 {
    let ansi = ansi();
    match named {
        NamedColor::Black => ansi[0],
        NamedColor::Red => ansi[1],
        NamedColor::Green => ansi[2],
        NamedColor::Yellow => ansi[3],
        NamedColor::Blue => ansi[4],
        NamedColor::Magenta => ansi[5],
        NamedColor::Cyan => ansi[6],
        NamedColor::White => ansi[7],
        NamedColor::BrightBlack => ansi[8],
        NamedColor::BrightRed => ansi[9],
        NamedColor::BrightGreen => ansi[10],
        NamedColor::BrightYellow => ansi[11],
        NamedColor::BrightBlue => ansi[12],
        NamedColor::BrightMagenta => ansi[13],
        NamedColor::BrightCyan => ansi[14],
        NamedColor::BrightWhite => ansi[15],
        NamedColor::Foreground => fg(),
        NamedColor::BrightForeground => {
            if theme::terminal_light() {
                Color32::from_rgb(0x24, 0x27, 0x2e)
            } else {
                Color32::WHITE
            }
        }
        NamedColor::Background => bg(),
        NamedColor::Cursor => cursor_color(),
        NamedColor::DimBlack => ansi[0].gamma_multiply(0.65),
        NamedColor::DimRed => ansi[1].gamma_multiply(0.65),
        NamedColor::DimGreen => ansi[2].gamma_multiply(0.65),
        NamedColor::DimYellow => ansi[3].gamma_multiply(0.65),
        NamedColor::DimBlue => ansi[4].gamma_multiply(0.65),
        NamedColor::DimMagenta => ansi[5].gamma_multiply(0.65),
        NamedColor::DimCyan => ansi[6].gamma_multiply(0.65),
        NamedColor::DimWhite => ansi[7].gamma_multiply(0.65),
        NamedColor::DimForeground => fg().gamma_multiply(0.65),
    }
}

pub fn indexed_color(index: u8) -> Color32 {
    if index < 16 {
        return ansi()[index as usize];
    }
    if index < 232 {
        let value = index - 16;
        let steps = [0u8, 95, 135, 175, 215, 255];
        let r = steps[(value / 36) as usize];
        let g = steps[((value % 36) / 6) as usize];
        let b = steps[(value % 6) as usize];
        return Color32::from_rgb(r, g, b);
    }
    let level = 8 + (index - 232) * 10;
    Color32::from_rgb(level, level, level)
}
