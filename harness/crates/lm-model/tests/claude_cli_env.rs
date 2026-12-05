mod common;

use common::{Fake, cfg, fixture, req};
use lm_model::{Message, client_for};
use tokio_util::sync::CancellationToken;

// Own test binary with one test, so setting process env cannot race other tests.
#[tokio::test]
async fn claude_and_proxy_variables_do_not_reach_the_child() {
    // SAFETY: the only test in this binary; nothing else reads the environment concurrently.
    unsafe {
        std::env::set_var("CLAUDECODE", "1");
        std::env::set_var("CLAUDE_CODE_ENTRYPOINT", "x");
        std::env::set_var("CLAUDE_AGENT_SDK_VERSION", "x");
        std::env::set_var("CLAUDE_EFFORT", "x");
        std::env::set_var("CLAUDE_PID", "1");
        std::env::set_var("ANTHROPIC_BASE_URL", "http://proxy");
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
    let env = f.read("env");
    for line in env.lines() {
        assert!(!line.starts_with("CLAUDE"), "leaked: {line}");
        assert!(!line.starts_with("ANTHROPIC_BASE_URL"), "leaked: {line}");
    }
    assert!(env.lines().any(|l| l.starts_with("PATH=")), "PATH missing");
    assert!(env.contains("LM_KEEP_ME=yes"));
}
