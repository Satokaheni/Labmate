pub mod approvals;
pub mod build;
pub mod catalog;
pub mod error;
pub mod pump;
pub mod run;
pub mod sessions;
pub mod ui_event;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .run(tauri::generate_context!())
        .expect("error while running Labmate");
}
