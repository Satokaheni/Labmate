//! What the view is told about the harness config folder: whether it is there, whether it loads,
//! and which models and defaults it names. Read again on every bootstrap, so "Try again" is just
//! asking once more.

use std::path::Path;
use std::str::FromStr;

use lm_core::config::load_harness;
use lm_core::permissions::PermissionMode;
use lm_model::config::{Provider, load_models};
use serde::Serialize;
use ts_rs::TS;

use crate::error::setup_message;
use crate::settings::{Settings, config_folder_with};

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(tag = "state", rename_all = "snake_case")]
pub enum ConfigState {
    /// The folder has no `harness.toml`. `from_env`: `LABMATE_CONFIG` chose it, which wins over
    /// the folder picked in the app.
    Missing { path: String, from_env: bool },
    /// The config in `path` does not load. The message is a plain sentence; it never quotes a
    /// file line.
    Invalid {
        path: String,
        message: String,
        from_env: bool,
    },
    Ready {
        dir: String,
        models: Vec<ModelInfo>,
        default_model: String,
        /// `read-only`, `workspace-write` or `full-access`.
        default_mode: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ModelInfo {
    pub name: String,
    /// `openai` or `claude_cli`.
    pub provider: String,
    #[ts(type = "number")]
    pub context_window: u32,
    #[ts(type = "number")]
    pub turn_budget: u32,
    /// Only `openai` models take a thinking budget from the app.
    pub can_set_budget: bool,
}

/// The state of the config folder these settings and `LABMATE_CONFIG` (`env`) pick. An empty
/// variable is not set.
pub fn config_state_with(env: Option<std::ffi::OsString>, s: &Settings) -> ConfigState {
    let from_env = env.as_ref().is_some_and(|v| !v.is_empty());
    config_state(&config_folder_with(env, s), s, from_env)
}

/// The config folder's state, given the settings (which pick the default model and mode).
/// `from_env`: the folder was chosen by `LABMATE_CONFIG`.
pub fn config_state(dir: &Path, s: &Settings, from_env: bool) -> ConfigState {
    let path = dir.display().to_string();
    if !dir.join("harness.toml").is_file() {
        return ConfigState::Missing { path, from_env };
    }
    let invalid = |message: String| ConfigState::Invalid {
        path: path.clone(),
        message,
        from_env,
    };
    let cfg = match load_harness(dir) {
        Ok(cfg) => cfg,
        Err(e) => return invalid(setup_message(&e.to_string())),
    };
    // A tool that does not exist is a bootstrap error, not a surprise at the first send.
    if let Err(e) = lm_tools::Registry::checked(&cfg.tools) {
        return invalid(setup_message(&e));
    }
    let models = match load_models(&dir.join("models.toml")) {
        Ok(models) => models,
        Err(e) => return invalid(setup_message(&e.to_string())),
    };
    if models.is_empty() {
        return invalid("models.toml defines no models.".into());
    }
    // A missing prompt file is named by its setting. Its path is what the user typed, and a key
    // pasted there would show, so the path stays off the screen.
    let mut files: Vec<(&str, std::path::PathBuf)> =
        vec![("system_prompt", cfg.system_prompt.clone())];
    files.extend(
        cfg.prompt_rules
            .iter()
            .map(|rel| ("prompt_rules", rel.clone())),
    );
    if cfg.context.enabled {
        files.push(("context.summary_prompt", cfg.context.summary_prompt.clone()));
    }
    for (setting, rel) in files {
        if !dir.join(&rel).is_file() {
            return invalid(format!(
                "harness.toml: {setting} points to a file that isn't there."
            ));
        }
    }

    let default_model = match &s.model {
        Some(m) if models.contains_key(m) => m.clone(),
        _ => cfg.default_model.clone(),
    };
    if !models.contains_key(&default_model) {
        // The name is left out: a key pasted into default_model would show in it.
        return invalid(
            "harness.toml's default_model names a model that models.toml doesn't define.".into(),
        );
    }
    let default_mode = s
        .mode
        .as_deref()
        .and_then(|m| PermissionMode::from_str(m).ok())
        .or(cfg.permission_mode)
        .unwrap_or(PermissionMode::WorkspaceWrite)
        .as_str()
        .to_string();
    let models = models
        .values()
        .map(|m| ModelInfo {
            name: m.name.clone(),
            provider: match m.provider {
                Provider::OpenAi => "openai",
                Provider::ClaudeCli => "claude_cli",
            }
            .to_string(),
            context_window: m.context_window,
            turn_budget: m.turn_budget,
            can_set_budget: m.provider == Provider::OpenAi,
        })
        .collect();
    ConfigState::Ready {
        dir: dir.display().to_string(),
        models,
        default_model,
        default_mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// Copies the shipped harness config into `dst`, so the tests read the real files.
    fn copy_shipped_config(dst: &Path) {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/config");
        copy_tree(&src, dst);
    }

    fn copy_tree(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dst.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &to);
            } else {
                fs::copy(entry.path(), to).unwrap();
            }
        }
    }

    fn ready(dir: &Path, s: &Settings) -> (Vec<ModelInfo>, String, String) {
        match config_state(dir, s, false) {
            ConfigState::Ready {
                models,
                default_model,
                default_mode,
                ..
            } => (models, default_model, default_mode),
            other => panic!("expected ready, got {other:?}"),
        }
    }

    #[test]
    fn a_folder_without_harness_toml_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let state = config_state(dir.path(), &Settings::default(), false);
        assert_eq!(
            state,
            ConfigState::Missing {
                path: dir.path().display().to_string(),
                from_env: false
            }
        );
    }

    #[test]
    fn the_shipped_config_is_ready_with_its_models_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let (models, default_model, default_mode) = ready(dir.path(), &Settings::default());
        assert_eq!(default_model, "qwen38-27b");
        assert_eq!(default_mode, "workspace-write");
        let names: Vec<&str> = models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "claude-code-haiku",
                "claude-code-opus",
                "gemma4-26b-a4b",
                "qwen38-27b"
            ]
        );
        let qwen = models.iter().find(|m| m.name == "qwen38-27b").unwrap();
        assert_eq!(qwen.provider, "openai");
        assert!(qwen.can_set_budget);
        assert_eq!(qwen.context_window, 65536);
        let claude = models
            .iter()
            .find(|m| m.name == "claude-code-haiku")
            .unwrap();
        assert_eq!(claude.provider, "claude_cli");
        assert!(!claude.can_set_budget, "only openai models take a budget");
    }

    #[test]
    fn the_settings_pick_the_default_model_and_mode() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let s = Settings {
            model: Some("gemma4-26b-a4b".into()),
            mode: Some("read-only".into()),
            ..Settings::default()
        };
        let (_, default_model, default_mode) = ready(dir.path(), &s);
        assert_eq!(default_model, "gemma4-26b-a4b");
        assert_eq!(default_mode, "read-only");
    }

    #[test]
    fn an_unknown_setting_model_or_mode_falls_back_to_the_config() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let s = Settings {
            model: Some("no-such-model".into()),
            mode: Some("sudo".into()),
            ..Settings::default()
        };
        let (_, default_model, default_mode) = ready(dir.path(), &s);
        assert_eq!(default_model, "qwen38-27b");
        assert_eq!(default_mode, "workspace-write");
    }

    #[test]
    fn the_harness_permission_mode_is_used_before_the_built_in_default() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let harness = dir.path().join("harness.toml");
        let text = fs::read_to_string(&harness).unwrap();
        fs::write(
            &harness,
            text.replace(
                "# permission_mode = \"workspace-write\"",
                "permission_mode = \"full-access\"",
            ),
        )
        .unwrap();
        let (_, _, default_mode) = ready(dir.path(), &Settings::default());
        assert_eq!(default_mode, "full-access");
    }

    #[test]
    fn a_missing_prompt_file_is_invalid_and_names_its_setting_not_its_path() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        fs::remove_file(dir.path().join("prompts/cite_sources.md")).unwrap();
        match config_state(dir.path(), &Settings::default(), false) {
            ConfigState::Invalid { message, .. } => {
                assert!(message.contains("prompt_rules"), "{message}");
                assert!(!message.contains("cite_sources.md"), "{message}");
            }
            other => panic!("expected invalid, got {other:?}"),
        }
    }

    #[test]
    fn a_broken_models_toml_is_invalid_and_its_key_is_never_shown() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let broken = "[m]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\nauth = { api_key = \"sk-SECRET-KEY\" \n";
        fs::write(dir.path().join("models.toml"), broken).unwrap();
        match config_state(dir.path(), &Settings::default(), false) {
            ConfigState::Invalid { message, .. } => {
                assert!(
                    message.starts_with("models.toml has a mistake at line 4"),
                    "{message}"
                );
                assert!(
                    !message.contains("sk-SECRET"),
                    "the key must not reach the view"
                );
            }
            other => panic!("expected invalid, got {other:?}"),
        }
    }

    #[test]
    fn a_models_file_with_no_models_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        fs::write(dir.path().join("models.toml"), "").unwrap();
        assert_eq!(
            config_state(dir.path(), &Settings::default(), false),
            ConfigState::Invalid {
                path: dir.path().display().to_string(),
                message: "models.toml defines no models.".into(),
                from_env: false
            }
        );
    }

    #[test]
    fn a_default_model_that_models_toml_does_not_define_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let harness = dir.path().join("harness.toml");
        let text = fs::read_to_string(&harness).unwrap();
        fs::write(
            &harness,
            text.replace(
                "default_model = \"qwen38-27b\"",
                "default_model = \"ghost\"",
            ),
        )
        .unwrap();
        match config_state(dir.path(), &Settings::default(), false) {
            ConfigState::Invalid { message, .. } => {
                assert_eq!(
                    message,
                    "harness.toml's default_model names a model that models.toml doesn't define."
                );
            }
            other => panic!("expected invalid, got {other:?}"),
        }
    }

    #[test]
    fn a_setting_that_names_a_defined_model_makes_the_config_ready_again() {
        let dir = tempfile::tempdir().unwrap();
        copy_shipped_config(dir.path());
        let harness = dir.path().join("harness.toml");
        let text = fs::read_to_string(&harness).unwrap();
        fs::write(
            &harness,
            text.replace(
                "default_model = \"qwen38-27b\"",
                "default_model = \"ghost\"",
            ),
        )
        .unwrap();
        let s = Settings {
            model: Some("gemma4-26b-a4b".into()),
            ..Settings::default()
        };
        let (_, default_model, _) = ready(dir.path(), &s);
        assert_eq!(default_model, "gemma4-26b-a4b");
    }
}
