use std::path::Path;

use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Pos2, Sense, Stroke};

use crate::palette::{bg, fg};

use super::render::selection_bg;
use super::{TerminalView, View};

/// 终端右键行为。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightClick {
    Menu,
    Copy,
    Paste,
}

impl RightClick {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "copy" => Self::Copy,
            "paste" => Self::Paste,
            _ => Self::Menu,
        }
    }
}


/// 右键菜单里选中的操作，绘制结束后统一执行。
#[derive(Default)]
pub(super) struct MenuAction {
    pub(super) copy: bool,
    pub(super) select_all: bool,
    pub(super) clear: bool,
    pub(super) open_log: bool,
}

pub(super) fn menu_item(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    enabled: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 5.0, selection_bg());
    }
    let color = if enabled {
        fg()
    } else {
        fg().gamma_multiply(0.4)
    };
    let painter = ui.painter();
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, FontFamily::Proportional),
        color,
    );
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        shortcut,
        FontId::new(11.0, FontFamily::Proportional),
        color.gamma_multiply(0.75),
    );
    enabled && response.clicked()
}

/// 在资源管理器中打开日志目录
pub(super) fn open_folder(dir: &Path) {
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

impl TerminalView {

    pub(super) fn handle_right_click(
        &mut self,
        response: &egui::Response,
        view: &View<'_>,
        input: &mut Vec<u8>,
    ) -> MenuAction {
        let mut action = MenuAction::default();
        if response.secondary_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                if self.content_rect.contains(pos) {
                    self.menu_pos = Some(pos);
                    match view.right_click {
                        RightClick::Menu => self.menu_open = true,
                        RightClick::Copy => action.copy = true,
                        RightClick::Paste => self.paste_clipboard(input),
                    }
                }
            }
        }
        if view.right_click == RightClick::Menu {
            self.show_menu(response, input, view, &mut action);
        }
        action
    }

    pub(super) fn show_menu(
        &mut self,
        response: &egui::Response,
        input: &mut Vec<u8>,
        view: &View<'_>,
        action: &mut MenuAction,
    ) {
        let has_selection = self.has_selection();
        let mut open = self.menu_open;
        let mut paste = false;
        let frame = egui::Frame::popup(&response.ctx.style())
            .fill(bg())
            .stroke(Stroke::new(1.0_f32, fg().gamma_multiply(0.35)))
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(140),
            })
            .inner_margin(egui::Margin::symmetric(14, 6));
        let popup = egui::Popup::from_response(response)
            .kind(egui::PopupKind::Menu)
            .frame(frame)
            .width(172.0)
            .open_bool(&mut open)
            .at_position(self.menu_pos.unwrap_or(response.rect.left_top()));
        popup.show(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if menu_item(ui, "复制", "Shift+Delete", has_selection) {
                action.copy = true;
                ui.close();
            }
            if menu_item(ui, "粘贴", "Shift+Insert", true) {
                paste = true;
                ui.close();
            }
            if menu_item(ui, "全选", "Ctrl+Shift+A", true) {
                action.select_all = true;
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "清屏", view.clear_shortcut, !view.alt_screen) {
                action.clear = true;
                ui.close();
            }
            if menu_item(ui, "打开日志文件夹", "", view.log_dir.is_some()) {
                action.open_log = true;
                ui.close();
            }
        });
        self.menu_open = open;
        if paste {
            self.paste_clipboard(input);
        }
    }


}

