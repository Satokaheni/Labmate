use std::path::Path;

use ignore::WalkBuilder;
use ignore::overrides::{Override, OverrideBuilder};
use lm_model::ToolSpec;
use serde_json::{Value, json};

use crate::{Tool, ToolCtx, ToolOutput, cap, opt_str_arg, resolve_in_workspace, str_arg};

const MAX_GLOB_PATHS: usize = 500;
const MAX_GREP_MATCHES: usize = 200;
const MAX_GREP_FILE_BYTES: u64 = 10 * 1024 * 1024;

fn matcher(root: &Path, pattern: &str) -> Result<Override, String> {
    let mut b = OverrideBuilder::new(root);
    b.add(pattern)
        .map_err(|e| format!("invalid glob `{pattern}`: {e}"))?;
    b.build()
        .map_err(|e| format!("invalid glob `{pattern}`: {e}"))
}

fn walker(root: &Path) -> ignore::Walk {
    WalkBuilder::new(root).require_git(false).build()
}

fn relative(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

pub struct Glob;

#[async_trait::async_trait]
impl Tool for Glob {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "glob".into(),
            description: "Find workspace files by glob pattern (e.g. `**/*.rs`). Respects \
                          .gitignore. Returns sorted relative paths, at most 500."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Glob pattern, relative to the workspace root"}
                },
                "required": ["pattern"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let pattern = match str_arg(&args, "pattern") {
            Ok(p) => p,
            Err(e) => return ToolOutput::err(e),
        };
        let root = match resolve_in_workspace(&ctx.workspace, "") {
            Ok(r) => r,
            Err(e) => return ToolOutput::err(e),
        };
        let m = match matcher(&root, &pattern) {
            Ok(m) => m,
            Err(e) => return ToolOutput::err(e),
        };
        let chars = ctx.max_output_chars;
        let out = tokio::task::spawn_blocking(move || {
            let mut paths: Vec<String> = walker(&root)
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
                .filter(|e| m.matched(e.path(), false).is_whitelist())
                .map(|e| relative(&root, e.path()))
                .collect();
            paths.sort();
            let total = paths.len();
            paths.truncate(MAX_GLOB_PATHS);
            let mut s = paths.join("\n");
            if total > MAX_GLOB_PATHS {
                s.push_str(&format!(
                    "\n[truncated: showing {MAX_GLOB_PATHS} of {total} paths]"
                ));
            }
            s
        })
        .await;
        match out {
            Ok(s) => ToolOutput::ok(cap(&s, chars)),
            Err(e) => ToolOutput::err(format!("glob failed: {e}")),
        }
    }
}

pub struct Grep;

#[async_trait::async_trait]
impl Tool for Grep {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "grep".into(),
            description: "Search workspace files with a regex. Respects .gitignore and skips \
                          binary files. Returns `path:line:text`, at most 200 matches."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string", "description": "Regular expression"},
                    "path": {"type": "string", "description": "Subdirectory (or file) to search, relative to the workspace"},
                    "glob": {"type": "string", "description": "Only search files matching this glob, e.g. `*.rs`"}
                },
                "required": ["pattern"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let pattern = match str_arg(&args, "pattern") {
            Ok(p) => p,
            Err(e) => return ToolOutput::err(e),
        };
        let sub = match opt_str_arg(&args, "path") {
            Ok(p) => p.unwrap_or_default(),
            Err(e) => return ToolOutput::err(e),
        };
        let glob = match opt_str_arg(&args, "glob") {
            Ok(g) => g,
            Err(e) => return ToolOutput::err(e),
        };
        let re = match regex::Regex::new(&pattern) {
            Ok(r) => r,
            Err(e) => return ToolOutput::err(format!("invalid regex: {e}")),
        };
        let root = match resolve_in_workspace(&ctx.workspace, "") {
            Ok(r) => r,
            Err(e) => return ToolOutput::err(e),
        };
        let start = match resolve_in_workspace(&ctx.workspace, &sub) {
            Ok(r) => r,
            Err(e) => return ToolOutput::err(e),
        };
        let filter = match glob.as_deref().map(|g| matcher(&root, g)).transpose() {
            Ok(f) => f,
            Err(e) => return ToolOutput::err(e),
        };
        let chars = ctx.max_output_chars;
        let out = tokio::task::spawn_blocking(move || {
            let mut lines: Vec<String> = Vec::new();
            let mut truncated = false;
            'files: for entry in walker(&start).filter_map(Result::ok) {
                if !entry.file_type().is_some_and(|t| t.is_file()) {
                    continue;
                }
                if let Some(f) = &filter
                    && !f.matched(entry.path(), false).is_whitelist()
                {
                    continue;
                }
                if entry.metadata().is_ok_and(|m| m.len() > MAX_GREP_FILE_BYTES) {
                    continue;
                }
                let Ok(bytes) = std::fs::read(entry.path()) else {
                    continue;
                };
                if bytes.contains(&0) {
                    continue;
                }
                let Ok(text) = String::from_utf8(bytes) else {
                    continue;
                };
                let rel = relative(&root, entry.path());
                for (i, line) in text.lines().enumerate() {
                    if re.is_match(line) {
                        if lines.len() == MAX_GREP_MATCHES {
                            truncated = true;
                            break 'files;
                        }
                        lines.push(format!("{rel}:{}:{line}", i + 1));
                    }
                }
            }
            let mut s = lines.join("\n");
            if truncated {
                s.push_str(&format!(
                    "\n[results truncated at {MAX_GREP_MATCHES} matches; narrow the pattern, path or glob]"
                ));
            }
            s
        })
        .await;
        match out {
            Ok(s) => ToolOutput::ok(cap(&s, chars)),
            Err(e) => ToolOutput::err(format!("grep failed: {e}")),
        }
    }
}
