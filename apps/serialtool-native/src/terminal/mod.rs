//! 终端视图：alacritty_terminal 解析 VT，egui 按单元格自绘。
//!
//! 宽字符按两格处理，字形位置由列号决定，不依赖字体推进宽度。

use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::{Config, Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{Processor, Rgb, StdSyncHandler};
use eframe::egui::{self, PointerButton, Pos2, Rect, Sense};
use serial_core::now_ms;

use crate::highlight::Highlighter;
use crate::history::HistoryBuffer;
use crate::palette::{bg, cursor_color, fg};
use crate::recorder::HistoryRecorder;
use crate::search::{SearchMatch, SearchPattern};
use crate::selection::HistorySelection;

mod input;
mod menu;
mod render;
mod scroll;
mod selection;

pub use menu::RightClick;

use input::{
    cell_at, mouse_modifiers, push_mouse_report, MouseEncoding, MouseReport, MouseTracking,
};
use menu::open_folder;
use render::{draw_history, HistoryRow, Renderer};

/// VT 网格只保留可见屏附近的少量回滚，其余交给历史记录。
/// 1000 行正好是 alacritty 一次惰性分配的块大小，足够 resize 取行。
const GRID_HISTORY: usize = 1_000;
const HISTORY_GALLEY_CACHE: usize = 2_000;
const CONTENT_PADDING: f32 = 8.0;
const SCROLLBAR_WIDTH: f32 = 12.0;
const SCROLLBAR_THUMB_MIN: f32 = 24.0;
/// 光标连续可见超过该时长才绘制，过滤 tmux 重绘时 ?25h/?25l 的瞬态。
const CURSOR_SHOW_DELAY: Duration = Duration::from_millis(100);
/// 用户输入后继续跟随硬件光标的时长；超时后冻结输入法锚点。
const IME_FOLLOW: Duration = Duration::from_millis(300);

#[derive(Clone, Copy)]
struct TermSize {
    lines: usize,
    columns: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}


/// 一帧的绘制与输入参数。
pub struct View<'a> {
    pub capture_keys: bool,
    pub blocked: Rect,
    pub matches: &'a [SearchMatch],
    pub current_match: Option<usize>,
    pub search_query: &'a str,
    pub case_sensitive: bool,
    pub use_regex: bool,
    pub timestamps: bool,
    /// 程序处于备用屏幕，禁止清屏
    pub alt_screen: bool,
    pub right_click: RightClick,
    pub clear_shortcut: &'a str,
    /// 右键菜单「打开日志文件夹」的目标目录；None 时该项不可用
    pub log_dir: Option<&'a Path>,
    pub highlighter: Option<&'a Highlighter>,
}

/// 收集终端对程序查询（设备属性、光标位置、颜色、窗口尺寸）的应答，
/// 由 `take_replies` 取出后写回会话。
struct QueryListener {
    replies: Rc<RefCell<Vec<u8>>>,
    /// 程序通过 OSC 52 写入剪贴板的文本
    clipboard: Rc<RefCell<Option<String>>>,
    /// (行, 列, 单元格宽, 单元格高)，窗口尺寸查询用
    viewport: Rc<StdCell<(u16, u16, u16, u16)>>,
}

impl EventListener for QueryListener {
    fn send_event(&self, event: TermEvent) {
        match event {
            TermEvent::PtyWrite(text) => {
                self.replies.borrow_mut().extend_from_slice(text.as_bytes());
            }
            TermEvent::ClipboardStore(_, text) => {
                *self.clipboard.borrow_mut() = Some(text);
            }
            TermEvent::ColorRequest(index, format) => {
                let reply = format(query_color(index));
                self.replies.borrow_mut().extend_from_slice(reply.as_bytes());
            }
            TermEvent::TextAreaSizeRequest(format) => {
                let (lines, columns, cell_width, cell_height) = self.viewport.get();
                let reply = format(WindowSize {
                    num_lines: lines,
                    num_cols: columns,
                    cell_width,
                    cell_height,
                });
                self.replies.borrow_mut().extend_from_slice(reply.as_bytes());
            }
            _ => {}
        }
    }
}

/// 颜色查询的索引：256 前景、257 背景、258 光标，其余为 0~255 调色板。
fn query_color(index: usize) -> Rgb {
    let color = match index {
        256 => fg(),
        257 => bg(),
        258 => cursor_color(),
        index => crate::palette::indexed_color(index as u8),
    };
    Rgb {
        r: color.r(),
        g: color.g(),
        b: color.b(),
    }
}

pub struct TerminalView {
    term: Term<QueryListener>,
    processor: Processor<StdSyncHandler>,
    /// 待写回会话的查询应答
    replies: Rc<RefCell<Vec<u8>>>,
    /// 待写入系统剪贴板的文本（OSC 52）
    clipboard: Rc<RefCell<Option<String>>>,
    viewport: Rc<StdCell<(u16, u16, u16, u16)>>,
    size: TermSize,
    scroll_acc: f32,
    /// 拖拽选区自动滚动的时间累积
    drag_scroll_acc: f32,
    cell_width: f32,
    cell_height: f32,
    /// 备屏每行最后一次更新时间；None 表示该行还没写过
    alt_stamps: Vec<Option<i64>>,
    /// 已上报给程序的鼠标按键，松开时要按同一按键回传
    mouse_button: Option<PointerButton>,
    /// 上一次拖拽移动上报的单元格，避免同格重复发送
    last_mouse_cell: Option<(usize, usize)>,
    renderer: Renderer,
    font_size: f32,
    recorder: HistoryRecorder,
    /// Some(seq) 时显示历史，seq 是视口底部那一行
    history_view: Option<u64>,
    history_galleys: HashMap<u64, Arc<egui::Galley>>,
    history_width: f32,
    history_rows: Vec<HistoryRow>,
    history_selection: Option<HistorySelection>,
    grid_selecting: bool,
    history_selecting: bool,
    last_rect: Rect,
    content_rect: Rect,
    last_id: egui::Id,
    focus_pending: bool,
    auto_copy: bool,
    menu_open: bool,
    menu_pos: Option<Pos2>,
    /// 硬件光标从何时起持续可见
    cursor_shown_at: Option<Instant>,
    /// 输入法锚点（屏幕行列），冻结后不再跟随后台重绘
    ime_anchor: Option<(usize, usize)>,
    /// 用户输入后继续跟随光标的截止时间
    ime_follow_until: Option<Instant>,
    /// 输入法正在组合、尚未提交的文字
    preedit: String,
}

impl TerminalView {
    pub fn new(font_size: f32, history_capacity: usize) -> Self {
        let size = TermSize {
            lines: 24,
            columns: 80,
        };
        let config = Config {
            scrolling_history: GRID_HISTORY,
            ..Default::default()
        };
        let replies = Rc::new(RefCell::new(Vec::new()));
        let clipboard = Rc::new(RefCell::new(None));
        let viewport = Rc::new(StdCell::new((24, 80, 8, 16)));
        let listener = QueryListener {
            replies: replies.clone(),
            clipboard: clipboard.clone(),
            viewport: viewport.clone(),
        };
        Self {
            term: Term::new(config, &size, listener),
            processor: Processor::new(),
            replies,
            clipboard,
            viewport,
            size,
            scroll_acc: 0.0,
            drag_scroll_acc: 0.0,
            cell_width: 8.0,
            cell_height: 16.0,
            alt_stamps: Vec::new(),
            mouse_button: None,
            last_mouse_cell: None,
            renderer: Renderer::new(),
            font_size,
            recorder: HistoryRecorder::new(history_capacity.max(1)),
            history_view: None,
            history_galleys: HashMap::new(),
            history_width: 0.0,
            history_rows: Vec::new(),
            history_selection: None,
            grid_selecting: false,
            history_selecting: false,
            last_rect: Rect::NOTHING,
            content_rect: Rect::NOTHING,
            last_id: egui::Id::NULL,
            focus_pending: false,
            auto_copy: true,
            menu_open: false,
            menu_pos: None,
            cursor_shown_at: None,
            ime_anchor: None,
            ime_follow_until: None,
            preedit: String::new(),
        }
    }

    pub fn set_auto_copy(&mut self, auto_copy: bool) {
        self.auto_copy = auto_copy;
    }

    pub fn set_font_size(&mut self, font_size: f32) {
        if (self.font_size - font_size).abs() < 0.01 {
            return;
        }
        self.font_size = font_size;
        self.renderer = Renderer::new();
        self.history_galleys.clear();
        self.history_rows.clear();
        self.history_selection = None;
        self.grid_selecting = false;
        self.history_selecting = false;
        self.term.selection = None;
    }

    pub fn set_history_capacity(&mut self, capacity: usize) {
        self.recorder.set_capacity(capacity);
        let history = self.recorder.history();
        match (self.history_view, history.last_seq()) {
            (Some(seq), Some(last)) => {
                self.history_view =
                    Some(seq.clamp(history.first_seq(), last));
            }
            (Some(_), None) => {
                self.history_view = None;
            }
            (None, _) => {}
        }
    }

    pub fn clear_galley_cache(&mut self) {
        self.history_galleys.clear();
    }

    /// 配色切换后重建字形与历史布局缓存，避免沿用旧主题颜色。
    pub fn refresh_theme(&mut self) {
        self.reset_text_cache();
    }

    /// 字体切换后重建度量与布局缓存。
    pub fn refresh_fonts(&mut self) {
        self.reset_text_cache();
    }

    fn reset_text_cache(&mut self) {
        self.renderer = Renderer::new();
        self.history_galleys.clear();
        self.history_rows.clear();
    }

    pub fn feed(&mut self, ctx: &egui::Context, bytes: &[u8]) {
        self.processor.advance(&mut self.term, bytes);
        self.update_alt_stamps();
        self.recorder.feed(bytes);
        ctx.request_repaint();
    }

    /// 取出终端对程序查询的应答，调用方负责写回会话。
    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut *self.replies.borrow_mut())
    }

    /// 取出程序通过 OSC 52 写入剪贴板的文本。
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.borrow_mut().take()
    }

    /// 上翻、搜索前把屏幕窗口里的待定行提交进历史。
    pub fn flush_history(&mut self) {
        self.recorder.flush();
    }

    /// 是否处于备用屏幕；top/htop/tmux 这类全屏程序自己维护画面，不能替它清屏。
    pub fn alt_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// 备屏没有历史行，用 alacritty 的损坏行记录每一行最后一次更新时间。
    fn update_alt_stamps(&mut self) {
        if !self.term.mode().contains(TermMode::ALT_SCREEN) {
            self.alt_stamps.clear();
            self.term.reset_damage();
            return;
        }
        if self.alt_stamps.len() != self.size.lines {
            self.alt_stamps = vec![None; self.size.lines];
        }
        let now = now_ms();
        match self.term.damage() {
            TermDamage::Full => {
                for stamp in &mut self.alt_stamps {
                    *stamp = Some(now);
                }
            }
            TermDamage::Partial(lines) => {
                for bounds in lines {
                    if let Some(stamp) = self.alt_stamps.get_mut(bounds.line) {
                        *stamp = Some(now);
                    }
                }
            }
        }
        self.term.reset_damage();
    }

    fn mouse_report(&self) -> Option<MouseReport> {
        let mode = self.term.mode();
        let tracking = if mode.contains(TermMode::MOUSE_MOTION) {
            MouseTracking::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            MouseTracking::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseTracking::Click
        } else {
            return None;
        };
        let encoding = if mode.contains(TermMode::SGR_MOUSE) {
            MouseEncoding::Sgr
        } else if mode.contains(TermMode::UTF8_MOUSE) {
            MouseEncoding::Utf8
        } else {
            MouseEncoding::Legacy
        };
        Some(MouseReport { tracking, encoding })
    }

    pub fn history_len(&self) -> usize {
        self.recorder.history().len()
    }

    /// 当前终端网格尺寸：(列, 行)。
    pub fn term_size(&self) -> (u16, u16) {
        let columns = self.size.columns.min(u16::MAX as usize) as u16;
        let lines = self.size.lines.min(u16::MAX as usize) as u16;
        (columns, lines)
    }

    pub fn history(&self) -> &HistoryBuffer {
        self.recorder.history()
    }

    pub fn view_seq(&self) -> Option<u64> {
        self.history_view
            .or_else(|| self.recorder.history().last_seq())
    }

    pub fn focus_seq(&mut self, seq: u64) {
        self.recorder.flush();
        self.scroll_grid_to_bottom();
        let Some(last) = self.recorder.history().last_seq() else {
            return;
        };
        let Some(min_full) = self.min_full_anchor() else {
            self.history_view = None;
            return;
        };
        let seq = seq.clamp(min_full, last);
        let half = (self.size.lines / 2) as u64;
        self.history_view =
            Some(seq.saturating_add(half).clamp(min_full, last));
        self.term.selection = None;
    }

    /// 下一帧绘制时把焦点交给终端；新标签的控件 id 尚未生成时也能生效。
    pub fn request_focus(&mut self) {
        self.focus_pending = true;
    }

    pub fn clear(&mut self, ctx: &egui::Context) {
        if self.alt_screen() {
            return;
        }
        self.feed(ctx, b"\x1b[2J\x1b[H");
        self.scroll_grid_to_bottom();
        self.recorder.clear();
        self.history_view = None;
        self.history_galleys.clear();
        self.history_rows.clear();
        self.history_selection = None;
        self.term.selection = None;
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &View<'_>) -> Vec<u8> {
        if self.recorder.maintain() {
            ui.ctx().request_repaint();
        }
        let available = ui.available_size();
        if available.x < 20.0 || available.y < 20.0 {
            return Vec::new();
        }
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        self.last_rect = rect;
        self.last_id = response.id;
        if std::mem::take(&mut self.focus_pending) {
            response.request_focus();
        }
        // egui 不会因为点击就自动授予焦点，点回终端要自己把焦点拿回来
        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        if response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    self.last_id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }

        self.renderer.ensure_metrics(ui.ctx(), self.font_size);
        let (cell_width, row_height, gutter) = {
            let metrics = self.renderer.metrics.as_ref().unwrap();
            let gutter = if view.timestamps {
                (metrics.stamp_width + 10.0).min(rect.width() * 0.4)
            } else {
                CONTENT_PADDING
            };
            (metrics.cell_width, metrics.row_height, gutter)
        };
        self.cell_width = cell_width;
        self.cell_height = row_height;
        let scrollbar_hit = Rect::from_min_max(
            Pos2::new(rect.right() - SCROLLBAR_WIDTH, rect.top()),
            rect.max,
        );
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + gutter, rect.top()),
            Pos2::new(rect.right() - SCROLLBAR_WIDTH, rect.bottom()),
        );
        self.content_rect = content;

        let columns = ((content.width() / cell_width).floor() as usize).max(2);
        let lines = ((content.height() / row_height).floor() as usize).max(1);
        self.viewport.set((
            lines.min(u16::MAX as usize) as u16,
            columns.min(u16::MAX as usize) as u16,
            cell_width.round().clamp(0.0, u16::MAX as f32) as u16,
            row_height.round().clamp(0.0, u16::MAX as f32) as u16,
        ));
        if columns != self.size.columns || lines != self.size.lines {
            self.size = TermSize { lines, columns };
            self.term.resize(self.size);
            self.recorder.set_size(lines, columns);
            self.alt_stamps = vec![None; lines];
            self.scroll_acc = 0.0;
        }

        if response.gained_focus() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::IMEAllowed(true));
        }
        if response.lost_focus() {
            self.preedit.clear();
        }

        let mut wheel = Vec::new();
        if response.hovered() {
            let (delta, shift, modifiers) = ui.input(|input| {
                (
                    input.smooth_scroll_delta,
                    input.modifiers.shift,
                    input.modifiers,
                )
            });
            let delta = if shift { delta.x } else { delta.y };
            self.scroll_acc += delta;
            let rows = (self.scroll_acc / row_height).trunc() as i32;
            if rows != 0 {
                self.scroll_acc -= rows as f32 * row_height;
                if !shift && self.mouse_report().is_some() {
                    if let Some(pos) = ui.input(|input| input.pointer.hover_pos()) {
                        if let Some(cell) = cell_at(
                            content,
                            cell_width,
                            row_height,
                            columns,
                            lines,
                            pos,
                        ) {
                            let report = self.mouse_report().unwrap();
                            let code = (if rows > 0 { 64 } else { 65 })
                                + mouse_modifiers(modifiers);
                            for _ in 0..rows.unsigned_abs() {
                                push_mouse_report(
                                    &mut wheel,
                                    report.encoding,
                                    code,
                                    cell.0,
                                    cell.1,
                                    false,
                                );
                            }
                        }
                    }
                    ui.ctx().request_repaint();
                } else if !shift
                    && self.term.mode().contains(TermMode::ALT_SCREEN)
                    && self.term.mode().contains(TermMode::ALTERNATE_SCROLL)
                {
                    let app_cursor = self.term.mode().contains(TermMode::APP_CURSOR);
                    let key = if rows > 0 { b'A' } else { b'B' };
                    for _ in 0..rows.unsigned_abs() {
                        if app_cursor {
                            wheel.extend_from_slice(&[0x1b, b'O', key]);
                        } else {
                            wheel.extend_from_slice(&[0x1b, b'[', key]);
                        }
                    }
                    ui.ctx().request_repaint();
                } else if self.term.grid().display_offset() > 0 {
                    self.term.scroll_display(Scroll::Delta(rows));
                    ui.ctx().request_repaint();
                } else {
                    self.scroll_history(rows);
                    ui.ctx().request_repaint();
                }
            }
        }

        let mut input = self.collect_input(ui, &response, view.capture_keys);
        let typing = !view.capture_keys
            && response.has_focus()
            && ui.input(|state| has_input_event(&state.events));
        if !input.is_empty() || typing {
            self.ime_follow_until = Some(Instant::now() + IME_FOLLOW);
        }
        input.extend(self.collect_mouse(ui, &response));
        input.extend(wheel);

        self.layout_view(ui, content, view.highlighter);
        self.handle_pointer(
            ui,
            &response,
            cell_width,
            row_height,
            view.blocked.union(scrollbar_hit),
        );

        let menu = self.handle_right_click(&response, view, &mut input);
        if !input.is_empty() {
            self.scroll_grid_to_bottom();
            self.history_view = None;
            self.history_selection = None;
            self.term.selection = None;
        }
        if menu.copy {
            self.copy_active_selection(ui.ctx());
        }
        if menu.select_all {
            self.select_all();
            response.request_focus();
        }
        if menu.clear {
            self.clear(ui.ctx());
        }
        if menu.open_log {
            if let Some(dir) = view.log_dir {
                open_folder(dir);
            }
        }

        let cursor_ready = self.cursor_draw_ready(ui);
        let app_caret = render::app_drawn_caret(&self.term, self.size);
        ui.painter_at(rect).rect_filled(rect, 0.0, bg());
        if self.history_view.is_some() && !self.history_rows.is_empty() {
            draw_history(
                ui,
                content,
                &self.history_rows,
                self.recorder.history(),
                self.history_selection.as_ref(),
                view.matches,
                view.current_match,
            );
        } else {
            let pattern = SearchPattern::new(
                view.search_query,
                view.case_sensitive,
                view.use_regex,
            );
            self.renderer.draw(
                ui,
                &self.term,
                content,
                self.size,
                view.highlighter,
                pattern.as_ref(),
                cursor_ready && app_caret.is_none(),
            );
        }
        if view.timestamps {
            self.draw_gutter(
                ui,
                rect,
                content,
                row_height,
                self.history_view.is_some(),
            );
        }
        self.draw_scrollbar(ui, rect, scrollbar_hit);
        if response.has_focus() {
            self.report_ime_caret(
                ui,
                content,
                cell_width,
                row_height,
                cursor_ready,
                app_caret,
            );
            self.draw_preedit(ui, content, cell_width, row_height);
        }
        input
    }

    /// 光标稳定可见后才绘制，过滤 tmux 重绘时一闪而过的显示状态。
    fn cursor_draw_ready(&mut self, ui: &egui::Ui) -> bool {
        if !self.term.mode().contains(TermMode::SHOW_CURSOR) {
            self.cursor_shown_at = None;
            return false;
        }
        let now = Instant::now();
        if self.cursor_shown_at.is_none() {
            self.cursor_shown_at = Some(now);
        }
        let elapsed = self
            .cursor_shown_at
            .map(|since| now.duration_since(since))
            .unwrap_or_default();
        let ready = cursor_ready_after(Some(elapsed));
        if !ready {
            ui.ctx().request_repaint_after(
                CURSOR_SHOW_DELAY.saturating_sub(elapsed),
            );
        }
        ready
    }

}

fn cursor_ready_after(visible_for: Option<Duration>) -> bool {
    visible_for.is_some_and(|duration| duration >= CURSOR_SHOW_DELAY)
}

/// 本帧是否有键盘或输入法事件；中文输入的预编辑不产生终端字节，同样要跟随光标。
fn has_input_event(events: &[egui::Event]) -> bool {
    events.iter().any(|event| match event {
        egui::Event::Key { pressed, .. } => *pressed,
        egui::Event::Text(_) | egui::Event::Ime(_) | egui::Event::Paste(_) => true,
        _ => false,
    })
}

/// 光标稳定可见、或用户刚输入过、或还没有锚点时更新输入法位置。
fn ime_should_follow(stable: bool, following: bool, anchored: bool) -> bool {
    stable || following || !anchored
}

/// 单元格是否落在行尾两格内。
fn at_line_end(column: usize, columns: usize) -> bool {
    column + 2 >= columns
}


#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::index::{Column, Line, Point, Side};
    use alacritty_terminal::selection::{Selection, SelectionType};
    use eframe::egui::Color32;

    use super::input::paste_bytes;
    use super::render::row_overrides;

    #[test]
    fn cursor_waits_until_stable() {
        assert!(!cursor_ready_after(None));
        assert!(!cursor_ready_after(Some(Duration::from_millis(99))));
        assert!(cursor_ready_after(Some(Duration::from_millis(100))));
    }

    #[test]
    fn ime_preedit_text_is_not_forwarded() {
        let events = [
            egui::Event::Ime(egui::ImeEvent::Preedit("ni".into())),
            egui::Event::Text("n".into()),
        ];
        assert!(super::input::ime_composing(&events, ""));
        let plain = [egui::Event::Text("n".into())];
        assert!(!super::input::ime_composing(&plain, ""));
    }

    #[test]
    fn history_bottom_matches_grid_rows() {
        let content = Rect::from_min_size(
            Pos2::new(10.0, 20.0),
            egui::vec2(800.0, 100.0),
        );
        assert_eq!(super::render::history_bottom(content, 4, 20.0), 100.0);
        assert_eq!(super::render::history_bottom(content, 10, 20.0), 120.0);
    }

    #[test]
    fn history_formats_use_grid_row_height() {
        let metrics = super::render::Metrics {
            cell_width: 8.0,
            row_height: 17.5,
            baseline: 13.0,
            fonts: std::array::from_fn(|_| egui::FontId::monospace(13.0)),
            stamp_font: egui::FontId::monospace(11.0),
            stamp_width: 60.0,
        };
        assert_eq!(
            super::render::base_format(&metrics).line_height,
            Some(17.5)
        );
        assert_eq!(
            super::render::span_format(crate::history::Style::default(), &metrics)
                .line_height,
            Some(17.5)
        );
    }

    #[test]
    fn ime_keeps_composing_between_frames() {
        let empty = [egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }];
        assert!(super::input::ime_composing(&empty, "ni"));
        assert!(super::input::ime_composing(
            &[egui::Event::Ime(egui::ImeEvent::Enabled)],
            ""
        ));
        assert!(!super::input::ime_composing(&empty, ""));
    }

    #[test]
    fn ime_commit_returns_text_and_clears_preedit() {
        let mut view = TerminalView::new(13.0, 100);
        let preedit = egui::ImeEvent::Preedit("ni".into());
        assert!(view.apply_ime_event(&preedit).is_none());
        assert_eq!(view.preedit, "ni");
        let commit = egui::ImeEvent::Commit("你".into());
        assert_eq!(view.apply_ime_event(&commit), Some("你"));
        assert!(view.preedit.is_empty());
        assert!(view.apply_ime_event(&egui::ImeEvent::Disabled).is_none());
        assert!(view.preedit.is_empty());
    }

    #[test]
    fn ime_preedit_counts_as_typing() {
        let preedit = egui::Event::Ime(egui::ImeEvent::Preedit("ni".into()));
        assert!(has_input_event(&[preedit]));
        let release = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Default::default(),
        };
        assert!(!has_input_event(&[release]));
        assert!(!has_input_event(&[egui::Event::PointerMoved(Pos2::ZERO)]));
    }

    #[test]
    fn clear_is_ignored_in_alt_screen() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"\x1b[?1049hhello");
        assert!(view.alt_screen());
        view.clear(&ctx);
        let grid = view.term.grid();
        let text: String = (0..5).map(|i| grid[Line(0)][Column(i)].c).collect();
        assert_eq!(text, "hello");
    }

    #[test]
    fn clear_blanks_main_screen() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"hello");
        view.clear(&ctx);
        let grid = view.term.grid();
        let text: String = (0..5).map(|i| grid[Line(0)][Column(i)].c).collect();
        assert_eq!(text, "     ");
    }

    #[test]
    fn finds_app_drawn_caret() {
        let term = test_term(b"ab\x1b[7m \x1b[0m");
        let size = TermSize {
            lines: 2,
            columns: 20,
        };
        assert_eq!(super::render::app_drawn_caret(&term, size), Some((0, 2)));
        assert_eq!(
            super::render::app_drawn_caret(&test_term(b"plain"), size),
            None
        );
    }

    #[test]
    fn line_end_cells_are_rejected() {
        assert!(!at_line_end(212, 215));
        assert!(at_line_end(213, 215));
        assert!(at_line_end(214, 215));
    }

    #[test]
    fn ime_follows_until_anchored() {
        assert!(ime_should_follow(true, false, true));
        assert!(ime_should_follow(false, true, true));
        assert!(ime_should_follow(false, false, false));
        assert!(!ime_should_follow(false, false, true));
    }

    #[test]
    fn paste_normalizes_line_endings() {
        assert_eq!(paste_bytes("a\r\nb\nc\rd", false), b"a\rb\rc\rd");
    }

    #[test]
    fn paste_wraps_when_bracketed() {
        assert_eq!(
            paste_bytes("a\nb", true),
            b"\x1b[200~a\rb\x1b[201~"
        );
    }

    fn test_term(text: &[u8]) -> Term<VoidListener> {
        let size = TermSize {
            lines: 2,
            columns: 20,
        };
        let config = Config {
            scrolling_history: 10,
            ..Default::default()
        };
        let mut term = Term::new(config, &size, VoidListener);
        let mut processor: Processor<StdSyncHandler> = Processor::new();
        processor.advance(&mut term, text);
        term
    }

    fn error_highlighter() -> Highlighter {
        Highlighter::new(&[serial_core::HighlightRule {
            id: "error".into(),
            name: "error".into(),
            pattern: "ERROR".into(),
            color: "#ff0000".into(),
            bold: true,
            enabled: true,
            custom: true,
        }])
    }

    #[test]
    fn highlights_grid_columns() {
        let term = test_term(b"ERROR ok");
        let highlighter = error_highlighter();
        let overrides = row_overrides(&term.grid()[Line(0)], 20, &highlighter);
        assert_eq!(
            overrides[0].map(|span| span.color),
            Some(Color32::from_rgb(255, 0, 0))
        );
        assert!(overrides[0].unwrap().bold);
        assert!(overrides[5].is_none());
    }

    #[test]
    fn highlights_after_wide_character() {
        let term = test_term("中ERROR".as_bytes());
        let highlighter = error_highlighter();
        let overrides = row_overrides(&term.grid()[Line(0)], 20, &highlighter);
        assert!(overrides[1].is_none());
        assert!(overrides[2].is_some());
        assert!(overrides[6].is_some());
        assert!(overrides[7].is_none());
    }

    #[test]
    fn copies_simple_grid_selection() {
        let size = TermSize {
            lines: 4,
            columns: 20,
        };
        let config = Config {
            scrolling_history: 10,
            ..Default::default()
        };
        let mut term = Term::new(config, &size, VoidListener);
        let mut processor: Processor<StdSyncHandler> = Processor::new();
        processor.advance(&mut term, b"hello world\r\nsecond line");

        term.selection = Some(Selection::new(
            SelectionType::Simple,
            Point::new(Line(0), Column(0)),
            Side::Left,
        ));
        if let Some(selection) = term.selection.as_mut() {
            selection.update(Point::new(Line(0), Column(4)), Side::Right);
        }
        assert_eq!(term.selection_to_string().as_deref(), Some("hello"));
    }

    #[test]
    fn select_all_covers_whole_history() {
        let mut view = TerminalView::new(13.0, 100);
        view.recorder.feed(b"first\r\nsecond\r\n");
        view.select_all();
        let selection = view.history_selection.unwrap();
        assert_eq!(
            selection.text(view.recorder.history()),
            "first\nsecond"
        );
    }

    #[test]
    fn scroll_waits_until_history_fills_screen() {
        let mut view = TerminalView::new(13.0, 100);
        view.size = TermSize {
            lines: 5,
            columns: 20,
        };
        view.recorder.feed(b"one\r\n");
        view.scroll_history(1);
        assert!(view.history_view.is_none());
        view.scroll_history(-1);
        assert!(view.history_view.is_none());

        for index in 0..10 {
            let line = format!("line {index}\r\n");
            view.recorder.feed(line.as_bytes());
        }
        view.scroll_history(1);
        assert!(view.history_view.is_some());
    }

    #[test]
    fn drag_scroll_speeds_up_away_from_edge() {
        assert_eq!(super::input::drag_scroll_rows(0.0, 10.0), 1);
        assert_eq!(super::input::drag_scroll_rows(39.0, 10.0), 1);
        assert_eq!(super::input::drag_scroll_rows(40.0, 10.0), 2);
        assert_eq!(super::input::drag_scroll_rows(400.0, 10.0), 4);
    }

    #[test]
    fn history_drag_scroll_stops_at_newest_line() {
        let mut view = TerminalView::new(13.0, 100);
        view.size = TermSize {
            lines: 5,
            columns: 20,
        };
        for index in 0..12 {
            let line = format!("line {index}\r\n");
            view.recorder.feed(line.as_bytes());
        }
        view.scroll_history(2);
        assert!(view.history_view.is_some());
        let last = view.recorder.history().last_seq().unwrap();
        view.scroll_history_for_drag(-100);
        assert_eq!(view.history_view, Some(last.saturating_sub(1)));
    }

    #[test]
    fn entering_history_view_resets_grid_offset() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.size = TermSize {
            lines: 5,
            columns: 20,
        };
        view.term.resize(view.size);
        for index in 0..12 {
            let line = format!("line {index}\r\n");
            view.feed(&ctx, line.as_bytes());
        }
        view.term.scroll_display(Scroll::Delta(1));
        assert_eq!(view.term.grid().display_offset(), 1);
        view.scroll_history(1);
        assert_eq!(view.term.grid().display_offset(), 0);
    }

    #[test]
    fn encodes_sgr_mouse_reports() {
        let mut out = Vec::new();
        push_mouse_report(&mut out, MouseEncoding::Sgr, 0, 4, 2, false);
        assert_eq!(out, b"\x1b[<0;5;3M");
        out.clear();
        push_mouse_report(&mut out, MouseEncoding::Sgr, 0, 4, 2, true);
        assert_eq!(out, b"\x1b[<0;5;3m");
    }

    #[test]
    fn encodes_legacy_wheel_report() {
        let mut out = Vec::new();
        push_mouse_report(&mut out, MouseEncoding::Legacy, 64, 0, 0, false);
        assert_eq!(out, b"\x1b[M`!!");
    }

    #[test]
    fn osc52_stores_clipboard_text() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"\x1b]52;;aGVsbG8=\x07");
        assert_eq!(view.take_clipboard().as_deref(), Some("hello"));
    }

    #[test]
    fn replies_to_device_attributes_query() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"\x1b[0c");
        assert_eq!(view.take_replies(), b"\x1b[?6c");
    }

    #[test]
    fn replies_to_cursor_position_query() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"\x1b[6n");
        assert_eq!(view.take_replies(), b"\x1b[1;1R");
    }

    #[test]
    fn replies_to_text_area_size_query() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"\x1b[18t");
        assert_eq!(view.take_replies(), b"\x1b[8;24;80t");
    }

    #[test]
    fn replies_to_background_color_query() {
        let mut view = TerminalView::new(13.0, 100);
        let ctx = egui::Context::default();
        view.feed(&ctx, b"\x1b]11;?\x1b\\");
        let replies = view.take_replies();
        assert!(replies.starts_with(b"\x1b]11;rgb:"), "{replies:?}");
        assert!(replies.ends_with(b"\x1b\\"), "{replies:?}");
    }

    #[test]
    fn alt_screen_rows_get_stamps_and_clear_on_exit() {
        let ctx = egui::Context::default();
        let mut view = TerminalView::new(13.0, 100);
        view.size = TermSize {
            lines: 4,
            columns: 20,
        };
        view.term.resize(view.size);
        view.feed(&ctx, b"\x1b[?1049hfirst\r\nsecond");
        assert_eq!(view.alt_stamps.len(), 4);
        assert!(view.alt_stamps.iter().any(Option::is_some));
        view.feed(&ctx, b"\x1b[?1049l");
        assert!(view.alt_stamps.is_empty());
    }

    #[test]
    fn alt_screen_stamps_every_row() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut view = TerminalView::new(13.0, 100);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(500.0, 400.0),
            )),
            ..Default::default()
        };
        let view_args = || View {
            capture_keys: false,
            blocked: Rect::NOTHING,
            matches: &[],
            current_match: None,
            search_query: "",
            case_sensitive: false,
            use_regex: false,
            timestamps: true,
            alt_screen: true,
            right_click: RightClick::Menu,
            clear_shortcut: "",
            log_dir: None,
            highlighter: None,
        };
        let _ = ctx.run(input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                view.show(ui, &view_args());
            });
        });
        let lines = view.size.lines;
        view.feed(&ctx, b"\x1b[?1049hfirst\r\nsecond");
        let output = ctx.run(input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                view.show(ui, &view_args());
            });
        });
        let stamps = output
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text)
                    if text.galley.text().len() == 10
                        && text.galley.text().starts_with('['))
            })
            .count();
        assert_eq!(stamps, lines, "备用屏幕每行都应有时间戳");
    }
}


