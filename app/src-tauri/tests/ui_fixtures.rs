//! The fixtures the UI is built and tested against. Each one must deserialize as the envelope
//! type the Rust side sends, so the fixtures cannot drift from the types.

use labmate_app::ui_event::{UiEnvelope, UiEvent};

const CLEAN: &str = include_str!("../../ui/src/fixtures/clean.json");
const GUARD: &str = include_str!("../../ui/src/fixtures/guard.json");
const FAILED_TOOL: &str = include_str!("../../ui/src/fixtures/failed-tool.json");
const APPROVAL: &str = include_str!("../../ui/src/fixtures/approval.json");
const BLOCKED: &str = include_str!("../../ui/src/fixtures/blocked.json");
const MODEL_ERROR: &str = include_str!("../../ui/src/fixtures/model_error.json");
const STREAM: &str = include_str!("../../ui/src/fixtures/stream.json");

const ALL: [(&str, &str); 7] = [
    ("clean.json", CLEAN),
    ("guard.json", GUARD),
    ("failed-tool.json", FAILED_TOOL),
    ("approval.json", APPROVAL),
    ("blocked.json", BLOCKED),
    ("model_error.json", MODEL_ERROR),
    ("stream.json", STREAM),
];

fn parse(name: &str, text: &str) -> Vec<UiEnvelope> {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{name} does not parse: {e}"))
}

#[test]
fn every_fixture_deserializes_as_envelopes() {
    for (name, text) in ALL {
        assert!(!parse(name, text).is_empty(), "{name} is empty");
    }
}

#[test]
fn no_fixture_holds_a_personal_or_worktree_path() {
    for (name, text) in ALL {
        assert!(!text.contains("zachstallbohm"), "{name} holds a home path");
        assert!(
            !text.contains(".claude/worktrees"),
            "{name} holds a worktree path"
        );
    }
}

#[test]
fn the_approval_fixture_waits_for_an_answer() {
    let events = parse("approval.json", APPROVAL);
    match &events.last().unwrap().event {
        UiEvent::ApprovalAsked {
            command, covers, ..
        } => {
            assert_eq!(command, "cargo test -p calc");
            assert_eq!(covers.as_deref(), Some("cargo"));
        }
        other => panic!("the approval fixture should end waiting, got {other:?}"),
    }
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.event, UiEvent::Ended { .. }))
    );
}

#[test]
fn the_blocked_fixture_ends_on_a_deadline_budget() {
    let events = parse("blocked.json", BLOCKED);
    assert!(events.iter().any(|e| e.event
        == UiEvent::Budget {
            reason: "deadline".into()
        }));
    match &events.last().unwrap().event {
        UiEvent::Ended { status, .. } => assert_eq!(status, "blocked"),
        other => panic!("expected ended, got {other:?}"),
    }
}

#[test]
fn the_model_error_fixture_ends_with_the_connection_error() {
    let events = parse("model_error.json", MODEL_ERROR);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e.event, UiEvent::ModelReply { .. }))
            .count(),
        1,
        "one reply, then the failed call"
    );
    match &events.last().unwrap().event {
        UiEvent::Ended { status, answer, .. } => {
            assert_eq!(status, "model_error");
            assert!(answer.contains("Connection refused"), "answer: {answer}");
        }
        other => panic!("expected ended, got {other:?}"),
    }
}

#[test]
fn the_stream_fixture_has_deltas_a_restart_and_a_long_markdown_answer() {
    let events = parse("stream.json", STREAM);
    let kinds: Vec<&UiEvent> = events.iter().map(|e| &e.event).collect();

    assert!(
        kinds
            .iter()
            .any(|e| matches!(e, UiEvent::ReasoningDelta { .. }))
    );
    assert!(
        kinds
            .iter()
            .any(|e| matches!(e, UiEvent::CallDrafted { name, .. } if name == "finish"))
    );
    assert!(kinds.iter().any(|e| matches!(e, UiEvent::TextDelta { .. })));
    assert!(kinds.iter().any(|e| matches!(e, UiEvent::Restarted)));

    let answer: String = kinds
        .iter()
        .filter_map(|e| match e {
            UiEvent::AnswerDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        answer.chars().count() >= 1500,
        "answer is {} characters",
        answer.chars().count()
    );
    assert!(
        answer.contains("\n## ") || answer.starts_with("## "),
        "a heading"
    );
    assert!(answer.contains("\n- "), "a list");
    assert!(answer.contains("```python"), "a python block");
    assert!(answer.contains('$'), "inline maths");
    assert!(answer.contains("$$"), "a display maths block");

    // The streamed answer is the one the model reply and the end event carry.
    let final_answer = kinds
        .iter()
        .find_map(|e| match e {
            UiEvent::ModelReply {
                answer: Some(a), ..
            } => Some(a.clone()),
            _ => None,
        })
        .expect("the reply carries its answer");
    assert_eq!(answer, final_answer);
}

#[test]
fn the_stream_fixture_keeps_stored_seq_and_ends_with_run_closed() {
    let events = parse("stream.json", STREAM);
    let stored: Vec<i64> = events.iter().filter_map(|e| e.seq).collect();
    assert!(stored.windows(2).all(|w| w[0] < w[1]), "stored seq rises");
    let live = |e: &UiEvent| {
        matches!(
            e,
            UiEvent::ReasoningDelta { .. }
                | UiEvent::TextDelta { .. }
                | UiEvent::AnswerDelta { .. }
                | UiEvent::CallDrafted { .. }
                | UiEvent::Restarted
                | UiEvent::RunClosed { .. }
        )
    };
    assert!(
        events
            .iter()
            .filter(|e| live(&e.event))
            .all(|e| e.seq.is_none())
    );
    assert_eq!(
        events.last().unwrap().event,
        UiEvent::RunClosed { saved: true }
    );
}
