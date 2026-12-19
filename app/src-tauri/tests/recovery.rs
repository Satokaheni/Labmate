//! Recovery: a slow sink, a sink that falls behind the stream, a sink that goes away, and a
//! second view attaching mid-approval.

mod common;

use std::time::Duration;

use common::{Collect, Fixture, args, is_stored, text, text_in_pieces, tool, untimed};
use labmate_app::sessions::StreamOptions;
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_sink_gets_every_stored_event_once_and_in_order() {
    let fx = Fixture::new().await;
    fx.script(vec![
        tool("c1", "list_dir", json!({"path": "."})),
        tool("c2", "list_dir", json!({"path": "."})),
        tool("c3", "list_dir", json!({"path": "."})),
        text_in_pieces(
            "A long answer, sent in many small pieces so the stream bursts.",
            60,
        ),
    ])
    .await;
    let sessions = fx.sessions_with(StreamOptions { capacity: 4 });
    let sink = Collect::slow(Duration::from_millis(5));
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Many steps", PermissionMode::WorkspaceWrite),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until_closed().await;

    let got: Vec<(String, i64)> = sink
        .all()
        .iter()
        .filter(|e| is_stored(e))
        .map(|e| (e.session.clone(), e.seq.expect("a stored event has a seq")))
        .collect();
    let stored = sessions.view(&started.conversation).unwrap().events;
    let expected: Vec<(String, i64)> = stored
        .iter()
        .map(|e| (e.session.clone(), e.seq.unwrap()))
        .collect();
    assert_eq!(got, expected, "every stored event, once, in stored order");
    let mut unique = got.clone();
    unique.dedup();
    assert_eq!(unique.len(), got.len(), "no event was sent twice");

    // The answer's text is whole: the deltas it lost are brought back by the stored reply.
    let reply = sink.all().into_iter().find_map(|e| match e.event {
        UiEvent::ModelReply { text, .. } if text.contains("long answer") => Some(text),
        _ => None,
    });
    assert_eq!(
        reply.as_deref(),
        Some("A long answer, sent in many small pieces so the stream bursts.")
    );
    let view_ids: Vec<_> = stored.into_iter().map(untimed).map(|e| e.seq).collect();
    assert_eq!(view_ids.len(), expected.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_mid_approval_shows_the_question_again() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo again"})),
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
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;

    let second = Collect::new();
    sessions
        .attach(&started.conversation, second.clone())
        .unwrap();
    let shown = second
        .until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "c1"))
        .await;
    assert_eq!(shown.turn, 1);

    sessions
        .answer(
            &started.conversation,
            "c1",
            "echo again",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    second.until_closed().await;
    first.until_closed().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sink_that_says_the_view_is_gone_is_dropped_and_the_run_finishes() {
    let fx = Fixture::new().await;
    // The last reply is held, so the run is still going when a second view attaches.
    fx.script(vec![
        tool("c1", "list_dir", json!({"path": "."})),
        text("Finished anyway.").set_delay(Duration::from_millis(500)),
    ])
    .await;
    let sessions = fx.sessions();
    let gone = Collect::refusing();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Carry on", PermissionMode::WorkspaceWrite),
            gone.clone(),
        )
        .await
        .unwrap();
    let other = Collect::new();
    sessions
        .attach(&started.conversation, other.clone())
        .unwrap();
    other.until_closed().await;

    assert_eq!(
        gone.calls.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the pump stopped sending after the sink said it was gone"
    );
    let view = sessions.view(&started.conversation).unwrap();
    assert!(
        view.events
            .iter()
            .any(|e| matches!(&e.event, UiEvent::Ended { status, .. } if status == "done"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_attach_after_an_unsaved_turn_shows_the_new_turn() {
    // Turn 2's number is already taken by a session left behind unsaved (as after a crash).
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        text("One."),
        tool("new", "shell", json!({"command": "echo new"})),
        text("Done."),
    ])
    .await;
    let sessions = fx.sessions();
    let one = Collect::new();
    let first = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "OLD goal", PermissionMode::WorkspaceWrite),
            one.clone(),
        )
        .await
        .unwrap();
    one.until_closed().await;
    let store = lm_store::Store::open(&fx.store()).unwrap();
    let conv = lm_store::ConversationId(first.conversation.clone());
    let left = store
        .new_session(&conv, 2, "OLD goal", "mock", "x")
        .unwrap();
    store.append(&left, lm_store::EventKind::Goal, json!({"goal": "OLD goal", "workspace": fx.ws().display().to_string(), "model": "mock", "permission_mode": "workspace-write"})).unwrap();
    drop(store);

    let second = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(
                Some(first.conversation.clone()),
                &fx.ws(),
                "NEW goal",
                PermissionMode::WorkspaceWrite,
            ),
            second.clone(),
        )
        .await
        .unwrap();
    assert_eq!(started.turn, 2);
    second
        .until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "new"))
        .await;

    let late = Collect::new();
    sessions.attach(&first.conversation, late.clone()).unwrap();
    late.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "new"))
        .await;
    let goals: Vec<String> = late
        .all()
        .iter()
        .filter_map(|e| match &e.event {
            UiEvent::TurnStarted { goal, .. } => Some(goal.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        goals,
        vec!["NEW goal".to_string()],
        "the attached view shows the running turn only"
    );
    sessions
        .answer(
            &first.conversation,
            "new",
            "echo new",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    late.until_closed().await;
    second.until_closed().await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_pump_that_lags_before_its_first_event_still_starts_the_run() {
    // Capacity 1: the pump is behind before it has seen the run's first event.
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo x"})),
        text("Done."),
    ])
    .await;
    for round in 0..5 {
        let sessions = fx.sessions_with(StreamOptions { capacity: 1 });
        let sink = Collect::new();
        let started = tokio::time::timeout(
            Duration::from_secs(30),
            sessions.start(
                &fx.config(),
                args(None, &fx.ws(), "Quick", PermissionMode::WorkspaceWrite),
                sink.clone(),
            ),
        )
        .await
        .unwrap_or_else(|_| panic!("round {round}: start did not return"));
        started.unwrap_or_else(|e| panic!("round {round}: the run started, but start said {e}"));
        sessions.stop_all(Duration::from_secs(30)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_catch_up_is_retried_before_the_next_event_is_sent() {
    // The store cannot read this run's first event while the view attaches.
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo x"})),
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
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;

    let conn = rusqlite::Connection::open(fx.store()).unwrap();
    let good: String = conn
        .query_row("SELECT payload FROM events WHERE seq = 1", [], |r| r.get(0))
        .unwrap();
    conn.execute("UPDATE events SET payload = 'x' WHERE seq = 1", [])
        .unwrap();
    let late = Collect::new();
    sessions
        .attach(&started.conversation, late.clone())
        .unwrap();
    // Let the attached pump make its first read while the store is still broken.
    tokio::time::sleep(Duration::from_millis(300)).await;
    conn.execute("UPDATE events SET payload = ?1 WHERE seq = 1", [&good])
        .unwrap();

    sessions
        .answer(
            &started.conversation,
            "c1",
            "echo x",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    late.until_closed().await;
    let want: Vec<i64> = sessions
        .view(&started.conversation)
        .unwrap()
        .events
        .iter()
        .filter_map(|e| e.seq)
        .collect();
    let got: Vec<i64> = late
        .all()
        .iter()
        .filter(|e| is_stored(e))
        .filter_map(|e| e.seq)
        .collect();
    assert_eq!(
        got, want,
        "the attached view has every stored event, in order"
    );
    assert!(
        !late
            .all()
            .iter()
            .any(|e| serde_json::to_value(&e.event).unwrap()["type"] == "incomplete")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_catch_up_that_never_recovers_says_so_before_closing() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo x"})),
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
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;

    let conn = rusqlite::Connection::open(fx.store()).unwrap();
    conn.execute("UPDATE events SET payload = 'x' WHERE seq = 1", [])
        .unwrap();
    let late = Collect::new();
    sessions
        .attach(&started.conversation, late.clone())
        .unwrap();
    sessions
        .answer(
            &started.conversation,
            "c1",
            "echo x",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    late.until_closed().await;

    let kinds: Vec<String> = late
        .all()
        .iter()
        .map(|e| {
            serde_json::to_value(&e.event).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    // The marker sits at the hole, before the events that came after it; the close is last.
    let n = kinds.len();
    assert_eq!(
        kinds.iter().filter(|k| *k == "incomplete").count(),
        1,
        "got {kinds:?}"
    );
    assert!(kinds[n - 1] == "run_closed", "got {kinds:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_with_an_unreadable_turn_shows_it_and_the_rest() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One."), text("Two.")]).await;
    let sessions = fx.sessions();
    let one = Collect::new();
    let first = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Turn one", PermissionMode::WorkspaceWrite),
            one.clone(),
        )
        .await
        .unwrap();
    one.until_closed().await;
    let two = Collect::new();
    sessions
        .start(
            &fx.config(),
            args(
                Some(first.conversation.clone()),
                &fx.ws(),
                "Turn two",
                PermissionMode::WorkspaceWrite,
            ),
            two.clone(),
        )
        .await
        .unwrap();
    two.until_closed().await;

    let conn = rusqlite::Connection::open(fx.store()).unwrap();
    conn.execute("UPDATE events SET payload = 'x' WHERE seq = 1 AND session_id = (SELECT id FROM sessions WHERE turn = 1)", []).unwrap();
    let view = sessions.view(&first.conversation).unwrap();
    let kinds: Vec<String> = view
        .events
        .iter()
        .map(|e| {
            serde_json::to_value(&e.event).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert!(
        kinds.contains(&"incomplete".to_string()),
        "turn one is marked unreadable: {kinds:?}"
    );
    assert!(
        view.events
            .iter()
            .any(|e| matches!(&e.event, UiEvent::TurnStarted { goal, .. } if goal == "Turn two")),
        "turn two still opens"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_attached_sink_gets_each_stored_event_exactly_once() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo x"})),
        text("Done."),
    ])
    .await;
    let sessions = fx.sessions();
    let first = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(None, &fx.ws(), "Once", PermissionMode::WorkspaceWrite),
            first.clone(),
        )
        .await
        .unwrap();
    first
        .until(|e| matches!(e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    let late = Collect::new();
    sessions
        .attach(&started.conversation, late.clone())
        .unwrap();
    sessions
        .answer(
            &started.conversation,
            "c1",
            "echo x",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    late.until_closed().await;
    let seqs: Vec<i64> = late
        .all()
        .iter()
        .filter(|e| is_stored(e))
        .filter_map(|e| e.seq)
        .collect();
    assert!(!seqs.is_empty());
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "each seq once, in order: {seqs:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_catch_up_that_keeps_failing_gives_up_and_the_run_goes_on_live() {
    // The store stays unreadable for this view. After about three seconds of failed tries the view
    // is told it is incomplete, once, and goes on live: the next question still shows. This takes
    // real time (about 3 s), since the store reads run on blocking threads.
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        tool("c1", "shell", json!({"command": "echo x"})),
        tool("c2", "shell", json!({"command": "echo y"})),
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
    first
        .until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "c1"))
        .await;

    let conn = rusqlite::Connection::open(fx.store()).unwrap();
    conn.execute("UPDATE events SET payload = 'x' WHERE seq = 1", [])
        .unwrap();
    let late = Collect::new();
    sessions
        .attach(&started.conversation, late.clone())
        .unwrap();
    sessions
        .answer(
            &started.conversation,
            "c1",
            "echo x",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();

    late.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { call_id, .. } if call_id == "c2"))
        .await;
    let incomplete = late
        .all()
        .iter()
        .filter(|e| matches!(e.event, UiEvent::Incomplete))
        .count();
    assert_eq!(incomplete, 1, "the view says it is incomplete, once");

    sessions
        .answer(
            &started.conversation,
            "c2",
            "echo y",
            ApprovalAnswer::AllowOnce,
        )
        .await
        .unwrap();
    late.until_closed().await;
    let incomplete_at_close = late
        .all()
        .iter()
        .filter(|e| matches!(e.event, UiEvent::Incomplete))
        .count();
    assert_eq!(incomplete_at_close, 1, "it is not said again at the close");
}
