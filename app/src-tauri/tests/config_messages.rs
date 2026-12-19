//! Every config and setup message the screen can show, produced by the real loaders. No row types a
//! loader's message: each writes a bad file into a temp folder, and the test reads what the app
//! shows. The value `KEY` is a fake API key pasted into the wrong setting. It must never reach the
//! screen, and the setting or file that is wrong must.
mod common;

use std::path::Path;

use common::{Collect, args};
use labmate_app::models::{ConfigState, config_state};
use labmate_app::sessions::Sessions;
use labmate_app::settings::Settings;
use lm_core::permissions::PermissionMode;

const KEY: &str = "sk-FAKE-PROBE-VALUE";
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

fn rows() -> Vec<Row> {
    vec![
        // models.toml
        row(
            "models: effort on a claude_cli model",
            None,
            Some(format!("{CLI}effort = \"{KEY}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "effort"],
        ),
        row(
            "models: api_key_env holds the key",
            None,
            Some(format!("{BASE}auth = {{ api_key_env = \"{KEY}\" }}\n")),
            Shown::Send,
            &["models.toml", "api_key_env"],
        ),
        row(
            "models: api_key_env with a line break",
            None,
            Some(format!(
                "{BASE}auth = {{ api_key_env = \"{KEY}\\nmore\" }}\n"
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
            &["NO_SUCH_VAR_42"],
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
                "{BASE}auth = {{ api_key = \"{KEY}\", api_key_env = \"{KEY}\" }}\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "auth"],
        ),
        row(
            "models: auth is a string",
            None,
            Some(format!("{BASE}auth = \"{KEY}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: auth has an unknown field",
            None,
            Some(format!("{BASE}auth = {{ key = \"{KEY}\" }}\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: the key is a field name",
            None,
            Some(format!("{BASE}auth = {{ {KEY} = \"a\" }}\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: provider is not a provider",
            None,
            Some(format!(
                "[mock]\nprovider = \"{KEY}\"\ncontext_window = 8192\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "line 2"],
        ),
        row(
            "models: context_window is a string",
            None,
            Some(format!(
                "[mock]\nprovider = \"openai\"\nbase_url = \"http://x/v1\"\ncontext_window = \"{KEY}\"\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "line 4"],
        ),
        row(
            "models: max_tokens is a string",
            None,
            Some(format!("{BASE}max_tokens = \"{KEY}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: samplers holds a string",
            None,
            Some(format!("{BASE}samplers = {{ temperature = \"{KEY}\" }}\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: cli_model on an openai model",
            None,
            Some(format!("{BASE}cli_model = \"{KEY}\"\n")),
            Shown::Bootstrap,
            &["models.toml", "cli_model"],
        ),
        row(
            "models: auth on a claude_cli model",
            None,
            Some(format!(
                "{CLI}effort = \"low\"\nauth = {{ api_key = \"{KEY}\" }}\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "auth"],
        ),
        row(
            "models: the model's name is the key",
            None,
            Some(format!(
                "[\"{KEY}\"]\nprovider = \"openai\"\ncontext_window = 1\n"
            )),
            Shown::Bootstrap,
            &["models.toml", "base_url"],
        ),
        row(
            "models: a multi-line string",
            None,
            Some(format!("{BASE}auth = \"\"\"\n{KEY}\nmore\n\"\"\"\n")),
            Shown::Bootstrap,
            &["models.toml", "line 5"],
        ),
        row(
            "models: base_url holds the key",
            None,
            Some(format!(
                "[mock]\nprovider = \"openai\"\nbase_url = \"{KEY}\"\ncontext_window = 8192\n"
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
            Some(format!("max_iterations = \"{KEY}\"\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "max_iterations"],
        ),
        row(
            "harness: tools is a string",
            Some(format!(
                "tools = \"{KEY}\"\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "tools"],
        ),
        row(
            "harness: permission_mode is not a mode",
            Some(h(&format!("permission_mode = \"{KEY}\"\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "permission_mode"],
        ),
        row(
            "harness: guards.max_refusals is a string",
            Some(h(&format!("[guards]\nmax_refusals = \"{KEY}\"\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.max_refusals"],
        ),
        row(
            "harness: context.compact_at is a string",
            Some(h(&format!("[context]\ncompact_at = \"{KEY}\"\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "context.compact_at"],
        ),
        row(
            "harness: guards is a string",
            Some(format!("guards = \"{KEY}\"\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards"],
        ),
        row(
            "harness: a misspelled setting",
            Some(format!("max_iteration = \"{KEY}\"\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "max_iteration"],
        ),
        row(
            "harness: the key is a setting name",
            Some(format!("{KEY} = 1\n{GOOD_HARNESS}")),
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
                "tools = [\"{KEY}\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "tool"],
        ),
        row(
            "harness: a research regex that does not compile",
            Some(h(&format!("[guards]\nresearch_patterns = [\"{KEY}(\"]\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.research_patterns"],
        ),
        row(
            "harness: a failure regex that does not compile",
            Some(h(&format!("[guards]\nfailure_markers = [\"{KEY}(\"]\n"))),
            None,
            Shown::Bootstrap,
            &["harness.toml", "guards.failure_markers"],
        ),
        row(
            "harness: a regex with a line break",
            Some(h(&format!(
                "[guards]\nfailure_markers = [\"a\\n{KEY}(\"]\n"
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
                "tools = [\"list_dir\"]\nsystem_prompt = \"{KEY}\"\ndefault_model = \"mock\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "system_prompt"],
        ),
        row(
            "harness: a prompt rule file that is not there",
            Some(format!("prompt_rules = [\"{KEY}\"]\n{GOOD_HARNESS}")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "prompt_rules"],
        ),
        row(
            "harness: default_model names the key",
            Some(format!(
                "tools = [\"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"{KEY}\"\n"
            )),
            None,
            Shown::Bootstrap,
            &["harness.toml", "default_model"],
        ),
        row(
            "harness: a line that is not TOML",
            Some(format!("{GOOD_HARNESS}x = {KEY}\n")),
            None,
            Shown::Bootstrap,
            &["harness.toml", "line 4"],
        ),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn every_real_config_error_names_its_file_and_setting_and_never_shows_the_key() {
    let mut failures = Vec::new();
    for r in rows() {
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
            if shown.is_some() {
                failures.push(format!("{}: expected to load, got {shown:?}", r.name));
            }
            continue;
        }
        let Some(shown) = shown else {
            failures.push(format!("{}: nothing was shown", r.name));
            continue;
        };
        if shown.contains(KEY) {
            failures.push(format!("{}: the key is shown: {shown}", r.name));
        }
        for want in &r.expect {
            if !shown.contains(want) {
                failures.push(format!("{}: {want:?} missing from {shown:?}", r.name));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The text the screen shows for a row: the bootstrap message, or the start's refusal.
async fn text_on_screen(r: &Row, ws: &Path, out: &Path, config: &Path) -> Option<String> {
    match config_state(config, &Settings::default()) {
        ConfigState::Invalid { message } => return Some(message),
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
    assert!(shown.contains("claude_cli"), "{shown}");
    assert!(!shown.contains('"'), "no quoted name: {shown}");
}
