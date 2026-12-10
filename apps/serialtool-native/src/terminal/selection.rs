use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use eframe::egui::{self, Pos2, Vec2};

use crate::selection::{HistorySelection, TextPos};

use super::render::char_to_byte;
use super::TerminalView;

impl TerminalView {

    pub(super) fn finish_selection(&mut self, ctx: &egui::Context) {
        let empty_history = self
            .history_selection
            .map(|selection| selection.is_empty())
            .unwrap_or(true);
        if empty_history {
            if self.history_selecting {
                self.history_selection = None;
            }
        } else if self.auto_copy {
            self.copy_active_selection(ctx);
        }

        let empty_grid = self
            .term
            .selection
            .as_ref()
            .map(|selection| selection.is_empty())
            .unwrap_or(true);
        if empty_grid {
            if self.grid_selecting {
                self.term.selection = None;
            }
        } else if self.auto_copy {
            self.copy_active_selection(ctx);
        }
    }

    pub(super) fn copy_active_selection(&self, ctx: &egui::Context) -> bool {
        if let Some(selection) = &self.history_selection {
            if !selection.is_empty() {
                let text = selection.text(self.recorder.history());
                if !text.is_empty() {
                    ctx.copy_text(text);
                    return true;
                }
            }
        }
        if let Some(selection) = &self.term.selection {
            if !selection.is_empty() {
                if let Some(text) = self.term.selection_to_string() {
                    if !text.is_empty() {
                        ctx.copy_text(text);
                        return true;
                    }
                }
            }
        }
        false
    }


}

impl TerminalView {

    pub(super) fn has_selection(&self) -> bool {
        let grid = self
            .term
            .selection
            .as_ref()
            .map(|selection| !selection.is_empty())
            .unwrap_or(false);
        let history = self
            .history_selection
            .map(|selection| !selection.is_empty())
            .unwrap_or(false);
        grid || history
    }

    pub(super) fn select_all(&mut self) {
        self.scroll_grid_to_bottom();
        self.recorder.flush();
        let history = self.recorder.history();
        if let Some(last) = history.last_seq() {
            let end = history.get(last).map_or(0, |line| line.text().len());
            let first = history.first_seq();
            let mut selection = HistorySelection::new(TextPos::new(first, 0));
            selection.set_focus(TextPos::new(last, end));
            self.history_selection = Some(selection);
        }
        let top = Point::new(Line(0), Column(0));
        let bottom = Point::new(
            Line(self.size.lines.saturating_sub(1) as i32),
            Column(self.size.columns.saturating_sub(1)),
        );
        self.term.selection =
            Some(Selection::new(SelectionType::Lines, top, Side::Left));
        if let Some(selection) = self.term.selection.as_mut() {
            selection.update(bottom, Side::Right);
        }
    }


}

impl TerminalView {

    pub(super) fn history_text_pos(&self, pos: Pos2) -> Option<TextPos> {
        let rows = &self.history_rows;
        let first = rows.first()?;
        let last = rows.last()?;
        let row = if pos.y < last.rect.top() {
            last
        } else if pos.y >= first.rect.bottom() {
            first
        } else {
            rows.iter()
                .find(|row| pos.y >= row.rect.top() && pos.y < row.rect.bottom())
                .unwrap_or(first)
        };
        let line = self.recorder.history().get(row.seq)?;
        if line.text().is_empty() {
            return Some(TextPos::new(row.seq, 0));
        }
        let cursor = row.galley.cursor_from_pos(Vec2::new(
            pos.x - row.origin.x,
            pos.y - row.origin.y,
        ));
        Some(TextPos::new(row.seq, char_to_byte(line.text(), cursor.index)))
    }


}

