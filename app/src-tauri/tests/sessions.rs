//! Starting, continuing, stopping and reading chats.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Collect, Fixture, args, is_stored, text, tool, untimed};
use labmate_app::error::AppError;
use labmate_app::pump::Sink;
use labmate_app::sessions::Sessions;
use labmate_app::ui_event::{UiEnvelope, UiEvent};
use lm_core::permissions::PermissionMode;
use lm_store::Store;
use tokio::sync::mpsc;

fn ends_with(events: &[UiEnvelope], status: &str) -> bool {
    events
        .iter()
        .any(|e| matches!(&e.event, UiEvent::Ended { status: s, .. } if s == status))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_goal_runs_and_reopens_the_same() {
    let fx = Fixture::new().await;
    fx.script(vec![
        tool("c1", "list_dir", serde_json::json!({"path": "."})),
        text("Hello there."),
    ])
    .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Say hi", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until_closed().await;

    let live: Vec<UiEnvelope> = sink
        .all()
        .into_iter()
        .filter(is_stored)
        .map(untimed)
        .collect();
    let view = sessions.view(&started.conversation).unwrap();
    let reopened: Vec<UiEnvelope> = view.events.into_iter().map(untimed).collect();
    assert!(!live.is_empty());
    assert_eq!(reopened, live);
    assert_eq!(view.blocked_reason, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_message_continues_the_history() {
    let fx = Fixture::new().await;
    fx.script(vec![text("First answer."), text("Second answer.")])
        .await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "First goal", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first.until_closed().await;

    let second = Collect::new();
    sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation.clone()),
                &fx.ws(),
                "Second goal",
                PermissionMode::WorkspaceWrite,
            ),
            second.clone(),
        )
        .await
        .unwrap();
    second.until_closed().await;

    let requests = fx.requests().await;
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].contains("First goal"),
        "the second request carries the first turn"
    );
    assert!(requests[1].contains("First answer."));
    assert!(requests[1].contains("Second goal"));
    let info = sessions
        .list()
        .unwrap()
        .into_iter()
        .find(|c| c.id == started.conversation)
        .unwrap();
    assert_eq!(info.turns, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edited_config_applies_to_the_next_message() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One."), text("Two.")]).await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Goal one", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first.until_closed().await;
    assert!(!fx.requests().await[0].contains("\"name\":\"shell\""));

    fx.write_harness(&["write_file", "list_dir", "shell"]);
    let second = Collect::new();
    sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation),
                &fx.ws(),
                "Goal two",
                PermissionMode::WorkspaceWrite,
            ),
            second.clone(),
        )
        .await
        .unwrap();
    second.until_closed().await;

    let requests = fx.requests().await;
    assert!(
        requests[1].contains("\"name\":\"shell\""),
        "the next message sees the edited tools"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_the_run_as_cancelled() {
    let fx = Fixture::new().await;
    fx.script(vec![text("Never seen.").set_delay(Duration::from_secs(20))])
        .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Slow goal", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ModelCall { .. }))
        .await;

    assert!(sessions.stop(&started.conversation));
    let closed = sink.until_closed().await;
    assert!(matches!(closed.event, UiEvent::RunClosed { saved: true }));
    let view = sessions.view(&started.conversation).unwrap();
    assert!(ends_with(&view.events, "cancelled"));
    assert!(sessions.running().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_conversations_run_at_once() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.respond_with(|req: &wiremock::Request| {
        let body = String::from_utf8_lossy(&req.body).into_owned();
        if body.contains("\"role\":\"tool\"") {
            text("Done.")
        } else if body.contains("alpha goal") {
            tool(
                "call-a",
                "shell",
                serde_json::json!({"command": "echo alpha"}),
            )
        } else {
            tool(
                "call-b",
                "shell",
                serde_json::json!({"command": "echo beta"}),
            )
        }
    })
    .await;
    let sessions = fx.sessions();
    let a = Collect::new();
    let b = Collect::new();
    let alpha = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "alpha goal", PermissionMode::WorkspaceWrite),
            a.clone(),
        )
        .await
        .unwrap();
    let beta = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "beta goal", PermissionMode::WorkspaceWrite),
            b.clone(),
        )
        .await
        .unwrap();

    // Both are waiting for an answer at the same time.
    a.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    b.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    assert_eq!(sessions.running().len(), 2);

    let once = lm_core::permissions::ApprovalAnswer::AllowOnce;
    sessions
        .answer(&alpha.conversation, "call-a", "echo alpha", once)
        .await
        .unwrap();
    sessions
        .answer(&beta.conversation, "call-b", "echo beta", once)
        .await
        .unwrap();
    a.until_closed().await;
    b.until_closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_start_on_a_running_conversation_is_refused() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", serde_json::json!({"command": "echo hi"})),
        text("Done."),
    ])
    .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Hold", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;

    let refused = sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation.clone()),
                &fx.ws(),
                "Again",
                PermissionMode::WorkspaceWrite,
            ),
            Collect::new(),
        )
        .await;
    assert!(
        matches!(refused, Err(AppError::AlreadyRunning)),
        "got {refused:?}"
    );

    sessions.stop(&started.conversation);
    sink.until_closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_send_right_after_run_closed_starts() {
    let fx = Fixture::new().await;
    fx.script(vec![text("First."), text("Second.")]).await;
    let sessions = fx.sessions();

    // The first sink asks for the next message as soon as it hears RunClosed.
    let (tx, mut closed) = mpsc::unbounded_channel::<()>();
    struct OnClosed(mpsc::UnboundedSender<()>, Arc<Collect>);
    impl Sink for OnClosed {
        fn send(&self, batch: Vec<UiEnvelope>) -> bool {
            if batch
                .iter()
                .any(|e| matches!(e.event, UiEvent::RunClosed { .. }))
            {
                let _ = self.0.send(());
            }
            self.1.send(batch)
        }
    }
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "One", PermissionMode::WorkspaceWrite),
            Arc::new(OnClosed(tx, first.clone())),
        )
        .await
        .unwrap();
    closed.recv().await.expect("the first run closed");

    let second = Collect::new();
    sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation),
                &fx.ws(),
                "Two",
                PermissionMode::WorkspaceWrite,
            ),
            second.clone(),
        )
        .await
        .expect("a send right after RunClosed is not refused");
    second.until_closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_moved_on_elsewhere_closes_unsaved() {
    let fx = Fixture::new().await;
    fx.script(vec![
        text("First."),
        text("Second.").set_delay(Duration::from_secs(2)),
    ])
    .await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "One", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first.until_closed().await;

    let second = Collect::new();
    sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation.clone()),
                &fx.ws(),
                "Two",
                PermissionMode::WorkspaceWrite,
            ),
            second.clone(),
        )
        .await
        .unwrap();
    second
        .until(|e| matches!(e.event, UiEvent::ModelCall { .. }))
        .await;

    // Another writer continues the chat while this turn is still in its model call.
    let store = Store::open(&fx.store()).unwrap();
    let id = lm_store::ConversationId(started.conversation.clone());
    let other = store.new_session(&id, 2, "elsewhere", "mock", "x").unwrap();
    assert!(
        store
            .finish_turn(
                &other,
                "done",
                &id,
                1,
                "mock",
                "{\"format\":1,\"messages\":[]}"
            )
            .unwrap()
    );

    let closed = second.until_closed().await;
    assert!(matches!(closed.event, UiEvent::RunClosed { saved: false }));
    let info = sessions
        .list()
        .unwrap()
        .into_iter()
        .find(|c| c.id == started.conversation)
        .unwrap();
    assert_eq!(info.turns, 2, "the other writer's turn is the one saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_workspace_still_opens_but_will_not_start() {
    let fx = Fixture::new().await;
    fx.script(vec![text("Once.")]).await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "One", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first.until_closed().await;

    std::fs::remove_dir_all(fx.ws()).unwrap();
    let view = sessions.view(&started.conversation).unwrap();
    assert!(!view.info.workspace_exists);
    assert!(!sessions.list().unwrap()[0].workspace_exists);

    let refused = sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation),
                &fx.ws(),
                "Two",
                PermissionMode::WorkspaceWrite,
            ),
            Collect::new(),
        )
        .await;
    match refused {
        Err(e @ AppError::FolderMissing(_)) => {
            assert!(
                e.to_string().contains(&fx.ws().display().to_string()),
                "the message names the folder: {e}"
            );
        }
        other => panic!("expected FolderMissing, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_without_history_cannot_continue() {
    let fx = Fixture::new().await;
    fx.script(vec![text("Once.")]).await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "One", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first.until_closed().await;

    // What a chat recorded before conversations were saved looks like: turns, no history.
    let conn = rusqlite::Connection::open(fx.store()).unwrap();
    conn.execute(
        "UPDATE conversations SET history = NULL WHERE id = ?1",
        [&started.conversation],
    )
    .unwrap();

    let view = sessions.view(&started.conversation).unwrap();
    assert_eq!(
        view.blocked_reason.as_deref(),
        Some(
            "This chat was recorded before conversations were saved. You can read it, but not continue it."
        )
    );
    let refused = sessions
        .start(
            &fx.config(),
            args(
                Some(started.conversation),
                &fx.ws(),
                "Two",
                PermissionMode::WorkspaceWrite,
            ),
            Collect::new(),
        )
        .await;
    assert!(
        matches!(refused, Err(AppError::NoHistory)),
        "got {refused:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_while_running_is_refused() {
    let fx = Fixture::new().await;
    fx.script(vec![text("Late.").set_delay(Duration::from_secs(2))])
        .await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Slow", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(e.event, UiEvent::ModelCall { .. }))
        .await;

    assert!(matches!(
        sessions.delete(&started.conversation),
        Err(AppError::DeleteWhileRunning)
    ));
    sink.until_closed().await;
    sessions.delete(&started.conversation).unwrap();
    assert!(sessions.list().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_and_reads_keep_their_order() {
    let fx = Fixture::new().await;
    fx.script(vec![text("A."), text("B.")]).await;
    let sessions: Sessions = fx.sessions();
    let one = Collect::new();
    let first = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Older chat", PermissionMode::WorkspaceWrite),
            one.clone(),
        )
        .await
        .unwrap();
    one.until_closed().await;
    let two = Collect::new();
    let second = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Newer chat", PermissionMode::WorkspaceWrite),
            two.clone(),
        )
        .await
        .unwrap();
    two.until_closed().await;

    let list = sessions.list().unwrap();
    assert_eq!(list[0].id, second.conversation, "newest first");
    sessions.rename(&first.conversation, "Renamed").unwrap();
    let titles: Vec<String> = sessions
        .list()
        .unwrap()
        .into_iter()
        .map(|c| c.title)
        .collect();
    assert!(titles.contains(&"Renamed".to_string()));
    assert!(matches!(
        sessions.rename("nope", "x"),
        Err(AppError::NotFound(_))
    ));
}
