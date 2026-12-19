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

#[tokio::test(flavor = "multi_thread")]
async fn a_store_that_cannot_be_opened_names_its_path_and_shows_no_raw_text() {
    // The store path is a folder, so SQLite cannot open it.
    let dir = tempfile::tempdir().unwrap();
    let err = match labmate_app::sessions::Sessions::open(dir.path()) {
        Ok(_) => panic!("a folder cannot be opened as the store"),
        Err(e) => e,
    };
    let msg = err.to_string();
    assert!(
        msg.contains(&dir.path().display().to_string()),
        "the path is named: {msg}"
    );
    assert!(
        msg.contains("Check that the folder exists"),
        "it says what to do: {msg}"
    );
    assert!(
        !msg.to_lowercase().contains("sqlite"),
        "no raw SQLite text: {msg}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_cannot_be_deleted_while_labmate_closes() {
    let fx = Fixture::new().await;
    fx.script(vec![common::text("One.")]).await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "One", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until_closed().await;
    assert_eq!(
        sessions.stop_all(std::time::Duration::from_secs(30)).await,
        0
    );
    let Err(err) = sessions.delete(&started.conversation) else {
        panic!("refused while closing")
    };
    assert!(matches!(err, AppError::ClosingDelete), "got {err:?}");
    assert_eq!(
        err.to_string(),
        "Labmate is closing, so this chat can't be deleted now."
    );
}

#[test]
fn a_store_from_a_newer_labmate_says_to_update_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.db");
    drop(lm_store::Store::open(&path).unwrap());
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let err = match labmate_app::sessions::Sessions::open(&path) {
        Ok(_) => panic!("a newer store is refused"),
        Err(e) => e,
    };
    assert_eq!(
        err.to_string(),
        "This store was written by a newer Labmate. Update the app to open it."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_that_cannot_be_saved_names_the_store_and_hides_the_cause() {
    // A trigger makes every new chat's insert fail, with a message that must not reach the screen.
    let fx = Fixture::new().await;
    fx.script(vec![common::text("Done.")]).await;
    let sessions = fx.sessions();
    let conn = rusqlite::Connection::open(fx.store()).unwrap();
    conn.execute(
        "CREATE TRIGGER no_conv BEFORE INSERT ON conversations BEGIN SELECT RAISE(ABORT, 'PROBE-CAUSE'); END",
        [],
    )
    .unwrap();
    let Err(err) = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "x", PermissionMode::WorkspaceWrite),
            Collect::new(),
        )
        .await
    else {
        panic!("the chat cannot be saved")
    };
    let shown = err.to_string();
    assert!(shown.contains(&fx.store().display().to_string()), "{shown}");
    assert!(shown.contains("Check that the folder exists"), "{shown}");
    assert!(!shown.contains("PROBE-CAUSE"), "{shown}");
}
