//! The fixtures the UI is built and tested against. Each one must deserialize as the envelope
//! type the Rust side sends, so the fixtures cannot drift from the types.

use std::collections::VecDeque;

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

/// Every fixture is a run the harness could write: stored events count up by one, each reply
/// comes before its calls, calls start and finish in order, streamed text is the reply's, and
/// the end counts the calls that started.
#[test]
fn every_fixture_is_a_run_the_harness_could_write() {
    for (name, text) in ALL {
        check_run(name, &parse(name, text));
    }
}

fn check_run(name: &str, events: &[UiEnvelope]) {
    let mut last_seq: Option<i64> = None;
    // The calls of the last reply that have not started yet, in order.
    let mut pending: VecDeque<String> = VecDeque::new();
    // Calls started and not yet done.
    let mut open: Vec<String> = Vec::new();
    let mut started = 0u32;
    let mut ended_calls: Option<u32> = None;
    // The deltas since the last model call or restart.
    let (mut text, mut reasoning, mut answer) = (String::new(), String::new(), String::new());
    let mut streamed = false;

    for e in events {
        if let Some(seq) = e.seq {
            if let Some(prev) = last_seq {
                assert_eq!(seq, prev + 1, "{name}: stored seq rises by one");
            }
            last_seq = Some(seq);
        }
        match &e.event {
            UiEvent::ModelCall { .. } => {
                (text, reasoning, answer) = (String::new(), String::new(), String::new());
                streamed = false;
            }
            UiEvent::Restarted => {
                (text, reasoning, answer) = (String::new(), String::new(), String::new());
                streamed = false;
            }
            UiEvent::TextDelta { text: t } => {
                text.push_str(t);
                streamed = true;
            }
            UiEvent::ReasoningDelta { text: t } => {
                reasoning.push_str(t);
                streamed = true;
            }
            UiEvent::AnswerDelta { text: t } => {
                answer.push_str(t);
                streamed = true;
            }
            UiEvent::ModelReply {
                text: reply_text,
                reasoning: reply_reasoning,
                answer: reply_answer,
                calls,
                ..
            } => {
                if streamed {
                    assert_eq!(
                        text, *reply_text,
                        "{name}: streamed text is the reply's text"
                    );
                    assert_eq!(
                        reasoning,
                        reply_reasoning.clone().unwrap_or_default(),
                        "{name}: streamed reasoning is the reply's reasoning"
                    );
                    assert_eq!(
                        answer,
                        reply_answer.clone().unwrap_or_default(),
                        "{name}: streamed answer is the reply's answer"
                    );
                }
                (text, reasoning, answer) = (String::new(), String::new(), String::new());
                streamed = false;
                pending = calls.iter().map(|c| c.id.clone()).collect();
            }
            UiEvent::ToolStarted { id, .. } => {
                assert_eq!(
                    pending.pop_front().as_deref(),
                    Some(id.as_str()),
                    "{name}: a call starts in the order its reply made it"
                );
                started += 1;
                open.push(id.clone());
            }
            UiEvent::ToolDone {
                id,
                chars,
                preview,
                cut,
                ..
            } => {
                let at = open.iter().position(|o| o == id);
                assert!(
                    at.is_some(),
                    "{name}: tool_done {id} matches a started call"
                );
                open.remove(at.unwrap());
                if !cut {
                    assert_eq!(
                        *chars,
                        preview.chars().count() as u64,
                        "{name}: an uncut result's chars is its preview's length"
                    );
                }
            }
            UiEvent::Ended { tool_calls, .. } => ended_calls = Some(*tool_calls),
            _ => {}
        }
    }
    if let Some(n) = ended_calls {
        assert_eq!(
            n, started,
            "{name}: ended.tool_calls counts the calls started"
        );
    }
}
