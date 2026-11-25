//! 系统字体枚举：设置里挑终端字体用。
//!
//! 首次调用解析本机字体（含用户目录安装的字体），结果缓存到进程结束。

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FontFamilyInfo {
    pub name: String,
    pub monospaced: bool,
}

static FONT_FAMILIES: OnceLock<Vec<FontFamilyInfo>> = OnceLock::new();

/// 返回本机已安装的字族列表（等宽字体排前面）
#[tauri::command]
pub async fn list_font_families() -> Result<Vec<FontFamilyInfo>, String> {
    if let Some(list) = FONT_FAMILIES.get() {
        return Ok(list.clone());
    }
    let loaded = tauri::async_runtime::spawn_blocking(load_font_families)
        .await
        .map_err(|err| format!("读取字体失败: {err}"))?;
    Ok(FONT_FAMILIES.get_or_init(|| loaded).clone())
}

fn load_font_families() -> Vec<FontFamilyInfo> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    // 同一字族的多个字重/字形合并；只要有一个等宽字形就按等宽字体处理
    let mut map: HashMap<String, (String, bool)> = HashMap::new();
    for face in db.faces() {
        let Some((raw, _)) = face.families.first() else {
            continue;
        };
        let name = raw.trim().trim_start_matches('@');
        if name.is_empty() {
            continue;
        }
        let entry = map
            .entry(name.to_lowercase())
            .or_insert_with(|| (name.to_string(), false));
        entry.1 |= face.monospaced;
    }

    let mut list: Vec<FontFamilyInfo> = map
        .into_values()
        .map(|(name, monospaced)| FontFamilyInfo { name, monospaced })
        .collect();
    list.sort_by(|a, b| {
        b.monospaced
            .cmp(&a.monospaced)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}
