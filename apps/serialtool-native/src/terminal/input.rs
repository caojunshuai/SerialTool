use std::time::Instant;

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{viewport_to_point, TermMode};
use eframe::egui::{
    self, Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, Rect,
};

use crate::selection::HistorySelection;

use super::{TerminalView, IME_FOLLOW};

/// 拖拽选区自动滚动的间隔
const DRAG_SCROLL_INTERVAL: f32 = 0.04;
/// 自动滚动单次最多行数
const DRAG_SCROLL_MAX_ROWS: i32 = 4;
/// 每多越过这么多行高，单次多滚一行
const DRAG_SCROLL_ACCEL_ROWS: f32 = 4.0;

/// 指针越出内容区多远换算成本次滚动的行数。
pub(super) fn drag_scroll_rows(overshoot: f32, row_height: f32) -> i32 {
    if row_height <= 0.0 {
        return 1;
    }
    let extra = (overshoot / (row_height * DRAG_SCROLL_ACCEL_ROWS)).floor() as i32;
    (1 + extra.max(0)).clamp(1, DRAG_SCROLL_MAX_ROWS)
}

/// 程序请求的鼠标上报粒度。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MouseTracking {
    Click,
    Drag,
    Motion,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MouseEncoding {
    Sgr,
    Utf8,
    Legacy,
}

#[derive(Clone, Copy)]
pub(super) struct MouseReport {
    pub(super) tracking: MouseTracking,
    pub(super) encoding: MouseEncoding,
}

pub(super) fn button_code(button: PointerButton) -> Option<u8> {
    match button {
        PointerButton::Primary => Some(0),
        PointerButton::Middle => Some(1),
        PointerButton::Secondary => Some(2),
        _ => None,
    }
}

pub(super) fn mouse_modifiers(modifiers: Modifiers) -> u8 {
    let mut bits = 0;
    if modifiers.shift {
        bits |= 4;
    }
    if modifiers.alt {
        bits |= 8;
    }
    if modifiers.ctrl {
        bits |= 16;
    }
    bits
}

pub(super) fn push_number(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(value.to_string().as_bytes());
}

pub(super) fn clamp_coord(value: usize) -> u8 {
    value.min(223) as u8
}

pub(super) fn push_utf8_byte(out: &mut Vec<u8>, value: u8) {
    let mut buf = [0u8; 4];
    out.extend_from_slice((value as char).encode_utf8(&mut buf).as_bytes());
}

/// 按 xterm 的 SGR（1006）或传统 `ESC [ M` 格式写一次鼠标上报。
pub(super) fn push_mouse_report(
    out: &mut Vec<u8>,
    encoding: MouseEncoding,
    code: u8,
    column: usize,
    row: usize,
    release: bool,
) {
    let column = column.saturating_add(1);
    let row = row.saturating_add(1);
    match encoding {
        MouseEncoding::Sgr => {
            out.extend_from_slice(b"\x1b[<");
            push_number(out, code as usize);
            out.push(b';');
            push_number(out, column);
            out.push(b';');
            push_number(out, row);
            out.push(if release { b'm' } else { b'M' });
        }
        MouseEncoding::Utf8 => {
            out.extend_from_slice(b"\x1b[M");
            let code = if release { 3 } else { code };
            push_utf8_byte(out, code.saturating_add(32));
            push_utf8_byte(out, clamp_coord(column).saturating_add(32));
            push_utf8_byte(out, clamp_coord(row).saturating_add(32));
        }
        MouseEncoding::Legacy => {
            out.extend_from_slice(b"\x1b[M");
            let code = if release { 3 } else { code };
            out.push(code.saturating_add(32));
            out.push(clamp_coord(column).saturating_add(32));
            out.push(clamp_coord(row).saturating_add(32));
        }
    }
}

/// 指针位置换算成网格坐标；指针不在内容区时返回 None。
pub(super) fn cell_at(
    content: Rect,
    cell_width: f32,
    row_height: f32,
    columns: usize,
    lines: usize,
    pos: Pos2,
) -> Option<(usize, usize)> {
    if !content.contains(pos) {
        return None;
    }
    Some(cell_in(content, cell_width, row_height, columns, lines, pos))
}

/// 指针位置换算成网格坐标，超出内容区时夹到边缘。
pub(super) fn cell_in(
    content: Rect,
    cell_width: f32,
    row_height: f32,
    columns: usize,
    lines: usize,
    pos: Pos2,
) -> (usize, usize) {
    if cell_width <= 0.0 || row_height <= 0.0 || columns == 0 || lines == 0 {
        return (0, 0);
    }
    let x = pos
        .x
        .clamp(content.left(), (content.right() - 0.01).max(content.left()));
    let y = pos
        .y
        .clamp(content.top(), (content.bottom() - 0.01).max(content.top()));
    let column = (((x - content.left()) / cell_width).floor() as usize).min(columns - 1);
    let row = (((y - content.top()) / row_height).floor() as usize).min(lines - 1);
    (column, row)
}

pub(super) fn clipboard_text() -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    clipboard.get_text().ok()
}

pub(super) fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let mut normalized = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                normalized.push('\r');
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            '\n' => normalized.push('\r'),
            _ => normalized.push(c),
        }
    }
    if !bracketed {
        return normalized.into_bytes();
    }
    let mut out = Vec::with_capacity(normalized.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(normalized.as_bytes());
    out.extend_from_slice(b"\x1b[201~");
    out
}

pub(super) fn collect_key(key: Key, modifiers: Modifiers, app_cursor: bool, out: &mut Vec<u8>) {
    if modifiers.ctrl && !modifiers.alt {
        if let Some(byte) = ctrl_byte(key) {
            out.push(byte);
            return;
        }
    }
    let sequence: Option<&[u8]> = match key {
        Key::Enter => Some(b"\r"),
        Key::Tab if modifiers.shift => Some(b"\x1b[Z"),
        Key::Tab => Some(b"\t"),
        Key::Backspace => Some(b"\x7f"),
        Key::Escape => Some(b"\x1b"),
        Key::ArrowUp => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }),
        Key::ArrowDown => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }),
        Key::ArrowRight => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }),
        Key::ArrowLeft => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }),
        Key::Home => Some(if app_cursor { b"\x1bOH" } else { b"\x1b[H" }),
        Key::End => Some(if app_cursor { b"\x1bOF" } else { b"\x1b[F" }),
        Key::PageUp => Some(b"\x1b[5~"),
        Key::PageDown => Some(b"\x1b[6~"),
        Key::Insert => Some(b"\x1b[2~"),
        Key::Delete => Some(b"\x1b[3~"),
        Key::F1 => Some(b"\x1bOP"),
        Key::F2 => Some(b"\x1bOQ"),
        Key::F3 => Some(b"\x1bOR"),
        Key::F4 => Some(b"\x1bOS"),
        Key::F5 => Some(b"\x1b[15~"),
        Key::F6 => Some(b"\x1b[17~"),
        Key::F7 => Some(b"\x1b[18~"),
        Key::F8 => Some(b"\x1b[19~"),
        Key::F9 => Some(b"\x1b[20~"),
        Key::F10 => Some(b"\x1b[21~"),
        Key::F11 => Some(b"\x1b[23~"),
        Key::F12 => Some(b"\x1b[24~"),
        _ => None,
    };
    if let Some(bytes) = sequence {
        out.extend_from_slice(bytes);
    }
}

pub(super) fn ctrl_byte(key: Key) -> Option<u8> {
    let letter = match key {
        Key::A => b'a',
        Key::B => b'b',
        Key::C => b'c',
        Key::D => b'd',
        Key::E => b'e',
        Key::F => b'f',
        Key::G => b'g',
        Key::H => b'h',
        Key::I => b'i',
        Key::J => b'j',
        Key::K => b'k',
        Key::L => b'l',
        Key::M => b'm',
        Key::N => b'n',
        Key::O => b'o',
        Key::P => b'p',
        Key::Q => b'q',
        Key::R => b'r',
        Key::S => b's',
        Key::T => b't',
        Key::U => b'u',
        Key::V => b'v',
        Key::W => b'w',
        Key::X => b'x',
        Key::Y => b'y',
        Key::Z => b'z',
        Key::OpenBracket => return Some(0x1b),
        Key::Backslash => return Some(0x1c),
        Key::CloseBracket => return Some(0x1d),
        Key::Num2 => return Some(0x00),
        _ => return None,
    };
    Some(letter - b'a' + 1)
}

impl TerminalView {

    pub(super) fn handle_pointer(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        cell_width: f32,
        row_height: f32,
        blocked: Rect,
    ) {
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let selecting = self.grid_selecting || self.history_selecting;
        if blocked.contains(pos) && !selecting {
            return;
        }
        let (pressed, down, released) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.button_released(egui::PointerButton::Primary),
            )
        });

        let forwarding = self.mouse_report().is_some()
            && !ui.input(|input| input.modifiers.shift);
        if pressed && self.last_rect.contains(pos) {
            response.request_focus();
            // 鼠标点击发生在 gained_focus 检查之后，必须在这里重新启用输入法上下文
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
            self.ime_follow_until = Some(Instant::now() + IME_FOLLOW);
        }
        if forwarding {
            self.history_selection = None;
            self.term.selection = None;
            self.grid_selecting = false;
            self.history_selecting = false;
            self.drag_scroll_acc = 0.0;
            return;
        }

        if pressed && self.last_rect.contains(pos) {
            self.history_selection = None;
            self.term.selection = None;
            self.grid_selecting = false;
            self.history_selecting = false;
            self.drag_scroll_acc = 0.0;

            if self.content_rect.contains(pos) {
                if self.history_view.is_some() {
                    if let Some(text_pos) = self.history_text_pos(pos) {
                        self.history_selection = Some(HistorySelection::new(text_pos));
                        self.history_selecting = true;
                    }
                } else if let Some((point, side)) =
                    self.grid_point(pos, cell_width, row_height)
                {
                    self.term.selection =
                        Some(Selection::new(SelectionType::Simple, point, side));
                    self.grid_selecting = true;
                }
            }
        }

        if down && (self.grid_selecting || self.history_selecting) {
            self.drag_auto_scroll(ui, pos, row_height);
            if self.history_selecting {
                if let Some(text_pos) = self.history_text_pos(pos) {
                    if let Some(selection) = self.history_selection.as_mut() {
                        selection.set_focus(text_pos);
                    }
                }
            } else if let Some((point, side)) = self.grid_point(pos, cell_width, row_height) {
                if let Some(selection) = self.term.selection.as_mut() {
                    selection.update(point, side);
                }
            }
        }

        if released && (self.grid_selecting || self.history_selecting) {
            self.finish_selection(ui.ctx());
            self.grid_selecting = false;
            self.history_selecting = false;
            self.drag_scroll_acc = 0.0;
        }

        let triple = response.triple_clicked();
        let double = response.double_clicked();
        if (triple || double) && self.content_rect.contains(pos) {
            if self.history_view.is_some() {
                if let Some(text_pos) = self.history_text_pos(pos) {
                    let selection = if triple {
                        HistorySelection::line_at(self.recorder.history(), text_pos)
                    } else {
                        HistorySelection::word_at(self.recorder.history(), text_pos)
                    };
                    if let Some(selection) = selection {
                        self.history_selection = Some(selection);
                        self.finish_selection(ui.ctx());
                    }
                }
            } else if let Some((point, side)) = self.grid_point(pos, cell_width, row_height) {
                let kind = if triple {
                    SelectionType::Lines
                } else {
                    SelectionType::Semantic
                };
                self.term.selection = Some(Selection::new(kind, point, side));
                self.finish_selection(ui.ctx());
            }
            ui.ctx().request_repaint();
        }
    }

    /// 拖拽选区越过内容区上下沿时持续滚动视图。
    fn drag_auto_scroll(&mut self, ui: &egui::Ui, pos: Pos2, row_height: f32) {
        let content = self.content_rect;
        let above = pos.y < content.top();
        let below = !above && pos.y > content.bottom();
        if !above && !below {
            self.drag_scroll_acc = 0.0;
            return;
        }
        let dt = ui.input(|input| input.stable_dt).clamp(0.0, 0.1);
        self.drag_scroll_acc += dt;
        if self.drag_scroll_acc < DRAG_SCROLL_INTERVAL {
            ui.ctx().request_repaint();
            return;
        }
        self.drag_scroll_acc = 0.0;
        let overshoot = if above {
            content.top() - pos.y
        } else {
            pos.y - content.bottom()
        };
        let rows = drag_scroll_rows(overshoot, row_height);
        let steps = if above { rows } else { -rows };
        if self.history_selecting {
            self.scroll_history_for_drag(steps);
        } else if self.grid_selecting {
            self.term.scroll_display(Scroll::Delta(steps));
        }
        ui.ctx().request_repaint();
    }


}

impl TerminalView {

    pub(super) fn paste_clipboard(&mut self, input: &mut Vec<u8>) {
        let Some(text) = clipboard_text() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let bracketed = self.term.mode().contains(TermMode::BRACKETED_PASTE);
        input.extend_from_slice(&paste_bytes(&text, bracketed));
    }

    pub(super) fn grid_point(&self, pos: Pos2, cell_width: f32, row_height: f32) -> Option<(Point, Side)> {
        let rect = self.content_rect;
        let x = pos.x.clamp(rect.left(), (rect.right() - 0.5).max(rect.left()));
        let y = pos.y.clamp(rect.top(), (rect.bottom() - 0.5).max(rect.top()));
        let column = (((x - rect.left()) / cell_width).floor() as usize)
            .min(self.size.columns.saturating_sub(1));
        let row = (((y - rect.top()) / row_height).floor() as usize)
            .min(self.size.lines.saturating_sub(1));
        let fraction = (x - rect.left()) / cell_width - column as f32;
        let side = if fraction < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let offset = self.term.grid().display_offset();
        Some((
            viewport_to_point(offset, Point::new(row, Column(column))),
            side,
        ))
    }


}

impl TerminalView {

    pub(super) fn collect_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        capture_keys: bool,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        if capture_keys || !response.has_focus() {
            return out;
        }
        let app_cursor = self.term.mode().contains(TermMode::APP_CURSOR);
        let bracketed = self.term.mode().contains(TermMode::BRACKETED_PASTE);
        let shift_held = ui.input(|input| input.modifiers.shift);
        // 输入法组合期间按键与文字都由输入法接管，不能转发给终端。
        let composing = ui.input(|input| ime_composing(&input.events, &self.preedit));
        let mut copy_requested = false;
        let mut select_all_requested = false;
        let mut scroll_steps = 0i32;
        let mut preedit_changed = false;
        ui.input(|input| {
            for event in &input.events {
                match event {
                    Event::Text(_) if composing => {}
                    Event::Text(text) => out.extend_from_slice(text.as_bytes()),
                    Event::Paste(text) => {
                        out.extend_from_slice(&paste_bytes(text, bracketed));
                    }
                    Event::Copy => copy_requested = true,
                    Event::Cut => out.push(0x18),
                    Event::Ime(ime) => {
                        if let Some(text) = self.apply_ime_event(ime) {
                            out.extend_from_slice(text.as_bytes());
                        }
                        preedit_changed = true;
                    }
                    Event::Key { pressed: true, .. } if composing => {}
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        if modifiers.shift
                            && matches!(*key, Key::PageUp | Key::PageDown)
                        {
                            let page = self.size.lines as i32;
                            scroll_steps += if *key == Key::PageUp { page } else { -page };
                            continue;
                        }
                        if modifiers.ctrl
                            && modifiers.shift
                            && !modifiers.alt
                            && *key == Key::A
                        {
                            select_all_requested = true;
                            continue;
                        }
                        if modifiers.shift
                            && !modifiers.ctrl
                            && !modifiers.alt
                            && *key == Key::Delete
                        {
                            copy_requested = true;
                            continue;
                        }
                        collect_key(*key, *modifiers, app_cursor, &mut out);
                    }
                    _ => {}
                }
            }
        });
        if preedit_changed {
            ui.ctx().request_repaint();
        }
        if copy_requested && !self.copy_active_selection(ui.ctx()) && !shift_held {
            out.push(0x03);
        }
        if select_all_requested {
            self.select_all();
            ui.ctx().request_repaint();
        }
        if scroll_steps != 0 {
            self.scroll_history(scroll_steps);
            ui.ctx().request_repaint();
        }
        out
    }

    /// 更新输入法组合文字；Commit 时返回需要写入终端的文本。
    pub(super) fn apply_ime_event<'a>(&mut self, event: &'a ImeEvent) -> Option<&'a str> {
        match event {
            ImeEvent::Preedit(text) => {
                if text != "\n" && text != "\r" {
                    self.preedit.clone_from(text);
                }
                None
            }
            ImeEvent::Commit(text) => {
                self.preedit.clear();
                Some(text)
            }
            ImeEvent::Enabled => None,
            ImeEvent::Disabled => {
                self.preedit.clear();
                None
            }
        }
    }

    /// 程序开启鼠标上报后，把按键、松开和拖拽移动编码成终端协议字节。
    pub(super) fn collect_mouse(&mut self, ui: &egui::Ui, response: &egui::Response) -> Vec<u8> {
        let mut out = Vec::new();
        let Some(report) = self.mouse_report() else {
            self.mouse_button = None;
            self.last_mouse_cell = None;
            return out;
        };
        if ui.input(|input| input.modifiers.shift) {
            self.mouse_button = None;
            self.last_mouse_cell = None;
            return out;
        }
        let content = self.content_rect;
        let cell_width = self.cell_width;
        let row_height = self.cell_height;
        let columns = self.size.columns;
        let lines = self.size.lines;

        let mut buttons = Vec::new();
        if response.contains_pointer() || self.mouse_button.is_some() {
            ui.input(|input| {
                for event in &input.events {
                    let Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    } = event
                    else {
                        continue;
                    };
                    if *button == PointerButton::Secondary {
                        continue;
                    }
                    buttons.push((*pos, *button, *pressed, *modifiers));
                }
            });
        }
        for (pos, button, pressed, modifiers) in buttons {
            let Some(code) = button_code(button) else {
                continue;
            };
            let cell = if pressed {
                cell_at(content, cell_width, row_height, columns, lines, pos)
            } else if self.mouse_button.is_some() {
                Some(cell_in(content, cell_width, row_height, columns, lines, pos))
            } else {
                None
            };
            let Some((column, row)) = cell else {
                continue;
            };
            push_mouse_report(
                &mut out,
                report.encoding,
                code + mouse_modifiers(modifiers),
                column,
                row,
                !pressed,
            );
            if pressed {
                self.mouse_button = Some(button);
                self.last_mouse_cell = Some((column, row));
            } else {
                self.mouse_button = None;
            }
        }

        let want_motion = match report.tracking {
            MouseTracking::Click => false,
            MouseTracking::Drag => self.mouse_button.is_some(),
            MouseTracking::Motion => true,
        };
        if !want_motion {
            return out;
        }
        let Some(pos) = ui.input(|input| input.pointer.hover_pos()) else {
            self.last_mouse_cell = None;
            return out;
        };
        if report.tracking == MouseTracking::Motion && !response.contains_pointer() {
            self.last_mouse_cell = None;
            return out;
        }
        let (column, row) = cell_in(content, cell_width, row_height, columns, lines, pos);
        if self.last_mouse_cell == Some((column, row)) {
            return out;
        }
        self.last_mouse_cell = Some((column, row));
        let code = self.mouse_button.and_then(button_code).unwrap_or(3);
        let modifiers = ui.input(|input| input.modifiers);
        push_mouse_report(
            &mut out,
            report.encoding,
            code + 32 + mouse_modifiers(modifiers),
            column,
            row,
            false,
        );
        out
    }

}

/// 是否处于输入法组合中：上一帧的组合文字未清空，或本帧开始/更新了组合。
pub(super) fn ime_composing(events: &[egui::Event], preedit: &str) -> bool {
    if !preedit.is_empty() {
        return true;
    }
    events.iter().any(|event| match event {
        Event::Ime(ImeEvent::Enabled) => true,
        Event::Ime(ImeEvent::Preedit(text)) => !text.is_empty(),
        _ => false,
    })
}

