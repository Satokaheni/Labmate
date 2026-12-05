//! Agent tools: the `Tool` trait, a registry, and workspace-confined file and search tools.

mod cap;
mod fs;
mod paths;
mod search;
mod shell;
mod web;

use std::path::PathBuf;
use std::time::Duration;

use lm_model::ToolSpec;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

pub use cap::cap;
pub use paths::resolve_in_workspace;

/// Everything a tool call may need from its host.
pub struct ToolCtx {
    pub workspace: PathBuf,
    pub cancel: CancellationToken,
    pub result_chars: usize,
    pub shell_timeout: Duration,
    pub searxng_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
}

impl ToolOutput {
    pub fn ok(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
        }
    }

    pub fn err(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: true,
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
        "web_search" => Box::new(web::WebSearch),
        "web_fetch" => Box::new(web::WebFetch),
        _ => return None,
    })
}

impl Registry {
    /// Builds a registry from the enabled names, in order. Unknown names are ignored;
    /// validating them is the caller's job.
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
