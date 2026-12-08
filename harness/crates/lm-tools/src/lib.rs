//! Agent tools: the `Tool` trait, a registry, and workspace-confined file and search tools.

mod cap;
mod fs;
mod paths;
mod process;
mod run_tests;
mod search;
mod shell;
pub mod symbols;
mod web;

use std::path::{Path, PathBuf};
use std::time::Duration;

use lm_model::ToolSpec;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

pub use cap::cap;
pub use fs::numbered;
pub use paths::resolve_in_workspace;

/// The command a call would run, for an approval prompt: `shell`'s command, `run_tests`'s
/// command line, and every other tool's arguments as compact JSON. `Err` when the call would
/// refuse its arguments, so there is nothing to approve.
pub fn command_preview(tool: &str, args: &Value, workspace: &Path) -> Result<String, String> {
    match tool {
        "shell" => str_arg(args, "command"),
        "run_tests" => run_tests::preview(args, workspace),
        _ => Ok(args.to_string()),
    }
}

/// Everything a tool call may need from its host.
pub struct ToolCtx {
    pub workspace: PathBuf,
    pub cancel: CancellationToken,
    pub max_output_chars: usize,
    pub shell_timeout: Duration,
    pub searxng_url: String,
    /// Minimum time between two `web_search` requests.
    pub search_interval: Duration,
    /// Wait before the one retry of a failed `web_search`.
    pub search_retry_wait: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
    /// Machine-readable facts about the call; `Value::Null` unless the tool sets it.
    pub meta: Value,
}

impl ToolOutput {
    pub fn ok(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            meta: Value::Null,
        }
    }

    pub fn with_meta(mut self, meta: Value) -> Self {
        self.meta = meta;
        self
    }

    pub fn err(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: true,
            meta: Value::Null,
        }
    }
}

#[async_trait::async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;
    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput;
}

/// Tools in the order they were enabled.
pub struct Registry {
    tools: Vec<(String, Box<dyn Tool>)>,
}

/// Every built-in tool by name. Add new tools here.
fn builtin(name: &str) -> Option<Box<dyn Tool>> {
    Some(match name {
        "read_file" => Box::new(fs::ReadFile),
        "write_file" => Box::new(fs::WriteFile),
        "edit_file" => Box::new(fs::EditFile),
        "list_dir" => Box::new(fs::ListDir),
        "glob" => Box::new(search::Glob),
        "grep" => Box::new(search::Grep),
        "shell" => Box::new(shell::Shell),
        "run_tests" => Box::new(run_tests::RunTests),
        "web_search" => Box::new(web::WebSearch::new()),
        "web_fetch" => Box::new(web::WebFetch),
        "find_symbol" => Box::new(symbols::tools::FindSymbol::new()),
        "read_symbol" => Box::new(symbols::tools::ReadSymbol::new()),
        _ => return None,
    })
}

/// Every built-in tool name, in a stable order.
pub const BUILTIN_NAMES: [&str; 12] = [
    "read_file",
    "write_file",
    "edit_file",
    "list_dir",
    "glob",
    "grep",
    "shell",
    "run_tests",
    "web_search",
    "web_fetch",
    "find_symbol",
    "read_symbol",
];

impl Registry {
    /// Like `standard`, but an unknown name is an error naming every unknown name and the
    /// known ones. A typo (`read-file`) must not silently drop a tool from a benchmark run.
    pub fn checked(enabled: &[String]) -> Result<Registry, String> {
        let mut unknown: Vec<&str> = Vec::new();
        for name in enabled {
            if builtin(name).is_none() && !unknown.contains(&name.as_str()) {
                unknown.push(name);
            }
        }
        if unknown.is_empty() {
            return Ok(Registry::standard(enabled));
        }
        Err(format!(
            "unknown tool{} in harness.toml: {} (known tools: {})",
            if unknown.len() == 1 { "" } else { "s" },
            unknown
                .iter()
                .map(|n| format!("{n:?}"))
                .collect::<Vec<_>>()
                .join(", "),
            BUILTIN_NAMES.join(", ")
        ))
    }

    /// Names of the enabled tools, in order.
    pub fn names(&self) -> Vec<String> {
        self.tools.iter().map(|(n, _)| n.clone()).collect()
    }

    /// Builds a registry from the enabled names, in order. Unknown names are ignored;
    /// `checked` is the validating form.
    pub fn standard(enabled: &[String]) -> Registry {
        let mut tools: Vec<(String, Box<dyn Tool>)> = Vec::new();
        for name in enabled {
            if tools.iter().any(|(n, _)| n == name) {
                continue;
            }
            if let Some(t) = builtin(name) {
                tools.push((name.clone(), t));
            }
        }
        Registry { tools }
    }

    /// Adds a tool (keyed by its spec name) after the built-ins, for embedders with their own tools.
    pub fn with_tool(mut self, tool: Box<dyn Tool>) -> Registry {
        self.tools.push((tool.spec().name, tool));
        self
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|(_, t)| t.spec()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.as_ref())
    }
}

/// Argument helpers shared by the tools.
pub(crate) fn str_arg(args: &Value, key: &str) -> Result<String, String> {
    match args.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(format!("invalid argument `{key}`: expected a string")),
        None => Err(format!("missing required argument `{key}`")),
    }
}

pub(crate) fn opt_str_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("invalid argument `{key}`: expected a string")),
    }
}

pub(crate) fn opt_uint_arg(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(|n| Some(n as usize))
            .ok_or_else(|| format!("invalid argument `{key}`: expected a non-negative integer")),
    }
}
