use eframe::egui::{self, Color32, FontId, RichText, Stroke};

use crate::tab::Tab;
use crate::theme;
use crate::{TAB_HEIGHT, TAB_WIDTH};

pub(crate) fn tab_item(
    ui: &mut egui::Ui,
    index: usize,
    tab: &Tab,
    active: bool,
) -> (bool, bool) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(TAB_WIDTH, TAB_HEIGHT),
        egui::Sense::click(),
    );
    let painter = ui.painter();
    let top_round = egui::CornerRadius {
        nw: 8,
        ne: 8,
        sw: 0,
        se: 0,
    };
    if active {
        painter.rect_filled(rect, top_round, theme::elevated());
    } else if response.hovered() {
        painter.rect_filled(rect, top_round, theme::hover());
    }
    painter.vline(
        rect.right() - 0.5,
        rect.y_range(),
        Stroke::new(1.0_f32, theme::line()),
    );

    let dot = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::vec2(7.0, 7.0),
    );
    let dot_color = if tab.session.is_some() {
        if active {
            theme::sky()
        } else {
            theme::accent()
        }
    } else {
        theme::muted()
    };
    painter.circle_filled(dot.center(), 3.5, dot_color);

    let text = format!("{}. {}", index + 1, tab.title());
    let clip = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 30.0, rect.top()),
        egui::pos2(rect.right() - 30.0, rect.bottom()),
    );
    painter.with_clip_rect(clip).text(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::monospace(12.5),
        if active {
            theme::text()
        } else {
            theme::text_faint()
        },
    );

    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 18.0, rect.center().y),
        egui::vec2(22.0, 22.0),
    );
    let close = ui.interact(
        close_rect,
        ui.id().with(("tab-close", tab.id)),
        egui::Sense::click(),
    );
    if close.hovered() {
        ui.painter()
            .rect_filled(close_rect, 5.0, theme::hover_strong());
    }
    if active || response.hovered() || close.hovered() {
        ui.painter().text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            FontId::proportional(14.5),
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
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 2.5),
                rect.max,
            ),
            0.0,
            theme::sky(),
        );
    }
    (response.clicked(), false)
}

pub(crate) fn plus_button(ui: &mut egui::Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(44.0, TAB_HEIGHT),
        egui::Sense::click(),
    );
    let button = rect.shrink(5.0);
    if response.hovered() {
        ui.painter().rect_filled(button, 6.0, theme::hover());
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "+",
        FontId::proportional(17.0),
        theme::text_faint(),
    );
    response.clicked()
}

pub(crate) fn section_header(ui: &mut egui::Ui, title: &str, count: usize) -> bool {
    let mut add = false;
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 38.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(14.0);
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .color(theme::text_dim()),
            );
            let pill = egui::Frame::new()
                .fill(theme::card())
                .corner_radius(5.0)
                .inner_margin(egui::Margin::symmetric(6, 1));
            pill.show(ui, |ui| {
                ui.label(
                    RichText::new(count.to_string())
                        .size(11.0)
                        .monospace()
                        .color(theme::text_faint()),
                );
            });
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(10.0);
                    let text = RichText::new("+").size(16.0).color(theme::text_faint());
                    if ui
                        .add(
                            egui::Button::new(text)
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(egui::vec2(26.0, 26.0)),
                        )
                        .on_hover_text("新增")
                        .clicked()
                    {
                        add = true;
                    }
                },
            );
        },
    );
    add
}

pub(crate) fn settings_button(ui: &mut egui::Ui, hint: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::hover());
    }
    let color = if response.hovered() {
        theme::text()
    } else {
        theme::text_faint()
    };
    let stroke = Stroke::new(1.4_f32, color);
    let center = rect.center();
    for (index, knob) in [-3.4_f32, 2.6, -0.6].into_iter().enumerate() {
        let y = center.y - 4.4 + index as f32 * 4.4;
        ui.painter().line_segment(
            [
                egui::pos2(center.x - 6.0, y),
                egui::pos2(center.x + 6.0, y),
            ],
            stroke,
        );
        ui.painter()
            .circle_filled(egui::pos2(center.x + knob, y), 1.9, color);
    }
    response.on_hover_text(hint).clicked()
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
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let fill = if active {
        theme::accent_tint()
    } else if response.hovered() {
        theme::hover()
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 6.0, fill);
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
        FontId::new(12.5, egui::FontFamily::Proportional),
        color,
    );
    response.on_hover_text(hint)
}

pub(crate) fn toolbar_toggle(ui: &mut egui::Ui, on: bool, label: &str) -> bool {
    let text = RichText::new(label)
        .size(12.5)
        .color(if on { theme::accent() } else { theme::text_faint() });
    let fill = if on {
        theme::accent_tint()
    } else {
        Color32::TRANSPARENT
    };
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(4.0),
    )
    .clicked()
}

pub(crate) fn top_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter()
        .hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0_f32, theme::line()));
}

pub(crate) fn bottom_line(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, theme::line()),
    );
}

