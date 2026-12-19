//! What the app holds between commands, and the plain logic behind the start-up and settings
//! commands. Nothing here touches a window, so each part is tested directly.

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
/// store is read. A store that cannot be opened is remembered: every command then reports it.
pub struct Engine {
    store_path: PathBuf,
    sessions: OnceCell<Result<Sessions, AppError>>,
}

impl Engine {
    pub fn new(store_path: PathBuf) -> Engine {
        Engine {
            store_path,
            sessions: OnceCell::new(),
        }
    }

    pub async fn sessions(&self) -> Result<Sessions, String> {
        let stored = self
            .sessions
            .get_or_init(|| async {
                let path = self.store_path.clone();
                let shown = path.display().to_string();
                tokio::task::spawn_blocking(move || Sessions::open(&path))
                    .await
                    .unwrap_or_else(|_| Err(AppError::Store { path: shown }))
            })
            .await;
        stored.as_ref().cloned().map_err(|e| e.to_string())
    }

    /// The sessions if the store has been opened, without opening it. For quitting.
    pub fn opened(&self) -> Option<Sessions> {
        self.sessions.get().and_then(|s| s.as_ref().ok().cloned())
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

pub fn replay_from_env() -> Option<String> {
    std::env::var("LABMATE_REPLAY")
        .ok()
        .filter(|v| !v.is_empty())
}

/// Reads the settings, the config state and the saved chats. A store that cannot be used is the
/// error, so the view can say so.
pub fn load_bootstrap(
    sessions: &Sessions,
    settings_path: &Path,
    replay: Option<String>,
) -> Result<Bootstrap, String> {
    let settings = settings::read(settings_path);
    let config = config_state(&settings::config_folder(&settings), &settings);
    let conversations = sessions.list().map_err(|e| e.to_string())?;
    Ok(Bootstrap {
        settings,
        config,
        conversations,
        running: sessions.running(),
        mac: cfg!(target_os = "macos"),
        replay,
    })
}

/// Checks and saves the settings, then reads them back as a bootstrap.
pub fn save_settings(
    sessions: &Sessions,
    settings_path: &Path,
    s: Settings,
    replay: Option<String>,
) -> Result<Bootstrap, String> {
    if !THEMES.contains(&s.theme.as_str()) {
        return Err("The theme must be system, light or dark.".into());
    }
    settings::write(settings_path, &s)?;
    load_bootstrap(sessions, settings_path, replay)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pump::Sink;
    use crate::ui_event::UiEnvelope;
    use lm_core::permissions::PermissionMode;
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::Mutex;
    use std::time::SystemTime;

    /// Every file under `dir` with its size and modification time: what a write would change.
    fn snapshot(dir: &Path) -> BTreeMap<String, (u64, SystemTime)> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, (u64, SystemTime)>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for e in entries.flatten() {
                let p = e.path();
                let rel = p.strip_prefix(root).unwrap().display().to_string();
                let meta = e.metadata().unwrap();
                if meta.is_dir() {
                    out.insert(format!("{rel}/"), (0, meta.modified().unwrap()));
                    walk(root, &p, out);
                } else {
                    out.insert(rel, (meta.len(), meta.modified().unwrap()));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    struct Silent(Mutex<usize>);
    impl Sink for Silent {
        fn send(&self, batch: Vec<UiEnvelope>) -> bool {
            *self.0.lock().unwrap() += batch.len();
            true
        }
    }

    fn copy_shipped_config(dst: &Path) {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/config");
        fn copy(src: &Path, dst: &Path) {
            fs::create_dir_all(dst).unwrap();
            for e in fs::read_dir(src).unwrap() {
                let e = e.unwrap();
                if e.file_type().unwrap().is_dir() {
                    copy(&e.path(), &dst.join(e.file_name()));
                } else {
                    fs::copy(e.path(), dst.join(e.file_name())).unwrap();
                }
            }
        }
        copy(&src, dst);
    }

    #[test]
    fn the_config_folder_is_never_written() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        copy_shipped_config(&config);
        let store = root.path().join("store/events.db");
        let settings_dir = root.path().join("app-config");
        let settings_path = settings::file_in(&settings_dir);
        let workspace = root.path().join("work");
        fs::create_dir_all(&workspace).unwrap();
        // A model server that is not there, so the check runs and fails.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        fs::write(
            config.join("models.toml"),
            fs::read_to_string(config.join("models.toml"))
                .unwrap()
                .replace(
                    "http://127.0.0.1:18000/v1",
                    &format!("http://127.0.0.1:{port}/v1"),
                ),
        )
        .unwrap();

        // The settings name the temp config, so no test reads the user's own folder.
        let named = Settings {
            config_dir: Some(config.clone()),
            ..Settings::default()
        };
        settings::write(&settings_path, &named).unwrap();

        let before = snapshot(&config);
        let sessions = Sessions::open(&store).unwrap();
        let sink: Arc<dyn Sink> = Arc::new(Silent(Mutex::new(0)));

        load_bootstrap(&sessions, &settings_path, None).unwrap();
        save_settings(
            &sessions,
            &settings_path,
            Settings {
                model: Some("qwen38-27b".into()),
                theme: "dark".into(),
                ..named
            },
            None,
        )
        .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let check = rt
            .block_on(crate::model_check::check_named(&config, "qwen38-27b"))
            .unwrap();
        assert!(!check.answers);
        let failed = rt.block_on(send(
            &sessions,
            &config,
            StartArgs {
                conversation: None,
                workspace: workspace.clone(),
                goal: "hello".into(),
                model: "no-such-model".into(),
                turn_budget: None,
                mode: PermissionMode::WorkspaceWrite,
            },
            sink,
        ));
        assert!(failed.is_err(), "a send to an unknown model fails");

        assert_eq!(snapshot(&config), before, "the config folder is unchanged");
        assert!(
            settings_path.is_file(),
            "the settings went to their own folder"
        );
    }

    #[test]
    fn a_store_that_cannot_be_opened_is_the_bootstrap_error() {
        let root = tempfile::tempdir().unwrap();
        // A file where the store's folder should be: the store cannot be created.
        let blocker = root.path().join("blocker");
        fs::write(&blocker, "x").unwrap();
        let store = blocker.join("events.db");
        assert!(Sessions::open(&store).is_err());
    }

    #[test]
    fn a_bootstrap_reports_the_config_and_the_saved_settings() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        copy_shipped_config(&config);
        let sessions = Sessions::open(&root.path().join("events.db")).unwrap();
        let settings_path = root.path().join("settings.json");
        let saved = Settings {
            config_dir: Some(config.clone()),
            theme: "light".into(),
            ..Settings::default()
        };
        settings::write(&settings_path, &saved).unwrap();
        let b = load_bootstrap(&sessions, &settings_path, Some("run.json".into())).unwrap();
        assert_eq!(b.settings, saved);
        assert!(matches!(b.config, ConfigState::Ready { .. }));
        assert!(b.conversations.is_empty());
        assert!(b.running.is_empty());
        assert_eq!(b.replay.as_deref(), Some("run.json"));
        assert_eq!(b.mac, cfg!(target_os = "macos"));
    }

    #[test]
    fn a_bad_theme_is_refused_and_nothing_is_written() {
        let root = tempfile::tempdir().unwrap();
        let sessions = Sessions::open(&root.path().join("events.db")).unwrap();
        let settings_path = root.path().join("settings.json");
        let err = save_settings(
            &sessions,
            &settings_path,
            Settings {
                theme: "neon".into(),
                ..Settings::default()
            },
            None,
        )
        .unwrap_err();
        assert!(err.contains("system, light or dark"));
        assert!(!settings_path.exists());
    }

    #[test]
    fn the_saved_theme_maps_to_the_window_theme() {
        assert_eq!(window_theme("light"), Some(tauri::Theme::Light));
        assert_eq!(window_theme("dark"), Some(tauri::Theme::Dark));
        assert_eq!(window_theme("system"), None);
    }

    #[test]
    fn a_missing_config_bootstrap_still_lists_the_chats() {
        let root = tempfile::tempdir().unwrap();
        let sessions = Sessions::open(&root.path().join("events.db")).unwrap();
        sessions
            .shared()
            .store
            .new_conversation("first chat", &root.path().display().to_string(), "m")
            .unwrap();
        let settings_path = root.path().join("settings.json");
        let empty = root.path().join("no-config-here");
        settings::write(
            &settings_path,
            &Settings {
                config_dir: Some(empty),
                ..Settings::default()
            },
        )
        .unwrap();
        let b = load_bootstrap(&sessions, &settings_path, None).unwrap();
        assert!(matches!(b.config, ConfigState::Missing { .. }));
        assert_eq!(b.conversations.len(), 1);
        assert_eq!(b.conversations[0].title, "first chat");
    }
}
