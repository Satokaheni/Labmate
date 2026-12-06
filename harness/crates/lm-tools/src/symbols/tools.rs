//! The `find_symbol` and `read_symbol` tools, over one `SymbolIndex` shared per process.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use lm_model::ToolSpec;
use serde_json::{Value, json};

use super::{Symbol, SymbolIndex, SymbolKind};
use crate::{Tool, ToolCtx, ToolOutput, cap, opt_str_arg, resolve_in_workspace, str_arg};

const MAX_LISTED: usize = 30;

/// The index and the workspace root it was built for.
type Shared = Arc<Mutex<Option<(PathBuf, SymbolIndex)>>>;

fn shared() -> Shared {
    static INDEX: OnceLock<Shared> = OnceLock::new();
    INDEX.get_or_init(Shared::default).clone()
}

/// Builds or refreshes the index for `root` (rebuilding if the root changed), then runs `f`
/// on it. All of it is blocking work, so it runs off the async threads.
async fn with_index<R: Send + 'static>(
    index: &Shared,
    root: &Path,
    f: impl FnOnce(&SymbolIndex) -> R + Send + 'static,
) -> Result<R, String> {
    let index = index.clone();
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut guard = index.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some((r, idx)) if *r == root => idx.refresh(&root),
            _ => *guard = Some((root.clone(), SymbolIndex::build(&root))),
        }
        let (_, idx) = guard.as_ref().expect("index was just built");
        f(idx)
    })
    .await
    .map_err(|e| format!("symbol index failed: {e}"))
}

fn kind_list() -> String {
    SymbolKind::ALL
        .iter()
        .map(|k| k.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct FindSymbol {
    index: Shared,
}

impl FindSymbol {
    pub fn new() -> Self {
        Self { index: shared() }
    }
}

impl Default for FindSymbol {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl Tool for FindSymbol {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "find_symbol".into(),
            description: "Find where a function, method, type or class is defined, by name, \
                          across Rust, Python, C# and TypeScript files."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Symbol name, or a qualified name such as Game::seat_copy or Game.seat_copy"},
                    "kind": {"type": "string", "description": format!("Only this kind of symbol: {}", kind_list())}
                },
                "required": ["name"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let name = match str_arg(&args, "name") {
            Ok(n) => n,
            Err(e) => return ToolOutput::err(e),
        };
        let kind = match opt_str_arg(&args, "kind") {
            Ok(None) => None,
            Ok(Some(k)) => match SymbolKind::parse(&k) {
                Some(kind) => Some(kind),
                None => {
                    return ToolOutput::err(format!(
                        "unknown kind {k:?}; valid kinds: {}",
                        kind_list()
                    ));
                }
            },
            Err(e) => return ToolOutput::err(e),
        };
        let query = name.clone();
        let found = with_index(&self.index, &ctx.workspace, move |idx| {
            let (hits, looser) = idx.find_with_looser(&query, kind);
            (hits.into_iter().cloned().collect::<Vec<Symbol>>(), looser)
        })
        .await;
        let (hits, looser) = match found {
            Ok(f) => f,
            Err(e) => return ToolOutput::err(e),
        };
        if hits.is_empty() {
            return ToolOutput::ok(format!("no symbol matches {name}"));
        }
        let mut lines: Vec<String> = hits
            .iter()
            .take(MAX_LISTED)
            .map(|s| {
                format!(
                    "{}:{}-{}  {}  {}  {}",
                    s.path,
                    s.start_line,
                    s.end_line,
                    s.kind.as_str(),
                    s.name,
                    s.signature
                )
            })
            .collect();
        if hits.len() > MAX_LISTED {
            lines.push(format!(
                "… and {} more; pass a qualified name or a kind",
                hits.len() - MAX_LISTED
            ));
        }
        // A qualified query can't be narrowed by qualifying it.
        let qualified = name.contains("::") || name.contains('.');
        if looser && !qualified {
            lines.push(format!(
                "(other symbols also contain {name:?}; pass a qualified name to narrow)"
            ));
        }
        ToolOutput::ok(cap(&lines.join("\n"), ctx.max_output_chars))
    }
}

pub struct ReadSymbol {
    index: Shared,
}

impl ReadSymbol {
    pub fn new() -> Self {
        Self { index: shared() }
    }
}

impl Default for ReadSymbol {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl Tool for ReadSymbol {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read_symbol".into(),
            description: "Read the full source of one symbol by name.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Symbol name, or a qualified name such as Game::seat_copy"},
                    "path": {"type": "string", "description": "The file to look in, relative to the workspace or absolute; needed when several symbols share the name"}
                },
                "required": ["name"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let name = match str_arg(&args, "name") {
            Ok(n) => n,
            Err(e) => return ToolOutput::err(e),
        };
        let path = match opt_str_arg(&args, "path") {
            Ok(None) => None,
            // `\` too: a Windows-style relative path works on every platform.
            Ok(Some(p)) => match index_path(&ctx.workspace, &p.replace('\\', "/")) {
                Ok(rel) => Some(rel).filter(|r| !r.is_empty()),
                Err(e) => return ToolOutput::err(e),
            },
            Err(e) => return ToolOutput::err(e),
        };
        let query = name.clone();
        let path_filter = path.clone();
        let found = with_index(&self.index, &ctx.workspace, move |idx| {
            let (hits, substring) = idx.find_in_file(&query, path_filter.as_deref());
            (
                hits.into_iter().cloned().collect::<Vec<Symbol>>(),
                substring,
            )
        })
        .await;
        let (hits, substring) = match found {
            Ok(h) => h,
            Err(e) => return ToolOutput::err(e),
        };
        let sym = match (hits.as_slice(), &path) {
            ([], Some(p)) => return ToolOutput::err(format!("no symbol named {name} in {p}")),
            ([], None) => return ToolOutput::err(format!("no symbol matches {name}")),
            ([one], _) => one,
            (many, _) => {
                let list: Vec<String> = many
                    .iter()
                    .take(MAX_LISTED)
                    .map(|s| format!("{}:{}  {}", s.path, s.start_line, s.name))
                    .collect();
                return ToolOutput::err(format!(
                    "{} symbols match {name}; pass `path` to choose one:\n{}",
                    many.len(),
                    list.join("\n")
                ));
            }
        };
        let resolved = match resolve_in_workspace(&ctx.workspace, &sym.path) {
            Ok(p) => p,
            Err(e) => return ToolOutput::err(e),
        };
        let text = match std::fs::read(&resolved)
            .map_err(|e| format!("cannot read file: {e}"))
            .and_then(|b| String::from_utf8(b).map_err(|_| "not a UTF-8 text file".to_string()))
        {
            Ok(t) => t,
            Err(e) => return ToolOutput::err(e),
        };
        let numbered: Vec<String> = text
            .lines()
            .enumerate()
            .skip(sym.start_line - 1)
            .take(sym.end_line - sym.start_line + 1)
            .map(|(i, l)| format!("{:>6}\t{l}", i + 1))
            .collect();
        let mut content = numbered.join("\n");
        if substring {
            content = format!("closest match: {}\n{content}", sym.name);
        }
        ToolOutput::ok(cap(&content, ctx.max_output_chars)).with_meta(json!({
            "path": sym.path,
            "start": sym.start_line,
            "end": sym.end_line,
        }))
    }
}

/// `p` (relative to the workspace, or absolute inside it) as the index spells paths:
/// workspace-relative, with `/` separators.
fn index_path(ws: &Path, p: &str) -> Result<String, String> {
    let resolved = resolve_in_workspace(ws, p)?;
    let root = ws
        .canonicalize()
        .map_err(|e| format!("workspace {} is not accessible: {e}", ws.display()))?;
    let rel = resolved.strip_prefix(&root).unwrap_or(&resolved);
    Ok(rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/"))
}
