//! 快捷键字符串解析与事件匹配。
//!
//! 配置文件里存 `Ctrl+F`、`Alt+S` 这类文本；这里负责和 egui 键盘事件对照。

use eframe::egui::{Event, Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shortcut {
    pub key: Key,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Shortcut {
    pub fn parse(text: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key = None;
        for part in text.split('+') {
            let token = part.trim();
            if token.is_empty() {
                return None;
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                _ => {
                    let parsed = Key::from_name(token)?;
                    if key.replace(parsed).is_some() {
                        return None;
                    }
                }
            }
        }
        let key = key?;
        if !ctrl && !alt && !shift {
            return None;
        }
        Some(Self {
            key,
            ctrl,
            alt,
            shift,
        })
    }

    /// 录入快捷键：至少带 Ctrl 或 Alt，单独字符或 Esc 不算。
    pub fn from_event(key: Key, modifiers: Modifiers) -> Option<Self> {
        if !modifiers.ctrl && !modifiers.alt {
            return None;
        }
        if matches!(key, Key::Escape | Key::Tab) {
            return None;
        }
        Some(Self {
            key,
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
        })
    }

    pub fn matches_event(&self, event: &Event) -> bool {
        let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
        else {
            return false;
        };
        *key == self.key
            && modifiers.ctrl == self.ctrl
            && modifiers.alt == self.alt
            && modifiers.shift == self.shift
    }

    pub fn label(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        out.push_str(self.key.name());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_shortcuts() {
        let search = Shortcut::parse("Ctrl+F").unwrap();
        assert_eq!(search.key, Key::F);
        assert!(search.ctrl && !search.alt && !search.shift);

        let send = Shortcut::parse("Alt+S").unwrap();
        assert_eq!(send.key, Key::S);
        assert!(send.alt);
    }

    #[test]
    fn rejects_modifier_only_and_bare_keys() {
        assert!(Shortcut::parse("Ctrl").is_none());
        assert!(Shortcut::parse("F").is_none());
        assert!(Shortcut::parse("Ctrl+F+Shift+G").is_none());
    }

    #[test]
    fn label_roundtrips() {
        let shortcut = Shortcut::parse("Ctrl+Shift+F5").unwrap();
        assert_eq!(shortcut.label(), "Ctrl+Shift+F5");
        assert_eq!(Shortcut::parse(&shortcut.label()).unwrap(), shortcut);
    }
}
