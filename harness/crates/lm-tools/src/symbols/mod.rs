//! A tree-sitter symbol index over a workspace: which functions, types and modules live where.

mod lang;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use ignore::WalkBuilder;
use tree_sitter::{Node, Parser};

use lang::{Holder, Lang};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_SIGNATURE_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Method,
    Struct,
    Enum,
    Trait,
    Class,
    Interface,
    Const,
    Type,
    Module,
}

impl SymbolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Struct => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Trait => "trait",
            SymbolKind::Class => "class",
            SymbolKind::Interface => "interface",
            SymbolKind::Const => "const",
            SymbolKind::Type => "type",
            SymbolKind::Module => "module",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Qualified: `Game::seat_copy` (Rust), `Class.method` (Python, C#, TypeScript).
    pub name: String,
    pub kind: SymbolKind,
    /// Workspace-relative, with `/` separators.
    pub path: String,
    /// 1-based, inclusive.
    pub start_line: usize,
    pub end_line: usize,
    /// The declaration's first line, trimmed, at most 200 chars.
    pub signature: String,
}

struct FileEntry {
    mtime: SystemTime,
    symbols: Vec<Symbol>,
}

#[derive(Default)]
pub struct SymbolIndex {
    files: BTreeMap<String, FileEntry>,
}

impl SymbolIndex {
    pub fn build(root: &Path) -> SymbolIndex {
        let mut idx = SymbolIndex::default();
        idx.refresh(root);
        idx
    }

    /// Re-parses files whose mtime changed, adds new ones and drops deleted ones.
    pub fn refresh(&mut self, root: &Path) {
        let mut seen: BTreeMap<String, FileEntry> = BTreeMap::new();
        let walker = WalkBuilder::new(root)
            .require_git(false)
            .filter_entry(|e| {
                let is_dir = e.file_type().is_some_and(|t| t.is_dir());
                !(is_dir && matches!(e.file_name().to_str(), Some("target" | "node_modules")))
            })
            .build();
        for entry in walker.filter_map(Result::ok) {
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let path = entry.path();
            let Some(lang) = path
                .extension()
                .and_then(|e| e.to_str())
                .and_then(Lang::from_extension)
            else {
                continue;
            };
            let Ok(meta) = entry.metadata() else { continue };
            if meta.len() > MAX_FILE_BYTES {
                continue;
            }
            let Ok(mtime) = meta.modified() else { continue };
            let rel = path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            if let Some(old) = self.files.remove(&rel)
                && old.mtime == mtime
            {
                seen.insert(rel, old);
                continue;
            }
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let Ok(src) = String::from_utf8(bytes) else {
                continue;
            };
            let symbols = parse_file(lang, &rel, &src);
            seen.insert(rel, FileEntry { mtime, symbols });
        }
        self.files = seen;
    }

    /// Symbols matching `query`: an exact qualified name, else the last segment equal to
    /// `query`, else a case-insensitive substring. Sorted by path, then line.
    pub fn find(&self, query: &str, kind: Option<SymbolKind>) -> Vec<&Symbol> {
        let all = || {
            self.files
                .values()
                .flat_map(|f| f.symbols.iter())
                .filter(|s| kind.is_none_or(|k| s.kind == k))
        };
        let lower = query.to_lowercase();
        let tiers: [&dyn Fn(&Symbol) -> bool; 3] = [
            &|s| s.name == query,
            &|s| last_segment(&s.name) == query,
            &|s| s.name.to_lowercase().contains(&lower),
        ];
        for tier in tiers {
            let mut hits: Vec<&Symbol> = all().filter(|s| tier(s)).collect();
            if !hits.is_empty() {
                hits.sort_by(|a, b| (&a.path, a.start_line).cmp(&(&b.path, b.start_line)));
                return hits;
            }
        }
        Vec::new()
    }
}

fn last_segment(name: &str) -> &str {
    name.rsplit(['.', ':']).next().unwrap_or(name)
}

fn parse_file(lang: Lang, rel: &str, src: &str) -> Vec<Symbol> {
    let mut parser = Parser::new();
    if parser.set_language(&lang.language()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(src, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let ctx = Ctx {
        lang,
        rel,
        src: src.as_bytes(),
    };
    walk(&ctx, tree.root_node(), "", None, &mut out);
    out
}

struct Ctx<'a> {
    lang: Lang,
    rel: &'a str,
    src: &'a [u8],
}

/// `prefix` is the qualified name of the enclosing scope (empty at top level);
/// `holder` says whether that scope is a module or a type.
fn walk(ctx: &Ctx, node: Node, prefix: &str, holder: Option<Holder>, out: &mut Vec<Symbol>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let Some(rule) = lang::rule(ctx.lang, child.kind()) else {
            walk(ctx, child, prefix, holder, out);
            continue;
        };
        let name = lang::name_of(ctx.lang, child, ctx.src);
        let qualified = name.as_ref().map(|n| {
            if prefix.is_empty() {
                n.clone()
            } else {
                format!("{prefix}{}{n}", ctx.lang.separator())
            }
        });
        if let (Some(kind), Some(q)) = (rule.emit, &qualified) {
            let kind = match (kind, holder) {
                (SymbolKind::Function, Some(Holder::Type)) => SymbolKind::Method,
                (k, _) => k,
            };
            out.push(make_symbol(ctx, child, q.clone(), kind));
        }
        if let (Some(h), Some(q)) = (rule.holder, &qualified)
            && let Some(body) = child
                .child_by_field_name("body")
                .or_else(|| find_body(child))
        {
            walk(ctx, body, q, Some(h), out);
        }
    }
}

/// Containers whose body is not a `body` field (C# declaration lists, TS class bodies).
fn find_body(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.children(&mut cursor).find(|c| {
        matches!(
            c.kind(),
            "declaration_list" | "class_body" | "enum_member_declaration_list"
        )
    })
}

fn make_symbol(ctx: &Ctx, node: Node, name: String, kind: SymbolKind) -> Symbol {
    // `export function f` is wrapped in an export statement; report the whole statement.
    let outer = match node.parent() {
        Some(p) if p.kind() == "export_statement" => p,
        _ => node,
    };
    let text = outer.utf8_text(ctx.src).unwrap_or("");
    let first = text.lines().next().unwrap_or("").trim();
    let signature: String = first.chars().take(MAX_SIGNATURE_CHARS).collect();
    Symbol {
        name,
        kind,
        path: ctx.rel.to_string(),
        start_line: outer.start_position().row + 1,
        end_line: outer.end_position().row + 1,
        signature,
    }
}
