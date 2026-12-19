//! Starts that are still in setup when a stop or a shutdown comes. A FIFO holds the harness
//! config read open, so setup can be stopped mid-way and then finished or failed.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Collect, Fixture, args, text};
use labmate_app::error::AppError;
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::PermissionMode;

const WW: PermissionMode = PermissionMode::WorkspaceWrite;

fn fifo(path: &Path) {
    let _ = std::fs::remove_file(path);
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}

async fn release(path: PathBuf, content: &'static str) {
    tokio::task::spawn_blocking(move || std::fs::write(path, content))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_all_does_not_wait_for_an_existing_chat_whose_start_fails() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One.")]).await;
    let sessions = fx.sessions();
    let one = Collect::new();
    let first = sessions
        .start(&fx.config(), args(None, &fx.ws(), "One", WW), one.clone())
        .await
        .unwrap();
    one.until_closed().await;

    let harness = fx.config().join("harness.toml");
    fifo(&harness);
    let s2 = sessions.clone();
    let (cfg, a) = (
        fx.config(),
        args(Some(first.conversation.clone()), &fx.ws(), "Two", WW),
    );
    let start = tokio::spawn(async move { s2.start(&cfg, a, Collect::new()).await });
    tokio::time::sleep(Duration::from_millis(300)).await; // let setup block on the FIFO
    let s3 = sessions.clone();
    let stop = tokio::spawn(async move { s3.stop_all(Duration::from_secs(30)).await });
    release(harness, "max_iterations = \n").await;

    assert!(matches!(start.await.unwrap(), Err(AppError::Setup(_))));
    assert_eq!(
        stop.await.unwrap(),
        0,
        "nothing is left running once the failed start is gone"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_whose_setup_finishes_after_shutdown_begins_is_refused_and_left_empty() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![text("Late.")]).await;
    let sessions = fx.sessions();
    let harness = fx.config().join("harness.toml");
    let good = std::fs::read_to_string(&harness).unwrap();
    fifo(&harness);

    let s2 = sessions.clone();
    let (cfg, a) = (fx.config(), args(None, &fx.ws(), "New", WW));
    let start = tokio::spawn(async move { s2.start(&cfg, a, Collect::new()).await });
    tokio::time::sleep(Duration::from_millis(200)).await; // let setup block on the FIFO
    let s3 = sessions.clone();
    let stop = tokio::spawn(async move { s3.stop_all(Duration::from_secs(30)).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    release(harness, Box::leak(good.into_boxed_str())).await;

    let refused = start.await.unwrap();
    assert!(
        matches!(refused, Err(AppError::ShuttingDown)),
        "got {refused:?}"
    );
    assert_eq!(stop.await.unwrap(), 0);
    assert!(
        sessions.list().unwrap().is_empty(),
        "the chat's row is removed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_during_setup_ends_the_run_with_no_model_call() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One.")]).await;
    let sessions = fx.sessions();
    let one = Collect::new();
    let first = sessions
        .start(&fx.config(), args(None, &fx.ws(), "One", WW), one.clone())
        .await
        .unwrap();
    one.until_closed().await;

    let harness = fx.config().join("harness.toml");
    let good = std::fs::read_to_string(&harness).unwrap();
    fifo(&harness);
    let s2 = sessions.clone();
    let sink = Collect::new();
    let (cfg, a) = (
        fx.config(),
        args(Some(first.conversation.clone()), &fx.ws(), "Two", WW),
    );
    let k = sink.clone();
    let start = tokio::spawn(async move { s2.start(&cfg, a, k).await });
    tokio::time::sleep(Duration::from_millis(300)).await; // let setup block on the FIFO
    assert!(sessions.stop(&first.conversation));
    release(harness, Box::leak(good.into_boxed_str())).await;

    start.await.unwrap().expect("the start finishes");
    sink.until_closed().await;
    assert_eq!(
        fx.requests().await.len(),
        1,
        "the stopped turn sent no model request"
    );
    let view = sessions.view(&first.conversation).unwrap();
    assert!(
        view.events
            .iter()
            .any(|e| matches!(&e.event, UiEvent::Ended { status, .. } if status == "cancelled"))
    );
}
