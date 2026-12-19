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

/// Checks the model `name` from the config folder `dir`.
pub async fn check_named(dir: &Path, name: &str) -> Result<ModelCheck, String> {
    let models =
        load_models(&dir.join("models.toml")).map_err(|e| setup_message(&e.to_string()))?;
    let cfg = models
        .get(name)
        .ok_or_else(|| format!("models.toml doesn't define {name}."))?;
    Ok(check_model(cfg).await)
}

pub async fn check_model(cfg: &ModelConfig) -> ModelCheck {
    match cfg.provider {
        Provider::OpenAi => check_http(cfg).await,
        Provider::ClaudeCli => check_cli(&cfg.cli_command),
    }
}

async fn check_http(cfg: &ModelConfig) -> ModelCheck {
    let Some(shown) = display_base(&cfg.base_url) else {
        return ModelCheck {
            answers: false,
            detail: format!(
                "The base address {} isn't a valid web address.",
                cfg.base_url
            ),
        };
    };
    let client = match reqwest::Client::builder()
        .timeout(LIMIT)
        .connect_timeout(LIMIT)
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
    if let Auth::ApiKey { value } = &cfg.auth {
        request = request.bearer_auth(value);
    } else if let Auth::ApiKeyEnv { var } = &cfg.auth
        && let Some(value) = std::env::var(var).ok().filter(|v| !v.is_empty())
    {
        request = request.bearer_auth(value);
    }
    match request.send().await {
        Ok(_) => ModelCheck {
            answers: true,
            detail: format!("Answers at {shown}."),
        },
        Err(_) => {
            let tunnel = Url::parse(&cfg.base_url)
                .map(|u| is_loopback(&u))
                .unwrap_or(false);
            let hint = if tunnel { " Is the tunnel up?" } else { "" };
            ModelCheck {
                answers: false,
                detail: format!("Nothing answers at {shown}.{hint}"),
            }
        }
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

/// The base address without any user name or password, for showing.
fn display_base(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    let _ = url.set_username("");
    let _ = url.set_password(None);
    Some(url.to_string().trim_end_matches('/').to_string())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// A model config as `models.toml` would give it.
    fn model(toml_body: &str) -> ModelConfig {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("models.toml");
        fs::write(&file, format!("[m]\n{toml_body}\n")).unwrap();
        load_models(&file).unwrap().remove("m").unwrap()
    }

    fn openai(base: &str, auth: &str) -> ModelConfig {
        model(&format!(
            "provider = \"openai\"\nbase_url = \"{base}\"\ncontext_window = 8192\n{auth}"
        ))
    }

    async fn server_answering(status: u16) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(status))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn a_200_answers() {
        let server = server_answering(200).await;
        let cfg = openai(&format!("{}/v1", server.uri()), "");
        assert!(check_model(&cfg).await.answers);
    }

    #[tokio::test]
    async fn a_401_and_a_500_also_count_as_answering() {
        for status in [401, 500] {
            let server = server_answering(status).await;
            let cfg = openai(&format!("{}/v1", server.uri()), "");
            let check = check_model(&cfg).await;
            assert!(check.answers, "status {status}: {}", check.detail);
            assert!(check.detail.starts_with("Answers at "), "{}", check.detail);
        }
    }

    #[tokio::test]
    async fn a_closed_port_says_nothing_answers_and_mentions_the_tunnel() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let base = format!("http://127.0.0.1:{port}/v1");
        let check = check_model(&openai(&base, "")).await;
        assert!(!check.answers);
        assert_eq!(
            check.detail,
            format!("Nothing answers at http://127.0.0.1:{port}/v1. Is the tunnel up?")
        );
    }

    #[tokio::test]
    async fn a_remote_host_that_does_not_answer_gets_no_tunnel_hint() {
        // Reserved TEST-NET address: nothing answers, and it is not loopback.
        let check = check_model(&openai("http://192.0.2.1:9/v1", "")).await;
        assert!(!check.answers);
        assert_eq!(check.detail, "Nothing answers at http://192.0.2.1:9/v1.");
    }

    #[tokio::test]
    async fn a_server_that_never_replies_is_cut_off_at_two_seconds() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(30)))
            .mount(&server)
            .await;
        let started = std::time::Instant::now();
        let check = check_model(&openai(&format!("{}/v1", server.uri()), "")).await;
        let took = started.elapsed();
        assert!(!check.answers);
        assert!(took < Duration::from_secs(3), "took {took:?}");
    }

    #[tokio::test]
    async fn the_key_is_sent_but_never_shown() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(wiremock::matchers::header(
                "authorization",
                "Bearer sk-SECRET-123",
            ))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        let cfg = openai(
            &format!("{}/v1", server.uri()),
            "auth = { api_key = \"sk-SECRET-123\" }",
        );
        let check = check_model(&cfg).await;
        assert!(check.answers, "the auth header reached the server");
        assert!(!check.detail.contains("sk-SECRET"));
    }

    #[tokio::test]
    async fn a_base_address_with_a_password_shows_without_it() {
        let check = check_model(&openai("http://user:pw-SECRET@127.0.0.1:1/v1", "")).await;
        assert!(!check.detail.contains("pw-SECRET"), "{}", check.detail);
    }

    #[test]
    fn an_executable_on_the_path_is_found_and_a_plain_file_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("claude");
        fs::write(&exe, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        let plain = dir.path().join("notes");
        fs::write(&plain, "text").unwrap();
        fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert!(on_path(&path, "claude"));
        assert!(!on_path(&path, "notes"));
        assert!(!on_path(&path, "absent"));
        assert!(!on_path(OsStr::new(""), "claude"));
    }

    #[tokio::test]
    async fn a_claude_model_whose_command_is_missing_says_so() {
        let cfg = model(
            "provider = \"claude_cli\"\ncli_command = \"/nonexistent-labmate-test/claude\"\neffort = \"low\"\ncontext_window = 8192",
        );
        let check = check_model(&cfg).await;
        assert!(!check.answers);
        assert_eq!(
            check.detail,
            "The /nonexistent-labmate-test/claude command isn't on your PATH."
        );
    }

    #[tokio::test]
    async fn an_unknown_model_name_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("models.toml"), "").unwrap();
        assert!(check_named(dir.path(), "nope").await.is_err());
    }
}
