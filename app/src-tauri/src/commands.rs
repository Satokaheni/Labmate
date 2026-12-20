//! The Tauri commands the view calls. Each one parses its arguments, calls the plain logic in the
//! other modules, and turns an error into a plain sentence. Blocking work (files, SQLite, the
//! folder walk) runs on a blocking thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lm_core::permissions::ApprovalAnswer;
use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;

use crate::app_state::{self, Bootstrap, Engine};
use crate::catalog::{ConversationInfo, ConversationView};
use crate::meter::{self, Measurement, MeterEnv};
use crate::model_check::{self, ModelCheck};
use crate::pump::Sink;
use crate::sessions::{StartArgs, Started};
use crate::settings::{self, Settings};
use crate::ui_event::UiEnvelope;

/// How the view answers a question about a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum AnswerChoice {
    AllowOnce,
    AlwaysAllow,
    Reject,
}

impl From<AnswerChoice> for ApprovalAnswer {
    fn from(c: AnswerChoice) -> ApprovalAnswer {
        match c {
            AnswerChoice::AllowOnce => ApprovalAnswer::AllowOnce,
            AnswerChoice::AlwaysAllow => ApprovalAnswer::AlwaysAllow,
            AnswerChoice::Reject => ApprovalAnswer::Reject,
        }
    }
}

/// A channel carries one run's batches to the view.
impl Sink for Channel<Vec<UiEnvelope>> {
    fn send(&self, batch: Vec<UiEnvelope>) -> bool {
        self.send(batch).is_ok()
    }
}

const STOPPED: &str = "Labmate stopped part way through.";

/// Runs `f` on a blocking thread.
async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| STOPPED.to_string())?
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "Labmate couldn't find its settings folder.".to_string())?;
    Ok(settings::file_in(&dir))
}

/// The harness config folder, as the saved settings say now.
async fn config_dir_now(app: &AppHandle) -> Result<PathBuf, String> {
    let path = settings_path(app)?;
    blocking(move || Ok(settings::config_folder(&settings::read(&path)))).await
}

#[tauri::command]
pub async fn bootstrap(app: AppHandle, engine: State<'_, Engine>) -> Result<Bootstrap, String> {
    let sessions = engine.sessions().await?;
    let path = settings_path(&app)?;
    let env = app_state::Env::from_process();
    blocking(move || app_state::load_bootstrap(&sessions, &path, &env)).await
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    engine: State<'_, Engine>,
    settings: Settings,
) -> Result<Bootstrap, String> {
    let sessions = engine.sessions().await?;
    let path = settings_path(&app)?;
    let env = app_state::Env::from_process();
    let saved =
        blocking(move || app_state::save_settings(&sessions, &path, settings, &env)).await?;
    // The settings are saved already, so a window that won't take the theme is only logged.
    if let Some(window) = app.get_webview_window("main")
        && window
            .set_theme(app_state::window_theme(&saved.settings.theme))
            .is_err()
    {
        eprintln!("could not set the window's theme");
    }
    Ok(saved)
}

#[tauri::command]
pub async fn check_model(app: AppHandle, name: String) -> Result<ModelCheck, String> {
    let dir = config_dir_now(&app).await?;
    model_check::check_named(&dir, &name).await
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    engine: State<'_, Engine>,
    start: StartArgs,
    on_event: Channel<Vec<UiEnvelope>>,
) -> Result<Started, String> {
    let sessions = engine.sessions().await?;
    let dir = config_dir_now(&app).await?;
    app_state::send(&sessions, &dir, start, Arc::new(on_event)).await
}

#[tauri::command]
pub async fn attach_run(
    engine: State<'_, Engine>,
    conversation: String,
    on_event: Channel<Vec<UiEnvelope>>,
) -> Result<(), String> {
    let sessions = engine.sessions().await?;
    sessions
        .attach(&conversation, Arc::new(on_event))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_conversation(
    engine: State<'_, Engine>,
    conversation: String,
) -> Result<ConversationView, String> {
    let sessions = engine.sessions().await?;
    blocking(move || sessions.view(&conversation).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn stop_run(engine: State<'_, Engine>, conversation: String) -> Result<bool, String> {
    let sessions = engine.sessions().await?;
    Ok(sessions.stop(&conversation))
}

#[tauri::command]
pub async fn answer_approval(
    engine: State<'_, Engine>,
    conversation: String,
    call_id: String,
    command: String,
    answer: AnswerChoice,
) -> Result<(), String> {
    let sessions = engine.sessions().await?;
    sessions
        .answer(&conversation, &call_id, &command, answer.into())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_conversations(
    engine: State<'_, Engine>,
) -> Result<Vec<ConversationInfo>, String> {
    let sessions = engine.sessions().await?;
    blocking(move || sessions.list().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn rename_conversation(
    engine: State<'_, Engine>,
    conversation: String,
    title: String,
) -> Result<(), String> {
    let sessions = engine.sessions().await?;
    blocking(move || {
        sessions
            .rename(&conversation, &title)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn delete_conversation(
    engine: State<'_, Engine>,
    conversation: String,
) -> Result<(), String> {
    let sessions = engine.sessions().await?;
    blocking(move || sessions.delete(&conversation).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn search_files(workspace: String, query: String) -> Result<Vec<String>, String> {
    blocking(move || {
        let dir = Path::new(&workspace);
        if !dir.is_dir() {
            return Err("That folder doesn't exist.".to_string());
        }
        Ok(crate::files::search(dir, &query))
    })
    .await
}

#[tauri::command]
pub async fn open_link(url: String) -> Result<(), String> {
    blocking(move || crate::links::open_link(&url)).await
}

#[tauri::command]
pub async fn reveal_folder(engine: State<'_, Engine>, path: String) -> Result<(), String> {
    let sessions = engine.sessions().await?;
    blocking(move || crate::links::reveal_folder(&sessions, &path)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_arrives_as_its_snake_case_name() {
        let a: AnswerChoice = serde_json::from_str("\"allow_once\"").unwrap();
        assert_eq!(a, AnswerChoice::AllowOnce);
        assert_eq!(
            serde_json::from_str::<AnswerChoice>("\"always_allow\"").unwrap(),
            AnswerChoice::AlwaysAllow
        );
        assert_eq!(
            serde_json::from_str::<AnswerChoice>("\"reject\"").unwrap(),
            AnswerChoice::Reject
        );
        assert!(serde_json::from_str::<AnswerChoice>("\"once\"").is_err());
    }

    #[test]
    fn each_answer_maps_to_its_harness_answer() {
        assert_eq!(
            ApprovalAnswer::from(AnswerChoice::AllowOnce),
            ApprovalAnswer::AllowOnce
        );
        assert_eq!(
            ApprovalAnswer::from(AnswerChoice::AlwaysAllow),
            ApprovalAnswer::AlwaysAllow
        );
        assert_eq!(
            ApprovalAnswer::from(AnswerChoice::Reject),
            ApprovalAnswer::Reject
        );
    }
}

/// Writes one speed measurement to the file `LABMATE_METER_OUT` names. Only when
/// `LABMATE_REPLAY` has `meter=1`; otherwise it is an error that says so.
#[tauri::command]
pub async fn record_meter(measurement: Measurement) -> Result<(), String> {
    let env = MeterEnv::from_process();
    blocking(move || {
        let started = meter::process_started_ms().unwrap_or_else(meter::mark_process_start);
        meter::write(&env, &measurement, started)
    })
    .await
}
