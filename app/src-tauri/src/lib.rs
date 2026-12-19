// The harness crates arrive with the event and session tasks; this keeps
// the path dependencies compiled and linted from the start.
use lm_core as _;
use lm_model as _;
use lm_store as _;
use lm_tools as _;

pub mod approvals;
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
