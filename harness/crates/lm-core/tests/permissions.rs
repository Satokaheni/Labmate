mod common;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use lm_core::agent::{Agent, Status};
use lm_core::config::HarnessConfig;
use lm_core::conversation::Conversation;
use lm_core::permissions::{
    Access, ApprovalAnswer, ApprovalRequest, Approver, PermissionMode, access,
};
use lm_store::{EventKind, EventRow, Store};
use lm_tools::{BUILTIN_NAMES, Registry};
use serde_json::json;
use tokio_util::sync::CancellationToken;

const READ_ONLY_MSG: &str = "Refused: `shell` is not allowed in read-only mode. Work with what you can read, and say what you would change.";
const NOTHING_CAN_ANSWER_MSG: &str = "Refused: `shell` needs the user's approval in workspace-write mode, and nothing here can answer. Do not retry this call.";
const REJECTED_MSG: &str = "Refused: the user rejected this `shell` call. Do not retry it; continue without it, or finish and say what you need.";

/// Answers in order; `None` (or running out of answers) means nothing answered.
struct Scripted {
    answers: Mutex<VecDeque<Option<ApprovalAnswer>>>,
    asked: Mutex<Vec<ApprovalRequest>>,
    delay: Option<Duration>,
}

impl Scripted {
    fn new(answers: Vec<Option<ApprovalAnswer>>) -> Arc<Scripted> {
        Arc::new(Scripted {
            answers: Mutex::new(answers.into()),
            asked: Mutex::new(Vec::new()),
            delay: None,
        })
    }
    fn slow(answer: ApprovalAnswer, delay: Duration) -> Arc<Scripted> {
        Arc::new(Scripted {
            answers: Mutex::new(vec![Some(answer)].into()),
            asked: Mutex::new(Vec::new()),
            delay: Some(delay),
        })
    }
    fn asked(&self) -> Vec<ApprovalRequest> {
        self.asked.lock().unwrap().clone()
    }
    fn commands(&self) -> Vec<String> {
        self.asked().into_iter().map(|r| r.command).collect()
    }
}

#[async_trait::async_trait]
impl Approver for Scripted {
    async fn ask(&self, req: &ApprovalRequest) -> Option<ApprovalAnswer> {
        self.asked.lock().unwrap().push(req.clone());
        if let Some(d) = self.delay {
            tokio::time::sleep(d).await;
        }
        self.answers.lock().unwrap().pop_front().flatten()
    }
}

/// Never answers.
struct Silent;

#[async_trait::async_trait]
impl Approver for Silent {
    async fn ask(&self, _req: &ApprovalRequest) -> Option<ApprovalAnswer> {
        tokio::time::sleep(Duration::from_secs(60)).await;
        None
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
    fn db(&self) -> std::path::PathBuf {
        self.dir.path().join("events.db")
    }
    fn agent(&self, model: FakeModel, approver: Option<Arc<dyn Approver>>) -> Agent {
        self.agent_cfg(model, cfg(10, 60), approver)
    }
    fn agent_cfg(
        &self,
        model: FakeModel,
        c: HarnessConfig,
        approver: Option<Arc<dyn Approver>>,
    ) -> Agent {
        let names: Vec<String> = ["read_file", "write_file", "list_dir", "shell", "run_tests"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let agent = Agent::new(
            Box::new(model),
            Registry::standard(&names),
            Store::open(&self.db()).unwrap(),
            c,
            "You work in {workspace}.".into(),
            "fake-model".into(),
        );
        match approver {
            Some(a) => agent.with_approver(a),
            None => agent,
        }
    }
    fn events(&self, r: &lm_core::agent::RunResult, kind: EventKind) -> Vec<EventRow> {
        Store::open(&self.db())
            .unwrap()
            .timeline(&r.session)
            .unwrap()
            .events
            .into_iter()
            .filter(|e| e.kind == kind)
            .collect()
    }
    /// (content, is_error) of every tool result of the run, in order.
    fn results(&self, r: &lm_core::agent::RunResult) -> Vec<(String, bool)> {
        self.events(r, EventKind::ToolResult)
            .iter()
            .map(|e| {
                (
                    e.payload["content"].as_str().unwrap().to_string(),
                    e.payload["is_error"].as_bool().unwrap(),
                )
            })
            .collect()
    }
}

/// Every assistant tool-call id must have exactly one ToolResult.
fn assert_all_calls_answered(history: &[lm_model::Message]) {
    for m in history {
        if let lm_model::Message::Assistant { tool_calls, .. } = m {
            for tc in tool_calls {
                let n = history
                    .iter()
                    .filter(|h| {
                        matches!(h, lm_model::Message::ToolResult { call_id, .. } if *call_id == tc.id)
                    })
                    .count();
                assert_eq!(n, 1, "call {} has {n} results", tc.id);
            }
        }
    }
}

fn shell(command: &str) -> lm_model::ChatResponse {
    calls(&[("shell", &json!({ "command": command }).to_string())])
}

/// What the spec's table says for one tool, in the order read only, workspace write, full access.
fn spec_row(name: &str) -> [Access; 3] {
    use Access::{Allow, Ask, Refuse};
    match name {
        "read_file" | "list_dir" | "glob" | "grep" | "web_search" | "web_fetch" | "find_symbol"
        | "read_symbol" => [Allow, Allow, Allow],
        "write_file" | "edit_file" => [Refuse, Allow, Allow],
        "shell" | "run_tests" | "some_future_tool" => [Refuse, Ask, Allow],
        other => panic!("no row in the spec table for {other}"),
    }
}

#[test]
fn access_matches_the_spec_table() {
    use PermissionMode::{FullAccess, ReadOnly, WorkspaceWrite};
    assert_eq!(BUILTIN_NAMES.len(), 12);
    let names: Vec<&str> = BUILTIN_NAMES
        .iter()
        .copied()
        .chain(["some_future_tool"])
        .collect();
    for name in names {
        let [ro, ww, fa] = spec_row(name);
        assert_eq!(access(ReadOnly, name), ro, "read-only {name}");
        assert_eq!(access(WorkspaceWrite, name), ww, "workspace-write {name}");
        assert_eq!(access(FullAccess, name), fa, "full-access {name}");
    }
}

#[tokio::test]
async fn read_only_refuses_writes_and_runs() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        calls(&[(
            "write_file",
            &json!({"path": "a.txt", "content": "x"}).to_string(),
        )]),
        shell("touch marker"),
        finish("done"),
    ]);
    let agent = env.agent(model, None);
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::ReadOnly);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert!(!env.ws().join("a.txt").exists());
    assert!(!env.ws().join("marker").exists());
    let results = env.results(&r);
    assert_eq!(
        results[0].0,
        "Refused: `write_file` is not allowed in read-only mode. Work with what you can read, and say what you would change."
    );
    assert!(results[0].1);
    assert_eq!(results[1], (READ_ONLY_MSG.to_string(), true));
    let guards = env.events(&r, EventKind::Guard);
    let denies: Vec<_> = guards
        .iter()
        .filter(|g| g.payload["guard"] == "permission" && g.payload["action"] == "deny")
        .collect();
    assert_eq!(denies.len(), 2);
    assert!(env.events(&r, EventKind::Approval).is_empty());
}

#[tokio::test]
async fn workspace_write_asks_and_allow_once_runs_it() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("echo hi"), shell("echo hi"), finish("ok")]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AllowOnce),
        Some(ApprovalAnswer::AllowOnce),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    let results = env.results(&r);
    assert!(results[0].0.contains("hi") && !results[0].1);
    assert_eq!(
        approver.asked().len(),
        2,
        "an identical second call asks again"
    );
    let approvals = env.events(&r, EventKind::Approval);
    assert_eq!(approvals.len(), 4);
    assert_eq!(approvals[0].payload["phase"], "request");
    assert_eq!(approvals[0].payload["tool"], "shell");
    assert_eq!(approvals[0].payload["command"], "echo hi");
    assert_eq!(
        approvals[0].payload["folder"],
        env.ws().display().to_string()
    );
    assert_eq!(approvals[1].payload["phase"], "answer");
    assert_eq!(approvals[1].payload["answer"], "once");
    assert!(approvals[1].payload["waited_ms"].is_u64());
}

#[tokio::test]
async fn always_allow_covers_the_first_word_for_the_conversation() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("echo a"),
        shell("echo b"),
        shell("ls"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(approver.commands(), vec!["echo a", "ls"]);
    let results = env.results(&r);
    assert!(!results[0].1);
    assert!(!results[1].1, "echo b ran without asking");
    assert_eq!(results[2], (REJECTED_MSG.to_string(), true));
}

#[tokio::test]
async fn compound_lines_ask_unless_every_command_is_allowed() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("echo a"),
        shell("echo b && rm -rf x"),
        shell("echo b; echo c"),
        shell("echo $(whoami)"),
        shell("FOO=1 echo b"),
        shell("echo b > ../escape"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
        Some(ApprovalAnswer::Reject),
        Some(ApprovalAnswer::Reject),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(
        approver.commands(),
        vec![
            "echo a",
            "echo b && rm -rf x",
            "echo $(whoami)",
            "FOO=1 echo b",
            "echo b > ../escape",
        ]
    );
    let results = env.results(&r);
    assert!(!results[2].1, "echo b; echo c ran without asking");
}

#[tokio::test]
async fn always_on_an_uncheckable_line_allows_that_exact_line() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("echo $(whoami)"),
        shell("echo $(whoami)"),
        shell("echo $(date)"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(approver.commands(), vec!["echo $(whoami)", "echo $(date)"]);
    assert!(!env.results(&r)[1].1);
}

#[tokio::test]
async fn reject_tells_the_model_the_user_refused() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("touch marker"), finish("ok")]);
    let approver = Scripted::new(vec![Some(ApprovalAnswer::Reject)]);
    let agent = env.agent(model, Some(approver));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(env.results(&r)[0], (REJECTED_MSG.to_string(), true));
    assert!(!env.ws().join("marker").exists());
    let answers = env.events(&r, EventKind::Approval);
    assert_eq!(answers[1].payload["answer"], "reject");
}

#[tokio::test]
async fn nothing_can_answer_refuses() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("touch marker"), finish("ok")]);
    let agent = env.agent(model, None);
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(
        env.results(&r)[0],
        (NOTHING_CAN_ANSWER_MSG.to_string(), true)
    );
    assert!(!env.ws().join("marker").exists());
    let answers = env.events(&r, EventKind::Approval);
    assert_eq!(answers.last().unwrap().payload["answer"], "none");
}

#[tokio::test]
async fn full_access_never_asks() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("echo hi"), finish("ok")]);
    let approver = Scripted::new(vec![]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert!(approver.asked().is_empty());
    assert!(env.results(&r)[0].0.contains("hi"));
    assert!(env.events(&r, EventKind::Approval).is_empty());
    let goal = env.events(&r, EventKind::Goal);
    assert_eq!(goal[0].payload["permission_mode"], "full-access");
    let end = env.events(&r, EventKind::End);
    assert_eq!(end[0].payload["stats"]["approval_wait_s"], json!(0.0));
}

#[tokio::test]
async fn the_deadline_pauses_while_waiting() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("echo hi"), finish("ok")]);
    let approver = Scripted::slow(ApprovalAnswer::AllowOnce, Duration::from_millis(1500));
    let agent = env.agent_cfg(model, cfg(10, 1), Some(approver));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert!(env.results(&r)[0].0.contains("hi"));
    let end = env.events(&r, EventKind::End);
    let waited = end[0].payload["stats"]["approval_wait_s"].as_f64().unwrap();
    assert!(waited >= 1.4, "waited {waited}");
    // The call itself is instant: its duration leaves out the approval wait.
    let result = env.events(&r, EventKind::ToolResult);
    let duration_ms = result[0].payload["duration_ms"].as_u64().unwrap();
    assert!(
        duration_ms < 500,
        "duration_ms {duration_ms} includes the wait"
    );
}

/// Reads the session's timeline from the store when asked, and records whether the approval
/// request is already there.
struct Inspecting {
    db: std::path::PathBuf,
    seen: Mutex<Vec<bool>>,
}

#[async_trait::async_trait]
impl Approver for Inspecting {
    async fn ask(&self, req: &ApprovalRequest) -> Option<ApprovalAnswer> {
        let store = Store::open(&self.db).unwrap();
        let session = store.latest_session().unwrap().unwrap();
        let stored = store.timeline(&session).unwrap().events.iter().any(|e| {
            e.kind == EventKind::Approval
                && e.payload["phase"].as_str() == Some("request")
                && e.payload["call_id"].as_str() == Some(req.call_id.as_str())
        });
        self.seen.lock().unwrap().push(stored);
        Some(ApprovalAnswer::AllowOnce)
    }
}

#[tokio::test]
async fn an_approval_request_is_stored_before_the_wait() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("echo hi"), finish("ok")]);
    let approver = Arc::new(Inspecting {
        db: env.db(),
        seen: Mutex::new(Vec::new()),
    });
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    assert_eq!(*approver.seen.lock().unwrap(), vec![true]);
}

#[tokio::test]
async fn always_on_a_reserved_word_line_does_not_cover_another_line() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("if true; then echo a; fi"),
        shell("if true; then touch marker; fi"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(
        approver.commands(),
        vec!["if true; then echo a; fi", "if true; then touch marker; fi"]
    );
    assert!(!env.ws().join("marker").exists());
}

#[tokio::test]
async fn always_on_a_double_bracket_line_does_not_cover_an_arithmetic_subscript() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("[[ -f Cargo.toml ]]"),
        shell("[[ 'a[$(touch marker)]' -eq 0 ]]"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(
        approver.commands(),
        vec!["[[ -f Cargo.toml ]]", "[[ 'a[$(touch marker)]' -eq 0 ]]"]
    );
    assert!(!env.ws().join("marker").exists());
}

#[tokio::test]
async fn always_on_trap_does_not_cover_a_trap_that_runs_code() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("trap 'echo bye' EXIT; echo hi"),
        shell("trap 'touch marker' EXIT"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(
        approver.commands(),
        vec!["trap 'echo bye' EXIT; echo hi", "trap 'touch marker' EXIT"]
    );
    assert!(!env.ws().join("marker").exists());
}

#[tokio::test]
async fn always_on_printf_does_not_cover_a_printf_that_assigns() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        shell("printf '%s\\n' a; set -e; echo a"),
        shell("printf -v PS4 '%s' '$(touch marker)'; set -x; echo hi"),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![
        Some(ApprovalAnswer::AlwaysAllow),
        Some(ApprovalAnswer::Reject),
    ]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(
        approver.commands(),
        vec![
            "printf '%s\\n' a; set -e; echo a",
            "printf -v PS4 '%s' '$(touch marker)'; set -x; echo hi"
        ]
    );
    assert!(!env.ws().join("marker").exists());
}

#[tokio::test]
async fn cancel_while_waiting_ends_the_run_without_running_the_tool() {
    let env = Env::new();
    let model = FakeModel::new(vec![shell("touch marker"), finish("ok")]);
    let agent = env.agent(model, Some(Arc::new(Silent)));
    let token = CancellationToken::new();
    let canceller = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        canceller.cancel();
    });
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let started = Instant::now();
    let r = agent.run_turn(&mut conv, "goal", token).await;
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(r.status, Status::Cancelled);
    assert!(!env.ws().join("marker").exists());
    let results = env.results(&r);
    assert_eq!(
        results[0],
        ("cancelled while waiting for approval".to_string(), true)
    );
    let answers = env.events(&r, EventKind::Approval);
    assert_eq!(answers.last().unwrap().payload["answer"], "cancelled");
    assert_all_calls_answered(&conv.history);
}

#[tokio::test]
async fn always_allow_survives_resume() {
    let env = Env::new();
    let first = env.agent(
        FakeModel::new(vec![shell("echo a"), finish("a")]),
        Some(Scripted::new(vec![Some(ApprovalAnswer::AlwaysAllow)])),
    );
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    first
        .run_turn(&mut conv, "one", CancellationToken::new())
        .await;
    let id = conv.id().unwrap().0.clone();

    let approver = Scripted::new(vec![]);
    let second = env.agent(
        FakeModel::new(vec![shell("echo z"), finish("z")]),
        Some(approver.clone()),
    );
    let mut resumed = second.resume(&id, PermissionMode::WorkspaceWrite).unwrap();
    let r = second
        .run_turn(&mut resumed, "two", CancellationToken::new())
        .await;
    assert!(approver.asked().is_empty(), "echo z was asked about");
    assert!(env.results(&r)[0].0.contains('z'));
}

#[tokio::test]
async fn invalid_run_tests_arguments_are_not_asked() {
    let env = Env::new();
    let model = FakeModel::new(vec![
        calls(&[("run_tests", &json!({"path": "../outside"}).to_string())]),
        finish("ok"),
    ]);
    let approver = Scripted::new(vec![]);
    let agent = env.agent(model, Some(approver.clone()));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::WorkspaceWrite);
    let r = agent
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert!(approver.asked().is_empty());
    let results = env.results(&r);
    assert!(results[0].1);
    assert!(
        results[0].0.contains("outside the workspace"),
        "{}",
        results[0].0
    );
}
