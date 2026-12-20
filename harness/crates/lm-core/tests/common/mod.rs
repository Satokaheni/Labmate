#![allow(dead_code)]
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lm_model::{
    ChatRequest, ChatResponse, Delta, Finish, ModelClient, ModelError, ToolCall, Usage,
};
use tokio_util::sync::CancellationToken;

/// What the fake does for one loop request.
pub enum Step {
    Reply(ChatResponse),
    /// Fails with `ModelError::Terminal { status, body }`.
    Fail {
        status: u16,
        body: String,
    },
}

/// llama.cpp's reply to a prompt that does not fit its context.
pub const LLAMA_OVERFLOW: &str = r#"{"error":{"code":400,"message":"the request exceeds the available context size, try increasing it","type":"exceed_context_size_error"}}"#;

/// The server rejects the request because it overflowed the context.
pub fn overflow() -> Step {
    Step::Fail {
        status: 400,
        body: LLAMA_OVERFLOW.into(),
    }
}

#[derive(Default)]
struct State {
    script: VecDeque<Step>,
    fallback: Option<ChatResponse>,
    /// Answers every summary request (one that sets `max_tokens`) when set; otherwise those
    /// take their turn in `script` like any other request.
    summary: Option<ChatResponse>,
    delay: Option<Duration>,
    /// When set, each model call streams its reply as deltas before answering.
    deltas: bool,
    /// When set, every response reports `prompt = request chars / divisor`.
    chars_per_token: Option<usize>,
    requests: Vec<ChatRequest>,
}

/// Scripted model: returns queued responses in order, then `fallback` if set,
/// and records every request it receives. Clones share state.
#[derive(Clone, Default)]
pub struct FakeModel(Arc<Mutex<State>>);

impl FakeModel {
    pub fn new(script: Vec<ChatResponse>) -> Self {
        FakeModel::steps(script.into_iter().map(Step::Reply).collect())
    }
    pub fn steps(script: Vec<Step>) -> Self {
        let f = FakeModel::default();
        f.0.lock().unwrap().script = script.into();
        f
    }
    /// Answers every summary request with `reply`.
    pub fn with_summary(self, reply: ChatResponse) -> Self {
        self.0.lock().unwrap().summary = Some(reply);
        self
    }
    pub fn repeating(resp: ChatResponse) -> Self {
        let f = FakeModel::default();
        f.0.lock().unwrap().fallback = Some(resp);
        f
    }
    pub fn with_delay(self, d: Duration) -> Self {
        self.0.lock().unwrap().delay = Some(d);
        self
    }
    /// Reports `request chars / chars_per_token` as each response's prompt tokens, so the
    /// context estimate equals the true size (in this fake's tokens) of every request.
    pub fn with_chars_per_token(self, n: usize) -> Self {
        self.0.lock().unwrap().chars_per_token = Some(n);
        self
    }
    /// Streams each reply as deltas, as a live model would: `Reasoning`, then `Text`, then one
    /// `ToolCallStart` per tool call, each followed by its arguments in two `ToolCallArgs`, all before the response returns.
    pub fn with_deltas(self) -> Self {
        self.0.lock().unwrap().deltas = true;
        self
    }
    pub fn requests(&self) -> Vec<ChatRequest> {
        self.0.lock().unwrap().requests.clone()
    }
}

#[async_trait::async_trait]
impl ModelClient for FakeModel {
    async fn chat(
        &self,
        req: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let (delay, next, deltas) = {
            let mut s = self.0.lock().unwrap();
            s.requests.push(req.clone());
            let summary = s.summary.clone().filter(|_| req.max_tokens.is_some());
            let mut next = match summary {
                Some(r) => Some(Ok(r)),
                None => match s.script.pop_front() {
                    Some(Step::Reply(r)) => Some(Ok(r)),
                    Some(Step::Fail { status, body }) => {
                        Some(Err(ModelError::Terminal { status, body }))
                    }
                    None => s.fallback.clone().map(Ok),
                },
            };
            if let (Some(n), Some(Ok(r))) = (s.chars_per_token, next.as_mut()) {
                let chars = lm_core::context::request_chars(&req.messages, &req.tools);
                r.usage.prompt = (chars / n) as u64;
            }
            (s.delay, next, s.deltas)
        };
        if let Some(d) = delay {
            tokio::select! {
                _ = tokio::time::sleep(d) => {}
                _ = cancel.cancelled() => return Err(ModelError::Cancelled),
            }
        }
        if let (true, Some(Ok(r))) = (deltas, &next) {
            if let Some(t) = &r.reasoning {
                on_delta(Delta::Reasoning(t.clone()));
            }
            if !r.text.is_empty() {
                on_delta(Delta::Text(r.text.clone()));
            }
            for (index, c) in r.tool_calls.iter().enumerate() {
                on_delta(Delta::ToolCallStart {
                    index,
                    name: c.name.clone(),
                });
                // The call's arguments, in two pieces as a stream would send them.
                let text = c.arguments.to_string();
                let (a, b) = text.split_at(text.len() / 2);
                for fragment in [a, b].into_iter().filter(|f| !f.is_empty()) {
                    on_delta(Delta::ToolCallArgs {
                        index,
                        fragment: fragment.into(),
                    });
                }
            }
        }
        next.unwrap_or_else(|| Err(ModelError::Config("fake script exhausted".into())))
    }
}

fn base(text: &str, calls: Vec<ToolCall>, finish: Finish) -> ChatResponse {
    ChatResponse {
        text: text.into(),
        reasoning: None,
        tool_calls: calls,
        finish,
        usage: Usage {
            prompt: 10,
            completion: 5,
            cached: 0,
            reasoning: 0,
        },
        attempts: 1,
        elapsed_ms: 1,
    }
}

pub fn text(t: &str) -> ChatResponse {
    base(t, vec![], Finish::Stop)
}

pub fn calls(cs: &[(&str, &str)]) -> ChatResponse {
    let tcs = cs
        .iter()
        .enumerate()
        .map(|(i, (n, a))| ToolCall {
            id: format!("c{i}"),
            name: (*n).into(),
            arguments: (*a).into(),
        })
        .collect();
    base("", tcs, Finish::ToolCalls)
}

pub fn finish(answer: &str) -> ChatResponse {
    let args = serde_json::json!({ "answer": answer }).to_string();
    calls(&[("finish", &args)])
}

pub fn with_finish(mut r: ChatResponse, f: Finish) -> ChatResponse {
    r.finish = f;
    r
}

pub fn with_reasoning(mut r: ChatResponse, reasoning: &str) -> ChatResponse {
    r.reasoning = Some(reasoning.into());
    r
}

/// Gives the first tool call of `r` the id `id` (`calls` numbers them c0, c1, ...).
pub fn with_call_id(mut r: ChatResponse, id: &str) -> ChatResponse {
    r.tool_calls[0].id = id.into();
    r
}

pub fn with_text(mut r: ChatResponse, text: &str) -> ChatResponse {
    r.text = text.into();
    r
}

pub fn with_prompt_tokens(mut r: ChatResponse, n: u64) -> ChatResponse {
    r.usage.prompt = n;
    r
}
