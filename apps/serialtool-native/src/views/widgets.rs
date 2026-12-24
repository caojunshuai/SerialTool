use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Stroke, Vec2};

use crate::tab::Tab;
use crate::theme;
use crate::views::icons::{self, Icon};

const TAB_CHIP_HEIGHT: f32 = 30.0;
const ICON_BUTTON: f32 = 28.0;

/// 顶栏/侧栏的小提示：比默认 Body 更小、更淡，并用面板色收轻底色。
pub(crate) fn tooltip(response: egui::Response, text: &str) -> egui::Response {
    let mut tip = egui::Tooltip::for_enabled(&response);
    tip.popup = tip.popup.frame(
        egui::Frame::new()
            .fill(theme::panel())
            .stroke(Stroke::new(1.0_f32, theme::line_soft()))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .shadow(egui::epaint::Shadow {
                offset: [0, 2],
                blur: 6,
                spread: 0,
                color: Color32::from_black_alpha(35),
            }),
    );
    tip.show(|ui| {
        ui.label(
            RichText::new(text)
                .size(11.0)
                .monospace()
                .color(theme::text_dim()),
        );
    });
    response
}

pub(crate) fn tab_item(ui: &mut egui::Ui, tab: &Tab, active: bool) -> (bool, bool) {
    let title = tab.title();
    let font = FontId::new(12.5, FontFamily::Proportional);
    let text_width = ui.ctx().fonts(|fonts| {
        fonts
            .layout_no_wrap(title.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    });
    let width = (text_width + 56.0).clamp(78.0, 190.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, TAB_CHIP_HEIGHT), egui::Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    let fill = if active {
        theme::elevated()
    } else if hovered {
        theme::hover()
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, 7.0, fill);
    }
    if active {
        painter.rect_stroke(
            rect,
            7.0,
            Stroke::new(1.0_f32, theme::line()),
            egui::StrokeKind::Inside,
        );
    }

    let dot_color = if tab.session.is_some() {
        theme::accent()
    } else {
        theme::muted()
    };
    painter.circle_filled(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        3.0,
        dot_color,
    );

    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 17.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    let close = ui.interact(
        close_rect,
        ui.id().with(("tab-close", tab.id)),
        egui::Sense::click(),
    );
    let show_close = active || hovered || close.hovered();
    let text_clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 24.0, rect.top()),
        egui::pos2(close_rect.left() - 5.0, rect.bottom()),
    );
    painter.with_clip_rect(text_clip).text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        font,
        if active {
            theme::text()
        } else if hovered {
            theme::text_dim()
        } else {
            theme::text_faint()
        },
    );

    if close.hovered() {
        painter.rect_filled(close_rect, 4.0, theme::press());
    }
    if show_close {
        painter.text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            FontId::new(13.5, FontFamily::Proportional),
            if close.hovered() {
                theme::red()
            } else {
                theme::text_faint()
            },
        );
    }
    if close.clicked() {
        return (false, true);
    }
    (response.clicked(), false)
}

pub(crate) fn plus_button(ui: &mut egui::Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::hover());
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "+",
        FontId::new(17.0, FontFamily::Proportional),
        theme::text_faint(),
    );
    response.clicked()
}

pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    amber: bool,
    dot: bool,
    enabled: bool,
    hint: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ICON_BUTTON), egui::Sense::click());
    let hovered = response.hovered() && enabled;
    // 禁用时不保留激活底色，整颗按钮都按灰色处理。
    let fill = if !enabled {
        Color32::TRANSPARENT
    } else if active {
        if amber {
            theme::amber_tint()
        } else {
            theme::accent_tint()
        }
    } else if hovered {
        theme::hover()
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 6.0, fill);
    }
    let color = if !enabled {
        theme::muted().gamma_multiply(0.45)
    } else if active {
        if amber {
            theme::amber()
        } else {
            theme::accent()
        }
    } else if hovered {
        theme::text()
    } else {
        theme::text_faint()
    };
    icons::paint(ui.painter(), icon, icons::icon_rect(rect.center()), color);
    if dot {
        ui.painter().circle_filled(
            egui::pos2(rect.right() - 7.0, rect.bottom() - 7.0),
            2.0,
            theme::amber(),
        );
    }
    let response = tooltip(response, hint);
    enabled && response.clicked()
}

pub(crate) fn connect_button(ui: &mut egui::Ui, connected: bool, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(74.0, 28.0), egui::Sense::click());
    let (fill, stroke, color) = if connected {
        (theme::red_tint(), theme::red_stroke(), theme::red())
    } else {
        (
            theme::accent_tint(),
            theme::accent_stroke(),
            theme::accent(),
        )
    };
    let (fill, stroke, color) = if enabled {
        (fill, stroke, color)
    } else {
        (
            fill.gamma_multiply(0.5),
            stroke.gamma_multiply(0.5),
            color.gamma_multiply(0.45),
        )
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(
        rect,
        7.0,
        Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    if response.hovered() && enabled {
        painter.rect_filled(rect, 7.0, theme::hover());
    }
    let icon_center = egui::pos2(rect.left() + 17.0, rect.center().y);
    icons::paint(
        painter,
        Icon::Power,
        egui::Rect::from_center_size(icon_center, egui::vec2(14.0, 14.0)),
        color,
    );
    painter.text(
        egui::pos2(rect.left() + 29.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if connected { "断开" } else { "连接" },
        FontId::new(12.0, FontFamily::Proportional),
        color,
    );
    let hint = if connected { "断开连接" } else { "连接" };
    let response = tooltip(response, hint);
    enabled && response.clicked()
}

pub(crate) fn vsep(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(11.0, 16.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0_f32, theme::line()),
    );
}

pub(crate) fn section_header(ui: &mut egui::Ui, title: &str, count: usize) -> bool {
    let mut add = false;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 34.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            ui.add_space(8.0);
            ui.label(RichText::new(title).size(12.0).color(theme::text_dim()));
            ui.label(
                RichText::new(count.to_string())
                    .size(10.0)
                    .monospace()
                    .color(theme::muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(5.0);
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(24.0, 22.0), egui::Sense::click());
                let hovered = response.hovered();
                if hovered {
                    ui.painter().rect_filled(rect, 5.0, theme::hover());
                }
                let color = if hovered {
                    theme::text()
                } else {
                    theme::muted()
                };
                let stroke = Stroke::new(1.2_f32, color);
                let center = rect.center();
                ui.painter().line_segment(
                    [
                        egui::pos2(center.x - 4.5, center.y),
                        egui::pos2(center.x + 4.5, center.y),
                    ],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(center.x, center.y - 4.5),
                        egui::pos2(center.x, center.y + 4.5),
                    ],
                    stroke,
                );
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if tooltip(response, "新增").clicked() {
                    add = true;
                }
            });
        },
    );
    add
}

pub(crate) fn empty_hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).size(12.5).color(theme::text_faint()));
    });
}

pub(crate) fn search_button(
    ui: &mut egui::Ui,
    symbol: &str,
    active: bool,
    hint: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    let fill = if active {
        theme::accent_tint()
    } else if response.hovered() {
        theme::hover()
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 5.0, fill);
    }
    let color = if active {
        theme::accent()
    } else {
        theme::text_faint()
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        symbol,
        FontId::new(12.0, FontFamily::Proportional),
        color,
    );
    tooltip(response, hint)
}

pub(crate) fn top_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0_f32, theme::line()),
    );
}

pub(crate) fn bottom_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, theme::line()),
    );
}
