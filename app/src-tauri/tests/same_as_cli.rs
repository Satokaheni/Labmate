//! The app runs the same engine as the `labmate` command line: given the same goal, model, config
//! and folder, both send the same first request, byte for byte, and store the same config hash.
//! The model is a mock server that records what it is sent. The CLI is the built binary.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::{Collect, Fixture, args, text};
use lm_core::permissions::PermissionMode;
use rusqlite::Connection;

fn cli_binary() -> Option<PathBuf> {
    let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/target/debug/labmate");
    bin.is_file().then_some(bin)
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
    cmd.args(["--permission", "full-access", "--model", "mock"])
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
        let started = sessions
            .start(
                &fx.config(),
                args(
                    conversation.clone(),
                    &fx.ws(),
                    goal,
                    PermissionMode::FullAccess,
                ),
                sink.clone(),
            )
            .await
            .unwrap();
        sink.until_closed().await;
        conversation = Some(started.conversation);
    }
}

async fn fixture() -> Fixture {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![text("Done.")]).await;
    fx
}

/// Runs the CLI, then the app, against one mock server. Returns each side's requests and store.
async fn both(
    bin: &Path,
    command: &str,
    goals: &[&str],
    extra: &[&str],
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let fx = fixture().await;
    let cli_store = fx.dir.path().join("cli.db");
    cli(bin, &fx, &cli_store, command, goals, extra);
    let from_cli = fx.requests().await;
    app(&fx, goals).await;
    let from_app = fx.requests().await[from_cli.len()..].to_vec();
    (from_cli, from_app, dump(&cli_store), dump(&fx.store()))
}

fn skip_note() {
    eprintln!(
        "SKIPPED: the labmate binary is not built; run `cargo build -p lm-cli` in harness/ (check.sh does)"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_turn_is_the_same_as_labmate_run() {
    let Some(bin) = cli_binary() else {
        return skip_note();
    };
    let (cli_req, app_req, cli_store, app_store) = both(&bin, "run", &["Say hi"], &[]).await;
    assert_eq!(cli_req.len(), 1);
    assert_eq!(cli_req[0], app_req[0], "the first request, byte for byte");
    assert_eq!(cli_store, app_store);
    assert!(cli_store[0].contains("hash="), "{cli_store:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_turns_in_one_conversation_are_the_same_as_labmate_chat() {
    let Some(bin) = cli_binary() else {
        return skip_note();
    };
    let goals = ["Say hi", "Now say bye"];
    let (cli_req, app_req, cli_store, app_store) = both(&bin, "chat", &goals, &[]).await;
    assert_eq!(cli_req.len(), 2);
    assert_eq!(cli_req, app_req, "both requests, byte for byte");
    assert_eq!(cli_store, app_store);
    let hashes: Vec<&String> = cli_store
        .iter()
        .filter(|l| l.starts_with("session"))
        .collect();
    assert_eq!(hashes.len(), 2, "{cli_store:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_setting_is_seen_by_the_comparison() {
    // The comparison must be able to fail: one setting changed on the CLI side only.
    let Some(bin) = cli_binary() else {
        return skip_note();
    };
    let extra = ["--set", "guards.citations=false"];
    let (_, _, cli_store, app_store) = both(&bin, "run", &["Say hi"], &extra).await;
    assert_ne!(cli_store[0], app_store[0], "the config hash differs");
}
