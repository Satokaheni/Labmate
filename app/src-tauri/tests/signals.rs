//! A real signal ends a run the way quitting does: the agent's command is gone and the turn is
//! saved as cancelled. The window isn't started: the handler is the app's own `react`, with a
//! stopper that does what the app's does (`stop_all`) and records that it would exit. One test,
//! because signal handlers are shared by the whole process.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::{Collect, Fixture, args, text, tool};
use labmate_app::quit::STOP_LIMIT;
use labmate_app::sessions::Sessions;
use labmate_app::signals::{Stopper, listen, react};
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::PermissionMode;
use serde_json::json;

struct Stop {
    sessions: Sessions,
    exited: Arc<AtomicBool>,
}

impl Stopper for Stop {
    fn stop_then_exit(&self) {
        let (sessions, exited) = (self.sessions.clone(), self.exited.clone());
        tokio::spawn(async move {
            sessions.stop_all(STOP_LIMIT).await;
            exited.store(true, Ordering::SeqCst);
        });
    }
    fn exit_now(&self) {}
}

fn alive(marker: &str) -> bool {
    let out = std::process::Command::new("pgrep")
        .args(["-f", &format!("^sleep {marker}$")])
        .output()
        .unwrap();
    // Anchored: a bare number matches unrelated processes.
    !String::from_utf8_lossy(&out.stdout).trim().is_empty()
}

/// Runs a turn with a long `sleep`, sends it `signal`, and checks the outcome.
async fn one(signal: &str, marker: &str) {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": format!("sleep {marker}")})),
        text("Ok."),
    ])
    .await;
    let sessions = fx.sessions();
    let exited = Arc::new(AtomicBool::new(false));
    let handler = tokio::spawn(react(
        listen().unwrap(),
        Arc::new(Stop {
            sessions: sessions.clone(),
            exited: exited.clone(),
        }),
    ));
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Wait", PermissionMode::FullAccess),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ToolStarted { .. }))
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(alive(marker), "the command is running before the signal");

    let sent = std::process::Command::new("kill")
        .args([signal, &std::process::id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());

    common::wait_until(|| exited.load(Ordering::SeqCst)).await;
    handler.abort();
    // A killed process may take a moment to be reaped.
    let mut tries = 0;
    while alive(marker) && tries < 40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        tries += 1;
    }
    assert!(!alive(marker), "{signal}: the command is gone");
    let events = sessions.view(&started.conversation).unwrap().events;
    let ended = events
        .iter()
        .find_map(|e| match &e.event {
            UiEvent::Ended { status, .. } => Some(status.clone()),
            _ => None,
        })
        .expect("the turn ended");
    assert_eq!(ended, "cancelled", "{signal}: saved as cancelled");
    assert_eq!(
        sessions.view(&started.conversation).unwrap().unsaved,
        Vec::<String>::new(),
        "{signal}: and it counts as saved"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sigterm_and_sigint_stop_the_run_and_its_command() {
    one("-TERM", "31137").await;
    one("-INT", "31138").await;
    one("-HUP", "31139").await;
}
