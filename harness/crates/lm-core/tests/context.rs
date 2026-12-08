mod common;

use std::collections::HashMap;

use common::*;
use lm_core::agent::{Agent, RunResult, Status};
use lm_core::config::HarnessConfig;
use lm_core::context::{
    Estimator, Facts, NOTE_PREFIX, STUB_PREFIX, SUMMARY_LABEL, SUPERSEDED, TrimRules, place_note,
    request_chars, summary_request, trim,
};
use lm_model::{ChatRequest, ChatResponse, Message, ToolCall, ToolSpec};
use lm_store::{EventKind, EventRow, Store};
use lm_tools::{Registry, Tool, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

// ---- pure: trim --------------------------------------------------------------------------

fn call(id: &str, name: &str, args: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: name.into(),
        arguments: args.into(),
    }
}

fn assistant(calls: Vec<ToolCall>) -> Message {
    Message::Assistant {
        text: String::new(),
        reasoning: None,
        tool_calls: calls,
    }
}

fn result(id: &str, content: &str) -> Message {
    Message::ToolResult {
        call_id: id.into(),
        content: content.into(),
        is_error: false,
    }
}

/// system, user goal, then `n` turns of one `read_file` call with a 1000-char result each.
fn history_of(n: usize) -> Vec<Message> {
    let mut h = vec![
        Message::System { text: "sys".into() },
        Message::User {
            text: "goal".into(),
        },
    ];
    for i in 0..n {
        h.push(assistant(vec![call(
            &format!("c{i}"),
            "read_file",
            &format!("{{\"path\":\"f{i}.txt\"}}"),
        )]));
        h.push(result(&format!("c{i}"), &"x".repeat(1000)));
    }
    h
}

/// Tokens = result and argument chars / 4.
fn size(m: &[Message]) -> u64 {
    m.iter()
        .map(|m| match m {
            Message::ToolResult { content, .. } => content.chars().count() as u64,
            Message::Assistant { tool_calls, .. } => tool_calls
                .iter()
                .map(|t| t.arguments.chars().count() as u64)
                .sum(),
            _ => 0,
        })
        .sum::<u64>()
        / 4
}

fn contents(h: &[Message]) -> Vec<String> {
    h.iter()
        .filter_map(|m| match m {
            Message::ToolResult { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn trim_masks_oldest_results_and_keeps_recent() {
    let mut h = history_of(6);
    // 6 results of 250 "tokens" each (1,500 in all); masking two leaves about 1,090.
    let report = trim(
        &mut h,
        2,
        &TrimRules::keep_recent(2),
        1100,
        &size,
        &HashMap::new(),
    );
    let c = contents(&h);
    assert_eq!(report.masked_results, 2);
    assert_eq!(
        c[0],
        "[dropped to save context: read_file({\"path\":\"f0.txt\"}) returned 1000 chars; call it again if you need it]"
    );
    assert!(c[1].starts_with("[dropped to save context: read_file({\"path\":\"f1.txt\"})"));
    for kept in &c[2..] {
        assert_eq!(kept.len(), 1000);
    }
    assert!(report.estimate_after <= 1100);

    // Even with a target of zero, the last `keep_recent` stay whole.
    let mut h = history_of(6);
    let report = trim(
        &mut h,
        2,
        &TrimRules::keep_recent(2),
        0,
        &size,
        &HashMap::new(),
    );
    let c = contents(&h);
    assert_eq!(report.masked_results, 4);
    assert!(c[..4].iter().all(|s| s.starts_with(STUB_PREFIX)));
    assert!(c[4..].iter().all(|s| s.len() == 1000));

    // A second pass does not mask a stub again.
    let again = trim(
        &mut h,
        2,
        &TrimRules::keep_recent(2),
        0,
        &size,
        &HashMap::new(),
    );
    assert_eq!(again.masked_results, 0);
}

#[test]
fn trim_stops_at_goal_start_and_skips_placeholders_and_short_results() {
    let mut h = history_of(4);
    // Result 0 belongs to an earlier goal; result 1 is a placeholder; result 2 is shorter than
    // its own stub would be.
    h[5] = result("c1", "not run: the run stopped");
    h[7] = result("c2", "ok");
    let before = h.clone();
    let report = trim(
        &mut h,
        4,
        &TrimRules::keep_recent(1),
        0,
        &size,
        &HashMap::new(),
    );
    assert_eq!(report.masked_results, 0);
    assert_eq!(h, before);
}

#[test]
fn request_chars_ignores_assistant_reasoning() {
    let with = |r: Option<&str>| {
        vec![
            Message::User {
                text: "goal".into(),
            },
            Message::Assistant {
                text: "t".into(),
                reasoning: r.map(String::from),
                tool_calls: vec![call("c0", "list_dir", "{}")],
            },
        ]
    };
    let a = request_chars(&with(None), &[]);
    assert_eq!(a, request_chars(&with(Some(&"think ".repeat(500))), &[]));
}

#[test]
fn trim_does_not_unread_a_path_that_a_kept_read_still_shows() {
    let mut h = history_of(4);
    let reads: HashMap<String, String> = [("c0", "a.txt"), ("c1", "b.txt"), ("c3", "a.txt")]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let report = trim(&mut h, 2, &TrimRules::keep_recent(1), 0, &size, &reads);
    assert_eq!(report.masked_results, 3);
    // a.txt was read again by c3, which is kept.
    assert_eq!(report.unread_paths, vec!["b.txt"]);
}

#[test]
fn trim_reports_the_paths_of_masked_reads() {
    let mut h = history_of(4);
    let reads: HashMap<String, String> = [("c0", "f0.txt"), ("c1", "f1.txt"), ("c3", "f3.txt")]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let report = trim(&mut h, 2, &TrimRules::keep_recent(1), 0, &size, &reads);
    assert_eq!(report.unread_paths, vec!["f0.txt", "f1.txt"]);
}

#[test]
fn trim_reports_the_call_ids_of_masked_results() {
    let mut h = history_of(4);
    let report = trim(
        &mut h,
        2,
        &TrimRules::keep_recent(1),
        0,
        &size,
        &HashMap::new(),
    );
    assert_eq!(report.masked_results, 3);
    assert_eq!(report.masked_calls, vec!["c0", "c1", "c2"]);
}

#[test]
fn trimmed_history_keeps_every_tool_call_answered() {
    let mut h = history_of(8);
    let before_len = h.len();
    let ids_before: Vec<String> = h
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();
    trim(
        &mut h,
        2,
        &TrimRules::keep_recent(3),
        0,
        &size,
        &HashMap::new(),
    );
    assert_eq!(h.len(), before_len);
    // Same order, same ids, and each assistant call is answered by the next message.
    let ids_after: Vec<String> = h
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(ids_before, ids_after);
    for pair in h[2..].chunks(2) {
        match pair {
            [
                Message::Assistant { tool_calls, .. },
                Message::ToolResult { call_id, .. },
            ] => assert_eq!(&tool_calls[0].id, call_id),
            other => panic!("unexpected pair {other:?}"),
        }
    }
}

#[test]
fn trim_shrinks_large_old_tool_call_arguments_to_valid_json() {
    let big = "y".repeat(3000);
    let args =
        json!({"path": "a.py", "content": big, "nested": {"list": ["short", "z".repeat(900)]}})
            .to_string();
    let mut h = vec![
        Message::System { text: "sys".into() },
        Message::User {
            text: "goal".into(),
        },
        assistant(vec![call("w0", "write_file", &args)]),
        result("w0", "created a.py"),
        assistant(vec![call("w1", "write_file", &args)]),
        result("w1", "created b.py"),
        assistant(vec![call("w2", "write_file", &args)]),
        result("w2", "created c.py"),
    ];
    // Weighs argument chars only, so only shrinking the arguments can reach the target.
    let report = trim(
        &mut h,
        2,
        &TrimRules::keep_recent(1),
        200,
        &size,
        &HashMap::new(),
    );
    assert_eq!(report.masked_results, 0, "short results are not masked");
    assert_eq!(report.masked_args, 4);
    let arg = |i: usize| match &h[i] {
        Message::Assistant { tool_calls, .. } => tool_calls[0].arguments.clone(),
        _ => unreachable!(),
    };
    for i in [2, 4] {
        let v: Value = serde_json::from_str(&arg(i)).unwrap();
        assert_eq!(v["path"], "a.py");
        assert_eq!(v["content"], "[dropped to save context: 3000 chars]");
        assert_eq!(v["nested"]["list"][0], "short");
        assert_eq!(
            v["nested"]["list"][1],
            "[dropped to save context: 900 chars]"
        );
    }
    // The newest call's turn is the last kept result's, so its arguments stay whole.
    assert_eq!(arg(6), args);
}

// ---- pure: read floor and stubs that name the file ---------------------------------------

fn rules<'a>(min_read_chars: usize, kept: &'a [String]) -> TrimRules<'a> {
    TrimRules {
        keep_recent: 0,
        min_read_chars,
        workspace: "/ws",
        kept,
    }
}

/// goal, then one old call `c1` of `name` with `args` and a `chars`-char result.
fn one_call(name: &str, args: &str, chars: usize) -> Vec<Message> {
    vec![
        Message::System { text: "sys".into() },
        Message::User {
            text: "goal".into(),
        },
        assistant(vec![call("c1", name, args)]),
        result("c1", &"x".repeat(chars)),
    ]
}

fn reads(path: &str) -> HashMap<String, String> {
    HashMap::from([("c1".to_string(), path.to_string())])
}

fn stub_of(h: &[Message]) -> String {
    contents(h).remove(0)
}

fn floor_history(read: &str) -> Vec<Message> {
    vec![
        Message::System { text: "sys".into() },
        Message::User {
            text: "goal".into(),
        },
        assistant(vec![call("r", read, "{\"path\":\"/ws/a.rs\"}")]),
        result("r", &"x".repeat(1999)),
        assistant(vec![call("o", "big_tool", "{}")]),
        result("o", &"y".repeat(1999)),
    ]
}

#[test]
fn trim_never_masks_a_read_under_the_floor() {
    let mut h = floor_history("read_file");
    let report = trim(&mut h, 2, &rules(2000, &[]), 0, &size, &HashMap::new());
    let c = contents(&h);
    assert_eq!(c[0], "x".repeat(1999));
    assert!(c[1].starts_with(STUB_PREFIX));
    assert_eq!(report.floor_spared, 1);
    assert_eq!(report.masked_results, 1);
}

#[test]
fn read_symbol_counts_as_a_read_for_the_floor() {
    let mut h = floor_history("read_symbol");
    let report = trim(&mut h, 2, &rules(2000, &[]), 0, &size, &HashMap::new());
    assert_eq!(contents(&h)[0], "x".repeat(1999));
    assert_eq!(report.floor_spared, 1);
}

#[test]
fn read_stub_names_the_relative_path_and_range() {
    let mut h = one_call(
        "read_file",
        "{\"path\":\"/ws/src/a.rs\",\"offset\":200,\"limit\":200}",
        3000,
    );
    trim(&mut h, 2, &rules(2000, &[]), 0, &size, &reads("src/a.rs"));
    assert_eq!(
        stub_of(&h),
        "[dropped to save context: read_file(src/a.rs, lines 200-399) returned 3000 chars; call it again if you need it]"
    );
}

#[test]
fn read_stub_ranges() {
    for (args, shown) in [
        ("{\"path\":\"/ws/src/a.rs\"}", "src/a.rs"),
        (
            "{\"path\":\"/ws/src/a.rs\",\"offset\":50}",
            "src/a.rs, from line 50",
        ),
        (
            "{\"path\":\"/ws/src/a.rs\",\"limit\":80}",
            "src/a.rs, lines 1-80",
        ),
    ] {
        let mut h = one_call("read_file", args, 3000);
        trim(&mut h, 2, &rules(2000, &[]), 0, &size, &reads("src/a.rs"));
        assert!(
            stub_of(&h).starts_with(&format!(
                "[dropped to save context: read_file({shown}) returned"
            )),
            "{}",
            stub_of(&h)
        );
    }
}

#[test]
fn read_stub_offset_zero_starts_at_line_one_and_huge_ranges_do_not_panic() {
    let mut h = one_call(
        "read_file",
        "{\"path\":\"/ws/src/a.rs\",\"offset\":0,\"limit\":5}",
        3000,
    );
    trim(&mut h, 2, &rules(2000, &[]), 0, &size, &reads("src/a.rs"));
    assert!(
        stub_of(&h)
            .starts_with("[dropped to save context: read_file(src/a.rs, lines 1-5) returned"),
        "{}",
        stub_of(&h)
    );
    let mut h = one_call(
        "read_file",
        "{\"path\":\"/ws/src/a.rs\",\"offset\":18446744073709551615,\"limit\":18446744073709551615}",
        3000,
    );
    trim(&mut h, 2, &rules(2000, &[]), 0, &size, &reads("src/a.rs"));
    assert!(stub_of(&h).starts_with(STUB_PREFIX), "{}", stub_of(&h));
}

#[test]
fn trim_masks_a_short_read_of_a_kept_file() {
    let kept = ["a.rs".to_string()];
    let mut h = floor_history("read_file");
    let paths = HashMap::from([("r".to_string(), "a.rs".to_string())]);
    let report = trim(&mut h, 2, &rules(2000, &kept), 0, &size, &paths);
    let c = contents(&h);
    // The kept file's short read goes (the note holds its text); the other tool result is a
    // non-read, also masked; the floor spares nothing here.
    assert!(c[0].starts_with(STUB_PREFIX), "{}", c[0]);
    assert_eq!(report.floor_spared, 0);
}

#[test]
fn stub_of_a_kept_file_points_at_the_note() {
    let kept = ["src/a.rs".to_string()];
    let mut h = one_call("read_file", "{\"path\":\"/ws/src/a.rs\"}", 3000);
    trim(&mut h, 2, &rules(2000, &kept), 0, &size, &reads("src/a.rs"));
    assert!(
        stub_of(&h)
            .ends_with("returned 3000 chars; its current text is in the latest context note]"),
        "{}",
        stub_of(&h)
    );
}

#[test]
fn stub_strips_the_workspace_from_other_arguments() {
    let mut h = one_call(
        "shell",
        "{\"command\":\"cd /ws/engine && cargo test\"}",
        3000,
    );
    trim(&mut h, 2, &rules(2000, &[]), 0, &size, &HashMap::new());
    assert!(
        stub_of(&h).contains("shell({\"command\":\"cd engine && cargo test\"})"),
        "{}",
        stub_of(&h)
    );
}

#[test]
fn read_stub_outside_the_workspace_shows_the_path_as_written() {
    let mut h = one_call("read_file", "{\"path\":\"/elsewhere/b.rs\"}", 3000);
    trim(
        &mut h,
        2,
        &rules(2000, &[]),
        0,
        &size,
        &reads("/elsewhere/b.rs"),
    );
    assert!(
        stub_of(&h).contains("read_file(/elsewhere/b.rs)"),
        "{}",
        stub_of(&h)
    );
}

// ---- pure: estimator, facts, note placement ----------------------------------------------

#[test]
fn estimate_calibrates_from_reported_usage() {
    let mut e = Estimator::new();
    // Before any report: 0.34 tokens per char.
    assert_eq!(e.estimate(1000), 340);
    e.calibrate(1000, 500);
    assert_eq!(e.estimate(1000), 500);
    // Growth since the report is priced at the reported ratio.
    assert_eq!(e.estimate(1400), 700);
    // A smaller request (after a trim) is priced whole at the ratio.
    assert_eq!(e.estimate(600), 300);
    // A report of 0 tokens (no usage sent) changes nothing.
    e.calibrate(2000, 0);
    assert_eq!(e.estimate(1400), 700);
    // A later report replaces the ratio and the anchor.
    e.calibrate(2000, 2000);
    assert_eq!(e.estimate(2100), 2100);
}

fn out(content: &str, meta: Value) -> ToolOutput {
    ToolOutput::ok(content).with_meta(meta)
}

#[test]
fn note_lists_changed_files_last_test_and_sources() {
    let mut f = Facts::new();
    assert_eq!(
        f.note(0),
        "[context note] To stay under the context window, the harness replaced 0 earlier tool \
         results with stubs (the calls are still listed). Files changed: none. Last test run: \
         none. Sources seen: none."
    );

    f.observe(
        "write_file",
        &json!({"path": "a.py"}),
        &out("created", json!({"changed": true})),
    );
    f.observe(
        "edit_file",
        &json!({"path": "b.py"}),
        &out("edited", json!({"changed": true})),
    );
    f.observe(
        "edit_file",
        &json!({"path": "a.py"}),
        &out("edited", json!({"changed": true})),
    );
    // Not changes: a no-op write, a failed edit, and a read.
    f.observe(
        "write_file",
        &json!({"path": "noop.py"}),
        &out("unchanged", json!({"changed": false})),
    );
    f.observe(
        "edit_file",
        &json!({"path": "bad.py"}),
        &ToolOutput::err("no match"),
    );
    f.observe(
        "read_file",
        &json!({"path": "r.py"}),
        &out("text", Value::Null),
    );

    f.observe(
        "run_tests",
        &json!({"path": "."}),
        &out(
            "FAILED: 2 of 9 tests (pytest)\n- test_a",
            json!({"passed": false}),
        ),
    );
    f.observe(
        "run_tests",
        &json!({"path": "."}),
        &out("PASSED: 9 tests (pytest)", json!({"passed": true})),
    );

    f.observe(
        "web_search",
        &json!({"query": "q"}),
        &out(
            "1. First — result — https://example.org/a\n   snippet one\n2. Second — https://www.example.org/b/\n   snippet two",
            Value::Null,
        ),
    );
    f.observe(
        "web_fetch",
        &json!({"url": "https://example.org/a"}),
        &out("page", Value::Null),
    );
    f.observe(
        "web_fetch",
        &json!({"url": "https://other.net/x"}),
        &out("page", Value::Null),
    );
    f.observe(
        "web_fetch",
        &json!({"url": "https://broken.net/"}),
        &ToolOutput::err("404"),
    );

    assert_eq!(
        f.note(5),
        "[context note] To stay under the context window, the harness replaced 5 earlier tool \
         results with stubs (the calls are still listed). Files changed: a.py, b.py. Last test \
         run: passed (PASSED: 9 tests (pytest)). Sources seen: https://example.org/a — First — \
         result, https://www.example.org/b/ — Second, https://other.net/x."
    );

    // A later failing run replaces the passing one.
    f.observe(
        "run_tests",
        &json!({"path": "."}),
        &out("FAILED: 1 of 9 tests (pytest)", json!({"passed": false})),
    );
    assert!(
        f.note(1)
            .contains("Last test run: failed (FAILED: 1 of 9 tests (pytest)).")
    );
}

#[test]
fn summary_note_points_to_the_goal_message() {
    let mut f = Facts::new();
    assert_eq!(
        f.summary_note(),
        "[context note] To stay under the context window, the harness replaced earlier turns \
         with a summary (in the goal message above). Files changed: none. Last test run: none. \
         Sources seen: none."
    );
    f.observe(
        "write_file",
        &json!({"path": "a.py"}),
        &out("created", json!({"changed": true})),
    );
    f.observe(
        "run_tests",
        &json!({"path": "."}),
        &out("PASSED: 9 tests (pytest)", json!({"passed": true})),
    );
    f.observe(
        "web_fetch",
        &json!({"url": "https://other.net/x"}),
        &out("page", Value::Null),
    );
    assert_eq!(
        f.summary_note(),
        "[context note] To stay under the context window, the harness replaced earlier turns \
         with a summary (in the goal message above). Files changed: a.py. Last test run: passed \
         (PASSED: 9 tests (pytest)). Sources seen: https://other.net/x."
    );
}

fn user(h: &[Message], i: usize) -> &str {
    match &h[i] {
        Message::User { text } => text,
        m => panic!("not a user message: {m:?}"),
    }
}

#[test]
fn place_note_appends_to_a_trailing_user_message_else_adds_one() {
    let note = format!("{NOTE_PREFIX} one");
    let mut h = vec![
        Message::User {
            text: "goal".into(),
        },
        result("c0", "r"),
    ];
    place_note(&mut h, &note);
    assert_eq!(h.len(), 3);
    assert_eq!(user(&h, 2), note);

    let mut h = vec![
        Message::User {
            text: "goal".into(),
        },
        Message::User {
            text: "Reply with a tool call.".into(),
        },
    ];
    place_note(&mut h, &note);
    assert_eq!(h.len(), 2);
    assert_eq!(user(&h, 1), format!("Reply with a tool call.\n\n{note}"));

    // A later note replaces an earlier one, wherever it sits.
    let second = format!("{NOTE_PREFIX} two");
    h.push(result("c1", "r"));
    place_note(&mut h, &second);
    assert_eq!(
        user(&h, 1),
        format!("Reply with a tool call.\n\n{SUPERSEDED}")
    );
    assert_eq!(user(&h, 3), second);
    // When the last message is the old note's own, the new one joins it.
    place_note(&mut h, &format!("{NOTE_PREFIX} three"));
    assert_eq!(user(&h, 3), format!("{SUPERSEDED}\n\n{NOTE_PREFIX} three"));
    assert_eq!(user(&h, 0), "goal");
}

// ---- agent -------------------------------------------------------------------------------

/// Returns 2000 chars, or `chars` when the arguments give it.
struct BigTool;

#[async_trait::async_trait]
impl Tool for BigTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "big_tool".into(),
            description: "big".into(),
            parameters: json!({"type": "object", "properties": {}}),
        }
    }
    async fn call(&self, args: Value, _ctx: &ToolCtx) -> ToolOutput {
        let n = args.get("chars").and_then(Value::as_u64).unwrap_or(2000);
        ToolOutput::ok("x".repeat(n as usize))
    }
}

fn cfg() -> HarnessConfig {
    let mut c = HarnessConfig {
        max_iterations: 60,
        deadline_s: 60,
        tool_result_chars: 16000,
        tool_output_max_chars: 1_000_000,
        shell_timeout_s: 5,
        searxng_url: "http://127.0.0.1:1".into(),
        search_interval_ms: 1000,
        search_retry_ms: 5000,
        tools: vec![],
        system_prompt: "unused".into(),
        default_model: "fake".into(),
        guards: Default::default(),
        context: Default::default(),
        prompt_rules: vec![],
        permission_mode: None,
    };
    c.context.keep_recent = 1;
    c
}

struct Env {
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Env {
        Env {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn ws(&self) -> &std::path::Path {
        self.dir.path()
    }
    fn db(&self) -> std::path::PathBuf {
        self.dir.path().join("events.db")
    }
    /// A 12,000-token window with 2,000 kept for the reply: 10,000 of prompt room, so the
    /// defaults trigger at 7,000 tokens and aim for 4,500.
    fn agent(&self, model: FakeModel, c: HarnessConfig) -> Agent {
        let names: Vec<String> = ["list_dir", "write_file", "read_file", "edit_file"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        Agent::new(
            Box::new(model),
            Registry::standard(&names).with_tool(Box::new(BigTool)),
            Store::open(&self.db()).unwrap(),
            c,
            "You work in {workspace}.".into(),
            "fake-model".into(),
        )
    }
    fn timeline(&self, r: &RunResult) -> Vec<EventRow> {
        Store::open(&self.db())
            .unwrap()
            .timeline(&r.session)
            .unwrap()
            .events
    }
}

/// `n` big_tool calls with distinct arguments and ids, then finish. Token usage is the true
/// request size at 2 chars per token.
fn big_run(n: usize) -> FakeModel {
    let mut script: Vec<_> = (0..n).map(big).collect();
    script.push(finish("done"));
    FakeModel::new(script).with_chars_per_token(2)
}

/// One big_tool call (2,000 chars back) with id `t<i>`.
fn big(i: usize) -> ChatResponse {
    with_call_id(
        calls(&[("big_tool", &format!("{{\"n\":{i}}}"))]),
        &format!("t{i}"),
    )
}

fn compactions(tl: &[EventRow]) -> Vec<&EventRow> {
    tl.iter()
        .filter(|e| e.kind == EventKind::Compaction)
        .collect()
}

#[tokio::test]
async fn compaction_waits_until_the_estimate_grows_again() {
    let env = Env::new();
    let model = big_run(13);
    // Five kept results hold about 6,500 tokens, so a pass cannot reach the 4,500 target and
    // the prompt stays close to the 7,000 trigger: only the growth rule spaces the passes.
    let mut c = cfg();
    c.context.keep_recent = 5;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let tl = env.timeline(&r);
    let passes = compactions(&tl);
    assert!(passes.len() >= 2, "{} passes", passes.len());
    assert_eq!(r.stats.compactions as usize, passes.len());
    let first = &passes[0].payload;
    assert_eq!(first["stage"], "trim");
    assert_eq!(first["limit"], 10_000);
    assert!(first["estimate_before"].as_u64().unwrap() > 7000);
    assert!(first["masked_results"].as_u64().unwrap() >= 1);

    // Each later pass starts only above the trigger and a full gap (2,500) past where the
    // last one ended, so never on the very next turn.
    for pair in passes.windows(2) {
        let end = pair[0].payload["estimate_after"].as_u64().unwrap();
        let next = pair[1].payload["estimate_before"].as_u64().unwrap();
        assert!(next > 7000 && next >= end + 2500, "{end} -> {next}");
        let between = tl
            .iter()
            .filter(|e| {
                e.kind == EventKind::ModelRequest && e.seq > pair[0].seq && e.seq < pair[1].seq
            })
            .count();
        assert!(between >= 2, "{between} requests between passes");
    }
    // No request ever goes out above the room.
    for req in model.requests() {
        assert!(request_chars(&req.messages, &req.tools) / 2 <= 10_000);
    }
}

#[tokio::test]
async fn a_prompt_over_the_room_gets_a_pass_even_inside_the_gap() {
    let env = Env::new();
    let model = big_run(20);
    let mut c = cfg();
    c.context.keep_recent = 5;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    // Some pass started within a gap of the previous one's end, because the prompt no longer fit.
    let tl = env.timeline(&r);
    let passes = compactions(&tl);
    assert!(passes.windows(2).any(|p| {
        let end = p[0].payload["estimate_after"].as_u64().unwrap();
        let next = p[1].payload["estimate_before"].as_u64().unwrap();
        next > 10_000 && next < end + 2500
    }));
}

#[tokio::test]
async fn a_pass_aims_for_the_target() {
    let env = Env::new();
    let model = big_run(12);
    let agent = env
        .agent(model, cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    let tl = env.timeline(&r);
    let first = &compactions(&tl)[0].payload;
    assert!(first["estimate_before"].as_u64().unwrap() > 7000);
    // The target is 4,500; the note adds a little on top.
    assert!(
        first["estimate_after"].as_u64().unwrap() <= 4500 + 300,
        "{first}"
    );
}

#[tokio::test]
async fn a_prompt_over_the_room_after_compaction_blocks_the_run() {
    let env = Env::new();
    let model = big_run(3);
    // 300 tokens of room is less than the system prompt and tool specs alone.
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(2_300, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert!(
        r.answer.contains("context window full: about")
            && r.answer.contains("of 300 after compaction"),
        "{}",
        r.answer
    );
    assert!(model.requests().is_empty());
}

#[tokio::test]
async fn earlier_note_is_superseded() {
    let env = Env::new();
    let model = big_run(16);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert!(r.stats.compactions >= 2);
    let reqs = model.requests();
    let last = reqs.last().unwrap();
    let users: Vec<&str> = last
        .messages
        .iter()
        .filter_map(|m| match m {
            Message::User { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let live = users.iter().filter(|t| t.contains(NOTE_PREFIX)).count();
    let old = users.iter().filter(|t| t.contains(SUPERSEDED)).count();
    assert_eq!(live, 1, "{users:?}");
    assert_eq!(old as u32, r.stats.compactions - 1, "{users:?}");
    // The live note counts the stubs in this very request.
    let stubs = last
        .messages
        .iter()
        .filter(|m| matches!(m, Message::ToolResult { content, .. } if content.starts_with(STUB_PREFIX)))
        .count();
    let note = users.iter().find(|t| t.contains(NOTE_PREFIX)).unwrap();
    assert!(
        note.contains(&format!("replaced {stubs} earlier tool results")),
        "{note}"
    );
    // Nothing was dropped from the history: every call is still listed and answered.
    let calls_made = last
        .messages
        .iter()
        .filter(|m| matches!(m, Message::Assistant { tool_calls, .. } if !tool_calls.is_empty()))
        .count();
    let answered = last
        .messages
        .iter()
        .filter(|m| matches!(m, Message::ToolResult { .. }))
        .count();
    assert_eq!(calls_made, answered);
}

#[tokio::test]
async fn context_disabled_sends_history_unchanged() {
    // Off in the config, with limits known...
    let mut off = cfg();
    off.context.enabled = false;
    // ...and on in the config, but the agent was never told the model's limits.
    for (c, limits) in [(off, true), (cfg(), false)] {
        let env = Env::new();
        let model = big_run(16);
        let mut agent = env.agent(model.clone(), c);
        if limits {
            agent = agent.with_context_limits(12_000, 2_000, 0);
        }
        let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
        assert_eq!(r.status, Status::Done, "{}", r.answer);
        assert_eq!(r.stats.compactions, 0);
        assert!(compactions(&env.timeline(&r)).is_empty());
        let reqs = model.requests();
        assert_eq!(reqs.len(), 17);
        for pair in reqs.windows(2) {
            assert_eq!(
                pair[1].messages[..pair[0].messages.len()],
                pair[0].messages[..],
                "history changed between requests"
            );
        }
        // The last request is far above the room that would have triggered a pass.
        let last = reqs.last().unwrap();
        assert!(request_chars(&last.messages, &last.tools) / 2 > 10_000);
    }
}

#[tokio::test]
async fn masked_read_is_forgotten_by_read_before_edit() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "line\n".repeat(1200)).unwrap();
    let mut script = vec![with_call_id(
        calls(&[("read_file", "{\"path\":\"a.txt\"}")]),
        "rd",
    )];
    for i in 0..5 {
        script.push(with_call_id(
            calls(&[("big_tool", &format!("{{\"n\":{i}}}"))]),
            &format!("t{i}"),
        ));
    }
    script.push(with_call_id(
        calls(&[(
            "edit_file",
            "{\"path\":\"a.txt\",\"old_string\":\"line\",\"new_string\":\"LINE\"}",
        )]),
        "ed",
    ));
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let reqs = model.requests();
    let last = reqs.last().unwrap();
    let find = |id: &str| {
        last.messages
            .iter()
            .find_map(|m| match m {
                Message::ToolResult {
                    call_id,
                    content,
                    is_error,
                } if call_id == id => Some((content.clone(), *is_error)),
                _ => None,
            })
            .unwrap()
    };
    let (read, _) = find("rd");
    assert!(read.starts_with(STUB_PREFIX), "{read}");
    assert!(read.contains("read_file(a.txt)"), "{read}");
    let (edit, is_error) = find("ed");
    assert!(is_error);
    assert_eq!(
        edit,
        "a.txt: your earlier read was dropped to save context; read it again before editing."
    );
    // The edit did not run.
    assert!(
        std::fs::read_to_string(env.ws().join("a.txt"))
            .unwrap()
            .starts_with("line\n")
    );
}

#[tokio::test]
async fn rereading_a_masked_result_is_not_a_loop() {
    // The S3 e1 pattern: trims mask a read, the model reads the file again as the stub says,
    // four times in all. Only reads still in view count toward the loop guard.
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "line\n".repeat(400)).unwrap();
    let mut script = Vec::new();
    for r in 0..4 {
        script.push(with_call_id(
            calls(&[("read_file", "{\"path\":\"a.txt\"}")]),
            &format!("rd{r}"),
        ));
        for i in 0..5 {
            script.push(with_call_id(
                calls(&[("big_tool", &format!("{{\"n\":{}}}", r * 5 + i))]),
                &format!("t{r}_{i}"),
            ));
        }
    }
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let loop_events: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard && e.payload["guard"] == "loop")
        .collect();
    assert!(loop_events.is_empty(), "{loop_events:?}");
    // Each earlier read was a stub by the time the model asked for the file again.
    let reqs = model.requests();
    for k in 1..4 {
        let prev = format!("rd{}", k - 1);
        let shown = reqs[k * 6]
            .messages
            .iter()
            .find_map(|m| match m {
                Message::ToolResult {
                    call_id, content, ..
                } if *call_id == prev => Some(content.clone()),
                _ => None,
            })
            .unwrap();
        assert!(shown.starts_with(STUB_PREFIX), "{prev}: {shown}");
    }
}

#[tokio::test]
async fn a_repeat_still_in_view_after_a_trim_still_stops() {
    // The tiny file's reads are shorter than a stub, so no trim masks them. A trim between the
    // second and third read must not reset their count: the fourth read stops the run.
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "same").unwrap();
    let read = |i: usize| {
        with_call_id(
            calls(&[("read_file", "{\"path\":\"a.txt\"}")]),
            &format!("rd{i}"),
        )
    };
    let mut script: Vec<_> = (0..6).map(big).collect();
    script.extend([read(0), read(1)]);
    script.extend((6..12).map(big));
    script.extend([read(2), read(3), read(4)]);
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Blocked);
    assert!(
        r.answer.contains("loop: read_file repeated 4 times"),
        "{}",
        r.answer
    );
    // A trim pass ran after rd1's result and before rd2 (requests 8 and 14).
    let reqs = model.requests();
    assert!(stubs(&reqs[14]) > stubs(&reqs[8]));
}

#[tokio::test]
async fn masked_first_read_does_not_forget_a_visible_reread() {
    let env = Env::new();
    std::fs::write(
        env.ws().join("a.txt"),
        (0..300).map(|i| format!("line{i}\n")).collect::<String>(),
    )
    .unwrap();
    let read = |id: &str| with_call_id(calls(&[("read_file", "{\"path\":\"a.txt\"}")]), id);
    let edit = |id: &str, from: &str, to: &str| {
        let args = json!({"path": "a.txt", "old_string": from, "new_string": to}).to_string();
        with_call_id(calls(&[("edit_file", &args)]), id)
    };
    let mut script = vec![read("r1"), edit("e1", "line1\n", "LINE1\n"), read("r2")];
    for i in 0..4 {
        script.push(with_call_id(
            calls(&[("big_tool", &format!("{{\"n\":{i}}}"))]),
            &format!("t{i}"),
        ));
    }
    script.push(edit("e2", "line2\n", "LINE2\n"));
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let mut c = cfg();
    c.context.keep_recent = 5;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.compactions >= 1);
    let reqs = model.requests();
    let last = reqs.last().unwrap();
    let get = |id: &str| {
        last.messages
            .iter()
            .find_map(|m| match m {
                Message::ToolResult {
                    call_id,
                    content,
                    is_error,
                } if call_id == id => Some((content.clone(), *is_error)),
                _ => None,
            })
            .unwrap()
    };
    assert!(get("r1").0.starts_with(STUB_PREFIX), "first read masked");
    assert!(
        !get("r2").0.starts_with(STUB_PREFIX),
        "re-read still visible"
    );
    let (e2, is_error) = get("e2");
    assert!(!is_error, "{e2}");
}

// ---- stage 2: the summary backstop ---------------------------------------------------------

const SUMMARY_PROMPT: &str = "Summarize the work so far in the fixed sections.";
const SUMMARY_TEXT: &str = "## Goal\ngoal\n## Done so far\ncalled big_tool many times";

/// One turn in which the model writes 1,000 chars of text and calls big_tool for 2 chars.
/// Nothing in it can be trimmed: the result is shorter than its stub would be.
fn chatty(i: usize) -> ChatResponse {
    let args = format!("{{\"n\":{i},\"chars\":2}}");
    with_text(
        with_call_id(calls(&[("big_tool", &args)]), &format!("t{i}")),
        &"y".repeat(1000),
    )
}

/// `n` chatty turns, then finish. Summary requests get `SUMMARY_TEXT`.
fn chatty_run(n: usize) -> FakeModel {
    let mut script: Vec<_> = (0..n).map(chatty).collect();
    script.push(finish("done"));
    FakeModel::new(script)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT))
}

/// `n` turns of 1,000 chars of text (never trimmed), a `big(i)`-char result (trimmed) and a
/// 2-char one (too short to trim), then finish. An empty reply after the first turn leaves a
/// nudge in history. Summary requests get `SUMMARY_TEXT`.
fn mixed_run(n: usize, big: fn(usize) -> usize) -> FakeModel {
    let turn = |i: usize| {
        let mut r = calls(&[
            ("big_tool", &format!("{{\"n\":{i},\"chars\":{}}}", big(i))),
            ("big_tool", &format!("{{\"n\":{i},\"chars\":2}}")),
        ]);
        r.tool_calls[0].id = format!("t{i}a");
        r.tool_calls[1].id = format!("t{i}b");
        with_text(r, &"y".repeat(1000))
    };
    let mut script = vec![turn(0), text("")];
    script.extend((1..n).map(turn));
    script.push(finish("done"));
    FakeModel::new(script)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT))
}

/// The note after a summary, for a run that changed no file, ran no test and saw no source.
const SUMMARY_NOTE: &str = "[context note] To stay under the context window, the harness \
     replaced earlier turns with a summary (in the goal message above). Files changed: none. \
     Last test run: none. Sources seen: none.";

fn stubs(req: &ChatRequest) -> usize {
    req.messages
        .iter()
        .filter(|m| matches!(m, Message::ToolResult { content, .. } if content.starts_with(STUB_PREFIX)))
        .count()
}

/// Positions in `reqs` of the summary requests: the only ones that set `max_tokens`.
fn summary_at(reqs: &[ChatRequest]) -> Vec<usize> {
    (0..reqs.len())
        .filter(|&i| reqs[i].max_tokens.is_some())
        .collect()
}

fn stage<'a>(tl: &'a [EventRow], name: &str) -> Vec<&'a EventRow> {
    compactions(tl)
        .into_iter()
        .filter(|e| e.payload["stage"] == name)
        .collect()
}

fn summarizing(env: &Env, model: FakeModel, c: HarnessConfig) -> Agent {
    env.agent(model, c)
        .with_context_limits(12_000, 2_000, 0)
        .with_summary_prompt(SUMMARY_PROMPT.into())
}

/// The goal message's text once a summary has replaced the earlier turns.
fn summarized_goal() -> String {
    format!("goal\n\n{SUMMARY_LABEL}\n{SUMMARY_TEXT}")
}

#[tokio::test]
async fn repeating_a_call_a_summary_replaced_is_not_a_loop() {
    // Turns 0, 1, 14 and 15 make the same call. A summary replaces turns 0 and 1 before turn 14,
    // so only two copies are ever in view.
    let env = Env::new();
    let same = |i: usize| {
        with_text(
            with_call_id(
                calls(&[("big_tool", "{\"n\":99,\"chars\":2}")]),
                &format!("t{i}"),
            ),
            &"y".repeat(1000),
        )
    };
    let mut script: Vec<_> = (0..16)
        .map(|i| {
            if (2..14).contains(&i) {
                chatty(i)
            } else {
                same(i)
            }
        })
        .collect();
    script.push(finish("done"));
    let model = FakeModel::new(script)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.summaries >= 1);
    let loop_events: Vec<_> = env
        .timeline(&r)
        .into_iter()
        .filter(|e| e.kind == EventKind::Guard && e.payload["guard"] == "loop")
        .collect();
    assert!(loop_events.is_empty(), "{loop_events:?}");
    let turns: Vec<ChatRequest> = model
        .requests()
        .into_iter()
        .filter(|q| q.max_tokens.is_none())
        .collect();
    for id in ["t0", "t1"] {
        assert!(
            !turns[14]
                .messages
                .iter()
                .any(|m| matches!(m, Message::ToolResult { call_id, .. } if call_id == id)),
            "{id} still in view at turn 14"
        );
    }
}

#[tokio::test]
async fn summary_runs_only_when_trimming_is_not_enough() {
    // Trimming alone gets under the trigger: no summary call.
    let env = Env::new();
    let model = big_run(12).with_summary(text(SUMMARY_TEXT));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.compactions >= 1);
    assert_eq!(r.stats.summaries, 0);
    assert!(summary_at(&model.requests()).is_empty());
    assert!(stage(&env.timeline(&r), "summary").is_empty());

    // Nothing can be trimmed, and the twelve kept turns alone stay above the 7,000 trigger: a
    // summary runs, and the next one waits for the growth a trim pass would wait for.
    let env = Env::new();
    let model = chatty_run(24);
    let mut c = cfg();
    c.context.keep_recent = 12;
    let r = summarizing(&env, model.clone(), c)
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert_eq!(r.stats.compactions, 0, "nothing was trimmed");
    let tl = env.timeline(&r);
    let sums = stage(&tl, "summary");
    assert!(sums.len() >= 2, "{} summaries", sums.len());
    assert_eq!(r.stats.summaries as usize, sums.len());
    for s in &sums {
        let before = s.payload["estimate_before"].as_u64().unwrap();
        let after = s.payload["estimate_after"].as_u64().unwrap();
        assert!(before > 7000 && after < before, "{}", s.payload);
        assert_eq!(s.payload["limit"], 10_000);
    }
    for pair in sums.windows(2) {
        let end = pair[0].payload["estimate_after"].as_u64().unwrap();
        let next = pair[1].payload["estimate_before"].as_u64().unwrap();
        assert!(next >= end + 2500 || next > 10_000, "{end} -> {next}");
        let loop_requests = tl
            .iter()
            .filter(|e| {
                e.kind == EventKind::ModelRequest
                    && e.payload.get("purpose").is_none()
                    && e.seq > pair[0].seq
                    && e.seq < pair[1].seq
            })
            .count();
        assert!(
            loop_requests >= 2,
            "{loop_requests} turns between summaries"
        );
    }
    // A summary is a model call like any other.
    assert_eq!(r.stats.model_calls as usize, model.requests().len());
}

#[tokio::test]
async fn summary_request_reuses_the_history_prefix() {
    let env = Env::new();
    let model = chatty_run(24);
    let mut c = cfg();
    c.context.keep_recent = 12;
    c.context.summary_max_tokens = 1500;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 77)
        .with_summary_prompt(SUMMARY_PROMPT.into());
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let reqs = model.requests();
    let at = summary_at(&reqs);
    assert!(at.len() >= 2, "{} summaries", at.len());
    for &i in &at {
        let (prev, sum) = (&reqs[i - 1], &reqs[i]);
        // The loop request before it keeps the model's own settings.
        assert_eq!((prev.max_tokens, prev.thinking_budget), (None, None));
        assert_eq!(
            (sum.max_tokens, sum.thinking_budget),
            (Some(1500), Some(77))
        );
        let n = prev.messages.len();
        assert!(sum.messages.len() > n);
        assert_eq!(
            sum.messages[..n],
            prev.messages[..],
            "the summary request starts with the last request"
        );
        assert_eq!(sum.tools, prev.tools);
        match sum.messages.last() {
            Some(Message::User { text }) => assert!(text.ends_with(SUMMARY_PROMPT), "{text}"),
            other => panic!("expected the instruction last, got {other:?}"),
        }
    }
    // Logged as model calls, marked as summaries.
    let tl = env.timeline(&r);
    let marked = |kind: EventKind| {
        tl.iter()
            .filter(|e| e.kind == kind && e.payload["purpose"] == "summary")
            .collect::<Vec<_>>()
    };
    let requests = marked(EventKind::ModelRequest);
    assert_eq!(requests.len(), at.len());
    assert_eq!(requests[0].payload["max_tokens"], 1500);
    assert_eq!(requests[0].payload["thinking_budget"], 77);
    assert_eq!(marked(EventKind::ModelResponse).len(), at.len());

    // A trim in the same pass does not change what the summary is asked about: while the
    // untrimmed history fits the room, the request still extends the last one, and no result the
    // server saw in full reaches the summary as a stub.
    let env = Env::new();
    let model = mixed_run(16, |_| 2000);
    let mut c = cfg();
    c.context.keep_recent = 3;
    let r = summarizing(&env, model.clone(), c)
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let reqs = model.requests();
    let tl = env.timeline(&r);
    let sums = stage(&tl, "summary");
    let at = summary_at(&reqs);
    assert_eq!(at.len(), sums.len());
    let mut after_trim = 0;
    for (&i, ev) in at.iter().zip(&sums) {
        if ev.payload["untrimmed"] != true {
            continue;
        }
        let (prev, sum) = (&reqs[i - 1], &reqs[i]);
        let n = prev.messages.len();
        assert_eq!(sum.messages[..n], prev.messages[..]);
        assert_eq!(stubs(sum), stubs(prev));
        // Was this pass's trim logged just before it, with no request in between?
        let trimmed_first = tl.iter().rev().find(|e| {
            e.seq < ev.seq
                && (e.kind == EventKind::Compaction || e.kind == EventKind::ModelRequest)
                && e.payload.get("purpose").is_none()
        });
        if trimmed_first.is_some_and(|e| e.payload["stage"] == "trim") {
            after_trim += 1;
        }
    }
    assert!(
        after_trim >= 1,
        "no summary right after a trim used the untrimmed history"
    );
}

/// Every tool call is answered right after its assistant message, in order; no two user
/// messages sit next to each other; the system prompt and the goal stay first.
fn assert_valid(messages: &[Message]) {
    assert!(matches!(&messages[0], Message::System { .. }));
    assert!(matches!(&messages[1], Message::User { text } if text.starts_with("goal")));
    let mut pending: std::collections::VecDeque<&str> = Default::default();
    for (i, m) in messages.iter().enumerate() {
        match m {
            Message::Assistant { tool_calls, .. } => {
                assert!(pending.is_empty(), "unanswered calls before message {i}");
                pending = tool_calls.iter().map(|t| t.id.as_str()).collect();
            }
            Message::ToolResult { call_id, .. } => {
                assert_eq!(pending.pop_front(), Some(call_id.as_str()), "message {i}");
            }
            Message::User { .. } => {
                assert!(pending.is_empty(), "user message {i} splits a turn");
                assert!(
                    !matches!(messages[i - 1], Message::User { .. }),
                    "two user messages in a row at {i}"
                );
            }
            Message::System { .. } => assert_eq!(i, 0),
        }
    }
    assert!(pending.is_empty());
}

fn assistants(messages: &[Message]) -> Vec<&Message> {
    messages
        .iter()
        .filter(|m| matches!(m, Message::Assistant { .. }))
        .collect()
}

#[tokio::test]
async fn history_after_summary_keeps_goal_and_recent_turns_valid() {
    let env = Env::new();
    // Every fifth turn returns 10,000 chars: the passes after it start above the room, and
    // trimming alone cannot get under the trigger.
    let model = mixed_run(16, |i| if i % 5 == 4 { 10_000 } else { 2000 });
    let mut c = cfg();
    c.context.keep_recent = 3;
    let r = summarizing(&env, model.clone(), c)
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.summaries >= 2, "{} summaries", r.stats.summaries);
    let reqs = model.requests();
    for req in &reqs {
        assert_valid(&req.messages);
    }
    let tl = env.timeline(&r);
    let sums = stage(&tl, "summary");
    let mut bases = Vec::new();
    for (i, ev) in summary_at(&reqs).into_iter().zip(&sums) {
        let (prev, sum, next) = (&reqs[i - 1], &reqs[i], &reqs[i + 1]);
        let untrimmed = ev.payload["untrimmed"] == true;
        bases.push(untrimmed);
        // The history the summary was asked about: the request without its instruction. While
        // it fits the room, that is the last request plus its turn; else the trimmed history,
        // whose note the instruction joins, after "Before that: ".
        let mut history = sum.messages.clone();
        let Some(Message::User { text }) = history.last_mut() else {
            panic!("no instruction")
        };
        if text == SUMMARY_PROMPT {
            history.pop();
        } else {
            assert!(!untrimmed && text.contains(NOTE_PREFIX), "{text}");
            *text = text
                .strip_suffix(&format!("\n\nBefore that: {SUMMARY_PROMPT}"))
                .unwrap()
                .into();
        }
        assert_eq!(untrimmed, history.starts_with(&prev.messages));
        // The goal is first and verbatim, with only the latest summary after it.
        assert_eq!(next.messages[0], history[0]);
        assert_eq!(
            next.messages[1],
            Message::User {
                text: summarized_goal()
            }
        );
        // Then the last three turns, untouched, and a fresh note.
        assert!(matches!(next.messages[2], Message::Assistant { .. }));
        let kept = assistants(&history);
        assert_eq!(assistants(&next.messages), kept[kept.len() - 3..]);
        match next.messages.last() {
            Some(Message::User { text }) => assert!(text.ends_with(SUMMARY_NOTE), "{text}"),
            other => panic!("expected a note last, got {other:?}"),
        }
    }
    // Both sources occur: the untrimmed history, and the trimmed one once the untrimmed no
    // longer fits the room.
    assert!(bases.contains(&true) && bases.contains(&false), "{bases:?}");
}

#[tokio::test]
async fn summary_quoting_a_note_is_not_cut_by_the_next_note() {
    let env = Env::new();
    let quoted = format!(
        "## Done so far\nworked\n\n{NOTE_PREFIX} the harness said so\n\n## Next step\nmore"
    );
    let model = chatty_run(24).with_summary(text(&quoted));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.summaries >= 2, "{} summaries", r.stats.summaries);
    let reqs = model.requests();
    let first = summary_at(&reqs)[0];
    let goal = format!(
        "goal\n\n{SUMMARY_LABEL}\n{}",
        quoted.replace(NOTE_PREFIX, "[context-note]")
    );
    // Every later loop request keeps the whole summary, past each new note.
    for req in reqs[first + 1..].iter().filter(|q| q.max_tokens.is_none()) {
        assert_eq!(req.messages[1], Message::User { text: goal.clone() });
    }
}

#[tokio::test]
async fn summary_forgets_the_reads_it_removes() {
    let env = Env::new();
    std::fs::write(env.ws().join("a.txt"), "hi\n").unwrap();
    let mut script = vec![with_call_id(
        calls(&[("read_file", "{\"path\":\"a.txt\"}")]),
        "rd",
    )];
    script.extend((0..14).map(chatty));
    script.push(with_call_id(
        calls(&[(
            "edit_file",
            "{\"path\":\"a.txt\",\"old_string\":\"hi\",\"new_string\":\"HI\"}",
        )]),
        "ed",
    ));
    script.push(finish("done"));
    let model = FakeModel::new(script)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.summaries >= 1);
    // The read was too short to trim, so only the summary took it out of view.
    assert_eq!(r.stats.compactions, 0);
    let last = model.requests().pop().unwrap();
    let edit = last
        .messages
        .iter()
        .find_map(|m| match m {
            Message::ToolResult {
                call_id,
                content,
                is_error,
            } if call_id == "ed" => Some((content.clone(), *is_error)),
            _ => None,
        })
        .unwrap();
    assert!(
        edit.1
            && edit.0
                == "a.txt: your earlier read was dropped to save context; read it again before \
                    editing.",
        "{edit:?}"
    );
    assert_eq!(
        std::fs::read_to_string(env.ws().join("a.txt")).unwrap(),
        "hi\n"
    );
}

fn carries_a_summary(req: &ChatRequest) -> bool {
    req.messages
        .iter()
        .any(|m| matches!(m, Message::User { text } if text.contains(SUMMARY_LABEL)))
}

/// Asserts every stage 2 event is a pass that applied nothing, and that a later attempt waited
/// for the prompt to grow, as after an applied pass.
fn assert_unapplied_summaries(tl: &[EventRow]) {
    let sums = stage(tl, "summary");
    assert!(!sums.is_empty(), "stage 2 ran");
    for s in &sums {
        assert_eq!(s.payload["applied"], false, "{}", s.payload);
        assert_eq!(
            s.payload["estimate_after"], s.payload["estimate_before"],
            "{}",
            s.payload
        );
    }
    for pair in sums.windows(2) {
        let loop_requests = tl
            .iter()
            .filter(|e| {
                e.kind == EventKind::ModelRequest
                    && e.payload.get("purpose").is_none()
                    && e.seq > pair[0].seq
                    && e.seq < pair[1].seq
            })
            .count();
        assert!(loop_requests >= 2, "{loop_requests} turns between attempts");
    }
}

#[tokio::test]
async fn summary_reply_without_text_skips_stage_2_and_the_run_goes_on() {
    let env = Env::new();
    // The reply has a tool call but no text: the call is ignored, and there is no summary.
    let model = chatty_run(14).with_summary(calls(&[("big_tool", "{}")]));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert_eq!(r.stats.summaries, 0);
    let reqs = model.requests();
    let at = summary_at(&reqs);
    assert!(!at.is_empty() && at[0] + 2 < reqs.len(), "the run went on");
    assert!(
        !reqs.iter().any(carries_a_summary),
        "no summary was applied"
    );
    assert_unapplied_summaries(&env.timeline(&r));
}

#[tokio::test]
async fn summary_not_shorter_than_what_it_replaces_is_not_applied() {
    let env = Env::new();
    let model = chatty_run(14).with_summary(text(&"z".repeat(40_000)));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert_eq!(r.stats.summaries, 0);
    let reqs = model.requests();
    assert!(!summary_at(&reqs).is_empty());
    assert!(
        !reqs.iter().any(carries_a_summary),
        "no summary was applied"
    );
    let tl = env.timeline(&r);
    assert_unapplied_summaries(&tl);
    let first = stage(&tl, "summary")[0];
    assert_eq!(first.payload["summary_chars"], 40_000);
}

#[test]
fn summary_instruction_after_a_user_message_starts_with_before_that() {
    let nudge = Message::User {
        text: "Reply with a tool call.".into(),
    };
    let turn = [
        assistant(vec![call("c1", "big_tool", "{}")]),
        result("c1", "ok"),
    ];
    let mut h = vec![Message::User {
        text: "goal".into(),
    }];
    h.extend(turn);
    // After a tool result, the instruction is a message of its own.
    let req = summary_request(&h, "Summarize.");
    assert_eq!(req.len(), h.len() + 1);
    assert_eq!(user(&req, req.len() - 1), "Summarize.");
    // After a nudge or a refusal, it joins that message and comes first.
    h.push(nudge);
    let req = summary_request(&h, "Summarize.");
    assert_eq!(req.len(), h.len());
    assert_eq!(
        user(&req, req.len() - 1),
        "Reply with a tool call.\n\nBefore that: Summarize."
    );
}

// ---- overflow retry ------------------------------------------------------------------------

/// Assistant messages in a request: the turns it has seen.
fn turns(req: &ChatRequest) -> usize {
    assistants(&req.messages).len()
}

#[tokio::test]
async fn overflow_error_compacts_and_retries_once() {
    // Four big results are about 5,700 tokens: under the 7,000 trigger, but the server's real
    // window is smaller. Each overflow trims to the 4,500 target and retries that turn.
    let env = Env::new();
    let steps = vec![
        Step::Reply(big(0)),
        Step::Reply(big(1)),
        Step::Reply(big(2)),
        Step::Reply(big(3)),
        overflow(),
        Step::Reply(big(4)),
        overflow(),
        Step::Reply(finish("done")),
    ];
    let model = FakeModel::steps(steps)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let tl = env.timeline(&r);
    let ovf = stage(&tl, "overflow");
    assert_eq!(ovf.len(), 2, "one per turn");
    for e in &ovf {
        let p = &e.payload;
        assert!(p["masked_results"].as_u64().unwrap() >= 1, "{p}");
        let after = p["estimate_after"].as_u64().unwrap();
        assert!(
            after < p["estimate_before"].as_u64().unwrap() && after <= 4500 + 300,
            "{p}"
        );
        assert_eq!(p["summarized"], false);
        assert_eq!(p["target"], 4500, "{p}");
        assert!(
            p["error"]
                .as_str()
                .unwrap()
                .contains("exceeds the available context size"),
            "{p}"
        );
    }
    assert_eq!(r.stats.summaries, 0);
    let reqs = model.requests();
    assert_eq!(reqs.len(), 8);
    assert_eq!(r.stats.model_calls, 8, "the rejected calls count too");
    // The retry is the same turn, with more results stubbed.
    for (rejected, retry) in [(4, 5), (6, 7)] {
        assert_eq!(turns(&reqs[rejected]), turns(&reqs[retry]));
        assert!(stubs(&reqs[retry]) > stubs(&reqs[rejected]));
    }

    // When trimming cannot get under the trigger, the recovery summarizes before the retry.
    // A first run finds where the first summary falls; the second rejects the turn after it,
    // while the twelve kept turns hold the prompt above the trigger.
    let mut c = cfg();
    c.context.keep_recent = 12;
    let probe = Env::new();
    let model = chatty_run(24);
    summarizing(&probe, model.clone(), c.clone())
        .run("goal", probe.ws(), CancellationToken::new())
        .await;
    let first = summary_at(&model.requests())[0];
    let mut steps: Vec<Step> = (0..24).map(|i| Step::Reply(chatty(i))).collect();
    steps.push(Step::Reply(finish("done")));
    steps.insert(first + 1, overflow());
    let model = FakeModel::steps(steps)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let env = Env::new();
    let r = summarizing(&env, model.clone(), c)
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let tl = env.timeline(&r);
    let ovf = stage(&tl, "overflow");
    assert_eq!(ovf.len(), 1);
    assert_eq!(ovf[0].payload["summarized"], true, "{}", ovf[0].payload);
    assert!(ovf[0].payload["estimate_before"].as_u64().unwrap() > 7000);
    // Its summary is logged just before it, and the retry carries it.
    let sums = stage(&tl, "summary");
    let own = sums.iter().rev().find(|s| s.seq < ovf[0].seq).unwrap();
    // The server just rejected the untrimmed history, so the summary is asked about the trimmed one.
    assert_eq!(own.payload["untrimmed"], false);
    assert!(
        tl.iter()
            .filter(|e| e.seq > own.seq && e.seq < ovf[0].seq)
            .all(|e| e.kind != EventKind::ModelRequest)
    );
    let reqs = model.requests();
    let rejected = (0..reqs.len())
        .filter(|&i| reqs[i].max_tokens.is_none())
        .nth(first + 1)
        .unwrap();
    let retry = &reqs[rejected + 2];
    assert!(reqs[rejected + 1].max_tokens.is_some(), "summary between");
    assert_eq!(
        retry.messages[1],
        Message::User {
            text: summarized_goal()
        }
    );
}

#[tokio::test]
async fn second_overflow_ends_blocked() {
    let env = Env::new();
    let steps = vec![
        Step::Reply(big(0)),
        Step::Reply(big(1)),
        overflow(),
        overflow(),
        Step::Reply(finish("never")),
    ];
    let model = FakeModel::steps(steps)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let r = summarizing(&env, model.clone(), cfg())
        .run("goal", env.ws(), CancellationToken::new())
        .await;
    let reason = "context window full: the server rejected the request after compaction";
    assert_eq!(r.status, Status::Blocked);
    assert!(r.answer.contains(reason), "{}", r.answer);
    assert_eq!(model.requests().len(), 4, "one retry, then stop");
    assert_eq!(r.stats.model_calls, 4);
    let tl = env.timeline(&r);
    assert_eq!(stage(&tl, "overflow").len(), 1);
    assert!(
        tl.iter()
            .any(|e| e.kind == EventKind::Budget && e.payload["reason"] == reason)
    );
}

// ---- kept files ------------------------------------------------------------------------------

/// `n` lines of 9 chars each: numbered, 17 chars a line.
fn brief_text(n: usize) -> String {
    (1..=n).map(|i| format!("brief {i:03}\n")).collect()
}

fn numbered_brief(n: usize) -> String {
    lm_tools::numbered(&brief_text(n), 1, usize::MAX)
}

fn read_call(path: &str, id: &str) -> ChatResponse {
    with_call_id(
        calls(&[("read_file", &format!("{{\"path\":\"{path}\"}}"))]),
        id,
    )
}

/// Reads `brief.md` (300 lines), then `n` big_tool calls, then finish.
fn brief_run(n: usize) -> FakeModel {
    let mut script = vec![read_call("brief.md", "rd")];
    script.extend((0..n).map(big));
    script.push(finish("done"));
    FakeModel::new(script).with_chars_per_token(2)
}

const BRIEF_GOAL: &str = "Read brief.md, then work.";

fn brief_env() -> Env {
    let env = Env::new();
    std::fs::write(env.ws().join("brief.md"), brief_text(300)).unwrap();
    env
}

fn user_texts(req: &ChatRequest) -> Vec<&str> {
    req.messages
        .iter()
        .filter_map(|m| match m {
            Message::User { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn kept_copies(req: &ChatRequest) -> usize {
    user_texts(req)
        .iter()
        .map(|t| t.matches("[kept file: brief.md").count())
        .sum()
}

fn result_of(req: &ChatRequest, id: &str) -> String {
    req.messages
        .iter()
        .find_map(|m| match m {
            Message::ToolResult {
                call_id, content, ..
            } if call_id == id => Some(content.clone()),
            _ => None,
        })
        .unwrap()
}

/// The first request that carries a live context note.
fn after_first_pass(reqs: &[ChatRequest]) -> &ChatRequest {
    reqs.iter()
        .find(|r| user_texts(r).iter().any(|t| t.contains(NOTE_PREFIX)))
        .expect("a pass ran")
}

#[tokio::test]
async fn kept_files_ride_in_the_note_after_a_pass() {
    let env = brief_env();
    let model = brief_run(7);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let reqs = model.requests();
    let req = after_first_pass(&reqs);
    assert!(
        result_of(req, "rd").ends_with("its current text is in the latest context note]"),
        "{}",
        result_of(req, "rd")
    );
    let last = *user_texts(req).last().unwrap();
    assert!(last.contains("[kept file: brief.md, 300 lines]"), "{last}");
    assert!(last.contains(numbered_brief(300).lines().last().unwrap()));
    assert_eq!(kept_copies(req), 1);
}

#[tokio::test]
async fn trim_event_logs_kept_and_floor() {
    let env = brief_env();
    let model = brief_run(7);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let tl = env.timeline(&r);
    let first = stage(&tl, "trim")[0];
    assert_eq!(
        first.payload["kept_files"],
        json!([{"path": "brief.md", "chars": numbered_brief(300).chars().count()}])
    );
    assert_eq!(first.payload["listed_files"], json!([]));
    assert!(
        first.payload["floor_spared"].is_number(),
        "{}",
        first.payload
    );
}

#[tokio::test]
async fn trim_event_logs_the_target_before_the_note() {
    let env = brief_env();
    let model = brief_run(7);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let tl = env.timeline(&r);
    // compact_to 0.45 of a prompt room of 10,000, before the kept block is subtracted.
    for e in stage(&tl, "trim") {
        assert_eq!(e.payload["target"], 4500, "{}", e.payload);
    }
}

#[tokio::test]
async fn a_pass_that_masks_nothing_leaves_history_alone_without_kept_files() {
    let env = brief_env();
    for i in 0..6 {
        let text: String = (0..100).map(|_| "xxxxxxxxxxx\n").collect();
        std::fs::write(env.ws().join(format!("s{i}.txt")), text).unwrap();
    }
    let mut script: Vec<_> = (0..6).map(big).collect();
    script.extend((0..6).map(|i| read_call(&format!("s{i}.txt"), &format!("s{i}"))));
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let mut c = cfg();
    c.context.keep_files = false;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert!(
        matches!(r.status, Status::Done | Status::Blocked),
        "{}",
        r.answer
    );
    let tl = env.timeline(&r);
    let trims = stage(&tl, "trim");
    assert!(!trims.is_empty());
    assert!(
        trims.iter().all(|e| e.payload["masked_results"] != 0),
        "a pass that masked nothing moved the note: {trims:?}"
    );
    assert_eq!(trims.len() as u32, r.stats.compactions);
}

#[tokio::test]
async fn kept_files_off_sends_no_kept_block() {
    let env = brief_env();
    let model = brief_run(7);
    let mut c = cfg();
    c.context.keep_files = false;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.compactions >= 1);
    for req in model.requests() {
        assert!(
            user_texts(&req).iter().all(|t| !t.contains("[kept file:")),
            "kept block sent"
        );
    }
}

#[tokio::test]
async fn an_edited_file_is_kept_with_its_current_text() {
    let env = Env::new();
    let mut script = vec![
        with_call_id(
            calls(&[("write_file", "{\"path\":\"new.rs\",\"content\":\"v1\"}")]),
            "wr",
        ),
        with_call_id(
            calls(&[(
                "edit_file",
                "{\"path\":\"new.rs\",\"old_string\":\"v1\",\"new_string\":\"v2\"}",
            )]),
            "ed",
        ),
    ];
    script.extend((0..8).map(big));
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let mut c = cfg();
    c.guards.verification = false;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent.run("goal", env.ws(), CancellationToken::new()).await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    let reqs = model.requests();
    let last = *user_texts(after_first_pass(&reqs)).last().unwrap();
    assert!(
        last.contains("[kept file: new.rs, 1 lines]\n     1\tv2"),
        "{last}"
    );
}

#[tokio::test]
async fn the_note_copy_counts_as_read_for_read_before_edit() {
    let env = Env::new();
    let text: String = (1..=300).map(|i| format!("line {i:03}\n")).collect();
    std::fs::write(env.ws().join("a.txt"), &text).unwrap();
    let mut script = vec![read_call("a.txt", "rd")];
    script.extend((0..5).map(big));
    script.push(with_call_id(
        calls(&[(
            "edit_file",
            "{\"path\":\"a.txt\",\"old_string\":\"line 007\",\"new_string\":\"LINE 007\"}",
        )]),
        "ed",
    ));
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run("Edit a.txt.", env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    // The read was masked, but its text rode in the note.
    let reqs = model.requests();
    let last = reqs.last().unwrap();
    assert!(result_of(last, "rd").starts_with(STUB_PREFIX));
    assert!(
        std::fs::read_to_string(env.ws().join("a.txt"))
            .unwrap()
            .contains("LINE 007")
    );
    let tl = env.timeline(&r);
    assert!(
        !tl.iter()
            .any(|e| e.kind == EventKind::Guard && e.payload["guard"] == "read_before_edit"),
        "read_before_edit fired"
    );
}

#[tokio::test]
async fn a_pass_that_masks_nothing_still_puts_the_kept_files_back() {
    let env = brief_env();
    for i in 0..6 {
        // 100 lines of 11 chars: 1,900 chars numbered, under the 2,000 floor.
        let text: String = (0..100).map(|_| "xxxxxxxxxxx\n").collect();
        std::fs::write(env.ws().join(format!("s{i}.txt")), text).unwrap();
    }
    let mut script: Vec<_> = (0..6).map(big).collect();
    script.extend((0..6).map(|i| read_call(&format!("s{i}.txt"), &format!("s{i}"))));
    script.push(finish("done"));
    let model = FakeModel::new(script).with_chars_per_token(2);
    let agent = env
        .agent(model.clone(), cfg())
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    // The reads may fill the room in the end; the passes before that are what counts.
    assert!(
        matches!(r.status, Status::Done | Status::Blocked),
        "{}",
        r.answer
    );
    let tl = env.timeline(&r);
    let trims = stage(&tl, "trim");
    assert!(
        trims.len() >= 2 && trims[0].payload["masked_results"].as_u64() > Some(0),
        "{trims:?}"
    );
    assert!(
        trims[1..].iter().any(|e| e.payload["masked_results"] == 0),
        "no pass that masked nothing: {trims:?}"
    );
    let reqs = model.requests();
    let at = reqs
        .iter()
        .position(|r| user_texts(r).iter().any(|t| t.contains(NOTE_PREFIX)))
        .unwrap();
    for req in &reqs[at..] {
        assert_eq!(kept_copies(req), 1);
    }
}

#[tokio::test]
async fn summary_note_carries_the_kept_files() {
    let env = brief_env();
    let mut script = vec![read_call("brief.md", "rd")];
    script.extend((0..24).map(chatty));
    script.push(finish("done"));
    let model = FakeModel::new(script)
        .with_chars_per_token(2)
        .with_summary(text(SUMMARY_TEXT));
    let mut c = cfg();
    c.context.keep_recent = 9;
    let r = summarizing(&env, model.clone(), c)
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert_eq!(r.status, Status::Done, "{}", r.answer);
    assert!(r.stats.summaries >= 1);
    let tl = env.timeline(&r);
    let sum = stage(&tl, "summary")[0];
    assert_eq!(sum.payload["applied"], true);
    assert_eq!(sum.payload["kept_files"][0]["path"], "brief.md");
    let reqs = model.requests();
    let next = &reqs[summary_at(&reqs)[0] + 1];
    let last = *user_texts(next).last().unwrap();
    assert!(
        last.contains("replaced earlier turns with a summary"),
        "{last}"
    );
    assert!(last.contains("[kept file: brief.md"), "{last}");
}

#[tokio::test]
async fn kept_files_near_the_target_do_not_underflow() {
    let env = Env::new();
    // 520 lines, 8,840 chars numbered: just under the 8,980-char budget (0.449 of the room at 2
    // chars a token), so the intro and header push the note past the 4,500-token target.
    std::fs::write(env.ws().join("brief.md"), brief_text(520)).unwrap();
    let model = brief_run(8);
    let mut c = cfg();
    c.context.compact_to = 0.45;
    c.context.keep_files_share = 0.449;
    let agent = env
        .agent(model.clone(), c)
        .with_context_limits(12_000, 2_000, 0);
    let r = agent
        .run(BRIEF_GOAL, env.ws(), CancellationToken::new())
        .await;
    assert!(
        matches!(r.status, Status::Done | Status::Blocked),
        "{:?} {}",
        r.status,
        r.answer
    );
    let tl = env.timeline(&r);
    let trims = stage(&tl, "trim");
    assert!(!trims.is_empty());
    assert_eq!(trims[0].payload["kept_files"][0]["path"], "brief.md");
}
