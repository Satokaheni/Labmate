use std::time::{Duration, Instant};

use lm_model::config::{Auth, ModelConfig, Provider, Samplers};
use lm_model::{ChatRequest, Delta, Finish, Message, ModelError, client_for};
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

fn cfg(base: &str) -> ModelConfig {
    ModelConfig {
        name: "m".into(),
        provider: Provider::OpenAi,
        base_url: format!("{base}/v1"),
        model_id: "m".into(),
        auth: Auth::None,
        context_window: 32768,
        max_tokens: 8192,
        thinking_field: "thinking_budget_tokens".into(),
        turn_budget: 0,
        min_budget: 128,
        effort: None,
        cli_command: "claude".into(),
        cli_model: None,
        samplers: Samplers::default(),
        chat_template_kwargs: None,
        max_attempts: 3,
        request_timeout_s: 30,
        summary_budget: 0,
    }
}

fn req() -> ChatRequest {
    ChatRequest {
        messages: vec![Message::User { text: "hi".into() }],
        tools: vec![],
        max_tokens: None,
        thinking_budget: None,
    }
}

fn sse(chunks: &[&str], done: bool) -> String {
    let mut s = String::new();
    for c in chunks {
        s.push_str(&format!("data: {c}\n\n"));
    }
    if done {
        s.push_str("data: [DONE]\n\n");
    }
    s
}

fn sse_resp(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200)
        .insert_header("content-type", "text/event-stream")
        .set_body_string(body)
}

async fn run(
    server: &MockServer,
    cfg: &ModelConfig,
) -> (Result<lm_model::ChatResponse, ModelError>, Vec<String>) {
    let _ = server;
    let client = client_for(cfg).unwrap();
    let cancel = CancellationToken::new();
    let mut seen = Vec::new();
    let mut cb = |d: Delta| {
        seen.push(match d {
            Delta::Text(t) => format!("text:{t}"),
            Delta::Reasoning(t) => format!("reasoning:{t}"),
            Delta::ToolCallStart { index, name } => format!("tool:{index}:{name}"),
            Delta::ToolCallArgs { index, fragment } => format!("args:{index}:{fragment}"),
            Delta::Restart => "restart".to_string(),
        })
    };
    let r = client.chat(&req(), &cancel, &mut cb).await;
    (r, seen)
}

#[tokio::test]
async fn request_carries_thinking_budget_and_max_tokens() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(sse_resp(sse(
            &[r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#],
            true,
        )))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    r.unwrap();
    let reqs = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(body["thinking_budget_tokens"], 128);
    assert_eq!(body["max_tokens"], 8192);
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
    assert_eq!(body["messages"][0]["role"], "user");
}

#[tokio::test]
async fn request_overrides_replace_model_defaults() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(
            &[r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#],
            true,
        )))
        .mount(&server)
        .await;
    // A model whose thinking control goes under another name: the override uses that name too.
    let mut c = cfg(&server.uri());
    c.thinking_field = "reasoning_budget".into();
    let client = client_for(&c).unwrap();
    let mut request = req();
    request.max_tokens = Some(2048);
    request.thinking_budget = Some(512);
    let mut cb = |_d: Delta| {};
    client
        .chat(&request, &CancellationToken::new(), &mut cb)
        .await
        .unwrap();
    let reqs = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(body["max_tokens"], 2048);
    assert_eq!(body["reasoning_budget"], 512);
    assert!(body.get("thinking_budget_tokens").is_none(), "{body}");
}

#[tokio::test]
async fn llama_cpp_overflow_text_is_recognized() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_string(
            r#"{"error":{"code":400,"message":"the request exceeds the available context size, try increasing it","type":"exceed_context_size_error","n_prompt_tokens":70000,"n_ctx":65536}}"#,
        ))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    let e = r.unwrap_err();
    assert!(
        matches!(e, ModelError::Terminal { status: 400, .. }),
        "{e:?}"
    );
    assert!(e.is_context_overflow(), "{e}");
    // Other servers' wording, in any case, and in any kind of error.
    for text in [
        "input is longer than the model's Context Length",
        "CONTEXT SIZE exceeded",
        "prompt does not fit the maximum context of this model",
    ] {
        let e = ModelError::Terminal {
            status: 400,
            body: text.into(),
        };
        assert!(e.is_context_overflow(), "{text}");
    }
    let mid_stream = ModelError::Stream {
        message: "the request exceeds the available context size".into(),
    };
    assert!(mid_stream.is_context_overflow());
    let retried = ModelError::Exhausted {
        attempts: 3,
        last: "HTTP 500: the request exceeds the available context size, try increasing it".into(),
    };
    assert!(retried.is_context_overflow());
    // Not overflows.
    let other = ModelError::Terminal {
        status: 400,
        body: "invalid tool schema".into(),
    };
    assert!(!other.is_context_overflow());
    assert!(!ModelError::Cancelled.is_context_overflow());
}

#[tokio::test]
async fn streamed_tool_call_is_assembled() {
    let server = MockServer::start().await;
    let chunks = [
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"read","arguments":""}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]},"finish_reason":"tool_calls"}]}"#,
    ];
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(&chunks, true)))
        .mount(&server)
        .await;
    let (r, seen) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.tool_calls.len(), 1);
    assert_eq!(r.tool_calls[0].id, "call_1");
    assert_eq!(r.tool_calls[0].name, "read");
    assert_eq!(r.tool_calls[0].arguments, r#"{"path":"a.txt"}"#);
    assert_eq!(r.finish, Finish::ToolCalls);
    assert_eq!(
        seen,
        vec![
            "tool:0:read".to_string(),
            r#"args:0:{"path":"#.to_string(),
            r#"args:0:"a.txt"}"#.to_string(),
        ]
    );
}

#[tokio::test]
async fn reasoning_content_is_kept_separately() {
    let server = MockServer::start().await;
    let chunks = [
        r#"{"choices":[{"delta":{"reasoning_content":"think "}}]}"#,
        r#"{"choices":[{"delta":{"reasoning_content":"hard"}}]}"#,
        r#"{"choices":[{"delta":{"content":"answer"},"finish_reason":"stop"}]}"#,
    ];
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(&chunks, true)))
        .mount(&server)
        .await;
    let (r, seen) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.text, "answer");
    assert_eq!(r.reasoning.as_deref(), Some("think hard"));
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0], "reasoning:think ");
}

#[tokio::test]
async fn usage_and_finish_are_read() {
    let server = MockServer::start().await;
    let chunks = [
        r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"length"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":4},"completion_tokens_details":{"reasoning_tokens":2}}}"#,
    ];
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(&chunks, true)))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.finish, Finish::Length);
    assert_eq!(
        (
            r.usage.prompt,
            r.usage.completion,
            r.usage.cached,
            r.usage.reasoning
        ),
        (10, 5, 4, 2)
    );
    assert_eq!(r.attempts, 1);
}

#[tokio::test]
async fn template_500_is_terminal() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("Jinja Exception: bad"))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    assert!(
        matches!(r, Err(ModelError::Terminal { status: 500, .. })),
        "{r:?}"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn client_error_4xx_is_terminal() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_string("bad"))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    assert!(matches!(r, Err(ModelError::Terminal { status: 400, .. })));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn stream_error_object_is_terminal_with_message() {
    let server = MockServer::start().await;
    let body = sse(
        &[
            r#"{"error":{"code":400,"message":"the request exceeds the available context size","type":"exceed_context_size_error"}}"#,
        ],
        false,
    );
    Mock::given(method("POST"))
        .respond_with(sse_resp(body))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    match &r {
        Err(ModelError::Stream { message }) => {
            assert!(
                message.contains("exceeds the available context size"),
                "{message}"
            );
        }
        other => panic!("expected ModelError::Stream, got {other:?}"),
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

struct Seq(std::sync::atomic::AtomicUsize, Vec<ResponseTemplate>);
impl Respond for Seq {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let i = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.1[i.min(self.1.len() - 1)].clone()
    }
}

#[tokio::test]
async fn server_503_is_retried_then_succeeds() {
    let server = MockServer::start().await;
    let ok = sse_resp(sse(
        &[r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#],
        true,
    ));
    Mock::given(method("POST"))
        .respond_with(Seq(
            0.into(),
            vec![ResponseTemplate::new(503), ResponseTemplate::new(503), ok],
        ))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.attempts, 3);
    assert_eq!(r.text, "ok");
}

#[tokio::test]
async fn exhausted_after_max_attempts() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let mut c = cfg(&server.uri());
    c.max_attempts = 2;
    let (r, _) = run(&server, &c).await;
    assert!(
        matches!(r, Err(ModelError::Exhausted { attempts: 2, .. })),
        "{r:?}"
    );
}

#[tokio::test]
async fn dropped_stream_is_retried_and_partial_calls_discarded() {
    let server = MockServer::start().await;
    let partial = sse_resp(sse(
        &[
            r#"{"choices":[{"delta":{"content":"junk","tool_calls":[{"index":0,"id":"old","function":{"name":"stale","arguments":"{\"a"}}]}}]}"#,
        ],
        false,
    ));
    let good = sse_resp(sse(
        &[
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"new","function":{"name":"fresh","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#,
        ],
        true,
    ));
    Mock::given(method("POST"))
        .respond_with(Seq(0.into(), vec![partial, good]))
        .mount(&server)
        .await;
    let (r, _) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.attempts, 2);
    assert_eq!(r.text, "");
    assert_eq!(r.tool_calls.len(), 1);
    assert_eq!(r.tool_calls[0].name, "fresh");
}

#[tokio::test]
async fn cancel_aborts_in_flight_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(30)))
        .mount(&server)
        .await;
    let client = client_for(&cfg(&server.uri())).unwrap();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        c2.cancel();
    });
    let t = Instant::now();
    let mut cb = |_d: Delta| {};
    let r = client.chat(&req(), &cancel, &mut cb).await;
    assert!(matches!(r, Err(ModelError::Cancelled)), "{r:?}");
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn auth_and_message_shapes_are_sent() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(
            &[r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#],
            true,
        )))
        .mount(&server)
        .await;
    let mut c = cfg(&server.uri());
    c.auth = Auth::ApiKey {
        value: "sk-test".into(),
    };
    c.samplers = Samplers {
        temperature: Some(0.5),
        top_p: None,
        top_k: Some(20),
    };
    c.chat_template_kwargs = Some(serde_json::json!({"enable_thinking": true}));
    let client = client_for(&c).unwrap();
    let request = ChatRequest {
        messages: vec![
            Message::System { text: "s".into() },
            Message::Assistant {
                text: String::new(),
                reasoning: Some("secret".into()),
                tool_calls: vec![lm_model::ToolCall {
                    id: "c1".into(),
                    name: "read".into(),
                    arguments: "{}".into(),
                }],
            },
            Message::ToolResult {
                call_id: "c1".into(),
                content: "boom".into(),
                is_error: true,
            },
        ],
        tools: vec![lm_model::ToolSpec {
            name: "read".into(),
            description: "d".into(),
            parameters: serde_json::json!({"type":"object"}),
        }],
        max_tokens: None,
        thinking_budget: None,
    };
    let mut cb = |_d: Delta| {};
    client
        .chat(&request, &CancellationToken::new(), &mut cb)
        .await
        .unwrap();
    let reqs = server.received_requests().await.unwrap();
    assert_eq!(
        reqs[0].headers.get("authorization").unwrap(),
        "Bearer sk-test"
    );
    let b: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(b["temperature"], 0.5);
    assert_eq!(b["top_k"], 20);
    assert!(b.get("top_p").is_none());
    assert_eq!(b["chat_template_kwargs"]["enable_thinking"], true);
    assert_eq!(b["tools"][0]["type"], "function");
    assert_eq!(b["tools"][0]["function"]["name"], "read");
    let a = &b["messages"][1];
    assert!(a["content"].is_null());
    assert!(a.get("reasoning").is_none() && a.get("reasoning_content").is_none());
    assert_eq!(a["tool_calls"][0]["type"], "function");
    assert_eq!(a["tool_calls"][0]["function"]["arguments"], "{}");
    assert_eq!(b["messages"][2]["role"], "tool");
    assert_eq!(b["messages"][2]["tool_call_id"], "c1");
    assert_eq!(b["messages"][2]["content"], "ERROR: boom");
}

#[test]
fn missing_env_key_and_claude_cli_are_config_errors() {
    let mut c = cfg("http://x");
    c.auth = Auth::ApiKeyEnv {
        var: "LM_TEST_SURELY_UNSET_VAR".into(),
    };
    match client_for(&c) {
        Err(ModelError::Config(m)) => assert!(m.contains("LM_TEST_SURELY_UNSET_VAR")),
        _ => panic!("expected config error"),
    }
    let mut c = cfg("http://x");
    c.provider = Provider::ClaudeCli;
    assert!(matches!(client_for(&c), Err(ModelError::Config(_))));
}

#[tokio::test]
async fn restart_delta_marks_a_retried_attempt() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(sse_resp(sse(
            &[r#"{"choices":[{"delta":{"content":"hi"},"finish_reason":"stop"}]}"#],
            true,
        )))
        .mount(&server)
        .await;
    let (r, seen) = run(&server, &cfg(&server.uri())).await;
    assert_eq!(r.unwrap().attempts, 2);
    assert_eq!(seen, ["restart", "text:hi"]);
}

#[tokio::test]
async fn arguments_stream_after_the_start() {
    let server = MockServer::start().await;
    let chunks = [
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"finish","arguments":"{\"ans"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":""}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"wer\":\"hi\"}"}}]},"finish_reason":"tool_calls"}]}"#,
    ];
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(&chunks, true)))
        .mount(&server)
        .await;
    let (r, seen) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.tool_calls[0].arguments, r#"{"answer":"hi"}"#);
    assert_eq!(
        seen,
        vec![
            "tool:0:finish".to_string(),
            r#"args:0:{"ans"#.to_string(),
            r#"args:0:wer":"hi"}"#.to_string(),
        ]
    );
}

#[tokio::test]
async fn arguments_sent_before_the_name_follow_the_start_joined() {
    let server = MockServer::start().await;
    let chunks = [
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"ans"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"finish","arguments":"wer\":\"hi\"}"}}]},"finish_reason":"tool_calls"}]}"#,
    ];
    Mock::given(method("POST"))
        .respond_with(sse_resp(sse(&chunks, true)))
        .mount(&server)
        .await;
    let (r, seen) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.tool_calls[0].arguments, r#"{"answer":"hi"}"#);
    assert_eq!(
        seen,
        vec![
            "tool:0:finish".to_string(),
            r#"args:0:{"ans"#.to_string(),
            r#"args:0:wer":"hi"}"#.to_string(),
        ]
    );
}

#[tokio::test]
async fn a_dropped_attempt_restarts() {
    let server = MockServer::start().await;
    let partial = sse_resp(sse(
        &[
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"old","function":{"name":"stale","arguments":"{\"a"}}]}}]}"#,
        ],
        false,
    ));
    let good = sse_resp(sse(
        &[
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"new","function":{"name":"fresh","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#,
        ],
        true,
    ));
    Mock::given(method("POST"))
        .respond_with(Seq(0.into(), vec![partial, good]))
        .mount(&server)
        .await;
    let (r, seen) = run(&server, &cfg(&server.uri())).await;
    let r = r.unwrap();
    assert_eq!(r.tool_calls[0].arguments, "{}");
    assert_eq!(
        seen,
        vec![
            "tool:0:stale".to_string(),
            r#"args:0:{"a"#.to_string(),
            "restart".to_string(),
            "tool:0:fresh".to_string(),
            "args:0:{}".to_string(),
        ]
    );
}
