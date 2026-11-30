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
            // 日志高亮：一行被高亮块盖住的文字 + 一行普通文字。
            let block = Rect::from_min_max(p(2.8, 4.0), p(13.2, 8.2));
            painter.rect_filled(
                block,
                1.0 * scale,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 64),
            );
            painter.line_segment([p(4.4, 6.1), p(11.6, 6.1)], stroke);
            painter.line_segment([p(4.4, 11.0), p(9.2, 11.0)], stroke);
        }
        Icon::Record => {
            // 保存日志：折角纸张 + 铅笔，笔尖落在纸右下角。
            let mut paper = vec![
                p(3.2, 2.0),
                p(7.0, 2.0),
                p(10.4, 5.4),
                p(10.4, 12.4),
                p(8.8, 14.0),
                p(3.2, 14.0),
                p(1.6, 12.4),
                p(1.6, 3.6),
            ];
            paper.push(p(3.2, 2.0));
            painter.add(Shape::line(paper, stroke));
            painter.line_segment([p(7.0, 2.0), p(7.0, 5.4)], stroke);
            painter.line_segment([p(7.0, 5.4), p(10.4, 5.4)], stroke);
            painter.line_segment([p(3.4, 8.2), p(7.4, 8.2)], stroke);
            painter.line_segment([p(3.4, 10.6), p(7.2, 10.6)], stroke);

            let mut pen = vec![
                p(7.8, 11.6),
                p(10.06, 11.04),
                p(13.45, 7.65),
                p(11.75, 5.95),
                p(8.36, 9.34),
            ];
            pen.push(p(7.8, 11.6));
            painter.add(Shape::line(pen, stroke));
        }
        Icon::Clear => {
            // 清屏：扫帚，斜柄 + 闭合梯形扫头 + 三列刷毛。
            painter.line_segment([p(14.6, 1.4), p(9.8, 6.2)], stroke);
            let mut head = vec![p(8.1, 4.5), p(11.5, 7.9), p(9.02, 13.2), p(2.8, 6.98)];
            head.push(p(8.1, 4.5));
            painter.add(Shape::line(head, stroke));
            painter.line_segment([p(8.53, 4.93), p(4.64, 8.82)], stroke);
            painter.line_segment([p(9.16, 6.84), p(5.91, 10.09)], stroke);
            painter.line_segment([p(11.07, 7.47), p(7.18, 11.36)], stroke);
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
            // 六齿齿轮：齿形外轮廓 + 中心孔。
            const TEETH: usize = 6;
            let step = std::f32::consts::TAU / TEETH as f32;
            let (outer, root) = (5.8_f32, 4.1_f32);
            let (tooth_half, root_half) = (0.19_f32, 0.30_f32);
            let mut points = Vec::with_capacity(TEETH * 5 + 1);
            for index in 0..TEETH {
                let base = index as f32 * step;
                let at = |radius: f32, offset: f32| {
                    let angle = base + offset;
                    p(8.0 + radius * angle.cos(), 8.0 + radius * angle.sin())
                };
                points.push(at(root, -root_half * step));
                points.push(at(outer, -tooth_half * step));
                points.push(at(outer, tooth_half * step));
                points.push(at(root, root_half * step));
                points.push(at(root, 0.5 * step));
            }
            points.push(points[0]);
            painter.add(Shape::line(points, stroke));
            painter.circle_stroke(p(8.0, 8.0), 1.5 * scale, stroke);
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
