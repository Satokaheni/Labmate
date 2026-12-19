//! The live mapper: stored events and model deltas of one run, as the view gets them.

use std::sync::Arc;

use labmate_app::ui_event::{LiveMapper, UiEnvelope, UiEvent};
use lm_core::events::{RunEvent, StoredEvent};
use lm_model::Delta;
use lm_store::{ConversationId, EventKind, SessionId};
use serde_json::{Value, json};

const WS: &str = "/Users/you/ab-fixtures";

fn stored(kind: EventKind, seq: i64, payload: Value) -> RunEvent {
    RunEvent::Stored(Arc::new(StoredEvent {
        conversation: Some(ConversationId("conv-1".into())),
        session: SessionId("sess-1".into()),
        turn: 2,
        seq: Some(seq),
        kind,
        payload,
    }))
}

fn delta(delta: Delta) -> RunEvent {
    RunEvent::Delta {
        session: SessionId("sess-1".into()),
        delta,
    }
}

fn goal() -> RunEvent {
    stored(
        EventKind::Goal,
        1,
        json!({"goal": "Fix it.", "workspace": WS, "model": "m", "permission_mode": "workspace-write"}),
    )
}

fn model_request(seq: i64, purpose: Option<&str>) -> RunEvent {
    let mut payload = json!({"messages": [], "tools": []});
    if let Some(p) = purpose {
        payload["purpose"] = json!(p);
    }
    stored(EventKind::ModelRequest, seq, payload)
}

/// The answer text a delta carries; nothing when the fragment decodes to no new text.
fn text_of(env: Option<UiEnvelope>) -> String {
    match env.map(|e| e.event) {
        Some(UiEvent::AnswerDelta { text }) => text,
        None => String::new(),
        other => panic!("expected answer_delta, got {other:?}"),
    }
}

#[test]
fn a_stored_event_keeps_its_conversation_session_turn_and_seq() {
    let mut m = LiveMapper::default();
    let env = m
        .map(&goal())
        .expect("a stored event with a conversation maps");
    assert_eq!(env.conversation, "conv-1");
    assert_eq!(env.session, "sess-1");
    assert_eq!(env.turn, 2);
    assert_eq!(env.seq, Some(1));
    assert!(env.at > 1.7e9, "at is a unix time, got {}", env.at);
    assert!(matches!(env.event, UiEvent::TurnStarted { .. }));
}

#[test]
fn a_stored_event_without_a_conversation_maps_to_nothing() {
    let mut m = LiveMapper::default();
    let event = RunEvent::Stored(Arc::new(StoredEvent {
        conversation: None,
        session: SessionId("sess-1".into()),
        turn: 1,
        seq: Some(1),
        kind: EventKind::Goal,
        payload: json!({"goal": "x", "workspace": WS}),
    }));
    assert!(m.map(&event).is_none());
}

#[test]
fn deltas_take_their_ids_from_the_last_stored_event_and_have_no_seq() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    let env = m.map(&delta(Delta::Text("Hello".into()))).unwrap();
    assert_eq!(env.conversation, "conv-1");
    assert_eq!(env.session, "sess-1");
    assert_eq!(env.turn, 2);
    assert_eq!(env.seq, None);
    assert_eq!(
        env.event,
        UiEvent::TextDelta {
            text: "Hello".into()
        }
    );
}

#[test]
fn a_delta_before_any_stored_event_maps_to_nothing() {
    let mut m = LiveMapper::default();
    assert!(m.map(&delta(Delta::Text("early".into()))).is_none());
}

#[test]
fn the_finish_call_streams_as_answer_deltas() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    assert!(matches!(
        m.map(&delta(Delta::ToolCallStart {
            index: 0,
            name: "finish".into()
        }))
        .unwrap()
        .event,
        UiEvent::CallDrafted { index: 0, .. }
    ));
    // The fragments split inside a string and inside an escape.
    let fragments = [
        "{\"ans",
        "wer\":\"Hel",
        "lo \\",
        "\"wor",
        "ld\\\"\\n\\u00",
        "e9 done\"}",
    ];
    let mut streamed = String::new();
    for f in fragments {
        streamed.push_str(&text_of(m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: f.into(),
        }))));
    }
    assert_eq!(streamed, "Hello \"world\"\né done");
}

#[test]
fn arguments_of_other_calls_are_not_streamed_as_answer() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    m.map(&delta(Delta::ToolCallStart {
        index: 0,
        name: "write_file".into(),
    }));
    assert!(
        m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "{\"answer\":\"no\"}".into()
        }))
        .is_none()
    );
}

#[test]
fn a_summary_calls_deltas_are_dropped() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, Some("summary")));
    assert!(m.map(&delta(Delta::Text("summary text".into()))).is_none());
    assert!(m.map(&delta(Delta::Reasoning("thinking".into()))).is_none());
    assert!(
        m.map(&delta(Delta::ToolCallStart {
            index: 0,
            name: "finish".into()
        }))
        .is_none()
    );
    assert!(
        m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "{\"answer\":\"x\"}".into()
        }))
        .is_none()
    );

    // The next, non-summary request streams again.
    m.map(&model_request(3, None));
    assert_eq!(
        m.map(&delta(Delta::Text("live".into()))).unwrap().event,
        UiEvent::TextDelta {
            text: "live".into()
        }
    );
}

#[test]
fn a_restart_resets_the_answer_stream() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    m.map(&delta(Delta::ToolCallStart {
        index: 0,
        name: "finish".into(),
    }));
    assert_eq!(
        text_of(m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "{\"answer\":\"old".into()
        }))),
        "old"
    );
    assert_eq!(
        m.map(&delta(Delta::Restart)).unwrap().event,
        UiEvent::Restarted
    );

    m.map(&delta(Delta::ToolCallStart {
        index: 0,
        name: "finish".into(),
    }));
    assert_eq!(
        text_of(m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "{\"answer\":\"new".into()
        }))),
        "new"
    );
}

#[test]
fn the_next_model_request_resets_the_streams() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    m.map(&delta(Delta::ToolCallStart {
        index: 0,
        name: "finish".into(),
    }));
    m.map(&delta(Delta::ToolCallArgs {
        index: 0,
        fragment: "{\"answer\":\"half".into(),
    }));

    // The call never closed; a new model call starts a fresh answer.
    m.map(&model_request(3, None));
    m.map(&delta(Delta::ToolCallStart {
        index: 0,
        name: "finish".into(),
    }));
    assert_eq!(
        text_of(m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "{\"answer\":\"next".into()
        }))),
        "next"
    );
}

#[test]
fn reasoning_and_text_deltas_map_when_non_empty() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    assert_eq!(
        m.map(&delta(Delta::Reasoning("Checking the range.".into())))
            .unwrap()
            .event,
        UiEvent::ReasoningDelta {
            text: "Checking the range.".into()
        }
    );
    assert!(m.map(&delta(Delta::Text(String::new()))).is_none());
}

#[test]
fn close_ends_the_run_with_its_saved_flag() {
    let mut m = LiveMapper::default();
    assert!(m.close(true).is_none(), "no run has started yet");
    m.map(&goal());
    let env = m.close(false).expect("a closed run has a last event");
    assert_eq!(env.event, UiEvent::RunClosed { saved: false });
    assert_eq!(env.conversation, "conv-1");
    assert_eq!(env.seq, None);
}

#[test]
fn only_the_first_finish_call_streams_as_answer() {
    let mut m = LiveMapper::default();
    m.map(&goal());
    m.map(&model_request(2, None));
    m.map(&delta(Delta::ToolCallStart {
        index: 0,
        name: "finish".into(),
    }));
    m.map(&delta(Delta::ToolCallStart {
        index: 1,
        name: "finish".into(),
    }));
    assert_eq!(
        text_of(m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "{\"answer\":\"a".into()
        }))),
        "a"
    );
    assert!(
        m.map(&delta(Delta::ToolCallArgs {
            index: 1,
            fragment: "{\"answer\":\"b\"}".into()
        }))
        .is_none()
    );
    assert_eq!(
        text_of(m.map(&delta(Delta::ToolCallArgs {
            index: 0,
            fragment: "c\"}".into()
        }))),
        "c"
    );
}
