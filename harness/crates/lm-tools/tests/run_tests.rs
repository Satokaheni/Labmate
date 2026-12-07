use std::path::Path;
use std::time::{Duration, Instant};

use lm_tools::{Registry, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn ctx(ws: &Path) -> ToolCtx {
    ToolCtx {
        workspace: ws.to_path_buf(),
        cancel: CancellationToken::new(),
        max_output_chars: 16_000,
        shell_timeout: Duration::from_secs(300),
        searxng_url: String::new(),
        search_interval: Duration::ZERO,
        search_retry_wait: Duration::ZERO,
    }
}

async fn run(args: Value, ctx: &ToolCtx) -> ToolOutput {
    let reg = Registry::standard(&["run_tests".to_string()]);
    reg.get("run_tests")
        .expect("run_tests registered")
        .call(args, ctx)
        .await
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

/// A temp workspace holding a copy of the named fixture.
fn fixture(name: &str) -> tempfile::TempDir {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/run_tests")
        .join(name);
    let ws = tempfile::tempdir().unwrap();
    copy_dir(&src, ws.path());
    ws
}

fn have(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

#[tokio::test]
async fn pytest_pass_and_fail_are_summarised() {
    let ws = fixture("pytest_proj");
    let r = run(json!({}), &ctx(ws.path())).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.meta["runner"], "pytest");
    assert_eq!(r.meta["passed"], false);
    assert_eq!(r.meta["total"], 2);
    assert_eq!(r.meta["failed"], 1);
    assert_eq!(r.meta["errors"], 0);
    assert_eq!(r.meta["compile_errors"], 0);
    assert_eq!(r.meta["timed_out"], false);
    assert_eq!(r.meta["exit_code"], 1);
    assert!(
        r.content.starts_with("FAILED: 1 of 2 tests (pytest)"),
        "{}",
        r.content
    );
    assert!(r.content.contains("test_bad.py:3"), "{}", r.content);
    assert!(r.content.contains("test_bad"), "{}", r.content);
}

#[tokio::test]
async fn pytest_passing_run_is_a_pass() {
    let ws = fixture("pytest_proj");
    let r = run(json!({"filter": "test_good"}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], true, "{}", r.content);
    assert_eq!(r.meta["total"], 1);
    assert_eq!(r.content.trim(), "PASSED: 1 tests (pytest)");
}

#[tokio::test]
async fn pytest_with_no_tests_is_not_a_pass() {
    let ws = tempfile::tempdir().unwrap();
    let r = run(json!({}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], false, "{}", r.content);
    assert!(r.content.starts_with("NO TESTS:"), "{}", r.content);
}

#[tokio::test]
async fn cargo_test_failure_has_file_and_line() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_fail");
    let r = run(json!({}), &ctx(ws.path())).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.meta["runner"], "cargo");
    assert_eq!(r.meta["passed"], false);
    assert_eq!(r.meta["failed"], 1);
    assert_eq!(r.meta["total"], 2);
    assert!(
        r.content.starts_with("FAILED: 1 of 2 tests (cargo)"),
        "{}",
        r.content
    );
    assert!(r.content.contains("src/lib.rs:16"), "{}", r.content);
}

#[tokio::test]
async fn cargo_filter_selects_a_passing_test() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_fail");
    let r = run(json!({"filter": "adds"}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], true, "{}", r.content);
    assert_eq!(r.content.trim(), "PASSED: 1 tests (cargo)");
}

#[tokio::test]
async fn cargo_compile_error_is_reported() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_compile_error");
    let r = run(json!({"runner": "cargo"}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], false);
    assert!(
        r.meta["compile_errors"].as_u64().unwrap() >= 1,
        "{}",
        r.content
    );
    assert!(r.content.starts_with("COMPILE ERROR:"), "{}", r.content);
    assert!(r.content.contains("src/lib.rs:2"), "{}", r.content);
}

#[tokio::test]
async fn run_tests_timeout_kills_the_run() {
    let ws = fixture("pytest_slow");
    let start = Instant::now();
    let r = run(json!({"timeout_s": 2}), &ctx(ws.path())).await;
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(r.meta["timed_out"], true, "{}", r.content);
    assert_eq!(r.meta["passed"], false);
    assert!(
        r.content.starts_with("TIMED OUT after 2 s (pytest)"),
        "{}",
        r.content
    );
}

#[tokio::test]
async fn path_outside_workspace_is_refused() {
    let ws = tempfile::tempdir().unwrap();
    let r = run(json!({"path": "../x"}), &ctx(ws.path())).await;
    assert!(r.is_error, "{}", r.content);
}

#[tokio::test]
async fn bad_arguments_are_errors() {
    let ws = tempfile::tempdir().unwrap();
    let c = ctx(ws.path());
    assert!(run(json!({"runner": "jest"}), &c).await.is_error);
    assert!(run(json!({"timeout_s": "soon"}), &c).await.is_error);
}

#[tokio::test]
async fn pytest_collection_error_is_an_error_not_a_pass() {
    let ws = fixture("pytest_import_error");
    let r = run(json!({}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], false, "{}", r.content);
    assert!(r.meta["errors"].as_u64().unwrap() >= 1, "{}", r.content);
    assert!(r.content.starts_with("FAILED:"), "{}", r.content);
}

#[tokio::test]
async fn all_skipped_pytest_run_is_not_a_pass() {
    let ws = fixture("pytest_skipped");
    let r = run(json!({}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], false, "{}", r.content);
    assert!(r.content.starts_with("NO TESTS:"), "{}", r.content);
}

#[tokio::test]
async fn all_ignored_cargo_run_is_not_a_pass() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_ignored");
    let r = run(json!({}), &ctx(ws.path())).await;
    assert_eq!(r.meta["passed"], false, "{}", r.content);
    assert!(r.content.starts_with("NO TESTS:"), "{}", r.content);
}

#[tokio::test]
async fn cargo_counts_survive_output_longer_than_the_display_cap() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_many");
    let r = run(json!({}), &ctx(ws.path())).await;
    assert_eq!(r.meta["total"], 201, "{}", r.content);
    assert_eq!(r.meta["failed"], 1, "{}", r.content);
    assert!(
        r.content.starts_with("FAILED: 1 of 201 tests (cargo)"),
        "{}",
        r.content
    );
    assert!(
        r.content.contains("a_first_the_one_that_fails") && r.content.contains("tests/a_first.rs:"),
        "{}",
        r.content
    );
}

#[tokio::test]
async fn cargo_package_tests_one_workspace_member() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_workspace");
    let r = run(json!({"path": ".", "package": "a"}), &ctx(ws.path())).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.meta["passed"], true, "{}", r.content);
    assert_eq!(r.content.trim(), "PASSED: 2 tests (cargo)");
}

#[tokio::test]
async fn cargo_crashed_test_binary_after_passing_tests_says_so() {
    if !have("cargo") {
        eprintln!("skipping: cargo is not installed");
        return;
    }
    let ws = fixture("cargo_workspace");
    let r = run(json!({"path": "."}), &ctx(ws.path())).await;
    assert!(r.is_error, "{}", r.content);
    assert_eq!(r.meta["passed"], false, "{}", r.content);
    assert_eq!(r.meta["total"], 2, "{}", r.content);
    assert!(
        r.content.starts_with(
            "cargo exited with code 101 after 2 tests ran and none failed: \
             a test binary crashed or could not start"
        ),
        "{}",
        r.content
    );
    // The stderr tail names the binary that died, so the model can act on it.
    assert!(r.content.contains("-p b"), "{}", r.content);
}

#[tokio::test]
async fn package_is_refused_for_pytest() {
    let ws = fixture("pytest_proj");
    let r = run(json!({"package": "a"}), &ctx(ws.path())).await;
    assert!(r.is_error, "{}", r.content);
    assert!(r.content.contains("cargo-only"), "{}", r.content);
}

#[test]
fn preview_shows_the_cargo_command() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let preview = lm_tools::command_preview(
        "run_tests",
        &json!({"package": "lm-core", "filter": "agent"}),
        dir.path(),
    )
    .unwrap();
    assert!(
        preview.starts_with("cargo test --no-fail-fast --message-format=json --manifest-path "),
        "{preview}"
    );
    assert!(
        preview.ends_with("Cargo.toml -p lm-core agent"),
        "{preview}"
    );
}

#[test]
fn preview_shows_the_pytest_command() {
    let dir = tempfile::tempdir().unwrap();
    let preview =
        lm_tools::command_preview("run_tests", &json!({"filter": "name or other"}), dir.path())
            .unwrap();
    assert!(preview.starts_with("python3 -m pytest "), "{preview}");
    assert!(
        preview.contains(" -q -p no:cacheprovider --junitxml=<report file> -k 'name or other'"),
        "{preview}"
    );
    assert!(!preview.contains("labmate-junit"), "{preview}");
}

#[test]
fn preview_of_run_tests_refuses_what_the_call_refuses() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        lm_tools::command_preview("run_tests", &json!({"path": "../outside"}), dir.path()).is_err()
    );
    assert!(
        lm_tools::command_preview("run_tests", &json!({"runner": "cargo"}), dir.path()).is_err(),
        "no Cargo.toml"
    );
}

#[test]
fn preview_of_shell_is_the_command_and_other_tools_show_their_arguments() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        lm_tools::command_preview("shell", &json!({"command": "cargo test"}), dir.path()).unwrap(),
        "cargo test"
    );
    assert!(lm_tools::command_preview("shell", &json!({}), dir.path()).is_err());
    assert_eq!(
        lm_tools::command_preview(
            "write_file",
            &json!({"path": "a.txt", "content": "x"}),
            dir.path()
        )
        .unwrap(),
        json!({"path": "a.txt", "content": "x"}).to_string()
    );
}
