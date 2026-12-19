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
    let sessions = fx.sessions_with(StreamOptions {
        capacity: 4,
        ..StreamOptions::default()
    });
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
        .answer(&started.conversation, "c1", ApprovalAnswer::AllowOnce)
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
