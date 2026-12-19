//! The agent `setup` builds reaches the model: its request carries the turn budget.

use lm_core::conversation::Conversation;
use lm_core::permissions::PermissionMode;
use lm_core::setup::{SetupOptions, setup};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn text_reply(t: &str) -> ResponseTemplate {
    let body = format!(
        "data: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"delta":{"content": t},"finish_reason":"stop"}],
               "usage":{"prompt_tokens":10,"completion_tokens":2}})
    );
    ResponseTemplate::new(200)
        .insert_header("content-type", "text/event-stream")
        .set_body_string(body)
}

#[tokio::test]
async fn a_turn_budget_reaches_the_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(text_reply("hi"))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::create_dir_all(config.join("prompts")).unwrap();
    std::fs::write(
        config.join("models.toml"),
        format!(
            "[mock]\nprovider = \"openai\"\nbase_url = \"{}/v1\"\ncontext_window = 8192\n\
             max_attempts = 1\nrequest_timeout_s = 60\n",
            server.uri()
        ),
    )
    .unwrap();
    std::fs::write(
        config.join("harness.toml"),
        "max_iterations = 2\ntools = [\"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n",
    )
    .unwrap();
    std::fs::write(config.join("prompts/system.md"), "You work in {workspace}.").unwrap();
    std::fs::write(config.join("prompts/summary.md"), "Summarize.\n").unwrap();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();

    let s = setup(&SetupOptions {
        workspace: Some(ws.clone()),
        model: Some("mock".into()),
        config_dir: config,
        store_path: dir.path().join("out/events.db"),
        deadline_s: None,
        sets: Vec::new(),
        permission: None,
        default_mode: PermissionMode::FullAccess,
        turn_budget: Some(512),
        resume: None,
    })
    .unwrap();

    let mut conv = Conversation::new(s.workspace.clone(), s.mode);
    let r = s
        .agent
        .run_turn(&mut conv, "say hi", CancellationToken::new())
        .await;
    assert_eq!(r.answer, "hi");

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body: Value = requests[0].body_json().unwrap();
    assert_eq!(body["thinking_budget_tokens"], json!(512));
}
