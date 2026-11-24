//! 会话（串口连接）相关命令。
//!
//! 生命周期：connect 创建会话（live 连接）→ disconnect 关闭串口但保留会话/标签
//! → reconnect 用会话保存的配置重新打开 → close_session 彻底移除。

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::model::{AppState, Profile, SessionRecord};
use crate::serial::{self, LogLine, SessionLogger, TxPayload};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectInfo {
    pub session_id: u64,
    pub port_name: String,
    pub baud_rate: u32,
    pub session_dir: Option<String>,
    pub interactive: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: u64,
    pub profile_name: String,
    pub port_name: String,
    pub baud_rate: u32,
    pub session_dir: Option<String>,
    pub interactive: bool,
    pub connected: bool,
    pub recording: bool,
}

#[tauri::command]
pub async fn connect(
    app: AppHandle,
    state: State<'_, AppState>,
    profile: Profile,
) -> Result<ConnectInfo, String> {
    let mut inner = state.inner.lock().unwrap();
    let session_id = inner.next_session_id;
    inner.next_session_id += 1;
    let conn = serial::open_connection(app, session_id, &profile)?;
    let info = ConnectInfo {
        session_id,
        port_name: conn.port_name.clone(),
        baud_rate: conn.baud_rate,
        session_dir: conn.session_dir.clone(),
        interactive: profile.interactive,
    };
    inner.sessions.insert(
        session_id,
        SessionRecord {
            profile,
            live: Some(conn),
            session_dir: info.session_dir.clone(),
        },
    );
    Ok(info)
}

#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>, session_id: u64) -> Result<(), String> {
    let mut inner = state.inner.lock().unwrap();
    if let Some(record) = inner.sessions.get_mut(&session_id) {
        if let Some(live) = record.live.take() {
            live.stop.store(true, Ordering::SeqCst);
            if let Ok(mut slot) = live.session.lock() {
                if let Some(mut logger) = slot.take() {
                    logger.write_line(&serial::now_ts(), "SYS", "--- 主动断开 ---");
                    logger.flush();
                }
            }
            drop(live.writer);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn reconnect(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<SessionInfo, String> {
    let mut inner = state.inner.lock().unwrap();
    let profile = {
        let record = inner
            .sessions
            .get(&session_id)
            .ok_or_else(|| "会话不存在".to_string())?;
        if record.live.is_some() {
            return Err("会话已连接".into());
        }
        record.profile.clone()
    };

    let conn = serial::open_connection(app, session_id, &profile)?;
    let session_dir = conn.session_dir.clone();

    let record = inner
        .sessions
        .get_mut(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    record.live = Some(conn);
    record.session_dir = session_dir.clone();

    Ok(SessionInfo {
        id: session_id,
        profile_name: profile.name.clone(),
        port_name: profile.port_name.clone(),
        baud_rate: profile.baud_rate,
        session_dir,
        interactive: profile.interactive,
        connected: true,
        recording: false,
    })
}

#[tauri::command]
pub async fn close_session(state: State<'_, AppState>, session_id: u64) -> Result<(), String> {
    let mut inner = state.inner.lock().unwrap();
    if let Some(record) = inner.sessions.remove(&session_id) {
        if let Some(live) = record.live {
            live.stop.store(true, Ordering::SeqCst);
            if let Ok(mut slot) = live.session.lock() {
                if let Some(mut logger) = slot.take() {
                    logger.write_line(&serial::now_ts(), "SYS", "--- 关闭会话 ---");
                    logger.flush();
                }
            }
            drop(live.writer);
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingInfo {
    pub dir: String,
    pub text_path: Option<String>,
    pub raw_path: Option<String>,
}

/// 用户主动开始录制：按端口聚合目录，文件名用当前时间
#[tauri::command]
pub async fn start_recording(
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<RecordingInfo, String> {
    let mut inner = state.inner.lock().unwrap();
    let settings = inner.settings.clone();
    let root = state.paths.sessions_dir.clone();
    let record = inner
        .sessions
        .get_mut(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    let info = {
        let profile = record.profile.clone();
        let live = record.live.as_mut().ok_or_else(|| "会话未连接".to_string())?;
        let mut slot = live
            .session
            .lock()
            .map_err(|_| "日志句柄不可用".to_string())?;
        if let Some(logger) = slot.as_ref() {
            RecordingInfo {
                dir: logger.dir.clone(),
                text_path: logger.text_path.clone(),
                raw_path: logger.raw_path.clone(),
            }
        } else {
            let logger = SessionLogger::create(
                &root,
                &profile.name,
                &profile.port_name,
                profile.baud_rate,
                &settings.log_mode,
            )
            .map_err(|err| format!("创建日志失败: {err}"))?;
            let info = RecordingInfo {
                dir: logger.dir.clone(),
                text_path: logger.text_path.clone(),
                raw_path: logger.raw_path.clone(),
            };
            *slot = Some(logger);
            info
        }
    };
    record.session_dir = Some(info.dir.clone());
    Ok(info)
}

#[tauri::command]
pub async fn stop_recording(
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<Option<RecordingInfo>, String> {
    let mut inner = state.inner.lock().unwrap();
    let record = inner
        .sessions
        .get_mut(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    let Some(live) = record.live.as_mut() else {
        return Ok(None);
    };
    let mut slot = live
        .session
        .lock()
        .map_err(|_| "日志句柄不可用".to_string())?;
    let Some(mut logger) = slot.take() else {
        return Ok(None);
    };
    logger.write_line(&serial::now_ts(), "SYS", "--- 停止录制 ---");
    logger.flush();
    Ok(Some(RecordingInfo {
        dir: logger.dir.clone(),
        text_path: logger.text_path.clone(),
        raw_path: logger.raw_path.clone(),
    }))
}

#[tauri::command]
pub async fn send_input(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: u64,
    data: String,
    as_hex: bool,
    log: bool,
    display: Option<String>,
) -> Result<(), String> {
    let payload = {
        let mut inner = state.inner.lock().unwrap();
        let record = inner
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| "会话不存在".to_string())?;
        let live = record.live.as_mut().ok_or_else(|| "会话未连接".to_string())?;
        let bytes = if as_hex {
            serial::parse_hex(&data)?
        } else {
            data.as_bytes().to_vec()
        };
        if bytes.is_empty() {
            return Ok(());
        }
        live.writer.write_bytes(&bytes)?;
        live.counters
            .tx
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        if !log {
            return Ok(());
        }
        let text = display.unwrap_or_else(|| {
            if as_hex {
                format!(
                    "0x{}",
                    bytes
                        .iter()
                        .map(|b| format!("{b:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            } else {
                data.trim_end_matches(['\r', '\n']).to_string()
            }
        });
        let ts = serial::now_ts();
        if let Ok(mut slot) = live.session.lock() {
            if let Some(logger) = slot.as_mut() {
                logger.write_line(&ts, "TX", &text);
                logger.flush();
            }
        }
        TxPayload {
            session_id,
            line: LogLine {
                ts,
                dir: "tx".into(),
                text,
            },
        }
    };
    let _ = app.emit("serial://tx", payload);
    Ok(())
}

#[tauri::command]
pub async fn set_lines(
    state: State<'_, AppState>,
    session_id: u64,
    dtr: Option<bool>,
    rts: Option<bool>,
) -> Result<(), String> {
    let mut inner = state.inner.lock().unwrap();
    let record = inner
        .sessions
        .get_mut(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    let live = record.live.as_mut().ok_or_else(|| "会话未连接".to_string())?;
    if let Some(value) = dtr {
        live.writer.set_dtr(value)?;
    }
    if let Some(value) = rts {
        live.writer.set_rts(value)?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusInfo {
    pub connected: bool,
    pub recording: bool,
    pub port_name: Option<String>,
    pub baud_rate: Option<u32>,
    pub profile_name: Option<String>,
    pub session_id: Option<u64>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub session_dir: Option<String>,
}

fn recording_of(record: &SessionRecord) -> bool {
    record
        .live
        .as_ref()
        .and_then(|live| live.session.lock().ok().map(|slot| slot.is_some()))
        .unwrap_or(false)
}

#[tauri::command]
pub async fn get_status(
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<StatusInfo, String> {
    let inner = state.inner.lock().unwrap();
    Ok(match inner.sessions.get(&session_id) {
        Some(record) => StatusInfo {
            connected: record.live.is_some(),
            recording: recording_of(record),
            port_name: Some(record.profile.port_name.clone()),
            baud_rate: Some(record.profile.baud_rate),
            profile_name: Some(record.profile.name.clone()),
            session_id: Some(session_id),
            rx_bytes: record
                .live
                .as_ref()
                .map(|live| live.counters.rx.load(Ordering::Relaxed))
                .unwrap_or(0),
            tx_bytes: record
                .live
                .as_ref()
                .map(|live| live.counters.tx.load(Ordering::Relaxed))
                .unwrap_or(0),
            session_dir: record.session_dir.clone(),
        },
        None => StatusInfo {
            connected: false,
            recording: false,
            port_name: None,
            baud_rate: None,
            profile_name: None,
            session_id: None,
            rx_bytes: 0,
            tx_bytes: 0,
            session_dir: None,
        },
    })
}

#[tauri::command]
pub async fn get_session(
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<SessionInfo, String> {
    let inner = state.inner.lock().unwrap();
    let record = inner
        .sessions
        .get(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    Ok(SessionInfo {
        id: session_id,
        profile_name: record.profile.name.clone(),
        port_name: record.profile.port_name.clone(),
        baud_rate: record.profile.baud_rate,
        session_dir: record.session_dir.clone(),
        interactive: record.profile.interactive,
        connected: record.live.is_some(),
        recording: recording_of(record),
    })
}

/// 把会话弹到独立窗口；同一会话重复点击只会聚焦已有窗口
#[tauri::command]
pub async fn open_session_window(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<(), String> {
    {
        let inner = state.inner.lock().unwrap();
        if !inner.sessions.contains_key(&session_id) {
            return Err("会话不存在".into());
        }
    }

    let label = format!("session-{session_id}");
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return Ok(());
    }

    let title = {
        let inner = state.inner.lock().unwrap();
        inner
            .sessions
            .get(&session_id)
            .map(|record| {
                format!(
                    "SerialTool — {} ({})",
                    record.profile.name, record.profile.port_name
                )
            })
            .unwrap_or_else(|| "SerialTool".into())
    };

    WebviewWindowBuilder::new(
        &app,
        label,
        WebviewUrl::App(format!("index.html?session={session_id}").into()),
    )
    .title(title)
    .inner_size(920.0, 640.0)
    .min_inner_size(520.0, 360.0)
    .build()
    .map(|_| ())
    .map_err(|e| format!("创建窗口失败: {e}"))
}

#[tauri::command]
pub async fn reveal_session_dir(path: String) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开目录失败: {e}"))
}
