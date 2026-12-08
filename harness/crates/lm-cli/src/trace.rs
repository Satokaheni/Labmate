//! `labmate trace`: one line per event of a session.

use std::path::PathBuf;

use lm_store::{EventKind, EventRow, SessionId, SkippedEvent, Store};
use serde_json::Value;

use crate::paths;

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => "?".into(),
        other => other.to_string(),
    }
}

fn truncate(text: &str, max: usize) -> String {
    let flat = text.replace('\n', " ");
    if flat.chars().count() <= max {
        flat
    } else {
        let head: String = flat.chars().take(max).collect();
        format!("{head}...")
    }
}

fn summary(e: &EventRow) -> String {
    let p = &e.payload;
    match e.kind {
        EventKind::Goal => truncate(&s(&p["goal"]), 80),
        EventKind::ModelRequest => {
            format!("{} messages", p["messages"].as_array().map_or(0, Vec::len))
        }
        EventKind::ModelResponse => format!(
            "{} prompt + {} completion tokens, finish {}",
            p["usage"]["prompt"].as_u64().unwrap_or(0),
            p["usage"]["completion"].as_u64().unwrap_or(0),
            s(&p["finish"])
        ),
        EventKind::ToolCall => s(&p["name"]),
        EventKind::ToolResult => format!(
            "{} {}",
            s(&p["name"]),
            if p["is_error"].as_bool().unwrap_or(false) {
                "error"
            } else {
                "ok"
            }
        ),
        EventKind::Budget => s(&p["reason"]),
        EventKind::Cancel => String::new(),
        EventKind::Guard => format!(
            "{} {}: {}",
            s(&p["guard"]),
            s(&p["action"]),
            truncate(&s(&p["message"]), 100)
        ),
        EventKind::Compaction => compaction(p),
        EventKind::Approval => approval(p),
        EventKind::End => {
            let st = &p["stats"];
            format!(
                "{} ({} model calls, {} tool calls, {} failed, {} guard refusals, {:.2}s)",
                s(&p["status"]),
                st["model_calls"].as_u64().unwrap_or(0),
                st["tool_calls"].as_u64().unwrap_or(0),
                st["failed_tool_calls"].as_u64().unwrap_or(0),
                st["guard_refusals"].as_u64().unwrap_or(0),
                st["elapsed_s"].as_f64().unwrap_or(0.0)
            )
        }
    }
}

fn approval(p: &Value) -> String {
    match p["phase"].as_str() {
        Some("request") => format!(
            "request {}: {} (in {})",
            s(&p["tool"]),
            s(&p["command"]),
            s(&p["folder"])
        ),
        Some("answer") => format!(
            "{} after {:.1}s",
            s(&p["answer"]),
            p["waited_ms"].as_f64().unwrap_or(0.0) / 1000.0
        ),
        _ => s(&p["phase"]),
    }
}

/// The note that follows a timeline when some of its events were of unknown kinds.
fn skipped_note(skipped: &[SkippedEvent]) -> String {
    let mut kinds: Vec<&str> = skipped.iter().map(|e| e.kind.as_str()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let kinds = kinds.join(", ");
    match skipped.len() {
        1 => format!("note: skipped 1 event of a kind this labmate doesn't know ({kinds})"),
        n => format!("note: skipped {n} events of kinds this labmate doesn't know ({kinds})"),
    }
}

/// One line per compaction stage: trim, summary (applied or not) and overflow recovery.
fn compaction(p: &Value) -> String {
    let n = |key: &str| p[key].as_u64().unwrap_or(0);
    let (before, after, limit) = (n("estimate_before"), n("estimate_after"), n("limit"));
    let masked = format!(
        "masked {} results, {} arguments",
        n("masked_results"),
        n("masked_args")
    );
    match p["stage"].as_str() {
        // Summary events logged before `applied` existed were always applied.
        Some("summary") if p["applied"].as_bool().unwrap_or(true) => format!(
            "summary: about {before} -> {after} tokens of {limit} (replaced {} messages with a \
             {}-char summary)",
            n("replaced_messages"),
            n("summary_chars")
        ),
        Some("summary") => format!(
            "summary: about {before} tokens of {limit} (not applied: a {}-char summary for {} \
             messages)",
            n("summary_chars"),
            n("replaced_messages")
        ),
        Some("overflow") => format!(
            "overflow: about {before} -> {after} tokens of {limit} ({masked}, {}) after: {}",
            if p["summarized"].as_bool().unwrap_or(false) {
                "summarized"
            } else {
                "no summary"
            },
            truncate(&s(&p["error"]), 100)
        ),
        _ => format!(
            "{}: about {before} -> {after} tokens of {limit} ({masked})",
            s(&p["stage"])
        ),
    }
}

pub fn trace(session: Option<String>, store: Option<PathBuf>) -> i32 {
    match try_trace(session, store) {
        Ok(()) => 0,
        Err(msg) => {
            eprintln!("labmate: {msg}");
            2
        }
    }
}

fn try_trace(session: Option<String>, store: Option<PathBuf>) -> Result<(), String> {
    let path = paths::store_path(store);
    if !path.is_file() {
        return Err(format!("no event store at {}", path.display()));
    }
    let store =
        Store::open(&path).map_err(|e| format!("cannot open store {}: {e}", path.display()))?;
    let id = match session {
        Some(id) => SessionId(id),
        None => store
            .latest_session()
            .map_err(|e| e.to_string())?
            .ok_or("the store has no sessions")?,
    };
    let timeline = store.timeline(&id).map_err(|e| e.to_string())?;
    if timeline.events.is_empty() && timeline.skipped.is_empty() {
        return Err(format!("unknown session {}", id.0));
    }
    let t0 = timeline.events.first().map_or(0.0, |e| e.ts);
    for e in &timeline.events {
        let line = format!(
            "{:<4} +{:.2}  {}  {}",
            e.seq,
            e.ts - t0,
            e.kind.as_str(),
            summary(e)
        );
        println!("{}", line.trim_end());
    }
    if !timeline.skipped.is_empty() {
        println!("{}", skipped_note(&timeline.skipped));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn compaction(payload: Value) -> String {
        summary(&EventRow {
            seq: 1,
            ts: 0.0,
            kind: EventKind::Compaction,
            payload,
        })
    }

    #[test]
    fn compaction_stages_have_their_own_format() {
        let trim = json!({"stage": "trim", "estimate_before": 7100, "estimate_after": 4400,
            "limit": 10000, "masked_results": 5, "masked_args": 1});
        assert_eq!(
            compaction(trim),
            "trim: about 7100 -> 4400 tokens of 10000 (masked 5 results, 1 arguments)"
        );
        let applied = json!({"stage": "summary", "applied": true, "estimate_before": 7600,
            "estimate_after": 2300, "limit": 10000, "replaced_messages": 12,
            "replaced_chars": 13000, "untrimmed": true, "summary_chars": 56});
        assert_eq!(
            compaction(applied),
            "summary: about 7600 -> 2300 tokens of 10000 (replaced 12 messages with a 56-char summary)"
        );
        let skipped = json!({"stage": "summary", "applied": false, "estimate_before": 7600,
            "estimate_after": 7600, "limit": 10000, "replaced_messages": 12,
            "replaced_chars": 13000, "untrimmed": true, "summary_chars": 0});
        assert_eq!(
            compaction(skipped),
            "summary: about 7600 tokens of 10000 (not applied: a 0-char summary for 12 messages)"
        );
        let overflow = json!({"stage": "overflow", "error": "server error 400: exceeds the \
            available context size", "estimate_before": 5700, "estimate_after": 4300,
            "limit": 10000, "masked_results": 2, "masked_args": 0, "summarized": false});
        assert_eq!(
            compaction(overflow),
            "overflow: about 5700 -> 4300 tokens of 10000 (masked 2 results, 0 arguments, no \
             summary) after: server error 400: exceeds the available context size"
        );
    }

    #[test]
    fn summary_events_from_before_applied_was_logged_read_as_applied() {
        let old = json!({"stage": "summary", "estimate_before": 7600, "estimate_after": 2300,
            "limit": 10000, "replaced_messages": 12, "untrimmed": true, "summary_chars": 56});
        assert_eq!(
            compaction(old),
            "summary: about 7600 -> 2300 tokens of 10000 (replaced 12 messages with a 56-char summary)"
        );
    }

    #[test]
    fn approval_lines_show_the_request_and_the_answer() {
        let approval = |payload: Value| {
            summary(&EventRow {
                seq: 1,
                ts: 0.0,
                kind: EventKind::Approval,
                payload,
            })
        };
        let request = json!({"phase": "request", "call_id": "c1", "tool": "shell",
            "command": "touch marker", "folder": "/work/ws"});
        assert_eq!(
            approval(request),
            "request shell: touch marker (in /work/ws)"
        );
        let answer = json!({"phase": "answer", "call_id": "c1", "tool": "shell",
            "command": "touch marker", "answer": "none", "waited_ms": 2600});
        assert_eq!(approval(answer), "none after 2.6s");
    }

    #[test]
    fn skipped_note_counts_events_and_lists_their_kinds_once() {
        let one = vec![SkippedEvent {
            seq: 2,
            kind: "jobs".into(),
        }];
        assert_eq!(
            skipped_note(&one),
            "note: skipped 1 event of a kind this labmate doesn't know (jobs)"
        );
        let many = vec![
            SkippedEvent {
                seq: 2,
                kind: "stream".into(),
            },
            SkippedEvent {
                seq: 3,
                kind: "jobs".into(),
            },
            SkippedEvent {
                seq: 4,
                kind: "stream".into(),
            },
        ];
        assert_eq!(
            skipped_note(&many),
            "note: skipped 3 events of kinds this labmate doesn't know (jobs, stream)"
        );
    }
}
