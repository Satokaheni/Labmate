//! Building an agent from its settings: the config dir, the event store, the model and the
//! conversation to resume. The CLI and the app both build their agents here.

use std::fmt;
use std::path::{Path, PathBuf};

use lm_model::client_for;
use lm_model::config::{Provider, load_models};
use lm_store::{ConversationRow, Store};
use lm_tools::Registry;

use crate::agent::Agent;
use crate::config::load_harness_with;
use crate::conversation::ResumeError;
use crate::permissions::PermissionMode;

/// What `setup` needs. Paths are already resolved: see `config_dir` and `store_path`.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupOptions {
    /// The folder the agent works in. `None` takes the resumed conversation's, else the current
    /// directory.
    pub workspace: Option<PathBuf>,
    /// A model name from `models.toml`. `None` takes the resumed conversation's model, else
    /// `default_model` from `harness.toml`.
    pub model: Option<String>,
    pub config_dir: PathBuf,
    pub store_path: PathBuf,
    /// Wall-clock deadline in seconds, overriding `deadline_s` in `harness.toml`.
    pub deadline_s: Option<u64>,
    /// Overrides in `key=value` form, as `harness.toml` takes them.
    pub sets: Vec<String>,
    /// Overrides `permission_mode` in `harness.toml`.
    pub permission: Option<PermissionMode>,
    /// The mode when neither `permission` nor `harness.toml` sets one.
    pub default_mode: PermissionMode,
    /// Replaces the model's `turn_budget` for this agent, so the config hash records it. `None`
    /// keeps the model's own budget; the callers send `None` for a model that can't take one.
    /// Setting it on a `claude_cli` model is refused with an error.
    pub turn_budget: Option<u32>,
    /// A saved conversation to continue: a full id, a unique prefix, or `latest`.
    pub resume: Option<String>,
}

/// A built agent and what it was built for.
pub struct Setup {
    pub agent: Agent,
    pub workspace: PathBuf,
    pub mode: PermissionMode,
    /// The saved conversation being resumed, if any.
    pub resumed: Option<ConversationRow>,
}

/// A setup problem. Its `Display` is the message alone, for the user to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupError(pub String);

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SetupError {}

fn msg(e: impl fmt::Display) -> SetupError {
    SetupError(e.to_string())
}

/// `flag`, else `$LABMATE_CONFIG`, else `~/.labmate/config`.
pub fn config_dir(flag: Option<PathBuf>) -> PathBuf {
    flag.or_else(|| env_path("LABMATE_CONFIG"))
        .unwrap_or_else(|| home().join(".labmate").join("config"))
}

/// `flag`, else `$LABMATE_STORE`, else `~/.labmate/store/events.db`.
pub fn store_path(flag: Option<PathBuf>) -> PathBuf {
    flag.or_else(|| env_path("LABMATE_STORE"))
        .unwrap_or_else(|| home().join(".labmate").join("store").join("events.db"))
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn open_store(path: &Path) -> Result<Store, SetupError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| SetupError(format!("cannot create {}: {e}", parent.display())))?;
    }
    Store::open(path).map_err(|e| SetupError(format!("cannot open store {}: {e}", path.display())))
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

/// Builds the agent. With `resume`, the conversation is read first: it picks the model when
/// `model` is not given, and its workspace when `workspace` is not given.
pub fn setup(o: &SetupOptions) -> Result<Setup, SetupError> {
    let (early_store, resumed) = match o.resume.as_deref() {
        Some(key) => {
            let store = open_store(&o.store_path)?;
            let row = find_conversation(&store, key).map_err(msg)?;
            (Some(store), Some(row))
        }
        None => (None, None),
    };

    let workspace = match (&o.workspace, &resumed) {
        (Some(w), _) => w.clone(),
        (None, Some(row)) => PathBuf::from(&row.workspace),
        (None, None) => std::env::current_dir().map_err(msg)?,
    };
    if !workspace.is_dir() {
        return Err(SetupError(format!(
            "workspace {} does not exist or is not a directory",
            workspace.display()
        )));
    }
    let workspace = workspace.canonicalize().unwrap_or(workspace);
    if let Some(row) = resumed
        .as_ref()
        .filter(|r| o.workspace.is_some() && Path::new(&r.workspace) != workspace.as_path())
    {
        return Err(SetupError(format!(
            "conversation {} works in {}; drop --workspace or pass that path",
            row.id.0, row.workspace
        )));
    }

    let mut cfg = load_harness_with(&o.config_dir, &o.sets).map_err(msg)?;
    if let Some(d) = o.deadline_s {
        cfg.deadline_s = d;
    }
    let models = load_models(&o.config_dir.join("models.toml")).map_err(msg)?;
    let name = match (&o.model, &resumed) {
        (Some(m), _) => m.clone(),
        (None, Some(row)) if models.contains_key(&row.model) => row.model.clone(),
        (None, Some(row)) => {
            return Err(SetupError(format!(
                "conversation {} used model {}, which models.toml no longer defines; pass --model",
                row.id.0, row.model
            )));
        }
        (None, None) => cfg.default_model.clone(),
    };
    let mut model_cfg = models.get(&name).cloned().ok_or_else(|| {
        let known: Vec<&str> = models.keys().map(String::as_str).collect();
        SetupError(format!(
            "unknown model {name:?} (models.toml defines: {})",
            known.join(", ")
        ))
    })?;
    if let Some(n) = o.turn_budget {
        if model_cfg.provider == Provider::ClaudeCli {
            return Err(SetupError(format!(
                "the thinking budget can't be set for claude_cli model \"{name}\""
            )));
        }
        model_cfg.turn_budget = n;
    }
    let client = client_for(&model_cfg).map_err(msg)?;
    let prompt_path = o.config_dir.join(&cfg.system_prompt);
    let mut system_prompt = std::fs::read_to_string(&prompt_path)
        .map_err(|e| SetupError(format!("cannot read {}: {e}", prompt_path.display())))?;
    for rule in &cfg.prompt_rules {
        let rule_path = o.config_dir.join(rule);
        let text = std::fs::read_to_string(&rule_path)
            .map_err(|e| SetupError(format!("cannot read {}: {e}", rule_path.display())))?;
        system_prompt.push_str("\n\n");
        system_prompt.push_str(text.trim_end());
    }
    // Read now, so a missing file stops the run before it starts rather than at its first summary.
    let summary_prompt = if cfg.context.enabled {
        let path = o.config_dir.join(&cfg.context.summary_prompt);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| SetupError(format!("cannot read {}: {e}", path.display())))?;
        Some(text.trim_end().to_string())
    } else {
        None
    };
    let registry = Registry::checked(&cfg.tools).map_err(SetupError)?;
    let mode = o
        .permission
        .or(cfg.permission_mode)
        .unwrap_or(o.default_mode);

    let store = match early_store {
        Some(store) => store,
        None => open_store(&o.store_path)?,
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
