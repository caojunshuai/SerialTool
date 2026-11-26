//! 终端左侧时间戳列。
//!
//! 时间戳不写进终端内容，避免进入复制文本或破坏设备自带的转义序列。
//! 实时屏按历史行的宽度和光标位置映射到屏幕行；历史视图按逻辑行取时间。

use chrono::{Local, TimeZone, Timelike};

use crate::history::HistoryBuffer;

/// `[HH:MM:SS.mmm]`
pub fn text(epoch_ms: i64) -> String {
    match Local.timestamp_millis_opt(epoch_ms).single() {
        Some(value) => format!(
            "[{:02}:{:02}:{:02}.{:03}]",
            value.hour(),
            value.minute(),
            value.second(),
            value.timestamp_subsec_millis()
        ),
        None => String::new(),
    }
}

/// 逻辑行占用的屏幕行数。
fn visual_rows(cells_width: u32, columns: usize) -> usize {
    if columns == 0 {
        return 1;
    }
    ((cells_width as usize).div_ceil(columns)).max(1)
}

fn stamp_block(
    out: &mut [Option<i64>],
    bottom: i32,
    rows: usize,
    epoch_ms: i64,
) {
    if out.is_empty() {
        return;
    }
    let top = bottom - rows as i32 + 1;
    let last = bottom.min(out.len() as i32 - 1);
    for row in top.max(0)..=last {
        out[row as usize] = Some(epoch_ms);
    }
}

/// 计算实时屏每一行的时间戳。
///
/// `cursor_row` 是当前行所在的屏幕行；当前行和之前的历史行都按各自占用的
/// 屏幕行数向上排。alt screen 不在历史里，由调用方直接返回空。
pub fn live_stamps(
    history: &HistoryBuffer,
    current_width: u32,
    current_epoch_ms: i64,
    cursor_row: i32,
    screen_rows: usize,
    columns: usize,
) -> Vec<Option<i64>> {
    let mut out = vec![None; screen_rows];
    if screen_rows == 0 || columns == 0 || cursor_row < 0 {
        return out;
    }
    let mut bottom = cursor_row.min(screen_rows as i32 - 1);
    stamp_block(
        &mut out,
        bottom,
        visual_rows(current_width, columns),
        current_epoch_ms,
    );
    bottom -= visual_rows(current_width, columns) as i32;

    let mut seq = history.last_seq();
    while bottom >= 0 {
        let Some(current) = seq else {
            break;
        };
        let Some(line) = history.get(current) else {
            break;
        };
        let rows = visual_rows(line.cells_width, columns);
        stamp_block(&mut out, bottom, rows, line.epoch_ms);
        bottom -= rows as i32;
        if current == history.first_seq() {
            break;
        }
        seq = Some(current - 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryLine;

    fn history(lines: &[(u32, i64)]) -> HistoryBuffer {
        let mut buffer = HistoryBuffer::new(100);
        for (width, epoch) in lines {
            buffer.push(HistoryLine {
                text: "x".into(),
                spans: Box::new([]),
                epoch_ms: *epoch,
                cells_width: *width,
            });
        }
        buffer
    }

    #[test]
    fn maps_wrapped_lines_from_cursor() {
        let history = history(&[(10, 1), (20, 2), (0, 3)]);
        let stamps = live_stamps(&history, 5, 4, 4, 5, 10);
        assert_eq!(stamps, vec![Some(1), Some(2), Some(2), Some(3), Some(4)]);
    }

    #[test]
    fn current_line_can_wrap() {
        let history = history(&[(10, 1)]);
        let stamps = live_stamps(&history, 12, 9, 2, 3, 10);
        assert_eq!(stamps, vec![Some(1), Some(9), Some(9)]);
    }

    #[test]
    fn short_history_leaves_top_blank() {
        let history = history(&[(3, 1)]);
        let stamps = live_stamps(&history, 0, 2, 4, 5, 10);
        assert_eq!(stamps, vec![None, None, None, Some(1), Some(2)]);
    }

    #[test]
    fn empty_history_stamps_cursor_line() {
        let history = history(&[]);
        let stamps = live_stamps(&history, 0, 7, 2, 4, 10);
        assert_eq!(stamps, vec![None, None, Some(7), None]);
    }

    #[test]
    fn formats_local_time() {
        let text = self::text(0);
        assert_eq!(text.len(), 14);
        assert!(text.starts_with('['));
        assert!(text.ends_with(']'));
        assert_eq!(&text[3..4], ":");
        assert_eq!(&text[6..7], ":");
        assert_eq!(&text[9..10], ".");
    }
}
