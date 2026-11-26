//! 历史文本搜索：纯文本或正则匹配，大小写可切换，结果按从旧到新排列。

use std::time::{Duration, Instant};

use fancy_regex::{Regex, RegexBuilder};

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
    pub use_regex: bool,
    pub matches: Vec<SearchMatch>,
    current: Option<usize>,
    pub truncated: bool,
    changed_at: Instant,
    dirty: bool,
    /// 上次扫描时历史里最新一行的序号，用于发现新日志
    scanned: Option<u64>,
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
            use_regex: false,
            matches: Vec::new(),
            current: None,
            truncated: false,
            changed_at: Instant::now(),
            dirty: false,
            scanned: None,
        }
    }

    pub fn reset(&mut self) {
        self.query.clear();
        self.matches.clear();
        self.current = None;
        self.truncated = false;
        self.dirty = false;
        self.scanned = None;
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

    /// 新日志触发的重算也按同一个防抖间隔节流。
    pub fn growth_ready(&self) -> bool {
        self.changed_at.elapsed() >= DEBOUNCE
    }

    pub fn refresh(&mut self, history: &HistoryBuffer, near: u64) {
        self.recompute(history);
        self.current = self.nearest(near);
    }

    /// 新日志到达后重算结果，保持当前命中位置不动。
    pub fn refresh_keep(&mut self, history: &HistoryBuffer) {
        self.recompute(history);
        self.current = self
            .current
            .filter(|index| *index < self.matches.len());
    }

    fn recompute(&mut self, history: &HistoryBuffer) {
        let (matches, truncated) = find_matches(
            history,
            &self.query,
            self.case_sensitive,
            self.use_regex,
        );
        self.matches = matches;
        self.truncated = truncated;
        self.scanned = history.last_seq();
        self.changed_at = Instant::now();
        self.dirty = false;
    }

    /// 历史里是否出现了上次扫描之后的新行（或已被清空）。
    pub fn out_of_date(&self, history: &HistoryBuffer) -> bool {
        self.scanned != history.last_seq()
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

/// 编译好的搜索条件，可重复用于多行文本。
pub enum SearchPattern {
    Plain { query: Vec<char>, case_sensitive: bool },
    Regex(Regex),
}

impl SearchPattern {
    pub fn new(query: &str, case_sensitive: bool, use_regex: bool) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        if use_regex {
            let regex = RegexBuilder::new(query)
                .case_insensitive(!case_sensitive)
                .build()
                .ok()?;
            Some(Self::Regex(regex))
        } else {
            Some(Self::Plain {
                query: query.chars().collect(),
                case_sensitive,
            })
        }
    }

    /// 返回文本内的字节范围，互不重叠。
    pub fn ranges(&self, text: &str) -> Vec<(usize, usize)> {
        match self {
            Self::Plain {
                query,
                case_sensitive,
            } => line_ranges(text, query, *case_sensitive),
            Self::Regex(regex) => {
                let mut out = Vec::new();
                for found in regex.find_iter(text) {
                    let Ok(found) = found else {
                        continue;
                    };
                    if found.start() >= found.end() {
                        continue;
                    }
                    out.push((found.start(), found.end()));
                }
                out
            }
        }
    }
}

/// 扫描完整历史，返回从旧到新的匹配，超过上限时截断。
pub fn find_matches(
    history: &HistoryBuffer,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> (Vec<SearchMatch>, bool) {
    let mut matches = Vec::new();
    if history.is_empty() {
        return (matches, false);
    }
    let Some(pattern) = SearchPattern::new(query, case_sensitive, use_regex) else {
        return (matches, false);
    };
    let first = history.first_seq();
    let last = history.last_seq().unwrap_or(first);
    for seq in first..=last {
        let Some(line) = history.get(seq) else {
            continue;
        };
        for (start, end) in pattern.ranges(&line.text) {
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
        let (matches, truncated) = find_matches(&history, "error", false, false);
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
        let (matches, _) = find_matches(&history, "error", true, false);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].start, 6);
    }

    #[test]
    fn matches_chinese_text() {
        let history = history(&["中文错误中文"]);
        let (matches, _) = find_matches(&history, "中文", false, false);
        assert_eq!(matches.len(), 2);
        assert_eq!((matches[0].start, matches[0].end), (0, 6));
        assert_eq!((matches[1].start, matches[1].end), (12, 18));
    }

    #[test]
    fn matches_are_not_overlapping() {
        let history = history(&["aaa"]);
        let (matches, _) = find_matches(&history, "aa", false, false);
        assert_eq!(matches.len(), 1);
        assert_eq!((matches[0].start, matches[0].end), (0, 2));
    }

    #[test]
    fn reports_multibyte_offsets() {
        let history = history(&["错误abc错误"]);
        let (matches, _) = find_matches(&history, "abc", false, false);
        assert_eq!(matches.len(), 1);
        assert_eq!((matches[0].start, matches[0].end), (6, 9));
    }

    #[test]
    fn empty_query_matches_nothing() {
        let history = history(&["abc"]);
        let (matches, truncated) = find_matches(&history, "", false, false);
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
        let (matches, truncated) = find_matches(&buffer, "x", false, false);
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

    #[test]
    fn matches_regular_expression() {
        let history = history(&["error 404", "error 500", "warning"]);
        let (matches, _) =
            find_matches(&history, r"error \d{3}", false, true);
        assert_eq!(matches.len(), 2);
        assert_eq!((matches[0].start, matches[0].end), (0, 9));
        assert_eq!((matches[1].seq, matches[1].start), (1, 0));
    }

    #[test]
    fn regex_honors_case_setting() {
        let history = history(&["Error", "error"]);
        let (matches, _) = find_matches(&history, "error", true, true);
        assert_eq!(matches.len(), 1);
        let (matches, _) = find_matches(&history, "error", false, true);
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn keeps_current_match_when_history_grows() {
        let mut buffer = history(&["hit", "hit"]);
        let mut search = SearchState::new();
        search.query = "hit".into();
        search.refresh(&buffer, u64::MAX);
        assert_eq!(search.current_index(), Some(1));
        assert!(!search.out_of_date(&buffer));

        buffer.push(HistoryLine {
            text: "hit".into(),
            spans: Box::new([]),
            epoch_ms: 0,
            cells_width: 3,
        });
        assert!(search.out_of_date(&buffer));
        search.refresh_keep(&buffer);
        assert_eq!(search.current_index(), Some(1));
        assert_eq!(search.matches.len(), 3);
        assert!(!search.out_of_date(&buffer));
    }

    #[test]
    fn invalid_regex_matches_nothing() {
        let history = history(&["abc"]);
        let (matches, truncated) = find_matches(&history, "(", false, true);
        assert!(matches.is_empty());
        assert!(!truncated);
    }
}
