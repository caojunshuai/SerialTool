use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor};
use eframe::egui::Color32;

pub const TERM_BG: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x24);
pub const TERM_FG: Color32 = Color32::from_rgb(0xdc, 0xdf, 0xe4);
pub const CURSOR_COLOR: Color32 = Color32::from_rgb(0x61, 0xaf, 0xef);

/// One Dark 配色
pub const ANSI: [Color32; 16] = [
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

pub fn ansi_color(color: AnsiColor) -> Color32 {
    match color {
        AnsiColor::Named(named) => named_color(named),
        AnsiColor::Spec(rgb) => Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        AnsiColor::Indexed(index) => indexed_color(index),
    }
}

pub fn named_color(named: NamedColor) -> Color32 {
    match named {
        NamedColor::Black => ANSI[0],
        NamedColor::Red => ANSI[1],
        NamedColor::Green => ANSI[2],
        NamedColor::Yellow => ANSI[3],
        NamedColor::Blue => ANSI[4],
        NamedColor::Magenta => ANSI[5],
        NamedColor::Cyan => ANSI[6],
        NamedColor::White => ANSI[7],
        NamedColor::BrightBlack => ANSI[8],
        NamedColor::BrightRed => ANSI[9],
        NamedColor::BrightGreen => ANSI[10],
        NamedColor::BrightYellow => ANSI[11],
        NamedColor::BrightBlue => ANSI[12],
        NamedColor::BrightMagenta => ANSI[13],
        NamedColor::BrightCyan => ANSI[14],
        NamedColor::BrightWhite => ANSI[15],
        NamedColor::Foreground => TERM_FG,
        NamedColor::BrightForeground => Color32::WHITE,
        NamedColor::Background => TERM_BG,
        NamedColor::Cursor => CURSOR_COLOR,
        NamedColor::DimBlack => ANSI[0].gamma_multiply(0.65),
        NamedColor::DimRed => ANSI[1].gamma_multiply(0.65),
        NamedColor::DimGreen => ANSI[2].gamma_multiply(0.65),
        NamedColor::DimYellow => ANSI[3].gamma_multiply(0.65),
        NamedColor::DimBlue => ANSI[4].gamma_multiply(0.65),
        NamedColor::DimMagenta => ANSI[5].gamma_multiply(0.65),
        NamedColor::DimCyan => ANSI[6].gamma_multiply(0.65),
        NamedColor::DimWhite => ANSI[7].gamma_multiply(0.65),
        NamedColor::DimForeground => TERM_FG.gamma_multiply(0.65),
    }
}

pub fn indexed_color(index: u8) -> Color32 {
    if index < 16 {
        return ANSI[index as usize];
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
