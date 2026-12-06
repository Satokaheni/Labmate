//! Alone in its own test process: it replaces PATH, which no other test may observe.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use lm_tools::{Registry, ToolCtx};
use serde_json::json;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn missing_pytest_is_reported() {
    let bin = tempfile::tempdir().unwrap();
    let fake = bin.path().join("python3");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho 'No module named pytest' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ws = tempfile::tempdir().unwrap();
    // SAFETY: this is the only test in this process, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("PATH", bin.path()) };
    let ctx = ToolCtx {
        workspace: ws.path().to_path_buf(),
        cancel: CancellationToken::new(),
        max_output_chars: 16_000,
        shell_timeout: Duration::from_secs(30),
        searxng_url: String::new(),
        search_interval: Duration::ZERO,
        search_retry_wait: Duration::ZERO,
    };
    let reg = Registry::standard(&["run_tests".to_string()]);
    let r = reg.get("run_tests").unwrap().call(json!({}), &ctx).await;
    assert!(r.is_error, "{}", r.content);
    assert_eq!(r.content, "pytest is not installed for python3");
}
