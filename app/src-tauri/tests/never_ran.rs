//! A call that never ran says so: its `tool_done` has no facts, where a call that ran, or was cut
//! short while it ran, has facts. One row for each way a call ends, seen live and when the chat
//! is reopened from the store.

mod common;

use std::time::Duration;

use common::{Collect, Fixture, args, sse, text, tool};
use labmate_app::ui_event::{UiEnvelope, UiEvent};
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use serde_json::{Value, json};

/// The `tool_done` of call `c1` as the view gets it.
fn done(events: &[UiEnvelope]) -> Value {
    events
        .iter()
        .map(|e| serde_json::to_value(&e.event).unwrap())
        .find(|v| v["type"] == "tool_done" && v["id"] == "c1")
        .expect("the call has a tool_done")
}

/// What a row expects of the call's facts.
enum Want {
    /// The call never ran: no facts at all.
    Never,
    /// The call ran: there are facts, and these fields hold.
    Ran(Value),
}

/// Checks the live view and the reopened chat against `want`.
async fn check(sessions: &labmate_app::sessions::Sessions, sink: &Collect, id: &str, want: Want) {
    sink.until_closed().await;
    let reopened = sessions.view(id).unwrap().events;
    for (how, events) in [("live", sink.all()), ("reopened", reopened)] {
        let done = done(&events);
        match &want {
            Want::Never => assert!(done["facts"].is_null(), "{how}: {done}"),
            Want::Ran(fields) => {
                assert!(done["facts"].is_object(), "{how}: no facts: {done}");
                for (k, v) in fields.as_object().unwrap() {
                    assert_eq!(&done["facts"][k], v, "{how}: {k} in {done}");
                }
            }
        }
    }
}

async fn start(
    fx: &Fixture,
    mode: PermissionMode,
    sink: &std::sync::Arc<Collect>,
) -> (labmate_app::sessions::Sessions, String) {
    let sessions = fx.sessions();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Do it", mode),
            sink.clone(),
        )
        .await
        .unwrap();
    (sessions, started.conversation)
}

fn shell(command: &str) -> wiremock::ResponseTemplate {
    tool("c1", "shell", json!({ "command": command }))
}

async fn setup(tools: &[&str], extra: &str, replies: Vec<wiremock::ResponseTemplate>) -> Fixture {
    let fx = Fixture::new().await;
    fx.write_harness(tools);
    if !extra.is_empty() {
        let path = fx.config().join("harness.toml");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(path, format!("{extra}\n{text}")).unwrap();
    }
    fx.script(replies).await;
    fx
}

const TOOLS: [&str; 3] = ["write_file", "list_dir", "shell"];

#[tokio::test(flavor = "multi_thread")]
async fn a_command_the_user_refuses_never_ran() {
    let fx = setup(&TOOLS, "", vec![shell("rm -rf build"), text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::WorkspaceWrite, &sink).await;
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    sessions
        .answer(&id, "c1", "rm -rf build", ApprovalAnswer::Reject)
        .await
        .unwrap();
    check(&sessions, &sink, &id, Want::Never).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_the_mode_refuses_never_ran() {
    let call = tool("c1", "write_file", json!({"path": "a.txt", "content": "x"}));
    let fx = setup(&TOOLS, "", vec![call, text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::ReadOnly, &sink).await;
    check(&sessions, &sink, &id, Want::Never).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_a_guard_refuses_never_ran() {
    // The file exists and the model has not read it, so read-before-edit refuses the write.
    let call = tool(
        "c1",
        "write_file",
        json!({"path": "old.txt", "content": "x"}),
    );
    let fx = setup(&TOOLS, "", vec![call, text("Ok.")]).await;
    std::fs::write(fx.ws().join("old.txt"), "old").unwrap();
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    check(&sessions, &sink, &id, Want::Never).await;
    assert_eq!(
        std::fs::read_to_string(fx.ws().join("old.txt")).unwrap(),
        "old"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_cancelled_while_its_question_was_open_never_ran() {
    let fx = setup(&TOOLS, "", vec![shell("echo hi"), text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::WorkspaceWrite, &sink).await;
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    assert!(sessions.stop(&id));
    check(&sessions, &sink, &id, Want::Never).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_with_bad_arguments_never_ran() {
    let call = sse(&[
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function",
        "function":{"name":"shell","arguments":"{oops"}}]},"finish_reason":"tool_calls"}],
        "usage":{"prompt_tokens":10,"completion_tokens":3}}),
    ]);
    let fx = setup(&TOOLS, "", vec![call, text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    check(&sessions, &sink, &id, Want::Never).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_call_without_a_command_never_ran() {
    // The arguments are JSON and the gate lets the call through, so the tool itself refuses it.
    let fx = setup(
        &TOOLS,
        "",
        vec![tool("c1", "shell", json!({})), text("Ok.")],
    )
    .await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    check(&sessions, &sink, &id, Want::Never).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_tool_never_ran() {
    let call = tool("c1", "no_such_tool", json!({}));
    let fx = setup(&TOOLS, "", vec![call, text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    check(&sessions, &sink, &id, Want::Never).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_ran_has_facts() {
    let fx = setup(&TOOLS, "", vec![shell("exit 3"), text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    let want = Want::Ran(json!({"exit_code": 3, "timed_out": false}));
    check(&sessions, &sink, &id, want).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_cancelled_while_it_ran_has_facts() {
    let fx = setup(&TOOLS, "", vec![shell("sleep 30"), text("Ok.")]).await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    sink.until(|e| matches!(e.event, UiEvent::ToolStarted { .. }))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(sessions.stop(&id));
    let want = Want::Ran(json!({"exit_code": null, "timed_out": false}));
    check(&sessions, &sink, &id, want).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_timed_out_has_facts() {
    let fx = setup(
        &TOOLS,
        "shell_timeout_s = 1",
        vec![shell("sleep 30"), text("Ok.")],
    )
    .await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    check(&sessions, &sink, &id, Want::Ran(json!({"timed_out": true}))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_cut_off_by_the_run_deadline_has_facts() {
    let fx = setup(
        &TOOLS,
        "deadline_s = 1",
        vec![shell("sleep 30"), text("Ok.")],
    )
    .await;
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    let want = Want::Ran(json!({"exit_code": null, "timed_out": false}));
    check(&sessions, &sink, &id, want).await;
    let preview = done(&sessions.view(&id).unwrap().events)["preview"].clone();
    assert!(
        preview.as_str().unwrap().contains("run deadline"),
        "{preview}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_that_ignores_the_stop_has_facts() {
    // `grep` never looks at its cancel. Many links to one big file keep it busy for seconds
    // without the disk space, so the loop gives up on it after its grace time and writes
    // "interrupted: the run was cancelled".
    let fx = setup(
        &["write_file", "list_dir", "grep"],
        "",
        vec![
            tool(
                "c1",
                "grep",
                json!({"pattern": "(?i)[a-z]+ing\\s+\\d{3}zz"}),
            ),
            text("Ok."),
        ],
    )
    .await;
    let big = fx.ws().join("big.txt");
    std::fs::write(
        &big,
        "the quick brown fox is jumping over 12 lazy dogs\n".repeat(80_000),
    )
    .unwrap();
    for i in 0..1500 {
        std::fs::hard_link(&big, fx.ws().join(format!("link{i}.txt"))).unwrap();
    }
    let sink = Collect::new();
    let (sessions, id) = start(&fx, PermissionMode::FullAccess, &sink).await;
    sink.until(|e| matches!(e.event, UiEvent::ToolStarted { .. }))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(sessions.stop(&id), "the search was still running");
    check(&sessions, &sink, &id, Want::Ran(json!({}))).await;
    let preview = done(&sessions.view(&id).unwrap().events)["preview"].clone();
    assert!(
        preview.as_str().unwrap().contains("run was cancelled"),
        "{preview}"
    );
}
