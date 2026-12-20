//! Every config and setup message the screen can show, produced by the real loaders. No row types a
//! loader's message: each writes a bad file into a temp folder, and the test reads what the app
//! shows. `KEYS` are fake API keys pasted into the wrong setting. It must never reach the
//! screen, and the setting or file that is wrong must.
mod common;

use std::path::Path;

use common::{Collect, args};
use labmate_app::models::{ConfigState, config_state};
use labmate_app::sessions::Sessions;
use labmate_app::settings::Settings;
use lm_core::permissions::PermissionMode;

/// The fake key, in the shapes real keys have: with hyphens, with underscores and letters only,
/// in capitals, and with characters that break a message apart. Each holds `PROBE`.
const KEYS: [&str; 4] = [
    "sk-FAKE-PROBE-VALUE7",
    "hf_fakePROBEvalue7",
    "AKIAFAKEPROBEVALUE7",
    "u: in] PROBE' x",
];
const GOOD_HARNESS: &str =
    "tools = [\"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n";
const GOOD_MODEL: &str =
    "[mock]\nprovider = \"openai\"\nbase_url = \"http://127.0.0.1:9/v1\"\ncontext_window = 8192\n";
const CLI: &str = "[mock]\nprovider = \"claude_cli\"\ncontext_window = 8192\n";
const BASE: &str =
    "[mock]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\ncontext_window = 8192\n";

/// Where the text the screen shows comes from.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    /// The bootstrap check (`config_state`) reports it.
    Bootstrap,
    /// The bootstrap check passes, and the chat's start is refused with it.
    Send,
    /// The config loads and the screen shows no error. Its key is not an error text.
    Ready,
}

struct Row {
    name: &'static str,
    harness: Option<String>,
    models: Option<String>,
    shown: Shown,
    /// Set for the thinking-budget row, which is set on the start request.
    budget: bool,
    /// Each must appear in the screen text: the file and the setting to fix.
    expect: Vec<&'static str>,
}

fn row(
    name: &'static str,
    harness: Option<String>,
    models: Option<String>,
    shown: Shown,
    expect: &[&'static str],
) -> Row {
    Row {
        name,
        harness,
        models,
        shown,
        budget: false,
        expect: expect.to_vec(),
    }
}

fn h(extra: &str) -> String {
    format!("{GOOD_HARNESS}{extra}")
}

fn m(text: &str) -> String {
    text.to_string()
}

fn rows(key: &str) -> Vec<Row> {
    vec![
        // models.toml
        row(
            "models: effort on a claude_cli model",
            None,
            Some(format!("{CLI}effort = \"{key}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "effort"],
        ),
        row(
            "models: api_key_env holds the key",
            None,
            Some(format!("{BASE}auth = {{ api_key_env = \"{key}\" }}\n")),
            Shown::Send,
            &["models.toml", "api_key_env"],
        ),
        row(
            "models: api_key_env with a line break",
            None,
            Some(format!(
                "{BASE}auth = {{ api_key_env = \"{key}\\nmore\" }}\n"
            )),
            Shown::Send,
            &["models.toml", "api_key_env"],
        ),
        row(
            "models: api_key_env names an unset variable",
            None,
            Some(format!(
                "{BASE}auth = {{ api_key_env = \"NO_SUCH_VAR_42\" }}\n"
            )),
            Shown::Send,
            &["NO_SUCH_VAR_42", "models.toml", "api_key_env"],
        ),
        row(
            "models: api_key_env is empty",
            None,
            Some(format!("{BASE}auth = {{ api_key_env = \"\" }}\n")),
            Shown::Send,
            &["models.toml", "api_key_env"],
        ),
        row(
            "models: both api_key and api_key_env",
            None,
            Some(format!(
                "{BASE}auth = {{ api_key = \"{key}\", api_key_env = \"{key}\" }}\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "auth"],
        ),
        row(
            "models: auth is a string",
            None,
            Some(format!("{BASE}auth = \"{key}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: auth has an unknown field",
            None,
            Some(format!("{BASE}auth = {{ key = \"{key}\" }}\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: the key is a field name",
            None,
            Some(format!("{BASE}auth = {{ {key} = \"a\" }}\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: provider is not a provider",
            None,
            Some(format!(
                "[mock]\nprovider = \"{key}\"\ncontext_window = 8192\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "line 2"],
        ),
        row(
            "models: context_window is a string",
            None,
            Some(format!(
                "[mock]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\ncontext_window = \"{key}\"\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "line 4"],
        ),
        row(
            "models: max_tokens is a string",
            None,
            Some(format!("{BASE}max_tokens = \"{key}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: samplers holds a string",
            None,
            Some(format!("{BASE}samplers = {{ temperature = \"{key}\" }}\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: cli_model on an openai model",
            None,
            Some(format!("{BASE}cli_model = \"{key}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "cli_model"],
        ),
        row(
            "models: auth on a claude_cli model",
            None,
            Some(format!(
                "{CLI}effort = \"low\"\nauth = {{ api_key = \"{key}\" }}\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "auth"],
        ),
        row(
            "models: the model's name is the key",
            None,
            Some(format!(
                "[\"{key}\"]\nprovider = \"openai\"\ncontext_window = 1\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "base_url"],
        ),
        row(
            "models: a multi-line string",
            None,
            Some(format!("{BASE}auth = \"\"\"\n{key}\nmore\n\"\"\"\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: base_url holds the key",
            None,
            Some(format!(
                "[mock]\nprovider = \"openai\"\nbase_url = \"{key}\"\ncontext_window = 8192\n"
            )),
            Shown::Ready,
            &[],
        ),
        row(
            "models: context_window is missing",
            None,
            Some(m(
                "[mock]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\n",
            )),
            Shown::Bootstrap,
            &["models.toml", "context_window"],
        ),
        // harness.toml
        row(
            "harness: max_iterations is a string",
            Some(format!("max_iterations = \"{key}\"\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "max_iterations"],
        ),
        row(
            "harness: tools is a string",
            Some(format!(
                "tools = \"{key}\"\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "tools"],
        ),
        row(
            "harness: permission_mode is not a mode",
            Some(h(&format!("permission_mode = \"{key}\"\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "permission_mode"],
        ),
        row(
            "harness: guards.max_refusals is a string",
            Some(h(&format!("[guards]\nmax_refusals = \"{key}\"\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.max_refusals"],
        ),
        row(
            "harness: context.compact_at is a string",
            Some(h(&format!("[context]\ncompact_at = \"{key}\"\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "context.compact_at"],
        ),
        row(
            "harness: guards is a string",
            Some(format!("guards = \"{key}\"\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards"],
        ),
        row(
            "harness: a misspelled setting",
            Some(format!("max_iteration = \"{key}\"\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "max_iteration"],
        ),
        row(
            "harness: the key is a setting name",
            Some(format!("{key} = 1\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "setting"],
        ),
        row(
            "harness: tools is missing",
            Some(m(
                "system_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n",
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "tools"],
        ),
        row(
            "harness: a tool that does not exist",
            Some(format!(
                "tools = [\"{key}\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "tool"],
        ),
        row(
            "harness: a research regex that does not compile",
            Some(h(&format!("[guards]\nresearch_patterns = [\"{key}(\"]\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.research_patterns"],
        ),
        row(
            "harness: a failure regex that does not compile",
            Some(h(&format!("[guards]\nfailure_markers = [\"{key}(\"]\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.failure_markers"],
        ),
        row(
            "harness: a regex with a line break",
            Some(h(&format!(
                "[guards]\nfailure_markers = [\"a\\n{key}(\"]\n"
            ))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.failure_markers"],
        ),
        row(
            "harness: loop_repeat is below 2",
            Some(h("[guards]\nloop_repeat = 1\n")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.loop_repeat"],
        ),
        row(
            "harness: compact_to is above compact_at",
            Some(h("[context]\ncompact_to = 0.9\n")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "compact_to"],
        ),
        row(
            "harness: a system prompt file that is not there",
            Some(format!(
                "tools = [\"list_dir\"]\nsystem_prompt = \"{key}\"\ndefault_model = \"mock\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "system_prompt"],
        ),
        row(
            "harness: a prompt rule file that is not there",
            Some(format!("prompt_rules = [\"{key}\"]\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "prompt_rules"],
        ),
        row(
            "harness: default_model names the key",
            Some(format!(
                "tools = [\"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"{key}\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "default_model"],
        ),
        row(
            "harness: max_iterations is negative",
            Some(format!("max_iterations = -1\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "max_iterations"],
        ),
        row(
            "harness: a number too large for max_iterations",
            Some(format!("max_iterations = 99999999999999\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "max_iterations"],
        ),
        row(
            "harness: keep_files_share is out of range",
            Some(h("[context]\nkeep_files_share = 0.6\n")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "context.keep_files_share"],
        ),
        row(
            "models: samplers on a claude_cli model",
            None,
            Some(format!(
                "{CLI}effort = \"low\"\nsamplers = {{ temperature = 0.5 }}\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "samplers"],
        ),
        row(
            "harness: a regex that says json error",
            Some(h(&format!(
                "[guards]\nfailure_markers = [\"json error {key}(\"]\n"
            ))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.failure_markers"],
        ),
        row(
            "harness: a regex that says environment variable",
            Some(h(&format!(
                "[guards]\nfailure_markers = [\"environment variable {key} is not set(\"]\n"
            ))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.failure_markers"],
        ),
        row(
            "harness: a line that is not TOML",
            Some(format!("{GOOD_HARNESS}x = {key}\n")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "line 4"],
        ),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn every_real_config_error_names_its_file_and_setting_and_never_shows_the_key() {
    let mut failures = Vec::new();
    for key in KEYS {
        check_rows(key, &mut failures).await;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every row is run with every key shape, and none may show the key. What each row must name is
/// checked with the first shape only, since a key with a quote or a colon changes the TOML around
/// it.
async fn check_rows(key: &str, failures: &mut Vec<String>) {
    let first = key == KEYS[0];
    for r in rows(key) {
        // `api_key_env` holding an all-capitals key can't be told from a variable's name.
        if key == KEYS[2] && r.name == "models: api_key_env holds the key" {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::create_dir_all(config.join("prompts")).unwrap();
        std::fs::write(config.join("prompts/system.md"), "system").unwrap();
        std::fs::write(config.join("prompts/summary.md"), "summary").unwrap();
        std::fs::write(
            config.join("harness.toml"),
            r.harness.as_deref().unwrap_or(GOOD_HARNESS),
        )
        .unwrap();
        std::fs::write(
            config.join("models.toml"),
            r.models.as_deref().unwrap_or(GOOD_MODEL),
        )
        .unwrap();
        let shown =
            text_on_screen(&r, &dir.path().join("ws"), &dir.path().join("out"), &config).await;
        if r.shown == Shown::Ready {
            if first && shown.is_some() {
                failures.push(format!("{}: expected to load, got {shown:?}", r.name));
            }
            continue;
        }
        let Some(shown) = shown else {
            failures.push(format!("{}: nothing was shown", r.name));
            continue;
        };
        if shown.contains("PROBE") || shown.contains(key) {
            failures.push(format!("{} ({key}): the key is shown: {shown}", r.name));
        }
        for want in r.expect.iter().filter(|_| first) {
            if !shown.contains(want) {
                failures.push(format!("{}: {want:?} missing from {shown:?}", r.name));
            }
        }
    }
}

/// The text the screen shows for a row: the bootstrap message, or the start's refusal.
async fn text_on_screen(r: &Row, ws: &Path, out: &Path, config: &Path) -> Option<String> {
    match config_state(config, &Settings::default(), false) {
        ConfigState::Invalid { message, .. } => return Some(message),
        _ if r.shown == Shown::Bootstrap => return None,
        _ => {}
    }
    if r.shown == Shown::Ready {
        return None;
    }
    std::fs::create_dir_all(ws).unwrap();
    std::fs::create_dir_all(out).unwrap();
    let sessions = Sessions::open(&out.join("events.db")).unwrap();
    let mut start = args(None, ws, "go", PermissionMode::WorkspaceWrite);
    if r.budget {
        start.turn_budget = Some(100);
    }
    match sessions.start(config, start, Collect::new()).await {
        Ok(_) => None,
        Err(e) => Some(e.to_string()),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thinking_budget_on_a_claude_cli_model_says_so_by_name_of_the_setting() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::create_dir_all(config.join("prompts")).unwrap();
    std::fs::write(config.join("prompts/system.md"), "system").unwrap();
    std::fs::write(config.join("prompts/summary.md"), "summary").unwrap();
    std::fs::write(config.join("harness.toml"), GOOD_HARNESS).unwrap();
    std::fs::write(
        config.join("models.toml"),
        CLI.to_string() + "effort = \"low\"\n",
    )
    .unwrap();
    let r = Row {
        budget: true,
        ..row(
            "budget",
            None,
            None,
            Shown::Send,
            &["models.toml", "claude_cli"],
        )
    };
    let shown = text_on_screen(&r, &dir.path().join("ws"), &dir.path().join("out"), &config)
        .await
        .expect("the start is refused");
    assert!(
        shown.starts_with("mock can't take a thinking budget"),
        "{shown}"
    );
    assert!(shown.contains("Choose Default under Thinking"), "{shown}");
    assert!(!shown.contains("models.toml"), "points at no file: {shown}");
    assert!(!shown.contains('"'), "no quoted name: {shown}");
}

// The generator below breaks every setting of both files with every kind of value, and with the key
// in every place a key could land. It runs the real loaders and asserts only that no part of the
// key reaches the screen, on the bootstrap check or on a send.

const GH: &str = GOOD_HARNESS;
const GM: &str = GOOD_MODEL;

struct Case {
    name: String,
    harness: String,
    models: String,
}

fn cases(k: &str) -> Vec<Case> {
    let mut v = Vec::new();
    let mut add = |name: String, harness: Option<String>, models: Option<String>| {
        v.push(Case {
            name,
            harness: harness.unwrap_or_else(|| GH.into()),
            models: models.unwrap_or_else(|| GM.into()),
        })
    };
    let q = format!("{k:?}");
    // One value of each kind that reaches a different part of a loader: a text, a bad number, a
    // list, a table that uses the key as a name, and text over several lines.
    let vals: Vec<(&str, String)> = vec![
        ("string", q.clone()),
        ("negative", "-1".into()),
        ("array", format!("[{q}]")),
        ("table name", format!("{{ {q} = 1 }}")),
        ("multiline", format!("\"\"\"\n{k}\nmore {k}\n\"\"\"")),
    ];
    let top = [
        "max_iterations",
        "deadline_s",
        "tool_result_chars",
        "tool_output_max_chars",
        "shell_timeout_s",
        "searxng_url",
        "search_interval_ms",
        "search_retry_ms",
        "tools",
        "system_prompt",
        "default_model",
        "guards",
        "context",
        "prompt_rules",
        "permission_mode",
    ];
    let guards = [
        "enabled",
        "verification",
        "deliverable",
        "research",
        "citations",
        "loop_detection",
        "read_before_edit",
        "scope",
        "max_refusals",
        "loop_repeat",
        "research_patterns",
        "failure_markers",
    ];
    let ctx = [
        "enabled",
        "compact_at",
        "compact_to",
        "keep_recent",
        "min_read_chars",
        "keep_files",
        "keep_files_share",
        "summary_max_tokens",
        "summary_prompt",
    ];
    let model = [
        "provider",
        "base_url",
        "model_id",
        "auth",
        "context_window",
        "max_tokens",
        "thinking_field",
        "turn_budget",
        "min_budget",
        "effort",
        "cli_command",
        "cli_model",
        "samplers",
        "chat_template_kwargs",
        "max_attempts",
        "request_timeout_s",
        "summary_budget",
    ];
    let without = |base: &str, s: &str| -> String {
        base.lines()
            .filter(|l| !l.starts_with(&format!("{s} ")))
            .map(|l| format!("{l}\n"))
            .collect()
    };
    let cli = format!("{CLI}effort = \"low\"\n");
    for (vn, val) in &vals {
        for s in top {
            let base = without(GH, s);
            add(
                format!("harness {s} = {vn}"),
                Some(format!("{base}{s} = {val}\n")),
                None,
            );
        }
        for s in guards {
            add(
                format!("harness guards.{s} = {vn}"),
                Some(format!("{GH}[guards]\n{s} = {val}\n")),
                None,
            );
        }
        for s in ctx {
            add(
                format!("harness context.{s} = {vn}"),
                Some(format!("{GH}[context]\n{s} = {val}\n")),
                None,
            );
        }
        for s in model {
            for (pn, b) in [("openai", GM), ("claude", cli.as_str())] {
                let base = without(b, s);
                add(
                    format!("models[{pn}] {s} = {vn}"),
                    None,
                    Some(format!("{base}{s} = {val}\n")),
                );
            }
        }
        for s in ["api_key", "api_key_env"] {
            add(
                format!("models auth.{s} = {vn}"),
                None,
                Some(format!("{GM}auth = {{ {s} = {val} }}\n")),
            );
        }
        for s in ["temperature", "top_p", "top_k"] {
            for (pn, b) in [("openai", GM), ("claude", cli.as_str())] {
                // A multi-line string can't sit in an inline table.
                let val = if *vn == "multiline" { "\"x\"" } else { val };
                add(
                    format!("models[{pn}] samplers.{s} = {vn}"),
                    None,
                    Some(format!("{b}samplers = {{ {s} = {val} }}\n")),
                );
            }
        }
    }
    let sys = "system_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n";
    let h = Some;
    for (name, body) in [
        ("a setting's name", format!("{GH}{q} = 1\n")),
        ("a table's name", format!("{GH}[{q}]\na = 1\n")),
        ("a table in guards", format!("{GH}[guards.{q}]\na = 1\n")),
        ("a name in guards", format!("{GH}[guards]\n{q} = 1\n")),
        ("a name in context", format!("{GH}[context]\n{q} = 1\n")),
        ("an array of tables", format!("{GH}[[{q}]]\na = 1\n")),
        ("a duplicate setting", format!("{GH}default_model = {q}\n")),
        ("a duplicate name", format!("{GH}{q} = 1\n{q} = 2\n")),
        ("a duplicate table", format!("{GH}[{q}]\n[{q}]\n")),
        ("alone on a line", format!("{GH}{k}\n")),
        ("alone on the first line", format!("{k}\n{GH}")),
        ("an unquoted value", format!("{GH}searxng_url = {k}\n")),
        ("an open string", format!("{GH}searxng_url = \"{k}\n")),
        (
            "an open multiline string",
            format!("{GH}searxng_url = \"\"\"{k}\n{k}\n"),
        ),
        ("a bad escape", format!("{GH}searxng_url = \"\\q{k}\"\n")),
        ("two tools", format!("tools = [{q}, \"x{k}\"]\n{sys}")),
        (
            "a second tool",
            format!("tools = [\"list_dir\", {q}]\n{sys}"),
        ),
        (
            "a tool with a line break",
            format!("tools = [\"a\\n{k}\"]\n{sys}"),
        ),
        (
            "a second bad regex",
            format!(
                "{GH}[guards]\nfailure_markers = [\"ok\", {:?}]\n",
                format!("{k}(")
            ),
        ),
        (
            "a regex that says json error",
            format!(
                "{GH}[guards]\nfailure_markers = [{:?}]\n",
                format!("json error {k}(")
            ),
        ),
        (
            "a regex that says environment variable",
            format!(
                "{GH}[guards]\nfailure_markers = [{:?}]\n",
                format!("environment variable {k} is not set(")
            ),
        ),
        (
            "a regex that is too big",
            format!(
                "{GH}[guards]\nfailure_markers = [{:?}]\n",
                format!("({k}){{1000}}{{1000}}")
            ),
        ),
        (
            "keep_files_share too high",
            format!("{GH}[context]\nkeep_files_share = 0.6\n"),
        ),
        ("compact_at 1", format!("{GH}[context]\ncompact_at = 1.0\n")),
        ("an empty file", String::new()),
        (
            "no default_model",
            "tools = [\"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\n".to_string(),
        ),
        (
            "no system_prompt",
            "tools = [\"list_dir\"]\ndefault_model = \"mock\"\n".to_string(),
        ),
    ] {
        add(format!("harness: key is {name}"), h(body), None);
    }
    let cl = |extra: &str| format!("[{q}]\nprovider = \"claude_cli\"\ncontext_window = 1\n{extra}");
    let oa = |extra: &str| {
        format!(
            "[{q}]\nprovider = \"openai\"\nbase_url = \"http://x\"\ncontext_window = 1\n{extra}"
        )
    };
    for (name, body) in [
        ("a model, not a table", format!("{GM}[{q}]\n")),
        ("a top-level setting", format!("{q} = {q}\n{GM}")),
        ("a field", format!("{GM}{q} = 1\n")),
        ("a nested table", format!("{GM}[mock.{q}]\na = 1\n")),
        ("a table twice", format!("{GM}[{q}]\n[{q}]\n")),
        ("a duplicate field", format!("{GM}base_url = {q}\n")),
        ("a model with a bad effort", cl(&format!("effort = {q}\n"))),
        ("a model with no effort", cl("")),
        ("a model with max_tokens 0", oa("max_tokens = 0\n")),
        ("a model with an empty model_id", oa("model_id = \"\"\n")),
        ("a model beside a good one", format!("{GM}{}", oa(""))),
        ("an empty file", String::new()),
        (
            "a multi-line effort",
            format!("{CLI}effort = \"\"\"\nlow\n{k}\n\"\"\"\n"),
        ),
        (
            "an effort with a bracket and a quote",
            format!("{CLI}effort = {:?}\n", format!("] '{k}' is not one of")),
        ),
        (
            "a multi-line variable",
            format!("{GM}auth = {{ api_key_env = {:?} }}\n", format!("A\n{k}")),
        ),
        (
            "a variable that says is not set",
            format!(
                "{GM}auth = {{ api_key_env = {:?} }}\n",
                format!("A is not set {k}")
            ),
        ),
        ("alone on a line", format!("{GM}{k}\n")),
    ] {
        add(format!("models: key is {name}"), None, Some(body));
    }
    v
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn no_key_reaches_the_screen_from_any_broken_setting_under_any_name() {
    // The cases are spread over a few tasks, each with its own folder, so the run stays short.
    const TASKS: usize = 8;
    let mut work: Vec<Vec<(&'static str, Case)>> = (0..TASKS).map(|_| Vec::new()).collect();
    let mut count = 0;
    for key in KEYS {
        for c in cases(key) {
            work[count % TASKS].push((key, c));
            count += 1;
        }
    }
    let tasks: Vec<_> = work.into_iter().map(|w| tokio::spawn(probe(w))).collect();
    let mut leaks = Vec::new();
    for t in tasks {
        leaks.extend(t.await.unwrap());
    }
    assert!(count > 1000, "the generator ran {count} cases");
    assert!(
        leaks.is_empty(),
        "{} leaks:\n{}",
        leaks.len(),
        leaks.join("\n")
    );
}

/// Runs each case against the real loaders and returns the ones that show any part of the key.
async fn probe(work: Vec<(&'static str, Case)>) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::create_dir_all(config.join("prompts")).unwrap();
    std::fs::write(config.join("prompts/system.md"), "system").unwrap();
    std::fs::write(config.join("prompts/summary.md"), "summary").unwrap();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let sessions = Sessions::open(&dir.path().join("out.db")).unwrap();
    let mut leaks = Vec::new();
    for (key, c) in work {
        std::fs::write(config.join("harness.toml"), &c.harness).unwrap();
        std::fs::write(config.join("models.toml"), &c.models).unwrap();
        let mut shown = Vec::new();
        match config_state(&config, &Settings::default(), false) {
            ConfigState::Invalid { message, .. } => shown.push(message),
            // Only a config the bootstrap check passes can fail later, on a send. A run that does
            // start is stopped at once.
            _ => {
                let start = args(None, &ws, "go", PermissionMode::WorkspaceWrite);
                match sessions.start(&config, start, Collect::new()).await {
                    Ok(_) => {
                        sessions.stop_all(std::time::Duration::from_secs(2)).await;
                    }
                    Err(e) => shown.push(e.to_string()),
                }
            }
        }
        // An all-capitals key in `api_key_env` can't be told from a variable's name.
        let caps_env = key == KEYS[2] && c.name.contains("api_key_env");
        if !caps_env && shown.iter().any(|t| t.contains("PROBE")) {
            leaks.push(format!("{} [{key}]: {shown:?}", c.name));
        }
    }
    leaks
}
