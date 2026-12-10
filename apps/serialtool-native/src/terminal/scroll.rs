use alacritty_terminal::grid::{Dimensions, Scroll};
use eframe::egui::{self, Pos2, Rect, Sense, Vec2};

use crate::palette::{scrollbar_thumb, scrollbar_track};

use super::{TerminalView, SCROLLBAR_THUMB_MIN};

impl TerminalView {

    pub(super) fn draw_scrollbar(&mut self, ui: &egui::Ui, rect: Rect, hit: Rect) {
        let grid_offset = self.term.grid().display_offset();
        let grid_scrolled = self.history_view.is_none() && grid_offset > 0;
        let viewport = self.size.lines as f32;
        let (total, offset) = if grid_scrolled {
            let history = self.term.grid().history_size();
            ((history + self.size.lines) as f32, grid_offset as f32)
        } else {
            let history = self.recorder.history();
            let Some(last) = history.last_seq() else {
                return;
            };
            let total = (last.saturating_sub(history.first_seq()) + 1) as f32;
            let offset = match self.history_view {
                Some(view) => last.saturating_sub(view) as f32,
                None => 0.0,
            };
            (total, offset)
        };
        if total <= viewport {
            return;
        }
        let scrollable = total - viewport;
        let track = Rect::from_min_max(
            Pos2::new(rect.right() - 9.0, rect.top() + 2.0),
            Pos2::new(rect.right() - 3.0, rect.bottom() - 2.0),
        );
        if track.height() <= 8.0 {
            return;
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(track, 3.0, scrollbar_track());

        let thumb_height = ((viewport / total) * track.height())
            .max(SCROLLBAR_THUMB_MIN)
            .min(track.height());
        let fraction = (offset / scrollable).clamp(0.0, 1.0);
        let top =
            track.top() + (1.0 - fraction) * (track.height() - thumb_height);
        let thumb = Rect::from_min_size(
            Pos2::new(track.left(), top),
            Vec2::new(track.width(), thumb_height),
        );

        let response = ui.interact(
            hit,
            ui.id().with(("term-scrollbar", self.last_id)),
            Sense::click_and_drag(),
        );
        painter.rect_filled(thumb, 3.0, scrollbar_thumb(response.hovered()));

        if response.dragged() || response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let fraction =
                    ((pos.y - track.top()) / track.height()).clamp(0.0, 1.0);
                let target = ((1.0 - fraction) * scrollable).round() as i64;
                let current = offset.round() as i64;
                if target != current {
                    if grid_scrolled {
                        self.term
                            .scroll_display(Scroll::Delta((target - current) as i32));
                    } else {
                        self.scroll_history((target - current) as i32);
                    }
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    /// 能让一屏填满的最早历史锚点；历史不足一屏时返回 None。
    pub(super) fn min_full_anchor(&self) -> Option<u64> {
        let history = self.recorder.history();
        let last = history.last_seq()?;
        let columns = self.size.columns.max(1);
        let mut rows = 0usize;
        for seq in history.first_seq()..=last {
            let Some(line) = history.get(seq) else {
                continue;
            };
            let cells = line.cells_width as usize;
            rows += cells.div_ceil(columns).max(1);
            if rows >= self.size.lines {
                return Some(seq);
            }
        }
        None
    }

    /// 网格回到最新画面；离开网格回滚状态时调用。
    pub(super) fn scroll_grid_to_bottom(&mut self) {
        if self.term.grid().display_offset() != 0 {
            self.term.scroll_display(Scroll::Bottom);
        }
    }

    /// 历史视图拖拽时的滚动：向下最多停在最新历史行，避免退出历史视图丢掉选区。
    pub(super) fn scroll_history_for_drag(&mut self, steps: i32) {
        if steps >= 0 {
            self.scroll_history(steps);
            return;
        }
        let Some(last) = self.recorder.history().last_seq() else {
            return;
        };
        let Some(current) = self.history_view else {
            return;
        };
        let target = current
            .saturating_add((-steps) as u64)
            .min(last.saturating_sub(1));
        if target > current {
            self.scroll_history(-((target - current) as i32));
        }
    }

    pub(super) fn scroll_history(&mut self, steps: i32) {
        self.recorder.flush();
        let Some(last) = self.recorder.history().last_seq() else {
            self.history_view = None;
            return;
        };
        let first = self.recorder.history().first_seq();
        let previous = self.history_view;
        if steps > 0 {
            let Some(min_full) = self.min_full_anchor() else {
                self.history_view = None;
                return;
            };
            let anchor = self.history_view.unwrap_or(last);
            let target = anchor
                .saturating_sub(steps as u64)
                .max(first)
                .max(min_full);
            if target >= anchor {
                return;
            }
            self.history_view = Some(target);
        } else if steps < 0 {
            let Some(current) = self.history_view else {
                return;
            };
            let target = current.saturating_add((-steps) as u64);
            if target >= last {
                self.history_view = None;
            } else {
                self.history_view = Some(target);
            }
        }
        if previous.is_none() && self.history_view.is_some() {
            self.term.selection = None;
        }
        if self.history_view.is_some() {
            self.scroll_grid_to_bottom();
        }
        if self.history_view.is_none() {
            self.history_selection = None;
        }
    }


}

