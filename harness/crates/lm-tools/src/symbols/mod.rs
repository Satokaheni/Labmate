//! A tree-sitter symbol index over a workspace: which functions, types and modules live where.

mod lang;
pub mod tools;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use ignore::WalkBuilder;
use tree_sitter::{Node, Parser};

use lang::{Holder, Lang};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_SIGNATURE_CHARS: usize = 200;
/// How deep `walk` recurses. Symbols nest far less deeply than this; past it, the tree is a deep
/// expression, and walking it could overflow the stack.
const MAX_WALK_DEPTH: usize = 256;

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
    /// Every kind, in the order the tools list them.
    pub const ALL: [SymbolKind; 10] = [
        SymbolKind::Function,
        SymbolKind::Method,
        SymbolKind::Struct,
        SymbolKind::Enum,
        SymbolKind::Trait,
        SymbolKind::Class,
        SymbolKind::Interface,
        SymbolKind::Const,
        SymbolKind::Type,
        SymbolKind::Module,
    ];

    /// The inverse of `as_str`.
    pub fn parse(s: &str) -> Option<SymbolKind> {
        SymbolKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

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
    /// `query`, else a case-insensitive substring. `::` and `.` are the same separator.
    /// A blank query matches nothing. Sorted by path, then line.
    pub fn find(&self, query: &str, kind: Option<SymbolKind>) -> Vec<&Symbol> {
        self.find_tiered_from(query, kind, None, 0).0
    }

    /// Like `find`, but when `path` (a workspace-relative file) is given, only its symbols take
    /// part in the tiers. Also says whether the hits are only substring matches.
    pub fn find_in_file(&self, query: &str, path: Option<&str>) -> (Vec<&Symbol>, bool) {
        let (hits, tier) = self.find_tiered_from(query, None, path, 0);
        (hits, tier == Some(2))
    }

    /// Like `find`, plus whether the match was exact while looser (substring) matches exist.
    pub fn find_with_looser(&self, query: &str, kind: Option<SymbolKind>) -> (Vec<&Symbol>, bool) {
        let (hits, tier) = self.find_tiered_from(query, kind, None, 0);
        let looser = matches!(tier, Some(0 | 1))
            && self.find_tiered_from(query, kind, None, 2).0.len() > hits.len();
        (hits, looser)
    }

    fn find_tiered_from(
        &self,
        query: &str,
        kind: Option<SymbolKind>,
        path: Option<&str>,
        first_tier: usize,
    ) -> (Vec<&Symbol>, Option<usize>) {
        let query = normalize(query.trim());
        if query.is_empty() {
            return (Vec::new(), None);
        }
        let lower = query.to_lowercase();
        let all = || {
            self.files
                .values()
                .flat_map(|f| f.symbols.iter())
                .filter(|s| kind.is_none_or(|k| s.kind == k))
                .filter(|s| path.is_none_or(|p| s.path == p))
        };
        let tiers: [&dyn Fn(&Symbol) -> bool; 3] = [
            &|s| normalize(&s.name) == query,
            &|s| last_segment(&s.name) == query,
            &|s| normalize(&s.name).to_lowercase().contains(&lower),
        ];
        for (i, tier) in tiers.iter().enumerate().skip(first_tier) {
            let mut hits: Vec<&Symbol> = all().filter(|s| tier(s)).collect();
            if !hits.is_empty() {
                hits.sort_by(|a, b| (&a.path, a.start_line).cmp(&(&b.path, b.start_line)));
                return (hits, Some(i));
            }
        }
        (Vec::new(), None)
    }
}

/// `Game::seat_copy` and `Game.seat_copy` are the same name.
fn normalize(name: &str) -> String {
    name.replace("::", ".")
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
    walk(&ctx, tree.root_node(), "", None, 0, &mut out);
    out
}

struct Ctx<'a> {
    lang: Lang,
    rel: &'a str,
    src: &'a [u8],
}

/// `prefix` is the qualified name of the enclosing scope (empty at top level);
/// `holder` says whether that scope is a module or a type. Nothing below `MAX_WALK_DEPTH` is
/// searched.
fn walk(
    ctx: &Ctx,
    node: Node,
    prefix: &str,
    holder: Option<Holder>,
    depth: usize,
    out: &mut Vec<Symbol>,
) {
    if depth > MAX_WALK_DEPTH {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let Some(rule) = lang::rule(ctx.lang, child.kind()) else {
            if lang::is_opaque(ctx.lang, child.kind()) {
                continue;
            }
            walk(ctx, child, prefix, holder, depth + 1, out);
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
            walk(ctx, body, q, Some(h), depth + 1, out);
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
    // `export function f` and a decorated Python def are wrapped; report the whole wrapper.
    let outer = match node.parent() {
        Some(p) if matches!(p.kind(), "export_statement" | "decorated_definition") => p,
        _ => node,
    };
    // Directly preceding attributes, decorators and doc comments belong to the span.
    let mut start_row = outer.start_position().row;
    let mut prev = outer.prev_sibling();
    while let Some(p) = prev {
        let attached =
            p.end_position().row + 1 >= start_row && lang::is_attached_prefix(ctx.lang, p, ctx.src);
        if !attached {
            break;
        }
        start_row = p.start_position().row;
        prev = p.prev_sibling();
    }
    // The signature skips attribute lists and decorators that are children of the declaration.
    let sig_from = {
        let mut cursor = outer.walk();
        outer
            .children(&mut cursor)
            .find(|c| !lang::is_prefix_kind(c.kind()))
            .map_or(outer.start_byte(), |c| c.start_byte())
    };
    let text = std::str::from_utf8(&ctx.src[sig_from..outer.end_byte()]).unwrap_or("");
    let first = text.lines().next().unwrap_or("").trim();
    let signature: String = first.chars().take(MAX_SIGNATURE_CHARS).collect();
    Symbol {
        name,
        kind,
        path: ctx.rel.to_string(),
        start_line: start_row + 1,
        end_line: outer.end_position().row + 1,
        signature,
    }
}
