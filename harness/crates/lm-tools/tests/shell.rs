use std::time::{Duration, Instant};

use lm_tools::{Registry, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn ctx(ws: &std::path::Path) -> ToolCtx {
    ToolCtx {
        workspace: ws.to_path_buf(),
        cancel: CancellationToken::new(),
        max_output_chars: 100_000,
        shell_timeout: Duration::from_secs(20),
        searxng_url: String::new(),
        search_interval: Duration::ZERO,
        search_retry_wait: Duration::ZERO,
    }
}

async fn run(args: Value, ctx: &ToolCtx) -> ToolOutput {
    let reg = Registry::standard(&["shell".to_string()]);
    reg.get("shell")
        .expect("shell registered")
        .call(args, ctx)
        .await
}

#[cfg(unix)]
fn alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(unix)]
#[tokio::test]
async fn runs_in_workspace_and_reports_exit_code() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let r = run(json!({"command": "pwd; echo oops >&2; exit 3"}), &c).await;
    assert!(!r.is_error, "{}", r.content);
    assert!(r.content.starts_with("exit_code: 3"), "{}", r.content);
    let real = ws.path().canonicalize().unwrap();
    assert!(r.content.contains(real.to_str().unwrap()), "{}", r.content);
    assert!(r.content.contains("--- stdout ---"));
    assert!(r.content.contains("--- stderr ---\noops"), "{}", r.content);
}

#[cfg(unix)]
#[tokio::test]
async fn timeout_kills_grandchildren() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let started = Instant::now();
    let r = run(
        json!({"command": "sleep 300 & echo $! > child.pid; sleep 300", "timeout_s": 1}),
        &c,
    )
    .await;
    assert!(r.is_error);
    assert!(r.content.contains("timed out after 1s"), "{}", r.content);
    assert!(started.elapsed() < Duration::from_secs(10));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let pid = std::fs::read_to_string(ws.path().join("child.pid")).unwrap();
    assert!(!alive(pid.trim()), "grandchild {} still alive", pid.trim());
}

#[cfg(unix)]
#[tokio::test]
async fn huge_output_keeps_head_and_tail() {
    let ws = tempfile::tempdir().unwrap();
    let mut c = ctx(ws.path());
    c.max_output_chars = 2_000;
    let r = run(json!({"command": "seq 1 200000"}), &c).await;
    assert!(!r.is_error, "{}", r.content);
    assert!(
        r.content.contains("--- stdout ---\n1\n"),
        "{}",
        &r.content[..200.min(r.content.len())]
    );
    assert!(r.content.contains("200000"));
    assert!(r.content.contains("chars omitted"));
    assert!(r.content.len() < 5_000);
}

#[cfg(unix)]
#[tokio::test]
async fn cancel_kills_the_tree() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let token = c.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        token.cancel();
    });
    let started = Instant::now();
    let r = run(
        json!({"command": "sleep 300 & echo $! > child.pid; sleep 300"}),
        &c,
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(r.is_error);
    assert!(r.content.contains("cancelled"), "{}", r.content);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let pid = std::fs::read_to_string(ws.path().join("child.pid")).unwrap();
    assert!(!alive(pid.trim()), "child {} still alive", pid.trim());
}

#[cfg(unix)]
#[tokio::test]
async fn output_past_capture_limit_keeps_real_tail_and_marker() {
    let ws = tempfile::tempdir().unwrap();
    let mut c = ctx(ws.path());
    c.max_output_chars = 2_000;
    // ~30 MB, well past the capture limit, then a distinctive last line.
    let r = run(
        json!({"command": "head -c 30000000 /dev/zero | tr '\\0' 'a'; echo; echo REAL_LAST_LINE"}),
        &c,
    )
    .await;
    assert!(!r.is_error, "{}", &r.content[..200.min(r.content.len())]);
    assert!(r.content.contains("REAL_LAST_LINE"), "tail lost");
    assert!(r.content.contains("bytes omitted"), "no omitted marker");
    assert!(r.content.len() < 5_000);
}

#[cfg(unix)]
async fn wait_dead(pid: &str) -> bool {
    let t0 = Instant::now();
    while alive(pid) && t0.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    !alive(pid)
}

#[cfg(unix)]
#[tokio::test]
async fn normal_exit_kills_background_children() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let r = run(
        json!({"command": "sleep 300 > /dev/null 2>&1 & echo $! > bg.pid; echo done"}),
        &c,
    )
    .await;
    assert!(!r.is_error, "{}", r.content);
    assert!(r.content.starts_with("exit_code: 0"), "{}", r.content);
    let pid = std::fs::read_to_string(ws.path().join("bg.pid")).unwrap();
    assert!(
        wait_dead(pid.trim()).await,
        "background child {} survived the command",
        pid.trim()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn dropping_the_tool_future_kills_the_tree() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let fut = run(
        json!({"command": "sleep 300 & echo $! > child.pid; sleep 300"}),
        &c,
    );
    // The timeout drops the future mid-run, as the agent's tool grace does.
    let r = tokio::time::timeout(Duration::from_millis(700), fut).await;
    assert!(r.is_err(), "the command should still be running");
    let pid = std::fs::read_to_string(ws.path().join("child.pid")).unwrap();
    assert!(
        wait_dead(pid.trim()).await,
        "child {} survived a dropped future",
        pid.trim()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn shell_meta_reports_exit_code() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let r = run(json!({"command": "exit 3"}), &c).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.meta, json!({"exit_code": 3, "timed_out": false}));
}

#[cfg(unix)]
#[tokio::test]
async fn shell_meta_reports_timeout() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    let r = run(json!({"command": "sleep 5", "timeout_s": 1}), &c).await;
    assert!(r.is_error);
    assert_eq!(r.meta["timed_out"], json!(true));
    assert!(r.meta["exit_code"].is_null(), "{}", r.meta);
}
