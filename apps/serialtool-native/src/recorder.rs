//! 把终端输出解析成历史行：处理 ANSI、时间戳和提示符块边界。

use alacritty_terminal::vte::{Params, Parser, Perform};
use eframe::egui::Color32;
use serial_core::now_ms;
use unicode_width::UnicodeWidthChar;

use crate::history::{HistoryBuffer, Style, StyleSpan};
use crate::palette::{bg, fg, indexed_color};

/// 单行超过该字节数时强制收行，避免无换行数据无限增长
const MAX_LINE_BYTES: usize = 8 * 1024;
/// 制表位宽度
const TAB_WIDTH: usize = 8;

pub struct HistoryRecorder {
    parser: Parser,
    state: RecorderState,
}

impl HistoryRecorder {
    pub fn new(capacity: usize) -> Self {
        Self {
            parser: Parser::new(),
            state: RecorderState::new(capacity),
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let Self { parser, state } = self;
        parser.advance(state, bytes);
        // 一次大批量可能封口多个块，限制每次最多压四块，其余交给后续帧
        for _ in 0..4 {
            if !state.history.pack_one() {
                break;
            }
        }
    }

    /// 空闲帧继续压缩积压的块；返回 true 表示还有工作，调用方应再刷一帧。
    pub fn maintain(&mut self) -> bool {
        self.state.history.pack_one()
    }

    pub fn history(&self) -> &HistoryBuffer {
        &self.state.history
    }

    pub fn current_started_ms(&self) -> i64 {
        self.state.current_epoch()
    }

    /// 光标以上各待定屏幕行的时间戳，自上而下。
    pub fn pending_above(&self) -> Vec<i64> {
        self.state
            .rows
            .iter()
            .take(self.state.row)
            .map(|row| row.epoch_ms)
            .collect()
    }

    /// 把光标以上的待定行提交进历史；上翻、搜索前调用。
    pub fn flush(&mut self) {
        self.state.flush_above();
    }

    /// 终端尺寸变化：行数决定窗口高度。
    pub fn set_size(&mut self, height: usize, columns: usize) {
        self.state.set_size(height, columns);
    }

    pub fn set_capacity(&mut self, cap: usize) {
        self.state.history.set_capacity(cap);
    }

    pub fn clear(&mut self) {
        self.state.reset_screen();
    }
}

/// 屏幕窗口里的一格。宽字符的右半格 tail 为 true，不进入文本。
#[derive(Clone, Copy, Debug)]
struct ScreenCell {
    c: char,
    style: Style,
    tail: bool,
}

impl ScreenCell {
    fn blank(style: Style) -> Self {
        Self {
            c: ' ',
            style,
            tail: false,
        }
    }
}

/// 屏幕窗口的一行，按列编号，cells[列号] 就是该列的格子。
#[derive(Clone, Debug)]
struct ScreenRow {
    cells: Vec<ScreenCell>,
    /// 由上一行自动换行而来，与上一行属于同一条逻辑行
    continued: bool,
    epoch_ms: i64,
}

impl ScreenRow {
    fn new(epoch_ms: i64) -> Self {
        Self {
            cells: Vec::new(),
            continued: false,
            epoch_ms,
        }
    }

    /// 在 column 处写入一个字符，覆盖原有内容。
    fn put(&mut self, column: usize, c: char, style: Style, wide: bool) {
        let needed = column + if wide { 2 } else { 1 };
        while self.cells.len() < needed {
            self.cells.push(ScreenCell::blank(style));
        }
        self.cells[column] = ScreenCell {
            c,
            style,
            tail: false,
        };
        if wide {
            self.cells[column + 1] = ScreenCell {
                c: ' ',
                style,
                tail: true,
            };
        }
    }

    /// 清掉从 column 到行尾的内容。
    fn truncate_to(&mut self, column: usize) {
        if self.cells.len() > column {
            self.cells.truncate(column);
        }
    }

    /// 用空格覆盖 [start, end)。
    fn erase(&mut self, start: usize, end: usize, style: Style) {
        let end = end.min(self.cells.len());
        for cell in self.cells.iter_mut().take(end).skip(start) {
            *cell = ScreenCell::blank(style);
        }
    }

    /// 把本行文字追加到 text，样式段按合并后的字节偏移记录。
    fn append_text(&self, text: &mut String, spans: &mut Vec<StyleSpan>) {
        let mut run: Option<(Style, usize)> = None;
        for cell in &self.cells {
            if cell.tail {
                continue;
            }
            match run {
                Some((style, start)) if style == cell.style => {
                    let _ = start;
                }
                Some((style, start)) => {
                    if start < text.len() {
                        spans.push(StyleSpan {
                            start,
                            end: text.len(),
                            style,
                        });
                    }
                    run = Some((cell.style, text.len()));
                }
                None => run = Some((cell.style, text.len())),
            }
            text.push(cell.c);
        }
        if let Some((style, start)) = run {
            if start < text.len() {
                spans.push(StyleSpan {
                    start,
                    end: text.len(),
                    style,
                });
            }
        }
    }
}

struct RecorderState {
    history: HistoryBuffer,
    /// 屏幕窗口：最多 height 行，rows[row] 是光标行
    rows: Vec<ScreenRow>,
    row: usize,
    col: usize,
    height: usize,
    columns: usize,
    /// 已滚出窗口、尚未凑齐整条逻辑行的行
    carry: Vec<ScreenRow>,
    /// OSC 133;A 标记的提示符起始行，重绘会回到这一行，提交时保留
    block_start: Option<usize>,
    saved_cursor: Option<(usize, usize)>,
    style: Style,
    alt_screen: bool,
}

impl RecorderState {
    fn new(capacity: usize) -> Self {
        Self {
            history: HistoryBuffer::new(capacity),
            rows: vec![ScreenRow::new(now_ms())],
            row: 0,
            col: 0,
            height: 24,
            columns: 80,
            carry: Vec::new(),
            block_start: None,
            saved_cursor: None,
            style: Style::default(),
            alt_screen: false,
        }
    }

    fn current_epoch(&self) -> i64 {
        self.rows
            .get(self.row)
            .map_or_else(now_ms, |row| row.epoch_ms)
    }

    fn ensure_row(&mut self) {
        while self.rows.len() <= self.row {
            let epoch = now_ms();
            self.rows.push(ScreenRow::new(epoch));
        }
    }

    fn set_size(&mut self, height: usize, columns: usize) {
        self.height = height.max(1);
        self.columns = columns.max(1);
        while self.rows.len() > self.height {
            let row = self.rows.remove(0);
            self.carry.push(row);
            if !self.rows.first().is_some_and(|row| row.continued) {
                self.commit_carry();
            }
            self.row = self.row.saturating_sub(1);
            self.block_start = self.block_start.and_then(|start| start.checked_sub(1));
        }
    }

    fn reset_screen(&mut self) {
        self.history.clear();
        self.rows.clear();
        self.rows.push(ScreenRow::new(now_ms()));
        self.row = 0;
        self.col = 0;
        self.carry.clear();
        self.block_start = None;
        self.saved_cursor = None;
    }

    fn print_char(&mut self, c: char) {
        if self.alt_screen {
            return;
        }
        let width = c.width().unwrap_or(0);
        if width == 0 {
            return;
        }
        if self.columns > 0 && self.col + width > self.columns {
            self.wrap();
        }
        self.ensure_row();
        let style = self.style;
        self.rows[self.row].put(self.col, c, style, width == 2);
        self.col += width;
    }

    /// 自动换行：进入下一屏幕行，并标记为同一条逻辑行的续行。
    fn wrap(&mut self) {
        self.col = 0;
        if self.row + 1 >= self.height {
            self.scroll();
        } else {
            self.row += 1;
            self.ensure_row();
        }
        self.rows[self.row].continued = true;
    }

    fn line_feed(&mut self) {
        self.col = 0;
        if self.row + 1 >= self.height {
            self.scroll();
        } else {
            self.row += 1;
            self.ensure_row();
            self.rows[self.row].continued = false;
        }
    }

    /// 窗口底部换行：最旧一行滚出屏幕，凑齐逻辑行后进历史。
    fn scroll(&mut self) {
        let row = self.rows.remove(0);
        self.carry.push(row);
        if !self.rows.first().is_some_and(|row| row.continued) {
            self.commit_carry();
        }
        self.rows.push(ScreenRow::new(now_ms()));
        self.row = self.rows.len().saturating_sub(1);
        self.block_start = self.block_start.and_then(|start| start.checked_sub(1));
        if self.carry_columns() >= MAX_LINE_BYTES {
            self.commit_carry();
            if let Some(first) = self.rows.first_mut() {
                first.continued = false;
            }
        }
    }

    fn carry_columns(&self) -> usize {
        self.carry.iter().map(|row| row.cells.len()).sum()
    }

    fn commit_carry(&mut self) {
        if self.carry.is_empty() {
            return;
        }
        let rows = std::mem::take(&mut self.carry);
        let epoch = rows.first().map_or_else(now_ms, |row| row.epoch_ms);
        let mut text = String::new();
        let mut spans = Vec::new();
        let mut columns = 0usize;
        for row in &rows {
            row.append_text(&mut text, &mut spans);
            columns += row.cells.len();
        }
        let width = columns.min(u32::MAX as usize) as u32;
        self.history.push_line(&text, spans, epoch, width);
    }

    /// 提交光标以上的行；光标所在逻辑行和当前提示符块保留，程序重绘时还能覆盖。
    fn flush_above(&mut self) {
        let mut cursor_start = self.row;
        while cursor_start > 0 && self.rows[cursor_start].continued {
            cursor_start -= 1;
        }
        let mut start = self.block_start.unwrap_or(cursor_start).min(cursor_start);
        let mut removed = 0usize;
        while start > 0 {
            let row = self.rows.remove(0);
            start -= 1;
            removed += 1;
            self.row = self.row.saturating_sub(1);
            self.carry.push(row);
            if !self.rows.first().is_some_and(|row| row.continued) {
                self.commit_carry();
            }
        }
        if removed > 0 {
            self.block_start = self.block_start.and_then(|block| block.checked_sub(removed));
        }
    }

    fn tab(&mut self) {
        let next = (self.col / TAB_WIDTH + 1) * TAB_WIDTH;
        self.ensure_row();
        let style = self.style;
        while self.col < next && self.col < self.columns {
            let column = self.col;
            if column >= self.rows[self.row].cells.len() {
                self.rows[self.row].put(column, ' ', style, false);
            }
            self.col += 1;
        }
    }

    fn apply_sgr(&mut self, values: &[u16]) {
        if values.is_empty() {
            self.style = Style::default();
            return;
        }
        let mut i = 0;
        while i < values.len() {
            match values[i] {
                0 => self.style = Style::default(),
                1 => self.style.bold = true,
                2 => self.style.dim = true,
                3 => self.style.italic = true,
                4 => self.style.underline = true,
                7 => self.style.inverse = true,
                9 => self.style.strike = true,
                22 => {
                    self.style.bold = false;
                    self.style.dim = false;
                }
                23 => self.style.italic = false,
                24 => self.style.underline = false,
                27 => self.style.inverse = false,
                29 => self.style.strike = false,
                30..=37 => {
                    self.style.fg = indexed_color((values[i] - 30) as u8);
                    self.style.fg_default = false;
                }
                39 => {
                    self.style.fg = fg();
                    self.style.fg_default = true;
                }
                40..=47 => {
                    self.style.bg = indexed_color((values[i] - 40) as u8);
                    self.style.bg_default = false;
                }
                49 => {
                    self.style.bg = bg();
                    self.style.bg_default = true;
                }
                90..=97 => {
                    self.style.fg = indexed_color((values[i] - 90 + 8) as u8);
                    self.style.fg_default = false;
                }
                100..=107 => {
                    self.style.bg = indexed_color((values[i] - 100 + 8) as u8);
                    self.style.bg_default = false;
                }
                38 => {
                    let (color, extra) = extended_color(values, i);
                    if let Some(color) = color {
                        self.style.fg = color;
                        self.style.fg_default = false;
                    }
                    i += extra;
                }
                48 => {
                    let (color, extra) = extended_color(values, i);
                    if let Some(color) = color {
                        self.style.bg = color;
                        self.style.bg_default = false;
                    }
                    i += extra;
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn cursor_up(&mut self, lines: usize) {
        self.row = self.row.saturating_sub(lines);
        self.ensure_row();
    }

    fn cursor_down(&mut self, lines: usize) {
        self.row = (self.row + lines).min(self.height.saturating_sub(1));
        self.ensure_row();
    }
}

impl Perform for RecorderState {
    fn print(&mut self, c: char) {
        self.print_char(c);
    }

    fn execute(&mut self, byte: u8) {
        if self.alt_screen {
            return;
        }
        match byte {
            b'\n' | 0x0b | 0x0c => self.line_feed(),
            b'\r' => self.col = 0,
            b'\t' => self.tab(),
            0x08 => self.col = self.col.saturating_sub(1),
            _ => {}
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        if intermediates.first() == Some(&b'?') {
            if matches!(action, 'h' | 'l') {
                let enter = action == 'h';
                for group in params.iter() {
                    if matches!(group.first(), Some(47) | Some(1047) | Some(1049)) {
                        self.alt_screen = enter;
                    }
                }
            }
            return;
        }
        // 其余带中间字节的序列（如 `CSI > 4;1 m` 的 XTMODKEYS）不是 SGR/光标控制，忽略
        if self.alt_screen || !intermediates.is_empty() {
            return;
        }
        let values = flatten(params);
        let count = || values.first().copied().unwrap_or(1).max(1) as usize;
        match action {
            'm' => self.apply_sgr(&values),
            'A' => {
                let lines = count();
                self.cursor_up(lines);
            }
            'B' => {
                let lines = count();
                self.cursor_down(lines);
            }
            'C' => {
                let columns = count();
                self.col = (self.col + columns).min(self.columns.saturating_sub(1));
            }
            'D' => {
                let columns = count();
                self.col = self.col.saturating_sub(columns);
            }
            'E' => {
                let lines = count();
                self.cursor_down(lines);
                self.col = 0;
            }
            'F' => {
                let lines = count();
                self.cursor_up(lines);
                self.col = 0;
            }
            'G' => {
                let column = count();
                self.col = (column - 1).min(self.columns.saturating_sub(1));
            }
            'd' => {
                let line = count();
                self.row = (line - 1).min(self.height.saturating_sub(1));
                self.ensure_row();
            }
            'H' | 'f' => {
                let line = count();
                let column = values.get(1).copied().unwrap_or(1).max(1) as usize;
                self.row = (line - 1).min(self.height.saturating_sub(1));
                self.col = (column - 1).min(self.columns.saturating_sub(1));
                self.ensure_row();
            }
            'J' => {
                let mode = values.first().copied().unwrap_or(0);
                self.ensure_row();
                match mode {
                    0 => {
                        self.rows[self.row].truncate_to(self.col);
                        for row in self.rows.iter_mut().skip(self.row + 1) {
                            row.cells.clear();
                        }
                    }
                    1 => {
                        for row in self.rows.iter_mut().take(self.row) {
                            row.cells.clear();
                        }
                        let style = self.style;
                        self.rows[self.row].erase(0, self.col, style);
                    }
                    _ => self.reset_screen(),
                }
            }
            'K' => {
                let mode = values.first().copied().unwrap_or(0);
                self.ensure_row();
                let style = self.style;
                let col = self.col;
                match mode {
                    0 => self.rows[self.row].truncate_to(col),
                    1 => self.rows[self.row].erase(0, col, style),
                    _ => self.rows[self.row].cells.clear(),
                }
            }
            's' => self.saved_cursor = Some((self.row, self.col)),
            'u' => {
                if let Some((row, col)) = self.saved_cursor {
                    self.row = row.min(self.height.saturating_sub(1));
                    self.col = col.min(self.columns.saturating_sub(1));
                    self.ensure_row();
                }
            }
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if self.alt_screen {
            return;
        }
        if params.first() != Some(&&b"133"[..]) {
            return;
        }
        match params.get(1).and_then(|value| value.first()).copied() {
            // 提示符开始输出；fish/tide 重绘时会回到这一行
            Some(b'A') => self.block_start = Some(self.row),
            // 命令开始执行或结束，提示符不会再被重写
            Some(b'C') | Some(b'D') => self.block_start = None,
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, byte: u8) {
        if byte == b'c' {
            self.reset_screen();
            self.style = Style::default();
            self.alt_screen = false;
        }
    }
}

fn flatten(params: &Params) -> Vec<u16> {
    let mut out = Vec::new();
    for group in params.iter() {
        out.extend_from_slice(group);
    }
    out
}

/// 扩展色：38/48;5;n 或 38/48;2;r;g;b
fn extended_color(values: &[u16], start: usize) -> (Option<Color32>, usize) {
    match values.get(start + 1).copied() {
        Some(5) => match values.get(start + 2) {
            Some(index) => (Some(indexed_color(*index as u8)), 2),
            None => (None, 0),
        },
        Some(2) => match (
            values.get(start + 2),
            values.get(start + 3),
            values.get(start + 4),
        ) {
            (Some(r), Some(g), Some(b)) => {
                (Some(Color32::from_rgb(*r as u8, *g as u8, *b as u8)), 4)
            }
            _ => (None, 0),
        },
        _ => (None, 0),
    }
}

