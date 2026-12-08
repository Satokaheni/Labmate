//! The task's own files, kept in view across context trims: the files the goal names, then the files the
//! run changed. At each trim pass the harness renders their current text from disk into a context note.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lm_tools::{ToolOutput, numbered};
use serde_json::Value;

use crate::guards::{file_hash, file_mentions, resolve_in_workspace, workspace_relative};

/// Starts the header line of each kept file in a note: "[kept file: {path}, {n} lines]".
pub const KEPT_HEADER: &str = "[kept file: ";

const NOTE_INTRO: &str = "Kept files: the harness keeps a current copy of each file below, as of this note. \
A file you edit after this note has changed; read it again before relying on it.";

#[derive(Default)]
pub struct KeptBlock {
    /// Note text to append; empty when no file is kept or listed.
    pub text: String,
    /// (workspace-relative path, chars of its numbered text) for each file whose text the block holds.
    pub kept: Vec<(String, usize)>,
    /// (path, chars) for each kept file listed by path only, over the budget.
    pub listed: Vec<(String, usize)>,
}

pub struct KeptFiles {
    workspace: PathBuf,
    named: Vec<String>,
    /// Most recent first.
    changed: Vec<String>,
    /// call id -> (path, file hash at the time of the read) for each whole read of a file.
    whole_reads: HashMap<String, (String, u64)>,
}

impl KeptFiles {
    /// Files the goal names that exist (as files) in the workspace now, in goal order.
    pub fn new(goal: &str, workspace: &Path) -> KeptFiles {
        let mut named: Vec<String> = Vec::new();
        for mention in file_mentions(goal) {
            let Some(full) = resolve_in_workspace(workspace, &mention) else {
                continue;
            };
            let Some(rel) = workspace_relative(workspace, &mention) else {
                continue;
            };
            if full.is_file() && !named.contains(&rel) {
                named.push(rel);
            }
        }
        KeptFiles {
            workspace: workspace.to_path_buf(),
            named,
            changed: Vec::new(),
            whole_reads: HashMap::new(),
        }
    }

    /// After each tool call. `shown` is the result as it entered history (after the cap).
    pub fn observe(
        &mut self,
        call_id: &str,
        name: &str,
        args: &Value,
        out: &ToolOutput,
        shown: &str,
    ) {
        let Some(rel) = args
            .get("path")
            .and_then(Value::as_str)
            .and_then(|p| workspace_relative(&self.workspace, p))
        else {
            return;
        };
        match name {
            "write_file" | "edit_file" => {
                if out.is_error || out.meta["changed"] != Value::Bool(true) {
                    return;
                }
                self.changed.retain(|p| *p != rel);
                self.changed.insert(0, rel);
            }
            "read_file" => {
                let full = self.workspace.join(&rel);
                let Ok(text) = std::fs::read_to_string(&full) else {
                    return;
                };
                if shown != numbered(&text, 1, usize::MAX) {
                    return;
                }
                if let Some(hash) = file_hash(&full) {
                    self.whole_reads.insert(call_id.to_string(), (rel, hash));
                }
            }
            _ => {}
        }
    }

    /// The kept paths: goal-named first, then changed files not already named, most recent first.
    pub fn paths(&self) -> Vec<String> {
        let mut out = self.named.clone();
        out.extend(
            self.changed
                .iter()
                .filter(|p| !self.named.contains(p))
                .cloned(),
        );
        out
    }

    /// Each kept path's current text from disk, in `paths()` order, within `budget_chars` (see `KeptBlock`).
    pub fn block(&self, recent: &[String], budget_chars: usize) -> KeptBlock {
        let mut kept = Vec::new();
        let mut listed = Vec::new();
        let mut sections: Vec<String> = Vec::new();
        let mut used = 0usize;
        for path in self.paths() {
            let full = self.workspace.join(&path);
            let Ok(text) = std::fs::read_to_string(&full) else {
                continue;
            };
            let hash = file_hash(&full);
            let read_recently = recent.iter().any(|id| {
                self.whole_reads
                    .get(id)
                    .is_some_and(|(p, h)| *p == path && Some(*h) == hash)
            });
            if read_recently {
                continue;
            }
            let body = numbered(&text, 1, usize::MAX);
            let chars = body.chars().count();
            if used + chars <= budget_chars {
                used += chars;
                sections.push(format!(
                    "{KEPT_HEADER}{path}, {} lines]\n{body}",
                    text.lines().count()
                ));
                kept.push((path, chars));
            } else {
                listed.push((path, chars));
            }
        }
        if kept.is_empty() && listed.is_empty() {
            return KeptBlock {
                text: String::new(),
                kept,
                listed,
            };
        }
        let mut text = String::from(NOTE_INTRO);
        for s in &sections {
            text.push('\n');
            text.push_str(s);
        }
        if !listed.is_empty() {
            let names: Vec<String> = listed
                .iter()
                .map(|(p, c)| format!("{p} ({c} chars)"))
                .collect();
            text.push_str(&format!(
                "\nNot kept (over the keep budget; read it when you need it): {}",
                names.join(", ")
            ));
        }
        KeptBlock { text, kept, listed }
    }
}
