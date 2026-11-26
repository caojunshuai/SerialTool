//! 历史文本搜索：纯文本匹配，大小写可切换，结果按从旧到新排列。

use std::time::{Duration, Instant};

use crate::history::HistoryBuffer;

pub const MAX_MATCHES: usize = 10_000;

const DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub seq: u64,
    /// 行内字节范围
    pub start: usize,
    pub end: usize,
}

pub struct SearchState {
    pub query: String,
    pub case_sensitive: bool,
    pub matches: Vec<SearchMatch>,
    current: Option<usize>,
    pub truncated: bool,
    changed_at: Instant,
    dirty: bool,
}

impl Default for SearchState {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            case_sensitive: false,
            matches: Vec::new(),
            current: None,
            truncated: false,
            changed_at: Instant::now(),
            dirty: false,
        }
    }

    pub fn reset(&mut self) {
        self.query.clear();
        self.matches.clear();
        self.current = None;
        self.truncated = false;
        self.dirty = false;
    }

    pub fn mark_changed(&mut self) {
        self.changed_at = Instant::now();
        self.dirty = true;
    }

    pub fn needs_refresh(&self) -> bool {
        self.dirty
    }

    pub fn ready(&self) -> bool {
        !self.dirty || self.changed_at.elapsed() >= DEBOUNCE
    }

    pub fn refresh(&mut self, history: &HistoryBuffer, near: u64) {
        let (matches, truncated) = find_matches(history, &self.query, self.case_sensitive);
        self.matches = matches;
        self.truncated = truncated;
        self.dirty = false;
        self.current = self.nearest(near);
    }

    /// 当前视图附近最近的一处；没有更旧的匹配时取最新一处。
    fn nearest(&self, near: u64) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        let index = self.matches.partition_point(|item| item.seq <= near);
        Some(index.saturating_sub(1))
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current_match(&self) -> Option<&SearchMatch> {
        self.current.and_then(|index| self.matches.get(index))
    }

    pub fn step(&mut self, backwards: bool) -> Option<&SearchMatch> {
        if self.matches.is_empty() {
            self.current = None;
            return None;
        }
        let len = self.matches.len();
        let index = match self.current {
            Some(index) if backwards => (index + len - 1) % len,
            Some(index) => (index + 1) % len,
            None if backwards => len - 1,
            None => 0,
        };
        self.current = Some(index);
        self.matches.get(index)
    }

    pub fn count_text(&self) -> String {
        if self.query.is_empty() {
            return String::new();
        }
        let total = if self.truncated {
            format!("{}+", self.matches.len())
        } else {
            self.matches.len().to_string()
        };
        match self.current {
            Some(index) if !self.matches.is_empty() => {
                format!("{}/{}", index + 1, total)
            }
            _ if self.matches.is_empty() => format!("0/{total}"),
            _ => format!("-/{total}"),
        }
    }
}

/// 扫描完整历史，返回从旧到新的匹配，超过上限时截断。
pub fn find_matches(
    history: &HistoryBuffer,
    query: &str,
    case_sensitive: bool,
) -> (Vec<SearchMatch>, bool) {
    let mut matches = Vec::new();
    if query.is_empty() || history.is_empty() {
        return (matches, false);
    }
    let query: Vec<char> = query.chars().collect();
    let first = history.first_seq();
    let last = history.last_seq().unwrap_or(first);
    for seq in first..=last {
        let Some(line) = history.get(seq) else {
            continue;
        };
        for (start, end) in line_ranges(&line.text, &query, case_sensitive) {
            if matches.len() >= MAX_MATCHES {
                return (matches, true);
            }
            matches.push(SearchMatch { seq, start, end });
        }
    }
    (matches, false)
}

fn line_ranges(text: &str, query: &[char], case_sensitive: bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        if let Some(end) = match_at(text, start, query, case_sensitive) {
            out.push((start, end));
            start = end;
        } else {
            start += text[start..].chars().next().map_or(1, |c| c.len_utf8());
        }
    }
    out
}

fn match_at(text: &str, start: usize, query: &[char], case_sensitive: bool) -> Option<usize> {
    let mut chars = text[start..].chars();
    for expected in query {
        let current = chars.next()?;
        let equal = if case_sensitive {
            current == *expected
        } else {
            chars_equal(current, *expected)
        };
        if !equal {
            return None;
        }
    }
    Some(text.len() - chars.as_str().len())
}

/// 大小写不敏感时只折叠 ASCII，避免改变字节偏移。
fn chars_equal(left: char, right: char) -> bool {
    left == right
        || (left.is_ascii() && right.is_ascii() && left.eq_ignore_ascii_case(&right))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryLine;

    fn history(lines: &[&str]) -> HistoryBuffer {
        let mut buffer = HistoryBuffer::new(1000);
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

    #[test]
    fn matches_ignore_ascii_case() {
        let history = history(&["Error: error ERROR", "nothing"]);
        let (matches, truncated) = find_matches(&history, "error", false);
        assert!(!truncated);
        assert_eq!(matches.len(), 3);
        assert_eq!((matches[0].start, matches[0].end), (0, 5));
        assert_eq!(matches[1].seq, 0);
        assert_eq!((matches[1].start, matches[1].end), (7, 12));
        assert_eq!((matches[2].start, matches[2].end), (13, 18));
    }

    #[test]
    fn matches_case_sensitively() {
        let history = history(&["Error error ERROR"]);
        let (matches, _) = find_matches(&history, "error", true);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].start, 6);
    }

    #[test]
    fn matches_chinese_text() {
        let history = history(&["中文错误中文"]);
        let (matches, _) = find_matches(&history, "中文", false);
        assert_eq!(matches.len(), 2);
        assert_eq!((matches[0].start, matches[0].end), (0, 6));
        assert_eq!((matches[1].start, matches[1].end), (12, 18));
    }

    #[test]
    fn matches_are_not_overlapping() {
        let history = history(&["aaa"]);
        let (matches, _) = find_matches(&history, "aa", false);
        assert_eq!(matches.len(), 1);
        assert_eq!((matches[0].start, matches[0].end), (0, 2));
    }

    #[test]
    fn reports_multibyte_offsets() {
        let history = history(&["错误abc错误"]);
        let (matches, _) = find_matches(&history, "abc", false);
        assert_eq!(matches.len(), 1);
        assert_eq!((matches[0].start, matches[0].end), (6, 9));
    }

    #[test]
    fn empty_query_matches_nothing() {
        let history = history(&["abc"]);
        let (matches, truncated) = find_matches(&history, "", false);
        assert!(matches.is_empty());
        assert!(!truncated);
    }

    #[test]
    fn caps_result_count() {
        let mut buffer = HistoryBuffer::new(MAX_MATCHES + 10);
        for _ in 0..=MAX_MATCHES {
            buffer.push(HistoryLine {
                text: "x".into(),
                spans: Box::new([]),
                epoch_ms: 0,
                cells_width: 1,
            });
        }
        let (matches, truncated) = find_matches(&buffer, "x", false);
        assert!(truncated);
        assert_eq!(matches.len(), MAX_MATCHES);
    }

    #[test]
    fn nearest_starts_at_current_view() {
        let history = history(&["hit", "miss", "hit", "miss", "hit"]);
        let mut search = SearchState::new();
        search.query = "hit".into();
        search.refresh(&history, 2);
        assert_eq!(search.current_match().map(|item| item.seq), Some(2));

        search.refresh(&history, u64::MAX);
        assert_eq!(search.current_match().map(|item| item.seq), Some(4));
    }

    #[test]
    fn steps_wrap_in_both_directions() {
        let history = history(&["hit", "hit", "hit"]);
        let mut search = SearchState::new();
        search.query = "hit".into();
        search.refresh(&history, u64::MAX);
        assert_eq!(search.current_index(), Some(2));

        search.step(false);
        assert_eq!(search.current_index(), Some(0));
        search.step(true);
        assert_eq!(search.current_index(), Some(2));
    }
}
