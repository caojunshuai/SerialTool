use eframe::egui::{self, Color32, RichText, Stroke};
use serial_core::{Macro, Profile};

use crate::labels::profile_meta;
use crate::theme;
use crate::views::widgets::tooltip;

const CARD_ICON: f32 = 20.0;
/// 悬停操作区宽度：编辑 + 1px 间隙 + 删除
const CARD_ACTIONS_WIDTH: f32 = CARD_ICON * 2.0 + 1.0;
const ROW_RADIUS: f32 = 6.0;
const PROFILE_NAME_HEIGHT: f32 = 15.0;
const PROFILE_META_HEIGHT: f32 = 14.5;
/// 快捷命令名称列，命令预览从固定位置开始。
const NAME_COLUMN: f32 = 46.0;
const LOOP_TAG_WIDTH: f32 = 36.0;
const HEX_TAG_WIDTH: f32 = 24.0;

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
            let tip = egui::pos2(center.x - 4.8, center.y + 4.8);
            let start = egui::pos2(center.x - 2.6, center.y + 2.6);
            let end = egui::pos2(center.x + 4.2, center.y - 4.2);
            let offset = egui::vec2(1.6, 1.6);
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
            let top = center.y - 4.6;
            painter.line_segment(
                [
                    egui::pos2(center.x - 4.6, top),
                    egui::pos2(center.x + 4.6, top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 1.7, top - 1.7),
                    egui::pos2(center.x + 1.7, top - 1.7),
                ],
                stroke,
            );
            painter.rect_stroke(
                egui::Rect::from_min_max(
                    egui::pos2(center.x - 3.5, top + 1.3),
                    egui::pos2(center.x + 3.5, center.y + 5.0),
                ),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - 1.3, top + 2.8),
                    egui::pos2(center.x - 1.3, center.y + 3.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(center.x + 1.3, top + 2.8),
                    egui::pos2(center.x + 1.3, center.y + 3.4),
                ],
                stroke,
            );
        }
    }
    tooltip(response, hint).clicked()
}

/// 左侧对齐的定宽文本；`Label` 直接 add_sized 会居中，这里显式建左对齐容器。
fn row_label(ui: &mut egui::Ui, width: f32, height: f32, text: RichText) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add(
                egui::Label::new(text)
                    .truncate()
                    .sense(egui::Sense::click()),
            )
        },
    )
    .inner
}

/// 固定高度的横向行；`ui.horizontal` 会强制使用全局 28px 交互高度。
fn horizontal_row<R>(
    ui: &mut egui::Ui,
    height: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), height),
        egui::Layout::left_to_right(egui::Align::Center),
        add_contents,
    )
}

/// 配置行：双行紧凑布局，无类型徽标。当前标签白底 + 左侧绿条，后台标签只留淡灰细条。
pub(crate) fn profile_card(
    ui: &mut egui::Ui,
    profile: &Profile,
    connected: bool,
    active: bool,
    opened: bool,
) -> (bool, bool, bool) {
    let mut open = false;
    let mut edit = false;
    let mut delete = false;
    let mut slot = egui::Rect::NOTHING;
    let display_name = if profile.name.is_empty() {
        profile.port_name.as_str()
    } else {
        profile.name.as_str()
    };
    let details_text = profile_meta(profile);
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(ROW_RADIUS)
        .inner_margin(egui::Margin::symmetric(9, 1));
    let bg = ui.painter().add(egui::Shape::Noop);
    let frame_response = ui
        .push_id(("profile-card", &profile.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                horizontal_row(ui, PROFILE_NAME_HEIGHT, |ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let name_width =
                        (ui.available_width() - CARD_ACTIONS_WIDTH - 7.0).max(40.0);
                    let name_color = if active || opened {
                        theme::text()
                    } else {
                        theme::text_dim()
                    };
                    let name = tooltip(
                        row_label(
                            ui,
                            name_width,
                            PROFILE_NAME_HEIGHT,
                            RichText::new(display_name).size(12.5).color(name_color),
                        ),
                        display_name,
                    );
                    if name.clicked() {
                        open = true;
                    }
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), PROFILE_NAME_HEIGHT),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            // 只占位不绘制；连接状态与悬停操作共用右侧固定位置。
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(CARD_ACTIONS_WIDTH, PROFILE_NAME_HEIGHT),
                                egui::Sense::hover(),
                            );
                            slot = rect;
                        },
                    );
                });
                let details = tooltip(
                    row_label(
                        ui,
                        ui.available_width(),
                        PROFILE_META_HEIGHT,
                        RichText::new(&details_text)
                            .size(10.5)
                            .monospace()
                            .color(theme::text_faint()),
                    ),
                    &details_text,
                );
                if details.clicked() {
                    open = true;
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;

    let (fill, stroke_color) = if active {
        (theme::elevated(), Color32::TRANSPARENT)
    } else if frame_response.hovered() {
        (theme::hover(), Color32::TRANSPARENT)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT)
    };
    if fill != Color32::TRANSPARENT || stroke_color != Color32::TRANSPARENT {
        ui.painter().set(
            bg,
            egui::epaint::RectShape::new(
                frame_response.rect,
                ROW_RADIUS,
                fill,
                Stroke::new(1.0_f32, stroke_color),
                egui::StrokeKind::Inside,
            ),
        );
    }
    if active || opened {
        let color = if active {
            theme::accent()
        } else {
            theme::muted().gamma_multiply(0.85)
        };
        let height = if active { 20.0 } else { 13.0 };
        let bar = egui::Rect::from_center_size(
            egui::pos2(
                frame_response.rect.left() + 1.5,
                frame_response.rect.center().y,
            ),
            egui::vec2(2.0, height),
        );
        ui.painter().rect_filled(bar, 1.0, color);
    }

    let show_actions = !slot.is_negative() && ui.rect_contains_pointer(frame_response.rect);
    if connected && !slot.is_negative() && !show_actions {
        ui.painter()
            .circle_filled(slot.center(), 2.5, theme::accent());
    }
    if show_actions {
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

/// 循环间隔显示成 1s / 500ms 这类短写法。
fn loop_label(ms: u64) -> String {
    if ms >= 1000 && ms % 1000 == 0 {
        format!("{}s", ms / 1000)
    } else {
        format!("{ms}ms")
    }
}

/// 快捷命令行：单行，名称定宽，命令预览从同一列开始。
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
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(9, 2));
    let bg = ui.painter().add(egui::Shape::Noop);
    let preview: String = item
        .payload
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let preview: String = preview.chars().take(60).collect();
    let frame_response = ui
        .push_id(("macro-card", &item.id), |ui| {
            ui.set_width(ui.available_width());
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                horizontal_row(ui, 16.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let name = tooltip(
                        row_label(
                            ui,
                            NAME_COLUMN,
                            16.0,
                            RichText::new(&item.name).size(11.5).color(theme::text()),
                        ),
                        &item.name,
                    );
                    if name.clicked() {
                        send = true;
                    }
                    let mut reserve = CARD_ACTIONS_WIDTH + 8.0;
                    if item.loop_ms.is_some() {
                        reserve += LOOP_TAG_WIDTH + 8.0;
                    }
                    if item.format == "hex" {
                        reserve += HEX_TAG_WIDTH + 8.0;
                    }
                    let command_width = (ui.available_width() - reserve).max(40.0);
                    let command = tooltip(
                        row_label(
                            ui,
                            command_width,
                            16.0,
                            RichText::new(preview.clone())
                                .size(10.5)
                                .monospace()
                                .color(theme::text_faint()),
                        ),
                        &preview,
                    );
                    if command.clicked() {
                        send = true;
                    }
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 16.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            // 编辑/删除只占位，悬停时再画；循环与 HEX 标记保持常显。
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(CARD_ACTIONS_WIDTH, 16.0),
                                egui::Sense::hover(),
                            );
                            slot = rect;
                            if let Some(ms) = item.loop_ms {
                                let (tag, tag_response) = ui.allocate_exact_size(
                                    egui::vec2(LOOP_TAG_WIDTH, 16.0),
                                    egui::Sense::click(),
                                );
                                if tag_response.hovered() {
                                    ui.painter().rect_filled(tag, 4.0, theme::press());
                                }
                                ui.painter().text(
                                    tag.center(),
                                    egui::Align2::CENTER_CENTER,
                                    loop_label(ms),
                                    egui::FontId::monospace(9.5),
                                    if looping {
                                        theme::amber()
                                    } else {
                                        theme::text_faint()
                                    },
                                );
                                if tooltip(
                                    tag_response,
                                    if looping { "停止循环" } else { "循环发送" },
                                )
                                .clicked()
                                {
                                    toggle_loop = true;
                                }
                            }
                            if item.format == "hex" {
                                let (tag, _) = ui.allocate_exact_size(
                                    egui::vec2(HEX_TAG_WIDTH, 16.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    tag.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "HEX",
                                    egui::FontId::monospace(9.5),
                                    theme::amber(),
                                );
                            }
                        },
                    );
                });
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;

    let (fill, stroke_color) = if looping {
        (theme::amber_tint(), Color32::TRANSPARENT)
    } else if frame_response.hovered() {
        (theme::hover(), Color32::TRANSPARENT)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT)
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().set(
            bg,
            egui::epaint::RectShape::new(
                frame_response.rect,
                5.0,
                fill,
                Stroke::new(1.0_f32, stroke_color),
                egui::StrokeKind::Inside,
            ),
        );
    }
    if looping {
        let bar = egui::Rect::from_center_size(
            egui::pos2(
                frame_response.rect.left() + 1.5,
                frame_response.rect.center().y,
            ),
            egui::vec2(2.0, 12.0),
        );
        ui.painter().rect_filled(bar, 1.0, theme::amber());
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_rows_keep_their_designed_height() {
        let ctx = egui::Context::default();
        theme::set_mode(theme::Mode::Light);
        theme::apply(&ctx);
        let mut heights = (0.0, 0.0);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(500.0, 400.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let profile = Profile::default();
                    let top = ui.cursor().min.y;
                    profile_card(ui, &profile, false, false, false);
                    heights.0 = ui.cursor().min.y - top;

                    ui.spacing_mut().item_spacing.y = 1.0;
                    let item = Macro {
                        id: String::new(),
                        name: String::new(),
                        payload: String::new(),
                        format: "text".into(),
                        append: "crlf".into(),
                        loop_ms: None,
                    };
                    let top = ui.cursor().min.y;
                    macro_card(ui, &item, false);
                    heights.1 = ui.cursor().min.y - top;
                });
            },
        );
        assert_eq!(heights, (32.5, 21.0));
    }
}
