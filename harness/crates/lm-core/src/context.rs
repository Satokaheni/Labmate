//! Keeping the prompt under the model's context window: a size estimate, a trim of old tool
//! results that needs no model call, the history edit behind the model-written summary, and the
//! facts the harness note carries forward.

use std::collections::{HashMap, HashSet};

use lm_model::{Message, ToolSpec};
use lm_tools::ToolOutput;
use serde_json::Value;

use crate::guards::normalize_url;

/// Starts the text that replaces a dropped tool result or tool-call argument.
pub const STUB_PREFIX: &str = "[dropped to save context:";
/// Starts every harness note.
pub const NOTE_PREFIX: &str = "[context note]";
/// What an earlier note's text becomes once a later note replaces it.
pub const SUPERSEDED: &str = "[superseded by a later context note]";
/// Starts the summary that stage 2 appends to the goal message.
pub const SUMMARY_LABEL: &str = "[summary of earlier work, written by the model]";
/// Starts every placeholder result: the agent's answer to a call that never ran. Trim never
/// masks one, and a blocked answer doesn't list it as work done.
pub const NOT_RUN: &str = "not run:";
/// Tokens per char before the first response says otherwise: conservative for JSON and code.
const DEFAULT_RATIO: f64 = 0.34;
/// Tool-call argument strings longer than this are dropped from older assistant messages.
const BIG_ARG_CHARS: usize = 500;
/// Characters of the arguments shown in a stub.
const STUB_ARG_CHARS: usize = 80;
/// Sources listed in a note, so the note itself stays small.
const MAX_NOTE_SOURCES: usize = 20;

/// The model's room, as the agent gets it from `models.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub context_window: u32,
    pub max_tokens: u32,
    /// Token budget for the stage 2 summary call.
    pub summary_budget: u32,
}

impl Limits {
    /// Prompt room: the window minus the space kept for the reply.
    pub fn prompt_room(&self) -> u64 {
        u64::from(self.context_window.saturating_sub(self.max_tokens))
    }
}

/// Characters of the request the model will see: every message and the tool specs, as JSON.
/// Assistant reasoning is left out: clients do not send it back.
pub fn request_chars(messages: &[Message], tools: &[ToolSpec]) -> usize {
    use std::borrow::Cow;
    let sent: Vec<Cow<Message>> = messages
        .iter()
        .map(|m| match m {
            Message::Assistant {
                text,
                reasoning: Some(_),
                tool_calls,
            } => Cow::Owned(Message::Assistant {
                text: text.clone(),
                reasoning: None,
                tool_calls: tool_calls.clone(),
            }),
            other => Cow::Borrowed(other),
        })
        .collect();
    let json_chars = |s: Result<String, serde_json::Error>| s.map_or(0, |s| s.chars().count());
    json_chars(serde_json::to_string(&sent)) + json_chars(serde_json::to_string(tools))
}

/// Turns request size into prompt tokens, calibrated by what the server last reported.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimator {
    /// Tokens per char of the last calibrating request.
    ratio: f64,
    last: Option<(usize, u64)>,
}

impl Default for Estimator {
    fn default() -> Self {
        Estimator {
            ratio: DEFAULT_RATIO,
            last: None,
        }
    }
}

impl Estimator {
    pub fn new() -> Estimator {
        Estimator::default()
    }

    /// Records that a request of `request_chars` cost `prompt_tokens`. A report of 0 tokens
    /// (a server that sends no usage) changes nothing.
    pub fn calibrate(&mut self, request_chars: usize, prompt_tokens: u64) {
        if prompt_tokens == 0 || request_chars == 0 {
            return;
        }
        self.ratio = prompt_tokens as f64 / request_chars as f64;
        self.last = Some((request_chars, prompt_tokens));
    }

    /// The last reported tokens plus the growth since, at the last ratio. After a request that
    /// got smaller, or before any report, the whole request at the ratio.
    pub fn estimate(&self, request_chars: usize) -> u64 {
        match self.last {
            Some((chars, tokens)) if request_chars >= chars => {
                tokens + ((request_chars - chars) as f64 * self.ratio).round() as u64
            }
            _ => (request_chars as f64 * self.ratio).round() as u64,
        }
    }
}

impl Estimator {
    /// Tokens `chars` characters cost at the current ratio, rounded.
    pub fn tokens_for(&self, chars: usize) -> u64 {
        (chars as f64 * self.ratio).round() as u64
    }

    /// Characters `tokens` tokens hold at the current ratio, rounded down.
    pub fn chars_for(&self, tokens: u64) -> usize {
        (tokens as f64 / self.ratio) as usize
    }
}

/// What `trim` may and may not mask, and what its stubs show.
#[derive(Debug, Clone, Copy)]
pub struct TrimRules<'a> {
    /// The last this-many tool results are never masked.
    pub keep_recent: usize,
    /// `read_file` and `read_symbol` results shorter than this are never masked.
    pub min_read_chars: usize,
    /// The workspace path; every `"{workspace}/"` is removed from the arguments a stub shows.
    pub workspace: &'a str,
    /// Workspace-relative paths whose current text the context note holds.
    pub kept: &'a [String],
}

impl TrimRules<'static> {
    /// `keep_recent` only: no floor, no workspace, no kept paths (S3's behaviour).
    pub fn keep_recent(n: usize) -> TrimRules<'static> {
        TrimRules {
            keep_recent: n,
            min_read_chars: 0,
            workspace: "",
            kept: &[],
        }
    }
}

/// What `trim` did.
#[derive(Debug, Clone, PartialEq)]
pub struct TrimReport {
    pub masked_results: usize,
    pub masked_args: usize,
    /// Paths (from the `read_paths` map) of the masked `read_file` and `read_symbol` results.
    pub unread_paths: Vec<String>,
    /// Call ids of the masked tool results, oldest first.
    pub masked_calls: Vec<String>,
    /// Reads left whole because they are under the floor.
    pub floor_spared: usize,
    pub estimate_after: u64,
}

fn is_stub(content: &str) -> bool {
    content.starts_with(STUB_PREFIX)
}

/// The stub for a masked result. `read_path` is the workspace path of a successful read.
fn stub_for(
    rules: &TrimRules,
    name: &str,
    arguments: &str,
    read_path: Option<&str>,
    returned_chars: usize,
) -> String {
    let shown = match read_path {
        Some(path) if name == "read_file" => {
            let v: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
            // read_file counts lines from 1, so offset 0 reads from line 1.
            let offset = v.get("offset").and_then(Value::as_u64).map(|o| o.max(1));
            let limit = v.get("limit").and_then(Value::as_u64);
            let range = match (offset, limit) {
                (Some(o), Some(l)) => {
                    format!(", lines {o}-{}", o.saturating_add(l).saturating_sub(1))
                }
                (Some(o), None) => format!(", from line {o}"),
                (None, Some(l)) => format!(", lines 1-{l}"),
                (None, None) => String::new(),
            };
            format!("{path}{range}")
        }
        _ => {
            let args = if rules.workspace.is_empty() {
                arguments.to_string()
            } else {
                arguments.replace(&format!("{}/", rules.workspace), "")
            };
            args.chars().take(STUB_ARG_CHARS).collect()
        }
    };
    let kept = read_path.is_some_and(|p| rules.kept.iter().any(|k| k == p));
    let tail = if kept {
        "its current text is in the latest context note"
    } else {
        "call it again if you need it"
    };
    format!("{STUB_PREFIX} {name}({shown}) returned {returned_chars} chars; {tail}]")
}

/// Replaces every string over `BIG_ARG_CHARS` chars, at any depth. Returns how many.
fn shrink_strings(v: &mut Value) -> usize {
    match v {
        Value::String(s) => {
            let n = s.chars().count();
            if n > BIG_ARG_CHARS {
                *s = format!("{STUB_PREFIX} {n} chars]");
                1
            } else {
                0
            }
        }
        Value::Array(a) => a.iter_mut().map(shrink_strings).sum(),
        Value::Object(o) => o.values_mut().map(shrink_strings).sum(),
        _ => 0,
    }
}

/// Masks old tool results, oldest first, until `estimate` is at or under `target`; then shrinks
/// big arguments of old tool calls the same way. Walks only messages from `goal_start`, spares
/// the last `rules.keep_recent` tool results and reads under `rules.min_read_chars`, and never removes or reorders a message.
/// `read_paths` maps a call id to the workspace path of a successful read.
pub fn trim(
    history: &mut [Message],
    goal_start: usize,
    rules: &TrimRules,
    target: u64,
    estimate: &dyn Fn(&[Message]) -> u64,
    read_paths: &HashMap<String, String>,
) -> TrimReport {
    let result_at: Vec<usize> = history
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m, Message::ToolResult { .. }))
        .map(|(i, _)| i)
        .collect();
    let keep_from = result_at.len().saturating_sub(rules.keep_recent);

    // Call id -> (tool name, raw arguments), as the assistant wrote them.
    let mut calls: HashMap<String, (String, String)> = HashMap::new();
    for m in history.iter() {
        if let Message::Assistant { tool_calls, .. } = m {
            for tc in tool_calls {
                calls.insert(tc.id.clone(), (tc.name.clone(), tc.arguments.clone()));
            }
        }
    }

    let mut report = TrimReport {
        masked_results: 0,
        masked_args: 0,
        unread_paths: Vec::new(),
        masked_calls: Vec::new(),
        floor_spared: 0,
        estimate_after: 0,
    };

    for &i in &result_at[..keep_from] {
        if i < goal_start {
            continue;
        }
        if estimate(history) <= target {
            break;
        }
        let Message::ToolResult {
            call_id, content, ..
        } = &mut history[i]
        else {
            continue;
        };
        if is_stub(content) || content.starts_with(NOT_RUN) {
            continue;
        }
        let (name, args) = calls
            .get(call_id)
            .map_or(("?", ""), |(n, a)| (n.as_str(), a.as_str()));
        let chars = content.chars().count();
        let read_path = read_paths.get(call_id.as_str()).map(String::as_str);
        // A kept file's old read is no longer spared: the note holds its current text.
        let kept_read = read_path.is_some_and(|p| rules.kept.iter().any(|k| k == p));
        if matches!(name, "read_file" | "read_symbol") && chars < rules.min_read_chars && !kept_read
        {
            report.floor_spared += 1;
            continue;
        }
        let stub = stub_for(rules, name, args, read_path, chars);
        // A stub longer than what it replaces would only grow the prompt.
        if stub.chars().count() >= chars {
            continue;
        }
        if let Some(p) = read_paths.get(call_id.as_str())
            && !report.unread_paths.contains(p)
        {
            report.unread_paths.push(p.clone());
        }
        *content = stub;
        report.masked_calls.push(call_id.clone());
        report.masked_results += 1;
    }

    // A path read again later, and still in view, stays read.
    let live = visible_reads(history, read_paths);
    report.unread_paths.retain(|p| !live.contains(p));

    // Arguments of calls made before the first kept result's turn.
    let older_end = match result_at.get(keep_from) {
        Some(&i) => {
            let Message::ToolResult { call_id, .. } = &history[i] else {
                unreachable!("result_at holds tool results")
            };
            history[..i]
                .iter()
                .rposition(|m| {
                    matches!(m, Message::Assistant { tool_calls, .. }
                        if tool_calls.iter().any(|tc| &tc.id == call_id))
                })
                .unwrap_or(0)
        }
        None => history.len(),
    };
    'args: for i in goal_start..older_end.min(history.len()) {
        let Message::Assistant { tool_calls, .. } = &history[i] else {
            continue;
        };
        for j in 0..tool_calls.len() {
            if estimate(history) <= target {
                break 'args;
            }
            let Message::Assistant { tool_calls, .. } = &mut history[i] else {
                continue 'args;
            };
            let Ok(mut v) = serde_json::from_str::<Value>(&tool_calls[j].arguments) else {
                continue;
            };
            let n = shrink_strings(&mut v);
            if n > 0 {
                tool_calls[j].arguments = v.to_string();
                report.masked_args += n;
            }
        }
    }

    report.estimate_after = estimate(history);
    report
}

/// How many tool results in `history` are stubs.
pub fn count_masked(history: &[Message]) -> usize {
    history
        .iter()
        .filter(|m| matches!(m, Message::ToolResult { content, .. } if is_stub(content)))
        .count()
}

/// Paths (from the `read_paths` map) whose read result is still in view, not a stub.
fn visible_reads<'a>(
    history: &[Message],
    read_paths: &'a HashMap<String, String>,
) -> HashSet<&'a String> {
    history
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult {
                call_id, content, ..
            } if !is_stub(content) => read_paths.get(call_id),
            _ => None,
        })
        .collect()
}

/// Where the turns that stage 2 keeps begin: the `keep_recent`-th last assistant message after
/// the goal (the end of history when `keep_recent` is 0). `None` when no message lies between
/// the goal and that point, so a summary would replace nothing.
pub fn kept_turns_start(
    history: &[Message],
    goal_start: usize,
    keep_recent: usize,
) -> Option<usize> {
    let start = if keep_recent == 0 {
        history.len()
    } else {
        let assistants: Vec<usize> = (goal_start + 1..history.len())
            .filter(|&i| matches!(history[i], Message::Assistant { .. }))
            .collect();
        assistants[assistants.len().checked_sub(keep_recent)?]
    };
    (start > goal_start + 1).then_some(start)
}

/// The messages of the stage 2 request: `history` unchanged, then `instruction` as the last user
/// message, so the server can reuse the prompt it cached for the last request. When history
/// ends with a user message (a nudge, a refusal), the instruction joins it and starts with
/// `Before that: `, so the two don't read as competing orders.
pub fn summary_request(history: &[Message], instruction: &str) -> Vec<Message> {
    let mut messages = history.to_vec();
    if matches!(messages.last(), Some(Message::User { .. })) {
        push_user(&mut messages, &format!("Before that: {instruction}"));
    } else {
        push_user(&mut messages, instruction);
    }
    messages
}

/// Stage 2's edit: removes every message after the goal and before `keep_from`, and appends
/// `summary` to the goal message after `SUMMARY_LABEL`, in place of an earlier summary. The goal
/// text stays first and verbatim. A `[context note]` quoted in the summary becomes
/// `[context-note]`, so superseding a note never cuts into it. Returns the paths of removed reads
/// that no read still in view shows.
pub fn replace_with_summary(
    history: &mut Vec<Message>,
    goal_start: usize,
    keep_from: usize,
    summary: &str,
    read_paths: &HashMap<String, String>,
) -> Vec<String> {
    let removed: Vec<Message> = history.drain(goal_start + 1..keep_from).collect();
    if let Some(Message::User { text }) = history.get_mut(goal_start) {
        let label = format!("\n\n{SUMMARY_LABEL}\n");
        if let Some(i) = text.find(&label) {
            text.truncate(i);
        }
        text.push_str(&label);
        text.push_str(&summary.replace(NOTE_PREFIX, "[context-note]"));
    }
    let live = visible_reads(history, read_paths);
    let mut unread: Vec<String> = Vec::new();
    for m in &removed {
        if let Message::ToolResult { call_id, .. } = m
            && let Some(p) = read_paths.get(call_id)
            && !live.contains(p)
            && !unread.contains(p)
        {
            unread.push(p.clone());
        }
    }
    unread
}

/// Replaces the text of every earlier note with SUPERSEDED; true when it replaced any.
pub fn retire_notes(history: &mut [Message]) -> bool {
    let mut any = false;
    for m in history.iter_mut() {
        if let Message::User { text } = m {
            let at = if text.starts_with(NOTE_PREFIX) {
                Some(0)
            } else {
                text.find(&format!("\n\n{NOTE_PREFIX}")).map(|i| i + 2)
            };
            if let Some(at) = at {
                text.truncate(at);
                text.push_str(SUPERSEDED);
                any = true;
            }
        }
    }
    any
}

/// Call ids of the last `n` tool results, oldest first.
pub fn recent_results(history: &[Message], n: usize) -> Vec<String> {
    let ids: Vec<String> = history
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();
    ids[ids.len().saturating_sub(n)..].to_vec()
}

/// Puts `note` in front of the model: it replaces the text of an earlier note, then goes at the
/// end of the last message if that is a user message, or in a new user message after it.
pub fn place_note(history: &mut Vec<Message>, note: &str) {
    retire_notes(history);
    push_user(history, note);
}

/// Adds `text` to the end of the last message if that is a user message, else as a new user
/// message after it. (Two user messages in a row break some chat templates.)
fn push_user(history: &mut Vec<Message>, text: &str) {
    match history.last_mut() {
        Some(Message::User { text: last }) => {
            last.push_str("\n\n");
            last.push_str(text);
        }
        _ => history.push(Message::User { text: text.into() }),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Source {
    url: String,
    key: String,
    title: Option<String>,
}

/// What the run has done so far, kept by the harness so a note can restate it after old tool
/// results are gone. Updated after every tool result, whatever the guard settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    changed: Vec<String>,
    last_test: Option<(bool, String)>,
    sources: Vec<Source>,
}

impl Facts {
    pub fn new() -> Facts {
        Facts::default()
    }

    /// Records one finished tool call (never `finish`).
    pub fn observe(&mut self, name: &str, args: &Value, out: &ToolOutput) {
        match name {
            "write_file" | "edit_file" => {
                if out.is_error || out.meta["changed"] != Value::Bool(true) {
                    return;
                }
                if let Some(p) = args.get("path").and_then(Value::as_str)
                    && !self.changed.iter().any(|c| c == p)
                {
                    self.changed.push(p.to_string());
                }
            }
            "run_tests" => {
                if let Some(passed) = out.meta["passed"].as_bool() {
                    let line = out.content.lines().next().unwrap_or("").trim();
                    let line: String = line.chars().take(200).collect();
                    self.last_test = Some((passed, line));
                }
            }
            "web_search" if !out.is_error => {
                for line in out.content.lines() {
                    if let Some((title, url)) = search_line(line) {
                        self.add_source(url, Some(title));
                    }
                }
            }
            "web_fetch" if !out.is_error => {
                if let Some(url) = args.get("url").and_then(Value::as_str) {
                    self.add_source(url, None);
                }
            }
            _ => {}
        }
    }

    fn add_source(&mut self, url: &str, title: Option<&str>) {
        let key = normalize_url(url);
        match self.sources.iter_mut().find(|s| s.key == key) {
            Some(s) => {
                if s.title.is_none() {
                    s.title = title.map(str::to_string);
                }
            }
            None => self.sources.push(Source {
                url: url.to_string(),
                key,
                title: title.map(str::to_string),
            }),
        }
    }

    /// The harness note after a trim: `masked` is how many tool results are stubs now.
    pub fn note(&self, masked: usize) -> String {
        format!(
            "{NOTE_PREFIX} To stay under the context window, the harness replaced {masked} \
             earlier tool results with stubs (the calls are still listed). {}",
            self.facts()
        )
    }

    /// The harness note after a summary replaced the earlier turns.
    pub fn summary_note(&self) -> String {
        format!(
            "{NOTE_PREFIX} To stay under the context window, the harness replaced earlier turns \
             with a summary (in the goal message above). {}",
            self.facts()
        )
    }

    /// `Files changed: …. Last test run: …. Sources seen: ….`, each `none` when empty.
    fn facts(&self) -> String {
        let files = if self.changed.is_empty() {
            "none".to_string()
        } else {
            self.changed.join(", ")
        };
        let test = match &self.last_test {
            None => "none".to_string(),
            Some((passed, line)) => {
                let word = if *passed { "passed" } else { "failed" };
                if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{word} ({})", line.trim_end_matches('.'))
                }
            }
        };
        let mut shown: Vec<String> = self
            .sources
            .iter()
            .take(MAX_NOTE_SOURCES)
            .map(|s| match &s.title {
                Some(t) if !t.is_empty() => format!("{} — {t}", s.url),
                _ => s.url.clone(),
            })
            .collect();
        if self.sources.len() > MAX_NOTE_SOURCES {
            shown.push(format!(
                "and {} more",
                self.sources.len() - MAX_NOTE_SOURCES
            ));
        }
        let sources = if shown.is_empty() {
            "none".to_string()
        } else {
            shown.join(", ")
        };
        format!("Files changed: {files}. Last test run: {test}. Sources seen: {sources}.")
    }
}

/// `3. Some title — https://example.org/page` -> (title, url).
fn search_line(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest.len() == line.len() {
        return None;
    }
    let rest = rest.strip_prefix(". ")?;
    let (title, url) = rest.rsplit_once(" — ")?;
    let url = url.trim();
    (url.starts_with("http://") || url.starts_with("https://")).then_some((title.trim(), url))
}
