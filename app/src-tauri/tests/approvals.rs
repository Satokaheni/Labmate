//! Approvals: allow once, reject, always allow, stop while waiting, and an answer that comes too late.

mod common;

use common::{Collect, Fixture, args, sse, text, tool, wait_until};
use labmate_app::error::AppError;
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use serde_json::json;
use std::time::Duration;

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
        .answer(
            &started.conversation,
            "c1",
            "echo hi-there",
            ApprovalAnswer::AllowOnce,
        )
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
        .answer(
            &started.conversation,
            "c1",
            "echo nope",
            ApprovalAnswer::Reject,
        )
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
        .answer(
            &started.conversation,
            "c1",
            "cargo --version",
            ApprovalAnswer::AlwaysAllow,
        )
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
        .answer(
            &started.conversation,
            "c1",
            "echo once",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    sink.until_closed().await;

    let late = sessions
        .answer(
            &started.conversation,
            "c1",
            "echo once",
            ApprovalAnswer::AllowOnce,
        )
        .await;
    assert!(
        matches!(late, Err(AppError::NotRunning)),
        "the run is over: {late:?}"
    );
    let nothing = sessions
        .answer(
            &started.conversation,
            "no-such-call",
            "echo x",
            ApprovalAnswer::Reject,
        )
        .await;
    assert!(matches!(nothing, Err(AppError::NotRunning)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_card_is_refused_and_its_command_never_runs() {
    // The model reuses one call id for two commands. A click on the first card, and a second
    // click that still carries the first card's command, must not approve the second command.
    for id in ["", "call_0"] {
        for delay_ms in [60u64, 120, 200] {
            let fx = Fixture::new().await;
            fx.write_harness(&["write_file", "list_dir", "shell"]);
            fx.script(vec![
                shell(id, "echo first"),
                shell(id, "touch second-ran"),
                text("Done."),
            ])
            .await;
            let sessions = fx.sessions();
            let sink = Collect::new();
            let started = sessions
                .start(
                    &fx.config(),
                    args(None, &fx.ws(), "Twice", PermissionMode::WorkspaceWrite),
                    sink.clone(),
                )
                .await
                .unwrap();
            sink.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, command, .. } if call_id == id && command == "echo first"))
                .await;
            sessions
                .answer(
                    &started.conversation,
                    id,
                    "echo first",
                    ApprovalAnswer::AllowOnce,
                )
                .await
                .unwrap();
            // The stale second click lands this long after the first.
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let stale = sessions
                .answer(
                    &started.conversation,
                    id,
                    "echo first",
                    ApprovalAnswer::AllowOnce,
                )
                .await;
            assert!(
                matches!(
                    stale,
                    Err(AppError::NoQuestion) | Err(AppError::CardChanged)
                ),
                "id {id:?} at {delay_ms} ms: the stale click is refused, got {stale:?}"
            );
            // Wait for the second question to open, then the stale click is refused by its command.
            wait_until(|| asked_call_ids(&sink).len() == 2).await;
            let stale_open = sessions
                .answer(
                    &started.conversation,
                    id,
                    "echo first",
                    ApprovalAnswer::AllowOnce,
                )
                .await;
            assert!(
                matches!(stale_open, Err(AppError::CardChanged)),
                "id {id:?}: a stale card is refused once the second question is open, got {stale_open:?}"
            );
            assert!(
                !fx.ws().join("second-ran").exists(),
                "id {id:?}: the second command did not run"
            );
            sessions
                .answer(
                    &started.conversation,
                    id,
                    "touch second-ran",
                    ApprovalAnswer::Reject,
                )
                .await
                .unwrap();
            sink.until_closed().await;
            assert!(
                !fx.ws().join("second-ran").exists(),
                "id {id:?}: the second command was rejected, not run"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_early_answer_waits_for_its_question() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        shell("c1", "echo early").set_delay(Duration::from_millis(300)),
        text("Done."),
    ])
    .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Early", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sessions
        .answer(
            &started.conversation,
            "c1",
            "echo early",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .expect("an answer sent before the question opens is kept");
    sink.until_closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_for_a_call_never_asked_is_no_question() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![shell("c1", "echo x")]).await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Ask", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    let nope = sessions
        .answer(
            &started.conversation,
            "never-asked",
            "echo x",
            ApprovalAnswer::AllowOnce,
        )
        .await;
    assert!(matches!(nope, Err(AppError::NoQuestion)), "got {nope:?}");
    sessions.stop_all(Duration::from_secs(30)).await;
}

/// One reply with two shell calls under one id, the shape a model can send.
fn two_shell_calls(id: &str, first: &str, second: &str) -> wiremock::ResponseTemplate {
    sse(&[json!({"choices":[{"delta":{"tool_calls":[
        {"index":0,"id":id,"type":"function","function":{"name":"shell","arguments":json!({"command":first}).to_string()}},
        {"index":1,"id":id,"type":"function","function":{"name":"shell","arguments":json!({"command":second}).to_string()}}]},
        "finish_reason":"tool_calls"}],
        "usage":{"prompt_tokens":10,"completion_tokens":3}})])
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_click_on_two_calls_in_one_reply_never_runs_the_second() {
    for id in ["", "call_0"] {
        for gap in [0u64, 60, 200] {
            let fx = Fixture::new().await;
            fx.write_harness(&["write_file", "list_dir", "shell"]);
            fx.script(vec![
                two_shell_calls(id, "echo first", "touch second-ran"),
                text("Done."),
            ])
            .await;
            let sessions = fx.sessions();
            let sink = Collect::new();
            let started = sessions
                .start(
                    &fx.config(),
                    args(None, &fx.ws(), "Twice", PermissionMode::WorkspaceWrite),
                    sink.clone(),
                )
                .await
                .unwrap();
            sink.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, command, .. } if call_id == id && command == "echo first"))
                .await;
            sessions
                .answer(
                    &started.conversation,
                    id,
                    "echo first",
                    ApprovalAnswer::AllowOnce,
                )
                .await
                .unwrap();
            // The stale click lands this long after the genuine one.
            tokio::time::sleep(Duration::from_millis(gap)).await;
            let stale = sessions
                .answer(
                    &started.conversation,
                    id,
                    "echo first",
                    ApprovalAnswer::AllowOnce,
                )
                .await;
            assert!(
                matches!(
                    stale,
                    Err(AppError::NoQuestion) | Err(AppError::CardChanged)
                ),
                "id {id:?} at {gap} ms: the stale click is refused, got {stale:?}"
            );
            // Once the second card is open, the first card's command still cannot approve it.
            wait_until(|| asked_call_ids(&sink).len() == 2).await;
            let stale_open = sessions
                .answer(
                    &started.conversation,
                    id,
                    "echo first",
                    ApprovalAnswer::AllowOnce,
                )
                .await;
            assert!(
                matches!(stale_open, Err(AppError::CardChanged)),
                "id {id:?}: a stale card is refused once the second is open, got {stale_open:?}"
            );
            assert!(
                !fx.ws().join("second-ran").exists(),
                "id {id:?}: the second command did not run"
            );
            sessions
                .answer(
                    &started.conversation,
                    id,
                    "touch second-ran",
                    ApprovalAnswer::Reject,
                )
                .await
                .unwrap();
            sink.until_closed().await;
            assert!(
                !fx.ws().join("second-ran").exists(),
                "id {id:?}: rejected, so it did not run"
            );
        }
    }
}
