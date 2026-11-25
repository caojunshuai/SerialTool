mod commands;
mod demo;
mod model;
mod serial;
mod storage;

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::{Manager, WindowEvent};

use model::{AppState, Inner};
use storage::AppPaths;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let paths = AppPaths::resolve(&handle)?;
            let settings = storage::load_json(&paths.settings_file, model::Settings::default());
            let profiles =
                storage::load_json::<Vec<model::Profile>>(&paths.profiles_file, Vec::new());
            let macros = storage::load_json::<Vec<model::Macro>>(&paths.macros_file, Vec::new());
            app.manage(AppState {
                paths,
                inner: Mutex::new(Inner {
                    settings,
                    profiles,
                    macros,
                    sessions: HashMap::new(),
                    next_session_id: 1,
                }),
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                // 独立会话窗口只是同一会话的第二个视图，关闭它不应断开连接
                if !window.label().starts_with("session-") {
                    window.state::<AppState>().shutdown();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::list_ports,
            commands::list_font_families,
            commands::connect,
            commands::disconnect,
            commands::reconnect,
            commands::close_session,
            commands::start_recording,
            commands::stop_recording,
            commands::get_session,
            commands::open_session_window,
            commands::send_input,
            commands::set_lines,
            commands::get_status,
            commands::save_settings,
            commands::upsert_profile,
            commands::delete_profile,
            commands::upsert_macro,
            commands::delete_macro,
            commands::reveal_session_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
