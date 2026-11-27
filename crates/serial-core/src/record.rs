use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use chrono::Local;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingInfo {
    pub dir: String,
    pub text_path: Option<String>,
    pub raw_path: Option<String>,
}

pub struct SessionLogger {
    raw: Option<BufWriter<File>>,
    text: Option<BufWriter<File>>,
    /// 文本日志每行是否带时间戳前缀
    timestamps: bool,
    info: RecordingInfo,
}

/// 端口名做目录名与文件名前缀：COM6 -> COM6，demo://live -> demo___live（旧版目录名保持不变）
fn safe_component(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "port".into()
    } else {
        cleaned
    }
}

impl SessionLogger {
    /// 按端口聚合目录（<root>/COM6/），文件名是「端口-开始时间」。
    /// mode: text / raw / both。
    pub fn create(
        root: &Path,
        port: &str,
        mode: &str,
        timestamps: bool,
    ) -> std::io::Result<Self> {
        let port = safe_component(port);
        let dir_path = root.join(&port);
        std::fs::create_dir_all(&dir_path)?;
        let base = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let want_text = mode != "raw";
        let want_raw = mode != "text";
        let mut stem = format!("{port}-{base}");
        let mut suffix = 0u32;
        loop {
            let text_path = dir_path.join(format!("{stem}.log"));
            let raw_path = dir_path.join(format!("{stem}.bin"));
            let clash =
                (want_text && text_path.exists()) || (want_raw && raw_path.exists());
            if clash {
                suffix += 1;
                stem = format!("{port}-{base}-{suffix}");
                continue;
            }
            let mut logger = Self {
                raw: None,
                text: None,
                timestamps,
                info: RecordingInfo {
                    dir: dir_path.to_string_lossy().into_owned(),
                    text_path: None,
                    raw_path: None,
                },
            };
            if want_raw {
                logger.raw = Some(BufWriter::new(File::create(&raw_path)?));
                logger.info.raw_path = Some(raw_path.to_string_lossy().into_owned());
            }
            if want_text {
                logger.text = Some(BufWriter::new(File::create(&text_path)?));
                logger.info.text_path = Some(text_path.to_string_lossy().into_owned());
            }
            return Ok(logger);
        }
    }

    pub fn info(&self) -> RecordingInfo {
        self.info.clone()
    }

    pub fn write_raw(&mut self, bytes: &[u8]) {
        if let Some(raw) = self.raw.as_mut() {
            let _ = raw.write_all(bytes);
        }
    }

    /// 一行一条：`2026-11-24 21:01:25.000 <设备输出>`
    /// 关闭时间戳时只写 `<设备输出>`。
    pub fn write_line(&mut self, ts: &str, text: &str) {
        if let Some(writer) = self.text.as_mut() {
            let _ = if self.timestamps {
                writeln!(writer, "{ts} {text}")
            } else {
                writeln!(writer, "{text}")
            };
        }
    }

    pub fn flush(&mut self) {
        if let Some(raw) = self.raw.as_mut() {
            let _ = raw.flush();
        }
        if let Some(text) = self.text.as_mut() {
            let _ = text.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "serial-core-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn safe_component_cleans_port_names() {
        assert_eq!(safe_component("COM6"), "COM6");
        assert_eq!(safe_component("demo://live"), "demo___live");
        assert_eq!(safe_component("///"), "port");
        assert_eq!(safe_component(r"\\.\COM10"), "__._COM10");
    }

    #[test]
    fn text_log_writes_timestamped_lines() {
        let root = temp_dir("record-text");
        let mut logger = SessionLogger::create(&root, "COM6", "text", true).unwrap();
        logger.write_line("2026-11-25 10:00:00.000", "[1] INFO ok");
        logger.flush();

        let info = logger.info();
        assert!(info.dir.ends_with("COM6"));
        assert!(info.raw_path.is_none());
        let text_path = info.text_path.unwrap();
        let name = Path::new(&text_path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(name.starts_with("COM6-"), "文件名: {name}");
        assert!(name.ends_with(".log"), "文件名: {name}");
        let content = std::fs::read_to_string(&text_path).unwrap();
        assert_eq!(content, "2026-11-25 10:00:00.000 [1] INFO ok\n");
    }

    #[test]
    fn raw_log_writes_bytes_only() {
        let root = temp_dir("record-raw");
        let mut logger = SessionLogger::create(&root, "COM6", "raw", true).unwrap();
        logger.write_raw(&[0x01, 0x03, 0x00, 0x0A]);
        logger.flush();

        let info = logger.info();
        assert!(info.text_path.is_none());
        let content = std::fs::read(info.raw_path.unwrap()).unwrap();
        assert_eq!(content, vec![0x01, 0x03, 0x00, 0x0A]);
    }

    #[test]
    fn both_mode_creates_two_files() {
        let root = temp_dir("record-both");
        let logger = SessionLogger::create(&root, "demo://live", "both", false).unwrap();
        let info = logger.info();
        assert!(info.dir.ends_with("demo___live"));
        let text_path = info.text_path.unwrap();
        assert!(
            Path::new(&text_path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("demo___live-")
        );
        assert!(info.raw_path.is_some());
    }

    #[test]
    fn second_logger_uses_suffix_to_avoid_clash() {
        let root = temp_dir("record-clash");
        let _first = SessionLogger::create(&root, "COM6", "text", true).unwrap();
        let second = SessionLogger::create(&root, "COM6", "text", true).unwrap();
        let first_path = _first.info().text_path.unwrap();
        let second_path = second.info().text_path.unwrap();
        assert_ne!(first_path, second_path);
        assert!(second_path.contains('-'));
    }
}
