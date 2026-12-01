//! Point d'assemblage Tauri : plugins, état, menu natif, événements système, commandes.

pub mod commands;
pub mod error;
pub mod index;
pub mod mbox;
pub mod query;
pub mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_log::Builder::default().build())
        .setup(|app| {
            let data_dir = app.path().app_data_dir().expect("app_data_dir");
            std::fs::create_dir_all(&data_dir)?;
            app.manage(state::AppState::new(data_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_mailbox,
            commands::list_mailboxes,
            commands::remove_mailbox,
            commands::reindex_mailbox,
            commands::cancel_indexing,
            commands::search,
            commands::get_message,
            commands::get_raw_message,
            commands::save_attachment,
            commands::open_attachment,
            commands::suggest_senders,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
