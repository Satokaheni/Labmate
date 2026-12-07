mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use lm_core::agent::{Agent, Status};
use lm_core::config::HarnessConfig;
use lm_core::context::{STUB_PREFIX, SUMMARY_LABEL};
use lm_core::conversation::{Conversation, ResumeError};
use lm_core::permissions::PermissionMode;
use lm_model::{ChatResponse, Message, ToolSpec};
use lm_store::Store;
use lm_tools::{Registry, Tool, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const SUMMARY_PROMPT: &str = "Summarize the work so far in the fixed sections.";
const SUMMARY_TEXT: &str = "## Goal\ngoal\n## Done so far\ncalled big_tool many times";

/// Returns 2,000 chars of `x` (or `chars` when given).
struct BigTool;

#[async_trait::async_trait]
impl Tool for BigTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "big_tool".into(),
            description: "big".into(),
            parameters: json!({"type": "object", "properties": {}}),
        }
    }
    async fn call(&self, args: Value, _ctx: &ToolCtx) -> ToolOutput {
        let n = args.get("chars").and_then(Value::as_u64).unwrap_or(2000);
        ToolOutput::ok("x".repeat(n as usize))
    }
}

fn cfg() -> HarnessConfig {
    HarnessConfig {
        max_iterations: 60,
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
    fn store(&self) -> Store {
        Store::open(&self.db()).unwrap()
    }
    fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.db()).unwrap()
    }
    fn agent(&self, model: FakeModel) -> Agent {
        let names: Vec<String> = ["list_dir", "shell"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        Agent::new(
            Box::new(model),
            Registry::standard(&names).with_tool(Box::new(BigTool)),
            self.store(),
            cfg(),
            "You work in {workspace}.".into(),
            "fake-model".into(),
        )
    }
    /// A 12,000-token window (2,000 kept for the reply) with the summary stage on.
    fn summarizing(&self, model: FakeModel) -> Agent {
        self.agent(model)
            .with_context_limits(12_000, 2_000, 0)
            .with_summary_prompt(SUMMARY_PROMPT.into())
    }
}

/// The saved history of `id`, parsed the way the store writes it.
fn saved(env: &Env, id: &str) -> Vec<Message> {
    let (_, text) = env
        .store()
        .conversation(&lm_store::ConversationId(id.into()))
        .unwrap()
        .unwrap();
    let v: Value = serde_json::from_str(&text.expect("history")).unwrap();
    assert_eq!(v["format"], 1);
    serde_json::from_value(v["messages"].clone()).unwrap()
}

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

fn texty(i: usize) -> ChatResponse {
    with_text(
        with_call_id(
            calls(&[("big_tool", &format!("{{\"n\":{i}}}"))]),
            &format!("t{i}"),
        ),
        &"y".repeat(1000),
    )
}

#[tokio::test]
async fn run_makes_a_one_turn_conversation() {
    let env = Env::new();
    let agent = env.agent(FakeModel::new(vec![finish("ok")]));
    let r = agent
        .run("Fix the parser bug", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    let rows = env.store().conversations().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].turns, 1);
    assert_eq!(rows[0].title, "Fix the parser bug");
    assert_eq!(r.conversation.as_ref(), Some(&rows[0].id));
}

#[tokio::test]
async fn each_turn_saves_the_history_the_next_turn_starts_from() {
    let env = Env::new();
    let agent = env.agent(FakeModel::new(vec![finish("one"), finish("two")]));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r1 = agent
        .run_turn(&mut conv, "first", CancellationToken::new())
        .await;
    let r2 = agent
        .run_turn(&mut conv, "second", CancellationToken::new())
        .await;
    assert_eq!(r1.status, Status::Done);
    assert_eq!(r2.status, Status::Done);
    let id = conv.id().unwrap().0.clone();
    assert_eq!(saved(&env, &id), conv.history);
    assert_eq!(conv.turns, 2);
    let (row, _) = env
        .store()
        .conversation(&lm_store::ConversationId(id.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(row.turns, 2);
    let turns: Vec<u32> = env
        .store()
        .conversation_sessions(&lm_store::ConversationId(id))
        .unwrap()
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert_eq!(turns, vec![1, 2]);
}

#[tokio::test]
async fn resume_continues_with_the_same_history() {
    let env = Env::new();
    let a = env.agent(FakeModel::new(vec![finish("one"), finish("two")]));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    a.run_turn(&mut conv, "goal1", CancellationToken::new())
        .await;
    a.run_turn(&mut conv, "goal2", CancellationToken::new())
        .await;
    let id = conv.id().unwrap().0.clone();

    let model_b = FakeModel::new(vec![finish("three")]);
    let b = env.agent(model_b.clone());
    let mut resumed = b.resume(&id, PermissionMode::FullAccess).unwrap();
    assert_eq!(resumed.history, conv.history);
    assert_eq!(resumed.turns, 2);
    assert_eq!(resumed.workspace, conv.workspace);
    assert_eq!(resumed.id().map(|i| i.0.clone()), Some(id));

    let r3 = b
        .run_turn(&mut resumed, "goal3", CancellationToken::new())
        .await;
    assert_eq!(r3.status, Status::Done);
    let mut expected = conv.history.clone();
    expected.push(Message::User {
        text: "goal3".into(),
    });
    assert_eq!(model_b.requests()[0].messages, expected);
}

#[tokio::test]
async fn resume_after_compaction_sends_the_compacted_history() {
    let env = Env::new();
    // Thirty turns of 1,000 chars of text and a trimmable 2,000-char result each: trimming
    // alone cannot bring the prompt under the trigger, so the model summarises too.
    let mut script: Vec<ChatResponse> = (0..30).map(texty).collect();
    script.push(finish("done"));
    let model = FakeModel::new(script)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let mut c = cfg();
    c.context.keep_recent = 1;
    let a = Agent::new(
        Box::new(model),
        Registry::standard(&["list_dir".to_string()]).with_tool(Box::new(BigTool)),
        env.store(),
        c,
        "You work in {workspace}.".into(),
        "fake-model".into(),
    )
    .with_context_limits(12_000, 2_000, 0)
    .with_summary_prompt(SUMMARY_PROMPT.into());
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let r1 = a
        .run_turn(&mut conv, "goal", CancellationToken::new())
        .await;
    assert_eq!(r1.status, Status::Done, "{}", r1.answer);
    assert!(r1.stats.compactions >= 1, "{:?}", r1.stats);
    assert!(r1.stats.summaries >= 1, "{:?}", r1.stats);

    let id = conv.id().unwrap().0.clone();
    let model_b = FakeModel::new(vec![finish("again")]);
    let b = env.summarizing(model_b.clone());
    let mut resumed = b.resume(&id, PermissionMode::FullAccess).unwrap();
    assert_eq!(resumed.history, conv.history);
    assert!(
        resumed.history.iter().any(|m| matches!(m,
            Message::User { text } if text.contains(SUMMARY_LABEL) && text.contains("called big_tool"))),
        "the summary is in the saved history"
    );

    // Turn 1 left trimmed results as stubs, and turn 2 sends exactly the compacted history.
    assert!(
        resumed.history.iter().any(|m| matches!(m,
            Message::ToolResult { content, .. } if content.starts_with(STUB_PREFIX))),
        "a trimmed result is saved as a stub"
    );
    let r2 = b
        .run_turn(&mut resumed, "next", CancellationToken::new())
        .await;
    assert_eq!(r2.status, Status::Done, "{}", r2.answer);
    let mut expected = conv.history.clone();
    expected.push(Message::User {
        text: "next".into(),
    });
    assert_eq!(model_b.requests()[0].messages, expected);
    // Turn 0's call was summarised away: neither its call nor its result is sent again. Every
    // call's output is the same text, so the call id is what identifies it.
    assert!(
        !model_b.requests()[0].messages.iter().any(|m| matches!(m,
            Message::ToolResult { call_id, .. } if call_id == "t0")
            || matches!(m, Message::Assistant { tool_calls, .. }
                if tool_calls.iter().any(|tc| tc.id == "t0"))),
        "turn 0's call was sent again after the summary"
    );
}

#[tokio::test]
async fn resume_after_a_cancelled_turn_has_every_tool_call_answered() {
    let env = Env::new();
    let a = env.agent(FakeModel::new(vec![calls(&[
        ("shell", r#"{"command":"sleep 30"}"#),
        ("shell", r#"{"command":"echo late"}"#),
    ])]));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let canceller = async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        c2.cancel();
    };
    let (r1, _) = tokio::join!(a.run_turn(&mut conv, "goal", cancel), canceller);
    assert_eq!(r1.status, Status::Cancelled);

    let id = conv.id().unwrap().0.clone();
    let b = env.agent(FakeModel::new(vec![with_call_id(finish("again"), "f2")]));
    let mut resumed = b.resume(&id, PermissionMode::FullAccess).unwrap();
    assert_all_calls_answered(&resumed.history);
    let r2 = b
        .run_turn(&mut resumed, "next", CancellationToken::new())
        .await;
    assert_eq!(r2.status, Status::Done, "{}", r2.answer);
    assert_all_calls_answered(&resumed.history);
}

#[tokio::test]
async fn a_second_writer_does_not_overwrite_a_newer_turn() {
    let env = Env::new();
    let first = env.agent(FakeModel::new(vec![finish("one")]));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    first
        .run_turn(&mut conv, "first", CancellationToken::new())
        .await;
    let id = conv.id().unwrap().0.clone();

    let agent_a = env.agent(FakeModel::new(vec![finish("A")]));
    let agent_b = env.agent(FakeModel::new(vec![finish("B"), finish("B again")]));
    let mut ca = agent_a.resume(&id, PermissionMode::FullAccess).unwrap();
    let mut cb = agent_b.resume(&id, PermissionMode::FullAccess).unwrap();
    let ra = agent_a
        .run_turn(&mut ca, "from A", CancellationToken::new())
        .await;
    let rb = agent_b
        .run_turn(&mut cb, "from B", CancellationToken::new())
        .await;
    assert_eq!(ra.status, Status::Done);
    assert_eq!(rb.status, Status::Done);
    assert_eq!(rb.answer, "B");
    // B's next turn must not save over A's turn either.
    let rb2 = agent_b
        .run_turn(&mut cb, "from B again", CancellationToken::new())
        .await;
    assert_eq!(rb2.status, Status::Done);

    let (row, _) = env
        .store()
        .conversation(&lm_store::ConversationId(id.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(row.turns, 2);
    let stored = saved(&env, &id);
    assert_eq!(stored, ca.history);
    assert!(
        !stored
            .iter()
            .any(|m| matches!(m, Message::User { text } if text == "from B"))
    );
    let status: String = env
        .raw()
        .query_row(
            "SELECT status FROM sessions WHERE id = ?1",
            [&rb.session.0],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "done");
}

#[tokio::test]
async fn resume_marks_an_orphaned_session_interrupted() {
    let env = Env::new();
    let a = env.agent(FakeModel::new(vec![finish("one")]));
    let mut conv = Conversation::new(env.ws().to_path_buf(), PermissionMode::FullAccess);
    a.run_turn(&mut conv, "first", CancellationToken::new())
        .await;
    let id = conv.id().unwrap().0.clone();
    env.raw()
        .execute(
            "INSERT INTO sessions (id, goal, model, config_hash, status, started_at, conversation_id, turn) \
             VALUES ('orphan', 'crashed', 'fake-model', 'h', 'running', 0, ?1, 2)",
            [&id],
        )
        .unwrap();
    env.agent(FakeModel::new(vec![]))
        .resume(&id, PermissionMode::FullAccess)
        .unwrap();
    let status: String = env
        .raw()
        .query_row("SELECT status FROM sessions WHERE id = 'orphan'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(status, "interrupted");
}

#[tokio::test]
async fn resume_unknown_id_is_not_found() {
    let env = Env::new();
    let err = env
        .agent(FakeModel::new(vec![]))
        .resume("nope", PermissionMode::FullAccess)
        .err()
        .unwrap();
    assert!(matches!(&err, ResumeError::NotFound(k) if k == "nope"));
    assert_eq!(err.to_string(), "no conversation nope");
}

#[tokio::test]
async fn resume_ambiguous_prefix_is_refused() {
    let env = Env::new();
    // Opening the store creates the schema the raw inserts below need.
    let _ = env.store();
    for id in ["amb1", "amb2"] {
        env.raw()
            .execute(
                "INSERT INTO conversations (id, title, workspace, model, created_at, updated_at, turns) \
                 VALUES (?1, 't', 'w', 'm', 0, 0, 0)",
                [id],
            )
            .unwrap();
    }
    let err = env
        .agent(FakeModel::new(vec![]))
        .resume("amb", PermissionMode::FullAccess)
        .err()
        .unwrap();
    assert!(matches!(&err, ResumeError::Ambiguous(k) if k == "amb"));
    assert_eq!(
        err.to_string(),
        "amb matches more than one conversation; use more of the id"
    );
}

#[tokio::test]
async fn resume_migrated_session_has_no_history() {
    let env = Env::new();
    let id = env.store().new_conversation("old", "w", "m").unwrap();
    // A migrated row is one that completed a turn before histories were saved.
    env.raw()
        .execute("UPDATE conversations SET turns = 1 WHERE id = ?1", [&id.0])
        .unwrap();
    let err = env
        .agent(FakeModel::new(vec![]))
        .resume(&id.0, PermissionMode::FullAccess)
        .err()
        .unwrap();
    assert!(matches!(&err, ResumeError::NoHistory(i) if *i == id.0));
    assert_eq!(
        err.to_string(),
        format!(
            "conversation {0} was recorded before conversations were saved; labmate trace {0} shows it, but it can't be continued",
            id.0
        )
    );
}

#[tokio::test]
async fn resume_after_an_unfinished_first_turn_starts_fresh() {
    let env = Env::new();
    let id = env.store().new_conversation("cut", "w", "m").unwrap();
    env.raw()
        .execute(
            "INSERT INTO sessions (id, goal, model, config_hash, status, started_at, conversation_id, turn) \
             VALUES ('orphan', 'crashed', 'fake-model', 'h', 'running', 0, ?1, 1)",
            [&id.0],
        )
        .unwrap();
    let mut conv = env
        .agent(FakeModel::new(vec![]))
        .resume(&id.0, PermissionMode::FullAccess)
        .unwrap();
    assert!(conv.history.is_empty());
    assert_eq!(conv.turns, 0);
    let status: String = env
        .raw()
        .query_row("SELECT status FROM sessions WHERE id = 'orphan'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(status, "interrupted");
    let r = env
        .agent(FakeModel::new(vec![finish("ok")]))
        .run_turn(&mut conv, "again", CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done);
    let (row, text) = env
        .store()
        .conversation(&lm_store::ConversationId(id.0.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(row.turns, 1);
    assert!(text.is_some());
}

#[tokio::test]
async fn resume_unreadable_history_is_corrupt() {
    for bad in ["{", r#"{"format": 2, "messages": []}"#] {
        let env = Env::new();
        let id = env.store().new_conversation("bad", "w", "m").unwrap();
        env.raw()
            .execute(
                "UPDATE conversations SET history = ?1 WHERE id = ?2",
                [bad, &id.0],
            )
            .unwrap();
        let err = env
            .agent(FakeModel::new(vec![]))
            .resume(&id.0, PermissionMode::FullAccess)
            .err()
            .unwrap();
        assert!(
            matches!(&err, ResumeError::Corrupt { id: i, .. } if *i == id.0),
            "{bad}: {err}"
        );
    }
}
