//! Tests for `model_check`, kept out of the source file to hold its line limit.

use labmate_app::model_check::*;
use lm_model::config::{ModelConfig, load_models};
use std::ffi::OsStr;
use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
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
        .respond_with(ResponseTemplate::new(302).insert_header("location", "http://127.0.0.1:1/x"))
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
        check.detail.contains("LABMATE_TEST_UNSET_VAR_XYZ") && check.detail.contains("isn't set"),
        "{}",
        check.detail
    );
}

#[tokio::test]
async fn a_key_pasted_into_the_variable_name_is_never_shown() {
    let server = server_answering(200).await;
    for value in [
        "hf_SECRETabc123",
        "gsk_SECRETabc123",
        "rpa_SECRETabc123",
        "ghp_SECRETabc123",
    ] {
        let cfg = openai(
            &format!("{}/v1", server.uri()),
            &format!("auth = {{ api_key_env = \"{value}\" }}"),
        );
        let check = check_model(&cfg).await;
        assert!(!check.detail.contains(value), "{}", check.detail);
        assert!(!check.detail.contains("SECRET"), "{}", check.detail);
    }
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
    assert_eq!(
        check.detail,
        "The key for m can't be sent: it holds a character that isn't allowed, such as a line break."
    );
    assert!(!check.detail.contains("SECRET"), "{}", check.detail);
}
