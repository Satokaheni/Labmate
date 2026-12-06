//! `labmate trace`: one line per event of a session.

use std::path::PathBuf;

use lm_store::{EventKind, EventRow, SessionId, Store};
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
        EventKind::Compaction => format!(
            "{}: about {} -> {} tokens of {} (masked {} results, {} arguments)",
            s(&p["stage"]),
            p["estimate_before"].as_u64().unwrap_or(0),
            p["estimate_after"].as_u64().unwrap_or(0),
            p["limit"].as_u64().unwrap_or(0),
            p["masked_results"].as_u64().unwrap_or(0),
            p["masked_args"].as_u64().unwrap_or(0)
        ),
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
    let events = store.timeline(&id).map_err(|e| e.to_string())?;
    if events.is_empty() {
        return Err(format!("unknown session {}", id.0));
    }
    let t0 = events[0].ts;
    for e in &events {
        let line = format!(
            "{:<4} +{:.2}  {}  {}",
            e.seq,
            e.ts - t0,
            e.kind.as_str(),
            summary(e)
        );
        println!("{}", line.trim_end());
    }
    Ok(())
}
