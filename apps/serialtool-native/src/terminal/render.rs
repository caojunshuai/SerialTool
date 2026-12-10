use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Row;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::CursorShape;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2,
};

use crate::highlight::{Highlighter, Span};
use crate::history::{HistoryBuffer, LineView, Style};
use crate::palette::{ansi_color, bg, cursor_color, fg, gutter_bg};
use crate::search::{SearchMatch, SearchPattern};
use crate::selection::HistorySelection;
use crate::stamp;
use crate::theme;

use super::{QueryListener, TermSize, TerminalView, HISTORY_GALLEY_CACHE};


pub(super) fn stamp_color() -> Color32 {
    if theme::terminal_light() {
        Color32::from_rgb(0x6b, 0x72, 0x80)
    } else {
        Color32::from_rgb(0x8b, 0x9d, 0xb4)
    }
}

pub(super) fn selection_bg() -> Color32 {
    if theme::terminal_light() {
        Color32::from_rgba_unmultiplied(1, 132, 188, 56)
    } else {
        Color32::from_rgba_premultiplied(0x1c, 0x38, 0x55, 0x50)
    }
}

pub(super) fn match_bg() -> Color32 {
    Color32::from_rgb(79, 80, 169)
}

pub(super) fn current_match_bg() -> Color32 {
    Color32::from_rgb(112, 114, 214)
}


#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum FontStyle {
    Regular = 0,
    Bold = 1,
    Italic = 2,
    BoldItalic = 3,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct GlyphKey {
    text: String,
    style: FontStyle,
}


pub(super) struct Metrics {
    pub(super) cell_width: f32,
    pub(super) row_height: f32,
    /// 所有字形共用的基线位置（行顶到基线）。
    pub(super) baseline: f32,
    pub(super) fonts: [FontId; 4],
    pub(super) stamp_font: FontId,
    pub(super) stamp_width: f32,
}


impl Metrics {
    pub(super) fn font(&self, style: FontStyle) -> FontId {
        self.fonts[style as usize].clone()
    }
}


pub(super) struct Renderer {
    pub(super) metrics: Option<Metrics>,
    pub(super) glyphs: HashMap<GlyphKey, Arc<egui::Galley>>,
}

/// 单个字形在 galley 内的基线位置；缺省按行高处理。
pub(super) fn glyph_baseline(galley: &egui::Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map(|glyph| glyph.pos.y)
        .unwrap_or(0.0)
}

impl Renderer {
    pub(super) fn new() -> Self {
        Self {
            metrics: None,
            glyphs: HashMap::new(),
        }
    }

    pub(super) fn ensure_metrics(&mut self, ctx: &egui::Context, font_size: f32) {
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
                        "[00:00:00]".to_owned(),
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

    pub(super) fn glyph(&mut self, ui: &egui::Ui, text: &str, style: FontStyle) -> Arc<egui::Galley> {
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

    pub(super) fn draw(
        &mut self,
        ui: &egui::Ui,
        term: &Term<QueryListener>,
        rect: Rect,
        size: TermSize,
        highlighter: Option<&Highlighter>,
        search: Option<&SearchPattern>,
        draw_cursor: bool,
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

        if draw_cursor {
            let content = term.renderable_content();
            let cursor = content.cursor;
            let cursor_row = cursor.point.line.0 + offset;
            if cursor_row >= 0 && (cursor_row as usize) < size.lines {
                let x = rect.left() + cursor.point.column.0 as f32 * cell_width;
                let y = rect.top() + cursor_row as f32 * row_height;
                let cursor_rect = Rect::from_min_size(
                    Pos2::new(x, y),
                    Vec2::new(cell_width, row_height),
                );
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

}


/// 历史视图中的一行：逻辑行序号、绘制原点、覆盖范围和排好的文本。
pub(super) struct HistoryRow {
    pub(super) seq: u64,
    pub(super) origin: Pos2,
    pub(super) rect: Rect,
    pub(super) galley: Arc<egui::Galley>,
}

/// 历史视图底边与实时网格最后一行对齐，切换时整屏不跳动。
pub(super) fn history_bottom(content: Rect, lines: usize, row_height: f32) -> f32 {
    (content.top() + lines as f32 * row_height).min(content.bottom())
}

pub(super) fn layout_history(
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

pub(super) fn draw_history(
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

pub(super) fn paint_byte_range(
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

pub(super) fn paint_char_range(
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

pub(super) fn byte_to_char(text: &str, byte: usize) -> usize {
    text.get(..byte.min(text.len()))
        .map(|prefix| prefix.chars().count())
        .unwrap_or(0)
}

pub(super) fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

pub(super) fn layout_history_line(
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

pub(super) fn append_ansi_sections(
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

pub(super) fn span_format_highlight(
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

pub(super) fn base_format(metrics: &Metrics) -> TextFormat {
    TextFormat {
        font_id: metrics.font(FontStyle::Regular),
        color: fg(),
        line_height: Some(metrics.row_height),
        ..Default::default()
    }
}

pub(super) fn span_format(style: Style, metrics: &Metrics) -> TextFormat {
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
        line_height: Some(metrics.row_height),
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

impl TerminalView {

    /// 把输入法的候选框定位到终端光标所在单元格。
    pub(super) fn report_ime_caret(
        &mut self,
        ui: &egui::Ui,
        content: Rect,
        cell_width: f32,
        row_height: f32,
        cursor_ready: bool,
        app_caret: Option<(usize, usize)>,
    ) {
        let (row, column) = {
            let grid = self.term.grid();
            let row = (grid.cursor.point.line.0 + grid.display_offset() as i32)
                .clamp(0, self.size.lines.saturating_sub(1) as i32)
                as usize;
            let column = grid
                .cursor
                .point
                .column
                .0
                .min(self.size.columns.saturating_sub(1));
            (row, column)
        };
        if let Some(caret) = app_caret {
            self.ime_anchor = Some(caret);
        } else {
            let following = self
                .ime_follow_until
                .is_some_and(|deadline| Instant::now() < deadline);
            // 隐藏光标停在行尾多半是整行补齐后的落点，不是输入位置，不拿它当锚点。
            let line_end = super::at_line_end(column, self.size.columns);
            if !line_end
                && super::ime_should_follow(cursor_ready, following, self.ime_anchor.is_some())
            {
                self.ime_anchor = Some((row, column));
            }
        }
        let (row, column) = self.ime_anchor.unwrap_or((row, column));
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
        let global = to_global * caret;
        ui.ctx().output_mut(|output| {
            output.ime = Some(egui::output::IMEOutput {
                rect: global,
                cursor_rect: global,
            });
        });
    }

    /// 在输入法锚点处叠加绘制尚未提交的拼音，盖住下面的终端文字。
    pub(super) fn draw_preedit(
        &mut self,
        ui: &egui::Ui,
        content: Rect,
        cell_width: f32,
        row_height: f32,
    ) {
        if self.preedit.is_empty() || self.history_view.is_some() {
            return;
        }
        let (row, column) = self.ime_anchor.unwrap_or_else(|| {
            let grid = self.term.grid();
            let row = (grid.cursor.point.line.0 + grid.display_offset() as i32)
                .clamp(0, self.size.lines.saturating_sub(1) as i32)
                as usize;
            let column = grid
                .cursor
                .point
                .column
                .0
                .min(self.size.columns.saturating_sub(1));
            (row, column)
        });
        let metrics = self.renderer.metrics.as_ref().expect("字体度量未初始化");
        let galley = ui.fonts(|fonts| {
            fonts.layout_no_wrap(
                self.preedit.clone(),
                metrics.font(FontStyle::Regular),
                Color32::PLACEHOLDER,
            )
        });
        let x = content.left() + column as f32 * cell_width;
        let y = content.top() + row as f32 * row_height;
        let width = galley.size().x.max(cell_width);
        let painter = ui.painter_at(content);
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, row_height)),
            0.0,
            bg(),
        );
        let glyph_y = y + metrics.baseline - glyph_baseline(&galley);
        painter.galley(Pos2::new(x, glyph_y), galley, fg());
        let line_y = y + row_height - 2.0;
        painter.line_segment(
            [Pos2::new(x, line_y), Pos2::new(x + width, line_y)],
            Stroke::new(1.0_f32, fg()),
        );
    }

    /// 重新排当前历史视图，鼠标选中和绘制共用这一份行布局。
    pub(super) fn layout_view(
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
        let bottom = history_bottom(rect, self.size.lines, metrics.row_height);
        let rect = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, bottom));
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
    pub(super) fn draw_gutter(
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
        painter.rect_filled(gutter, 0.0, gutter_bg());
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
            for (row, epoch) in stamp::fill_down(&self.alt_stamps).enumerate() {
                if row >= self.size.lines {
                    break;
                }
                let Some(epoch) = epoch else {
                    continue;
                };
                let text = stamp::text(epoch);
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
        let grid = self.term.grid();
        let cursor_row = grid.cursor.point.line.0;
        let display_offset = grid.display_offset();
        let stamps = stamp::live_stamps(
            self.recorder.history(),
            &self.recorder.pending_above(),
            self.recorder.current_started_ms(),
            cursor_row,
            self.size.lines,
            self.size.columns,
            display_offset,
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


}

impl TerminalView {

    pub(super) fn prepare_history_cache(&mut self, width: f32) {
        if (self.history_width - width).abs() > 0.5 {
            self.history_width = width;
            self.history_galleys.clear();
        }
        if self.history_galleys.len() > HISTORY_GALLEY_CACHE {
            self.history_galleys.clear();
        }
    }


}


pub(super) fn font_style(cell: &Cell) -> FontStyle {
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
pub(super) fn row_text(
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
pub(super) fn paint_row_matches(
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

pub(super) fn row_overrides(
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

pub(super) fn cell_colors(cell: &Cell) -> (Color32, Color32) {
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

/// 程序自己画的光标：可见区域里反色的空格单元格（如 Claude 输入行的反色空格）。
pub(super) fn app_drawn_caret<T: EventListener>(
    term: &Term<T>,
    size: TermSize,
) -> Option<(usize, usize)> {
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let mut caret = None;
    for row in 0..size.lines {
        let cells = &grid[Line(row as i32 - offset)];
        for column in 0..size.columns {
            let cell = &cells[Column(column)];
            if cell.flags.contains(Flags::INVERSE) && cell.c == ' ' {
                caret = Some((row, column));
            }
        }
    }
    caret
}
