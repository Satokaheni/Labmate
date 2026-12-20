//! What the webview sees of a run: small typed events, built from the harness's stored events
//! and its live deltas. A live run and a reopened chat go through the same mapping, so both are
//! drawn alike.

mod fields;
mod live;
mod stored;
mod tools;

pub use live::LiveMapper;
pub use stored::from_stored;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One event as the view gets it. `at` is when the event was stored, or sent if it is live only
/// (seconds since 1970).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct UiEnvelope {
    pub conversation: String,
    pub session: String,
    pub turn: u32,
    /// `None` for a live event, and for a stored event whose write failed.
    #[ts(type = "number | null")]
    pub seq: Option<i64>,
    pub at: f64,
    pub event: UiEvent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    // From stored events.
    TurnStarted {
        goal: String,
        workspace: String,
        model: String,
        permission_mode: String,
    },
    /// A model request. Its messages are not carried: a history can be megabytes.
    ModelCall {
        summary: bool,
    },
    ModelReply {
        summary: bool,
        text: String,
        reasoning: Option<String>,
        calls: Vec<CallView>,
        /// The `finish` call's answer, when the reply has one.
        answer: Option<String>,
        #[ts(type = "number")]
        elapsed_ms: u64,
        #[ts(type = "number")]
        prompt_tokens: u64,
        #[ts(type = "number")]
        completion_tokens: u64,
        #[ts(type = "number")]
        reasoning_tokens: u64,
    },
    ToolStarted {
        id: String,
        call: CallView,
    },
    ToolDone {
        id: String,
        ok: bool,
        #[ts(type = "number")]
        duration_ms: u64,
        preview: String,
        /// Length of the full result, which `preview` may cut short.
        #[ts(type = "number")]
        chars: u64,
        cut: bool,
        /// What the tool reported. Missing when the harness gave no metadata, which for a command
        /// is a call that never ran (refused, cancelled before it ran, bad arguments, unknown
        /// tool). A call cut short while it ran has facts, with nothing filled in.
        facts: Option<Facts>,
    },
    Guard {
        guard: String,
        action: String,
        message: String,
    },
    ApprovalAsked {
        call_id: String,
        tool: String,
        command: String,
        folder: String,
        /// What "Always allow" would cover: a tool's name, or a shell command's first words.
        /// `None` means only this exact command.
        covers: Option<String>,
    },
    ApprovalAnswered {
        call_id: String,
        answer: String,
        #[ts(type = "number")]
        waited_ms: u64,
    },
    Compacted {
        stage: String,
    },
    Budget {
        reason: String,
    },
    Cancelled,
    Ended {
        status: String,
        answer: String,
        elapsed_s: f64,
        tool_calls: u32,
        guard_refusals: u32,
        /// Prompt and completion tokens together.
        #[ts(type = "number")]
        tokens: u64,
    },

    // Live only: the model's output as it streams. Never stored.
    ReasoningDelta {
        text: String,
    },
    TextDelta {
        text: String,
    },
    AnswerDelta {
        text: String,
    },
    CallDrafted {
        index: u32,
        name: String,
    },
    Restarted,
    /// Part of the turn could not be read from the store, so this view may be missing events.
    Incomplete,
    /// The last event of every run. `saved` is the turn's `RunResult::saved`.
    RunClosed {
        saved: bool,
    },
}

/// One tool call as a row shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct CallView {
    pub id: String,
    pub name: String,
    pub label: String,
    pub detail: String,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// The raw arguments, cut to 4,000 characters.
    pub arguments: String,
}

/// Numbers a tool reported in its metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Facts {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub tests_total: Option<u32>,
    pub tests_failed: Option<u32>,
    pub results: Option<u32>,
}
