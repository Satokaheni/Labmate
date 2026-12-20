//! The setup screen is told which folder was read, and whether `LABMATE_CONFIG` chose it, since
//! that wins over the folder picked in the app. The environment is passed in, never set.

use std::ffi::OsString;
use std::path::Path;

use labmate_app::models::{ConfigState, config_state_with};
use labmate_app::settings::Settings;

fn picked(dir: &Path) -> Settings {
    Settings {
        config_dir: Some(dir.to_path_buf()),
        ..Settings::default()
    }
}

fn env(dir: &Path) -> Option<OsString> {
    Some(dir.as_os_str().to_owned())
}

fn broken_config(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("harness.toml"), "this is = = not toml\n").unwrap();
}

fn missing(state: ConfigState) -> (String, bool) {
    match state {
        ConfigState::Missing { path, from_env } => (path, from_env),
        other => panic!("expected missing, got {other:?}"),
    }
}

fn invalid(state: ConfigState) -> (String, String, bool) {
    match state {
        ConfigState::Invalid {
            path,
            message,
            from_env,
        } => (path, message, from_env),
        other => panic!("expected invalid, got {other:?}"),
    }
}

#[test]
fn a_missing_folder_picked_in_the_app_is_not_from_the_environment() {
    let root = tempfile::tempdir().unwrap();
    let chosen = root.path().join("picked");
    let (path, from_env) = missing(config_state_with(None, &picked(&chosen)));
    assert_eq!(path, chosen.display().to_string());
    assert!(!from_env);
}

#[test]
fn a_missing_folder_named_by_the_environment_says_so() {
    let root = tempfile::tempdir().unwrap();
    let (from_setting, from_var) = (root.path().join("picked"), root.path().join("from-env"));
    let (path, from_env) = missing(config_state_with(env(&from_var), &picked(&from_setting)));
    assert_eq!(path, from_var.display().to_string());
    assert!(from_env);
}

#[test]
fn an_invalid_folder_picked_in_the_app_is_not_from_the_environment() {
    let root = tempfile::tempdir().unwrap();
    let chosen = root.path().join("picked");
    broken_config(&chosen);
    let (path, message, from_env) = invalid(config_state_with(None, &picked(&chosen)));
    assert_eq!(path, chosen.display().to_string());
    assert!(message.contains("harness.toml"), "{message}");
    assert!(!from_env);
}

#[test]
fn an_invalid_folder_named_by_the_environment_says_so() {
    let root = tempfile::tempdir().unwrap();
    let (from_setting, from_var) = (root.path().join("picked"), root.path().join("from-env"));
    broken_config(&from_var);
    let state = config_state_with(env(&from_var), &picked(&from_setting));
    let (path, _, from_env) = invalid(state);
    assert_eq!(path, from_var.display().to_string());
    assert!(from_env);
}

#[test]
fn an_empty_variable_does_not_count_as_set() {
    let root = tempfile::tempdir().unwrap();
    let chosen = root.path().join("picked");
    let empty = Some(OsString::new());
    let (path, from_env) = missing(config_state_with(empty, &picked(&chosen)));
    assert_eq!(path, chosen.display().to_string());
    assert!(!from_env);
}
