use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use tauri::{AppHandle, Manager};

pub struct AppPaths {
    /// 会话录制目录：启动目录下的 record/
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
    pub fn resolve(app: &AppHandle) -> tauri::Result<Self> {
        // 全部数据都放在启动目录，不在 %APPDATA% 等位置创建文件：
        //   <启动目录>/config/{settings,profiles,macros}.json
        //   <启动目录>/record/<端口>/<开始时间>.log|.bin
        let base = startup_dir();
        let config_dir = base.join("config");
        let record_dir = base.join("record");
        let _ = fs::create_dir_all(&config_dir);
        let _ = fs::create_dir_all(&record_dir);

        // 首次启动：把旧版 %APPDATA% 里的配置复制过来（只读旧位置，不再往里写）
        if let Ok(legacy) = app.path().app_data_dir() {
            if legacy != config_dir {
                for name in ["settings.json", "profiles.json", "macros.json"] {
                    let src = legacy.join(name);
                    let dst = config_dir.join(name);
                    if src.is_file() && !dst.exists() {
                        let _ = fs::copy(src, dst);
                    }
                }
            }
        }

        Ok(Self {
            settings_file: config_dir.join("settings.json"),
            profiles_file: config_dir.join("profiles.json"),
            macros_file: config_dir.join("macros.json"),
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
