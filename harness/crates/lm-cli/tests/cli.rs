//! Drives the built `labmate` binary against a scripted OpenAI-compatible mock server.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use assert_cmd::Command;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Runtime;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

fn sse(chunks: &[Value]) -> ResponseTemplate {
    let mut s = String::new();
    for c in chunks {
        s.push_str(&format!("data: {c}\n\n"));
    }
    s.push_str("data: [DONE]\n\n");
    ResponseTemplate::new(200)
        .insert_header("content-type", "text/event-stream")
        .set_body_string(s)
}

fn text(t: &str) -> ResponseTemplate {
    sse(&[
        json!({"choices":[{"delta":{"content": t},"finish_reason":"stop"}],
               "usage":{"prompt_tokens":10,"completion_tokens":2}}),
    ])
}

fn tool(id: &str, name: &str, args: Value) -> ResponseTemplate {
    sse(&[
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function",
            "function":{"name":name,"arguments":args.to_string()}}]},"finish_reason":"tool_calls"}],
            "usage":{"prompt_tokens":10,"completion_tokens":3}}),
    ])
}

/// Like `tool`, with the prompt tokens the server reports for this request.
fn tool_usage(id: &str, name: &str, args: Value, prompt: u64) -> ResponseTemplate {
    sse(&[
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function",
            "function":{"name":name,"arguments":args.to_string()}}]},"finish_reason":"tool_calls"}],
            "usage":{"prompt_tokens":prompt,"completion_tokens":3}}),
    ])
}

struct Seq(AtomicUsize, Vec<ResponseTemplate>);
impl Respond for Seq {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let i = self.0.fetch_add(1, Ordering::SeqCst);
        self.1[i.min(self.1.len() - 1)].clone()
    }
}

/// The stage 2 instruction every test config ships.
const SUMMARY_MD: &str = "Summarize the work so far.\n";

struct Env {
    rt: Runtime,
    server: MockServer,
    dir: TempDir,
}

impl Env {
    fn new(max_iterations: u32, replies: Vec<ResponseTemplate>) -> Env {
        let rt = Runtime::new().unwrap();
        let server = rt.block_on(async {
            let s = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/v1/chat/completions"))
                .respond_with(Seq(0.into(), replies))
                .mount(&s)
                .await;
            s
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("config/prompts")).unwrap();
        std::fs::create_dir_all(dir.path().join("ws")).unwrap();
        std::fs::write(
            dir.path().join("config/models.toml"),
            format!(
                "[mock]\nprovider = \"openai\"\nbase_url = \"{}/v1\"\ncontext_window = 8192\nmax_attempts = 1\nrequest_timeout_s = 60\n",
                server.uri()
            ),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("config/harness.toml"),
            format!(
                "max_iterations = {max_iterations}\ntools = [\"write_file\", \"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
            ),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("config/prompts/system.md"),
            "You work in {workspace}.",
        )
        .unwrap();
        std::fs::write(dir.path().join("config/prompts/summary.md"), SUMMARY_MD).unwrap();
        Env { rt, server, dir }
    }

    fn config(&self) -> PathBuf {
        self.dir.path().join("config")
    }
    fn ws(&self) -> PathBuf {
        self.dir.path().join("ws")
    }
    fn store(&self) -> PathBuf {
        self.dir.path().join("out/events.db")
    }

    fn cmd(&self) -> Command {
        let mut c = Command::cargo_bin("labmate").unwrap();
        c.env_remove("LABMATE_CONFIG")
            .env_remove("LABMATE_STORE")
            .env("HOME", self.dir.path());
        c
    }

    fn run_cmd(&self, goal: &str) -> Command {
        self.run_cmd_with(goal, "mock", &self.ws())
    }

    fn run_cmd_with(&self, goal: &str, model: &str, ws: &Path) -> Command {
        let mut c = self.cmd();
        c.args(["run", goal, "--json", "--model", model, "--workspace"])
            .arg(ws)
            .arg("--config")
            .arg(self.config())
            .arg("--store")
            .arg(self.store());
        c
    }

    fn requests(&self) -> Vec<Value> {
        self.rt.block_on(async {
            self.server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .map(|r| serde_json::from_slice(&r.body).unwrap())
                .collect()
        })
    }
}

fn stdout_json(out: &std::process::Output) -> Value {
    let s = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        s.trim().lines().count(),
        1,
        "stdout must be one line: {s:?}"
    );
    assert!(s.ends_with('\n'));
    serde_json::from_str(s.trim()).unwrap()
}

fn trace(env: &Env) -> String {
    let out = env
        .cmd()
        .args(["trace", "--store"])
        .arg(env.store())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn run_json_reports_compactions() {
    let big = "x".repeat(2000);
    let write = |n: u32| json!({"path": format!("f{n}.txt"), "content": big});
    let env = Env::new(
        10,
        vec![
            tool_usage("c1", "write_file", write(1), 1500),
            tool_usage("c2", "write_file", write(2), 2700),
            tool_usage("c3", "write_file", write(3), 5200),
            tool("c4", "finish", json!({"answer":"ok"})),
        ],
    );
    // 8,192 tokens of window with 1,000 kept for the reply: compaction starts above about 5,000.
    std::fs::write(
        env.config().join("models.toml"),
        format!(
            "[mock]\nprovider = \"openai\"\nbase_url = \"{}/v1\"\ncontext_window = 8192\nmax_tokens = 1000\nmax_attempts = 1\nrequest_timeout_s = 60\n",
            env.server.uri()
        ),
    )
    .unwrap();
    let out = env
        .run_cmd("make files")
        .args(["--set", "context.keep_recent=1"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = stdout_json(&out);
    assert_eq!(v["status"], "done");
    assert_eq!(v["compactions"], 1);
    assert_eq!(v["summaries"], 0);
    let t = trace(&env);
    assert!(t.contains("compaction  trim: about"), "{t}");
    assert!(t.contains("masked 0 results, 2 arguments"), "{t}");
    // The fourth request carries the trimmed arguments and the note.
    let reqs = env.requests();
    let body = reqs[3].to_string();
    assert!(
        body.contains("[dropped to save context: 2000 chars]"),
        "{body}"
    );
    assert!(body.contains("[context note]"), "{body}");
}

#[test]
fn run_json_reports_summaries() {
    let write = |n: u32| json!({"path": format!("f{n}.txt"), "content": "a"});
    let env = Env::new(
        10,
        vec![
            tool_usage("c1", "write_file", write(1), 1500),
            tool_usage("c2", "write_file", write(2), 1600),
            text("## Goal\nmake files"),
            tool("c4", "finish", json!({"answer":"ok"})),
        ],
    );
    std::fs::write(
        env.config().join("models.toml"),
        format!(
            "[mock]\nprovider = \"openai\"\nbase_url = \"{}/v1\"\ncontext_window = 8192\nmax_tokens = 1000\nsummary_budget = 64\nmax_attempts = 1\nrequest_timeout_s = 60\n",
            env.server.uri()
        ),
    )
    .unwrap();
    // A tiny trigger, and results too short to trim: the third request is the summary.
    let out = env
        .run_cmd("make files")
        .args(["--set", "context.compact_at=0.02"])
        .args(["--set", "context.compact_to=0.01"])
        .args(["--set", "context.keep_files_share=0.0"])
        .args(["--set", "context.keep_recent=1"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = stdout_json(&out);
    assert_eq!(v["status"], "done");
    assert_eq!(v["summaries"], 1);
    assert_eq!(v["model_calls"], 4);
    let reqs = env.requests();
    assert_eq!(
        (
            reqs[0]["max_tokens"].clone(),
            reqs[0]["thinking_budget_tokens"].clone()
        ),
        (json!(1000), json!(0))
    );
    // The summary call: summary.md last, the context's token cap, the model's summary budget.
    let sum = &reqs[2];
    assert_eq!(sum["max_tokens"], 2048);
    assert_eq!(sum["thinking_budget_tokens"], 64);
    let msgs = sum["messages"].as_array().unwrap();
    assert_eq!(msgs.last().unwrap()["content"], SUMMARY_MD.trim_end());
    // The next loop request carries the summary after the goal.
    let goal = reqs[3]["messages"][1]["content"].as_str().unwrap();
    assert_eq!(
        goal,
        "make files\n\n[summary of earlier work, written by the model]\n## Goal\nmake files"
    );
    assert_eq!(reqs[3]["max_tokens"], 1000);
    let t = trace(&env);
    assert!(
        t.contains("compaction  summary: about") && t.contains("messages with a 18-char summary)"),
        "{t}"
    );
}

#[test]
fn missing_summary_prompt_is_exit_2_unless_context_is_off() {
    let env = Env::new(2, vec![text("ok")]);
    std::fs::remove_file(env.config().join("prompts/summary.md")).unwrap();
    let out = env.run_cmd("g").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("cannot read") && err.contains("summary.md"),
        "{err}"
    );
    assert!(env.requests().is_empty());
    // Context off: the file is never needed.
    let out = env
        .run_cmd("g")
        .args(["--set", "context.enabled=false"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn run_json_writes_file_and_reports_done() {
    let env = Env::new(
        10,
        vec![
            tool(
                "c1",
                "write_file",
                json!({"path":"hello.txt","content":"hi"}),
            ),
            tool("c2", "finish", json!({"answer":"ok"})),
        ],
    );
    let out = env.run_cmd("make a file").output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = stdout_json(&out);
    assert_eq!(v["status"], "done");
    assert_eq!(v["answer"], "ok");
    assert_eq!(v["tool_calls"], 2);
    assert_eq!(v["model_calls"], 2);
    assert_eq!(v["failed_tool_calls"], 0);
    assert_eq!(v["usage"]["prompt"], 20);
    assert_eq!(v["usage"]["completion"], 6);
    assert!(v["session_id"].as_str().unwrap().len() >= 20);
    assert!(v["elapsed_s"].is_number());
    assert_eq!(
        std::fs::read_to_string(env.ws().join("hello.txt")).unwrap(),
        "hi"
    );
}

#[test]
fn blocked_run_exits_1() {
    let env = Env::new(2, vec![tool("c1", "list_dir", json!({"path":"."}))]);
    let out = env.run_cmd("loop").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v = stdout_json(&out);
    assert_eq!(v["status"], "blocked");
    assert!(v["answer"].as_str().unwrap().starts_with("Stopped:"));
}

#[test]
fn bad_model_name_exits_2_with_message() {
    let env = Env::new(2, vec![text("x")]);
    let out = env.run_cmd_with("g", "nope", &env.ws()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("nope"), "{err}");
    let v = stdout_json(&out);
    assert_eq!(v["status"], "error");
    assert!(v["answer"].as_str().unwrap().contains("nope"));
}

fn set_tools(env: &Env, tools: &str) {
    std::fs::write(
        env.config().join("harness.toml"),
        format!(
            "max_iterations = 5\ntools = {tools}\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
        ),
    )
    .unwrap();
}

#[test]
fn unknown_tool_names_exit_2_naming_all_of_them() {
    let env = Env::new(2, vec![text("x")]);
    set_tools(&env, r#"["read_file", "read-file", "shel", "shell"]"#);
    for out in [
        env.run_cmd("g").output().unwrap(),
        env.cmd()
            .args(["chat", "--model", "mock", "--workspace"])
            .arg(env.ws())
            .arg("--config")
            .arg(env.config())
            .arg("--store")
            .arg(env.store())
            .write_stdin("hi\n")
            .output()
            .unwrap(),
    ] {
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("read-file") && err.contains("shel"), "{err}");
        assert!(
            err.contains("known tools:") && err.contains("read_file"),
            "{err}"
        );
        assert!(
            !err.contains("\"shell\""),
            "a valid name was reported: {err}"
        );
    }
    assert!(env.requests().is_empty());
}

#[test]
fn rendered_system_prompt_lists_exactly_the_enabled_tools() {
    let env = Env::new(2, vec![text("ok")]);
    set_tools(&env, r#"["list_dir", "glob"]"#);
    std::fs::write(
        env.config().join("prompts/system.md"),
        "Tools: {tools}. Dir {workspace}.",
    )
    .unwrap();
    let out = env.run_cmd("g").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let reqs = env.requests();
    let system = reqs[0]["messages"][0]["content"].as_str().unwrap();
    assert!(
        system.starts_with("Tools: list_dir, glob, finish. Dir "),
        "{system}"
    );
}

#[test]
fn deadline_flag_overrides_the_config_deadline() {
    // harness.toml says 600 s; the flag makes the 30 s model call miss a 1 s deadline.
    let env = Env::new(5, vec![text("late").set_delay(Duration::from_secs(30))]);
    let started = std::time::Instant::now();
    let out = env
        .run_cmd("slow")
        .args(["--deadline-s", "1"])
        .output()
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(15));
    assert_eq!(out.status.code(), Some(1));
    let v = stdout_json(&out);
    assert_eq!(v["status"], "blocked");
    assert!(
        v["answer"]
            .as_str()
            .unwrap()
            .starts_with("Stopped: deadline"),
        "{v}"
    );
}

#[test]
fn missing_workspace_exits_2() {
    let env = Env::new(2, vec![text("x")]);
    let out = env
        .run_cmd_with("g", "mock", Path::new("/nonexistent/lm-ws"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(stdout_json(&out)["status"], "error");
}

#[test]
fn terminal_model_error_exits_3() {
    let env = Env::new(
        2,
        vec![ResponseTemplate::new(400).set_body_string("bad request")],
    );
    let out = env.run_cmd("g").output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    let v = stdout_json(&out);
    assert_eq!(v["status"], "model_error");
    assert!(v["answer"].as_str().unwrap().contains("400"));
}

#[cfg(unix)]
#[test]
fn sigint_exits_130_and_logs_cancel() {
    let env = Env::new(5, vec![text("late").set_delay(Duration::from_secs(30))]);
    let child = std::process::Command::new(assert_cmd::cargo::cargo_bin("labmate"))
        .args(["run", "slow", "--json", "--model", "mock", "--workspace"])
        .arg(env.ws())
        .arg("--config")
        .arg(env.config())
        .arg("--store")
        .arg(env.store())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Wait until the model request has arrived, so the signal handler is installed.
    let t0 = std::time::Instant::now();
    while env.requests().is_empty() {
        assert!(t0.elapsed() < Duration::from_secs(10), "no request arrived");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(500));
    let sent = std::time::Instant::now();
    unsafe { libc::kill(child.id() as i32, libc::SIGINT) };
    let out = child.wait_with_output().unwrap();
    assert!(sent.elapsed() < Duration::from_secs(3));
    assert_eq!(out.status.code(), Some(130));
    assert_eq!(stdout_json(&out)["status"], "cancelled");
    let t = trace(&env);
    let cancel = t.find("cancel").expect(&t);
    let end = t.rfind(" end ").expect(&t);
    assert!(cancel < end, "{t}");
}

#[test]
fn trace_prints_latest_session() {
    let env = Env::new(
        10,
        vec![
            tool("c1", "write_file", json!({"path":"a.txt","content":"x"})),
            tool("c2", "finish", json!({"answer":"all done"})),
        ],
    );
    let out = env.run_cmd("write a file").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let t = trace(&env);
    let lines: Vec<&str> = t.lines().collect();
    assert!(
        lines[0].contains("goal") && lines[0].contains("write a file"),
        "{t}"
    );
    assert!(lines[0].contains("+0.00"), "{t}");
    assert!(t.contains("model_request"), "{t}");
    assert!(t.contains("model_response"), "{t}");
    assert!(t.contains("tool_call") && t.contains("write_file"), "{t}");
    assert!(
        t.contains("tool_result") && t.contains("write_file ok"),
        "{t}"
    );
    assert!(
        lines.last().unwrap().contains("end") && lines.last().unwrap().contains("done"),
        "{t}"
    );

    let sid = stdout_json(&env.run_cmd("again").output().unwrap())["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let out = env
        .cmd()
        .args(["trace", "nonexistent-session", "--store"])
        .arg(env.store())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = env
        .cmd()
        .args(["trace", &sid, "--store"])
        .arg(env.store())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("again"));
}

#[test]
fn trace_notes_skipped_unknown_kinds() {
    let env = Env::new(5, vec![text("unused")]);
    std::fs::create_dir_all(env.store().parent().unwrap()).unwrap();
    let store = lm_store::Store::open(&env.store()).unwrap();
    let conv = store.new_conversation("goal", "ws", "m").unwrap();
    let s = store.new_session(&conv, 1, "goal", "m", "h").unwrap();
    store
        .append(&s, lm_store::EventKind::Goal, json!({"goal": "goal"}))
        .unwrap();
    store.finish(&s, "done").unwrap();
    drop(store);
    let db = rusqlite::Connection::open(env.store()).unwrap();
    db.execute(
        "INSERT INTO events (session_id, seq, ts, kind, payload) VALUES (?1, 2, 0.0, 'jobs', '{}')",
        [&s.0],
    )
    .unwrap();

    let t = trace(&env);
    assert!(
        t.ends_with("note: skipped 1 event of a kind this labmate doesn't know (jobs)\n"),
        "{t}"
    );
}

#[test]
fn chat_keeps_history_across_lines() {
    let env = Env::new(5, vec![text("first answer"), text("second answer")]);
    let out = env
        .cmd()
        .args(["chat", "--model", "mock", "--workspace"])
        .arg(env.ws())
        .arg("--config")
        .arg(env.config())
        .arg("--store")
        .arg(env.store())
        .write_stdin("alpha goal\nbeta goal\n/quit\nnever sent\n")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("first answer") && stdout.contains("second answer"),
        "{stdout}"
    );
    let reqs = env.requests();
    assert_eq!(reqs.len(), 2);
    let second = reqs[1]["messages"].to_string();
    assert!(
        second.contains("alpha goal") && second.contains("first answer"),
        "{second}"
    );
    assert!(second.contains("beta goal"));
}

fn config_hashes(env: &Env) -> Vec<String> {
    let db = rusqlite::Connection::open(env.store()).unwrap();
    let mut st = db
        .prepare("SELECT config_hash FROM sessions ORDER BY rowid")
        .unwrap();
    st.query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

const CITE_RULE: &str = "When you answer from web sources, cite them: put the URL of the page that supports each finding next to it, and leave out claims you cannot tie to a source you read.";

#[test]
fn prompt_rule_is_appended_and_changes_config_hash() {
    let env = Env::new(2, vec![text("ok")]);
    std::fs::write(env.config().join("prompts/cite_sources.md"), CITE_RULE).unwrap();
    let h = std::fs::read_to_string(env.config().join("harness.toml")).unwrap();
    std::fs::write(
        env.config().join("harness.toml"),
        format!("prompt_rules = [\"prompts/cite_sources.md\"]\n{h}"),
    )
    .unwrap();

    assert_eq!(env.run_cmd("g").output().unwrap().status.code(), Some(0));
    let out = env
        .run_cmd("g")
        .args(["--set", "prompt_rules=[]"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    let reqs = env.requests();
    let with = reqs[0]["messages"][0]["content"].as_str().unwrap();
    let without = reqs[1]["messages"][0]["content"].as_str().unwrap();
    assert!(with.ends_with(CITE_RULE), "{with}");
    assert!(with.contains(&format!("\n\n{CITE_RULE}")), "{with}");
    assert!(!without.contains(CITE_RULE), "{without}");
    let hashes = config_hashes(&env);
    assert_eq!(hashes.len(), 2);
    assert_ne!(hashes[0], hashes[1]);
}

#[test]
fn missing_prompt_rule_file_is_exit_2() {
    let env = Env::new(2, vec![text("ok")]);
    let out = env
        .run_cmd("g")
        .args(["--set", "prompt_rules=['prompts/nope.md']"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("cannot read") && err.contains("nope.md"),
        "{err}"
    );
    assert!(env.requests().is_empty());
}

#[test]
fn run_json_reports_guard_refusals() {
    let env = Env::new(
        10,
        vec![
            tool("c1", "finish", json!({"answer":"done early"})),
            tool(
                "c2",
                "write_file",
                json!({"path":"notes.md","content":"hi"}),
            ),
            tool("c3", "finish", json!({"answer":"ok"})),
        ],
    );
    let out = env.run_cmd("write the notes to notes.md").output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = stdout_json(&out);
    assert_eq!(v["status"], "done");
    assert_eq!(v["guard_refusals"], 1);
}

fn set_shell_tools(env: &Env) {
    set_tools(env, "[\"shell\", \"write_file\", \"list_dir\"]");
}

fn append_harness(env: &Env, line: &str) {
    let path = env.config().join("harness.toml");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(line);
    text.push('\n');
    std::fs::write(path, text).unwrap();
}

fn chat_cmd_in(env: &Env, ws: &Path, extra: &[&str]) -> Command {
    let mut c = env.cmd();
    c.args(["chat", "--workspace"])
        .arg(ws)
        .arg("--config")
        .arg(env.config())
        .arg("--store")
        .arg(env.store())
        .args(extra);
    c
}

fn chat_cmd(env: &Env, extra: &[&str]) -> Command {
    chat_cmd_in(env, &env.ws(), extra)
}

fn conversations_cmd(env: &Env) -> Command {
    let mut c = env.cmd();
    c.args(["conversations", "--store"]).arg(env.store());
    c
}

/// The id a new chat printed as `[conversation {id}]` on stderr.
fn conversation_id(out: &std::process::Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let start = err
        .find("[conversation ")
        .unwrap_or_else(|| panic!("{err}"))
        + "[conversation ".len();
    let end = start + err[start..].find(']').unwrap_or_else(|| panic!("{err}"));
    err[start..end].to_string()
}

#[test]
fn run_defaults_to_full_access() {
    let env = Env::new(
        5,
        vec![
            tool("c1", "shell", json!({"command": "touch marker"})),
            tool("c2", "finish", json!({"answer": "ok"})),
        ],
    );
    set_shell_tools(&env);
    let out = env.run_cmd("run the command").output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = stdout_json(&out);
    assert_eq!(v["status"], "done");
    assert_eq!(v["tool_calls"], 2);
    assert!(env.ws().join("marker").exists());
}

#[test]
fn run_in_workspace_write_refuses_shell() {
    let env = Env::new(
        5,
        vec![
            tool("c1", "shell", json!({"command": "touch marker"})),
            tool("c2", "finish", json!({"answer": "ok"})),
        ],
    );
    set_shell_tools(&env);
    let mut c = env.run_cmd("run the command");
    c.args(["--permission", "workspace-write"]);
    c.output().unwrap();
    assert!(!env.ws().join("marker").exists());
    let t = trace(&env);
    assert!(t.contains("request shell: touch marker"), "{t}");
    assert!(t.contains("none after"), "{t}");
}

#[test]
fn harness_toml_mode_applies_and_the_flag_beats_it() {
    let env = Env::new(
        5,
        vec![
            tool("c1", "write_file", json!({"path": "a.txt", "content": "x"})),
            tool("c2", "finish", json!({"answer": "ok"})),
            tool("c3", "write_file", json!({"path": "b.txt", "content": "y"})),
            tool("c4", "finish", json!({"answer": "ok"})),
        ],
    );
    append_harness(&env, "permission_mode = \"read-only\"");
    env.run_cmd("write a").output().unwrap();
    assert!(!env.ws().join("a.txt").exists());

    let mut c = env.run_cmd("write b");
    c.args(["--permission", "full-access"]);
    c.output().unwrap();
    assert!(env.ws().join("b.txt").exists());
}

#[test]
fn chat_defaults_to_workspace_write_without_a_terminal() {
    let env = Env::new(
        5,
        vec![
            tool("c1", "shell", json!({"command": "touch marker"})),
            tool("c2", "finish", json!({"answer": "ok"})),
        ],
    );
    set_shell_tools(&env);
    let out = chat_cmd(&env, &[])
        .write_stdin("run the command\n/quit\n")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("labmate: no terminal to answer approvals; shell and run_tests will be refused (use --permission full-access to allow them)"),
        "{err}"
    );
    assert!(!env.ws().join("marker").exists());
}

#[test]
fn chat_resume_continues_the_conversation() {
    let env = Env::new(5, vec![text("first answer"), text("second answer")]);
    let first = chat_cmd(&env, &[])
        .write_stdin("alpha goal\n/quit\n")
        .output()
        .unwrap();
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let id = conversation_id(&first);
    let second = chat_cmd(&env, &["--resume", &id])
        .write_stdin("beta goal\n/quit\n")
        .output()
        .unwrap();
    assert_eq!(
        second.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let err = String::from_utf8_lossy(&second.stderr);
    assert!(err.contains("resuming \"alpha goal\" (1 turn) in"), "{err}");
    let reqs = env.requests();
    assert_eq!(reqs.len(), 2);
    let msgs = reqs[1]["messages"].to_string();
    assert!(
        msgs.contains("alpha goal") && msgs.contains("first answer"),
        "{msgs}"
    );
}

#[test]
fn chat_resume_latest_and_by_prefix() {
    let env = Env::new(5, vec![text("one"), text("two"), text("three")]);
    let first = chat_cmd(&env, &[])
        .write_stdin("alpha goal\n/quit\n")
        .output()
        .unwrap();
    let id = conversation_id(&first);
    let latest = chat_cmd(&env, &["--resume", "latest"])
        .write_stdin("beta goal\n/quit\n")
        .output()
        .unwrap();
    assert_eq!(latest.status.code(), Some(0));
    let prefix: String = id.chars().take(12).collect();
    let by_prefix = chat_cmd(&env, &["--resume", &prefix])
        .write_stdin("gamma goal\n/quit\n")
        .output()
        .unwrap();
    assert_eq!(
        by_prefix.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&by_prefix.stderr)
    );
    let reqs = env.requests();
    assert_eq!(reqs.len(), 3);
    assert!(reqs[1]["messages"].to_string().contains("alpha goal"));
    assert!(reqs[2]["messages"].to_string().contains("beta goal"));
    let listed = conversations_cmd(&env).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&listed.stdout).lines().count(), 1);
}

#[test]
fn chat_resume_rejects_another_workspace() {
    let env = Env::new(5, vec![text("one")]);
    let first = chat_cmd(&env, &[])
        .write_stdin("alpha goal\n/quit\n")
        .output()
        .unwrap();
    let id = conversation_id(&first);
    let other = env.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let out = chat_cmd_in(&env, &other, &["--resume", &id])
        .write_stdin("beta goal\n/quit\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(&format!("conversation {id} works in")),
        "{err}"
    );
    assert!(err.contains("drop --workspace or pass that path"), "{err}");
}

#[test]
fn conversations_lists_newest_first() {
    let env = Env::new(
        5,
        vec![
            tool("c1", "finish", json!({"answer": "a"})),
            tool("c2", "finish", json!({"answer": "b"})),
        ],
    );
    env.run_cmd("first goal").output().unwrap();
    env.run_cmd("second goal").output().unwrap();
    let out = conversations_cmd(&env).output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    assert!(lines[0].ends_with("1 turn  second goal"), "{stdout}");
    assert!(lines[1].ends_with("1 turn  first goal"), "{stdout}");
}

#[test]
fn conversations_with_none_says_so() {
    let env = Env::new(5, vec![text("unused")]);
    let out = conversations_cmd(&env).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no conversations"));
}

#[test]
fn bad_permission_value_is_a_usage_error() {
    let env = Env::new(5, vec![text("unused")]);
    let mut c = env.run_cmd("g");
    c.args(["--permission", "admin"]);
    let out = c.output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    for mode in ["read-only", "workspace-write", "full-access"] {
        assert!(err.contains(mode), "{err}");
    }
}
