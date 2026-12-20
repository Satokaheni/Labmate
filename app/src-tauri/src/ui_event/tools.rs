//! What a tool call looks like in a row: its label, its detail, the edit counts and the facts
//! its result reported. The label and detail words are the view's, not the model's.

use std::path::Path;

use lm_core::guards::workspace_relative;
use lm_core::permissions::shell_words;
use serde_json::Value;

use super::fields::{bool_of, clip, opt_i32, opt_u32, str_of, u32_of};
use super::{CallView, Facts};

/// The most arguments a call keeps.
pub const ARG_CAP: usize = 4000;
/// The most of a row's detail that a row shows (a shell command's first line included).
const DETAIL_CAP: usize = 200;

pub fn call_view(id: &str, name: &str, arguments: &str, workspace: &Path) -> CallView {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let (label, detail) = label_and_detail(name, &args, workspace);
    let (added, removed) = if name == "edit_file" {
        let (added, removed) =
            edit_counts(&str_of(&args, "old_string"), &str_of(&args, "new_string"));
        (Some(added), Some(removed))
    } else {
        (None, None)
    };
    CallView {
        id: id.to_string(),
        name: name.to_string(),
        label,
        detail,
        added,
        removed,
        arguments: clip(arguments, ARG_CAP),
    }
}

fn label_and_detail(name: &str, args: &Value, workspace: &Path) -> (String, String) {
    let path = || path_text(&str_of(args, "path"), workspace);
    let (label, detail) = match name {
        // A symbol read names the file when the call gives one, else the symbol.
        "read_symbol" => (
            "Read",
            match str_of(args, "path").as_str() {
                "" => str_of(args, "name"),
                _ => path(),
            },
        ),
        "read_file" => ("Read", path()),
        "write_file" => ("Wrote", path()),
        "edit_file" => ("Edited", path()),
        // A listing with no path lists the workspace.
        "list_dir" => (
            "Listed",
            match str_of(args, "path").as_str() {
                "" => ".".to_string(),
                _ => path(),
            },
        ),
        "find_symbol" => ("Searched", str_of(args, "name")),
        "glob" | "grep" => ("Searched", str_of(args, "pattern")),
        "shell" => ("Ran", shell_detail(&str_of(args, "command"))),
        "run_tests" => ("Ran tests", path()),
        "web_search" => ("Searched the web", str_of(args, "query")),
        "web_fetch" => ("Fetched", str_of(args, "url")),
        "finish" => ("Finish", String::new()),
        other => return (other.to_string(), String::new()),
    };
    (label.to_string(), clip(&detail, DETAIL_CAP))
}

/// A shell command's first non-blank line. When more non-blank lines follow, ` …` is added, so a
/// script does not look like a one-line command. The result is at most `DETAIL_CAP` characters.
fn shell_detail(command: &str) -> String {
    let mut lines = command.lines().filter(|line| !line.trim().is_empty());
    let first = lines.next().unwrap_or("");
    let more = lines.next().is_some();
    if more {
        format!("{} …", clip(first, DETAIL_CAP - 2))
    } else {
        clip(first, DETAIL_CAP)
    }
}

/// A path inside the workspace is shown relative to it, the workspace itself as `.`. Any other
/// path is shown as written. Models often pass absolute paths.
pub fn path_text(path: &str, workspace: &Path) -> String {
    if path.is_empty() || workspace.as_os_str().is_empty() {
        return path.to_string();
    }
    match workspace_relative(workspace, path) {
        Some(rel) if rel.is_empty() => ".".to_string(),
        Some(rel) => rel,
        None => path.to_string(),
    }
}

/// The changed lines of an edit: the lines both strings share at the start and the end are
/// dropped, and what is left on each side is counted. `(added, removed)`.
pub fn edit_counts(old: &str, new: &str) -> (u32, u32) {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a_rest, b_rest) = (&a[head..], &b[head..]);
    let tail = a_rest
        .iter()
        .rev()
        .zip(b_rest.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let added = b_rest.len() - tail;
    let removed = a_rest.len() - tail;
    (
        u32::try_from(added).unwrap_or(u32::MAX),
        u32::try_from(removed).unwrap_or(u32::MAX),
    )
}

/// What "Always allow" would cover: the tool's name, or for a shell command the distinct first
/// words of its commands. `None` for a shell line that cannot be checked by its first words.
pub fn covers(tool: &str, command: &str) -> Option<String> {
    if tool != "shell" {
        return Some(tool.to_string());
    }
    let mut distinct: Vec<String> = Vec::new();
    for word in shell_words(command)? {
        if !distinct.contains(&word) {
            distinct.push(word);
        }
    }
    Some(distinct.join(", "))
}

/// What the harness writes as the result of a call it cut off at the run's deadline. That result
/// has no metadata, but the call did run.
const DEADLINE_RESULT: &str = "interrupted: the run deadline passed";

/// What the loop writes when a stop cuts off a tool that didn't end within the grace time (a
/// search that never looks at its cancel). It has no metadata, and the tool did run.
const CANCEL_RESULT: &str = "interrupted: the run was cancelled";

/// What the harness's command runner writes when the process started but waiting for it failed.
/// That error has no metadata either, and the command did run.
const WAIT_FAILED: &str = "failed waiting for command: ";

/// The numbers a tool reported in its result metadata, read only for the tools that report them.
/// `None` when the harness gave no metadata: the call was refused, cancelled while its question
/// was open, had bad arguments or named no tool, so it never ran. The one exception is a call cut
/// off by the run's deadline or by a stop, or one whose process started but could not be waited on: neither
/// has metadata, and both ran.
pub fn facts(name: &str, meta: &Value, is_error: bool, content: &str) -> Option<Facts> {
    if meta.is_null() {
        let ran =
            content == DEADLINE_RESULT || content == CANCEL_RESULT || content.contains(WAIT_FAILED);
        return (is_error && ran).then(Facts::default);
    }
    let mut facts = Facts::default();
    match name {
        "shell" => {
            facts.exit_code = opt_i32(meta, "exit_code");
            facts.timed_out = bool_of(meta, "timed_out");
        }
        "run_tests" => {
            facts.exit_code = opt_i32(meta, "exit_code");
            facts.timed_out = bool_of(meta, "timed_out");
            facts.tests_total = opt_u32(meta, "total");
            if meta.get("failed").is_some() || meta.get("errors").is_some() {
                facts.tests_failed =
                    Some(u32_of(meta, "failed").saturating_add(u32_of(meta, "errors")));
            }
        }
        "web_search" => facts.results = opt_u32(meta, "results"),
        _ => {}
    }
    Some(facts)
}
