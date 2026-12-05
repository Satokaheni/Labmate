mod common;

use common::{Fake, cfg, fixture, req};
use lm_model::{Message, client_for};
use tokio_util::sync::CancellationToken;

// Own test binary with one test, so setting process env cannot race other tests.
#[tokio::test]
async fn claude_and_anthropic_variables_do_not_reach_the_child() {
    // SAFETY: the only test in this binary; nothing else reads the environment concurrently.
    unsafe {
        std::env::set_var("CLAUDECODE", "1");
        std::env::set_var("CLAUDE_CODE_ENTRYPOINT", "x");
        std::env::set_var("CLAUDE_AGENT_SDK_VERSION", "x");
        std::env::set_var("CLAUDE_EFFORT", "x");
        std::env::set_var("CLAUDE_PID", "1");
        std::env::set_var("ANTHROPIC_BASE_URL", "http://proxy");
        std::env::set_var("ANTHROPIC_API_KEY", "not-a-real-key");
        std::env::set_var("ANTHROPIC_AUTH_TOKEN", "not-a-real-token");
        std::env::set_var("ANTHROPIC_MODEL", "x");
        std::env::set_var("LM_KEEP_ME", "yes");
    }
    let f = Fake::new("ok", Some(&fixture()));
    client_for(&cfg(&f.cmd))
        .unwrap()
        .chat(
            &req(vec![Message::User { text: "go".into() }]),
            &CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    let names = f.read("env_names");
    for name in names.lines() {
        assert!(!name.starts_with("CLAUDE"), "leaked: {name}");
        // ANTHROPIC_API_KEY or ANTHROPIC_AUTH_TOKEN would make `claude -p` bill per token.
        assert!(!name.starts_with("ANTHROPIC_"), "leaked: {name}");
    }
    assert!(names.lines().any(|n| n == "PATH"), "PATH missing");
    assert!(names.lines().any(|n| n == "LM_KEEP_ME"));
    assert_eq!(f.read("keep_me"), "yes");
}
