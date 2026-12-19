//! What a failed start says: plain sentences, never a key, and no chat left behind.

mod common;

use common::{Collect, Fixture, args};
use labmate_app::error::AppError;
use lm_core::permissions::PermissionMode;

const KEY: &str = "sk-FAKE-PROBE-VALUE";

async fn start_error(fx: &Fixture) -> AppError {
    let sessions = fx.sessions();
    let r = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "x", PermissionMode::WorkspaceWrite),
            Collect::new(),
        )
        .await;
    assert!(
        sessions.list().unwrap().is_empty(),
        "a failed start leaves no chat"
    );
    r.expect_err("the start fails")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_in_a_broken_line_is_not_shown() {
    let fx = Fixture::new().await;
    std::fs::write(
        fx.config().join("models.toml"),
        format!("[mock]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\nauth = {{ api_key = \"{KEY}\" \ncontext_window = 8192\n"),
    )
    .unwrap();
    let msg = start_error(&fx).await.to_string();
    assert!(!msg.contains(KEY), "the key is not shown: {msg}");
    assert!(
        msg.starts_with("models.toml has a mistake at line "),
        "plain sentence: {msg}"
    );
    assert!(msg.ends_with('.') && !msg.contains('\n'), "one line: {msg}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_written_as_a_string_is_not_shown() {
    let fx = Fixture::new().await;
    std::fs::write(
        fx.config().join("models.toml"),
        format!("[mock]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\nauth = \"{KEY}\"\ncontext_window = 8192\n"),
    )
    .unwrap();
    let msg = start_error(&fx).await.to_string();
    assert!(!msg.contains(KEY), "the key is not shown: {msg}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mistake_in_harness_toml_names_that_file() {
    let fx = Fixture::new().await;
    std::fs::write(
        fx.config().join("harness.toml"),
        format!("max_iterations = \nkey = \"{KEY}\"\n"),
    )
    .unwrap();
    let msg = start_error(&fx).await.to_string();
    assert!(!msg.contains(KEY), "the key is not shown: {msg}");
    assert!(
        msg.starts_with("harness.toml has a mistake at line "),
        "names the file: {msg}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_model_leaves_no_chat() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    let mut a = args(None, &fx.ws(), "x", PermissionMode::WorkspaceWrite);
    a.model = "nope".into();
    assert!(
        sessions
            .start(&fx.config(), a, Collect::new())
            .await
            .is_err()
    );
    assert!(sessions.list().unwrap().is_empty());
}
