//! Model configuration (`models.toml`) loading and validation.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{file}: cannot read: {source}")]
    Read {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file}: {source}")]
    Parse {
        file: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("{file}: {message}")]
    Invalid { file: String, message: String },
}

/// File name of `path` for error messages.
pub fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Provider {
    #[serde(rename = "openai")]
    OpenAi,
    #[serde(rename = "claude_cli")]
    ClaudeCli,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    None,
    ApiKey { value: String },
    ApiKeyEnv { var: String },
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Samplers {
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub top_k: Option<u32>,
}

impl Samplers {
    fn is_empty(&self) -> bool {
        self.temperature.is_none() && self.top_p.is_none() && self.top_k.is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelConfig {
    pub name: String,
    pub provider: Provider,
    pub base_url: String,
    pub model_id: String,
    pub auth: Auth,
    pub context_window: u32,
    pub max_tokens: u32,
    pub thinking_field: String,
    pub turn_budget: u32,
    pub min_budget: u32,
    pub effort: Option<String>,
    pub cli_command: String,
    pub cli_model: Option<String>,
    pub samplers: Samplers,
    pub chat_template_kwargs: Option<serde_json::Value>,
    pub max_attempts: u32,
    pub request_timeout_s: u64,
    /// Thinking budget of the context summary call (see `effective_summary_budget`).
    pub summary_budget: u32,
}

impl ModelConfig {
    pub fn effective_budget(&self) -> u32 {
        self.turn_budget.max(self.min_budget)
    }

    /// The context summary call's thinking budget, never below `min_budget`.
    pub fn effective_summary_budget(&self) -> u32 {
        self.summary_budget.max(self.min_budget)
    }

    /// Every setting that shapes a request, as stable text, for recording what was measured.
    /// Secrets are left out: only the kind of auth appears, never a key value or variable name.
    pub fn fingerprint(&self) -> String {
        let auth = match self.auth {
            Auth::None => "none",
            Auth::ApiKey { .. } => "api_key",
            Auth::ApiKeyEnv { .. } => "api_key_env",
        };
        format!(
            "name={:?} provider={:?} base_url={:?} model_id={:?} auth={auth} context_window={} \
             max_tokens={} thinking_field={:?} turn_budget={} min_budget={} effort={:?} \
             cli_command={:?} cli_model={:?} samplers={:?} chat_template_kwargs={} \
             max_attempts={} request_timeout_s={} summary_budget={}",
            self.name,
            self.provider,
            self.base_url,
            self.model_id,
            self.context_window,
            self.max_tokens,
            self.thinking_field,
            self.turn_budget,
            self.min_budget,
            self.effort,
            self.cli_command,
            self.cli_model,
            self.samplers,
            self.chat_template_kwargs
                .as_ref()
                .map_or_else(|| "none".to_string(), ToString::to_string),
            self.max_attempts,
            self.request_timeout_s,
            self.summary_budget,
        )
    }
}

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAuth {
    api_key: Option<String>,
    api_key_env: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModel {
    provider: Provider,
    base_url: Option<String>,
    model_id: Option<String>,
    auth: Option<RawAuth>,
    context_window: u32,
    max_tokens: Option<u32>,
    thinking_field: Option<String>,
    turn_budget: Option<u32>,
    min_budget: Option<u32>,
    effort: Option<String>,
    cli_command: Option<String>,
    cli_model: Option<String>,
    samplers: Option<Samplers>,
    chat_template_kwargs: Option<toml::Value>,
    max_attempts: Option<u32>,
    request_timeout_s: Option<u64>,
    summary_budget: Option<u32>,
}

fn convert(file: &str, name: &str, r: RawModel) -> Result<ModelConfig, ConfigError> {
    let bad = |msg: &str| ConfigError::Invalid {
        file: file.to_string(),
        message: format!("[{name}] {msg}"),
    };
    let auth = match r.auth {
        None => Auth::None,
        Some(RawAuth {
            api_key: Some(value),
            api_key_env: None,
        }) => Auth::ApiKey { value },
        Some(RawAuth {
            api_key: None,
            api_key_env: Some(var),
        }) => Auth::ApiKeyEnv { var },
        Some(_) => return Err(bad("auth must set exactly one of api_key, api_key_env")),
    };
    let samplers = r.samplers.unwrap_or_default();
    let provider = r.provider;
    match provider {
        Provider::OpenAi => {
            if r.base_url.as_deref().is_none_or(str::is_empty) {
                return Err(bad("base_url is required for provider openai"));
            }
            for (key, set) in [
                ("effort", r.effort.is_some()),
                ("cli_command", r.cli_command.is_some()),
                ("cli_model", r.cli_model.is_some()),
            ] {
                if set {
                    return Err(bad(&format!(
                        "{key} is only allowed for provider claude_cli"
                    )));
                }
            }
        }
        Provider::ClaudeCli => {
            if !samplers.is_empty() {
                return Err(bad("samplers are not allowed for provider claude_cli"));
            }
            if !matches!(auth, Auth::None) {
                return Err(bad("auth is not allowed for provider claude_cli"));
            }
            match &r.effort {
                None => return Err(bad("effort is required for provider claude_cli")),
                Some(e) if !EFFORTS.contains(&e.as_str()) => {
                    return Err(bad(&format!(
                        "effort '{e}' is not one of {}",
                        EFFORTS.join(", ")
                    )));
                }
                Some(_) => {}
            }
        }
    }
    let model_id = r.model_id.unwrap_or_else(|| name.to_string());
    let thinking_field = r
        .thinking_field
        .unwrap_or_else(|| "thinking_budget_tokens".into());
    let cli_command = r.cli_command.unwrap_or_else(|| "claude".into());
    let max_tokens = r.max_tokens.unwrap_or(8192);
    let max_attempts = r.max_attempts.unwrap_or(3);
    let request_timeout_s = r.request_timeout_s.unwrap_or(600);
    for (key, empty) in [
        ("model_id", model_id.is_empty()),
        ("thinking_field", thinking_field.is_empty()),
        ("cli_command", cli_command.is_empty()),
    ] {
        if empty {
            return Err(bad(&format!("{key} must not be empty")));
        }
    }
    for (key, zero) in [
        ("max_tokens", max_tokens == 0),
        ("max_attempts", max_attempts == 0),
        ("request_timeout_s", request_timeout_s == 0),
    ] {
        if zero {
            return Err(bad(&format!("{key} must be greater than 0")));
        }
    }
    let chat_template_kwargs = match r.chat_template_kwargs {
        None => None,
        Some(v) => {
            Some(serde_json::to_value(v).map_err(|e| bad(&format!("chat_template_kwargs: {e}")))?)
        }
    };
    Ok(ModelConfig {
        name: name.to_string(),
        provider,
        base_url: r.base_url.unwrap_or_default(),
        model_id,
        auth,
        context_window: r.context_window,
        max_tokens,
        thinking_field,
        turn_budget: r.turn_budget.unwrap_or(0),
        min_budget: r.min_budget.unwrap_or(0),
        effort: r.effort,
        cli_command,
        cli_model: r.cli_model,
        samplers,
        chat_template_kwargs,
        max_attempts,
        request_timeout_s,
        summary_budget: r.summary_budget.unwrap_or(0),
    })
}

pub fn load_models(path: &Path) -> Result<BTreeMap<String, ModelConfig>, ConfigError> {
    let file = file_label(path);
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        file: file.clone(),
        source,
    })?;
    let raw: BTreeMap<String, RawModel> =
        toml::from_str(&text).map_err(|source| ConfigError::Parse {
            file: file.clone(),
            source,
        })?;
    raw.into_iter()
        .map(|(name, r)| convert(&file, &name, r).map(|c| (name, c)))
        .collect()
}
