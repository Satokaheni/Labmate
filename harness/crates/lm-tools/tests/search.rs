use std::time::Duration;

use lm_tools::{Registry, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn ctx(ws: &std::path::Path) -> ToolCtx {
    ToolCtx {
        workspace: ws.to_path_buf(),
        cancel: CancellationToken::new(),
        max_output_chars: 100_000,
        shell_timeout: Duration::from_secs(5),
        searxng_url: String::new(),
        search_interval: Duration::ZERO,
        search_retry_wait: Duration::ZERO,
    }
}

async fn run(name: &str, args: Value, ctx: &ToolCtx) -> ToolOutput {
    let reg = Registry::standard(&[name.to_string()]);
    reg.get(name)
        .expect("tool registered")
        .call(args, ctx)
        .await
}

#[tokio::test]
async fn grep_respects_gitignore_and_caps_matches() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    // The ignore crate only honours .gitignore inside a git repo; a bare .git dir suffices.
    std::fs::create_dir(d.path().join(".git")).unwrap();
    std::fs::write(d.path().join(".gitignore"), "ignored.txt\n").unwrap();
    std::fs::write(d.path().join("ignored.txt"), "needle\n").unwrap();
    std::fs::write(d.path().join("seen.txt"), "needle here\nnothing\n").unwrap();
    std::fs::write(d.path().join("bin.dat"), b"needle\0\xff").unwrap();
    let r = run("grep", json!({"pattern": "needle"}), &c).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.content, "seen.txt:1:needle here");

    let many = "hit\n".repeat(300);
    std::fs::write(d.path().join("many.txt"), many).unwrap();
    let r = run("grep", json!({"pattern": "hit", "glob": "many.txt"}), &c).await;
    let lines: Vec<&str> = r.content.lines().collect();
    assert_eq!(lines.len(), 201, "{}", r.content);
    assert!(lines[200].contains("truncated"));

    let bad = run("grep", json!({"pattern": "("}), &c).await;
    assert!(bad.is_error);
    let out = run("grep", json!({"pattern": "x", "path": ".."}), &c).await;
    assert!(out.is_error);
}

#[tokio::test]
async fn glob_matches_sorted_relative_paths() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    std::fs::create_dir(d.path().join("src")).unwrap();
    std::fs::write(d.path().join("src/b.rs"), "").unwrap();
    std::fs::write(d.path().join("src/a.rs"), "").unwrap();
    std::fs::write(d.path().join("c.txt"), "").unwrap();
    let r = run("glob", json!({"pattern": "**/*.rs"}), &c).await;
    assert_eq!(r.content, "src/a.rs\nsrc/b.rs");
}
