//! Agent setup from options, without a model server: the config hash and the errors.

use std::path::{Path, PathBuf};

use lm_core::permissions::PermissionMode;
use lm_core::setup::{SetupOptions, setup};

/// `config_hash` of the agent `labmate run` built from this config before the setup moved into
/// `lm_core` (recorded at 27398fd; the model's URL is part of it).
const SAVED_HASH: &str = "77aa35722ea19f22";

const MODEL_URL: &str = "http://127.0.0.1:18765/v1";

/// Writes the config the saved hash was taken from, with `models` as the models file.
fn write_config(dir: &Path, models: &str) -> PathBuf {
    let config = dir.join("config");
    std::fs::create_dir_all(config.join("prompts")).unwrap();
    std::fs::write(config.join("models.toml"), models).unwrap();
    std::fs::write(
        config.join("harness.toml"),
        "max_iterations = 2\ntools = [\"list_dir\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"mock\"\n",
    )
    .unwrap();
    std::fs::write(config.join("prompts/system.md"), "You work in {workspace}.").unwrap();
    std::fs::write(config.join("prompts/summary.md"), "Summarize.\n").unwrap();
    config
}

fn openai_model(turn_budget: Option<u32>) -> String {
    let budget = turn_budget
        .map(|b| format!("turn_budget = {b}\n"))
        .unwrap_or_default();
    format!(
        "[mock]\nprovider = \"openai\"\nbase_url = \"{MODEL_URL}\"\ncontext_window = 8192\n\
         max_attempts = 1\nrequest_timeout_s = 60\n{budget}"
    )
}

fn options(dir: &Path, config: PathBuf) -> SetupOptions {
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    SetupOptions {
        workspace: Some(ws),
        model: Some("mock".into()),
        config_dir: config,
        store_path: dir.join("out/events.db"),
        deadline_s: None,
        sets: Vec::new(),
        permission: None,
        default_mode: PermissionMode::FullAccess,
        turn_budget: None,
        resume: None,
    }
}

#[test]
fn setup_builds_the_same_agent_as_the_cli_did() {
    let dir = tempfile::tempdir().unwrap();
    let config = write_config(dir.path(), &openai_model(Some(512)));
    let s = setup(&options(dir.path(), config)).unwrap();
    assert_eq!(s.agent.config_hash(), SAVED_HASH);
}

#[test]
fn a_turn_budget_is_recorded_in_the_config_hash() {
    // The file has no budget; the option supplies the one the saved hash records.
    let dir = tempfile::tempdir().unwrap();
    let config = write_config(dir.path(), &openai_model(None));
    let mut o = options(dir.path(), config);
    o.turn_budget = Some(512);
    let s = setup(&o).unwrap();
    assert_eq!(s.agent.config_hash(), SAVED_HASH);
}

#[test]
fn a_turn_budget_on_a_claude_cli_model_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let models = "[claude]\nprovider = \"claude_cli\"\ncontext_window = 8192\neffort = \"low\"\n";
    let config = write_config(dir.path(), models);
    let mut o = options(dir.path(), config);
    o.model = Some("claude".into());
    o.turn_budget = Some(512);
    let err = setup(&o).err().expect("setup should refuse the budget");
    assert_eq!(
        err.to_string(),
        "the thinking budget can't be set for claude_cli model \"claude\""
    );
}

#[test]
fn a_missing_workspace_names_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let config = write_config(dir.path(), &openai_model(Some(512)));
    let mut o = options(dir.path(), config);
    let missing = dir.path().join("nope");
    o.workspace = Some(missing.clone());
    let err = setup(&o)
        .err()
        .expect("setup should refuse a missing folder");
    assert_eq!(
        err.to_string(),
        format!(
            "workspace {} does not exist or is not a directory",
            missing.display()
        )
    );
}
