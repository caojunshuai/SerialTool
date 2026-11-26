//! 历史选区：位置按逻辑行序号和行内字节偏移记录，可跨行提取文本。

use crate::history::HistoryBuffer;

/// 历史文本中的位置：行序号 + 行内字节偏移。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPos {
    pub seq: u64,
    pub offset: usize,
}

impl TextPos {
    pub fn new(seq: u64, offset: usize) -> Self {
        Self { seq, offset }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistorySelection {
    anchor: TextPos,
    focus: TextPos,
}

impl HistorySelection {
    pub fn new(pos: TextPos) -> Self {
        Self {
            anchor: pos,
            focus: pos,
        }
    }

    pub fn set_focus(&mut self, pos: TextPos) {
        self.focus = pos;
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    pub fn normalized(&self) -> (TextPos, TextPos) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    /// 选区落在指定行上的字节范围。
    pub fn line_range(&self, history: &HistoryBuffer, seq: u64) -> Option<(usize, usize)> {
        let (start, end) = self.normalized();
        if seq < start.seq || seq > end.seq {
            return None;
        }
        let line = history.get(seq)?;
        let len = line.text.len();
        let from = if seq == start.seq {
            start.offset.min(len)
        } else {
            0
        };
        let to = if seq == end.seq {
            end.offset.min(len)
        } else {
            len
        };
        if from < to {
            Some((from, to))
        } else {
            None
        }
    }

    /// 按行提取选中文本，行间用换行分隔，行尾空格不复制。
    pub fn text(&self, history: &HistoryBuffer) -> String {
        if history.is_empty() {
            return String::new();
        }
        let first = history.first_seq();
        let last = history.last_seq().unwrap_or(first);
        let (start, end) = self.normalized();
        let from = start.seq.max(first);
        let to = end.seq.min(last);
        if from > to {
            return String::new();
        }

        let mut out = String::new();
        let mut first_line = true;
        for seq in from..=to {
            let Some(line) = history.get(seq) else {
                continue;
            };
            let len = line.text.len();
            let a = if seq == from {
                start.offset.min(len)
            } else {
                0
            };
            let b = if seq == to {
                end.offset.min(len)
            } else {
                len
            };
            if a > b {
                continue;
            }
            if !first_line {
                out.push('\n');
            }
            first_line = false;
            out.push_str(line.text[a..b].trim_end_matches(' '));
        }
        out
    }

    pub fn word_at(history: &HistoryBuffer, pos: TextPos) -> Option<Self> {
        let line = history.get(pos.seq)?;
        let (start, end) = word_bounds(&line.text, pos.offset)?;
        Some(Self {
            anchor: TextPos::new(pos.seq, start),
            focus: TextPos::new(pos.seq, end),
        })
    }

    pub fn line_at(history: &HistoryBuffer, pos: TextPos) -> Option<Self> {
        let line = history.get(pos.seq)?;
        Some(Self {
            anchor: TextPos::new(pos.seq, 0),
            focus: TextPos::new(pos.seq, line.text.len()),
        })
    }
}

/// 双击选词：空白和常见分隔符为边界，路径、数字、中文连写视为一个词。
fn is_word_char(c: char) -> bool {
    !c.is_whitespace()
        && !",│`|:\"'()[]{}<>，。：；！？、（）【】《》「」".contains(c)
}

fn word_bounds(text: &str, offset: usize) -> Option<(usize, usize)> {
    if text.is_empty() {
        return None;
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut index = 0;
    for (i, (byte, _)) in chars.iter().enumerate() {
        if *byte > offset {
            break;
        }
        index = i;
    }
    let ch = chars[index].1;
    if ch.is_whitespace() {
        return None;
    }
    if !is_word_char(ch) {
        let start = chars[index].0;
        return Some((start, start + ch.len_utf8()));
    }

    let mut start = index;
    while start > 0 && is_word_char(chars[start - 1].1) {
        start -= 1;
    }
    let mut end = index + 1;
    while end < chars.len() && is_word_char(chars[end].1) {
        end += 1;
    }
    let start_byte = chars[start].0;
    let end_byte = if end < chars.len() {
        chars[end].0
    } else {
        text.len()
    };
    Some((start_byte, end_byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryLine;

    fn history(lines: &[&str]) -> HistoryBuffer {
        let mut buffer = HistoryBuffer::new(100);
        for text in lines {
            buffer.push(HistoryLine {
                text: (*text).into(),
                spans: Box::new([]),
                epoch_ms: 0,
                cells_width: 0,
            });
        }
        buffer
    }

    fn selection(anchor: (u64, usize), focus: (u64, usize)) -> HistorySelection {
        let mut selection = HistorySelection::new(TextPos::new(anchor.0, anchor.1));
        selection.set_focus(TextPos::new(focus.0, focus.1));
        selection
    }

    #[test]
    fn extracts_partial_single_line() {
        let history = history(&["hello world"]);
        let text = selection((0, 6), (0, 11)).text(&history);
        assert_eq!(text, "world");
    }

    #[test]
    fn extracts_across_lines() {
        let history = history(&["first line", "second", "third"]);
        let text = selection((0, 6), (2, 2)).text(&history);
        assert_eq!(text, "line\nsecond\nth");
    }

    #[test]
    fn handles_reversed_selection() {
        let history = history(&["abcdef"]);
        let text = selection((0, 4), (0, 1)).text(&history);
        assert_eq!(text, "bcd");
    }

    #[test]
    fn trims_trailing_spaces() {
        let history = history(&["value    "]);
        let text = selection((0, 0), (0, 9)).text(&history);
        assert_eq!(text, "value");
    }

    #[test]
    fn clamps_dropped_lines() {
        let mut history = HistoryBuffer::new(2);
        for text in ["a", "b", "c"] {
            history.push(HistoryLine {
                text: text.into(),
                spans: Box::new([]),
                epoch_ms: 0,
                cells_width: 0,
            });
        }
        let text = selection((0, 0), (2, 1)).text(&history);
        assert_eq!(text, "b\nc");
    }

    #[test]
    fn empty_selection_copies_nothing() {
        let history = history(&["abc"]);
        assert!(selection((0, 1), (0, 1)).is_empty());
        assert_eq!(selection((0, 1), (0, 1)).text(&history), "");
    }

    #[test]
    fn selects_word_with_path() {
        let history = history(&["open path/to/file: done"]);
        let selection = HistorySelection::word_at(&history, TextPos::new(0, 7)).unwrap();
        assert_eq!(selection.text(&history), "path/to/file");
    }

    #[test]
    fn selects_chinese_word() {
        let history = history(&["错误：中文测试完成"]);
        let selection = HistorySelection::word_at(&history, TextPos::new(0, 10)).unwrap();
        assert_eq!(selection.text(&history), "中文测试完成");
    }

    #[test]
    fn double_click_on_space_selects_nothing() {
        let history = history(&["a b"]);
        assert!(HistorySelection::word_at(&history, TextPos::new(0, 1)).is_none());
    }

    #[test]
    fn preserves_blank_lines() {
        let history = history(&["a", "", "b"]);
        let text = selection((0, 0), (2, 1)).text(&history);
        assert_eq!(text, "a\n\nb");
    }

    #[test]
    fn selects_whole_line() {
        let history = history(&["abc", "def"]);
        let selection = HistorySelection::line_at(&history, TextPos::new(1, 2)).unwrap();
        assert_eq!(selection.text(&history), "def");
    }

    #[test]
    fn line_range_matches_selection() {
        let history = history(&["abcdef"]);
        let selection = selection((0, 1), (0, 4));
        assert_eq!(selection.line_range(&history, 0), Some((1, 4)));
        assert_eq!(selection.line_range(&history, 1), None);
    }
}
