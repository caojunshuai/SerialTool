//! 会话（串口连接）相关命令：一个会话 = 一个串口 + 独立读写线程 + 独立日志。

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::model::{AppState, Profile};
use crate::serial::{self, LogLine, TxPayload};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectInfo {
    pub session_id: u64,
    pub port_name: String,
    pub baud_rate: u32,
    pub session_dir: Option<String>,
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
    let settings = inner.settings.clone();
    let sessions_dir = state.paths.sessions_dir.clone();
    let conn = serial::open_connection(app, session_id, &profile, &settings, &sessions_dir)?;
    let info = ConnectInfo {
        session_id,
        port_name: conn.port_name.clone(),
        baud_rate: conn.baud_rate,
        session_dir: conn.session_dir.clone(),
    };
    inner.sessions.insert(session_id, conn);
    Ok(info)
}

#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>, session_id: u64) -> Result<(), String> {
    let mut inner = state.inner.lock().unwrap();
    if let Some(conn) = inner.sessions.remove(&session_id) {
        conn.stop.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = conn.session.lock() {
            if let Some(logger) = slot.as_mut() {
                logger.write_line(&serial::now_ts(), "SYS", "--- 主动断开 ---");
                logger.flush();
            }
        }
        drop(conn.writer);
    }
    Ok(())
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
        let conn = inner
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| "会话不存在".to_string())?;
        let bytes = if as_hex {
            serial::parse_hex(&data)?
        } else {
            data.as_bytes().to_vec()
        };
        if bytes.is_empty() {
            return Ok(());
        }
        conn.writer.write_bytes(&bytes)?;
        conn.counters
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
        if let Ok(mut slot) = conn.session.lock() {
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
    let conn = inner
        .sessions
        .get_mut(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    if let Some(value) = dtr {
        conn.writer.set_dtr(value)?;
    }
    if let Some(value) = rts {
        conn.writer.set_rts(value)?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusInfo {
    pub connected: bool,
    pub port_name: Option<String>,
    pub baud_rate: Option<u32>,
    pub profile_name: Option<String>,
    pub session_id: Option<u64>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub session_dir: Option<String>,
}

#[tauri::command]
pub async fn get_status(
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<StatusInfo, String> {
    let inner = state.inner.lock().unwrap();
    Ok(match inner.sessions.get(&session_id) {
        Some(conn) => StatusInfo {
            connected: true,
            port_name: Some(conn.port_name.clone()),
            baud_rate: Some(conn.baud_rate),
            profile_name: Some(conn.profile_name.clone()),
            session_id: Some(conn.session_id),
            rx_bytes: conn.counters.rx.load(Ordering::Relaxed),
            tx_bytes: conn.counters.tx.load(Ordering::Relaxed),
            session_dir: conn.session_dir.clone(),
        },
        None => StatusInfo {
            connected: false,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: u64,
    pub profile_name: String,
    pub port_name: String,
    pub baud_rate: u32,
    pub session_dir: Option<String>,
}

#[tauri::command]
pub async fn get_session(
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<SessionInfo, String> {
    let inner = state.inner.lock().unwrap();
    let conn = inner
        .sessions
        .get(&session_id)
        .ok_or_else(|| "会话不存在".to_string())?;
    Ok(SessionInfo {
        id: session_id,
        profile_name: conn.profile_name.clone(),
        port_name: conn.port_name.clone(),
        baud_rate: conn.baud_rate,
        session_dir: conn.session_dir.clone(),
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
            .map(|conn| format!("SerialTool — {} ({})", conn.profile_name, conn.port_name))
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
