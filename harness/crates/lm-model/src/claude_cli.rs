//! Headless Claude Code client: one `claude -p` process per `chat` call.
//!
//! Claude Code's own tools are off. Our protocol rides in the system prompt, the transcript
//! goes on stdin, and a JSON-schema reply carries text plus tool calls that the harness runs.

use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::config::ModelConfig;
use crate::retry::backoff;
use crate::{
    ChatRequest, ChatResponse, Delta, Finish, Message, ModelClient, ModelError, ToolCall, ToolSpec,
    Usage,
};

pub const REPLY_SCHEMA: &str = r#"{"type":"object","properties":{"text":{"type":"string"},"tool_calls":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"arguments":{"type":"object"}},"required":["name","arguments"]}}},"required":["text","tool_calls"]}"#;

const PROTOCOL_RULE: &str = "You are the model inside another program's agent loop. In this session your only callable tool is StructuredOutput. The tools named below (in the system text and the `### tools` section) are NOT callable here: calling one directly fails with \"No such tool available\". The outer program runs them for you. To use one, call StructuredOutput with the call listed in its `tool_calls` array as {\"name\": ..., \"arguments\": {...}}; the program runs every listed call and sends the results back in the next transcript. You may list several calls in one reply. To end the task, list a `finish` call in `tool_calls`.";

/// Used when the request names no tools, so there is nothing to frame as not callable.
const PROTOCOL_RULE_NO_TOOLS: &str = "You are the model inside another program's agent loop. You cannot run anything yourself. To act, put tool calls in `tool_calls`; they run after you reply and their results come back in the next transcript. To answer, call `finish`.";

const STDERR_TAIL: usize = 500;

/// Largest `--system-prompt` argument we allow (Windows caps the whole command line near 32 KiB).
const MAX_SYSTEM_PROMPT_BYTES: usize = 32 * 1024;

/// A request's `max_tokens` and `thinking_budget` are ignored: `claude -p` takes neither, and
/// its only thinking control is the configured `effort`.
pub struct ClaudeCliClient {
    command: String,
    model: Option<String>,
    effort: String,
    max_attempts: u32,
    timeout: Duration,
    next_id: AtomicU64,
}

enum AttemptError {
    Retry(String),
    Cancelled,
}

impl ClaudeCliClient {
    pub fn new(cfg: &ModelConfig) -> Result<Self, ModelError> {
        let effort = cfg
            .effort
            .clone()
            .ok_or_else(|| ModelError::Config("effort is required for claude_cli".into()))?;
        Ok(Self {
            command: cfg.cli_command.clone(),
            model: cfg.cli_model.clone(),
            effort,
            max_attempts: cfg.max_attempts.max(1),
            timeout: Duration::from_secs(cfg.request_timeout_s),
            next_id: AtomicU64::new(1),
        })
    }

    fn args(&self, system_prompt: &str) -> Vec<String> {
        // `--setting-sources ""` was accepted by this CLI build (the Step 1 run got past
        // argument parsing). If a later build rejects it, use `project`: the cwd is an empty
        // temp dir, so that loads nothing either. `--bare` is not used: it needs an API key.
        let mut a: Vec<String> = vec!["-p".into(), "--output-format".into(), "json".into()];
        if let Some(m) = &self.model {
            a.extend(["--model".into(), m.clone()]);
        }
        a.extend([
            "--effort".into(),
            self.effort.clone(),
            "--tools".into(),
            String::new(),
            "--setting-sources".into(),
            String::new(),
            "--strict-mcp-config".into(),
            "--disable-slash-commands".into(),
            "--no-session-persistence".into(),
            "--system-prompt".into(),
            system_prompt.to_string(),
            "--json-schema".into(),
            REPLY_SCHEMA.into(),
        ]);
        a
    }

    async fn attempt(
        &self,
        args: &[String],
        transcript: &str,
        cancel: &CancellationToken,
    ) -> Result<Value, AttemptError> {
        let dir = scratch_dir().map_err(|e| AttemptError::Retry(format!("temp dir: {e}")))?;
        let out = self.run(args, transcript, cancel, &dir).await;
        let _ = std::fs::remove_dir_all(&dir);
        let out = out?;
        if !out.status.success() {
            return Err(AttemptError::Retry(format!(
                "exit {}: {}",
                out.status,
                tail(&String::from_utf8_lossy(&out.stderr))
            )));
        }
        let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| {
            AttemptError::Retry(format!(
                "output is not JSON: {e}: {}",
                tail(&String::from_utf8_lossy(&out.stdout))
            ))
        })?;
        if v["is_error"].as_bool().unwrap_or(false) {
            return Err(AttemptError::Retry(format!(
                "claude reported an error: {}",
                tail(v["result"].as_str().unwrap_or("(no message)"))
            )));
        }
        Ok(v)
    }

    async fn run(
        &self,
        args: &[String],
        transcript: &str,
        cancel: &CancellationToken,
        dir: &std::path::Path,
    ) -> Result<std::process::Output, AttemptError> {
        let mut cmd = Command::new(&self.command);
        cmd.args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        // Match a clean `env -i` run: drop every CLAUDE* variable and every ANTHROPIC_* one
        // (the desktop app's proxy, and ANTHROPIC_API_KEY / ANTHROPIC_AUTH_TOKEN, which would
        // make `claude -p` bill per token instead of using the owner's plan).
        for (k, _) in std::env::vars_os() {
            let name = k.to_string_lossy();
            if name.starts_with("CLAUDE") || name.starts_with("ANTHROPIC_") {
                cmd.env_remove(&k);
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| AttemptError::Retry(format!("cannot start '{}': {e}", self.command)))?;
        let pid = child.id();
        let mut stdin = child.stdin.take().expect("piped stdin");
        let input = transcript.as_bytes().to_vec();
        // Write in a task so a child that never reads cannot wedge us; EPIPE is fine.
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        });
        tokio::select! {
            _ = cancel.cancelled() => {
                kill_group(pid);
                Err(AttemptError::Cancelled)
            }
            r = tokio::time::timeout(self.timeout, child.wait_with_output()) => match r {
                Ok(Ok(o)) => Ok(o),
                Ok(Err(e)) => Err(AttemptError::Retry(format!("wait failed: {e}"))),
                Err(_) => {
                    kill_group(pid);
                    Err(AttemptError::Retry(format!(
                        "attempt timed out after {}s",
                        self.timeout.as_secs()
                    )))
                }
            },
        }
    }

    fn parse(&self, v: &Value) -> Result<Parsed, String> {
        // Claude Code puts schema-constrained output in `structured_output`; fall back to
        // JSON text in `result` in case a build returns it there.
        let reply = match v.get("structured_output").filter(|x| x.is_object()) {
            Some(r) => r.clone(),
            None => v["result"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .ok_or_else(|| {
                    let keys: Vec<&str> = v
                        .as_object()
                        .map(|o| o.keys().map(String::as_str).collect())
                        .unwrap_or_default();
                    format!("no structured_output; keys: [{}]", keys.join(", "))
                })?,
        };
        let text = reply["text"].as_str().ok_or("reply.text is not a string")?;
        let calls = reply["tool_calls"]
            .as_array()
            .ok_or("reply.tool_calls is not an array")?;
        let mut parsed = Vec::new();
        for c in calls {
            let name = c["name"].as_str().ok_or("tool call has no name")?;
            let args = c.get("arguments").filter(|a| a.is_object());
            let args = args.ok_or("tool call arguments is not an object")?;
            parsed.push((name.to_string(), args.to_string()));
        }
        let usage = &v["usage"];
        let n = |k: &str| usage[k].as_u64().unwrap_or(0);
        Ok(Parsed {
            text: text.to_string(),
            calls: parsed,
            usage: Usage {
                // Claude's `input_tokens` excludes cached tokens; Labmate's `prompt` includes
                // them (as OpenAI's does), with `cached` as the subset.
                prompt: n("input_tokens")
                    + n("cache_creation_input_tokens")
                    + n("cache_read_input_tokens"),
                completion: n("output_tokens"),
                cached: n("cache_read_input_tokens"),
                reasoning: 0,
            },
        })
    }
}

struct Parsed {
    text: String,
    calls: Vec<(String, String)>,
    usage: Usage,
}

#[async_trait]
impl ModelClient for ClaudeCliClient {
    async fn chat(
        &self,
        req: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<ChatResponse, ModelError> {
        let prompt = system_prompt(req);
        if prompt.len() > MAX_SYSTEM_PROMPT_BYTES {
            return Err(ModelError::Config(format!(
                "claude_cli system prompt is {} bytes, over the {} byte argv limit",
                prompt.len(),
                MAX_SYSTEM_PROMPT_BYTES
            )));
        }
        let args = self.args(&prompt);
        let transcript = transcript(req);
        let start = Instant::now();
        let mut last = String::new();
        for attempt in 1..=self.max_attempts {
            if attempt > 1 {
                on_delta(Delta::Restart);
            }
            let outcome = match self.attempt(&args, &transcript, cancel).await {
                Ok(v) => self.parse(&v).map_err(AttemptError::Retry),
                Err(e) => Err(e),
            };
            match outcome {
                Ok(p) => {
                    if !p.text.is_empty() {
                        on_delta(Delta::Text(p.text.clone()));
                    }
                    let tool_calls: Vec<ToolCall> = p
                        .calls
                        .into_iter()
                        .map(|(name, arguments)| ToolCall {
                            id: format!("c{}", self.next_id.fetch_add(1, Ordering::SeqCst)),
                            name,
                            arguments,
                        })
                        .collect();
                    let finish = if tool_calls.is_empty() {
                        Finish::Stop
                    } else {
                        Finish::ToolCalls
                    };
                    return Ok(ChatResponse {
                        text: p.text,
                        reasoning: None,
                        tool_calls,
                        finish,
                        usage: p.usage,
                        attempts: attempt,
                        elapsed_ms: start.elapsed().as_millis() as u64,
                    });
                }
                Err(AttemptError::Cancelled) => return Err(ModelError::Cancelled),
                Err(AttemptError::Retry(why)) => last = why,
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

fn system_prompt(req: &ChatRequest) -> String {
    let harness = match req.messages.first() {
        Some(Message::System { text }) => Some(text.as_str()),
        _ => None,
    };
    if req.tools.is_empty() {
        let mut s = String::new();
        if let Some(t) = harness {
            s.push_str(t);
            s.push_str("\n\n");
        }
        s.push_str(PROTOCOL_RULE_NO_TOOLS);
        return s;
    }
    // The harness text names tools; headless Claude Code would read them as native ones. The
    // rule goes before and after so both ends of the prompt say they are not callable.
    match harness {
        Some(t) => format!("{PROTOCOL_RULE}\n\n{t}\n\n{PROTOCOL_RULE}"),
        None => PROTOCOL_RULE.to_string(),
    }
}

fn tool_block(t: &ToolSpec) -> String {
    format!(
        "- {}: {}\n  parameters: {}\n",
        t.name,
        t.description,
        json!(t.parameters)
    )
}

fn transcript(req: &ChatRequest) -> String {
    let mut parts = Vec::new();
    if !req.tools.is_empty() {
        let mut t = String::from("### tools\n");
        for tool in &req.tools {
            t.push_str(&tool_block(tool));
        }
        parts.push(t.trim_end().to_string());
    }
    for m in &req.messages {
        match m {
            Message::System { .. } => {}
            Message::User { text } => parts.push(format!("### user\n{text}")),
            Message::Assistant {
                text, tool_calls, ..
            } => {
                let mut s = format!("### assistant\n{text}");
                for c in tool_calls {
                    s.push_str(&format!("\ntool_call {} {} {}", c.id, c.name, c.arguments));
                }
                parts.push(s);
            }
            Message::ToolResult {
                call_id,
                content,
                is_error,
            } => parts.push(format!(
                "### tool_result {call_id} {}\n{content}",
                if *is_error { "error" } else { "ok" }
            )),
        }
    }
    let mut out = parts.join("\n\n");
    out.push('\n');
    out
}

fn scratch_dir() -> std::io::Result<std::path::PathBuf> {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "lm-claude-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// SIGKILL the child's whole process group (it was spawned as its own group leader).
/// Elsewhere there are no groups: dropping the child (`kill_on_drop`) kills it instead.
#[cfg(not(unix))]
fn kill_group(_pid: Option<u32>) {}

#[cfg(unix)]
fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status();
    }
}

fn tail(s: &str) -> String {
    let s = s.trim();
    let n = s.chars().count();
    if n <= STDERR_TAIL {
        s.to_string()
    } else {
        s.chars().skip(n - STDERR_TAIL).collect()
    }
}
