//! The app runs the same engine as the `labmate` command line: given the same goal, model, config
//! and folder, both send the same first request, byte for byte, and store the same config hash.
//! The model is a mock server that records what it is sent. The CLI is the built binary: its path
//! is in `LABMATE_CLI` (`app/check.sh` sets it), else `harness/target/debug/labmate`. A missing
//! binary fails these tests, never skips them, and they are `#[ignore]`d so a plain `cargo test`
//! without a built binary doesn't run them: `check.sh` runs them by name.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::{Collect, Fixture, args, text, tool};
use lm_core::permissions::PermissionMode;
use rusqlite::Connection;
use serde_json::json;

fn cli_binary() -> PathBuf {
    cli_binary_at(std::env::var_os("LABMATE_CLI"))
}

/// The binary at `named` (the value of `LABMATE_CLI`), else the harness's debug build. A binary
/// that isn't there is a failure with the reason, not a skip.
fn cli_binary_at(named: Option<std::ffi::OsString>) -> PathBuf {
    let bin = named.map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/target/debug/labmate"),
        PathBuf::from,
    );
    assert!(
        bin.is_file(),
        "the labmate binary isn't at {}",
        bin.display()
    );
    bin
}

/// What differs between two runs of the same thing, and is named here so nothing else may:
/// the ids (replaced in the dump) and the times the runs took.
const TIMES: [&str; 3] = ["elapsed_ms", "elapsed_s", "duration_ms"];

fn without_times(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            map.retain(|k, _| !TIMES.contains(&k.as_str()));
            map.values_mut().for_each(without_times);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(without_times),
        _ => {}
    }
}

/// What a store says about its sessions, as lines, with ids and times left out.
fn dump(store: &Path) -> Vec<String> {
    let db = Connection::open(store).unwrap();
    let mut out = Vec::new();
    // The chat itself: its title, folder, model, how many turns it has and the history it saved.
    let chats: Vec<(String, String, String, String, i64, Option<String>)> = db
        .prepare("SELECT id, title, workspace, model, turns, history FROM conversations")
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(chats.len(), 1, "one chat in each store");
    for (id, title, folder, model, turns, history) in chats {
        let mut saved: serde_json::Value =
            serde_json::from_str(&history.expect("the chat saved its history")).unwrap();
        without_times(&mut saved);
        let saved = saved.to_string().replace(&id, "<conversation>");
        out.push(format!(
            "chat title={title} folder={folder} model={model} turns={turns} history={saved}"
        ));
    }
    let mut q = db
        .prepare("SELECT id, conversation_id, turn, goal, model, config_hash, status FROM sessions ORDER BY turn")
        .unwrap();
    let rows: Vec<(String, String, i64, String, String, String, String)> = q
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (id, conv, turn, goal, model, hash, status) in rows {
        out.push(format!(
            "session turn={turn} goal={goal} model={model} hash={hash} status={status}"
        ));
        let mut e = db
            .prepare("SELECT seq, kind, payload FROM events WHERE session_id = ?1 ORDER BY seq")
            .unwrap();
        let events: Vec<(i64, String, String)> = e
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for (seq, kind, payload) in events {
            let p = payload
                .replace(&id, "<session>")
                .replace(&conv, "<conversation>");
            let mut value: serde_json::Value = serde_json::from_str(&p).unwrap();
            without_times(&mut value);
            out.push(format!("  {seq} {kind} {value}"));
        }
    }
    out
}

/// Runs the built CLI: `command` is `run` with one goal, or `chat` with every goal on stdin.
fn cli(bin: &Path, fx: &Fixture, store: &Path, command: &str, goals: &[&str], extra: &[&str]) {
    let mut cmd = Command::new(bin);
    cmd.arg(command);
    if command == "run" {
        cmd.arg(goals[0]);
    }
    cmd.args(["--permission", "full-access"])
        .arg("--config")
        .arg(fx.config())
        .arg("--store")
        .arg(store)
        .arg("--workspace")
        .arg(fx.ws())
        .args(extra)
        .env_remove("LABMATE_CONFIG")
        .env_remove("LABMATE_STORE")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        if command == "chat" {
            for goal in goals {
                writeln!(stdin, "{goal}").unwrap();
            }
        }
    }
    assert!(child.wait().unwrap().success(), "labmate {command} failed");
}

/// The app's turns: the first starts a chat, the rest continue it.
async fn app(fx: &Fixture, goals: &[&str]) {
    let sessions = fx.sessions();
    let mut conversation = None;
    for goal in goals {
        let sink = Collect::new();
        let mut start = args(
            conversation.clone(),
            &fx.ws(),
            goal,
            PermissionMode::FullAccess,
        );
        start.model = MODEL.into();
        let started = sessions
            .start(&fx.config(), start, sink.clone())
            .await
            .unwrap();
        sink.until_closed().await;
        conversation = Some(started.conversation);
    }
}

const SHIPPED: &str = "../../harness/config";
const MODEL: &str = "qwen38-27b";

/// The shipped config, with every model's address pointing at the mock server: all its tools,
/// prompt rules, guards and sampler values, as a measurement would use them.
fn use_shipped_config(fx: &Fixture) {
    fn copy(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dst.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join(SHIPPED),
        &fx.config(),
    );
    let models = fx.config().join("models.toml");
    let text = std::fs::read_to_string(&models).unwrap();
    let url = format!("{}/v1", fx.server.uri());
    assert!(text.contains("http://127.0.0.1:18000/v1"));
    std::fs::write(models, text.replace("http://127.0.0.1:18000/v1", &url)).unwrap();
}

/// The model's replies for the goals: the first turn calls a tool, then answers; later turns
/// answer. A tool result and a saved tool call are then compared too.
fn replies(turns: usize) -> Vec<wiremock::ResponseTemplate> {
    let write = tool(
        "c1",
        "write_file",
        json!({"path": "out.txt", "content": "hello"}),
    );
    let mut replies = vec![write, text("Wrote it.")];
    replies.extend((1..turns).map(|_| text("Done.")));
    replies
}

/// Empties the workspace, so the second side starts from the same folder as the first.
fn reset(ws: &Path) {
    for entry in std::fs::read_dir(ws).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            std::fs::remove_dir_all(path).unwrap();
        } else {
            std::fs::remove_file(path).unwrap();
        }
    }
}

/// Runs the CLI, then the app, against one mock server. Returns each side's requests and store.
async fn both(
    command: &str,
    goals: &[&str],
    extra: &[&str],
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let bin = cli_binary();
    let fx = Fixture::new().await;
    use_shipped_config(&fx);
    fx.script(replies(goals.len())).await;
    let cli_store = fx.dir.path().join("cli.db");
    let mut extra = extra.to_vec();
    extra.extend(["--model", MODEL]);
    cli(&bin, &fx, &cli_store, command, goals, &extra);
    let from_cli = fx.requests().await;
    assert!(
        fx.ws().join("out.txt").is_file(),
        "the tool ran on the CLI side"
    );
    reset(&fx.ws());
    // A new script starts the replies again, and clears the requests recorded so far.
    fx.script(replies(goals.len())).await;
    app(&fx, goals).await;
    assert!(
        fx.ws().join("out.txt").is_file(),
        "the tool ran on the app side"
    );
    let from_app = fx.requests().await;
    (from_cli, from_app, dump(&cli_store), dump(&fx.store()))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the built labmate binary: set LABMATE_CLI or run with --ignored after cargo build -p lm-cli"]
async fn the_first_turn_is_the_same_as_labmate_run() {
    let (cli_req, app_req, cli_store, app_store) = both("run", &["Say hi"], &[]).await;
    assert_eq!(cli_req.len(), 2, "the tool call, then the answer");
    assert_eq!(cli_req, app_req, "every request, byte for byte");
    assert_eq!(cli_store, app_store);
    assert!(
        cli_store.iter().any(|l| l.contains("tool_result")),
        "{cli_store:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the built labmate binary: set LABMATE_CLI or run with --ignored after cargo build -p lm-cli"]
async fn two_turns_in_one_conversation_are_the_same_as_labmate_chat() {
    let goals = ["Say hi", "Now say bye"];
    let (cli_req, app_req, cli_store, app_store) = both("chat", &goals, &[]).await;
    assert_eq!(
        cli_req.len(),
        3,
        "turn one makes two requests, turn two one"
    );
    assert_eq!(cli_req, app_req, "every request, byte for byte");
    assert_eq!(cli_store, app_store);
    let sessions = cli_store
        .iter()
        .filter(|l| l.starts_with("session"))
        .count();
    assert_eq!(sessions, 2, "{cli_store:?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the built labmate binary: set LABMATE_CLI or run with --ignored after cargo build -p lm-cli"]
async fn a_changed_setting_is_seen_by_the_comparison() {
    // The comparison must be able to fail: one setting changed on the CLI side only.
    let extra = ["--set", "guards.citations=false"];
    let (_, _, cli_store, app_store) = both("run", &["Say hi"], &extra).await;
    let hash = |dump: &[String]| dump.iter().find(|l| l.starts_with("session")).cloned();
    assert_ne!(
        hash(&cli_store),
        hash(&app_store),
        "the config hash differs"
    );
}

#[test]
fn a_missing_binary_fails_instead_of_skipping() {
    let result = std::panic::catch_unwind(|| cli_binary_at(Some("/no/such/labmate".into())));
    assert!(result.is_err());
}
