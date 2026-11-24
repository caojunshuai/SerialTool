use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::model::{AppState, Macro, Profile, Settings};
use crate::serial::{self, LogLine, TxPayload};
use crate::storage;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    settings: Settings,
    profiles: Vec<Profile>,
    macros: Vec<Macro>,
}

#[tauri::command]
pub async fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, String> {
    let inner = state.inner.lock().unwrap();
    Ok(Bootstrap {
        settings: inner.settings.clone(),
        profiles: inner.profiles.clone(),
        macros: inner.macros.clone(),
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PortInfo {
    pub port_name: String,
    pub label: String,
    pub kind: String,
    pub detail: Option<String>,
}

#[tauri::command]
pub async fn list_ports() -> Vec<PortInfo> {
    let mut ports = vec![PortInfo {
        port_name: crate::demo::DEMO_PORT.into(),
        label: "演示设备（模拟 Linux 终端）".into(),
        kind: "demo".into(),
        detail: Some("无需硬件".into()),
    }];

    match serialport::available_ports() {
        Ok(found) => {
            let mut real: Vec<PortInfo> = found
                .into_iter()
                .map(|info| {
                    let (kind, detail, vid_pid) = match &info.port_type {
                        serialport::SerialPortType::UsbPort(usb) => {
                            let detail = usb
                                .product
                                .clone()
                                .or_else(|| usb.manufacturer.clone())
                                .or_else(|| usb.serial_number.clone());
                            (
                                "usb".to_string(),
                                detail,
                                Some(format!("{:04X}:{:04X}", usb.vid, usb.pid)),
                            )
                        }
                        serialport::SerialPortType::BluetoothPort => {
                            ("bluetooth".to_string(), Some("蓝牙串口".to_string()), None)
                        }
                        _ => ("port".to_string(), None, None),
                    };
                    let label = match (&detail, &vid_pid) {
                        (Some(d), Some(v)) => format!("{} — {} ({})", info.port_name, d, v),
                        (Some(d), None) => format!("{} — {}", info.port_name, d),
                        _ => info.port_name.clone(),
                    };
                    PortInfo {
                        port_name: info.port_name,
                        label,
                        kind,
                        detail,
                    }
                })
                .collect();
            real.sort_by(|a, b| a.port_name.cmp(&b.port_name));
            ports.extend(real);
        }
        Err(err) => eprintln!("枚举串口失败: {err}"),
    }
    ports
}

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
    if inner.connection.is_some() {
        return Err("已有连接，请先断开".into());
    }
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
    inner.connection = Some(conn);
    Ok(info)
}

#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>) -> Result<(), String> {
    let mut inner = state.inner.lock().unwrap();
    if let Some(conn) = inner.connection.take() {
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
    data: String,
    as_hex: bool,
    log: bool,
    display: Option<String>,
) -> Result<(), String> {
    let payload = {
        let mut inner = state.inner.lock().unwrap();
        let conn = inner
            .connection
            .as_mut()
            .ok_or_else(|| "未连接".to_string())?;
        let bytes = if as_hex {
            serial::parse_hex(&data)?
        } else {
            data.as_bytes().to_vec()
        };
        if bytes.is_empty() {
            return Ok(());
        }
        conn.writer.write_bytes(&bytes)?;
        conn.counters.tx.fetch_add(bytes.len() as u64, Ordering::Relaxed);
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
            session_id: conn.session_id,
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
    dtr: Option<bool>,
    rts: Option<bool>,
) -> Result<(), String> {
    let mut inner = state.inner.lock().unwrap();
    let conn = inner
        .connection
        .as_mut()
        .ok_or_else(|| "未连接".to_string())?;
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
pub async fn get_status(state: State<'_, AppState>) -> Result<StatusInfo, String> {
    let inner = state.inner.lock().unwrap();
    Ok(match &inner.connection {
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

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<(), String> {
    storage::save_json(&state.paths.settings_file, &settings).map_err(|e| e.to_string())?;
    if let Ok(mut inner) = state.inner.lock() {
        inner.settings = settings;
    }
    Ok(())
}

#[tauri::command]
pub async fn upsert_profile(
    state: State<'_, AppState>,
    profile: Profile,
) -> Result<Vec<Profile>, String> {
    let mut inner = state.inner.lock().unwrap();
    let mut list = inner.profiles.clone();
    match list.iter_mut().find(|item| item.id == profile.id) {
        Some(existing) => *existing = profile,
        None => list.push(profile),
    }
    storage::save_json(&state.paths.profiles_file, &list).map_err(|e| e.to_string())?;
    inner.profiles = list.clone();
    Ok(list)
}

#[tauri::command]
pub async fn delete_profile(state: State<'_, AppState>, id: String) -> Result<Vec<Profile>, String> {
    let mut inner = state.inner.lock().unwrap();
    let list: Vec<Profile> = inner
        .profiles
        .iter()
        .filter(|item| item.id != id)
        .cloned()
        .collect();
    storage::save_json(&state.paths.profiles_file, &list).map_err(|e| e.to_string())?;
    inner.profiles = list.clone();
    Ok(list)
}

#[tauri::command]
pub async fn upsert_macro(state: State<'_, AppState>, macro_item: Macro) -> Result<Vec<Macro>, String> {
    let mut inner = state.inner.lock().unwrap();
    let mut list = inner.macros.clone();
    match list.iter_mut().find(|item| item.id == macro_item.id) {
        Some(existing) => *existing = macro_item,
        None => list.push(macro_item),
    }
    storage::save_json(&state.paths.macros_file, &list).map_err(|e| e.to_string())?;
    inner.macros = list.clone();
    Ok(list)
}

#[tauri::command]
pub async fn delete_macro(state: State<'_, AppState>, id: String) -> Result<Vec<Macro>, String> {
    let mut inner = state.inner.lock().unwrap();
    let list: Vec<Macro> = inner
        .macros
        .iter()
        .filter(|item| item.id != id)
        .cloned()
        .collect();
    storage::save_json(&state.paths.macros_file, &list).map_err(|e| e.to_string())?;
    inner.macros = list.clone();
    Ok(list)
}

#[tauri::command]
pub async fn reveal_session_dir(path: String) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开目录失败: {e}"))
}
