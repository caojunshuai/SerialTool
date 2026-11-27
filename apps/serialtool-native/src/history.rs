//! 终端回滚历史：按逻辑行存文本和样式段，内存远低于 VT 网格。
//!
//! 文本和样式段放在分块 arena 中，行只记录块内偏移；
//! 裁剪最旧行时整块释放，不产生逐行堆分配。
//! 解析在正常屏进行；备屏（TUI）输出不进入历史。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;

use alacritty_terminal::vte::{Params, Parser, Perform};
use eframe::egui::Color32;
use serial_core::now_ms;
use unicode_width::UnicodeWidthChar;

use crate::palette::{bg, fg, indexed_color};

/// 单行超过该字节数时强制收行，避免无换行数据无限增长
const MAX_LINE_BYTES: usize = 8 * 1024;
/// 文本块大小：整块分配、整块释放
const TEXT_CHUNK_BYTES: usize = 256 * 1024;
/// 样式段块容量
const SPAN_CHUNK_SPANS: usize = 8 * 1024;
/// 行不引用任何块（空行或无样式段）
const NO_CHUNK: u32 = u32::MAX;
/// 历史文本块压缩级别
const ZSTD_LEVEL: i32 = 3;
/// 解压块缓存上限
const CACHE_BYTES: usize = 4 * 1024 * 1024;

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

    /// 语义上的默认样式，渲染结果与 base_format 一致，无需存储。
    fn is_default(&self) -> bool {
        self.fg_default
            && self.bg_default
            && !self.bold
            && !self.italic
            && !self.underline
            && !self.strike
            && !self.dim
            && !self.inverse
    }
}

#[derive(Clone, Debug)]
pub struct StyleSpan {
    /// 行文本中的字节范围
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

/// 行索引：只记录文本和样式段在 arena 中的位置，固定 32 字节。
#[derive(Clone, Copy, Debug)]
struct HistoryLine {
    chunk: u32,
    offset: u32,
    len: u32,
    span_chunk: u32,
    span_offset: u32,
    span_len: u16,
    cells_width: u16,
    /// 该行开始接收的时间（epoch 毫秒）
    epoch_ms: i64,
}

/// 行文本：明文块直接借用；压缩块解压后由 Arc 共享，可脱离 HistoryBuffer 存活。
#[derive(Clone, Debug)]
pub enum LineText<'a> {
    Borrowed(&'a str),
    Shared { data: Arc<str>, start: usize, end: usize },
}

impl LineText<'_> {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Borrowed(text) => text,
            Self::Shared { data, start, end } => data.get(*start..*end).unwrap_or(""),
        }
    }
}

/// 历史行的只读视图，借用 arena 中的样式段。
#[derive(Clone, Debug)]
pub struct LineView<'a> {
    text: LineText<'a>,
    pub spans: &'a [StyleSpan],
    pub epoch_ms: i64,
    pub cells_width: u32,
}

impl LineView<'_> {
    pub fn text(&self) -> &str {
        self.text.as_str()
    }
}

#[derive(Debug)]
enum TextData {
    Plain(String),
    Packed(Vec<u8>),
}

#[derive(Debug)]
struct TextChunk {
    data: TextData,
    /// Packed 时解压后的字节数
    plain_len: usize,
    /// 仍在引用本块的行数，归零时整块释放
    live: u32,
    /// 已尝试过压缩；不可压缩的块不再重复尝试
    pack_tried: bool,
}

/// 解压块的 LRU 缓存；块释放或槽位复用时按 id 失效。
#[derive(Debug, Default)]
struct ChunkCache {
    entries: VecDeque<(u32, Arc<str>)>,
    bytes: usize,
}

impl ChunkCache {
    fn get(&mut self, id: u32) -> Option<Arc<str>> {
        let index = self.entries.iter().position(|(key, _)| *key == id)?;
        let entry = self.entries.remove(index)?;
        let data = entry.1.clone();
        self.entries.push_back(entry);
        Some(data)
    }

    fn insert(&mut self, id: u32, data: Arc<str>) {
        self.remove(id);
        self.bytes += data.len();
        self.entries.push_back((id, data));
        while self.bytes > CACHE_BYTES && self.entries.len() > 1 {
            if let Some((_, old)) = self.entries.pop_front() {
                self.bytes = self.bytes.saturating_sub(old.len());
            }
        }
    }

    fn remove(&mut self, id: u32) {
        if let Some(index) = self.entries.iter().position(|(key, _)| *key == id) {
            if let Some((_, old)) = self.entries.remove(index) {
                self.bytes = self.bytes.saturating_sub(old.len());
            }
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

#[derive(Debug)]
struct SpanChunk {
    data: Vec<StyleSpan>,
    /// 仍在引用本块的行数，归零时整块释放
    live: u32,
}

#[derive(Debug)]
pub struct HistoryBuffer {
    cap: usize,
    front_seq: u64,
    lines: VecDeque<HistoryLine>,
    text_chunks: Vec<Option<TextChunk>>,
    free_text: Vec<u32>,
    active_text: Option<u32>,
    span_chunks: Vec<Option<SpanChunk>>,
    free_spans: Vec<u32>,
    active_spans: Option<u32>,
    cache: RefCell<ChunkCache>,
}

impl HistoryBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            front_seq: 0,
            lines: VecDeque::new(),
            text_chunks: Vec::new(),
            free_text: Vec::new(),
            active_text: None,
            span_chunks: Vec::new(),
            free_spans: Vec::new(),
            active_spans: None,
            cache: RefCell::new(ChunkCache::default()),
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

    pub fn get(&self, seq: u64) -> Option<LineView<'_>> {
        if seq < self.front_seq {
            return None;
        }
        let line = self.lines.get((seq - self.front_seq) as usize)?;
        let text = if line.len == 0 {
            LineText::Borrowed("")
        } else {
            let start = line.offset as usize;
            let end = start + line.len as usize;
            match self
                .text_chunks
                .get(line.chunk as usize)
                .and_then(Option::as_ref)
                .map(|chunk| &chunk.data)
            {
                Some(TextData::Plain(data)) => {
                    LineText::Borrowed(data.get(start..end).unwrap_or(""))
                }
                Some(TextData::Packed(_)) => LineText::Shared {
                    data: self.decompressed(line.chunk).unwrap_or_else(|| Arc::from("")),
                    start,
                    end,
                },
                None => LineText::Borrowed(""),
            }
        };
        let spans: &[StyleSpan] = if line.span_len == 0 {
            &[]
        } else {
            self.span_chunks
                .get(line.span_chunk as usize)
                .and_then(Option::as_ref)
                .and_then(|chunk| {
                    let start = line.span_offset as usize;
                    chunk.data.get(start..start + line.span_len as usize)
                })
                .unwrap_or(&[])
        };
        Some(LineView {
            text,
            spans,
            epoch_ms: line.epoch_ms,
            cells_width: line.cells_width as u32,
        })
    }

    /// 追加一行；默认样式的段不占存储。
    pub fn push_line(
        &mut self,
        text: &str,
        mut spans: Vec<StyleSpan>,
        epoch_ms: i64,
        cells_width: u32,
    ) -> u64 {
        spans.retain(|span| !span.style.is_default());
        let (chunk, offset, len) = self.append_text(text);
        let (span_chunk, span_offset, span_len) = self.append_spans(&spans);
        let seq = self.front_seq + self.lines.len() as u64;
        self.lines.push_back(HistoryLine {
            chunk,
            offset,
            len,
            span_chunk,
            span_offset,
            span_len,
            cells_width: cells_width.min(u16::MAX as u32) as u16,
            epoch_ms,
        });
        self.trim_excess();
        seq
    }

    /// 压缩一个已封口的文本块；每次调用最多处理一块，避免卡住 UI。
    pub(crate) fn pack_one(&mut self) -> bool {
        for index in 0..self.text_chunks.len() {
            if self.active_text == Some(index as u32) {
                continue;
            }
            let Some(chunk) = self.text_chunks[index].as_mut() else {
                continue;
            };
            if chunk.pack_tried {
                continue;
            }
            chunk.pack_tried = true;
            let TextData::Plain(data) = &chunk.data else {
                continue;
            };
            let plain_len = data.len();
            if plain_len == 0 {
                continue;
            }
            let Ok(compressed) = zstd::bulk::compress(data.as_bytes(), ZSTD_LEVEL) else {
                return true;
            };
            // 压不小就保持明文，避免反占更多内存
            if compressed.len() + 64 >= plain_len {
                return true;
            }
            chunk.data = TextData::Packed(compressed);
            chunk.plain_len = plain_len;
            return true;
        }
        false
    }

    fn decompressed(&self, id: u32) -> Option<Arc<str>> {
        if let Some(data) = self.cache.borrow_mut().get(id) {
            return Some(data);
        }
        let chunk = self.text_chunks.get(id as usize)?.as_ref()?;
        let TextData::Packed(bytes) = &chunk.data else {
            return None;
        };
        let plain = zstd::bulk::decompress(bytes, chunk.plain_len).ok()?;
        let text = String::from_utf8(plain).ok()?;
        let data: Arc<str> = Arc::from(text);
        self.cache.borrow_mut().insert(id, data.clone());
        Some(data)
    }

    /// 调整上限；超出时丢最旧的行，序号继续递增。
    pub fn set_capacity(&mut self, cap: usize) {
        self.cap = cap.max(1);
        self.trim_excess();
    }

    /// 只清空内容，序号继续递增
    pub fn clear(&mut self) {
        self.front_seq += self.lines.len() as u64;
        self.lines.clear();
        for index in 0..self.text_chunks.len() {
            if self.text_chunks[index].take().is_some() {
                self.free_text.push(index as u32);
            }
        }
        for index in 0..self.span_chunks.len() {
            if self.span_chunks[index].take().is_some() {
                self.free_spans.push(index as u32);
            }
        }
        self.active_text = None;
        self.active_spans = None;
        self.cache.borrow_mut().clear();
    }

    fn trim_excess(&mut self) {
        while self.lines.len() > self.cap {
            self.drop_oldest();
        }
    }

    fn drop_oldest(&mut self) {
        let Some(line) = self.lines.pop_front() else {
            return;
        };
        self.front_seq += 1;
        if line.chunk != NO_CHUNK {
            let index = line.chunk as usize;
            let freed = match self.text_chunks.get_mut(index).and_then(Option::as_mut) {
                Some(chunk) => {
                    chunk.live = chunk.live.saturating_sub(1);
                    chunk.live == 0
                }
                None => false,
            };
            if freed {
                self.text_chunks[index] = None;
                self.free_text.push(line.chunk);
                self.cache.borrow_mut().remove(line.chunk);
                if self.active_text == Some(line.chunk) {
                    self.active_text = None;
                }
            }
        }
        if line.span_chunk != NO_CHUNK {
            let index = line.span_chunk as usize;
            let freed = match self.span_chunks.get_mut(index).and_then(Option::as_mut) {
                Some(chunk) => {
                    chunk.live = chunk.live.saturating_sub(1);
                    chunk.live == 0
                }
                None => false,
            };
            if freed {
                self.span_chunks[index] = None;
                self.free_spans.push(line.span_chunk);
                if self.active_spans == Some(line.span_chunk) {
                    self.active_spans = None;
                }
            }
        }
    }

    fn append_text(&mut self, text: &str) -> (u32, u32, u32) {
        if text.is_empty() {
            return (NO_CHUNK, 0, 0);
        }
        let needed = text.len();
        let id = match self.active_text {
            Some(id) if self.text_has_room(id, needed) => id,
            _ => self.new_text_chunk(needed.max(TEXT_CHUNK_BYTES)),
        };
        let chunk = self.text_chunks[id as usize]
            .as_mut()
            .expect("文本块索引失效");
        let offset = match &mut chunk.data {
            TextData::Plain(data) => {
                let offset = data.len();
                data.push_str(text);
                offset
            }
            TextData::Packed(_) => unreachable!("活动文本块不应被压缩"),
        };
        chunk.live += 1;
        (id, offset as u32, needed as u32)
    }

    fn text_has_room(&self, id: u32, needed: usize) -> bool {
        self.text_chunks
            .get(id as usize)
            .and_then(Option::as_ref)
            .is_some_and(|chunk| match &chunk.data {
                TextData::Plain(data) => data.len() + needed <= TEXT_CHUNK_BYTES,
                TextData::Packed(_) => false,
            })
    }

    fn new_text_chunk(&mut self, capacity: usize) -> u32 {
        let chunk = TextChunk {
            data: TextData::Plain(String::with_capacity(capacity)),
            plain_len: 0,
            live: 0,
            pack_tried: false,
        };
        let id = match self.free_text.pop() {
            Some(id) => {
                self.text_chunks[id as usize] = Some(chunk);
                id
            }
            None => {
                self.text_chunks.push(Some(chunk));
                (self.text_chunks.len() - 1) as u32
            }
        };
        self.cache.borrow_mut().remove(id);
        self.active_text = Some(id);
        id
    }

    fn append_spans(&mut self, spans: &[StyleSpan]) -> (u32, u32, u16) {
        if spans.is_empty() {
            return (NO_CHUNK, 0, 0);
        }
        debug_assert!(spans.len() <= u16::MAX as usize);
        let needed = spans.len();
        let id = match self.active_spans {
            Some(id) if self.span_has_room(id, needed) => id,
            _ => self.new_span_chunk(needed.max(SPAN_CHUNK_SPANS)),
        };
        let chunk = self.span_chunks[id as usize]
            .as_mut()
            .expect("样式块索引失效");
        let offset = chunk.data.len();
        chunk.data.extend_from_slice(spans);
        chunk.live += 1;
        (id, offset as u32, needed as u16)
    }

    fn span_has_room(&self, id: u32, needed: usize) -> bool {
        self.span_chunks
            .get(id as usize)
            .and_then(Option::as_ref)
            .is_some_and(|chunk| chunk.data.len() + needed <= SPAN_CHUNK_SPANS)
    }

    fn new_span_chunk(&mut self, capacity: usize) -> u32 {
        let chunk = SpanChunk {
            data: Vec::with_capacity(capacity),
            live: 0,
        };
        let id = match self.free_spans.pop() {
            Some(id) => {
                self.span_chunks[id as usize] = Some(chunk);
                id
            }
            None => {
                self.span_chunks.push(Some(chunk));
                (self.span_chunks.len() - 1) as u32
            }
        };
        self.active_spans = Some(id);
        id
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
        let width = self.width.min(u32::MAX as usize) as u32;
        let spans = std::mem::take(&mut self.spans);
        self.history
            .push_line(&self.text, spans, self.line_started_ms, width);
        self.text.clear();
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

    fn line_at(history: &HistoryBuffer, seq: u64) -> LineView<'_> {
        history.get(seq).expect("历史行不存在")
    }

    #[test]
    fn splits_lines_and_records_styles() {
        let mut recorder = recorder();
        recorder.feed(b"\x1b[31mERROR\x1b[0m ok\r\nnext");
        let history = recorder.history();
        assert_eq!(history.len(), 1);
        let line = line_at(history, 0);
        assert_eq!(line.text(), "ERROR ok");
        assert_eq!(line.spans.len(), 1);
        assert_eq!(line.spans[0].start, 0);
        assert_eq!(line.spans[0].end, 5);
        assert_eq!(line.spans[0].style.fg, ansi()[1]);
    }

    #[test]
    fn default_style_spans_are_not_stored() {
        let mut recorder = recorder();
        recorder.feed(b"\x1b[0mplain text\n");
        let line = line_at(recorder.history(), 0);
        assert!(line.spans.is_empty());
    }

    #[test]
    fn carriage_return_replaces_line() {
        let mut recorder = recorder();
        recorder.feed(b"abc\rxy\n");
        assert_eq!(line_at(recorder.history(), 0).text(), "xy");
    }

    #[test]
    fn backspace_removes_previous_char() {
        let mut recorder = recorder();
        recorder.feed(b"ab\x08c\n");
        assert_eq!(line_at(recorder.history(), 0).text(), "ac");
    }

    #[test]
    fn tabs_expand_to_eight_columns() {
        let mut recorder = recorder();
        recorder.feed(b"a\tb\n");
        assert_eq!(line_at(recorder.history(), 0).text(), "a       b");
    }

    #[test]
    fn alt_screen_is_not_recorded() {
        let mut recorder = recorder();
        recorder.feed(b"before\n\x1b[?1049hTUI\r\nline\x1b[?1049lafter\n");
        let history = recorder.history();
        assert_eq!(history.len(), 2);
        assert_eq!(line_at(history, 0).text(), "before");
        assert_eq!(line_at(history, 1).text(), "after");
    }

    #[test]
    fn buffer_drops_oldest() {
        let mut history = HistoryBuffer::new(2);
        for text in ["a", "b", "c"] {
            history.push_line(text, Vec::new(), 0, 0);
        }
        assert_eq!(history.len(), 2);
        assert_eq!(history.first_seq(), 1);
        assert_eq!(history.last_seq(), Some(2));
        assert_eq!(history.get(1).unwrap().text(), "b");
        assert!(history.get(0).is_none());
    }

    #[test]
    fn clear_keeps_seq_monotonic() {
        let mut history = HistoryBuffer::new(10);
        history.push_line("a", Vec::new(), 0, 1);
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
        assert!(line_at(recorder.history(), 0).text().is_empty());
    }

    #[test]
    fn clear_screen_empties_history() {
        let mut recorder = recorder();
        recorder.feed(b"one\ntwo\n\x1b[2J\x1b[Hthree\n");
        let history = recorder.history();
        assert_eq!(history.len(), 1);
        let seq = history.last_seq().unwrap();
        assert_eq!(line_at(history, seq).text(), "three");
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
        assert_eq!(line_at(recorder.history(), 0).text(), "中文测试");
    }

    #[test]
    fn descriptor_stays_compact() {
        assert_eq!(std::mem::size_of::<HistoryLine>(), 32);
    }

    #[test]
    fn sealed_chunks_are_packed_and_restore_text() {
        let mut history = HistoryBuffer::new(10_000);
        let mut expected = Vec::new();
        for index in 0..1_000 {
            let text = format!("{index:04}-{}", "z".repeat(600));
            expected.push(text.clone());
            history.push_line(&text, Vec::new(), 0, 604);
        }
        assert!(history.pack_one());
        assert!(history
            .text_chunks
            .iter()
            .flatten()
            .any(|chunk| matches!(chunk.data, TextData::Packed(_))));
        for (index, text) in expected.iter().enumerate() {
            assert_eq!(history.get(index as u64).unwrap().text(), text);
        }
    }

    #[test]
    fn packed_chunks_survive_cache_eviction() {
        let mut history = HistoryBuffer::new(10_000);
        for index in 0..1_000 {
            let text = format!("{index:04}-{}", "q".repeat(600));
            history.push_line(&text, Vec::new(), 0, 604);
        }
        while history.pack_one() {}
        let first = history.get(0).unwrap().text().to_string();
        history.cache.borrow_mut().clear();
        assert_eq!(history.get(0).unwrap().text(), first);
    }

    #[test]
    fn clear_drops_decompressed_cache() {
        let mut history = HistoryBuffer::new(10_000);
        for index in 0..1_000 {
            let text = format!("{index:04}-{}", "c".repeat(600));
            history.push_line(&text, Vec::new(), 0, 604);
        }
        while history.pack_one() {}
        let _ = history.get(0).unwrap().text();
        assert!(!history.cache.borrow().entries.is_empty());
        history.clear();
        assert!(history.cache.borrow().entries.is_empty());
    }

    #[test]
    fn empty_lines_take_no_text_chunk() {
        let mut history = HistoryBuffer::new(10);
        history.push_line("", Vec::new(), 0, 0);
        assert_eq!(history.get(0).unwrap().text(), "");
        assert!(history.text_chunks.is_empty());
    }

    #[test]
    fn lines_survive_chunk_boundaries() {
        let mut history = HistoryBuffer::new(1_000);
        let mut expected = Vec::new();
        for index in 0..900 {
            let text = format!("{index:04}-{}", "x".repeat(600));
            expected.push(text.clone());
            history.push_line(&text, Vec::new(), index as i64, 604);
        }
        // 900 行 × 605 字节，跨过三个 256KB 文本块
        assert!(history.text_chunks.len() > 2);
        for (index, text) in expected.iter().enumerate() {
            assert_eq!(history.get(index as u64).unwrap().text(), text);
        }
    }

    #[test]
    fn trimming_releases_text_chunks() {
        let mut history = HistoryBuffer::new(1_000);
        for index in 0..600 {
            let text = format!("{index:04}-{}", "y".repeat(600));
            history.push_line(&text, Vec::new(), 0, 604);
        }
        let live_before = history
            .text_chunks
            .iter()
            .filter(|chunk| chunk.is_some())
            .count();
        assert!(live_before > 1);
        history.set_capacity(2);
        let live_after = history
            .text_chunks
            .iter()
            .filter(|chunk| chunk.is_some())
            .count();
        assert_eq!(live_after, 1);
        assert_eq!(
            history.get(history.last_seq().unwrap()).unwrap().text(),
            format!("0599-{}", "y".repeat(600))
        );
    }

    #[test]
    fn spans_of_kept_lines_survive_trimming() {
        let mut history = HistoryBuffer::new(1_000);
        let red = Style {
            fg: ansi()[1],
            fg_default: false,
            ..Style::default()
        };
        for index in 0..100 {
            let text = format!("line {index}");
            history.push_line(
                &text,
                vec![StyleSpan {
                    start: 0,
                    end: 4,
                    style: red,
                }],
                0,
                text.len() as u32,
            );
        }
        history.set_capacity(2);
        let line = history.get(history.last_seq().unwrap()).unwrap();
        assert_eq!(line.text(), "line 99");
        assert_eq!(line.spans.len(), 1);
        assert_eq!(line.spans[0].style.fg, ansi()[1]);
    }
}
