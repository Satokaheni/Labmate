//! OpenAI-compatible streaming chat client (llama.cpp `llama-server`).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::config::{Auth, ModelConfig};
use crate::retry::{backoff, is_template_error};
use crate::sse::{SseEvent, SseParser};
use crate::{
    ChatRequest, ChatResponse, Delta, Finish, Message, ModelClient, ModelError, ToolCall, Usage,
};

pub struct OpenAiClient {
    http: reqwest::Client,
    url: String,
    api_key: Option<String>,
    /// The body field that carries the thinking budget.
    thinking_field: String,
    base_body: serde_json::Map<String, Value>,
    max_attempts: u32,
    timeout: Duration,
}

/// Outcome of one failed attempt.
enum AttemptError {
    Retry(String),
    Fatal(ModelError),
}

impl OpenAiClient {
    pub fn new(cfg: &ModelConfig) -> Result<Self, ModelError> {
        let api_key = match &cfg.auth {
            Auth::None => None,
            Auth::ApiKey { value } => Some(value.clone()),
            Auth::ApiKeyEnv { var } => Some(std::env::var(var).map_err(|_| {
                ModelError::Config(format!("environment variable {var} is not set"))
            })?),
        };
        let mut body = serde_json::Map::new();
        body.insert("model".into(), json!(cfg.model_id));
        body.insert("stream".into(), json!(true));
        body.insert("stream_options".into(), json!({"include_usage": true}));
        body.insert("max_tokens".into(), json!(cfg.max_tokens));
        body.insert(cfg.thinking_field.clone(), json!(cfg.effective_budget()));
        if let Some(t) = cfg.samplers.temperature {
            body.insert("temperature".into(), f32_json(t));
        }
        if let Some(p) = cfg.samplers.top_p {
            body.insert("top_p".into(), f32_json(p));
        }
        if let Some(k) = cfg.samplers.top_k {
            body.insert("top_k".into(), json!(k));
        }
        if let Some(kw) = &cfg.chat_template_kwargs {
            body.insert("chat_template_kwargs".into(), kw.clone());
        }
        let http = reqwest::Client::builder()
            .build()
            .map_err(|e| ModelError::Config(format!("http client: {e}")))?;
        Ok(Self {
            http,
            url: format!("{}/chat/completions", cfg.base_url.trim_end_matches('/')),
            api_key,
            thinking_field: cfg.thinking_field.clone(),
            base_body: body,
            max_attempts: cfg.max_attempts.max(1),
            timeout: Duration::from_secs(cfg.request_timeout_s),
        })
    }

    fn body(&self, req: &ChatRequest) -> Value {
        let mut b = self.base_body.clone();
        if let Some(m) = req.max_tokens {
            b.insert("max_tokens".into(), json!(m));
        }
        if let Some(t) = req.thinking_budget {
            b.insert(self.thinking_field.clone(), json!(t));
        }
        b.insert(
            "messages".into(),
            Value::Array(req.messages.iter().map(message_json).collect()),
        );
        if !req.tools.is_empty() {
            let tools: Vec<Value> = req
                .tools
                .iter()
                .map(|t| {
                    json!({"type":"function","function":{
                        "name": t.name, "description": t.description, "parameters": t.parameters}})
                })
                .collect();
            b.insert("tools".into(), Value::Array(tools));
        }
        Value::Object(b)
    }

    async fn attempt(
        &self,
        body: &Value,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<Parsed, AttemptError> {
        let mut rb = self.http.post(&self.url).json(body);
        if let Some(k) = &self.api_key {
            rb = rb.bearer_auth(k);
        }
        let resp = rb
            .send()
            .await
            .map_err(|e| AttemptError::Retry(format!("request error: {e}")))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let code = status.as_u16();
            if status.is_server_error() && !(code == 500 && is_template_error(&text)) {
                return Err(AttemptError::Retry(format!("HTTP {code}: {text}")));
            }
            return Err(AttemptError::Fatal(ModelError::Terminal {
                status: code,
                body: text,
            }));
        }
        let mut stream = resp.bytes_stream();
        let mut parser = SseParser::new();
        let mut acc = Accumulator::default();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| AttemptError::Retry(format!("stream error: {e}")))?;
            for ev in parser.feed(&chunk) {
                match ev {
                    SseEvent::Done => return Ok(acc.finish()),
                    SseEvent::Data(d) => match serde_json::from_str::<Value>(&d) {
                        Ok(v) => {
                            if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
                                return Err(AttemptError::Fatal(ModelError::Stream {
                                    message: stream_error_message(err),
                                }));
                            }
                            acc.apply(&v, on_delta);
                        }
                        Err(e) => {
                            return Err(AttemptError::Retry(format!("bad stream chunk: {e}")));
                        }
                    },
                }
            }
        }
        Err(AttemptError::Retry("stream ended without [DONE]".into()))
    }
}

#[async_trait]
impl ModelClient for OpenAiClient {
    async fn chat(
        &self,
        req: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let body = self.body(req);
        let start = Instant::now();
        let mut last = String::new();
        for attempt in 1..=self.max_attempts {
            if attempt > 1 {
                on_delta(Delta::Restart);
            }
            let outcome = tokio::select! {
                _ = cancel.cancelled() => return Err(ModelError::Cancelled),
                r = tokio::time::timeout(self.timeout, self.attempt(&body, on_delta)) => r,
            };
            match outcome {
                Ok(Ok(parsed)) => {
                    return Ok(ChatResponse {
                        text: parsed.text,
                        reasoning: parsed.reasoning,
                        tool_calls: parsed.tool_calls,
                        finish: parsed.finish,
                        usage: parsed.usage,
                        attempts: attempt,
                        elapsed_ms: start.elapsed().as_millis() as u64,
                    });
                }
                Ok(Err(AttemptError::Fatal(e))) => return Err(e),
                Ok(Err(AttemptError::Retry(why))) => last = why,
                Err(_) => last = format!("attempt timed out after {}s", self.timeout.as_secs()),
            }
            if attempt < self.max_attempts {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(ModelError::Cancelled),
                    _ = tokio::time::sleep(backoff(attempt)) => {}
                }
            }
        }
        Err(ModelError::Exhausted {
            attempts: self.max_attempts,
            last,
        })
    }
}

/// The text of a stream `error` object: its `message` when it has one, else the
/// object itself as JSON.
fn stream_error_message(err: &Value) -> String {
    match err.get("message").and_then(Value::as_str) {
        Some(m) => m.to_string(),
        None => match err.as_str() {
            Some(s) => s.to_string(),
            None => err.to_string(),
        },
    }
}

fn f32_json(v: f32) -> Value {
    v.to_string()
        .parse::<f64>()
        .map(|f| json!(f))
        .unwrap_or_else(|_| json!(v))
}

fn message_json(m: &Message) -> Value {
    match m {
        Message::System { text } => json!({"role":"system","content":text}),
        Message::User { text } => json!({"role":"user","content":text}),
        Message::Assistant {
            text, tool_calls, ..
        } => {
            let mut o = json!({"role":"assistant"});
            if tool_calls.is_empty() {
                o["content"] = json!(text);
            } else {
                o["content"] = if text.is_empty() {
                    Value::Null
                } else {
                    json!(text)
                };
                o["tool_calls"] = Value::Array(
                    tool_calls
                        .iter()
                        .map(|c| {
                            json!({"id":c.id,"type":"function",
                                "function":{"name":c.name,"arguments":c.arguments}})
                        })
                        .collect(),
                );
            }
            o
        }
        Message::ToolResult {
            call_id,
            content,
            is_error,
        } => {
            let content = if *is_error {
                format!("ERROR: {content}")
            } else {
                content.clone()
            };
            json!({"role":"tool","tool_call_id":call_id,"content":content})
        }
    }
}

struct Parsed {
    text: String,
    reasoning: Option<String>,
    tool_calls: Vec<ToolCall>,
    finish: Finish,
    usage: Usage,
}

#[derive(Default)]
struct PendingCall {
    call: Option<ToolCall>,
    started: bool,
    /// Argument text that arrived before the call's name, sent once the call starts.
    early: String,
}

#[derive(Default)]
struct Accumulator {
    text: String,
    reasoning: String,
    calls: BTreeMap<usize, PendingCall>,
    finish: Option<String>,
    usage: Usage,
    have_usage: bool,
}

fn u(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}

impl Accumulator {
    fn apply(&mut self, v: &Value, on_delta: &mut (dyn FnMut(Delta) + Send)) {
        if let Some(usage) = v.get("usage").filter(|x| x.is_object()) {
            self.have_usage = true;
            self.usage = Usage {
                prompt: u(&usage["prompt_tokens"]),
                completion: u(&usage["completion_tokens"]),
                cached: u(&usage["prompt_tokens_details"]["cached_tokens"]),
                reasoning: u(&usage["completion_tokens_details"]["reasoning_tokens"]),
            };
        } else if let (false, Some(t)) =
            (self.have_usage, v.get("timings").filter(|x| x.is_object()))
        {
            self.usage = Usage {
                prompt: u(&t["prompt_n"]) + u(&t["cache_n"]),
                completion: u(&t["predicted_n"]),
                cached: u(&t["cache_n"]),
                reasoning: 0,
            };
        }
        let Some(choice) = v["choices"].get(0) else {
            return;
        };
        if let Some(f) = choice["finish_reason"].as_str() {
            self.finish = Some(f.to_string());
        }
        let delta = &choice["delta"];
        if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(t);
            on_delta(Delta::Text(t.to_string()));
        }
        if let Some(t) = delta["reasoning_content"]
            .as_str()
            .filter(|t| !t.is_empty())
        {
            self.reasoning.push_str(t);
            on_delta(Delta::Reasoning(t.to_string()));
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for c in calls {
                let index = c["index"].as_u64().unwrap_or(0) as usize;
                let p = self.calls.entry(index).or_default();
                let call = p.call.get_or_insert_with(|| ToolCall {
                    id: String::new(),
                    name: String::new(),
                    arguments: String::new(),
                });
                if let Some(id) = c["id"].as_str().filter(|s| !s.is_empty()) {
                    call.id = id.to_string();
                }
                if let Some(n) = c["function"]["name"].as_str() {
                    call.name.push_str(n);
                }
                if !p.started && !call.name.is_empty() {
                    p.started = true;
                    on_delta(Delta::ToolCallStart {
                        index,
                        name: call.name.clone(),
                    });
                    if !p.early.is_empty() {
                        on_delta(Delta::ToolCallArgs {
                            index,
                            fragment: std::mem::take(&mut p.early),
                        });
                    }
                }
                if let Some(a) = c["function"]["arguments"].as_str() {
                    call.arguments.push_str(a);
                    if !p.started {
                        p.early.push_str(a);
                    } else if !a.is_empty() {
                        on_delta(Delta::ToolCallArgs {
                            index,
                            fragment: a.to_string(),
                        });
                    }
                }
            }
        }
    }

    fn finish(self) -> Parsed {
        let tool_calls: Vec<ToolCall> = self.calls.into_values().filter_map(|p| p.call).collect();
        let finish = match self.finish.as_deref() {
            Some("tool_calls") => Finish::ToolCalls,
            Some("stop") | None if !tool_calls.is_empty() => Finish::ToolCalls,
            Some("stop") | None => Finish::Stop,
            Some("length") => Finish::Length,
            Some(o) => Finish::Other(o.to_string()),
        };
        Parsed {
            text: self.text,
            reasoning: (!self.reasoning.is_empty()).then_some(self.reasoning),
            tool_calls,
            finish,
            usage: self.usage,
        }
    }
}
