//! Whether a model answers, before a chat is sent to it. An `openai` model is asked for its model
//! list: any HTTP reply, even a 401 or a 500, counts as answering, since the server is there. A
//! `claude_cli` model answers when its command is on the PATH. Makes no model call.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use lm_model::config::{Auth, ModelConfig, Provider, load_models};
use serde::Serialize;
use ts_rs::TS;
use url::Url;

use crate::error::setup_message;
use crate::links::is_loopback;

/// How long an `openai` model may take to reply before it counts as not answering.
pub const LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ModelCheck {
    pub answers: bool,
    /// One plain sentence for the view. Never contains a key.
    pub detail: String,
}

/// Checks the model `name` from the config folder `dir`. The file is read on a blocking thread.
pub async fn check_named(dir: &Path, name: &str) -> Result<ModelCheck, String> {
    let file = dir.join("models.toml");
    let wanted = name.to_string();
    let cfg = tokio::task::spawn_blocking(move || {
        let models = load_models(&file).map_err(|e| setup_message(&e.to_string()))?;
        models
            .get(&wanted)
            .cloned()
            .ok_or_else(|| format!("models.toml doesn't define {wanted}."))
    })
    .await
    .map_err(|_| "Labmate stopped part way through.".to_string())??;
    Ok(check_model(&cfg).await)
}

pub async fn check_model(cfg: &ModelConfig) -> ModelCheck {
    match cfg.provider {
        Provider::OpenAi => check_http(cfg).await,
        Provider::ClaudeCli => {
            let command = cfg.cli_command.clone();
            tokio::task::spawn_blocking(move || check_cli(&command))
                .await
                .unwrap_or_else(|_| ModelCheck {
                    answers: false,
                    detail: "Labmate stopped part way through.".into(),
                })
        }
    }
}

async fn check_http(cfg: &ModelConfig) -> ModelCheck {
    let Some(shown) = shown_base(&cfg.base_url) else {
        return ModelCheck {
            answers: false,
            detail: format!(
                "The base_url of {} in models.toml isn't a web address.",
                cfg.name
            ),
        };
    };
    let client = match reqwest::Client::builder()
        .timeout(LIMIT)
        .connect_timeout(LIMIT)
        // A redirect would send the request to an address the config does not name.
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(_) => {
            return ModelCheck {
                answers: false,
                detail: "Labmate couldn't set up a connection.".into(),
            };
        }
    };
    let url = format!("{}/models", cfg.base_url.trim_end_matches('/'));
    let mut request = client.get(&url);
    let mut unset_note = String::new();
    match &cfg.auth {
        Auth::ApiKey { value } => request = request.bearer_auth(value),
        Auth::ApiKeyEnv { var } => match std::env::var(var).ok().filter(|v| !v.is_empty()) {
            Some(value) => request = request.bearer_auth(value),
            None => {
                // Named only when it looks like a variable name, so a stray value is never echoed.
                unset_note = if looks_like_variable(var) {
                    format!(" The variable {var} isn't set, so no key was sent.")
                } else {
                    " The variable for the key isn't set, so no key was sent.".to_string()
                };
            }
        },
        Auth::None => {}
    }
    match request.send().await {
        Ok(_) => ModelCheck {
            answers: true,
            detail: format!("Answers at {shown}.{unset_note}"),
        },
        // A key that cannot go in a header is refused before any request is made.
        Err(e) if e.is_builder() => ModelCheck {
            answers: false,
            detail: format!(
                "Labmate can't send the key for {} in models.toml, so its value isn't a valid header.",
                cfg.name
            ),
        },
        Err(_) => ModelCheck {
            answers: false,
            detail: format!(
                "Nothing answers at {shown}.{}{unset_note}",
                tunnel_hint(&cfg.base_url)
            ),
        },
    }
}

fn check_cli(command: &str) -> ModelCheck {
    let path = std::env::var_os("PATH").unwrap_or_default();
    if on_path(&path, command) {
        ModelCheck {
            answers: true,
            detail: format!("Found {command} on your PATH."),
        }
    } else {
        ModelCheck {
            answers: false,
            detail: format!("The {command} command isn't on your PATH."),
        }
    }
}

/// The extra sentence for a model that does not answer: the tunnel is named only for a loopback
/// address, since only then does a tunnel stand in front of it.
pub fn tunnel_hint(base_url: &str) -> &'static str {
    let loopback = Url::parse(base_url)
        .map(|u| is_loopback(&u))
        .unwrap_or(false);
    if loopback { " Is the tunnel up?" } else { "" }
}

/// The address to show: scheme, host, port and path. Anything else in it (a user name, a
/// password, a query, a fragment) is left out. `None` when it is not an http(s) address with a
/// host, since such a value may be a key pasted in by mistake.
fn shown_base(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!(
        "{}://{host}{port}{}",
        url.scheme(),
        url.path().trim_end_matches('/')
    ))
}

/// Whether a name is a plain variable name: letters, digits and underscores, not starting with a
/// digit.
fn looks_like_variable(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// Whether `command` names an executable in one of the folders of `path_var`. A command with a
/// folder in it is checked where it is.
pub fn on_path(path_var: &OsStr, command: &str) -> bool {
    if Path::new(command).components().count() > 1 {
        return is_executable(Path::new(command));
    }
    std::env::split_paths(path_var).any(|dir| is_executable(&dir.join(command)))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
