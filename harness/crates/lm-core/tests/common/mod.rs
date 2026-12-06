#![allow(dead_code)]
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lm_model::{
    ChatRequest, ChatResponse, Delta, Finish, ModelClient, ModelError, ToolCall, Usage,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct State {
    script: VecDeque<ChatResponse>,
    fallback: Option<ChatResponse>,
    delay: Option<Duration>,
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
        let f = FakeModel::default();
        f.0.lock().unwrap().script = script.into();
        f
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
        _on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let (delay, next) = {
            let mut s = self.0.lock().unwrap();
            s.requests.push(req.clone());
            let mut next = s.script.pop_front().or_else(|| s.fallback.clone());
            if let (Some(n), Some(r)) = (s.chars_per_token, next.as_mut()) {
                let chars = lm_core::context::request_chars(&req.messages, &req.tools);
                r.usage.prompt = (chars / n) as u64;
            }
            (s.delay, next)
        };
        if let Some(d) = delay {
            tokio::select! {
                _ = tokio::time::sleep(d) => {}
                _ = cancel.cancelled() => return Err(ModelError::Cancelled),
            }
        }
        next.ok_or_else(|| ModelError::Config("fake script exhausted".into()))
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

pub fn with_prompt_tokens(mut r: ChatResponse, n: u64) -> ChatResponse {
    r.usage.prompt = n;
    r
}
