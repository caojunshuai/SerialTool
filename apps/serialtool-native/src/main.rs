// 发布版不弹控制台窗口；调试版保留控制台方便看日志。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod auth_dialog;
mod backend;
mod crash;
mod dialogs;
mod highlight;
mod history;
mod labels;
mod macros_dialog;
mod palette;
mod recorder;
mod search;
mod selection;
mod settings_dialog;
mod shortcut;
mod stamp;
mod tab;
mod terminal;
mod theme;
mod views;

use eframe::egui;

use crate::app::App;

const MAX_FEED_BYTES: usize = 256 * 1024;
const TAB_HEIGHT: f32 = 34.0;
const ACTIONS_HEIGHT: f32 = 30.0;
const SENDBAR_HEIGHT: f32 = 46.0;
const STATUS_HEIGHT: f32 = 22.0;

/// Ctrl+F 搜索浮层尺寸；终端指针在浮层范围内不响应。
pub(crate) const FIND_WIDTH: f32 = 420.0;
pub(crate) const FIND_HEIGHT: f32 = 36.0;

const SIDEBAR_DEFAULT: f32 = 304.0;
const SIDEBAR_MIN: f32 = 260.0;
const SIDEBAR_MAX: f32 = 560.0;

fn main() -> eframe::Result<()> {
    crash::install(&serial_core::storage::startup_dir());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_title("SerialTool"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        "serialtool-native",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
    if let Err(error) = &result {
        crash::record_error(&error.to_string());
    }
    result
}
