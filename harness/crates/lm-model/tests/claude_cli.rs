use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lm_model::config::{Auth, ModelConfig, Provider, Samplers};
use lm_model::{ChatRequest, Finish, Message, ModelError, ToolSpec, client_for};
use tokio_util::sync::CancellationToken;

static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A scratch dir plus a wrapper script that points the fake at it.
struct Fake {
    dir: PathBuf,
    cmd: String,
}

impl Fake {
    fn new(mode: &str, reply: Option<&str>) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "lm-fake-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(r) = reply {
            std::fs::write(dir.join("reply.json"), r).unwrap();
        }
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_claude.sh");
        let wrapper = dir.join("claude");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nFAKE_DIR='{}' FAKE_MODE='{}' exec '{}' \"$@\"\n",
                dir.display(),
                mode,
                fake.display()
            ),
        )
        .unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&wrapper)
            .status()
            .unwrap();
        Self {
            cmd: wrapper.display().to_string(),
            dir,
        }
    }
    fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap_or_default()
    }
}

fn cfg(cmd: &str) -> ModelConfig {
    ModelConfig {
        name: "m".into(),
        provider: Provider::ClaudeCli,
        base_url: String::new(),
        model_id: String::new(),
        auth: Auth::None,
        context_window: 32768,
        max_tokens: 8192,
        thinking_field: "thinking_budget_tokens".into(),
        turn_budget: 0,
        min_budget: 128,
        effort: Some("low".into()),
        cli_command: cmd.into(),
        cli_model: Some("haiku".into()),
        samplers: Samplers::default(),
        chat_template_kwargs: None,
        max_attempts: 3,
        request_timeout_s: 30,
    }
}

fn req(messages: Vec<Message>) -> ChatRequest {
    ChatRequest {
        messages,
        tools: vec![ToolSpec {
            name: "write_file".into(),
            description: "Write a file".into(),
            parameters: serde_json::json!({"type":"object"}),
        }],
    }
}

fn fixture() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_cli_real.json"),
    )
    .unwrap()
}

#[tokio::test]
async fn argv_has_every_isolation_flag() {
    let f = Fake::new("ok", Some(&fixture()));
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let r = req(vec![
        Message::System {
            text: "SYS PROMPT".into(),
        },
        Message::User { text: "hi".into() },
    ]);
    c.chat(&r, &CancellationToken::new(), &mut |_| {})
        .await
        .unwrap();
    let argv: Vec<String> = f.read("argv").lines().map(String::from).collect();
    let pos = |a: &str| {
        argv.iter()
            .position(|x| x == a)
            .unwrap_or_else(|| panic!("{a} missing"))
    };
    assert!(argv.contains(&"-p".to_string()));
    assert_eq!(argv[pos("--output-format") + 1], "json");
    assert_eq!(argv[pos("--tools") + 1], "");
    assert_eq!(argv[pos("--setting-sources") + 1], "");
    assert_eq!(argv[pos("--model") + 1], "haiku");
    assert_eq!(argv[pos("--effort") + 1], "low");
    for flag in [
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
    ] {
        pos(flag);
    }
    assert!(!argv.contains(&"--bare".to_string()));
    let schema: serde_json::Value = serde_json::from_str(&argv[pos("--json-schema") + 1]).unwrap();
    assert_eq!(schema["required"][1], "tool_calls");
    // The protocol prompt holds the system text, the tool, and the rule. Argv is
    // line-split, so look at the whole file.
    let raw = f.read("argv");
    assert!(raw.contains("SYS PROMPT") && raw.contains("write_file"));
    assert!(raw.contains("To answer, call `finish`."));
}

#[tokio::test]
async fn transcript_carries_tool_results() {
    let f = Fake::new("ok", Some(&fixture()));
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let r = req(vec![
        Message::User { text: "go".into() },
        Message::Assistant {
            text: "calling".into(),
            reasoning: None,
            tool_calls: vec![lm_model::ToolCall {
                id: "c1".into(),
                name: "write_file".into(),
                arguments: "{\"path\":\"a\"}".into(),
            }],
        },
        Message::ToolResult {
            call_id: "c1".into(),
            content: "denied".into(),
            is_error: true,
        },
    ]);
    c.chat(&r, &CancellationToken::new(), &mut |_| {})
        .await
        .unwrap();
    let stdin = f.read("stdin");
    assert!(stdin.contains("### user\ngo"), "{stdin}");
    assert!(
        stdin.contains("tool_call c1 write_file {\"path\":\"a\"}"),
        "{stdin}"
    );
    assert!(
        stdin.contains("### tool_result c1 error\ndenied"),
        "{stdin}"
    );
}

#[tokio::test]
async fn structured_reply_becomes_tool_calls() {
    let f = Fake::new("ok", Some(&fixture()));
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let mut deltas = Vec::new();
    let r = c
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut |d| deltas.push(d),
        )
        .await
        .unwrap();
    assert_eq!(r.finish, Finish::ToolCalls);
    assert_eq!(r.text, "Writing the file.");
    assert_eq!(r.tool_calls.len(), 1);
    assert_eq!(r.tool_calls[0].id, "c1");
    assert_eq!(r.tool_calls[0].name, "write_file");
    let args: serde_json::Value = serde_json::from_str(&r.tool_calls[0].arguments).unwrap();
    assert_eq!(args["path"], "hello.txt");
    assert_eq!(
        (r.usage.prompt, r.usage.completion, r.usage.cached),
        (12, 57, 3400)
    );
    assert_eq!(deltas.len(), 1);
    // ids keep counting across calls on one client
    let r2 = c
        .chat(
            &req(vec![Message::User {
                text: "again".into(),
            }]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(r2.tool_calls[0].id, "c2");
}

#[tokio::test]
async fn failed_run_is_retried_then_exhausted() {
    let f = Fake::new("fail", None);
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let e = c
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap_err();
    match e {
        ModelError::Exhausted { attempts, last } => {
            assert_eq!(attempts, 3);
            assert!(last.contains("boom from fake claude"), "{last}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(f.read("count").lines().count(), 3);
}

#[tokio::test]
async fn cancel_kills_the_process() {
    let f = Fake::new("sleep", None);
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        c2.cancel();
    });
    let t = Instant::now();
    let e = c
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap_err();
    assert!(matches!(e, ModelError::Cancelled));
    assert!(t.elapsed() < Duration::from_secs(2));
}
