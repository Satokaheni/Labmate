pub mod app_state;
pub mod approvals;
pub mod build;
pub mod catalog;
pub mod commands;
pub(crate) mod config_message;
pub mod env_path;
pub mod error;
pub mod files;
pub mod links;
pub mod menu;
pub mod meter;
pub mod model_check;
pub mod models;
pub mod pump;
pub mod quit;
pub mod run;
pub mod sessions;
pub mod settings;
pub mod signals;
pub mod ui_event;
mod unsaved;
pub mod window;

use tauri::{AppHandle, Manager};

pub fn run() {
    meter::mark_process_start();
    let store = lm_core::setup::store_path(None);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state::Engine::new(store))
        .manage(quit::Quit::default())
        .on_window_event(quit::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::save_settings,
            commands::check_model,
            commands::send_message,
            commands::attach_run,
            commands::open_conversation,
            commands::stop_run,
            commands::answer_approval,
            commands::list_conversations,
            commands::rename_conversation,
            commands::delete_conversation,
            commands::search_files,
            commands::open_link,
            commands::reveal_folder,
            commands::record_meter,
        ])
        .setup(|app| {
            window::open_main(app.handle())?;
            menu::install(app.handle())?;
            apply_saved_theme(app.handle().clone());
            quit::stop_on_signals(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Labmate");
    app.run(|app, event| quit::on_run_event(app, &event));
}

/// Sets the window's theme from the saved settings. The settings are read on a blocking thread,
/// not on the main thread the setup hook runs on.
fn apply_saved_theme(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Ok(dir) = app.path().app_config_dir() else {
            return;
        };
        let file = settings::file_in(&dir);
        let saved = tokio::task::spawn_blocking(move || settings::read(&file)).await;
        let Ok(saved) = saved else {
            return;
        };
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_theme(app_state::window_theme(&saved.theme));
        }
    });
}
