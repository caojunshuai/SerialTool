use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use tauri::{AppHandle, Manager};

pub struct AppPaths {
    /// 会话录制目录：默认是「当前启动目录/record」
    pub record_dir: PathBuf,
    pub settings_file: PathBuf,
    pub profiles_file: PathBuf,
    pub macros_file: PathBuf,
}

impl AppPaths {
    pub fn resolve(app: &AppHandle) -> tauri::Result<Self> {
        let data_dir = app.path().app_data_dir()?;
        let _ = fs::create_dir_all(&data_dir);
        // 启动目录（双击 exe / 命令行所在目录）；取不到时退回 exe 所在目录
        let base = std::env::current_dir()
            .ok()
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|path| path.parent().map(|dir| dir.to_path_buf()))
            })
            .unwrap_or_else(|| data_dir.clone());
        let record_dir = base.join("record");
        let _ = fs::create_dir_all(&record_dir);
        Ok(Self {
            settings_file: data_dir.join("settings.json"),
            profiles_file: data_dir.join("profiles.json"),
            macros_file: data_dir.join("macros.json"),
            record_dir,
        })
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
