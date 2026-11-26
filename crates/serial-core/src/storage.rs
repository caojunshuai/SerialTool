use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

/// 旧版 Tauri 应用的配置目录名（%APPDATA% 下）
pub const LEGACY_APP_DIR: &str = "com.serialtool.desktop";

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub base_dir: PathBuf,
    pub record_dir: PathBuf,
    pub settings_file: PathBuf,
    pub profiles_file: PathBuf,
    pub macros_file: PathBuf,
}

/// 启动目录（双击 exe / 命令行所在目录）；取不到时退回 exe 所在目录
fn startup_dir() -> PathBuf {
    std::env::current_dir()
        .ok()
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(|dir| dir.to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

impl AppPaths {
    /// 数据全部放在启动目录：
    ///   <启动目录>/config/{settings,profiles,macros}.json
    ///   <启动目录>/record/<端口>/<开始时间>.log|.bin
    pub fn resolve() -> Self {
        let paths = Self::with_base(startup_dir());
        paths.migrate_legacy();
        paths
    }

    pub fn with_base(base: PathBuf) -> Self {
        let config_dir = base.join("config");
        let record_dir = base.join("record");
        let _ = fs::create_dir_all(&config_dir);
        let _ = fs::create_dir_all(&record_dir);
        Self {
            base_dir: base,
            record_dir,
            settings_file: config_dir.join("settings.json"),
            profiles_file: config_dir.join("profiles.json"),
            macros_file: config_dir.join("macros.json"),
        }
    }

    /// 首次启动：把旧版 %APPDATA% 里的配置复制过来（只读旧位置）
    pub fn migrate_legacy(&self) {
        let Some(appdata) = std::env::var_os("APPDATA") else {
            return;
        };
        let legacy = PathBuf::from(appdata).join(LEGACY_APP_DIR);
        if legacy.is_dir() {
            self.migrate_from(&legacy);
        }
    }

    pub fn migrate_from(&self, legacy: &Path) {
        let Some(config_dir) = self.settings_file.parent() else {
            return;
        };
        for name in ["settings.json", "profiles.json", "macros.json"] {
            let src = legacy.join(name);
            let dst = config_dir.join(name);
            if src.is_file() && !dst.exists() {
                let _ = fs::copy(&src, &dst);
            }
        }
    }
}

pub fn load_json<T: DeserializeOwned>(path: &Path, default: T) -> T {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(default),
        Err(_) => default,
    }
}

/// 先写临时文件再原子替换，避免掉电/崩溃写坏配置
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut file = File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.flush()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Settings;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "serial-core-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn save_and_load_roundtrip() {
        let base = temp_dir("storage-roundtrip");
        let paths = AppPaths::with_base(base);
        let settings = Settings {
            max_lines: 1234,
            ..Settings::default()
        };
        save_json(&paths.settings_file, &settings).unwrap();

        let raw = fs::read_to_string(&paths.settings_file).unwrap();
        assert!(raw.ends_with('\n'));
        assert!(raw.contains("\"maxLines\": 1234"));

        let loaded: Settings = load_json(&paths.settings_file, Settings::default());
        assert_eq!(loaded.max_lines, 1234);
    }

    #[test]
    fn load_missing_file_returns_default() {
        let base = temp_dir("storage-missing");
        let paths = AppPaths::with_base(base);
        let loaded: Settings = load_json(&paths.profiles_file, Settings::default());
        assert_eq!(loaded.max_lines, 200_000);
    }

    #[test]
    fn migrate_copies_files_once() {
        let base = temp_dir("storage-migrate");
        let paths = AppPaths::with_base(base);
        let legacy = paths.base_dir.join("legacy");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("settings.json"), "{\"maxLines\": 7}").unwrap();

        paths.migrate_from(&legacy);
        let text = fs::read_to_string(&paths.settings_file).unwrap();
        assert!(text.contains("7"));

        fs::write(legacy.join("settings.json"), "{\"maxLines\": 9}").unwrap();
        paths.migrate_from(&legacy);
        let text = fs::read_to_string(&paths.settings_file).unwrap();
        assert!(text.contains("7"));
    }
}
