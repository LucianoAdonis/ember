mod commands;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Instant;

use ember_core::store::Store;
use tauri::Manager;

pub struct AppState {
    pub store: Mutex<Store>,
    pub cancel: AtomicBool,
    /// Context size each engine and model reported, and when it was asked.
    pub loaded: Mutex<HashMap<String, (Instant, Option<u32>)>>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be the first plugin. A second copy would share the database but not the vault
        // key, so opening Ember again brings the running window forward instead.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(&dir.join("ember.db"))?;
            app.manage(AppState {
                store: Mutex::new(store),
                cancel: AtomicBool::new(false),
                loaded: Mutex::new(HashMap::new()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::vault_status,
            commands::vault_unlock,
            commands::vault_lock,
            commands::vault_set_passphrase,
            commands::vault_disable,
            commands::export_everything,
            commands::erase_everything,
            commands::cloud_presets,
            commands::save_character_defaults,
            commands::list_archetypes,
            commands::generate_character,
            commands::refine_character,
            commands::rate_message,
            commands::list_feedback,
            commands::learn_style,
            commands::export_training_data,
            commands::get_summary,
            commands::set_summary,
            commands::get_settings,
            commands::save_settings,
            commands::get_profile,
            commands::save_profile,
            commands::list_engines,
            commands::save_engines,
            commands::engine_presets,
            commands::engine_models,
            commands::engine_destination,
            commands::character_destination,
            commands::list_characters,
            commands::get_character,
            commands::new_character,
            commands::save_character,
            commands::delete_character,
            commands::import_card,
            commands::export_card,
            commands::list_chats,
            commands::create_chat,
            commands::update_chat,
            commands::delete_chat,
            commands::rated_in_chat,
            commands::list_messages,
            commands::edit_message,
            commands::delete_message,
            commands::rewind_to,
            commands::branch_chat,
            commands::set_active_variant,
            commands::send_message,
            commands::regenerate,
            commands::continue_reply,
            commands::stop_generation,
            commands::suggest_replies,
            commands::preview_reply,
            commands::list_memories,
            commands::list_past_memories,
            commands::restore_memory,
            commands::context_report,
            commands::add_memory,
            commands::update_memory,
            commands::delete_memory,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ember");
}
