//! The stored-event mapping: one test per kind, with payloads trimmed from real `events.db`
//! files, plus the rules for paths, edits, facts and caps.

use std::path::Path;

use labmate_app::ui_event::{UiEvent, from_stored};
use lm_store::EventKind;
use serde_json::{Value, json};

const WS: &str = "/Users/you/ab-fixtures";

fn stored(kind: EventKind, payload: Value) -> UiEvent {
    from_stored(kind, &payload, Path::new(WS))
}

#[test]
fn a_goal_maps_to_turn_started() {
    let payload = json!({
        "goal": "Generate unit tests for the factorial function.",
        "workspace": WS,
        "model": "qwen38-27b",
        "max_iterations": 40,
        "deadline_s": 580,
        "permission_mode": "full-access",
    });
    match stored(EventKind::Goal, payload) {
        UiEvent::TurnStarted {
            goal,
            workspace,
            model,
            permission_mode,
        } => {
            assert_eq!(goal, "Generate unit tests for the factorial function.");
            // The workspace itself is shown as written.
            assert_eq!(workspace, WS);
            assert_eq!(model, "qwen38-27b");
            assert_eq!(permission_mode, "full-access");
        }
        other => panic!("expected turn_started, got {other:?}"),
    }
}

#[test]
fn a_model_request_never_carries_messages() {
    let big = "x".repeat(1_000_000);
    let payload = json!({
        "messages": [{"role": "user", "content": big}],
        "tools": [{"name": "read_file"}],
    });
    let event = stored(EventKind::ModelRequest, payload);
    assert_eq!(event, UiEvent::ModelCall { summary: false });
    let wire = serde_json::to_string(&event).unwrap();
    assert!(wire.len() < 200, "model_call is {} bytes", wire.len());
}

#[test]
fn a_summary_request_is_marked_by_its_purpose() {
    let payload = json!({"messages": [], "tools": [], "purpose": "summary"});
    assert_eq!(
        stored(EventKind::ModelRequest, payload),
        UiEvent::ModelCall { summary: true }
    );
}

#[test]
fn a_model_response_maps_text_calls_and_usage() {
    let payload = json!({
        "attempts": 1,
        "elapsed_ms": 3932,
        "finish": "ToolCalls",
        "reasoning": null,
        "text": "",
        "tool_calls": [
            {"arguments": "{\"path\":\"/Users/you/ab-fixtures/ab_factorial.py\"}",
             "id": "h1gAlWz8hCbA9o2B3lgesTB27xqNZ1gl", "name": "read_file"},
            {"arguments": "{}", "id": "njdWH8xiF4le87RDhGhPBp4jBi5aHANY", "name": "list_dir"}
        ],
        "usage": {"cached": 1708, "completion": 98, "prompt": 2178, "reasoning": 0}
    });
    match stored(EventKind::ModelResponse, payload) {
        UiEvent::ModelReply {
            summary,
            text,
            reasoning,
            calls,
            answer,
            elapsed_ms,
            prompt_tokens,
            completion_tokens,
            reasoning_tokens,
        } => {
            assert!(!summary);
            assert_eq!(text, "");
            assert_eq!(reasoning, None);
            assert_eq!(answer, None);
            assert_eq!(elapsed_ms, 3932);
            assert_eq!(prompt_tokens, 2178);
            assert_eq!(completion_tokens, 98);
            assert_eq!(reasoning_tokens, 0);
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0].label, "Read");
            assert_eq!(calls[0].detail, "ab_factorial.py");
            assert_eq!(calls[1].label, "Listed");
            assert_eq!(calls[1].detail, ".");
        }
        other => panic!("expected model_reply, got {other:?}"),
    }
}

#[test]
fn a_finish_reply_carries_its_decoded_answer() {
    let args = json!({"answer": "Done.\n\n1. Wrote unit tests (6 tests)."}).to_string();
    let payload = json!({
        "text": "", "reasoning": "   \n ", "finish": "ToolCalls", "elapsed_ms": 5466,
        "tool_calls": [{"id": "PJBU", "name": "finish", "arguments": args}],
        "usage": {"cached": 3261, "completion": 185, "prompt": 3386, "reasoning": 0}
    });
    match stored(EventKind::ModelResponse, payload) {
        UiEvent::ModelReply {
            answer, reasoning, ..
        } => {
            assert_eq!(
                answer.as_deref(),
                Some("Done.\n\n1. Wrote unit tests (6 tests).")
            );
            // Blank reasoning is no reasoning.
            assert_eq!(reasoning, None);
        }
        other => panic!("expected model_reply, got {other:?}"),
    }
}

#[test]
fn reasoning_is_kept_when_it_has_text() {
    let payload = json!({"text": "", "reasoning": "Okay, I see ab_buggy.py.", "tool_calls": []});
    match stored(EventKind::ModelResponse, payload) {
        UiEvent::ModelReply { reasoning, .. } => {
            assert_eq!(reasoning.as_deref(), Some("Okay, I see ab_buggy.py."));
        }
        other => panic!("expected model_reply, got {other:?}"),
    }
}

#[test]
fn a_guard_maps_its_fields() {
    let payload = json!({
        "action": "refuse", "guard": "verification",
        "message": "Not finished: you edited test_ab_buggy.py, ab_buggy.py, but no test run."
    });
    assert_eq!(
        stored(EventKind::Guard, payload),
        UiEvent::Guard {
            guard: "verification".into(),
            action: "refuse".into(),
            message: "Not finished: you edited test_ab_buggy.py, ab_buggy.py, but no test run."
                .into(),
        }
    );
}

#[test]
fn an_approval_request_covers_the_shell_words_it_checks() {
    let payload = json!({
        "phase": "request", "call_id": "c1", "tool": "shell",
        "command": "cargo test -p calc; cargo fmt && grep -n x ab.py",
        "folder": WS
    });
    assert_eq!(
        stored(EventKind::Approval, payload),
        UiEvent::ApprovalAsked {
            call_id: "c1".into(),
            tool: "shell".into(),
            command: "cargo test -p calc; cargo fmt && grep -n x ab.py".into(),
            folder: WS.into(),
            covers: Some("cargo, grep".into()),
        }
    );
}

#[test]
fn an_uncheckable_shell_line_covers_only_itself() {
    let payload = json!({
        "phase": "request", "call_id": "c2", "tool": "shell",
        "command": "echo $(whoami)", "folder": WS
    });
    match stored(EventKind::Approval, payload) {
        UiEvent::ApprovalAsked { covers, .. } => assert_eq!(covers, None),
        other => panic!("expected approval_asked, got {other:?}"),
    }
}

#[test]
fn a_tool_other_than_shell_covers_its_name() {
    let payload = json!({
        "phase": "request", "call_id": "c3", "tool": "write_file",
        "command": "{\"path\":\"a.py\"}", "folder": WS
    });
    match stored(EventKind::Approval, payload) {
        UiEvent::ApprovalAsked { covers, .. } => assert_eq!(covers.as_deref(), Some("write_file")),
        other => panic!("expected approval_asked, got {other:?}"),
    }
}

#[test]
fn an_approval_answer_maps_the_wait() {
    let payload = json!({
        "phase": "answer", "call_id": "c1", "tool": "shell",
        "command": "cargo test -p calc", "answer": "once", "waited_ms": 4210
    });
    assert_eq!(
        stored(EventKind::Approval, payload),
        UiEvent::ApprovalAnswered {
            call_id: "c1".into(),
            answer: "once".into(),
            waited_ms: 4210,
        }
    );
}

#[test]
fn a_budget_compaction_and_cancel_map() {
    assert_eq!(
        stored(EventKind::Budget, json!({"reason": "deadline"})),
        UiEvent::Budget {
            reason: "deadline".into()
        }
    );
    assert_eq!(
        stored(
            EventKind::Compaction,
            json!({"stage": "trim", "estimate_before": 9000})
        ),
        UiEvent::Compacted {
            stage: "trim".into()
        }
    );
    assert_eq!(stored(EventKind::Cancel, json!({})), UiEvent::Cancelled);
}

#[test]
fn an_end_maps_its_status_answer_and_totals() {
    let payload = json!({
        "status": "done",
        "answer": "Done.",
        "stats": {
            "model_calls": 6, "tool_calls": 7, "failed_tool_calls": 0, "guard_refusals": 1,
            "compactions": 0, "summaries": 0, "elapsed_s": 30.25,
            "usage": {"cached": 15273, "completion": 934, "prompt": 16971, "reasoning": 0},
            "approval_wait_s": 0.0
        }
    });
    assert_eq!(
        stored(EventKind::End, payload),
        UiEvent::Ended {
            status: "done".into(),
            answer: "Done.".into(),
            elapsed_s: 30.25,
            tool_calls: 7,
            guard_refusals: 1,
            tokens: 16971 + 934,
        }
    );
}

#[test]
fn a_malformed_payload_maps_without_panicking() {
    let kinds = [
        EventKind::Goal,
        EventKind::ModelRequest,
        EventKind::ModelResponse,
        EventKind::ToolCall,
        EventKind::ToolResult,
        EventKind::Budget,
        EventKind::Cancel,
        EventKind::Guard,
        EventKind::Compaction,
        EventKind::Approval,
        EventKind::End,
    ];
    let odd = [
        Value::Null,
        json!([1, 2]),
        json!("text"),
        json!({"name": 5, "arguments": 7, "id": null, "content": [], "meta": "x",
               "text": 3, "tool_calls": "nope", "usage": 4, "stats": "s", "status": false,
               "phase": 9, "reason": {}, "stage": [], "elapsed_ms": "soon",
               "path": 1, "messages": "x"}),
        json!({"stats": {"usage": {"prompt": u64::MAX, "completion": u64::MAX}}}),
    ];
    for kind in kinds {
        for payload in &odd {
            let _ = from_stored(kind, payload, Path::new(WS));
        }
    }
}

#[test]
fn token_totals_saturate_instead_of_overflowing() {
    let payload = json!({
        "status": "done", "answer": "", "stats": {"usage": {"prompt": u64::MAX, "completion": 1}}
    });
    match stored(EventKind::End, payload) {
        UiEvent::Ended { tokens, .. } => assert_eq!(tokens, u64::MAX),
        other => panic!("expected ended, got {other:?}"),
    }
}

#[test]
fn incomplete_is_a_bare_marker_on_the_wire() {
    let v = serde_json::to_value(UiEvent::Incomplete).unwrap();
    assert_eq!(v, json!({ "type": "incomplete" }));
    let back: UiEvent = serde_json::from_value(v).unwrap();
    assert_eq!(back, UiEvent::Incomplete);
}
