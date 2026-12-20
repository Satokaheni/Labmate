//! Test support: a scripted OpenAI-compatible model server, a temp config that points at it, and
//! a sink that collects what the view would get.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use labmate_app::pump::Sink;
use labmate_app::sessions::{Sessions, StartArgs, StreamOptions};
use labmate_app::ui_event::{UiEnvelope, UiEvent};
use lm_core::permissions::PermissionMode;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Notify;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub fn sse(chunks: &[Value]) -> ResponseTemplate {
    let mut s = String::new();
    for c in chunks {
        s.push_str(&format!("data: {c}\n\n"));
    }
    s.push_str("data: [DONE]\n\n");
    ResponseTemplate::new(200)
        .insert_header("content-type", "text/event-stream")
        .set_body_string(s)
}

/// A plain text reply.
pub fn text(t: &str) -> ResponseTemplate {
    sse(&[
        json!({"choices":[{"delta":{"content": t},"finish_reason":"stop"}],
               "usage":{"prompt_tokens":10,"completion_tokens":2}}),
    ])
}

/// A reply of many small text chunks, so the server's stream arrives as a burst of deltas.
pub fn text_in_pieces(t: &str, pieces: usize) -> ResponseTemplate {
    let chars: Vec<char> = t.chars().collect();
    let size = chars.len().div_ceil(pieces).max(1);
    let mut chunks: Vec<Value> = chars
        .chunks(size)
        .map(|c| json!({"choices":[{"delta":{"content": c.iter().collect::<String>()}}]}))
        .collect();
    chunks.push(json!({"choices":[{"delta":{},"finish_reason":"stop"}],
                       "usage":{"prompt_tokens":10,"completion_tokens":2}}));
    sse(&chunks)
}

/// One tool call.
pub fn tool(id: &str, name: &str, args: Value) -> ResponseTemplate {
    sse(&[
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function",
            "function":{"name":name,"arguments":args.to_string()}}]},"finish_reason":"tool_calls"}],
            "usage":{"prompt_tokens":10,"completion_tokens":3}}),
    ])
}

/// Replies in order; the last one repeats.
struct Seq(AtomicUsize, Vec<ResponseTemplate>);

impl Respond for Seq {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let i = self.0.fetch_add(1, Ordering::SeqCst);
        self.1[i.min(self.1.len() - 1)].clone()
    }
}

const SUMMARY_MD: &str = "Summarize the work so far.\n";

pub struct Fixture {
    pub dir: TempDir,
    pub server: MockServer,
}

impl Fixture {
    /// A fresh config, store and workspace. The model server has no replies until `script` or
    /// `respond_with` is called.
    pub async fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let server = MockServer::start().await;
        std::fs::create_dir_all(dir.path().join("config/prompts")).unwrap();
        std::fs::create_dir_all(dir.path().join("ws")).unwrap();
        std::fs::create_dir_all(dir.path().join("out")).unwrap();
        std::fs::write(
            dir.path().join("config/models.toml"),
            format!(
                "[mock]\nprovider = \"openai\"\nbase_url = \"{}/v1\"\ncontext_window = 8192\nmax_attempts = 1\nrequest_timeout_s = 60\n",
                server.uri()
            ),
        )
        .unwrap();
        let fixture = Fixture { dir, server };
        fixture.write_harness(&["write_file", "list_dir"]);
        std::fs::write(
            fixture.config().join("prompts/system.md"),
            "You work in {workspace}.",
        )
        .unwrap();
        std::fs::write(fixture.config().join("prompts/summary.md"), SUMMARY_MD).unwrap();
        fixture
    }

    /// Writes `harness.toml` with these tools enabled.
    pub fn write_harness(&self, tools: &[&str]) {
        let list = tools
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect::<Vec<_>>()
            .join(", ");
        std::fs::write(
            self.config().join("harness.toml"),
            format!(
                "max_iterations = 20\ntools = [{list}]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
            ),
        )
        .unwrap();
    }

    pub async fn script(&self, replies: Vec<ResponseTemplate>) {
        self.respond_with(Seq(0.into(), replies)).await;
    }

    pub async fn respond_with<R: Respond + 'static>(&self, responder: R) {
        self.server.reset().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(responder)
            .mount(&self.server)
            .await;
    }

    pub fn config(&self) -> PathBuf {
        self.dir.path().join("config")
    }

    pub fn ws(&self) -> PathBuf {
        self.dir.path().join("ws")
    }

    pub fn store(&self) -> PathBuf {
        self.dir.path().join("out/events.db")
    }

    pub fn sessions(&self) -> Sessions {
        Sessions::open(&self.store()).unwrap()
    }

    pub fn sessions_with(&self, options: StreamOptions) -> Sessions {
        Sessions::open_with(&self.store(), options).unwrap()
    }

    /// Every request the model server has received, as text.
    pub async fn requests(&self) -> Vec<String> {
        self.server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .map(|r| String::from_utf8_lossy(&r.body).into_owned())
            .collect()
    }
}

/// Start arguments for `goal` in `ws` under `mode`, on the test's model.
pub fn args(
    conversation: Option<String>,
    ws: &Path,
    goal: &str,
    mode: PermissionMode,
) -> StartArgs {
    StartArgs {
        conversation,
        workspace: ws.to_path_buf(),
        goal: goal.to_string(),
        model: "mock".into(),
        turn_budget: None,
        mode,
    }
}

/// A sink that keeps everything it is sent. `slow` makes each send take that long, and
/// `refusing` makes it say the view is gone.
pub struct Collect {
    seen: Mutex<Vec<UiEnvelope>>,
    wake: Notify,
    pub calls: AtomicUsize,
    slow: Duration,
    refusing: bool,
}

impl Collect {
    pub fn new() -> Arc<Collect> {
        Collect::build(Duration::ZERO, false)
    }

    pub fn slow(each: Duration) -> Arc<Collect> {
        Collect::build(each, false)
    }

    pub fn refusing() -> Arc<Collect> {
        Collect::build(Duration::ZERO, true)
    }

    fn build(slow: Duration, refusing: bool) -> Arc<Collect> {
        Arc::new(Collect {
            seen: Mutex::new(Vec::new()),
            wake: Notify::new(),
            calls: AtomicUsize::new(0),
            slow,
            refusing,
        })
    }

    pub fn all(&self) -> Vec<UiEnvelope> {
        lock(&self.seen).clone()
    }

    /// Waits for an envelope that matches `pred`, up to 30 s. `pred` must not call back into this
    /// sink (it runs under the sink's lock).
    pub async fn until(&self, pred: impl Fn(&UiEnvelope) -> bool) -> UiEnvelope {
        let found = tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let woken = self.wake.notified();
                tokio::pin!(woken);
                woken.as_mut().enable();
                if let Some(e) = lock(&self.seen).iter().find(|e| pred(e)).cloned() {
                    return e;
                }
                woken.await;
            }
        })
        .await;
        found.expect("the sink saw the event within 30 s")
    }

    pub async fn until_closed(&self) -> UiEnvelope {
        self.until(|e| matches!(e.event, UiEvent::RunClosed { .. }))
            .await
    }
}

impl Sink for Collect {
    fn send(&self, batch: Vec<UiEnvelope>) -> bool {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.slow.is_zero() {
            std::thread::sleep(self.slow);
        }
        lock(&self.seen).extend(batch);
        self.wake.notify_waiters();
        !self.refusing
    }
}

/// Whether an envelope is one the view draws from a stored event (not a live-only one).
pub fn is_stored(e: &UiEnvelope) -> bool {
    !matches!(
        e.event,
        UiEvent::TextDelta { .. }
            | UiEvent::ReasoningDelta { .. }
            | UiEvent::AnswerDelta { .. }
            | UiEvent::CallDrafted { .. }
            | UiEvent::Restarted
            | UiEvent::Incomplete
            | UiEvent::RunClosed { .. }
    )
}

/// Waits until `cond` holds, checking every 5 ms, for up to 30 s. Use this in place of a sleep.
pub async fn wait_until(cond: impl Fn() -> bool) {
    let held = tokio::time::timeout(Duration::from_secs(30), async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert!(held.is_ok(), "the condition held within 30 s");
}

/// The envelope with its time cleared, so two copies of one event compare equal.
pub fn untimed(mut e: UiEnvelope) -> UiEnvelope {
    e.at = 0.0;
    e
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
