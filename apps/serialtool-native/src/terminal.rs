//! 终端视图：alacritty_terminal 解析 VT，egui 按单元格自绘。
//!
//! 宽字符按两格处理，字形位置由列号决定，不依赖字体推进宽度。

use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Row};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{viewport_to_point, Config, Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{
    Color, CursorShape, NamedColor, Processor, Rgb, StdSyncHandler,
};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align2, Color32, Event, FontFamily, FontId, ImeEvent, Key, Modifiers, PointerButton,
    Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use serial_core::now_ms;

use crate::highlight::{Highlighter, Span};
use crate::history::{HistoryBuffer, HistoryRecorder, LineView, Style};
use crate::palette::{
    ansi_color, bg, cursor_color, fg, scrollbar_thumb, scrollbar_track,
};
use crate::search::{SearchMatch, SearchPattern};
use crate::selection::{HistorySelection, TextPos};
use crate::stamp;
use crate::theme;

/// VT 网格只保留可见屏附近的少量回滚，其余交给历史记录。
/// 1000 行正好是 alacritty 一次惰性分配的块大小，足够 resize 取行。
const GRID_HISTORY: usize = 1_000;
const HISTORY_GALLEY_CACHE: usize = 2_000;
const SCROLLBAR_WIDTH: f32 = 12.0;
const SCROLLBAR_THUMB_MIN: f32 = 24.0;

fn stamp_color() -> Color32 {
    if theme::terminal_light() {
        Color32::from_rgb(0x6b, 0x72, 0x80)
    } else {
        Color32::from_rgb(0x8b, 0x9d, 0xb4)
    }
}

fn selection_bg() -> Color32 {
    if theme::terminal_light() {
        Color32::from_rgba_unmultiplied(1, 132, 188, 56)
    } else {
        Color32::from_rgba_premultiplied(0x1c, 0x38, 0x55, 0x50)
    }
}

fn match_bg() -> Color32 {
    Color32::from_rgb(79, 80, 169)
}

fn current_match_bg() -> Color32 {
    Color32::from_rgb(112, 114, 214)
}

/// 程序请求的鼠标上报粒度。
#[derive(Clone, Copy, PartialEq, Eq)]
enum MouseTracking {
    Click,
    Drag,
    Motion,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MouseEncoding {
    Sgr,
    Utf8,
    Legacy,
}

#[derive(Clone, Copy)]
struct MouseReport {
    tracking: MouseTracking,
    encoding: MouseEncoding,
}

fn button_code(button: PointerButton) -> Option<u8> {
    match button {
        PointerButton::Primary => Some(0),
        PointerButton::Middle => Some(1),
        PointerButton::Secondary => Some(2),
        _ => None,
    }
}

fn mouse_modifiers(modifiers: Modifiers) -> u8 {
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

fn push_number(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(value.to_string().as_bytes());
}

fn clamp_coord(value: usize) -> u8 {
    value.min(223) as u8
}

fn push_utf8_byte(out: &mut Vec<u8>, value: u8) {
    let mut buf = [0u8; 4];
    out.extend_from_slice((value as char).encode_utf8(&mut buf).as_bytes());
}

/// 按 xterm 的 SGR（1006）或传统 `ESC [ M` 格式写一次鼠标上报。
fn push_mouse_report(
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
fn cell_at(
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
fn cell_in(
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

/// 整行都是默认样式空格时视为空行，不显示时间戳。
fn row_has_content(cells: &Row<Cell>, columns: usize) -> bool {
    for column in 0..columns {
        let cell = &cells[Column(column)];
        if cell.c != ' ' || cell.bg != Color::Named(NamedColor::Background) {
            return true;
        }
    }
    false
}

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

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FontStyle {
    Regular = 0,
    Bold = 1,
    Italic = 2,
    BoldItalic = 3,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct GlyphKey {
    text: String,
    style: FontStyle,
}

struct Metrics {
    cell_width: f32,
    row_height: f32,
    /// 所有字形共用的基线位置（行顶到基线）。
    baseline: f32,
    fonts: [FontId; 4],
    stamp_font: FontId,
    stamp_width: f32,
}

impl Metrics {
    fn font(&self, style: FontStyle) -> FontId {
        self.fonts[style as usize].clone()
    }
}

struct Renderer {
    metrics: Option<Metrics>,
    glyphs: HashMap<GlyphKey, Arc<egui::Galley>>,
}

/// 单个字形在 galley 内的基线位置；缺省按行高处理。
fn glyph_baseline(galley: &egui::Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map(|glyph| glyph.pos.y)
        .unwrap_or(0.0)
}

impl Renderer {
    fn new() -> Self {
        Self {
            metrics: None,
            glyphs: HashMap::new(),
        }
    }

    fn ensure_metrics(&mut self, ctx: &egui::Context, font_size: f32) {
        if self.metrics.is_some() {
            return;
        }
        let families = ctx.fonts(|fonts| fonts.families());
        let pick = |name: &str| -> Option<FontFamily> {
            let family = FontFamily::Name(name.into());
            if families.contains(&family) {
                Some(family)
            } else {
                None
            }
        };
        let regular = pick("term").unwrap_or(FontFamily::Monospace);
        let bold = pick("term_bold").unwrap_or_else(|| regular.clone());
        let italic = pick("term_italic").unwrap_or_else(|| regular.clone());
        let bold_italic = pick("term_bold_italic").unwrap_or_else(|| bold.clone());

        let regular_id = FontId::new(font_size, regular.clone());
        let cell_width = ctx
            .fonts(|fonts| fonts.glyph_width(&regular_id, 'M'))
            .max(1.0);
        let mut row_height = ctx
            .fonts(|fonts| fonts.row_height(&regular_id))
            .max(1.0);
        let mut baseline = 0.0_f32;
        for text in ["M", "中"] {
            let probe = ctx.fonts(|fonts| -> Option<(f32, f32)> {
                let galley = fonts.layout_no_wrap(
                    text.to_owned(),
                    regular_id.clone(),
                    Color32::PLACEHOLDER,
                );
                let glyph = galley.rows.first()?.glyphs.first()?;
                Some((glyph.pos.y, glyph.font_impl_height))
            });
            if let Some((pos_y, impl_height)) = probe {
                baseline = baseline.max(pos_y);
                row_height = row_height.max(impl_height);
            }
        }
        if baseline <= 0.0 {
            baseline = row_height;
        }
        let stamp_font = FontId::new((font_size - 2.0).max(7.0), regular.clone());
        let stamp_width = ctx
            .fonts(|fonts| {
                fonts
                    .layout_no_wrap(
                        "[00:00:00.000]".to_owned(),
                        stamp_font.clone(),
                        Color32::PLACEHOLDER,
                    )
                    .size()
                    .x
            })
            .max(1.0);

        self.metrics = Some(Metrics {
            cell_width,
            row_height,
            baseline,
            fonts: [
                regular_id,
                FontId::new(font_size, bold),
                FontId::new(font_size, italic),
                FontId::new(font_size, bold_italic),
            ],
            stamp_font,
            stamp_width,
        });
        self.glyphs.clear();
    }

    fn glyph(&mut self, ui: &egui::Ui, text: &str, style: FontStyle) -> Arc<egui::Galley> {
        let key = GlyphKey {
            text: text.to_owned(),
            style,
        };
        if let Some(galley) = self.glyphs.get(&key) {
            return galley.clone();
        }
        let font = self
            .metrics
            .as_ref()
            .expect("字体度量未初始化")
            .font(style);
        let galley = ui.fonts(|fonts| {
            fonts.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        });
        self.glyphs.insert(key, galley.clone());
        galley
    }

    fn draw(
        &mut self,
        ui: &egui::Ui,
        term: &Term<QueryListener>,
        rect: Rect,
        size: TermSize,
        highlighter: Option<&Highlighter>,
        search: Option<&SearchPattern>,
    ) {
        let (cell_width, row_height, baseline) = {
            let metrics = self.metrics.as_ref().expect("字体度量未初始化");
            (metrics.cell_width, metrics.row_height, metrics.baseline)
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, bg());

        let grid = term.grid();
        let offset = grid.display_offset() as i32;

        for row in 0..size.lines {
            let cells = &grid[Line(row as i32 - offset)];
            let y = rect.top() + row as f32 * row_height;
            let overrides = highlighter.map(|highlighter| {
                row_overrides(cells, size.columns, highlighter)
            });

            // 背景先按同色连续段合并，再画字形
            let mut run: Option<(usize, Color32)> = None;
            for column in 0..size.columns {
                let cell = &cells[Column(column)];
                let background = cell_colors(cell).1;
                match run {
                    Some((_, color)) if color == background => {}
                    Some((start, color)) => {
                        if color != bg() {
                            let x = rect.left() + start as f32 * cell_width;
                            painter.rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(x, y),
                                    Vec2::new((column - start) as f32 * cell_width, row_height),
                                ),
                                0.0,
                                color,
                            );
                        }
                        run = Some((column, background));
                    }
                    None => {
                        run = Some((column, background));
                    }
                }
            }
            if let Some((start, color)) = run {
                if color != bg() {
                    let x = rect.left() + start as f32 * cell_width;
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(x, y),
                            Vec2::new((size.columns - start) as f32 * cell_width, row_height),
                        ),
                        0.0,
                        color,
                    );
                }
            }

            if let Some(pattern) = search {
                let row_rect = Rect::from_min_size(
                    Pos2::new(rect.left(), y),
                    Vec2::new(size.columns as f32 * cell_width, row_height),
                );
                paint_row_matches(&painter, cells, size.columns, row_rect, pattern);
            }

            for column in 0..size.columns {
                let cell = &cells[Column(column)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER)
                    || cell.flags.contains(Flags::HIDDEN)
                {
                    continue;
                }
                let (base_foreground, _) = cell_colors(cell);
                let highlighted = overrides
                    .as_ref()
                    .and_then(|overrides| overrides[column]);
                let foreground = highlighted
                    .map(|span| span.color)
                    .unwrap_or(base_foreground);
                let wide = cell.flags.contains(Flags::WIDE_CHAR);
                let width = if wide { cell_width * 2.0 } else { cell_width };
                let x = rect.left() + column as f32 * cell_width;

                let mut text = String::new();
                text.push(cell.c);
                if let Some(extra) = cell.zerowidth() {
                    text.extend(extra);
                }
                if text != " " && !text.is_empty() {
                    let style = match highlighted {
                        Some(span) if span.bold => FontStyle::Bold,
                        _ => font_style(cell),
                    };
                    let galley = self.glyph(ui, &text, style);
                    let glyph_y = y + baseline - glyph_baseline(&galley);
                    if wide {
                        let clip = Rect::from_min_size(
                            Pos2::new(x, y),
                            Vec2::new(width, row_height),
                        );
                        painter
                            .with_clip_rect(clip)
                            .galley(Pos2::new(x, glyph_y), galley, foreground);
                    } else {
                        painter.galley(Pos2::new(x, glyph_y), galley, foreground);
                    }
                }

                if cell.flags.intersects(Flags::ALL_UNDERLINES) {
                    let line_y = y + row_height - 2.0;
                    painter.line_segment(
                        [
                            Pos2::new(x, line_y),
                            Pos2::new(x + width, line_y),
                        ],
                        Stroke::new(1.0_f32, foreground),
                    );
                }
                if cell.flags.contains(Flags::STRIKEOUT) {
                    let line_y = y + row_height * 0.5;
                    painter.line_segment(
                        [
                            Pos2::new(x, line_y),
                            Pos2::new(x + width, line_y),
                        ],
                        Stroke::new(1.0_f32, foreground),
                    );
                }
            }
        }

        if let Some(range) = term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(term))
        {
            for row in 0..size.lines {
                let y = rect.top() + row as f32 * row_height;
                for column in 0..size.columns {
                    let point = Point::new(Line(row as i32 - offset), Column(column));
                    if range.start <= point && point <= range.end {
                        let x = rect.left() + column as f32 * cell_width;
                        painter.rect_filled(
                            Rect::from_min_size(
                                Pos2::new(x, y),
                                Vec2::new(cell_width, row_height),
                            ),
                            0.0,
                            selection_bg(),
                        );
                    }
                }
            }
        }

        let content = term.renderable_content();
        let cursor = content.cursor;
        let cursor_row = cursor.point.line.0 + offset;
        if cursor_row >= 0 && (cursor_row as usize) < size.lines {
            let x = rect.left() + cursor.point.column.0 as f32 * cell_width;
            let y = rect.top() + cursor_row as f32 * row_height;
            let cursor_rect =
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_width, row_height));
            match cursor.shape {
                CursorShape::Hidden => {}
                CursorShape::Block => {
                    painter.rect_filled(
                        cursor_rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(0xdc, 0xdf, 0xe4, 96),
                    );
                }
                CursorShape::HollowBlock => {
                    painter.rect_stroke(
                        cursor_rect,
                        0.0,
                        Stroke::new(1.0_f32, cursor_color()),
                        StrokeKind::Inside,
                    );
                }
                CursorShape::Underline => {
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x, y + row_height - 2.0),
                            Pos2::new(x + cell_width, y + row_height),
                        ),
                        0.0,
                        cursor_color(),
                    );
                }
                CursorShape::Beam => {
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x, y),
                            Pos2::new(x + 1.5, y + row_height),
                        ),
                        0.0,
                        cursor_color(),
                    );
                }
            }
        }
    }

}

/// 历史视图中的一行：逻辑行序号、绘制原点、覆盖范围和排好的文本。
struct HistoryRow {
    seq: u64,
    origin: Pos2,
    rect: Rect,
    galley: Arc<egui::Galley>,
}

fn layout_history(
    ui: &egui::Ui,
    rect: Rect,
    history: &HistoryBuffer,
    view: u64,
    galleys: &mut HashMap<u64, Arc<egui::Galley>>,
    metrics: &Metrics,
    highlighter: Option<&Highlighter>,
) -> Vec<HistoryRow> {
    let width = rect.width().max(1.0);
    let mut rows = Vec::new();
    let mut y = rect.bottom();
    let first = history.first_seq();
    let mut seq = view;
    while y > rect.top() && seq >= first {
        let Some(line) = history.get(seq) else {
            break;
        };
        let galley = if let Some(galley) = galleys.get(&seq) {
            galley.clone()
        } else {
            let galley =
                layout_history_line(ui, line, metrics, width, highlighter);
            galleys.insert(seq, galley.clone());
            galley
        };
        y -= galley.size().y;
        let origin = Pos2::new(rect.left(), y);
        rows.push(HistoryRow {
            seq,
            origin,
            rect: Rect::from_min_size(origin, galley.size()),
            galley,
        });
        if seq == first {
            break;
        }
        seq -= 1;
    }
    rows
}

fn draw_history(
    ui: &egui::Ui,
    rect: Rect,
    rows: &[HistoryRow],
    history: &HistoryBuffer,
    selection: Option<&HistorySelection>,
    matches: &[SearchMatch],
    current_match: Option<usize>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, bg());

    for row in rows {
        let Some(line) = history.get(row.seq) else {
            continue;
        };
        let begin = matches.partition_point(|item| item.seq < row.seq);
        for (offset, item) in matches[begin..].iter().enumerate() {
            if item.seq != row.seq {
                break;
            }
            let color = if Some(begin + offset) == current_match {
                current_match_bg()
            } else {
                match_bg()
            };
            paint_byte_range(&painter, row, line.text(), item.start, item.end, color);
        }
    }

    for row in rows {
        painter.galley(row.origin, row.galley.clone(), fg());
    }

    if let Some(selection) = selection {
        for row in rows {
            let Some(line) = history.get(row.seq) else {
                continue;
            };
            if let Some((start, end)) = selection.line_range(history, row.seq) {
                paint_byte_range(
                    &painter,
                    row,
                    line.text(),
                    start,
                    end,
                    selection_bg(),
                );
            }
        }
    }
}

fn paint_byte_range(
    painter: &egui::Painter,
    row: &HistoryRow,
    text: &str,
    start: usize,
    end: usize,
    color: Color32,
) {
    if start >= end {
        return;
    }
    let start_char = byte_to_char(text, start);
    let end_char = byte_to_char(text, end);
    paint_char_range(painter, &row.galley, row.origin, start_char, end_char, color);
}

fn paint_char_range(
    painter: &egui::Painter,
    galley: &egui::Galley,
    origin: Pos2,
    start: usize,
    end: usize,
    color: Color32,
) {
    let total: usize = galley.rows.iter().map(|row| row.glyphs.len()).sum();
    let start = start.min(total);
    let end = end.min(total);
    if start >= end {
        return;
    }

    let mut base = 0;
    for placed in &galley.rows {
        let row = &**placed;
        let row_start = base;
        let row_end = base + row.glyphs.len();
        base = row_end;
        let from = start.max(row_start);
        let to = end.min(row_end);
        if from >= to {
            continue;
        }
        let first = &row.glyphs[from - row_start];
        let last = &row.glyphs[to - row_start - 1];
        let x0 = origin.x + placed.pos.x + first.pos.x;
        let x1 = origin.x + placed.pos.x + last.pos.x + last.advance_width;
        let y0 = origin.y + placed.pos.y;
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(x0, y0),
                Pos2::new(x1, y0 + row.size.y),
            ),
            0.0,
            color,
        );
    }
}

fn byte_to_char(text: &str, byte: usize) -> usize {
    text.get(..byte.min(text.len()))
        .map(|prefix| prefix.chars().count())
        .unwrap_or(0)
}

fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

fn layout_history_line(
    ui: &egui::Ui,
    line: LineView<'_>,
    metrics: &Metrics,
    width: f32,
    highlighter: Option<&Highlighter>,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    if line.text().is_empty() {
        job.append(" ", 0.0, base_format(metrics));
        return ui.fonts(|fonts| fonts.layout_job(job));
    }

    let highlights = highlighter
        .map(|highlighter| highlighter.spans(line.text()))
        .unwrap_or_default();
    if highlights.is_empty() {
        append_ansi_sections(&mut job, line, metrics);
        return ui.fonts(|fonts| fonts.layout_job(job));
    }

    let length = line.text().len();
    let mut boundaries = vec![0, length];
    for span in line.spans.iter() {
        boundaries.push(span.start.min(length));
        boundaries.push(span.end.min(length));
    }
    for span in &highlights {
        boundaries.push(span.start.min(length));
        boundaries.push(span.end.min(length));
    }
    boundaries.retain(|position| {
        *position <= length && line.text().is_char_boundary(*position)
    });
    boundaries.sort_unstable();
    boundaries.dedup();

    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end {
            continue;
        }
        let style = line
            .spans
            .iter()
            .find(|span| span.start <= start && start < span.end)
            .map(|span| span.style)
            .unwrap_or_default();
        let highlight = highlights
            .iter()
            .find(|span| span.start <= start && start < span.end)
            .copied();
        job.append(
            &line.text()[start..end],
            0.0,
            span_format_highlight(style, highlight, metrics),
        );
    }
    ui.fonts(|fonts| fonts.layout_job(job))
}

fn append_ansi_sections(
    job: &mut LayoutJob,
    line: LineView<'_>,
    metrics: &Metrics,
) {
    let mut position = 0;
    for span in line.spans.iter() {
        if span.start > position && span.start <= line.text().len() {
            job.append(
                &line.text()[position..span.start],
                0.0,
                base_format(metrics),
            );
        }
        if span.end > span.start && span.end <= line.text().len() {
            job.append(
                &line.text()[span.start..span.end],
                0.0,
                span_format(span.style, metrics),
            );
        }
        position = position.max(span.end);
    }
    if position < line.text().len() {
        job.append(&line.text()[position..], 0.0, base_format(metrics));
    }
}

fn span_format_highlight(
    style: Style,
    highlight: Option<Span>,
    metrics: &Metrics,
) -> TextFormat {
    let mut format = span_format(style, metrics);
    if let Some(highlight) = highlight {
        format.color = highlight.color;
        if highlight.bold {
            format.font_id = metrics.font(if style.italic {
                FontStyle::BoldItalic
            } else {
                FontStyle::Bold
            });
        }
    }
    format
}

fn base_format(metrics: &Metrics) -> TextFormat {
    TextFormat {
        font_id: metrics.font(FontStyle::Regular),
        color: fg(),
        ..Default::default()
    }
}

fn span_format(style: Style, metrics: &Metrics) -> TextFormat {
    let (foreground, background) = style.resolved();
    let font = match (style.bold, style.italic) {
        (true, true) => FontStyle::BoldItalic,
        (true, false) => FontStyle::Bold,
        (false, true) => FontStyle::Italic,
        (false, false) => FontStyle::Regular,
    };
    TextFormat {
        font_id: metrics.font(font),
        color: foreground,
        background: if background == bg() {
            Color32::TRANSPARENT
        } else {
            background
        },
        underline: if style.underline {
            Stroke::new(1.0_f32, foreground)
        } else {
            Stroke::NONE
        },
        strikethrough: if style.strike {
            Stroke::new(1.0_f32, foreground)
        } else {
            Stroke::NONE
        },
        ..Default::default()
    }
}

/// 终端右键行为。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RightClick {
    Menu,
    Copy,
    Paste,
}

impl RightClick {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "copy" => Self::Copy,
            "paste" => Self::Paste,
            _ => Self::Menu,
        }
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
    /// (行, 列, 单元格宽, 单元格高)，窗口尺寸查询用
    viewport: Rc<StdCell<(u16, u16, u16, u16)>>,
}

impl EventListener for QueryListener {
    fn send_event(&self, event: TermEvent) {
        match event {
            TermEvent::PtyWrite(text) => {
                self.replies.borrow_mut().extend_from_slice(text.as_bytes());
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
    viewport: Rc<StdCell<(u16, u16, u16, u16)>>,
    size: TermSize,
    scroll_acc: f32,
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
        let viewport = Rc::new(StdCell::new((24, 80, 8, 16)));
        let listener = QueryListener {
            replies: replies.clone(),
            viewport: viewport.clone(),
        };
        Self {
            term: Term::new(config, &size, listener),
            processor: Processor::new(),
            replies,
            viewport,
            size,
            scroll_acc: 0.0,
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

    /// 上翻、搜索前把屏幕窗口里的待定行提交进历史。
    pub fn flush_history(&mut self) {
        self.recorder.flush();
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
        self.feed(ctx, b"\x1b[2J\x1b[H");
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
                0.0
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
                } else {
                    self.scroll_history(rows);
                    ui.ctx().request_repaint();
                }
            }
        }

        let mut input = self.collect_input(ui, &response, view.capture_keys);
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
            self.report_ime_caret(ui, content, cell_width, row_height);
        }
        input
    }

    /// 把输入法的候选框定位到终端光标所在单元格。
    fn report_ime_caret(
        &self,
        ui: &egui::Ui,
        content: Rect,
        cell_width: f32,
        row_height: f32,
    ) {
        let grid = self.term.grid();
        let row = (grid.cursor.point.line.0 + grid.display_offset() as i32)
            .clamp(0, self.size.lines.saturating_sub(1) as i32);
        let column = grid
            .cursor
            .point
            .column
            .0
            .min(self.size.columns.saturating_sub(1));
        let caret = Rect::from_min_size(
            Pos2::new(
                content.left() + column as f32 * cell_width,
                content.top() + row as f32 * row_height,
            ),
            Vec2::new(cell_width, row_height),
        );
        let to_global = ui
            .ctx()
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default();
        ui.ctx().output_mut(|output| {
            output.ime = Some(egui::output::IMEOutput {
                rect: to_global * caret,
                cursor_rect: to_global * caret,
            });
        });
    }

    /// 重新排当前历史视图，鼠标选中和绘制共用这一份行布局。
    fn layout_view(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        highlighter: Option<&Highlighter>,
    ) {
        self.history_rows.clear();
        let Some(view) = self.history_view else {
            return;
        };
        if self.recorder.history().is_empty() {
            self.history_view = None;
            return;
        }
        let first = self.recorder.history().first_seq();
        let view = view.max(first);
        self.history_view = Some(view);
        self.prepare_history_cache(rect.width());
        let metrics = self.renderer.metrics.as_ref().unwrap();
        self.history_rows = layout_history(
            ui,
            rect,
            self.recorder.history(),
            view,
            &mut self.history_galleys,
            metrics,
            highlighter,
        );
    }

    /// 在终端左侧画时间戳，时间戳不属于终端内容。
    fn draw_gutter(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        content: Rect,
        row_height: f32,
        history_view: bool,
    ) {
        let gutter = Rect::from_min_max(
            rect.min,
            Pos2::new(content.left(), rect.bottom()),
        );
        if gutter.width() <= 0.0 {
            return;
        }
        let painter = ui.painter_at(gutter);
        painter.rect_filled(gutter, 0.0, bg());
        let metrics = self.renderer.metrics.as_ref().unwrap();
        let font = metrics.stamp_font.clone();
        let x = gutter.right() - 6.0;

        if history_view {
            for row in &self.history_rows {
                let Some(line) = self.recorder.history().get(row.seq) else {
                    continue;
                };
                let text = stamp::text(line.epoch_ms);
                if text.is_empty() {
                    continue;
                }
                painter.text(
                    Pos2::new(x, row.origin.y + row_height * 0.5),
                    Align2::RIGHT_CENTER,
                    text,
                    font.clone(),
                    stamp_color(),
                );
            }
            return;
        }

        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            let grid = self.term.grid();
            let offset = grid.display_offset() as i32;
            for (row, epoch) in self.alt_stamps.iter().enumerate() {
                let Some(epoch) = epoch else {
                    continue;
                };
                if row >= self.size.lines {
                    break;
                }
                let cells = &grid[Line(row as i32 - offset)];
                if !row_has_content(cells, self.size.columns) {
                    continue;
                }
                let text = stamp::text(*epoch);
                if text.is_empty() {
                    continue;
                }
                painter.text(
                    Pos2::new(
                        x,
                        content.top() + row as f32 * row_height + row_height * 0.5,
                    ),
                    Align2::RIGHT_CENTER,
                    text,
                    font.clone(),
                    stamp_color(),
                );
            }
            return;
        }
        let cursor_row = self.term.grid().cursor.point.line.0
            + self.term.grid().display_offset() as i32;
        let stamps = stamp::live_stamps(
            self.recorder.history(),
            &self.recorder.pending_above(),
            self.recorder.current_started_ms(),
            cursor_row,
            self.size.lines,
            self.size.columns,
        );
        for (row, epoch) in stamps.iter().enumerate() {
            let Some(epoch) = epoch else {
                continue;
            };
            let text = stamp::text(*epoch);
            if text.is_empty() {
                continue;
            }
            painter.text(
                Pos2::new(x, content.top() + row as f32 * row_height + row_height * 0.5),
                Align2::RIGHT_CENTER,
                text,
                font.clone(),
                stamp_color(),
            );
        }
    }

    fn handle_pointer(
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
        if blocked.contains(pos) {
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
        }
        if forwarding {
            self.history_selection = None;
            self.term.selection = None;
            self.grid_selecting = false;
            self.history_selecting = false;
            return;
        }

        if pressed && self.last_rect.contains(pos) {
            self.history_selection = None;
            self.term.selection = None;
            self.grid_selecting = false;
            self.history_selecting = false;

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

    fn finish_selection(&mut self, ctx: &egui::Context) {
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

    fn copy_active_selection(&self, ctx: &egui::Context) -> bool {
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

    fn handle_right_click(
        &mut self,
        response: &egui::Response,
        view: &View<'_>,
        input: &mut Vec<u8>,
    ) -> MenuAction {
        let mut action = MenuAction::default();
        if response.secondary_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                if self.content_rect.contains(pos) {
                    self.menu_pos = Some(pos);
                    match view.right_click {
                        RightClick::Menu => self.menu_open = true,
                        RightClick::Copy => action.copy = true,
                        RightClick::Paste => self.paste_clipboard(input),
                    }
                }
            }
        }
        if view.right_click == RightClick::Menu {
            self.show_menu(response, input, view, &mut action);
        }
        action
    }

    fn show_menu(
        &mut self,
        response: &egui::Response,
        input: &mut Vec<u8>,
        view: &View<'_>,
        action: &mut MenuAction,
    ) {
        let has_selection = self.has_selection();
        let mut open = self.menu_open;
        let mut paste = false;
        let frame = egui::Frame::popup(&response.ctx.style())
            .fill(bg())
            .stroke(Stroke::new(1.0_f32, fg().gamma_multiply(0.35)))
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(140),
            })
            .inner_margin(egui::Margin::symmetric(14, 6));
        let popup = egui::Popup::from_response(response)
            .kind(egui::PopupKind::Menu)
            .frame(frame)
            .width(172.0)
            .open_bool(&mut open)
            .at_position(self.menu_pos.unwrap_or(response.rect.left_top()));
        popup.show(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if menu_item(ui, "复制", "Shift+Delete", has_selection) {
                action.copy = true;
                ui.close();
            }
            if menu_item(ui, "粘贴", "Shift+Insert", true) {
                paste = true;
                ui.close();
            }
            if menu_item(ui, "全选", "Ctrl+Shift+A", true) {
                action.select_all = true;
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "清屏", view.clear_shortcut, true) {
                action.clear = true;
                ui.close();
            }
            if menu_item(ui, "打开日志文件夹", "", view.log_dir.is_some()) {
                action.open_log = true;
                ui.close();
            }
        });
        self.menu_open = open;
        if paste {
            self.paste_clipboard(input);
        }
    }

    fn has_selection(&self) -> bool {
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

    fn select_all(&mut self) {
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

    fn paste_clipboard(&mut self, input: &mut Vec<u8>) {
        let Some(text) = clipboard_text() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let bracketed = self.term.mode().contains(TermMode::BRACKETED_PASTE);
        input.extend_from_slice(&paste_bytes(&text, bracketed));
    }

    fn grid_point(&self, pos: Pos2, cell_width: f32, row_height: f32) -> Option<(Point, Side)> {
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

    fn history_text_pos(&self, pos: Pos2) -> Option<TextPos> {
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

    fn draw_scrollbar(&mut self, ui: &egui::Ui, rect: Rect, hit: Rect) {
        let history = self.recorder.history();
        let Some(last) = history.last_seq() else {
            return;
        };
        let total = (last.saturating_sub(history.first_seq()) + 1) as f32;
        let viewport = self.size.lines as f32;
        if total <= viewport {
            return;
        }
        let scrollable = total - viewport;
        let offset = match self.history_view {
            Some(view) => last.saturating_sub(view) as f32,
            None => 0.0,
        };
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
                    self.scroll_history((target - current) as i32);
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    /// 能让一屏填满的最早历史锚点；历史不足一屏时返回 None。
    fn min_full_anchor(&self) -> Option<u64> {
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

    fn scroll_history(&mut self, steps: i32) {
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
        if self.history_view.is_none() {
            self.history_selection = None;
        }
    }

    fn prepare_history_cache(&mut self, width: f32) {
        if (self.history_width - width).abs() > 0.5 {
            self.history_width = width;
            self.history_galleys.clear();
        }
        if self.history_galleys.len() > HISTORY_GALLEY_CACHE {
            self.history_galleys.clear();
        }
    }

    fn collect_input(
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
        let mut copy_requested = false;
        let mut select_all_requested = false;
        let mut scroll_steps = 0i32;
        ui.input(|input| {
            for event in &input.events {
                match event {
                    Event::Text(text) => out.extend_from_slice(text.as_bytes()),
                    Event::Paste(text) => {
                        out.extend_from_slice(&paste_bytes(text, bracketed));
                    }
                    Event::Copy => copy_requested = true,
                    Event::Cut => out.push(0x18),
                    Event::Ime(ImeEvent::Commit(text)) => {
                        out.extend_from_slice(text.as_bytes());
                    }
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

    /// 程序开启鼠标上报后，把按键、松开和拖拽移动编码成终端协议字节。
    fn collect_mouse(&mut self, ui: &egui::Ui, response: &egui::Response) -> Vec<u8> {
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

/// 右键菜单里选中的操作，绘制结束后统一执行。
#[derive(Default)]
struct MenuAction {
    copy: bool,
    select_all: bool,
    clear: bool,
    open_log: bool,
}

fn menu_item(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    enabled: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, 26.0), Sense::click());
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 5.0, selection_bg());
    }
    let color = if enabled {
        fg()
    } else {
        fg().gamma_multiply(0.4)
    };
    let painter = ui.painter();
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, FontFamily::Proportional),
        color,
    );
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        shortcut,
        FontId::new(11.0, FontFamily::Proportional),
        color.gamma_multiply(0.75),
    );
    enabled && response.clicked()
}

/// 在资源管理器中打开日志目录
fn open_folder(dir: &Path) {
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

fn clipboard_text() -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    clipboard.get_text().ok()
}

fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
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

fn collect_key(key: Key, modifiers: Modifiers, app_cursor: bool, out: &mut Vec<u8>) {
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

fn ctrl_byte(key: Key) -> Option<u8> {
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

fn font_style(cell: &Cell) -> FontStyle {
    let bold = cell.flags.contains(Flags::BOLD);
    let italic = cell.flags.contains(Flags::ITALIC);
    match (bold, italic) {
        (true, true) => FontStyle::BoldItalic,
        (true, false) => FontStyle::Bold,
        (false, true) => FontStyle::Italic,
        (false, false) => FontStyle::Regular,
    }
}

/// 把一行格子拼成文本，并记录每个字符的字节偏移、列号与列宽。
fn row_text(
    cells: &Row<Cell>,
    columns: usize,
) -> (String, Vec<(usize, usize, usize)>) {
    let mut text = String::new();
    let mut map: Vec<(usize, usize, usize)> = Vec::new();
    for column in 0..columns {
        let cell = &cells[Column(column)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER)
            || cell.flags.contains(Flags::HIDDEN)
        {
            continue;
        }
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let byte = text.len();
        text.push(cell.c);
        map.push((byte, column, width));
        if let Some(extra) = cell.zerowidth() {
            for ch in extra {
                let byte = text.len();
                text.push(*ch);
                map.push((byte, column, width));
            }
        }
    }
    (text, map)
}

/// 在屏幕行上标出搜索命中，绘制在字形下方。
fn paint_row_matches(
    painter: &egui::Painter,
    cells: &Row<Cell>,
    columns: usize,
    row_rect: Rect,
    pattern: &SearchPattern,
) {
    let cell_width = row_rect.width() / columns as f32;
    let (text, map) = row_text(cells, columns);
    let trimmed = text.trim_end_matches(' ').len();
    if trimmed == 0 {
        return;
    }
    for (start, end) in pattern.ranges(&text[..trimmed]) {
        let mut first = usize::MAX;
        let mut last = 0usize;
        for &(byte, column, width) in &map {
            if byte >= start && byte < end {
                first = first.min(column);
                last = last.max(column + width);
            }
        }
        if first >= last {
            continue;
        }
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(row_rect.left() + first as f32 * cell_width, row_rect.top()),
                Vec2::new((last - first) as f32 * cell_width, row_rect.height()),
            ),
            2.0,
            match_bg(),
        );
    }
}

fn row_overrides(
    cells: &Row<Cell>,
    columns: usize,
    highlighter: &Highlighter,
) -> Vec<Option<Span>> {
    let mut out = vec![None; columns];
    let (text, map) = row_text(cells, columns);
    let trimmed = text.trim_end_matches(' ').len();
    if trimmed == 0 {
        return out;
    }
    for span in highlighter.spans(&text[..trimmed]) {
        for &(byte, column, width) in &map {
            if byte >= span.start && byte < span.end {
                for target in out
                    .iter_mut()
                    .take((column + width).min(columns))
                    .skip(column)
                {
                    *target = Some(span);
                }
            }
        }
    }
    out
}

fn cell_colors(cell: &Cell) -> (Color32, Color32) {
    let mut foreground = ansi_color(cell.fg);
    let mut background = ansi_color(cell.bg);
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut foreground, &mut background);
    }
    if cell.flags.contains(Flags::DIM) {
        foreground = foreground.gamma_multiply(0.65);
    }
    (foreground, background)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;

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
}
