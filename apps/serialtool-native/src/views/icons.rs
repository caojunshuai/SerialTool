//! 顶栏与搜索面板用的 16px 线性图标，全部用 Painter 手绘。

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Search,
    Clock,
    Highlight,
    Record,
    Clear,
    Sidebar,
    Settings,
    Compose,
    Power,
}

pub(crate) fn paint(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let scale = rect.width().min(rect.height()) / 16.0;
    let origin = rect.center() - egui::vec2(8.0 * scale, 8.0 * scale);
    let p = |x: f32, y: f32| origin + egui::vec2(x * scale, y * scale);
    let stroke = Stroke::new((1.5 * scale).max(1.0), color);

    match icon {
        Icon::Search => {
            painter.circle_stroke(p(7.2, 7.2), 4.3 * scale, stroke);
            painter.line_segment([p(10.4, 10.4), p(13.4, 13.4)], stroke);
        }
        Icon::Clock => {
            painter.circle_stroke(p(8.0, 8.0), 5.3 * scale, stroke);
            painter.line_segment([p(8.0, 4.8), p(8.0, 8.0)], stroke);
            painter.line_segment([p(8.0, 8.0), p(10.2, 9.5)], stroke);
        }
        Icon::Highlight => {
            let outline = [
                p(9.2, 2.7),
                p(13.3, 6.8),
                p(6.9, 13.2),
                p(2.9, 13.2),
                p(2.9, 9.3),
                p(9.2, 2.7),
            ];
            painter.add(Shape::line(outline.to_vec(), stroke));
            painter.line_segment([p(7.6, 4.3), p(11.7, 8.4)], stroke);
        }
        Icon::Record => {
            painter.circle_stroke(p(8.0, 8.0), 5.2 * scale, stroke);
            painter.circle_filled(p(8.0, 8.0), 2.0 * scale, color);
        }
        Icon::Clear => {
            painter.line_segment([p(3.1, 4.3), p(12.9, 4.3)], stroke);
            painter.line_segment([p(6.1, 2.8), p(9.9, 2.8)], stroke);
            painter.line_segment([p(4.6, 4.3), p(5.3, 13.2)], stroke);
            painter.line_segment([p(11.4, 4.3), p(10.7, 13.2)], stroke);
            painter.line_segment([p(5.3, 13.2), p(10.7, 13.2)], stroke);
            painter.line_segment([p(6.8, 6.5), p(7.0, 10.9)], stroke);
            painter.line_segment([p(9.2, 6.5), p(9.0, 10.9)], stroke);
        }
        Icon::Sidebar => {
            let box_rect = Rect::from_min_max(p(2.2, 3.0), p(13.8, 13.0));
            painter.rect_stroke(
                box_rect,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(6.3, 3.0), p(6.3, 13.0)], stroke);
        }
        Icon::Settings => {
            painter.circle_stroke(p(8.0, 8.0), 2.2 * scale, stroke);
            for step in 0..8 {
                let angle = step as f32 * std::f32::consts::TAU / 8.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                let center = p(8.0, 8.0);
                painter.line_segment(
                    [center + dir * (4.2 * scale), center + dir * (5.9 * scale)],
                    stroke,
                );
            }
        }
        Icon::Compose => {
            let box_rect = Rect::from_min_max(p(2.2, 3.8), p(13.8, 12.2));
            painter.rect_stroke(
                box_rect,
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(4.8, 6.2), p(6.4, 8.0)], stroke);
            painter.line_segment([p(6.4, 8.0), p(4.8, 9.8)], stroke);
            painter.line_segment([p(7.8, 9.8), p(11.2, 9.8)], stroke);
        }
        Icon::Power => {
            let center = p(8.0, 8.7);
            let radius = 4.9 * scale;
            let mut points = Vec::with_capacity(24);
            let start = -60.0_f32.to_radians();
            let end = 240.0_f32.to_radians();
            for step in 0..=24 {
                let angle = start + (end - start) * step as f32 / 24.0;
                points.push(center + egui::vec2(angle.cos(), angle.sin()) * radius);
            }
            painter.add(Shape::line(points, stroke));
            painter.line_segment([p(8.0, 2.0), p(8.0, 7.2)], stroke);
        }
    }
}

pub(crate) fn icon_rect(center: Pos2) -> Rect {
    Rect::from_center_size(center, egui::vec2(16.0, 16.0))
}
