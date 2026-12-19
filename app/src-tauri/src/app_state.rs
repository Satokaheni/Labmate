//! What the app holds between commands, and the plain logic behind the start-up and settings
//! commands. Nothing here touches a window, so each part is tested directly.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::OnceCell;
use ts_rs::TS;

use crate::catalog::ConversationInfo;
use crate::error::AppError;
use crate::models::{ConfigState, config_state};
use crate::pump::Sink;
use crate::sessions::{Sessions, StartArgs, Started};
use crate::settings::{self, Settings, THEMES};

/// The store is opened on first use, on a blocking thread, so the window appears before the
/// store is read. A store that cannot be opened is not remembered: the next command tries again.
pub struct Engine {
    store_path: PathBuf,
    sessions: OnceCell<Sessions>,
}

impl Engine {
    pub fn new(store_path: PathBuf) -> Engine {
        Engine {
            store_path,
            sessions: OnceCell::new(),
        }
    }

    pub async fn sessions(&self) -> Result<Sessions, String> {
        let sessions = self
            .sessions
            .get_or_try_init(|| async {
                let path = self.store_path.clone();
                let shown = path.display().to_string();
                tokio::task::spawn_blocking(move || Sessions::open(&path))
                    .await
                    .unwrap_or(Err(AppError::Store { path: shown }))
            })
            .await
            .map_err(|e| e.to_string())?;
        Ok(sessions.clone())
    }

    /// The sessions if the store has been opened, without opening it. For quitting.
    pub fn opened(&self) -> Option<Sessions> {
        self.sessions.get().cloned()
    }
}

/// Everything the view needs at start-up.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Bootstrap {
    pub settings: Settings,
    pub config: ConfigState,
    pub conversations: Vec<ConversationInfo>,
    pub running: Vec<String>,
    pub mac: bool,
    /// The `LABMATE_REPLAY` value, when set: the view shows a recorded run instead of the app.
    pub replay: Option<String>,
}

/// The environment values the start-up logic reads, passed in so tests never read the
/// developer's own.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub config: Option<OsString>,
    pub replay: Option<String>,
}

impl Env {
    pub fn from_process() -> Env {
        Env {
            config: std::env::var_os("LABMATE_CONFIG"),
            replay: std::env::var("LABMATE_REPLAY")
                .ok()
                .filter(|v| !v.is_empty()),
        }
    }
}

/// Reads the settings, the config state and the saved chats. A store that cannot be used is the
/// error, so the view can say so.
pub fn load_bootstrap(
    sessions: &Sessions,
    settings_path: &Path,
    env: &Env,
) -> Result<Bootstrap, String> {
    let settings = settings::read(settings_path);
    bootstrap_from(sessions, settings, env)
}

fn bootstrap_from(sessions: &Sessions, settings: Settings, env: &Env) -> Result<Bootstrap, String> {
    let dir = settings::config_folder_with(env.config.clone(), &settings);
    let config = config_state(&dir, &settings);
    let conversations = sessions.list().map_err(|e| e.to_string())?;
    Ok(Bootstrap {
        settings,
        config,
        conversations,
        running: sessions.running(),
        mac: cfg!(target_os = "macos"),
        replay: env.replay.clone(),
    })
}

/// Checks and saves the settings, then reads them back as a bootstrap.
pub fn save_settings(
    sessions: &Sessions,
    settings_path: &Path,
    s: Settings,
    env: &Env,
) -> Result<Bootstrap, String> {
    if !THEMES.contains(&s.theme.as_str()) {
        return Err("The theme must be system, light or dark.".into());
    }
    let saved = settings::save(settings_path, &s)?;
    bootstrap_from(sessions, saved, env)
}

/// The window theme a saved theme names. `None` follows the Mac's setting.
pub fn window_theme(theme: &str) -> Option<tauri::Theme> {
    match theme {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// Starts a message. The config folder is passed in: the view never names one.
pub async fn send(
    sessions: &Sessions,
    config_dir: &Path,
    start: StartArgs,
    sink: Arc<dyn Sink>,
) -> Result<Started, String> {
    sessions
        .start(config_dir, start, sink)
        .await
        .map_err(|e| e.to_string())
}
