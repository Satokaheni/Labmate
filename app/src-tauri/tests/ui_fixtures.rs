//! The fixtures the UI is built and tested against. Each one must deserialize as the envelope
//! type the Rust side sends, so the fixtures cannot drift from the types.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;

use labmate_app::ui_event::{UiEnvelope, UiEvent};
use serde_json::Value;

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

/// The typed reader drops fields it does not know, so a fixture could carry a field the app never
/// sends and still pass. Every field of every fixture event must be one its type has.
#[test]
fn every_fixture_event_has_only_the_fields_its_type_has() {
    for (name, text) in ALL {
        let raw: Vec<Value> = serde_json::from_str(text).unwrap();
        let typed = parse(name, text);
        assert_eq!(raw.len(), typed.len(), "{name}: one envelope per entry");
        for (r, t) in raw.iter().zip(&typed) {
            let want = serde_json::to_value(&t.event).unwrap();
            let want = want.as_object().unwrap();
            let got = r["event"].as_object().unwrap();
            for field in got.keys() {
                assert!(
                    want.contains_key(field),
                    "{name}: a {} event has a field {field:?} its type does not have",
                    r["event"]["type"]
                );
            }
        }
    }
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
            assert!(
                answer.contains("error sending request for url"),
                "answer: {answer}"
            );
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

/// Every fixture is a run the harness could write: a run starts with its goal, stored events
/// count up by one, each model call comes before its reply, a reply comes before its calls, calls
/// start and finish in order, an approval is answered before its call finishes, no call is open
/// or waiting at a model call or at a finished run's end, streamed text is the reply's, drafted
/// calls are the reply's, and the end counts the calls that started.
#[test]
fn every_fixture_is_a_run_the_harness_could_write() {
    for (name, text) in ALL {
        check_run(name, &parse(name, text));
    }
}

/// Removing any single stored event from the stream fails the rules, even with the stored
/// sequence renumbered, so the rules catch the gap themselves rather than the numbering.
#[test]
fn removing_any_stored_event_from_the_stream_fails_the_rules() {
    let events = parse("stream.json", STREAM);
    let stored: Vec<usize> = (0..events.len())
        .filter(|&i| events[i].seq.is_some())
        .collect();
    assert!(!stored.is_empty());
    for &i in &stored {
        let mut less = events.clone();
        less.remove(i);
        renumber(&mut less);
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            check_run("stream.json without one stored event", &less)
        }));
        assert!(
            outcome.is_err(),
            "removing stored event {i} ({:?}) should break the rules",
            events[i].event
        );
    }
}

fn renumber(events: &mut [UiEnvelope]) {
    let mut seq = 0;
    for e in events.iter_mut().filter(|e| e.seq.is_some()) {
        seq += 1;
        e.seq = Some(seq);
    }
}

fn check_run(name: &str, events: &[UiEnvelope]) {
    let stored: Vec<&UiEvent> = events
        .iter()
        .filter(|e| e.seq.is_some())
        .map(|e| &e.event)
        .collect();
    assert!(
        matches!(stored.first(), Some(UiEvent::TurnStarted { .. })),
        "{name}: a run starts with its goal"
    );
    let mut last_seq: Option<i64> = None;
    // The calls of the last reply that have not started yet, in order.
    let mut pending: VecDeque<String> = VecDeque::new();
    // Calls started and not yet done.
    let mut open: Vec<String> = Vec::new();
    // Calls whose approval was asked and not yet answered.
    let mut waiting: Vec<String> = Vec::new();
    // Whether a model call is open, waiting for its reply.
    let mut in_call = false;
    // Names drafted since the last model call or restart, in arrival order.
    let mut drafted: Vec<String> = Vec::new();
    let mut started = 0u32;
    // The tool of each call that started, by id.
    let mut tools: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut ended: Option<(String, u32)> = None;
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
                assert!(
                    pending.is_empty() && open.is_empty() && waiting.is_empty(),
                    "{name}: no call is open or waiting at a model call"
                );
                in_call = true;
                (text, reasoning, answer) = (String::new(), String::new(), String::new());
                streamed = false;
                drafted.clear();
            }
            UiEvent::Restarted => {
                (text, reasoning, answer) = (String::new(), String::new(), String::new());
                streamed = false;
                drafted.clear();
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
            UiEvent::CallDrafted {
                name: drafted_name, ..
            } => drafted.push(drafted_name.clone()),
            UiEvent::ModelReply {
                text: reply_text,
                reasoning: reply_reasoning,
                answer: reply_answer,
                calls,
                ..
            } => {
                assert!(in_call, "{name}: a model call comes before its reply");
                in_call = false;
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
                if !drafted.is_empty() {
                    let names: Vec<String> = calls.iter().map(|c| c.name.clone()).collect();
                    assert_eq!(
                        drafted, names,
                        "{name}: drafted names are the reply's calls"
                    );
                }
                (text, reasoning, answer) = (String::new(), String::new(), String::new());
                streamed = false;
                drafted.clear();
                pending = calls.iter().map(|c| c.id.clone()).collect();
            }
            UiEvent::ToolStarted { id, call } => {
                tools.insert(id.clone(), call.name.clone());
                assert_eq!(
                    pending.pop_front().as_deref(),
                    Some(id.as_str()),
                    "{name}: a call starts in the order its reply made it"
                );
                started += 1;
                open.push(id.clone());
            }
            UiEvent::ApprovalAsked { call_id, .. } => waiting.push(call_id.clone()),
            UiEvent::ApprovalAnswered { call_id, .. } => {
                let at = waiting.iter().position(|w| w == call_id);
                assert!(
                    at.is_some(),
                    "{name}: an approval is answered after it is asked"
                );
                waiting.remove(at.unwrap());
            }
            UiEvent::ToolDone {
                id,
                chars,
                preview,
                cut,
                ok,
                facts,
                ..
            } => {
                // A call that ran and succeeded has metadata only for these tools; the others
                // give the harness nothing, so their facts are missing.
                if *ok {
                    let tool = tools.get(id).map_or("", String::as_str);
                    let reports = [
                        "write_file",
                        "edit_file",
                        "read_symbol",
                        "web_search",
                        "shell",
                        "run_tests",
                    ];
                    assert_eq!(
                        facts.is_some(),
                        reports.contains(&tool),
                        "{name}: facts of a successful {tool} call {id}"
                    );
                }
                assert!(
                    !waiting.contains(id),
                    "{name}: a call finishes after its approval"
                );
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
            UiEvent::Ended {
                status, tool_calls, ..
            } => {
                if status == "done" {
                    assert!(
                        pending.is_empty() && open.is_empty() && waiting.is_empty(),
                        "{name}: no call is open or waiting when a run is done"
                    );
                }
                ended = Some((status.clone(), *tool_calls));
            }
            _ => {}
        }
    }
    if waiting.is_empty() {
        assert!(
            matches!(stored.last(), Some(UiEvent::Ended { .. })),
            "{name}: a run that is not waiting ends with its end event"
        );
    }
    if let Some((_, n)) = ended {
        assert_eq!(
            n, started,
            "{name}: ended.tool_calls counts the calls started"
        );
    }
}

/// In the hand-written files a reply's elapsed time is the time from its model call to the reply,
/// on the events' own clock. (The recordings keep the model's own timing, so they are not checked.)
#[test]
fn hand_written_replies_take_their_elapsed_time_from_the_clock() {
    for (name, text) in [
        ("approval.json", APPROVAL),
        ("blocked.json", BLOCKED),
        ("model_error.json", MODEL_ERROR),
        ("stream.json", STREAM),
    ] {
        let mut call_at: Option<f64> = None;
        for e in parse(name, text) {
            match e.event {
                UiEvent::ModelCall { .. } => call_at = Some(e.at),
                UiEvent::ModelReply { elapsed_ms, .. } => {
                    let from_clock =
                        (e.at - call_at.expect("a reply follows a model call")) * 1000.0;
                    assert!(
                        (from_clock - elapsed_ms as f64).abs() <= 1.0,
                        "{name}: elapsed_ms {elapsed_ms} but the clock says {from_clock:.0}"
                    );
                }
                _ => {}
            }
        }
    }
}
