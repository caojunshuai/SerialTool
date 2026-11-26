//! 终端回滚历史：按逻辑行存文本和样式段，内存远低于 VT 网格。
//!
//! 解析在正常屏进行；备屏（TUI）输出不进入历史。

use std::collections::VecDeque;

use alacritty_terminal::vte::{Params, Parser, Perform};
use eframe::egui::Color32;
use serial_core::now_ms;
use unicode_width::UnicodeWidthChar;

use crate::palette::{bg, fg, indexed_color};

/// 单行超过该字节数时强制收行，避免无换行数据无限增长
const MAX_LINE_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub fg: Color32,
    pub bg: Color32,
    /// 未显式指定前景/背景时跟随当前配色，切换主题后旧行也能正确显示
    pub fg_default: bool,
    pub bg_default: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub dim: bool,
    pub inverse: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fg: fg(),
            bg: bg(),
            fg_default: true,
            bg_default: true,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            dim: false,
            inverse: false,
        }
    }
}

impl Style {
    pub fn resolved(&self) -> (Color32, Color32) {
        let mut foreground = if self.fg_default { fg() } else { self.fg };
        let mut background = if self.bg_default { bg() } else { self.bg };
        if self.inverse {
            std::mem::swap(&mut foreground, &mut background);
        }
        if self.dim {
            foreground = foreground.gamma_multiply(0.65);
        }
        (foreground, background)
    }
}

#[derive(Clone, Debug)]
pub struct StyleSpan {
    /// 行文本中的字节范围
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

#[derive(Clone, Debug)]
pub struct HistoryLine {
    pub text: Box<str>,
    pub spans: Box<[StyleSpan]>,
    /// 该行开始接收的时间（epoch 毫秒）
    pub epoch_ms: i64,
    /// 该行最终占用的终端列数，用于映射换行后的屏幕行
    pub cells_width: u32,
}

#[derive(Debug)]
pub struct HistoryBuffer {
    cap: usize,
    front_seq: u64,
    lines: VecDeque<HistoryLine>,
}

impl HistoryBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            front_seq: 0,
            lines: VecDeque::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn first_seq(&self) -> u64 {
        self.front_seq
    }

    pub fn last_seq(&self) -> Option<u64> {
        if self.lines.is_empty() {
            None
        } else {
            Some(self.front_seq + self.lines.len() as u64 - 1)
        }
    }

    pub fn get(&self, seq: u64) -> Option<&HistoryLine> {
        if seq < self.front_seq {
            return None;
        }
        self.lines.get((seq - self.front_seq) as usize)
    }

    pub fn push(&mut self, line: HistoryLine) -> u64 {
        let seq = self.front_seq + self.lines.len() as u64;
        self.lines.push_back(line);
        while self.lines.len() > self.cap {
            self.lines.pop_front();
            self.front_seq += 1;
        }
        seq
    }

    /// 调整上限；超出时丢最旧的行，序号继续递增。
    pub fn set_capacity(&mut self, cap: usize) {
        self.cap = cap.max(1);
        while self.lines.len() > self.cap {
            self.lines.pop_front();
            self.front_seq += 1;
        }
    }

    /// 只清空内容，序号继续递增
    pub fn clear(&mut self) {
        self.front_seq += self.lines.len() as u64;
        self.lines.clear();
    }
}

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
    }

    pub fn history(&self) -> &HistoryBuffer {
        &self.state.history
    }

    pub fn current_started_ms(&self) -> i64 {
        self.state.line_started_ms
    }

    pub fn current_width(&self) -> u32 {
        self.state.width.min(u32::MAX as usize) as u32
    }

    pub fn set_capacity(&mut self, cap: usize) {
        self.state.history.set_capacity(cap);
    }

    pub fn clear(&mut self) {
        self.state.history.clear();
        self.state.reset_line();
        self.state.line_started_ms = now_ms();
    }
}

struct RecorderState {
    history: HistoryBuffer,
    text: String,
    spans: Vec<StyleSpan>,
    span_start: usize,
    open_style: Option<Style>,
    style: Style,
    width: usize,
    alt_screen: bool,
    /// 当前行开始接收的时间
    line_started_ms: i64,
    /// \r 之后还没遇到下一个字符：遇到 \n 说明是 CRLF，遇到打印字符则整行重写
    cr_pending: bool,
}

impl RecorderState {
    fn new(capacity: usize) -> Self {
        Self {
            history: HistoryBuffer::new(capacity),
            text: String::new(),
            spans: Vec::new(),
            span_start: 0,
            open_style: None,
            style: Style::default(),
            width: 0,
            alt_screen: false,
            line_started_ms: now_ms(),
            cr_pending: false,
        }
    }

    fn push_char(&mut self, c: char) {
        if self.alt_screen {
            return;
        }
        if self.cr_pending {
            self.reset_line();
        }
        if self.text.len() >= MAX_LINE_BYTES {
            self.finish_line();
        }
        if self.open_style != Some(self.style) {
            self.close_span();
            self.span_start = self.text.len();
            self.open_style = Some(self.style);
        }
        self.text.push(c);
        self.width += c.width().unwrap_or(0);
    }

    fn close_span(&mut self) {
        if let Some(style) = self.open_style.take() {
            if self.span_start < self.text.len() {
                self.spans.push(StyleSpan {
                    start: self.span_start,
                    end: self.text.len(),
                    style,
                });
            }
        }
    }

    fn finish_line(&mut self) {
        if self.alt_screen {
            self.reset_line();
            return;
        }
        self.close_span();
        let text: Box<str> = std::mem::take(&mut self.text).into_boxed_str();
        let spans = std::mem::take(&mut self.spans).into_boxed_slice();
        self.history.push(HistoryLine {
            text,
            spans,
            epoch_ms: self.line_started_ms,
            cells_width: self.width.min(u32::MAX as usize) as u32,
        });
        self.span_start = 0;
        self.width = 0;
        self.line_started_ms = now_ms();
        self.cr_pending = false;
    }

    fn reset_line(&mut self) {
        self.text.clear();
        self.spans.clear();
        self.span_start = 0;
        self.open_style = None;
        self.width = 0;
        self.cr_pending = false;
    }

    fn backspace(&mut self) {
        let Some(c) = self.text.pop() else {
            return;
        };
        self.width = self.width.saturating_sub(c.width().unwrap_or(0));
        let len = self.text.len();
        while let Some(span) = self.spans.last() {
            if span.end > len {
                self.spans.pop();
            } else {
                break;
            }
        }
        if self.span_start > len {
            self.span_start = len;
        }
    }

    fn tab(&mut self) {
        let next = (self.width / 8 + 1) * 8;
        while self.width < next && self.text.len() < MAX_LINE_BYTES {
            self.push_char(' ');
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
}

impl Perform for RecorderState {
    fn print(&mut self, c: char) {
        self.push_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => {
                self.cr_pending = false;
                self.finish_line();
            }
            b'\r' => self.cr_pending = true,
            b'\t' => self.tab(),
            0x08 => self.backspace(),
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
        match action {
            'm' => {
                let values = flatten(params);
                self.apply_sgr(&values);
            }
            'J' => {
                let values = flatten(params);
                let mode = values.first().copied().unwrap_or(0);
                if mode == 2 || mode == 3 {
                    self.history.clear();
                    self.reset_line();
                }
            }
            'K' => {
                let values = flatten(params);
                if values.first().copied().unwrap_or(0) == 2 {
                    self.reset_line();
                }
            }
            'h' | 'l' if intermediates.first() == Some(&b'?') => {
                let enter = action == 'h';
                for group in params.iter() {
                    if matches!(group.first(), Some(47) | Some(1047) | Some(1049)) {
                        self.alt_screen = enter;
                        self.reset_line();
                    }
                }
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, byte: u8) {
        if byte == b'c' {
            self.history.clear();
            self.reset_line();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::ansi;

    fn recorder() -> HistoryRecorder {
        HistoryRecorder::new(100)
    }

    fn line_at(history: &HistoryBuffer, seq: u64) -> &HistoryLine {
        history.get(seq).expect("历史行不存在")
    }

    #[test]
    fn splits_lines_and_records_styles() {
        let mut recorder = recorder();
        recorder.feed(b"\x1b[31mERROR\x1b[0m ok\r\nnext");
        let history = recorder.history();
        assert_eq!(history.len(), 1);
        let line = line_at(history, 0);
        assert_eq!(&*line.text, "ERROR ok");
        assert_eq!(line.spans.len(), 2);
        assert_eq!(line.spans[0].start, 0);
        assert_eq!(line.spans[0].end, 5);
        assert_eq!(line.spans[0].style.fg, ansi()[1]);
        assert_eq!(line.spans[1].start, 5);
        assert_eq!(line.spans[1].end, 8);
        assert_eq!(line.spans[1].style.fg, fg());
    }

    #[test]
    fn carriage_return_replaces_line() {
        let mut recorder = recorder();
        recorder.feed(b"abc\rxy\n");
        assert_eq!(&*line_at(recorder.history(), 0).text, "xy");
    }

    #[test]
    fn backspace_removes_previous_char() {
        let mut recorder = recorder();
        recorder.feed(b"ab\x08c\n");
        assert_eq!(&*line_at(recorder.history(), 0).text, "ac");
    }

    #[test]
    fn tabs_expand_to_eight_columns() {
        let mut recorder = recorder();
        recorder.feed(b"a\tb\n");
        assert_eq!(&*line_at(recorder.history(), 0).text, "a       b");
    }

    #[test]
    fn alt_screen_is_not_recorded() {
        let mut recorder = recorder();
        recorder.feed(b"before\n\x1b[?1049hTUI\r\nline\x1b[?1049lafter\n");
        let history = recorder.history();
        assert_eq!(history.len(), 2);
        assert_eq!(&*line_at(history, 0).text, "before");
        assert_eq!(&*line_at(history, 1).text, "after");
    }

    #[test]
    fn buffer_drops_oldest() {
        let mut history = HistoryBuffer::new(2);
        for text in ["a", "b", "c"] {
            history.push(HistoryLine {
                text: text.into(),
                spans: Box::new([]),
                epoch_ms: 0,
                cells_width: 0,
            });
        }
        assert_eq!(history.len(), 2);
        assert_eq!(history.first_seq(), 1);
        assert_eq!(history.last_seq(), Some(2));
        assert_eq!(&*history.get(1).unwrap().text, "b");
        assert!(history.get(0).is_none());
    }

    #[test]
    fn clear_keeps_seq_monotonic() {
        let mut history = HistoryBuffer::new(10);
        history.push(HistoryLine {
            text: "a".into(),
            spans: Box::new([]),
            epoch_ms: 0,
            cells_width: 1,
        });
        history.clear();
        assert!(history.is_empty());
        assert_eq!(history.first_seq(), 1);
        assert_eq!(history.last_seq(), None);
    }

    #[test]
    fn extended_color_is_parsed() {
        let mut recorder = recorder();
        recorder.feed(b"\x1b[38;5;196mX\x1b[0m\n");
        let line = line_at(recorder.history(), 0);
        assert_eq!(line.spans[0].style.fg, indexed_color(196));

        let mut recorder = self::recorder();
        recorder.feed(b"\x1b[38;2;1;2;3mX\n");
        let line = line_at(recorder.history(), 0);
        assert_eq!(line.spans[0].style.fg, Color32::from_rgb(1, 2, 3));
    }

    #[test]
    fn blank_lines_are_kept() {
        let mut recorder = recorder();
        recorder.feed(b"\n\n");
        assert_eq!(recorder.history().len(), 2);
        assert!(line_at(recorder.history(), 0).text.is_empty());
    }

    #[test]
    fn clear_screen_empties_history() {
        let mut recorder = recorder();
        recorder.feed(b"one\ntwo\n\x1b[2J\x1b[Hthree\n");
        let history = recorder.history();
        assert_eq!(history.len(), 1);
        let seq = history.last_seq().unwrap();
        assert_eq!(&*line_at(history, seq).text, "three");
    }

    #[test]
    fn records_epoch_and_width() {
        let mut recorder = recorder();
        recorder.feed("中文ab\n".as_bytes());
        let line = line_at(recorder.history(), 0);
        assert_eq!(line.cells_width, 6);
        assert!(line.epoch_ms > 0);
    }

    #[test]
    fn wide_chars_are_kept() {
        let mut recorder = recorder();
        recorder.feed("中文测试\n".as_bytes());
        assert_eq!(&*line_at(recorder.history(), 0).text, "中文测试");
    }
}
