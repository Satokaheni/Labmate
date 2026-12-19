//! Approvals: allow once, reject, always allow, stop while waiting, and an answer that comes too late.

mod common;

use common::{Collect, Fixture, args, text, tool};
use labmate_app::error::AppError;
use labmate_app::sessions::StreamOptions;
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use serde_json::json;

fn shell(id: &str, command: &str) -> wiremock::ResponseTemplate {
    tool(id, "shell", json!({ "command": command }))
}

fn asked_call_ids(sink: &Collect) -> Vec<String> {
    sink.all()
        .into_iter()
        .filter_map(|e| match e.event {
            UiEvent::ApprovalAsked { call_id, .. } => Some(call_id),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn allow_once_runs_the_command() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![shell("c1", "echo hi-there"), text("Done.")])
        .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Echo", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    let asked = sink
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    assert!(
        matches!(asked.event, UiEvent::ApprovalAsked { ref command, .. } if command == "echo hi-there")
    );

    sessions
        .answer(&started.conversation, "c1", ApprovalAnswer::AllowOnce)
        .await
        .unwrap();
    sink.until_closed().await;

    let done = sink.all().into_iter().find_map(|e| match e.event {
        UiEvent::ToolDone { ok, preview, .. } => Some((ok, preview)),
        _ => None,
    });
    let (ok, preview) = done.expect("the command ran");
    assert!(ok);
    assert!(
        preview.contains("hi-there"),
        "the output shows the command ran: {preview}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reject_tells_the_model() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![shell("c1", "echo nope"), text("Understood.")])
        .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Echo", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    sessions
        .answer(&started.conversation, "c1", ApprovalAnswer::Reject)
        .await
        .unwrap();
    sink.until_closed().await;

    let requests = fx.requests().await;
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].contains("the user rejected this `shell` call"),
        "the model is told: {}",
        requests[1]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn always_covers_the_next_cargo_call_and_after_reopening() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        shell("c1", "cargo --version"),
        shell("c2", "cargo --version"),
        text("First done."),
        shell("c3", "cargo --version"),
        text("Second done."),
    ])
    .await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Build", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    sessions
        .answer(&started.conversation, "c1", ApprovalAnswer::AlwaysAllow)
        .await
        .unwrap();
    first.until_closed().await;
    assert_eq!(
        asked_call_ids(&first),
        vec!["c1".to_string()],
        "the second cargo call was not asked about"
    );

    // Reopened with a fresh store handle: the answer is read back from the saved events.
    let reopened = fx.sessions();
    let second = Collect::new();
    reopened
        .start(
            &fx.config(),
            args(
                Some(started.conversation),
                &fx.ws(),
                "Build again",
                PermissionMode::WorkspaceWrite,
            ),
            second.clone(),
        )
        .await
        .unwrap();
    second.until_closed().await;
    assert!(
        asked_call_ids(&second).is_empty(),
        "cargo stays allowed after reopening"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_while_waiting_ends_the_run() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![shell("c1", "echo never")]).await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Wait", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;

    assert!(sessions.stop(&started.conversation));
    sink.until_closed().await;
    let answered = sink.all().into_iter().find_map(|e| match e.event {
        UiEvent::ApprovalAnswered { answer, .. } => Some(answer),
        _ => None,
    });
    assert_eq!(answered.as_deref(), Some("cancelled"));
    let view = sessions.view(&started.conversation).unwrap();
    assert!(
        view.events
            .iter()
            .any(|e| matches!(&e.event, UiEvent::Ended { status, .. } if status == "cancelled"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_to_a_closed_question_is_an_error() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![shell("c1", "echo once"), text("Done.")])
        .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Once", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    sessions
        .answer(&started.conversation, "c1", ApprovalAnswer::AllowOnce)
        .await
        .unwrap();
    sink.until_closed().await;

    let late = sessions
        .answer(&started.conversation, "c1", ApprovalAnswer::AllowOnce)
        .await;
    assert!(
        matches!(late, Err(AppError::NotRunning)),
        "the run is over: {late:?}"
    );
    let nothing = sessions
        .answer(
            &started.conversation,
            "no-such-call",
            ApprovalAnswer::Reject,
        )
        .await;
    assert!(matches!(nothing, Err(AppError::NotRunning)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_panics_still_closes() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![shell("c1", "echo boom"), text("Fine.")])
        .await;
    let sessions = fx.sessions_with(StreamOptions {
        panic_on_approval: true,
        ..StreamOptions::default()
    });
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Panic", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    let closed = sink.until_closed().await;
    assert!(matches!(closed.event, UiEvent::RunClosed { saved: false }));
    assert!(
        sessions.running().is_empty(),
        "the slot is freed after a panic"
    );

    // The chat is free again: the next message starts.
    let again = Collect::new();
    let plain = sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation.clone()),
                &fx.ws(),
                "Again",
                PermissionMode::FullAccess,
            ),
            again.clone(),
        )
        .await;
    assert!(
        plain.is_ok(),
        "a chat whose run panicked can be sent to again"
    );
    again.until_closed().await;
}
