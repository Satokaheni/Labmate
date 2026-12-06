use std::time::Duration;

use lm_tools::{Registry, ToolCtx, ToolOutput, cap, resolve_in_workspace};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub fn ctx(ws: &std::path::Path) -> ToolCtx {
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
async fn paths_outside_workspace_are_refused() {
    let outer = tempfile::tempdir().unwrap();
    let ws = outer.path().join("ws");
    std::fs::create_dir(&ws).unwrap();
    std::fs::write(outer.path().join("secret.txt"), "top secret").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outer.path().join("secret.txt"), ws.join("link.txt")).unwrap();
    let c = ctx(&ws);
    let mut bad = vec!["../secret.txt", "/etc/hosts"];
    if cfg!(unix) {
        bad.push("link.txt");
    }
    for p in bad {
        let r = run("read_file", json!({"path": p}), &c).await;
        assert!(r.is_error, "read {p}: {}", r.content);
        let w = run("write_file", json!({"path": p, "content": "x"}), &c).await;
        assert!(w.is_error, "write {p}: {}", w.content);
        let e = run(
            "edit_file",
            json!({"path": p, "old_string": "top", "new_string": "x"}),
            &c,
        )
        .await;
        assert!(e.is_error, "edit {p}: {}", e.content);
    }
    assert_eq!(
        std::fs::read_to_string(outer.path().join("secret.txt")).unwrap(),
        "top secret"
    );
    assert!(!outer.path().join("x").exists());
}

#[tokio::test]
async fn edit_requires_unique_match() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    std::fs::write(d.path().join("f.txt"), "one two two").unwrap();
    let none = run(
        "edit_file",
        json!({"path": "f.txt", "old_string": "zzz", "new_string": "y"}),
        &c,
    )
    .await;
    assert!(
        none.is_error && none.content.contains("not found"),
        "{}",
        none.content
    );
    let many = run(
        "edit_file",
        json!({"path": "f.txt", "old_string": "two", "new_string": "y"}),
        &c,
    )
    .await;
    assert!(
        many.is_error && many.content.contains("2 times"),
        "{}",
        many.content
    );
    assert_eq!(
        std::fs::read_to_string(d.path().join("f.txt")).unwrap(),
        "one two two"
    );
    let ok = run(
        "edit_file",
        json!({"path": "f.txt", "old_string": "one", "new_string": "1"}),
        &c,
    )
    .await;
    assert!(!ok.is_error, "{}", ok.content);
    assert_eq!(
        std::fs::read_to_string(d.path().join("f.txt")).unwrap(),
        "1 two two"
    );
}

#[tokio::test]
async fn write_then_read_round_trips() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    let w = run(
        "write_file",
        json!({"path": "a/b/c.txt", "content": "héllo\nworld\n"}),
        &c,
    )
    .await;
    assert!(!w.is_error, "{}", w.content);
    assert!(w.content.contains("13 bytes"), "{}", w.content);
    let r = run("read_file", json!({"path": "a/b/c.txt"}), &c).await;
    assert!(!r.is_error);
    assert_eq!(r.content, "     1\théllo\n     2\tworld");
}

#[tokio::test]
async fn read_file_offset_and_limit() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    std::fs::write(d.path().join("n.txt"), "l1\nl2\nl3\nl4\nl5\n").unwrap();
    let r = run(
        "read_file",
        json!({"path": "n.txt", "offset": 2, "limit": 2}),
        &c,
    )
    .await;
    assert_eq!(r.content, "     2\tl2\n     3\tl3");
    let missing = run("read_file", json!({}), &c).await;
    assert!(
        missing.is_error && missing.content.contains("path"),
        "{}",
        missing.content
    );
}

#[tokio::test]
async fn non_utf8_file_is_an_error_not_a_panic() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    std::fs::write(d.path().join("b.bin"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let r = run("read_file", json!({"path": "b.bin"}), &c).await;
    assert!(
        r.is_error && r.content.contains("not a UTF-8 text file"),
        "{}",
        r.content
    );
}

#[tokio::test]
async fn list_dir_marks_directories() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx(d.path());
    std::fs::create_dir(d.path().join("sub")).unwrap();
    std::fs::write(d.path().join("b.txt"), "").unwrap();
    std::fs::write(d.path().join("a.txt"), "").unwrap();
    let r = run("list_dir", json!({}), &c).await;
    assert_eq!(r.content, "a.txt\nb.txt\nsub/");
}

#[test]
fn cap_keeps_head_and_tail() {
    let s = "a".repeat(100) + &"b".repeat(100);
    let c = cap(&s, 50);
    assert!(c.starts_with("aaaa") && c.ends_with("bbbb") && c.contains("omitted"));
    assert_eq!(cap("short", 50), "short");
    let u = "é".repeat(100);
    assert!(cap(&u, 10).contains("omitted"));
}

#[test]
fn registry_orders_and_ignores_unknown() {
    let names: Vec<String> = ["grep", "nope", "read_file"].map(String::from).to_vec();
    let reg = Registry::standard(&names);
    let got: Vec<String> = reg.specs().into_iter().map(|s| s.name).collect();
    assert_eq!(got, ["grep", "read_file"]);
}

#[tokio::test]
async fn identical_edit_is_an_error_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "hello world").unwrap();
    let c = ctx(dir.path());
    let r = run(
        "edit_file",
        json!({"path": "a.txt", "old_string": "hello", "new_string": "hello"}),
        &c,
    )
    .await;
    assert!(r.is_error);
    assert_eq!(
        r.content,
        "old_string and new_string are identical; nothing to change"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "hello world"
    );
}

#[tokio::test]
async fn identical_write_reports_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(dir.path());
    let first = run(
        "write_file",
        json!({"path": "a.txt", "content": "same"}),
        &c,
    )
    .await;
    assert!(!first.is_error);
    assert_eq!(first.meta, json!({"changed": true}));
    let again = run(
        "write_file",
        json!({"path": "a.txt", "content": "same"}),
        &c,
    )
    .await;
    assert!(!again.is_error);
    assert_eq!(again.content, "unchanged: a.txt already has this content");
    assert_eq!(again.meta, json!({"changed": false}));
    let edit = run(
        "edit_file",
        json!({"path": "a.txt", "old_string": "same", "new_string": "other"}),
        &c,
    )
    .await;
    assert_eq!(edit.meta, json!({"changed": true}));
}

#[test]
fn slash_separated_paths_resolve_like_platform_joined_ones() {
    // Models write `/` on every platform. On Windows the workspace is canonical (`\\?\C:\...`),
    // where `/` is not a separator, so it must become the platform's before the join.
    let ws = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(ws.path().join("sub").join("dir")).unwrap();
    std::fs::write(ws.path().join("sub").join("dir").join("f.txt"), "x").unwrap();
    let root = ws.path().canonicalize().unwrap();
    let existing = root.join("sub").join("dir").join("f.txt");
    assert_eq!(
        resolve_in_workspace(ws.path(), "sub/dir/f.txt").unwrap(),
        existing
    );
    assert_eq!(
        resolve_in_workspace(&root, "sub/dir/f.txt").unwrap(),
        existing
    );
    // A file that does not exist yet, under a directory that doesn't either.
    assert_eq!(
        resolve_in_workspace(&root, "sub/new/g.txt").unwrap(),
        root.join("sub").join("new").join("g.txt")
    );
    assert!(resolve_in_workspace(&root, "sub/../../x").is_err());
}
