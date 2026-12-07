//! Shared setup for `run` and `chat`, plus the `run` command itself.

use std::path::{Path, PathBuf};

use lm_core::agent::{Agent, RunResult, Status};
use lm_core::config::load_harness_with;
use lm_core::conversation::{Conversation, ResumeError};
use lm_core::permissions::PermissionMode;
use lm_model::client_for;
use lm_model::config::load_models;
use lm_store::{ConversationRow, Store};
use lm_tools::Registry;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::paths;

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

pub struct Setup {
    pub agent: Agent,
    pub workspace: PathBuf,
    pub mode: PermissionMode,
    /// The saved conversation being resumed, if any.
    pub resumed: Option<ConversationRow>,
}

fn open_store(path: &Path) -> Result<Store, CliError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError(format!("cannot create {}: {e}", parent.display())))?;
    }
    Store::open(path).map_err(|e| CliError(format!("cannot open store {}: {e}", path.display())))
}

/// The conversation `key` names: a full id, a unique prefix, or `latest`.
fn find_conversation(store: &Store, key: &str) -> Result<ConversationRow, ResumeError> {
    let mut ids = store.resolve_conversation(key)?;
    let id = match ids.len() {
        0 => return Err(ResumeError::NotFound(key.to_string())),
        1 => ids.remove(0),
        _ => return Err(ResumeError::Ambiguous(key.to_string())),
    };
    let (row, _) = store
        .conversation(&id)?
        .ok_or_else(|| ResumeError::NotFound(key.to_string()))?;
    Ok(row)
}

/// Builds the agent. `default_mode` applies when neither `--permission` nor harness.toml sets
/// a mode. With `resume`, the conversation is read first: it picks the model when `--model` is
/// not given, and its workspace when `--workspace` is not given.
pub fn setup(
    c: &Common,
    default_mode: PermissionMode,
    resume: Option<&str>,
) -> Result<Setup, CliError> {
    let store_path = paths::store_path(c.store.clone());
    let (early_store, resumed) = match resume {
        Some(key) => {
            let store = open_store(&store_path)?;
            let row = find_conversation(&store, key).map_err(|e| CliError(e.to_string()))?;
            (Some(store), Some(row))
        }
        None => (None, None),
    };

    let workspace = match (&c.workspace, &resumed) {
        (Some(w), _) => w.clone(),
        (None, Some(row)) => PathBuf::from(&row.workspace),
        (None, None) => std::env::current_dir()?,
    };
    if !workspace.is_dir() {
        return Err(CliError(format!(
            "workspace {} does not exist or is not a directory",
            workspace.display()
        )));
    }
    let workspace = workspace.canonicalize().unwrap_or(workspace);
    if let Some(row) = resumed
        .as_ref()
        .filter(|r| c.workspace.is_some() && Path::new(&r.workspace) != workspace.as_path())
    {
        return Err(CliError(format!(
            "conversation {} works in {}; drop --workspace or pass that path",
            row.id.0, row.workspace
        )));
    }

    let config_dir = paths::config_dir(c.config.clone());
    let mut cfg = load_harness_with(&config_dir, &c.sets)?;
    if let Some(d) = c.deadline_s {
        cfg.deadline_s = d;
    }
    let models = load_models(&config_dir.join("models.toml"))?;
    let name = match (&c.model, &resumed) {
        (Some(m), _) => m.clone(),
        (None, Some(row)) if models.contains_key(&row.model) => row.model.clone(),
        (None, Some(row)) => {
            return Err(CliError(format!(
                "conversation {} used model {}, which models.toml no longer defines; pass --model",
                row.id.0, row.model
            )));
        }
        (None, None) => cfg.default_model.clone(),
    };
    let model_cfg = models.get(&name).ok_or_else(|| {
        let known: Vec<&str> = models.keys().map(String::as_str).collect();
        CliError(format!(
            "unknown model {name:?} (models.toml defines: {})",
            known.join(", ")
        ))
    })?;
    let client = client_for(model_cfg)?;
    let prompt_path = config_dir.join(&cfg.system_prompt);
    let mut system_prompt = std::fs::read_to_string(&prompt_path)
        .map_err(|e| CliError(format!("cannot read {}: {e}", prompt_path.display())))?;
    for rule in &cfg.prompt_rules {
        let rule_path = config_dir.join(rule);
        let text = std::fs::read_to_string(&rule_path)
            .map_err(|e| CliError(format!("cannot read {}: {e}", rule_path.display())))?;
        system_prompt.push_str("\n\n");
        system_prompt.push_str(text.trim_end());
    }
    // Read now, so a missing file stops the run before it starts rather than at its first summary.
    let summary_prompt = if cfg.context.enabled {
        let path = config_dir.join(&cfg.context.summary_prompt);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| CliError(format!("cannot read {}: {e}", path.display())))?;
        Some(text.trim_end().to_string())
    } else {
        None
    };
    let registry = Registry::checked(&cfg.tools).map_err(CliError)?;
    let mode = c.permission.or(cfg.permission_mode).unwrap_or(default_mode);

    let store = match early_store {
        Some(store) => store,
        None => open_store(&store_path)?,
    };

    let mut agent = Agent::new(client, registry, store, cfg, system_prompt, name)
        .with_model_fingerprint(model_cfg.fingerprint())
        .with_context_limits(
            model_cfg.context_window,
            model_cfg.max_tokens,
            model_cfg.effective_summary_budget(),
        );
    if let Some(text) = summary_prompt {
        agent = agent.with_summary_prompt(text);
    }
    Ok(Setup {
        agent,
        workspace,
        mode,
        resumed,
    })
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
