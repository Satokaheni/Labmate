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
fn tunnel_hint(base_url: &str) -> &'static str {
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

    #[test]
    fn only_a_loopback_address_gets_the_tunnel_hint() {
        assert_eq!(
            tunnel_hint("http://127.0.0.1:18000/v1"),
            " Is the tunnel up?"
        );
        assert_eq!(
            tunnel_hint("http://localhost:8000/v1"),
            " Is the tunnel up?"
        );
        assert_eq!(tunnel_hint("https://api.example.org/v1"), "");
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

    /// Reads a model config's `base_url` from a `models.toml` line, to test what is shown.
    fn with_base(base: &str) -> ModelConfig {
        model(&format!(
            "provider = \"openai\"\nbase_url = \"{base}\"\ncontext_window = 8192"
        ))
    }

    #[tokio::test]
    async fn a_base_url_that_is_not_a_web_address_is_not_shown() {
        // Each of these is what a key pasted on the wrong line, or a credential, looks like.
        for raw in [
            "sk-SECRET-KEY",
            "https://user:sk-SECRET@exa mple.org/v1",
            "user:sk-SECRET@host/v1",
        ] {
            let check = check_model(&with_base(raw)).await;
            assert!(!check.answers, "{raw}");
            assert_eq!(
                check.detail, "The base_url of m in models.toml isn't a web address.",
                "for {raw}"
            );
            assert!(!check.detail.contains("SECRET"), "{}", check.detail);
        }
    }

    #[tokio::test]
    async fn a_web_address_shows_only_scheme_host_port_and_path() {
        let check = check_model(&with_base("http://127.0.0.1:1/v1?key=sk-SECRET#frag")).await;
        assert!(!check.answers);
        assert_eq!(
            check.detail,
            "Nothing answers at http://127.0.0.1:1/v1. Is the tunnel up?"
        );
        assert!(!check.detail.contains("SECRET"));
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("location", "http://127.0.0.1:1/x"),
            )
            .mount(&server)
            .await;
        let check = check_model(&openai(&format!("{}/v1", server.uri()), "")).await;
        assert!(
            check.answers,
            "a 302 is a reply; it is not followed: {}",
            check.detail
        );
    }

    #[tokio::test]
    async fn an_unset_key_variable_is_named_and_the_answer_is_kept() {
        let server = server_answering(200).await;
        let cfg = openai(
            &format!("{}/v1", server.uri()),
            "auth = { api_key_env = \"LABMATE_TEST_UNSET_VAR_XYZ\" }",
        );
        let check = check_model(&cfg).await;
        assert!(check.answers, "the answer is as found");
        assert!(
            check.detail.contains("LABMATE_TEST_UNSET_VAR_XYZ")
                && check.detail.contains("isn't set"),
            "{}",
            check.detail
        );
    }

    #[tokio::test]
    async fn a_key_that_cannot_be_sent_is_said_so_and_never_shown() {
        let server = server_answering(200).await;
        let cfg = openai(
            &format!("{}/v1", server.uri()),
            "auth = { api_key = \"sk-SECRET-LINE\\n\" }",
        );
        let check = check_model(&cfg).await;
        assert!(!check.answers);
        assert!(
            check.detail.contains("can't send the key"),
            "{}",
            check.detail
        );
        assert!(!check.detail.contains("SECRET"), "{}", check.detail);
    }
}
