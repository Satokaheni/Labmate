//! A question whose event could not be stored still reaches a view that attaches later, once and
//! after what the store has, and the view is told it is incomplete.

mod common;

use common::{Collect, Fixture, args, text, tool};
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use serde_json::json;

fn kinds(sink: &Collect) -> Vec<String> {
    sink.all()
        .iter()
        .map(|e| match &e.event {
            UiEvent::ApprovalAsked { call_id, .. } => format!("asked {call_id}"),
            other => serde_json::to_value(other).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string(),
        })
        .collect()
}

async fn run_asking(
    fx: &Fixture,
) -> (
    labmate_app::sessions::Sessions,
    String,
    std::sync::Arc<Collect>,
) {
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo lost"})),
        text("Done."),
    ])
    .await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Ask", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    (sessions, started.conversation, first)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_that_was_never_stored_is_sent_again_on_attach() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    // Writing an approval event fails, as a full disk would make it.
    rusqlite::Connection::open(fx.store())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER no_questions BEFORE INSERT ON events WHEN NEW.kind = 'approval' \
             BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        )
        .unwrap();
    drop(sessions);
    let (sessions, conversation, first) = run_asking(&fx).await;
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;

    let late = Collect::new();
    sessions.attach(&conversation, late.clone()).unwrap();
    late.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "c1"))
        .await;
    let seen = kinds(&late);
    assert_eq!(
        seen.iter().filter(|k| *k == "asked c1").count(),
        1,
        "{seen:?}"
    );
    assert_eq!(
        seen.last().unwrap(),
        "asked c1",
        "after everything stored: {seen:?}"
    );
    assert!(seen.contains(&"incomplete".to_string()), "{seen:?}");
    assert!(
        seen.iter().position(|k| k == "incomplete") < seen.iter().position(|k| k == "asked c1")
    );

    // The resent card works: its answer reaches the run.
    sessions
        .answer(&conversation, "c1", "echo lost", ApprovalAnswer::AllowOnce)
        .await
        .unwrap();
    late.until_closed().await;
    first.until_closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_question_is_shown_once_and_nothing_is_incomplete() {
    let fx = Fixture::new().await;
    let (sessions, conversation, first) = run_asking(&fx).await;
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    let late = Collect::new();
    sessions.attach(&conversation, late.clone()).unwrap();
    late.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "c1"))
        .await;
    sessions
        .answer(&conversation, "c1", "echo lost", ApprovalAnswer::AllowOnce)
        .await
        .unwrap();
    late.until_closed().await;
    first.until_closed().await;
    let seen = kinds(&late);
    assert_eq!(
        seen.iter().filter(|k| *k == "asked c1").count(),
        1,
        "{seen:?}"
    );
    assert!(!seen.contains(&"incomplete".to_string()), "{seen:?}");
}
