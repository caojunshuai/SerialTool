//! 配置类命令：设置、连接配置、快捷命令。

use serde::Serialize;
use tauri::State;

use crate::model::{AppState, Macro, Profile, Settings};
use crate::storage;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub macros: Vec<Macro>,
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
