mod common;

use std::time::{Duration, Instant};

use common::{Fake, cfg, fixture, req};
use lm_model::{Delta, Finish, Message, ModelError, client_for};
use tokio_util::sync::CancellationToken;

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
    assert!(raw.contains("SYS PROMPT"));
    assert!(
        !raw.contains("write_file"),
        "tool specs must not ride in argv"
    );
    let stdin = f.read("stdin");
    let tools_at = stdin.find("### tools").expect("tools section in stdin");
    assert!(stdin.contains("write_file") && stdin.contains("Write a file"));
    assert!(tools_at < stdin.find("### user").unwrap());
    assert!(raw.contains("list a `finish` call in `tool_calls`"));
}

#[tokio::test]
async fn claude_cli_system_prompt_frames_tools_as_not_callable() {
    let f = Fake::new("ok", Some(&fixture()));
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let r = req(vec![
        Message::System {
            text: "HARNESS SYSTEM TEXT".into(),
        },
        Message::User { text: "hi".into() },
    ]);
    c.chat(&r, &CancellationToken::new(), &mut |_| {})
        .await
        .unwrap();
    // argv is one argument per line and the system prompt spans several lines, so cut it out
    // between its flag and the next flag.
    let raw = f.read("argv");
    let rest = raw.split("--system-prompt\n").nth(1).unwrap();
    let sp = rest.split("\n--").next().unwrap();
    assert!(sp.starts_with("You are the model inside another program's agent loop."));
    assert!(sp.ends_with("list a `finish` call in `tool_calls`."));
    assert!(sp.contains("NOT callable here") && sp.contains("StructuredOutput"));
    let first = sp
        .find("HARNESS SYSTEM TEXT")
        .expect("harness text present");
    assert!(first > 0 && sp[first..].contains("NOT callable here"));
    assert_eq!(
        sp.matches("NOT callable here").count(),
        2,
        "rule appears twice"
    );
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
async fn claude_cli_usage_counts_cached_prompt_tokens() {
    let f = Fake::new("ok", Some(&fixture()));
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let r = c
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    // input 2 + cache creation 422 + cache read 871; cached is the cache-read subset.
    assert_eq!(r.usage.prompt, 1295);
    assert_eq!(r.usage.cached, 871);
    assert_eq!(r.usage.completion, 132);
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
    assert_eq!(
        r.text,
        "I'll write \"hi\" to hello.txt using the write_file tool."
    );
    assert_eq!(r.tool_calls.len(), 1);
    assert_eq!(r.tool_calls[0].id, "c1");
    assert_eq!(r.tool_calls[0].name, "write_file");
    let args: serde_json::Value = serde_json::from_str(&r.tool_calls[0].arguments).unwrap();
    assert_eq!(args["path"], "hello.txt");
    assert_eq!(args["content"], "hi");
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

#[tokio::test]
async fn is_error_with_success_subtype_is_a_failed_attempt() {
    let reply = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":null,"duration_ms":30,"duration_api_ms":0,"num_turns":1,"result_index":0,"stop_reason":"stop_sequence","terminal_reason":"api_error","total_cost_usd":0,"modelUsage":{},"session_id":"s","uuid":"u","usage":{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0},"result":"Failed to authenticate: OAuth session expired"}"#;
    let f = Fake::new("ok", Some(reply));
    let mut c = cfg(&f.cmd);
    c.max_attempts = 1;
    let e = client_for(&c)
        .unwrap()
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap_err();
    match e {
        ModelError::Exhausted { last, .. } => {
            assert!(last.contains("OAuth session expired"), "{last}")
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn oversized_system_prompt_fails_fast_without_spawning() {
    let f = Fake::new("ok", Some(&fixture()));
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let e = c
        .chat(
            &req(vec![
                Message::System {
                    text: "x".repeat(40 * 1024),
                },
                Message::User { text: "go".into() },
            ]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap_err();
    match e {
        ModelError::Config(m) => assert!(m.contains("bytes"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(f.read("count").lines().count(), 0);
}

#[tokio::test]
async fn reply_without_structured_output_lists_top_level_keys() {
    let reply = r#"{"type":"result","subtype":"success","is_error":false,"result":"plain words","usage":{}}"#;
    let f = Fake::new("ok", Some(reply));
    let mut c = cfg(&f.cmd);
    c.max_attempts = 1;
    let e = client_for(&c)
        .unwrap()
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap_err();
    match e {
        ModelError::Exhausted { last, .. } => {
            assert!(last.contains("no structured_output; keys: ["), "{last}");
            assert!(
                last.contains("is_error") && last.contains("result"),
                "{last}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn restart_is_signalled_before_each_retry() {
    let f = Fake::new("fail", None);
    let c = client_for(&cfg(&f.cmd)).unwrap();
    let mut restarts = 0;
    let mut cb = |d: Delta| {
        if matches!(d, Delta::Restart) {
            restarts += 1;
        }
    };
    let e = c
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut cb,
        )
        .await;
    assert!(matches!(e, Err(ModelError::Exhausted { attempts: 3, .. })));
    // Three attempts: a restart before the second and the third, none before the first.
    assert_eq!(restarts, 2);
}
