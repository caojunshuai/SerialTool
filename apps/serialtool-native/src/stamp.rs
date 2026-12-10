//! 终端左侧时间戳列。
//!
//! 时间戳不写进终端内容，避免进入复制文本或破坏设备自带的转义序列。
//! 实时屏按历史行的宽度和光标位置映射到屏幕行；历史视图按逻辑行取时间。

use chrono::{Local, TimeZone, Timelike};

use crate::history::HistoryBuffer;

/// `[HH:MM:SS]`
pub fn text(epoch_ms: i64) -> String {
    match Local.timestamp_millis_opt(epoch_ms).single() {
        Some(value) => format!(
            "[{:02}:{:02}:{:02}]",
            value.hour(),
            value.minute(),
            value.second()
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

/// 每行取本行或它上方最近一次的时间戳，空行沿用上一行。
pub fn fill_down(stamps: &[Option<i64>]) -> impl Iterator<Item = Option<i64>> + '_ {
    let mut last = None;
    stamps.iter().map(move |epoch| {
        if epoch.is_some() {
            last = *epoch;
        }
        last
    })
}

/// 计算实时屏每一行的时间戳。
///
/// `cursor_row` 是当前行所在的屏幕行；`pending_above` 是光标以上还留在
/// 屏幕窗口里的行，每行占一个屏幕行，自上而下；再往上按历史逻辑行排。
/// `display_offset` 是网格回滚的行数，可见行整体向上移动对应的行数。
/// alt screen 不在历史里，由调用方直接返回空。
pub fn live_stamps(
    history: &HistoryBuffer,
    pending_above: &[i64],
    current_epoch_ms: i64,
    cursor_row: i32,
    screen_rows: usize,
    columns: usize,
    display_offset: usize,
) -> Vec<Option<i64>> {
    let mut out = vec![None; screen_rows];
    if screen_rows == 0 || columns == 0 || cursor_row < 0 {
        return out;
    }
    let offset = display_offset as i32;
    let lowest = -offset;
    let highest = cursor_row.max(screen_rows as i32 - 1 - offset);
    if highest < lowest {
        return out;
    }
    // 按网格行号（回滚后为负）临时存放，最后映射到可见行
    let mut rows = vec![None; (highest - lowest + 1) as usize];
    rows[(cursor_row - lowest) as usize] = Some(current_epoch_ms);

    let mut bottom = cursor_row - 1;
    for epoch in pending_above.iter().rev() {
        if bottom < lowest {
            break;
        }
        rows[(bottom - lowest) as usize] = Some(*epoch);
        bottom -= 1;
    }

    let mut seq = history.last_seq();
    while bottom >= lowest {
        let Some(current) = seq else {
            break;
        };
        let Some(line) = history.get(current) else {
            break;
        };
        let visual = visual_rows(line.cells_width, columns) as i32;
        let mut row = bottom;
        while row >= lowest && row > bottom - visual {
            rows[(row - lowest) as usize] = Some(line.epoch_ms);
            row -= 1;
        }
        bottom -= visual;
        if current == history.first_seq() {
            break;
        }
        seq = Some(current - 1);
    }

    for (screen, slot) in out.iter_mut().enumerate() {
        let row = screen as i32 - offset;
        if row >= lowest && row <= highest {
            *slot = rows[(row - lowest) as usize];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(lines: &[(u32, i64)]) -> HistoryBuffer {
        let mut buffer = HistoryBuffer::new(100);
        for (width, epoch) in lines {
            buffer.push_line("x", Vec::new(), *epoch, *width);
        }
        buffer
    }

    #[test]
    fn maps_wrapped_lines_from_cursor() {
        let history = history(&[(10, 1), (20, 2), (0, 3)]);
        let stamps = live_stamps(&history, &[], 4, 4, 5, 10, 0);
        assert_eq!(stamps, vec![Some(1), Some(2), Some(2), Some(3), Some(4)]);
    }

    #[test]
    fn pending_rows_fill_above_cursor() {
        let history = history(&[(10, 1)]);
        let stamps = live_stamps(&history, &[9], 9, 3, 4, 10, 0);
        assert_eq!(stamps, vec![None, Some(1), Some(9), Some(9)]);
    }

    #[test]
    fn short_history_leaves_top_blank() {
        let history = history(&[(3, 1)]);
        let stamps = live_stamps(&history, &[], 2, 4, 5, 10, 0);
        assert_eq!(stamps, vec![None, None, None, Some(1), Some(2)]);
    }

    #[test]
    fn empty_history_stamps_cursor_line() {
        let history = history(&[]);
        let stamps = live_stamps(&history, &[], 7, 2, 4, 10, 0);
        assert_eq!(stamps, vec![None, None, Some(7), None]);
    }

    #[test]
    fn display_offset_shifts_visible_stamps() {
        let history = history(&[(5, 0), (10, 1), (20, 2), (0, 3)]);
        let stamps = live_stamps(&history, &[], 4, 4, 5, 10, 1);
        assert_eq!(stamps, vec![Some(0), Some(1), Some(2), Some(2), Some(3)]);
    }

    #[test]
    fn blank_rows_inherit_previous_stamp() {
        let stamps: Vec<_> = fill_down(&[Some(1), None, None, Some(2), None]).collect();
        assert_eq!(stamps, vec![Some(1), Some(1), Some(1), Some(2), Some(2)]);
    }

    #[test]
    fn leading_blank_rows_stay_blank() {
        let stamps: Vec<_> = fill_down(&[None, Some(3), None]).collect();
        assert_eq!(stamps, vec![None, Some(3), Some(3)]);
    }

    #[test]
    fn formats_local_time() {
        let text = self::text(0);
        assert_eq!(text.len(), 10);
        assert!(text.starts_with('['));
        assert!(text.ends_with(']'));
        assert_eq!(&text[3..4], ":");
        assert_eq!(&text[6..7], ":");
    }
}
