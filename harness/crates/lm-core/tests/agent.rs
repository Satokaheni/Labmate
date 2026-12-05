mod common;

use std::path::Path;
use std::time::Duration;

use common::*;
use lm_core::agent::{Agent, Status};
use lm_core::config::HarnessConfig;
use lm_model::Message;
use lm_store::{EventKind, Store};
use lm_tools::Registry;
use tokio_util::sync::CancellationToken;

fn cfg(max_iterations: u32, deadline_s: u64) -> HarnessConfig {
    HarnessConfig {
        max_iterations,
        deadline_s,
        tool_result_chars: 16000,
        shell_timeout_s: 5,
        searxng_url: "http://127.0.0.1:1".into(),
        tools: vec![],
        system_prompt: "unused".into(),
        default_model: "fake".into(),
    }
}

struct Env {
    dir: tempfile::TempDir,
    db: std::path::PathBuf,
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("events.db");
        Env { dir, db }
    }
    fn ws(&self) -> &Path {
        self.dir.path()
    }
    fn agent(&self, model: FakeModel, c: HarnessConfig) -> Agent {
        let names: Vec<String> = ["list_dir", "write_file", "read_file"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        Agent::new(
            Box::new(model),
            Registry::standard(&names),
            Store::open(&self.db).unwrap(),
            c,
            "You work in {workspace}.".into(),
            "fake-model".into(),
        )
    }
    fn timeline(&self, r: &lm_core::agent::RunResult) -> Vec<lm_store::EventRow> {
        Store::open(&self.db).unwrap().timeline(&r.session).unwrap()
    }
}

fn tool_results(req: &lm_model::ChatRequest) -> Vec<(String, bool)> {
    req.messages
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult {
                content, is_error, ..
            } => Some((content.clone(), *is_error)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn finish_tool_ends_done_with_answer() {
    let env = Env::new();
    let model = FakeModel::new(vec![finish("all done")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.answer, "all done");
    assert_eq!(r.stats.model_calls, 1);
    let reqs = model.requests();
    assert!(reqs[0].tools.iter().any(|t| t.name == "finish"));
    // workspace substituted into the system prompt
    match &reqs[0].messages[0] {
        Message::System { text } => {
            assert!(text.contains(&env.ws().display().to_string()));
            assert!(!text.contains("{workspace}"));
        }
        m => panic!("first message not system: {m:?}"),
    }
}

#[tokio::test]
async fn text_only_reply_ends_done() {
    let env = Env::new();
    let agent = env.agent(FakeModel::new(vec![text("hello there")]), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.answer, "hello there");
}

#[tokio::test]
async fn malformed_arguments_become_tool_error() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("list_dir", "{\"path\": ")]), finish("ok")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.stats.failed_tool_calls, 1);
    let results = tool_results(&model.requests()[1]);
    assert_eq!(results.len(), 1);
    assert!(results[0].1);
    assert!(results[0].0.contains("parse"), "{}", results[0].0);
}

#[tokio::test]
async fn unknown_tool_becomes_tool_error() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("nope", "{}")]), finish("ok")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.stats.failed_tool_calls, 1);
    let results = tool_results(&model.requests()[1]);
    assert!(results[0].1);
    assert!(results[0].0.contains("nope"));
}

#[tokio::test]
async fn finish_without_answer_is_tool_error_and_loop_continues() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("finish", "{}")]), finish("later")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.answer, "later");
    assert!(tool_results(&model.requests()[1])[0].1);
}

#[tokio::test]
async fn iteration_budget_ends_blocked() {
    let env = Env::new();
    let model = FakeModel::repeating(calls(&[("list_dir", "{}")]));
    let agent = env.agent(model, cfg(3, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert_eq!(r.stats.model_calls, 3);
    assert!(r.answer.starts_with("Stopped:"), "{}", r.answer);
    assert!(r.answer.contains("list_dir ok"), "{}", r.answer);
    let tl = env.timeline(&r);
    assert!(tl.iter().any(|e| e.kind == EventKind::Budget));
}

#[tokio::test]
async fn deadline_ends_blocked() {
    let env = Env::new();
    let model =
        FakeModel::repeating(calls(&[("list_dir", "{}")])).with_delay(Duration::from_millis(600));
    let agent = env.agent(model, cfg(50, 1));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert!(r.answer.starts_with("Stopped: deadline"), "{}", r.answer);
}

#[tokio::test]
async fn cancel_ends_cancelled_and_logs_cancel_event() {
    let env = Env::new();
    let model = FakeModel::new(vec![finish("never")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let cancel = CancellationToken::new();
    cancel.cancel();
    let r = agent.run("goal", env.ws(), cancel).await;
    assert_eq!(r.status, Status::Cancelled);
    assert!(model.requests().is_empty());
    let tl = env.timeline(&r);
    assert!(tl.iter().any(|e| e.kind == EventKind::Cancel));
    assert_eq!(tl.last().unwrap().kind, EventKind::End);
}

#[tokio::test]
async fn cancel_during_model_call_ends_cancelled() {
    let env = Env::new();
    let model = FakeModel::new(vec![finish("never")]).with_delay(Duration::from_secs(30));
    let agent = env.agent(model, cfg(5, 60));
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let canceller = async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    };
    let (r, _) = tokio::join!(agent.run("goal", env.ws(), cancel), canceller);
    assert_eq!(r.status, Status::Cancelled);
}

#[tokio::test]
async fn model_error_ends_model_error() {
    let env = Env::new();
    // empty script and no fallback: the fake returns ModelError::Config
    let agent = env.agent(FakeModel::new(vec![]), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::ModelError);
    assert!(r.answer.contains("fake script exhausted"), "{}", r.answer);
}

#[tokio::test]
async fn refusal_ends_model_error() {
    let env = Env::new();
    let r1 = with_finish(text("no"), lm_model::Finish::Refusal);
    let agent = env.agent(FakeModel::new(vec![r1]), cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::ModelError);
}

#[tokio::test]
async fn empty_reply_is_nudged_once_then_blocked() {
    let env = Env::new();
    let model = FakeModel::repeating(text(""));
    let agent = env.agent(model.clone(), cfg(10, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert_eq!(r.stats.model_calls, 2);
    let last = model.requests().pop().unwrap();
    assert!(last.messages.iter().any(|m| matches!(m,
        Message::User { text } if text == "Reply with a tool call, or call finish with your answer.")));
}

#[tokio::test]
async fn calls_after_finish_in_same_turn_are_not_run() {
    let env = Env::new();
    let args = r#"{"path":"late.txt","content":"x"}"#;
    let fin = r#"{"answer":"done"}"#;
    let model = FakeModel::new(vec![calls(&[("finish", fin), ("write_file", args)])]);
    let agent = env.agent(model, cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert!(!env.ws().join("late.txt").exists());
}

#[tokio::test]
async fn reasoning_is_kept_in_history() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        with_reasoning(calls(&[("list_dir", "{}")]), "because"),
        finish("ok"),
    ]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    agent.run("goal", env.ws(), CancellationToken::new()).await;
    let second = &model.requests()[1];
    assert!(second.messages.iter().any(|m| matches!(m,
        Message::Assistant { reasoning: Some(r), .. } if r == "because")));
}

#[tokio::test]
async fn events_are_logged_in_order() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("list_dir", "{}")]), finish("ok")]);
    let agent = env.agent(model, cfg(5, 60));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    let kinds: Vec<EventKind> = env.timeline(&r).iter().map(|e| e.kind).collect();
    use EventKind::*;
    assert_eq!(
        kinds,
        vec![
            Goal,
            ModelRequest,
            ModelResponse,
            ToolCall,
            ToolResult,
            ModelRequest,
            ModelResponse,
            ToolCall,
            ToolResult,
            End
        ]
    );
    assert_eq!(r.stats.tool_calls, 2);
}

#[tokio::test]
async fn run_in_reuses_history_with_one_system_message() {
    let env = Env::new();
    let model = FakeModel::new(vec![text("one"), text("two")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let mut history = Vec::new();
    let r1 = agent
        .run_in(&mut history, "first", env.ws(), CancellationToken::new())
        .await;
    let r2 = agent
        .run_in(&mut history, "second", env.ws(), CancellationToken::new())
        .await;
    assert_ne!(r1.session, r2.session);
    let systems = history
        .iter()
        .filter(|m| matches!(m, Message::System { .. }))
        .count();
    assert_eq!(systems, 1);
    let users = history
        .iter()
        .filter(|m| matches!(m, Message::User { .. }))
        .count();
    assert_eq!(users, 2);
}
