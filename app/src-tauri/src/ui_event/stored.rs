//! One stored event (an `events` row) as the view's event. Every kind maps; a field the kind
//! does not have reads as empty.

use std::path::Path;

use lm_core::finish::{NAME as FINISH, answer as finish_answer};
use lm_store::EventKind;
use serde_json::Value;

use super::fields::{bool_of, clip, f64_of, has_purpose, opt_text, str_of, u32_of, u64_of};
use super::tools::{call_view, covers, facts};
use super::{CallView, UiEvent};

/// The most of a result's text a row keeps.
const PREVIEW_CAP: usize = 4000;

/// The view's event for one stored event. `workspace` is the folder the run works in: paths
/// inside it are shown relative to it.
pub fn from_stored(kind: EventKind, payload: &Value, workspace: &Path) -> UiEvent {
    match kind {
        EventKind::Goal => UiEvent::TurnStarted {
            goal: str_of(payload, "goal"),
            workspace: str_of(payload, "workspace"),
            model: str_of(payload, "model"),
            permission_mode: str_of(payload, "permission_mode"),
        },
        EventKind::ModelRequest => UiEvent::ModelCall {
            summary: has_purpose(payload),
        },
        EventKind::ModelResponse => model_reply(payload, workspace),
        EventKind::ToolCall => {
            let call = call_view(
                &str_of(payload, "id"),
                &str_of(payload, "name"),
                &str_of(payload, "arguments"),
                workspace,
            );
            UiEvent::ToolStarted {
                id: call.id.clone(),
                call,
            }
        }
        EventKind::ToolResult => tool_done(payload),
        EventKind::Budget => UiEvent::Budget {
            reason: str_of(payload, "reason"),
        },
        EventKind::Cancel => UiEvent::Cancelled,
        EventKind::Guard => UiEvent::Guard {
            guard: str_of(payload, "guard"),
            action: str_of(payload, "action"),
            message: str_of(payload, "message"),
        },
        EventKind::Compaction => UiEvent::Compacted {
            stage: str_of(payload, "stage"),
        },
        EventKind::Approval => approval(payload),
        EventKind::End => ended(payload),
    }
}

fn calls_of(payload: &Value) -> &[Value] {
    payload
        .get("tool_calls")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn model_reply(payload: &Value, workspace: &Path) -> UiEvent {
    let calls: Vec<CallView> = calls_of(payload)
        .iter()
        .map(|c| {
            call_view(
                &str_of(c, "id"),
                &str_of(c, "name"),
                &str_of(c, "arguments"),
                workspace,
            )
        })
        .collect();
    // The answer is the first `finish` call whose arguments decode.
    let answer = calls_of(payload)
        .iter()
        .filter(|c| str_of(c, "name") == FINISH)
        .find_map(|c| {
            let args = serde_json::from_str::<Value>(&str_of(c, "arguments")).ok()?;
            finish_answer(&args).ok()
        });
    let usage = payload.get("usage").unwrap_or(&Value::Null);
    UiEvent::ModelReply {
        summary: has_purpose(payload),
        text: str_of(payload, "text"),
        reasoning: opt_text(payload, "reasoning"),
        calls,
        answer,
        elapsed_ms: u64_of(payload, "elapsed_ms"),
        prompt_tokens: u64_of(usage, "prompt"),
        completion_tokens: u64_of(usage, "completion"),
        reasoning_tokens: u64_of(usage, "reasoning"),
    }
}

fn tool_done(payload: &Value) -> UiEvent {
    let content = str_of(payload, "content");
    let preview = clip(&content, PREVIEW_CAP);
    let chars = payload
        .get("full_chars")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| content.chars().count() as u64);
    // The preview is cut at PREVIEW_CAP, and the harness cuts the content it stores too.
    let cut = payload.get("full_content").is_some() || chars > preview.chars().count() as u64;
    let meta = payload.get("meta").unwrap_or(&Value::Null);
    UiEvent::ToolDone {
        id: str_of(payload, "id"),
        ok: !bool_of(payload, "is_error"),
        duration_ms: u64_of(payload, "duration_ms"),
        preview,
        chars,
        cut,
        facts: facts(
            &str_of(payload, "name"),
            meta,
            bool_of(payload, "is_error"),
            &content,
        ),
    }
}

fn approval(payload: &Value) -> UiEvent {
    let call_id = str_of(payload, "call_id");
    if str_of(payload, "phase") == "answer" {
        return UiEvent::ApprovalAnswered {
            call_id,
            answer: str_of(payload, "answer"),
            waited_ms: u64_of(payload, "waited_ms"),
        };
    }
    let tool = str_of(payload, "tool");
    let command = str_of(payload, "command");
    UiEvent::ApprovalAsked {
        call_id,
        covers: covers(&tool, &command),
        tool,
        command,
        folder: str_of(payload, "folder"),
    }
}

fn ended(payload: &Value) -> UiEvent {
    let stats = payload.get("stats").unwrap_or(&Value::Null);
    let usage = stats.get("usage").unwrap_or(&Value::Null);
    UiEvent::Ended {
        status: str_of(payload, "status"),
        answer: str_of(payload, "answer"),
        elapsed_s: f64_of(stats, "elapsed_s"),
        tool_calls: u32_of(stats, "tool_calls"),
        guard_refusals: u32_of(stats, "guard_refusals"),
        tokens: u64_of(usage, "prompt").saturating_add(u64_of(usage, "completion")),
    }
}
