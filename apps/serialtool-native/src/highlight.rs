//! 文本高亮规则：按正则给匹配区间指定前景色和粗体。
//!
//! 只在绘制时覆盖颜色，不往终端数据里注入转义序列，复制内容和光标位置不受影响。
//! 规则来自旧版设置；没有自定义规则时使用旧版内置规则。

use eframe::egui::Color32;
use fancy_regex::{Regex, RegexBuilder};
use serial_core::HighlightRule;

const MAX_LINE_CHARS: usize = 2_000;
const MAX_SPANS: usize = 200;

pub struct Rule {
    regex: Regex,
    color: Color32,
    bold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub color: Color32,
    pub bold: bool,
}

pub struct Highlighter {
    rules: Vec<Rule>,
}

/// 设置里实时校验正则；语法错误不算致命，保存后该条规则会被跳过。
pub fn is_valid_pattern(pattern: &str) -> bool {
    Regex::new(pattern).is_ok()
}

impl Highlighter {
    pub fn new(rules: &[HighlightRule]) -> Self {
        let mut compiled = Vec::new();
        for rule in rules {
            if !rule.enabled || rule.pattern.is_empty() {
                continue;
            }
            let Ok(regex) = RegexBuilder::new(&rule.pattern)
                .case_insensitive(true)
                .build()
            else {
                continue;
            };
            let Some(color) = parse_color(&rule.color) else {
                continue;
            };
            compiled.push(Rule {
                regex,
                color,
                bold: rule.bold,
            });
        }
        Self { rules: compiled }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// 返回互不重叠的匹配区间；规则顺序即优先级。
    pub fn spans(&self, text: &str) -> Vec<Span> {
        if self.rules.is_empty()
            || text.is_empty()
            || text.chars().count() > MAX_LINE_CHARS
        {
            return Vec::new();
        }
        let mut spans: Vec<Span> = Vec::new();
        for rule in &self.rules {
            let mut guard = 0;
            for found in rule.regex.find_iter(text) {
                let Ok(found) = found else {
                    break;
                };
                if found.start() == found.end() {
                    continue;
                }
                if found.start() < found.end()
                    && spans
                        .iter()
                        .any(|span| found.start() < span.end && found.end() > span.start)
                {
                    continue;
                }
                spans.push(Span {
                    start: found.start(),
                    end: found.end(),
                    color: rule.color,
                    bold: rule.bold,
                });
                if spans.len() >= MAX_SPANS {
                    break;
                }
                guard += 1;
                if guard >= MAX_SPANS {
                    break;
                }
            }
            if spans.len() >= MAX_SPANS {
                break;
            }
        }
        spans.sort_by_key(|span| span.start);
        spans
    }
}

fn parse_color(value: &str) -> Option<Color32> {
    let value = value.trim().trim_start_matches('#');
    if value.len() == 3 {
        let mut expanded = String::with_capacity(6);
        for ch in value.chars() {
            expanded.push(ch);
            expanded.push(ch);
        }
        return parse_color(&expanded);
    }
    if value.len() != 6 || !value.is_ascii() {
        return None;
    }
    let red = u8::from_str_radix(&value[0..2], 16).ok()?;
    let green = u8::from_str_radix(&value[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&value[4..6], 16).ok()?;
    Some(Color32::from_rgb(red, green, blue))
}

/// 旧版内置规则；颜色按深色终端挑。
pub fn default_rules() -> Vec<HighlightRule> {
    const RULES: [(&str, &str, &str, bool); 13] = [
        (
            "lv-fatal",
            "致命 / 崩溃",
            r"\b(FATAL|CRITICAL|PANIC|kernel panic|OOM|segfault)\b",
            true,
        ),
        (
            "lv-error",
            "ERROR / 错误",
            r"\b(ERROR|ERR|FAILED|FAIL|错误|失败|异常)\b",
            true,
        ),
        (
            "lv-warn",
            "WARN / 警告",
            r"\b(WARN|WARNING|警告|超时|timeout|timed out)\b",
            true,
        ),
        ("lv-info", "INFO / 信息", r"\b(INFO|NOTICE|信息)\b", false),
        (
            "lv-debug",
            "DEBUG / TRACE",
            r"\b(DEBUG|TRACE|VERBOSE)\b",
            false,
        ),
        ("ok", "OK / 成功", r"\b(OK|SUCCESS|DONE|PASS|成功|完成)\b", false),
        ("date", "日期 MM/DD", r"\b\d{1,2}/\d{1,2}\b", false),
        ("time", "时间戳", r"\b\d{1,2}:\d{2}:\d{2}\b", false),
        ("tag", "日志标签 [TAG]", r"\[[A-Z][A-Z0-9_]{2,}\]", false),
        (
            "ip",
            "IP 地址",
            r"\b(?:\d{1,3}\.){3}\d{1,3}\b",
            false,
        ),
        (
            "mac",
            "MAC 地址",
            r"\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b",
            false,
        ),
        ("hex", "十六进制", r"\b0[xX][0-9a-fA-F]+\b", false),
        (
            "num",
            "数字",
            r"(?<![\w.])-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?",
            false,
        ),
    ];
    const COLORS: [&str; 13] = [
        "#f92672", "#f92672", "#e6db74", "#5c9cd6", "#d59045", "#a6e22e",
        "#ae81ff", "#a6e22e", "#e6db74", "#66d9ef", "#fd971f", "#ae81ff",
        "#ae81ff",
    ];
    RULES
        .iter()
        .zip(COLORS)
        .map(|((id, name, pattern, bold), color)| HighlightRule {
            id: (*id).into(),
            name: (*name).into(),
            pattern: (*pattern).into(),
            color: color.into(),
            bold: *bold,
            enabled: true,
            custom: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rules_match_case_insensitively() {
        let highlighter = Highlighter::new(&default_rules());
        let spans = highlighter.spans("[12.740] error modbus timeout");
        assert!(spans.iter().any(|span| span.bold && span.color == Color32::from_rgb(0xf9, 0x26, 0x72)));
        assert!(spans.iter().any(|span| span.color == Color32::from_rgb(0xe6, 0xdb, 0x74)));
    }

    #[test]
    fn earlier_rule_wins_overlap() {
        let rules = vec![
            HighlightRule {
                id: "error".into(),
                name: "error".into(),
                pattern: "ERROR".into(),
                color: "#ff0000".into(),
                bold: false,
                enabled: true,
                custom: true,
            },
            HighlightRule {
                id: "err".into(),
                name: "err".into(),
                pattern: "ERR".into(),
                color: "#00ff00".into(),
                bold: false,
                enabled: true,
                custom: true,
            },
        ];
        let spans = Highlighter::new(&rules).spans("ERROR");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].color, Color32::from_rgb(0xff, 0, 0));
    }

    #[test]
    fn invalid_pattern_is_skipped() {
        let rules = vec![HighlightRule {
            id: "bad".into(),
            name: "bad".into(),
            pattern: "(".into(),
            color: "#ffffff".into(),
            bold: false,
            enabled: true,
            custom: true,
        }];
        let highlighter = Highlighter::new(&rules);
        assert!(highlighter.is_empty());
        assert!(highlighter.spans("anything").is_empty());
    }

    #[test]
    fn lookbehind_number_rule_works() {
        let highlighter = Highlighter::new(&default_rules());
        let spans = highlighter.spans("temp=25.7C");
        assert!(spans.iter().any(|span| &"temp=25.7C"[span.start..span.end] == "25.7"));
    }

    #[test]
    fn disabled_rule_is_ignored() {
        let rules = vec![HighlightRule {
            id: "off".into(),
            name: "off".into(),
            pattern: "ERROR".into(),
            color: "#ff0000".into(),
            bold: false,
            enabled: false,
            custom: true,
        }];
        assert!(Highlighter::new(&rules).spans("ERROR").is_empty());
    }
}
