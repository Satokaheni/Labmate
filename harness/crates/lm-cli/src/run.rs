//! Shared setup for `run` and `chat`, plus the `run` command itself.

use std::path::PathBuf;

use lm_core::agent::{RunResult, Status};
use lm_core::conversation::Conversation;
use lm_core::permissions::PermissionMode;
use lm_core::setup::{Setup, SetupOptions, setup as build};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// A usage or config problem: exit 2 with a one-line message.
#[derive(Debug)]
pub struct CliError(pub String);

impl<E: std::fmt::Display> From<E> for CliError {
    fn from(e: E) -> Self {
        CliError(e.to_string())
    }
}

#[derive(clap::Args, Debug)]
pub struct Common {
    /// Directory the agent works in (default: the current directory).
    #[arg(long)]
    pub workspace: Option<PathBuf>,
    /// Model name from models.toml (default: `default_model` in harness.toml).
    #[arg(long)]
    pub model: Option<String>,
    /// Config directory (default: $LABMATE_CONFIG, else ~/.labmate/config).
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Event store path (default: $LABMATE_STORE, else ~/.labmate/store/events.db).
    #[arg(long)]
    pub store: Option<PathBuf>,
    /// Wall-clock deadline in seconds; overrides `deadline_s` in harness.toml for this run.
    #[arg(long, value_name = "SECONDS")]
    pub deadline_s: Option<u64>,
    /// Override a harness.toml setting for this run, e.g. `--set guards.citations=false`.
    #[arg(long = "set", value_name = "KEY=VALUE")]
    pub sets: Vec<String>,
    /// What the run may do without asking: read-only, workspace-write or full-access
    /// (default: harness.toml's `permission_mode`, else the command's own default).
    #[arg(long, value_name = "MODE")]
    pub permission: Option<PermissionMode>,
}

impl Common {
    /// The settings `lm_core::setup` takes, from these flags. `default_mode` applies when neither
    /// `--permission` nor harness.toml sets a mode.
    pub fn options(&self, default_mode: PermissionMode, resume: Option<&str>) -> SetupOptions {
        SetupOptions {
            workspace: self.workspace.clone(),
            model: self.model.clone(),
            config_dir: lm_core::setup::config_dir(self.config.clone()),
            store_path: lm_core::setup::store_path(self.store.clone()),
            deadline_s: self.deadline_s,
            sets: self.sets.clone(),
            permission: self.permission,
            default_mode,
            turn_budget: None,
            resume: resume.map(str::to_string),
        }
    }
}

/// Builds the agent for these flags. See `lm_core::setup::setup`.
pub fn setup(
    c: &Common,
    default_mode: PermissionMode,
    resume: Option<&str>,
) -> Result<Setup, CliError> {
    Ok(build(&c.options(default_mode, resume))?)
}

pub fn exit_code(s: Status) -> i32 {
    match s {
        Status::Done => 0,
        Status::Blocked => 1,
        Status::ModelError => 3,
        Status::Cancelled => 130,
    }
}

fn result_json(r: &RunResult) -> Value {
    json!({
        "status": r.status.as_str(),
        "answer": r.answer,
        "session_id": r.session.0,
        "elapsed_s": r.stats.elapsed_s,
        "model_calls": r.stats.model_calls,
        "tool_calls": r.stats.tool_calls,
        "failed_tool_calls": r.stats.failed_tool_calls,
        "guard_refusals": r.stats.guard_refusals,
        "compactions": r.stats.compactions,
        "summaries": r.stats.summaries,
        "usage": {
            "prompt": r.stats.usage.prompt,
            "completion": r.stats.usage.completion,
            "cached": r.stats.usage.cached,
            "reasoning": r.stats.usage.reasoning,
        },
    })
}

pub async fn run(goal: &str, c: &Common, json_out: bool, cancel: CancellationToken) -> i32 {
    let s = match setup(c, PermissionMode::FullAccess, None) {
        Ok(s) => s,
        Err(CliError(msg)) => {
            eprintln!("labmate: {msg}");
            if json_out {
                println!("{}", json!({ "status": "error", "answer": msg }));
            }
            return 2;
        }
    };
    // `run` has no one to ask, so every ask is refused (the agent's default approver).
    let mut conv = Conversation::new(s.workspace.clone(), s.mode);
    let r = s.agent.run_turn(&mut conv, goal, cancel).await;
    if json_out {
        println!("{}", result_json(&r));
    } else {
        println!("{}", r.answer);
        eprintln!(
            "[{}] session {} ({} model calls, {} tool calls, {:.1}s)",
            r.status.as_str(),
            r.session.0,
            r.stats.model_calls,
            r.stats.tool_calls,
            r.stats.elapsed_s
        );
    }
    exit_code(r.status)
}
