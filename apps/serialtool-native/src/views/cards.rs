use eframe::egui::{self, Color32, RichText, Stroke};
use serial_core::{Macro, Profile};

use crate::labels::{kind_badge, profile_subtitle};
use crate::theme;

const CARD_ICON: f32 = 18.0;
/// 悬停操作区宽度：编辑 + 1px 间隙 + 删除
const CARD_ACTIONS_WIDTH: f32 = CARD_ICON * 2.0 + 1.0;

#[derive(Clone, Copy)]
enum CardAction {
    Edit,
    Delete,
}

/// 操作区在布局里始终占位，只有悬停卡片时才画出来，避免行宽/行高跳动。
fn card_action_rects(slot: egui::Rect) -> (egui::Rect, egui::Rect) {
    let delete = egui::Rect::from_min_size(
        egui::pos2(slot.right() - CARD_ICON, slot.center().y - CARD_ICON * 0.5),
        egui::Vec2::splat(CARD_ICON),
    );
    let edit = delete.translate(egui::vec2(-(CARD_ICON + 1.0), 0.0));
    (edit, delete)
}

fn card_icon_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    action: CardAction,
    hint: &str,
) -> bool {
    let response = ui.interact(rect, id, egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 5.0, theme::press());
    }
    let color = if response.hovered() {
        theme::text()
    } else {
        theme::muted()
    };
    let stroke = Stroke::new(1.2_f32, color);
    let painter = ui.painter();
    let center = rect.center();
    match action {
        CardAction::Edit => {
            let tip = egui::pos2(center.x - 4.4, center.y + 4.4);
            let start = egui::pos2(center.x - 2.4, center.y + 2.4);
            let end = egui::pos2(center.x + 3.8, center.y - 3.8);
            let offset = egui::vec2(1.5, 1.5);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    start + offset,
                    end + offset,
                    end - offset,
                    start - offset,
                ],
                color,
                Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![tip, start + offset, start - offset],
                color,
                Stroke::NONE,
            ));
        }
        CardAction::Delete => {
            let top = center.y - 4.2;
            painter.line_segment(
                [
                    egui::pos2(center.x - 4.2, top),
                    egui::pos2(center.x + 4.2, top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 1.6, top - 1.6),
                    egui::pos2(center.x + 1.6, top - 1.6),
                ],
                stroke,
            );
            painter.rect_stroke(
                egui::Rect::from_min_max(
                    egui::pos2(center.x - 3.2, top + 1.2),
                    egui::pos2(center.x + 3.2, center.y + 4.6),
                ),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 1.2, top + 2.6),
                    egui::pos2(center.x - 1.2, center.y + 3.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x + 1.2, top + 2.6),
                    egui::pos2(center.x + 1.2, center.y + 3.0),
                ],
                stroke,
            );
        }
    }
    response.on_hover_text(hint).clicked()
}

pub(crate) fn profile_card(
    ui: &mut egui::Ui,
    profile: &Profile,
    connected: bool,
    opened: bool,
) -> (bool, bool, bool) {
    let mut open = false;
    let mut edit = false;
    let mut delete = false;
    let mut slot = egui::Rect::NOTHING;
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(12, 4));
    let bg = ui.painter().add(egui::Shape::Noop);
    let frame_response = ui
        .push_id(("profile-card", &profile.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    let (badge, badge_color) = kind_badge(profile);
                    ui.label(
                        RichText::new(badge)
                            .size(9.0)
                            .monospace()
                            .color(badge_color),
                    );
                    let name = ui.add(
                        egui::Label::new(
                            RichText::new(if profile.name.is_empty() {
                                profile.port_name.as_str()
                            } else {
                                profile.name.as_str()
                            })
                            .size(13.0)
                            .color(theme::text()),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if name.clicked() {
                        open = true;
                    }
                    if connected {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(8.0, 8.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().circle_filled(
                            rect.center(),
                            3.5,
                            theme::accent(),
                        );
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            // 只占位不绘制；悬停时再在占位区里画编辑/删除。
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(CARD_ACTIONS_WIDTH, CARD_ICON),
                                egui::Sense::hover(),
                            );
                            slot = rect;
                        },
                    );
                });
                let details = ui.add(
                    egui::Label::new(
                        RichText::new(profile_subtitle(profile))
                            .size(11.0)
                            .monospace()
                            .color(theme::text_faint()),
                    )
                    .truncate()
                    .sense(egui::Sense::click()),
                );
                if details.clicked() {
                    open = true;
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;

    let (fill, stroke_color) = if opened {
        (theme::accent_tint(), theme::accent_stroke())
    } else if frame_response.hovered() {
        (theme::card_hover(), theme::line())
    } else {
        (theme::card(), theme::line_soft())
    };
    ui.painter().set(
        bg,
        egui::epaint::RectShape::new(
            frame_response.rect,
            8.0,
            fill,
            Stroke::new(1.0_f32, stroke_color),
            egui::StrokeKind::Inside,
        ),
    );

    if !slot.is_negative() && ui.rect_contains_pointer(frame_response.rect) {
        let (edit_rect, delete_rect) = card_action_rects(slot);
        if card_icon_button(
            ui,
            delete_rect,
            ui.id().with(("profile-delete", &profile.id)),
            CardAction::Delete,
            "删除配置",
        ) {
            delete = true;
        }
        if card_icon_button(
            ui,
            edit_rect,
            ui.id().with(("profile-edit", &profile.id)),
            CardAction::Edit,
            "编辑配置",
        ) {
            edit = true;
        }
    }

    if !edit && !delete {
        let clicked = open
            || (frame_response.hovered()
                && ui.input(|input| input.pointer.primary_clicked()));
        return (clicked, false, false);
    }
    (false, edit, delete)
}

pub(crate) fn macro_card(
    ui: &mut egui::Ui,
    item: &Macro,
    looping: bool,
) -> (bool, bool, bool, bool) {
    let mut send = false;
    let mut edit = false;
    let mut delete = false;
    let mut toggle_loop = false;
    let mut slot = egui::Rect::NOTHING;
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(12, 4));
    let bg = ui.painter().add(egui::Shape::Noop);
    let frame_response = ui
        .push_id(("macro-card", &item.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    let name = ui.add(
                        egui::Label::new(
                            RichText::new(&item.name)
                                .size(13.0)
                                .color(theme::text()),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if name.clicked() {
                        send = true;
                    }
                    let (label, color) = if item.format == "hex" {
                        ("HEX", theme::amber())
                    } else {
                        ("TEXT", theme::muted())
                    };
                    ui.label(RichText::new(label).size(10.5).color(color));
                    if let Some(ms) = item.loop_ms {
                        ui.label(
                            RichText::new(format!("{ms}ms"))
                                .size(10.5)
                                .color(theme::sky()),
                        );
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            // 编辑/删除只占位，悬停时再画；循环开关保持常显。
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(CARD_ACTIONS_WIDTH, CARD_ICON),
                                egui::Sense::hover(),
                            );
                            slot = rect;
                            if item.loop_ms.is_some()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(if looping {
                                                "停止"
                                            } else {
                                                "循环"
                                            })
                                            .size(11.5)
                                            .color(if looping {
                                                theme::sky()
                                            } else {
                                                theme::text_faint()
                                            }),
                                        )
                                        .small()
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                    )
                                    .on_hover_text(if looping {
                                        "停止循环"
                                    } else {
                                        "循环发送"
                                    })
                                    .clicked()
                            {
                                toggle_loop = true;
                            }
                        },
                    );
                });
                let preview: String = item
                    .payload
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let preview: String = preview.chars().take(60).collect();
                let preview = ui.add(
                    egui::Label::new(
                        RichText::new(preview)
                            .size(11.0)
                            .monospace()
                            .color(theme::text_faint()),
                    )
                    .truncate()
                    .sense(egui::Sense::click()),
                );
                if preview.clicked() {
                    send = true;
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;

    let (fill, stroke_color) = if looping {
        (theme::sky_tint(), theme::sky_stroke())
    } else if frame_response.hovered() {
        (theme::card_hover(), theme::line())
    } else {
        (theme::card(), theme::line_soft())
    };
    ui.painter().set(
        bg,
        egui::epaint::RectShape::new(
            frame_response.rect,
            8.0,
            fill,
            Stroke::new(1.0_f32, stroke_color),
            egui::StrokeKind::Inside,
        ),
    );

    if !slot.is_negative() && ui.rect_contains_pointer(frame_response.rect) {
        let (edit_rect, delete_rect) = card_action_rects(slot);
        if card_icon_button(
            ui,
            delete_rect,
            ui.id().with(("macro-delete", &item.id)),
            CardAction::Delete,
            "删除命令",
        ) {
            delete = true;
        }
        if card_icon_button(
            ui,
            edit_rect,
            ui.id().with(("macro-edit", &item.id)),
            CardAction::Edit,
            "编辑命令",
        ) {
            edit = true;
        }
    }

    if !edit && !delete && !toggle_loop {
        let clicked = send
            || (frame_response.hovered()
                && ui.input(|input| input.pointer.primary_clicked()));
        return (clicked, false, false, false);
    }
    (false, edit, delete, toggle_loop)
}

