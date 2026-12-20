mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use lm_core::agent::{Agent, RunResult, Status};
use lm_core::config::HarnessConfig;
use lm_core::events::{RunEvent, StoredEvent};
use lm_model::{ChatResponse, Delta};
use lm_store::{EventKind, EventRow, Store};
use lm_tools::{Registry, Tool, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio_util::sync::CancellationToken;

/// Returns at once; the tests look at the events around each call, not at its work.
struct EchoTool;

#[async_trait::async_trait]
impl Tool for EchoTool {
    fn spec(&self) -> lm_model::ToolSpec {
        lm_model::ToolSpec {
            name: "echo_tool".into(),
            description: "echo".into(),
            parameters: json!({"type": "object", "properties": {}}),
        }
    }
    async fn call(&self, _args: Value, _ctx: &ToolCtx) -> ToolOutput {
        ToolOutput::ok("echoed")
    }
}

fn cfg(max_iterations: u32) -> HarnessConfig {
    HarnessConfig {
        max_iterations,
        deadline_s: 60,
        tool_result_chars: 16000,
        tool_output_max_chars: 1_000_000,
        shell_timeout_s: 5,
        searxng_url: "http://127.0.0.1:1".into(),
        search_interval_ms: 1000,
        search_retry_ms: 5000,
        tools: vec![],
        system_prompt: "unused".into(),
        default_model: "fake".into(),
        guards: Default::default(),
        context: Default::default(),
        prompt_rules: vec![],
        permission_mode: None,
    }
}

struct Env {
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Env {
        Env {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn ws(&self) -> &Path {
        self.dir.path()
    }
    fn db(&self) -> PathBuf {
        self.dir.path().join("events.db")
    }
    fn agent(&self, model: FakeModel, max_iterations: u32) -> Agent {
        Agent::new(
            Box::new(model),
            Registry::standard(&[]).with_tool(Box::new(EchoTool)),
            Store::open(&self.db()).unwrap(),
            cfg(max_iterations),
            "You work in {workspace}.".into(),
            "fake-model".into(),
        )
    }
    fn timeline(&self, r: &RunResult) -> Vec<EventRow> {
        Store::open(&self.db())
            .unwrap()
            .timeline(&r.session)
            .unwrap()
            .events
    }
}

/// One tool call whose arguments differ per `n`, so the loop guard never sees a repeat.
fn echo(n: usize) -> ChatResponse {
    calls(&[("echo_tool", &format!("{{\"n\":{n}}}"))])
}

/// Everything waiting on the receiver right now. Each run is synchronous in its sends, so the
/// run's events are all here once `run` has returned.
fn drain(rx: &mut broadcast::Receiver<RunEvent>) -> Vec<RunEvent> {
    let mut out = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(e) => out.push(e),
            Err(TryRecvError::Empty) | Err(TryRecvError::Closed) => break,
            Err(TryRecvError::Lagged(n)) => panic!("receiver lagged by {n}"),
        }
    }
    out
}

fn stored_of(e: &RunEvent) -> Option<&StoredEvent> {
    match e {
        RunEvent::Stored(s) => Some(s.as_ref()),
        RunEvent::Delta { .. } => None,
    }
}

fn text_delta_of(e: &RunEvent) -> Option<&str> {
    match e {
        RunEvent::Delta {
            delta: Delta::Text(t),
            ..
        } => Some(t.as_str()),
        _ => None,
    }
}

/// Three tool calls and a finish; each model reply has text, so deltas carry words.
fn scripted() -> Vec<ChatResponse> {
    vec![
        with_reasoning(with_text(echo(1), "first call"), "weighing the first"),
        with_text(echo(2), "second call"),
        with_text(echo(3), "third call"),
        with_text(finish("ok"), "all done"),
    ]
}

#[tokio::test]
async fn every_stored_event_is_streamed_in_order() {
    let env = Env::new();
    let model = FakeModel::new(vec![echo(1), echo(2), echo(3), finish("ok")]);
    let agent = env.agent(model, 10);
    let mut rx = agent.subscribe();
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);

    let items = drain(&mut rx);
    let got: Vec<(Option<i64>, EventKind, Value)> = items
        .iter()
        .filter_map(stored_of)
        .map(|s| (s.seq, s.kind, s.payload.clone()))
        .collect();
    let want: Vec<(Option<i64>, EventKind, Value)> = env
        .timeline(&r)
        .into_iter()
        .map(|e| (Some(e.seq), e.kind, e.payload))
        .collect();
    assert_eq!(got, want);
    let seqs: Vec<i64> = got.iter().map(|(s, _, _)| s.unwrap()).collect();
    assert_eq!(seqs, (1..=want.len() as i64).collect::<Vec<_>>());
}

#[tokio::test]
async fn deltas_arrive_before_their_model_response() {
    let env = Env::new();
    let model = FakeModel::new(scripted()).with_deltas();
    let agent = env.agent(model.clone(), 10);
    let mut rx = agent.subscribe();
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);

    let items = drain(&mut rx);
    let kind_at = |i: usize| stored_of(&items[i]).map(|s| s.kind);
    let requests: Vec<usize> = (0..items.len())
        .filter(|&i| kind_at(i) == Some(EventKind::ModelRequest))
        .collect();
    assert_eq!(requests.len(), 4, "one request per scripted reply");
    for p in requests {
        let q = (p + 1..items.len())
            .find(|&i| kind_at(i) == Some(EventKind::ModelResponse))
            .expect("every request gets a response");
        let between = &items[p + 1..q];
        assert!(
            between.iter().all(|e| stored_of(e).is_none()),
            "only deltas between a request and its response"
        );
        let streamed: String = between.iter().filter_map(text_delta_of).collect();
        let response_text = stored_of(&items[q]).unwrap().payload["text"]
            .as_str()
            .unwrap();
        assert!(!response_text.is_empty());
        assert_eq!(streamed, response_text);
    }
}

#[tokio::test]
async fn tool_call_args_arrive_through_subscribe_and_join_to_the_stored_arguments() {
    let env = Env::new();
    let model = FakeModel::new(scripted()).with_deltas();
    let agent = env.agent(model, 10);
    let mut rx = agent.subscribe();
    agent.run("goal", env.ws(), CancellationToken::new()).await;

    let items = drain(&mut rx);
    let mut joined = String::new();
    let mut first = None;
    for (i, e) in items.iter().enumerate() {
        // The first call only: its stored `tool_call` ends it.
        if stored_of(e).is_some_and(|s| s.kind == EventKind::ToolCall) {
            break;
        }
        if let RunEvent::Delta {
            delta: Delta::ToolCallArgs { index: 0, fragment },
            ..
        } = e
        {
            assert!(!fragment.is_empty(), "empty fragments are not sent");
            first.get_or_insert(i);
            joined.push_str(fragment);
        }
    }
    let start = items
        .iter()
        .position(|e| {
            matches!(
                e,
                RunEvent::Delta {
                    delta: Delta::ToolCallStart { index: 0, .. },
                    ..
                }
            )
        })
        .expect("a ToolCallStart");
    assert!(
        start < first.expect("a ToolCallArgs"),
        "args come after their start"
    );
    let stored = items
        .iter()
        .filter_map(stored_of)
        .find(|s| s.kind == EventKind::ToolCall)
        .expect("a stored tool_call");
    assert_eq!(stored.payload["arguments"], Value::String(joined));
}

#[tokio::test]
async fn tool_call_start_comes_before_the_stored_tool_call() {
    let env = Env::new();
    let model = FakeModel::new(scripted()).with_deltas();
    let agent = env.agent(model, 10);
    let mut rx = agent.subscribe();
    agent.run("goal", env.ws(), CancellationToken::new()).await;

    let items = drain(&mut rx);
    let start = items
        .iter()
        .position(|e| {
            matches!(
                e,
                RunEvent::Delta { delta: Delta::ToolCallStart { name, .. }, .. } if name == "echo_tool"
            )
        })
        .expect("a ToolCallStart for echo_tool");
    let call = items
        .iter()
        .position(|e| stored_of(e).is_some_and(|s| s.kind == EventKind::ToolCall))
        .expect("a stored tool_call");
    assert!(start < call, "start at {start}, stored call at {call}");
}

#[tokio::test]
async fn a_subscriber_that_never_reads_does_not_stall_the_run() {
    let env = Env::new();
    let mut script: Vec<ChatResponse> = (1..=10).map(echo).collect();
    script.push(finish("ok"));
    let agent = env
        .agent(FakeModel::new(script), 20)
        .with_stream_capacity(8);
    let mut rx = agent.subscribe();
    let r = tokio::time::timeout(
        Duration::from_secs(5),
        agent.run("goal", env.ws(), CancellationToken::new()),
    )
    .await
    .expect("the run ends within 5 s");
    assert_eq!(r.status, Status::Done);
    match rx.recv().await {
        Err(RecvError::Lagged(n)) => assert!(n > 0, "lagged by {n}"),
        other => panic!("expected Lagged, got {other:?}"),
    }
    // Dropped events never reach the store's side: the timeline is complete and contiguous.
    let seqs: Vec<i64> = env.timeline(&r).iter().map(|e| e.seq).collect();
    assert!(seqs.len() >= 40, "{} events", seqs.len());
    assert_eq!(seqs, (1..=seqs.len() as i64).collect::<Vec<_>>());
}

#[tokio::test]
async fn no_subscriber_changes_nothing() {
    let run_once = |subscribe: bool| async move {
        let env = Env::new();
        let agent = env.agent(FakeModel::new(scripted()).with_deltas(), 10);
        let _rx = subscribe.then(|| agent.subscribe());
        let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
        let kinds: Vec<EventKind> = env.timeline(&r).iter().map(|e| e.kind).collect();
        (r.status, r.answer, kinds)
    };
    let without = run_once(false).await;
    let with = run_once(true).await;
    assert_eq!(without, with);
}
