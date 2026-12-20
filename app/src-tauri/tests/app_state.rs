//! The start-up and settings logic in `app_state`: the bootstrap, saving settings, the store that
//! opens on first use, and the send that the config folder must never be written by.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use labmate_app::app_state::{Engine, Env, load_bootstrap, save_settings, send, window_theme};
use labmate_app::models::ConfigState;
use labmate_app::pump::Sink;
use labmate_app::sessions::{Sessions, StartArgs};
use labmate_app::settings::{self, Settings};
use labmate_app::ui_event::UiEnvelope;
use lm_core::permissions::PermissionMode;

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
    let settings_path = root.path().join("app-config/settings.json");
    let workspace = root.path().join("work");
    fs::create_dir_all(&workspace).unwrap();
    // A model server that is not there, so the check runs and fails.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let models = config.join("models.toml");
    fs::write(
        &models,
        fs::read_to_string(&models).unwrap().replace(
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
    settings::save(&settings_path, &named).unwrap();
    let env = Env::default();

    let before = snapshot(&config);
    let sessions = Sessions::open(&store).unwrap();
    let sink: Arc<dyn Sink> = Arc::new(Silent(Mutex::new(0)));

    load_bootstrap(&sessions, &settings_path, &env).unwrap();
    save_settings(
        &sessions,
        &settings_path,
        Settings {
            model: Some("qwen38-27b".into()),
            theme: "dark".into(),
            ..named
        },
        &env,
    )
    .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let check = rt
        .block_on(labmate_app::model_check::check_named(&config, "qwen38-27b"))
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
    settings::save(&settings_path, &saved).unwrap();
    let env = Env {
        replay: Some("run.json".into()),
        ..Env::default()
    };
    let b = load_bootstrap(&sessions, &settings_path, &env).unwrap();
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
        &Env::default(),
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
    let store = root.path().join("events.db");
    let sessions = Sessions::open(&store).unwrap();
    lm_store::Store::open(&store)
        .unwrap()
        .new_conversation("first chat", &root.path().display().to_string(), "m")
        .unwrap();
    let settings_path = root.path().join("settings.json");
    settings::save(
        &settings_path,
        &Settings {
            config_dir: Some(root.path().join("no-config-here")),
            ..Settings::default()
        },
    )
    .unwrap();
    let b = load_bootstrap(&sessions, &settings_path, &Env::default()).unwrap();
    assert!(matches!(b.config, ConfigState::Missing { .. }));
    assert_eq!(b.conversations.len(), 1);
    assert_eq!(b.conversations[0].title, "first chat");
}

#[test]
fn the_environment_config_wins_over_the_setting() {
    let root = tempfile::tempdir().unwrap();
    let sessions = Sessions::open(&root.path().join("events.db")).unwrap();
    let settings_path = root.path().join("settings.json");
    settings::save(
        &settings_path,
        &Settings {
            config_dir: Some(root.path().join("from-setting")),
            ..Settings::default()
        },
    )
    .unwrap();
    let env = Env {
        config: Some(root.path().join("from-env").into_os_string()),
        ..Env::default()
    };
    let b = load_bootstrap(&sessions, &settings_path, &env).unwrap();
    match b.config {
        ConfigState::Missing { path, from_env } => {
            assert!(path.ends_with("from-env"), "{path}");
            assert!(from_env);
        }
        other => panic!("expected missing, got {other:?}"),
    }
}

#[test]
fn a_store_that_cannot_be_opened_is_retried_by_the_next_command() {
    let root = tempfile::tempdir().unwrap();
    // A file where the store's folder should be: the store cannot be created yet.
    let blocker = root.path().join("blocker");
    fs::write(&blocker, "x").unwrap();
    let store = blocker.join("events.db");
    let engine = Engine::new(store.clone());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(
        rt.block_on(engine.sessions()).is_err(),
        "the first try fails"
    );
    assert!(engine.opened().is_none(), "a failure is not kept");

    fs::remove_file(&blocker).unwrap();
    assert!(
        rt.block_on(engine.sessions()).is_ok(),
        "the next try succeeds"
    );
    assert!(engine.opened().is_some());
}
