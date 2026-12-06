//! Per-language tables: file extensions, which node kinds are symbols, and how names are read.

use tree_sitter::Node;

use super::SymbolKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Python,
    CSharp,
    TypeScript,
    Tsx,
}

impl Lang {
    pub fn from_extension(ext: &str) -> Option<Lang> {
        Some(match ext {
            "rs" => Lang::Rust,
            "py" => Lang::Python,
            "cs" => Lang::CSharp,
            "ts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            _ => return None,
        })
    }

    pub fn language(self) -> tree_sitter::Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        }
    }

    /// Joins a container's name and a member's name.
    pub fn separator(self) -> &'static str {
        match self {
            Lang::Rust => "::",
            _ => ".",
        }
    }
}

/// What a node kind is: a symbol of some kind, and/or a scope whose body holds more symbols.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub emit: Option<SymbolKind>,
    pub holder: Option<Holder>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// A module: functions inside stay `Function`.
    Module,
    /// A type, impl or trait: functions inside are `Method`.
    Type,
}

fn sym(kind: SymbolKind) -> Option<Rule> {
    Some(Rule {
        emit: Some(kind),
        holder: None,
    })
}

fn scope(kind: Option<SymbolKind>, holder: Holder) -> Option<Rule> {
    Some(Rule {
        emit: kind,
        holder: Some(holder),
    })
}

/// The rule for a node kind, or `None` when the node is not a symbol (its children are still
/// searched). Function bodies are never searched: only their own declaration is a symbol.
pub fn rule(lang: Lang, kind: &str) -> Option<Rule> {
    use SymbolKind as K;
    match lang {
        Lang::Rust => match kind {
            "function_item" | "function_signature_item" => sym(K::Function),
            "struct_item" | "union_item" => sym(K::Struct),
            "enum_item" => sym(K::Enum),
            "trait_item" => scope(Some(K::Trait), Holder::Type),
            "impl_item" => scope(None, Holder::Type),
            "const_item" | "static_item" => sym(K::Const),
            "type_item" => sym(K::Type),
            "mod_item" => scope(Some(K::Module), Holder::Module),
            _ => None,
        },
        Lang::Python => match kind {
            "function_definition" => sym(K::Function),
            "class_definition" => scope(Some(K::Class), Holder::Type),
            _ => None,
        },
        Lang::CSharp => match kind {
            "class_declaration" | "record_declaration" => scope(Some(K::Class), Holder::Type),
            "struct_declaration" | "record_struct_declaration" => {
                scope(Some(K::Struct), Holder::Type)
            }
            "interface_declaration" => scope(Some(K::Interface), Holder::Type),
            "enum_declaration" => sym(K::Enum),
            "method_declaration" | "constructor_declaration" => sym(K::Method),
            _ => None,
        },
        Lang::TypeScript | Lang::Tsx => match kind {
            "function_declaration" | "generator_function_declaration" => sym(K::Function),
            "class_declaration" | "abstract_class_declaration" => {
                scope(Some(K::Class), Holder::Type)
            }
            "interface_declaration" => sym(K::Interface),
            "method_definition" => sym(K::Method),
            "type_alias_declaration" => sym(K::Type),
            "enum_declaration" => sym(K::Enum),
            "internal_module" => scope(Some(K::Module), Holder::Module),
            _ => None,
        },
    }
}

fn text<'a>(node: Node, src: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(src).ok()
}

fn field_text(node: Node, field: &str, src: &[u8]) -> Option<String> {
    text(node.child_by_field_name(field)?, src).map(str::to_string)
}

/// The unqualified name of a symbol or scope node.
pub fn name_of(lang: Lang, node: Node, src: &[u8]) -> Option<String> {
    if lang == Lang::Rust && node.kind() == "impl_item" {
        return rust_impl_type(node.child_by_field_name("type")?, src);
    }
    field_text(node, "name", src).filter(|n| !n.is_empty())
}

/// The type an `impl` is for, without generic arguments or references:
/// `impl<T> Trait for Game<T>` gives `Game`.
fn rust_impl_type(node: Node, src: &[u8]) -> Option<String> {
    match node.kind() {
        "generic_type" => rust_impl_type(node.child_by_field_name("type")?, src),
        "reference_type" => rust_impl_type(node.child_by_field_name("type")?, src),
        _ => text(node, src).map(|t| t.split('<').next().unwrap_or(t).trim().to_string()),
    }
}

/// Node kinds whose bodies hold no symbols of their own (closures: names inside them are
/// local and cannot be qualified).
pub fn is_opaque(lang: Lang, kind: &str) -> bool {
    matches!(lang, Lang::TypeScript | Lang::Tsx)
        && matches!(
            kind,
            "arrow_function" | "function_expression" | "generator_function"
        )
}

/// Kinds that annotate a declaration and are not part of its signature line.
pub fn is_prefix_kind(kind: &str) -> bool {
    matches!(kind, "attribute_list" | "decorator" | "attribute_item")
}

/// Whether a sibling right before a declaration is part of it: an attribute or decorator, or
/// a Rust `///` doc comment.
pub fn is_attached_prefix(lang: Lang, node: Node, src: &[u8]) -> bool {
    if is_prefix_kind(node.kind()) {
        return true;
    }
    lang == Lang::Rust
        && node.kind() == "line_comment"
        && text(node, src).is_some_and(|t| t.starts_with("///") && !t.starts_with("////"))
}
