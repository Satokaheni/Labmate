mod common;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::*;
use lm_core::agent::{Agent, Status};
use lm_core::config::HarnessConfig;
use lm_core::conversation::Conversation;
use lm_core::permissions::PermissionMode;
use lm_model::{Message, ToolSpec};
use lm_store::{EventKind, Store};
use lm_tools::{Registry, Tool, ToolCtx, ToolOutput};
use tokio_util::sync::CancellationToken;

/// Blocks until cancelled (or 30 s), like a long shell command that honours `ctx.cancel`.
struct SlowTool;

#[async_trait::async_trait]
impl Tool for SlowTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "slow_tool".into(),
            description: "slow".into(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        }
    }
    async fn call(&self, _args: serde_json::Value, ctx: &ToolCtx) -> ToolOutput {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(30)) => ToolOutput::ok("slept"),
            _ = ctx.cancel.cancelled() => ToolOutput::err("cancelled"),
        }
    }
}

/// Returns `n` chars of text.
struct BigTool(usize);

#[async_trait::async_trait]
impl Tool for BigTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "big_tool".into(),
            description: "big".into(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        }
    }
    async fn call(&self, _args: serde_json::Value, _ctx: &ToolCtx) -> ToolOutput {
        ToolOutput::ok("x".repeat(self.0))
    }
}

#[tokio::test]
async fn tool_result_event_keeps_full_text() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("big_tool", "{}")]), finish("ok")]);
    let mut c = cfg(5, 60);
    c.tool_result_chars = 1000;
    let agent = env.agent_with(model.clone(), c, |r| r.with_tool(Box::new(BigTool(40_000))));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    let reqs = model.requests();
    let (hist, _) = tool_results(&reqs[1]).remove(0);
    assert!(hist.chars().count() <= 1100, "{}", hist.chars().count());
    assert!(hist.contains("chars omitted"));
    let tl = env.timeline(&r);
    let ev = tl.iter().find(|e| e.kind == EventKind::ToolResult).unwrap();
    assert_eq!(ev.payload["full_content"].as_str().unwrap().len(), 40_000);
    assert_eq!(ev.payload["full_chars"], 40_000);
    assert!(
        ev.payload["content"]
            .as_str()
            .unwrap()
            .contains("chars omitted")
    );
}

#[tokio::test]
async fn short_result_has_no_full_content() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("big_tool", "{}")]), finish("ok")]);
    let agent = env.agent_with(model, cfg(5, 60), |r| r.with_tool(Box::new(BigTool(50))));
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    let tl = env.timeline(&r);
    let ev = tl.iter().find(|e| e.kind == EventKind::ToolResult).unwrap();
    assert!(ev.payload.get("full_content").is_none());
    assert!(ev.payload.get("full_chars").is_none());
}

/// Every assistant tool-call id must have exactly one ToolResult.
fn assert_all_calls_answered(history: &[Message]) {
    for m in history {
        if let Message::Assistant { tool_calls, .. } = m {
            for tc in tool_calls {
                let n = history
                    .iter()
                    .filter(
                        |h| matches!(h, Message::ToolResult { call_id, .. } if *call_id == tc.id),
                    )
                    .count();
                assert_eq!(n, 1, "call {} has {n} results", tc.id);
            }
        }
    }
}

fn cfg(max_iterations: u32, deadline_s: u64) -> HarnessConfig {
    HarnessConfig {
        max_iterations,
        deadline_s,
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
        self.agent_with(model, c, |r| r)
    }
    fn agent_prompt(&self, model: FakeModel, prompt: &str) -> Agent {
        let names: Vec<String> = ["list_dir", "write_file", "read_file"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        Agent::new(
            Box::new(model),
            Registry::standard(&names),
            Store::open(&self.db).unwrap(),
            cfg(5, 60),
            prompt.into(),
            "fake-model".into(),
        )
    }
    fn agent_with(
        &self,
        model: FakeModel,
        c: HarnessConfig,
        f: impl FnOnce(Registry) -> Registry,
    ) -> Agent {
        let names: Vec<String> = ["list_dir", "write_file", "read_file"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        Agent::new(
            Box::new(model),
            f(Registry::standard(&names)),
            Store::open(&self.db).unwrap(),
            c,
            "You work in {workspace}.".into(),
            "fake-model".into(),
        )
    }
    fn timeline(&self, r: &lm_core::agent::RunResult) -> Vec<lm_store::EventRow> {
        Store::open(&self.db)
            .unwrap()
            .timeline(&r.session)
            .unwrap()
            .events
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
async fn system_prompt_lists_exactly_the_enabled_tools() {
    let env = Env::new();
    let model = FakeModel::new(vec![finish("x")]);
    let agent = env.agent_prompt(model.clone(), "Tools: {tools}. Dir: {workspace}.");
    agent.run("goal", env.ws(), CancellationToken::new()).await;
    match &model.requests()[0].messages[0] {
        Message::System { text } => {
            assert!(
                text.starts_with("Tools: list_dir, write_file, read_file, finish. Dir: "),
                "{text}"
            );
            assert!(!text.contains("{tools}"));
        }
        m => panic!("first message not system: {m:?}"),
    }
}

#[test]
fn config_hash_covers_model_settings_and_prompt_text() {
    let env = Env::new();
    let make = |prompt: &str, fp: &str| {
        env.agent_prompt(FakeModel::new(vec![]), prompt)
            .with_model_fingerprint(fp.into())
            .config_hash()
    };
    let base = make("prompt A", "max_tokens=8192");
    assert_eq!(base, make("prompt A", "max_tokens=8192"));
    assert_ne!(base, make("prompt B", "max_tokens=8192"));
    assert_ne!(base, make("prompt A", "max_tokens=4096"));
    // The stage 2 instruction shapes a run too.
    let with_summary = |text: &str| {
        env.agent_prompt(FakeModel::new(vec![]), "prompt A")
            .with_model_fingerprint("max_tokens=8192".into())
            .with_summary_prompt(text.into())
            .config_hash()
    };
    assert_ne!(base, with_summary("Summarize."));
    assert_ne!(
        with_summary("Summarize."),
        with_summary("Summarize briefly.")
    );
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
async fn overflow_with_context_disabled_is_a_model_error() {
    // Off in the config with the limits known (the S2 arm), and on in the config without them.
    let mut off = cfg(5, 60);
    off.context.enabled = false;
    for (c, limits) in [(off, true), (cfg(5, 60), false)] {
        let env = Env::new();
        let model = FakeModel::steps(vec![overflow(), Step::Reply(finish("never"))]);
        let mut agent = env
            .agent(model.clone(), c)
            .with_summary_prompt("Summarize.".into());
        if limits {
            agent = agent.with_context_limits(12_000, 2_000, 0);
        }
        let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
        assert_eq!(r.status, Status::ModelError);
        assert!(
            r.answer.contains("exceeds the available context size"),
            "{}",
            r.answer
        );
        assert_eq!(model.requests().len(), 1, "no retry");
        assert_eq!(r.stats.model_calls, 1);
        assert!(
            env.timeline(&r)
                .iter()
                .all(|e| e.kind != EventKind::Compaction)
        );
    }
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
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert!(!env.ws().join("late.txt").exists());
    assert_all_calls_answered(&conv.history);
    assert!(conv.history.iter().any(|m| matches!(m,
        Message::ToolResult { call_id, content, .. } if call_id == "c1" && content.starts_with("not run:"))));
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
async fn run_turn_reuses_history_with_one_system_message() {
    let env = Env::new();
    let model = FakeModel::new(vec![text("one"), text("two")]);
    let agent = env.agent(model.clone(), cfg(5, 60));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r1 = agent
        .run_turn(&mut conv, "first", CancellationToken::new())
        .await;
    let r2 = agent
        .run_turn(&mut conv, "second", CancellationToken::new())
        .await;
    assert_ne!(r1.session, r2.session);
    let systems = conv
        .history
        .iter()
        .filter(|m| matches!(m, Message::System { .. }))
        .count();
    assert_eq!(systems, 1);
    let users = conv
        .history
        .iter()
        .filter(|m| matches!(m, Message::User { .. }))
        .count();
    assert_eq!(users, 2);
}

#[tokio::test]
async fn deadline_during_tool_pads_remaining_calls() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("slow_tool", "{}"), ("list_dir", "{}")])]);
    let agent = env.agent_with(model, cfg(5, 1), |r| r.with_tool(Box::new(SlowTool)));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Blocked);
    assert_all_calls_answered(&conv.history);
    let tl = env.timeline(&r);
    assert!(
        tl.iter()
            .any(|e| e.kind == EventKind::Budget && e.payload["reason"] == "deadline")
    );
    // the padded list_dir never ran, so it is not claimed as a last action
    assert!(r.answer.contains("slow_tool error"), "{}", r.answer);
    assert!(!r.answer.contains("list_dir"), "{}", r.answer);
}

#[tokio::test]
async fn cancel_between_tool_calls_stops_and_pads() {
    let env = Env::new();
    let model = FakeModel::new(vec![calls(&[("slow_tool", "{}"), ("list_dir", "{}")])]);
    let agent = env.agent_with(model, cfg(5, 60), |r| r.with_tool(Box::new(SlowTool)));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let canceller = async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    };
    let (r, _) = tokio::join!(agent.run_turn(&mut conv, "goal", cancel), canceller);
    assert_eq!(r.status, Status::Cancelled);
    assert_all_calls_answered(&conv.history);
    let tl = env.timeline(&r);
    let tool_calls = tl.iter().filter(|e| e.kind == EventKind::ToolCall).count();
    assert_eq!(tool_calls, 1, "second call must not be dispatched");
    let kinds: Vec<EventKind> = tl.iter().map(|e| e.kind).collect();
    assert_eq!(
        &kinds[kinds.len() - 2..],
        &[EventKind::Cancel, EventKind::End]
    );
}

#[tokio::test]
async fn blocked_answer_lists_only_this_goals_real_calls() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        // goal 1: a failing read, then finish
        calls(&[("read_file", r#"{"path":"missing.txt"}"#)]),
        finish("first"),
        // goal 2: list_dir, a finish with no answer (error), list_dir, then the budget runs out
        calls(&[("list_dir", "{}")]),
        calls(&[("finish", "{}")]),
        calls(&[("list_dir", "{}")]),
    ]);
    let agent = env.agent(model, cfg(3, 60));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r1 = agent
        .run_turn(&mut conv, "one", CancellationToken::new())
        .await;
    assert_eq!(r1.status, Status::Done);
    let r2 = agent
        .run_turn(&mut conv, "two", CancellationToken::new())
        .await;
    assert_eq!(r2.status, Status::Blocked);
    assert!(
        r2.answer
            .ends_with("Last actions: list_dir ok, list_dir ok."),
        "{}",
        r2.answer
    );
}

/// Agent with write_file and shell, for the guard tests.
fn guarded_agent(env: &Env, model: FakeModel) -> Agent {
    let names: Vec<String> = ["write_file", "shell"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    Agent::new(
        Box::new(model),
        Registry::standard(&names),
        Store::open(&env.db).unwrap(),
        cfg(8, 60),
        "You work in {workspace}.".into(),
        "fake-model".into(),
    )
}

/// Gives each scripted response's calls ids unique across the script.
fn uniq(script: Vec<lm_model::ChatResponse>) -> Vec<lm_model::ChatResponse> {
    script
        .into_iter()
        .enumerate()
        .map(|(n, mut r)| {
            for tc in &mut r.tool_calls {
                tc.id = format!("t{n}-{}", tc.id);
            }
            r
        })
        .collect()
}

const WRITE_A: &str = r#"{"path":"a.py","content":"print(1)\n"}"#;
const RUN_A: &str = r#"{"command":"python3 a.py"}"#;

#[tokio::test]
async fn unverified_finish_is_refused_then_verified_finish_is_done() {
    let env = Env::new();
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", WRITE_A)]),
        finish("first"),
        calls(&[("shell", RUN_A)]),
        finish("second"),
    ]));
    let agent = guarded_agent(&env, model.clone());
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.answer, "second");
    assert_eq!(r.stats.guard_refusals, 1);
    assert_eq!(r.stats.failed_tool_calls, 0);
    assert_all_calls_answered(&conv.history);
    let refused = &tool_results(&model.requests()[2]);
    assert!(
        refused
            .iter()
            .any(|(c, e)| c.starts_with("Not finished:") && *e)
    );
}

#[tokio::test]
async fn tool_result_event_records_the_meta_the_guards_used() {
    let env = Env::new();
    let model = FakeModel::new(uniq(vec![
        calls(&[("shell", r#"{"command":"echo hi"}"#)]),
        finish("done"),
    ]));
    let agent = guarded_agent(&env, model);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    let events = env.timeline(&r);
    let result = events
        .iter()
        .find(|e| e.kind == EventKind::ToolResult)
        .expect("a tool_result event");
    assert_eq!(result.payload["meta"]["exit_code"], 0);
}

#[tokio::test]
async fn text_only_answer_goes_through_guards() {
    let env = Env::new();
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", WRITE_A)]),
        text("first"),
        calls(&[("shell", RUN_A)]),
        text("second"),
    ]));
    let agent = guarded_agent(&env, model.clone());
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.answer, "second");
    assert_eq!(r.stats.guard_refusals, 1);
    let last = model.requests()[2].messages.last().cloned().unwrap();
    assert!(matches!(last, Message::User { text } if text.starts_with("Not finished:")));
}

#[tokio::test]
async fn unverifiable_edit_ends_blocked_after_max_refusals() {
    let env = Env::new();
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", WRITE_A)]),
        finish("one"),
        finish("two"),
        finish("three"),
    ]));
    let agent = guarded_agent(&env, model.clone());
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Blocked);
    assert_eq!(r.stats.guard_refusals, 2);
    assert_eq!(r.stats.model_calls, 4);
    assert!(
        r.answer.contains("code edits never verified: a.py"),
        "{}",
        r.answer
    );
    assert!(r.answer.contains("not verified"), "{}", r.answer);
    assert!(r.answer.contains("three"), "{}", r.answer);
    assert_all_calls_answered(&conv.history);
}

#[tokio::test]
async fn guard_events_are_logged() {
    let env = Env::new();
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", WRITE_A)]),
        finish("one"),
        calls(&[("shell", RUN_A)]),
        finish("two"),
    ]));
    let agent = guarded_agent(&env, model);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    let ev: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard)
        .collect();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].payload["action"], "refuse");
    assert_eq!(ev[0].payload["guard"], "verification");
    assert!(
        ev[0].payload["message"]
            .as_str()
            .unwrap()
            .starts_with("Not finished:")
    );
}

const NUDGE_READ: &str = "You have called read_file with the same arguments 3 times and got the same result each time. Try a different approach, or finish with what you have.";

fn loop_agent(env: &Env, model: FakeModel) -> Agent {
    env.agent(model, cfg(8, 60))
}

#[tokio::test]
async fn loop_stop_ends_blocked_with_reason() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "same").unwrap();
    let read = calls(&[("read_file", r#"{"path":"a.txt"}"#)]);
    let model = FakeModel::new(uniq(vec![read; 6]));
    let agent = loop_agent(&env, model.clone());
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Blocked);
    assert!(
        r.answer.contains("loop: read_file repeated 4 times"),
        "{}",
        r.answer
    );
    assert_eq!(r.stats.model_calls, 4);
    assert_eq!(r.stats.guard_refusals, 0);
    assert_all_calls_answered(&conv.history);
    let reqs = model.requests();
    let last = reqs[3].messages.last().cloned().unwrap();
    assert!(
        matches!(&last, Message::User { text } if text == NUDGE_READ),
        "{last:?}"
    );
    // The nudge comes after the turn's tool result, never between results.
    let n = reqs[3].messages.len();
    assert!(matches!(
        reqs[3].messages[n - 2],
        Message::ToolResult { .. }
    ));
    let ev: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard)
        .collect();
    assert_eq!(ev.len(), 2);
    assert_eq!(ev[0].payload["guard"], "loop");
    assert_eq!(ev[0].payload["action"], "nudge");
    assert_eq!(ev[1].payload["action"], "stop");
}

#[tokio::test]
async fn loop_stop_pads_remaining_calls_of_the_turn() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "same").unwrap();
    let read = ("read_file", r#"{"path":"a.txt"}"#);
    // 2 calls per turn: the 4th identical call is the second call of turn 2.
    let two = calls(&[read, read]);
    let three = calls(&[read, read, read]);
    let model = FakeModel::new(uniq(vec![two, three]));
    let agent = loop_agent(&env, model);
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Blocked);
    assert!(r.answer.contains("repeated 4 times"), "{}", r.answer);
    assert_all_calls_answered(&conv.history);
}

#[tokio::test]
async fn two_nudges_in_one_turn_are_one_combined_user_message() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "same").unwrap();
    std::fs::write(env.ws().join("b.txt"), "other").unwrap();
    let both = calls(&[
        ("read_file", r#"{"path":"a.txt"}"#),
        ("read_file", r#"{"path":"b.txt"}"#),
    ]);
    let model = FakeModel::new(uniq(vec![both.clone(), both.clone(), both, finish("ok")]));
    let agent = loop_agent(&env, model.clone());
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert_all_calls_answered(&conv.history);
    let last = model.requests()[3].messages.last().cloned().unwrap();
    let Message::User { text } = last else {
        panic!("expected a user message")
    };
    assert_eq!(text, format!("{NUDGE_READ}\n\n{NUDGE_READ}"));
    let n = model.requests()[3]
        .messages
        .iter()
        .filter(|m| matches!(m, Message::User { text } if text.starts_with("You have called")))
        .count();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn repeated_malformed_call_is_caught() {
    let env = Env::new();
    let bad = calls(&[("read_file", "{not json")]);
    let model = FakeModel::new(uniq(vec![bad; 6]));
    let agent = loop_agent(&env, model);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert!(
        r.answer.contains("loop: read_file repeated 4 times"),
        "{}",
        r.answer
    );
    assert_eq!(r.stats.failed_tool_calls, 4);
}

#[tokio::test]
async fn repeated_unknown_tool_call_is_stopped() {
    let env = Env::new();
    let model = FakeModel::new(uniq(vec![calls(&[("nope", "{}")]); 6]));
    let agent = loop_agent(&env, model);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert!(
        r.answer.contains("loop: nope repeated 4 times"),
        "{}",
        r.answer
    );
}

#[tokio::test]
async fn loop_detection_off_runs_to_the_budget() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "same").unwrap();
    let mut c = cfg(6, 60);
    c.guards.loop_detection = false;
    let read = calls(&[("read_file", r#"{"path":"a.txt"}"#)]);
    let model = FakeModel::new(uniq(vec![read; 8]));
    let agent = env.agent(model, c);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert!(r.answer.contains("iteration budget"), "{}", r.answer);
}

#[tokio::test]
async fn marker_hit_is_logged_and_is_not_a_counted_refusal() {
    let env = Env::new();
    let write_fail = r#"{"path":"a.py","content":"print('Test failed')\n"}"#;
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", write_fail)]),
        calls(&[("shell", RUN_A)]),
        finish("first"),
        calls(&[("write_file", WRITE_A)]),
        calls(&[("shell", RUN_A)]),
        finish("second"),
    ]));
    let agent = guarded_agent(&env, model.clone());
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.answer, "second");
    // Only the refused `finish` counts; the marker hit itself does not.
    assert_eq!(r.stats.guard_refusals, 1);
    let guard_events: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard)
        .collect();
    let markers: Vec<_> = guard_events
        .iter()
        .filter(|e| e.payload["action"] == "marker")
        .collect();
    assert_eq!(markers.len(), 1, "{guard_events:?}");
    assert_eq!(markers[0].payload["guard"], "verification");
    assert_eq!(markers[0].payload["message"], "Test failed");
    let refused = tool_results(&model.requests()[3]);
    assert!(
        refused.iter().any(|(c, e)| c
            .starts_with("Your last check of a.py exited 0 but printed: \"Test failed\"")
            && *e),
        "{refused:?}"
    );
}

#[tokio::test]
async fn denied_edit_is_a_failed_call_not_a_refusal() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "old").unwrap();
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", r#"{"path":"a.txt","content":"new"}"#)]),
        finish("done"),
    ]));
    let agent = env.agent(model.clone(), cfg(5, 60));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.stats.failed_tool_calls, 1);
    assert_eq!(r.stats.guard_refusals, 0);
    assert_eq!(
        std::fs::read_to_string(env.ws().join("a.txt")).unwrap(),
        "old"
    );
    let results = tool_results(&model.requests()[1]);
    assert_eq!(
        results,
        vec![("Read a.txt before editing it.".to_string(), true)]
    );
    let deny: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard)
        .collect();
    assert_eq!(deny.len(), 1);
    assert_eq!(deny[0].payload["guard"], "read_before_edit");
    assert_eq!(deny[0].payload["action"], "deny");
    assert_eq!(deny[0].payload["message"], "Read a.txt before editing it.");
}

#[tokio::test]
async fn out_of_scope_edit_is_denied_once_as_a_failed_call() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.py"), "old").unwrap();
    std::fs::write(env.ws().join("b.py"), "old").unwrap();
    let mut c = cfg(5, 60);
    c.guards.read_before_edit = false;
    c.guards.verification = false;
    let edit = r#"{"path":"b.py","content":"new"}"#;
    let model = FakeModel::new(uniq(vec![
        calls(&[("write_file", edit)]),
        calls(&[("write_file", edit)]),
        finish("done"),
    ]));
    let agent = env.agent(model.clone(), c);
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "Fix a.py", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(r.stats.failed_tool_calls, 1);
    assert_eq!(r.stats.guard_refusals, 0);
    let results = tool_results(&model.requests()[1]);
    assert!(
        results[0].1
            && results[0]
                .0
                .starts_with("The goal names a.py; b.py is not one of them.")
    );
    assert_eq!(
        std::fs::read_to_string(env.ws().join("b.py")).unwrap(),
        "new"
    );
    let deny: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard)
        .collect();
    assert_eq!(deny.len(), 1);
    assert_eq!(deny[0].payload["guard"], "scope");
    assert_eq!(deny[0].payload["action"], "deny");
}

#[tokio::test]
async fn a_normal_turn_is_saved() {
    let env = Env::new();
    let agent = env.agent(FakeModel::new(vec![finish("done")]), cfg(5, 60));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert!(r.saved);
    assert_eq!(conv.turns, 1);
}

#[tokio::test]
async fn a_turn_that_lost_the_race_is_not_saved() {
    let env = Env::new();
    let agent = env.agent(
        FakeModel::new(vec![finish("one"), finish("two")]),
        cfg(5, 60),
    );
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let first = agent
        .run_turn(&mut conv, "first", CancellationToken::new())
        .await;
    assert!(first.saved);

    // Another writer moves the conversation on before this one's next turn is saved.
    let other = Store::open(&env.db).unwrap();
    let id = conv.id().cloned().unwrap();
    let s = other
        .new_session(&id, 2, "elsewhere", "fake-model", "h")
        .unwrap();
    assert!(
        other
            .finish_turn(&s, "done", &id, 1, "fake-model", "[]")
            .unwrap()
    );

    let second = agent
        .run_turn(&mut conv, "second", CancellationToken::new())
        .await;
    assert_eq!(second.status, Status::Done);
    assert!(!second.saved);
    assert_eq!(conv.turns, 1);
    // The lost turn is in the store, ended, beside the one that won: only the history is missing.
    let turns = other.turns(&id).unwrap();
    let lost: Vec<_> = turns
        .iter()
        .filter(|t| t.session == second.session)
        .collect();
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0].status, "done");
    assert!(lost[0].ended_at.is_some());
    assert_eq!(turns.iter().filter(|t| t.turn == 2).count(), 2);
}

// A cancel ends the wait for a tool after the same grace time the deadline gets.

/// Never looks at its cancel (like a search over a huge folder), or cleans up when cancelled.
struct Deaf {
    cleans_up: bool,
    cleaned: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl Tool for Deaf {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "deaf_tool".into(),
            description: "deaf".into(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        }
    }
    async fn call(&self, _args: serde_json::Value, ctx: &ToolCtx) -> ToolOutput {
        if self.cleans_up {
            ctx.cancel.cancelled().await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            self.cleaned.store(true, Ordering::SeqCst);
            return ToolOutput::err("cancelled, cleaned up");
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
        ToolOutput::ok("slept")
    }
}

/// Runs one turn that calls the tool, and cancels it 100 ms in. Returns how long the stop took.
async fn stop_during(cleans_up: bool) -> (Status, Duration, bool) {
    let env = Env::new();
    let cleaned = Arc::new(AtomicBool::new(false));
    let tool = Deaf {
        cleans_up,
        cleaned: cleaned.clone(),
    };
    let model = FakeModel::new(vec![calls(&[("deaf_tool", "{}")])]);
    let agent = env.agent_with(model, cfg(5, 600), |r| r.with_tool(Box::new(tool)));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let canceller = async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    };
    let started = Instant::now();
    let (r, _) = tokio::join!(agent.run_turn(&mut conv, "goal", cancel), canceller);
    (r.status, started.elapsed(), cleaned.load(Ordering::SeqCst))
}

#[tokio::test]
async fn a_tool_that_never_looks_at_its_cancel_ends_within_the_grace_time() {
    let (status, took, _) = stop_during(false).await;
    assert_eq!(status, Status::Cancelled);
    assert!(took < Duration::from_secs(5), "took {took:?}");
}

#[tokio::test]
async fn a_tool_that_cleans_up_on_cancel_gets_to() {
    let (status, took, cleaned) = stop_during(true).await;
    assert_eq!(status, Status::Cancelled);
    assert!(cleaned, "the tool finished its clean-up");
    assert!(took < Duration::from_secs(5), "took {took:?}");
}
