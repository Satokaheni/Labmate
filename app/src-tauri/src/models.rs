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
#[path = "models_tests.rs"]
mod tests;
