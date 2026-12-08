use lm_model::ToolSpec;
use serde_json::{Value, json};

use crate::{
    Tool, ToolCtx, ToolOutput, cap, opt_str_arg, opt_uint_arg, resolve_in_workspace, str_arg,
};

fn resolve(ctx: &ToolCtx, path: &str) -> Result<std::path::PathBuf, ToolOutput> {
    resolve_in_workspace(&ctx.workspace, path).map_err(ToolOutput::err)
}

fn read_text(path: &std::path::Path) -> Result<String, ToolOutput> {
    let bytes =
        std::fs::read(path).map_err(|e| ToolOutput::err(format!("cannot read file: {e}")))?;
    String::from_utf8(bytes).map_err(|_| ToolOutput::err("not a UTF-8 text file"))
}

macro_rules! try_out {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(o) => return o,
        }
    };
}

fn arg<T>(r: Result<T, String>) -> Result<T, ToolOutput> {
    r.map_err(ToolOutput::err)
}

/// Lines `offset..offset+limit` (1-based) as "{:>6}\t{line}", joined by "\n".
pub fn numbered(text: &str, offset: usize, limit: usize) -> String {
    text.lines()
        .enumerate()
        .skip(offset.max(1) - 1)
        .take(limit)
        .map(|(i, l)| format!("{:>6}\t{l}", i + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

pub struct ReadFile;

#[async_trait::async_trait]
impl Tool for ReadFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read_file".into(),
            description: "Read a UTF-8 text file in the workspace, with 1-based line numbers. \
                          Use offset (1-based start line) and limit (max lines) for large files."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File path, relative to the workspace"},
                    "offset": {"type": "integer", "description": "1-based line to start from"},
                    "limit": {"type": "integer", "description": "Maximum number of lines"}
                },
                "required": ["path"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let path = try_out!(arg(str_arg(&args, "path")));
        let offset = try_out!(arg(opt_uint_arg(&args, "offset")))
            .unwrap_or(1)
            .max(1);
        let limit = try_out!(arg(opt_uint_arg(&args, "limit"))).unwrap_or(usize::MAX);
        let resolved = try_out!(resolve(ctx, &path));
        let text = try_out!(read_text(&resolved));
        ToolOutput::ok(cap(&numbered(&text, offset, limit), ctx.max_output_chars))
    }
}

pub struct WriteFile;

#[async_trait::async_trait]
impl Tool for WriteFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_file".into(),
            description: "Write a file in the workspace, creating parent directories and \
                          replacing any existing content. The file is read back to confirm."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File path, relative to the workspace"},
                    "content": {"type": "string", "description": "Full file content"}
                },
                "required": ["path", "content"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let path = try_out!(arg(str_arg(&args, "path")));
        let content = try_out!(arg(str_arg(&args, "content")));
        let resolved = try_out!(resolve(ctx, &path));
        if let Some(parent) = resolved.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return ToolOutput::err(format!("cannot create parent directories: {e}"));
        }
        if std::fs::read(&resolved).is_ok_and(|old| old == content.as_bytes()) {
            return ToolOutput::ok(format!("unchanged: {path} already has this content"))
                .with_meta(json!({"changed": false}));
        }
        if let Err(e) = std::fs::write(&resolved, content.as_bytes()) {
            return ToolOutput::err(format!("cannot write file: {e}"));
        }
        match std::fs::read(&resolved) {
            Ok(back) if back == content.as_bytes() => {
                ToolOutput::ok(format!("wrote {} bytes to {path}", content.len()))
                    .with_meta(json!({"changed": true}))
            }
            Ok(_) => {
                ToolOutput::err("read-back mismatch: file content differs from what was written")
            }
            Err(e) => ToolOutput::err(format!("read-back failed: {e}")),
        }
    }
}

pub struct EditFile;

#[async_trait::async_trait]
impl Tool for EditFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "edit_file".into(),
            description: "Replace one exact occurrence of old_string with new_string in a \
                          workspace file. old_string must match exactly once."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "File path, relative to the workspace"},
                    "old_string": {"type": "string", "description": "Exact text to replace (must be unique)"},
                    "new_string": {"type": "string", "description": "Replacement text"}
                },
                "required": ["path", "old_string", "new_string"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let path = try_out!(arg(str_arg(&args, "path")));
        let old = try_out!(arg(str_arg(&args, "old_string")));
        let new = try_out!(arg(str_arg(&args, "new_string")));
        if old.is_empty() {
            return ToolOutput::err("invalid argument `old_string`: must not be empty");
        }
        if old == new {
            return ToolOutput::err("old_string and new_string are identical; nothing to change");
        }
        let resolved = try_out!(resolve(ctx, &path));
        let text = try_out!(read_text(&resolved));
        match text.matches(&old).count() {
            0 => ToolOutput::err("old_string not found"),
            1 => {
                let updated = text.replacen(&old, &new, 1);
                if let Err(e) = std::fs::write(&resolved, updated) {
                    return ToolOutput::err(format!("cannot write file: {e}"));
                }
                ToolOutput::ok(format!(
                    "replaced 1 occurrence in {path} ({} chars -> {} chars)",
                    old.chars().count(),
                    new.chars().count()
                ))
                .with_meta(json!({"changed": true}))
            }
            n => ToolOutput::err(format!("old_string matches {n} times; make it unique")),
        }
    }
}

pub struct ListDir;

#[async_trait::async_trait]
impl Tool for ListDir {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_dir".into(),
            description: "List a workspace directory (default: the workspace root). \
                          Directories end with a trailing slash."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Directory path, relative to the workspace"}
                }
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let path = try_out!(arg(opt_str_arg(&args, "path"))).unwrap_or_default();
        let resolved = try_out!(resolve(ctx, &path));
        let rd = match std::fs::read_dir(&resolved) {
            Ok(rd) => rd,
            Err(e) => return ToolOutput::err(format!("cannot list directory: {e}")),
        };
        let mut names: Vec<String> = rd
            .filter_map(Result::ok)
            .map(|e| {
                let mut n = e.file_name().to_string_lossy().into_owned();
                if e.path().is_dir() {
                    n.push('/');
                }
                n
            })
            .collect();
        names.sort();
        ToolOutput::ok(cap(&names.join("\n"), ctx.max_output_chars))
    }
}
