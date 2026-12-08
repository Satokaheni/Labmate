//! Run guards: checks on this run's own tool calls and answer text. They never call the model.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};

use lm_tools::ToolOutput;
use regex::Regex;
use serde_json::Value;

use crate::config::GuardConfig;

/// File extensions the verification guard treats as code.
pub const CODE_EXTENSIONS: &[&str] = &[
    "py", "rs", "ts", "tsx", "js", "jsx", "go", "java", "cs", "c", "h", "cc", "cpp", "hpp", "rb",
    "sh",
];

/// Extensions of files a goal may ask for: code plus common document and data formats.
pub const DELIVERABLE_EXTENSIONS: &[&str] = &[
    "py", "rs", "ts", "tsx", "js", "jsx", "go", "java", "cs", "c", "h", "cc", "cpp", "hpp", "rb",
    "sh", "tex", "md", "txt", "json", "csv", "toml", "yaml", "yml", "html", "bib", "ipynb",
];

const VERIFICATION: &str = "verification";
const DELIVERABLE: &str = "deliverable";
const RESEARCH: &str = "research";
const CITATIONS: &str = "citations";
const READ_BEFORE_EDIT: &str = "read_before_edit";
const SCOPE: &str = "scope";

/// Tokens in the goal that look like a path ending in a deliverable extension.
pub fn file_mentions(goal: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tok in goal.split_whitespace() {
        let tok = tok
            .trim_matches(|c: char| "\"'`()[]{}<>,;:!?".contains(c))
            .trim_end_matches('.');
        if tok.contains("://") {
            continue;
        }
        let path = Path::new(tok);
        let ext_ok = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| DELIVERABLE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
        let has_stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| !s.is_empty());
        if ext_ok && has_stem && !out.iter().any(|t| t == tok) {
            out.push(tok.to_string());
        }
    }
    out
}

/// True when the goal names no file and either asks a question or matches a research pattern.
pub fn is_research_goal(goal: &str, patterns: &[Regex]) -> bool {
    file_mentions(goal).is_empty()
        && (goal.contains('?') || patterns.iter().any(|p| p.is_match(goal)))
}

/// Normalized URLs in `text`: `https?://` URLs and bare `domain.tld/path` links.
pub fn answer_urls(text: &str) -> Vec<String> {
    let re = Regex::new(
        r#"(?i)https?://[^\s<>"'`\[\]]+|(?:^|[^\w@/.])[_*]*((?:[a-z0-9-]+\.)+[a-z]{2,}/[^\s<>"'`\[\]]+)"#,
    )
    .expect("static regex");
    let mut out: Vec<String> = Vec::new();
    for c in re.captures_iter(text) {
        let raw = c
            .get(1)
            .unwrap_or_else(|| c.get(0).expect("match"))
            .as_str();
        let n = normalize_url(raw);
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// Lowercases the host; strips the scheme, a leading `www.` and trailing `/.,;:)]*_`.
pub fn normalize_url(url: &str) -> String {
    let mut u = url.trim();
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("https://") {
        u = &u[8..];
    } else if lower.starts_with("http://") {
        u = &u[7..];
    }
    let u = u.trim_end_matches(['/', '.', ',', ';', ':', ')', ']', '*', '_']);
    let (host, rest) = match u.find('/') {
        Some(i) => (&u[..i], &u[i..]),
        None => (u, ""),
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    format!("{host}{rest}")
}

/// `path` with `.` and `..` folded away, without touching the filesystem.
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut norm = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                norm.pop();
            }
            Component::CurDir => {}
            other => norm.push(other.as_os_str()),
        }
    }
    norm
}

/// Lexically resolves `mention` against `ws`; `None` when it leaves the workspace.
pub(crate) fn resolve_in_workspace(ws: &Path, mention: &str) -> Option<PathBuf> {
    let p = Path::new(mention);
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        ws.join(p)
    };
    let norm = lexical_normalize(&full);
    norm.starts_with(lexical_normalize(ws)).then_some(norm)
}

/// `path` relative to the workspace, lexically normalized; `None` when it leaves the workspace.
pub fn workspace_relative(ws: &Path, path: &str) -> Option<String> {
    let full = resolve_in_workspace(ws, path)?;
    let rel = full.strip_prefix(lexical_normalize(ws)).ok()?;
    Some(rel.to_string_lossy().into_owned())
}

/// What the guards say about a final answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Send the message back to the model and let it continue.
    Refuse {
        guard: &'static str,
        message: String,
    },
    /// End the run as blocked.
    Block {
        guard: &'static str,
        reason: String,
    },
}

/// What the guards say about the tool calls so far (filled in by the loop guard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopSignal {
    Nudge(String),
    Stop(String),
}

/// A loop signature: tool name, arguments (canonical JSON), result hash and edit epoch.
type Signature = (String, String, u64, u64);

/// Per-goal guard state. One value per goal.
pub struct Guards {
    cfg: GuardConfig,
    /// Code files edited this goal, in order of first edit.
    edited: Vec<String>,
    verified: bool,
    /// Verification refusals so far (capped by `max_refusals`).
    refusals: u32,
    deliverable_refused: bool,
    research_refused: bool,
    citations_refused: bool,
    /// Files the goal asks for that did not exist at the start, as (mention, resolved path).
    expected: Vec<(String, PathBuf)>,
    research_goal: bool,
    /// A `web_fetch` succeeded or a `web_search` returned results.
    got_source: bool,
    seen_urls: HashSet<String>,
    /// Bumped by every successful write or edit; part of every other tool's loop signature, so
    /// the same failing `run_tests` after a new edit is progress, not a loop.
    epoch: u64,
    /// How many calls with each signature are still in the model's view this goal.
    signatures: HashMap<Signature, u32>,
    /// Each counted call's signature, by call id, so `forget_call` can take it out again.
    calls: HashMap<String, Signature>,
    markers: Vec<Regex>,
    /// The latest `shell` run that exited 0 and would have verified, but printed failure text:
    /// the matched line. Cleared by the next verification attempt or an edit that changes a file.
    last_marker_hit: Option<String>,
    workspace: PathBuf,
    /// The goal's file mentions as written, and as resolved in the workspace (existing or not).
    named: Vec<String>,
    named_paths: HashSet<PathBuf>,
    /// Files this run's own `write_file` calls created.
    created: HashSet<PathBuf>,
    /// Out-of-scope paths already refused once.
    scope_refused: HashSet<PathBuf>,
    /// Content hash of each file as of the model's last read or own write of it, by resolved path.
    read: HashMap<PathBuf, u64>,
    /// Files whose read compaction took out of view (`forget_read`), so a refusal can say why.
    forgotten: HashSet<PathBuf>,
    /// Guard events (guard, action, message) the agent has not logged yet.
    events: Vec<(&'static str, &'static str, String)>,
}

impl Guards {
    pub fn new(cfg: &GuardConfig, goal: &str, workspace: &Path) -> Guards {
        let patterns: Vec<Regex> = cfg
            .research_patterns
            .iter()
            .filter_map(|p| Regex::new(p).ok())
            .collect();
        let named = file_mentions(goal);
        let named_paths = named
            .iter()
            .filter_map(|m| resolve_in_workspace(workspace, m))
            .collect();
        let expected = named
            .iter()
            .cloned()
            .filter_map(|m| {
                let p = resolve_in_workspace(workspace, &m)?;
                (!p.exists()).then_some((m, p))
            })
            .collect();
        Guards {
            cfg: cfg.clone(),
            edited: Vec::new(),
            verified: false,
            refusals: 0,
            deliverable_refused: false,
            research_refused: false,
            citations_refused: false,
            expected,
            research_goal: is_research_goal(goal, &patterns),
            got_source: false,
            seen_urls: HashSet::new(),
            epoch: 0,
            signatures: HashMap::new(),
            calls: HashMap::new(),
            markers: cfg
                .failure_markers
                .iter()
                .filter_map(|p| Regex::new(p).ok())
                .collect(),
            last_marker_hit: None,
            workspace: workspace.to_path_buf(),
            named,
            named_paths,
            created: HashSet::new(),
            scope_refused: HashSet::new(),
            read: HashMap::new(),
            forgotten: HashSet::new(),
            events: Vec::new(),
        }
    }

    /// Checks a call before it runs. Returns (guard name, refusal text) when it must not run;
    /// the agent then answers the call with that text as an error.
    pub fn before_call(&mut self, name: &str, args: &Value) -> Option<(&'static str, String)> {
        if !self.cfg.enabled {
            return None;
        }
        self.check_scope(name, args)
            .or_else(|| self.check_read_before_edit(name, args))
    }

    /// Refuses once an edit or overwrite of an existing file the goal does not name and this run
    /// did not create. Off when the goal names no file. Records the files `write_file` creates.
    fn check_scope(&mut self, name: &str, args: &Value) -> Option<(&'static str, String)> {
        if !matches!(name, "write_file" | "edit_file") {
            return None;
        }
        let path = args.get("path").and_then(Value::as_str)?;
        let resolved = resolve_in_workspace(&self.workspace, path)?;
        if !resolved.exists() {
            if name == "write_file" {
                self.created.insert(resolved);
            }
            return None;
        }
        if !self.cfg.scope
            || self.named_paths.is_empty()
            || self.named_paths.contains(&resolved)
            || self.created.contains(&resolved)
            || !self.scope_refused.insert(resolved)
        {
            return None;
        }
        let named = self.named.join(", ");
        Some((
            SCOPE,
            format!(
                "The goal names {named}; {path} is not one of them. If the goal needs this change, \
                 repeat the same call. Otherwise leave {path} alone and mention the problem in your answer."
            ),
        ))
    }

    /// Stops counting a call toward the loop guard: compaction took its result out of view, so
    /// calling it again is not a repeat. An unknown or already forgotten id changes nothing.
    /// A loop whose copies never pile up in view only gets nudges, and the iteration and time
    /// limits end it: compaction masks each copy before the next repeat when one result is big
    /// enough to set off a pass by itself, or when big calls alternate (A, B, A, B).
    pub fn forget_call(&mut self, call_id: &str) {
        if let Some(key) = self.calls.remove(call_id)
            && let Some(n) = self.signatures.get_mut(&key)
        {
            *n = n.saturating_sub(1);
        }
    }

    /// Makes the model read `path` again before it edits it (its earlier read was masked).
    pub fn forget_read(&mut self, path: &str) {
        if let Some(p) = resolve_in_workspace(&self.workspace, path)
            && self.read.remove(&p).is_some()
        {
            self.forgotten.insert(p);
        }
    }

    /// Records the file's current content as read (the note holds it): read-before-edit passes,
    /// and the file is no longer "forgotten". No-op when read_before_edit is off or the path does
    /// not resolve.
    pub fn note_read(&mut self, path: &str) {
        if !self.cfg.read_before_edit {
            return;
        }
        let Some(p) = resolve_in_workspace(&self.workspace, path) else {
            return;
        };
        if let Some(h) = file_hash(&p) {
            self.forgotten.remove(&p);
            self.read.insert(p, h);
        }
    }

    /// Refuses an edit or overwrite of an existing file the model has not read since it last
    /// changed. Anything it cannot resolve or read is left to the tool to report.
    fn check_read_before_edit(&self, name: &str, args: &Value) -> Option<(&'static str, String)> {
        if !self.cfg.read_before_edit || !matches!(name, "write_file" | "edit_file") {
            return None;
        }
        let path = args.get("path").and_then(Value::as_str)?;
        let resolved = resolve_in_workspace(&self.workspace, path)?;
        let now = file_hash(&resolved)?;
        let message = match self.read.get(&resolved) {
            None if self.forgotten.contains(&resolved) => format!(
                "{path}: your earlier read was dropped to save context; read it again before \
                 editing."
            ),
            None => format!("Read {path} before editing it."),
            Some(&h) if h != now => {
                format!("{path} changed since you last read it; read it again before editing.")
            }
            Some(_) => return None,
        };
        Some((READ_BEFORE_EDIT, message))
    }

    /// Records the file's current content as read, after a successful read or write of it.
    fn record_read(&mut self, name: &str, args: &Value, out: &ToolOutput) {
        if !self.cfg.read_before_edit || out.is_error {
            return;
        }
        let path = match name {
            "read_file" | "write_file" | "edit_file" => args.get("path").and_then(Value::as_str),
            "read_symbol" => out.meta.get("path").and_then(Value::as_str),
            _ => None,
        };
        let Some(resolved) = path.and_then(|p| resolve_in_workspace(&self.workspace, p)) else {
            return;
        };
        if let Some(h) = file_hash(&resolved) {
            self.read.insert(resolved, h);
        }
    }

    /// Takes the guard events recorded since the last call, as (guard, action, message).
    pub fn drain_events(&mut self) -> Vec<(&'static str, &'static str, String)> {
        std::mem::take(&mut self.events)
    }

    /// Records a finished tool call (never `finish`), by its call id. Returns a loop signal when
    /// the run is stuck.
    pub fn observe(
        &mut self,
        call_id: &str,
        name: &str,
        args: &Value,
        out: &ToolOutput,
    ) -> Option<LoopSignal> {
        if !self.cfg.enabled {
            return None;
        }
        self.record_read(name, args, out);
        if self.cfg.verification {
            self.observe_verification(name, args, out);
        }
        self.observe_web(name, args, out);
        let edit = matches!(name, "write_file" | "edit_file");
        if edit && !out.is_error && changed(out) {
            self.epoch += 1;
        }
        self.observe_loop(call_id, name, args, out, edit)
    }

    /// Counts the call's signature: tool name, arguments (canonical JSON) and a hash of the result.
    fn observe_loop(
        &mut self,
        call_id: &str,
        name: &str,
        args: &Value,
        out: &ToolOutput,
        edit: bool,
    ) -> Option<LoopSignal> {
        if !self.cfg.loop_detection {
            return None;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        out.content.hash(&mut h);
        let epoch = if edit { 0 } else { self.epoch };
        let key = (name.to_string(), args.to_string(), h.finish(), epoch);
        self.calls.insert(call_id.to_string(), key.clone());
        let n = {
            let c = self.signatures.entry(key).or_insert(0);
            *c += 1;
            *c
        };
        if n > self.cfg.loop_repeat {
            Some(LoopSignal::Stop(format!(
                "loop: {name} repeated {n} times with the same result"
            )))
        } else if n == self.cfg.loop_repeat {
            Some(LoopSignal::Nudge(format!(
                "You have called {name} with the same arguments {n} times and got the same result each time. Try a different approach, or finish with what you have."
            )))
        } else {
            None
        }
    }

    fn observe_web(&mut self, name: &str, args: &Value, out: &ToolOutput) {
        match name {
            "web_search" => {
                if !out.is_error && out.content.trim() != "no results" {
                    self.got_source = true;
                    self.seen_urls.extend(
                        answer_urls(&out.content)
                            .into_iter()
                            .filter(|u| has_path(u)),
                    );
                }
            }
            "web_fetch" if !out.is_error => {
                self.got_source = true;
                if let Some(u) = args.get("url").and_then(Value::as_str) {
                    let u = normalize_url(u);
                    if has_path(&u) {
                        self.seen_urls.insert(u);
                    }
                }
            }
            _ => {}
        }
    }

    fn observe_verification(&mut self, name: &str, args: &Value, out: &ToolOutput) {
        if out.is_error {
            return;
        }
        match name {
            "write_file" | "edit_file" => {
                if !changed(out) {
                    return;
                }
                let Some(path) = args.get("path").and_then(Value::as_str) else {
                    return;
                };
                if is_code(path) {
                    self.verified = false;
                    self.last_marker_hit = None;
                    if !self.edited.iter().any(|p| p == path) {
                        self.edited.push(path.to_string());
                    }
                }
            }
            "run_tests" => {
                // Any test run is the latest check, whatever it said.
                self.last_marker_hit = None;
                if !self.edited.is_empty() && out.meta["passed"] == Value::Bool(true) {
                    self.verified = true;
                }
            }
            "shell" => {
                if self.edited.is_empty() {
                    return;
                }
                let Some(cmd) = args.get("command").and_then(Value::as_str) else {
                    return;
                };
                if !command_verifies(cmd, &self.edited) {
                    return;
                }
                // A verifying command is the latest check, whatever it printed.
                self.last_marker_hit = None;
                if out.meta["exit_code"].as_i64() != Some(0) {
                    return;
                }
                match find_failure(&self.markers, &out.content) {
                    Some(line) => {
                        self.events.push((VERIFICATION, "marker", line.clone()));
                        self.last_marker_hit = Some(line);
                    }
                    None => self.verified = true,
                }
            }
            _ => {}
        }
    }

    /// Checks a final answer (from `finish` or a text-only reply). Counts a refusal when it refuses.
    pub fn check_finish(&mut self, answer: &str) -> Verdict {
        if !self.cfg.enabled {
            return Verdict::Allow;
        }
        if self.cfg.verification && !self.edited.is_empty() && !self.verified {
            let files = self.edited.join(", ");
            if self.refusals >= self.cfg.max_refusals {
                return Verdict::Block {
                    guard: VERIFICATION,
                    reason: format!("code edits never verified: {files}"),
                };
            }
            self.refusals += 1;
            let left = self.cfg.max_refusals - self.refusals;
            let then = if left == 0 {
                "the run will then end as blocked".to_string()
            } else {
                let times = if left == 1 { "time" } else { "times" };
                format!("it will be refused {left} more {times}, then the run ends as blocked")
            };
            if let Some(line) = &self.last_marker_hit {
                return Verdict::Refuse {
                    guard: VERIFICATION,
                    message: format!(
                        "Your last check of {files} exited 0 but printed: \"{line}\". A check must exit non-zero when it fails. Fix the code, or make the check fail loudly, then run it again."
                    ),
                };
            }
            return Verdict::Refuse {
                guard: VERIFICATION,
                message: format!(
                    "Not finished: you edited {files}, but no test run or run of the edited code \
                     has passed since the last edit. Run the tests (run_tests) or run the edited \
                     code, then finish. A command whose exit code a pipe, ';', '||' or '&' \
                     could hide does not count. If it cannot be verified, finish again and say so; {then}."
                ),
            };
        }
        if self.cfg.deliverable && !self.deliverable_refused {
            let missing: Vec<&str> = self
                .expected
                .iter()
                .filter(|(_, p)| std::fs::metadata(p).map(|m| m.len() == 0).unwrap_or(true))
                .map(|(m, _)| m.as_str())
                .collect();
            if let Some(path) = missing.first() {
                self.deliverable_refused = true;
                return Verdict::Refuse {
                    guard: DELIVERABLE,
                    message: format!(
                        "Not finished: the goal asks for {path}, which does not exist yet (or is empty). Write it, or explain in your answer why not, then finish."
                    ),
                };
            }
        }
        if self.cfg.research && !self.research_refused && self.research_goal && !self.got_source {
            self.research_refused = true;
            return Verdict::Refuse {
                guard: RESEARCH,
                message: "Not finished: this is a research question, but no source was fetched. Search for and read sources before answering, or say in your answer why none are needed.".into(),
            };
        }
        if self.cfg.citations && !self.citations_refused && !self.seen_urls.is_empty() {
            let n = answer_urls(answer)
                .iter()
                .filter(|u| self.seen_urls.iter().any(|s| cites(u, s)))
                .count();
            if n < self.seen_urls.len().min(2) {
                self.citations_refused = true;
                return Verdict::Refuse {
                    guard: CITATIONS,
                    message: format!(
                        "Not finished: cite your sources. Put the URL of the page that supports each finding next to it, and leave out claims you cannot tie to a source you read. Your answer cites {n} of the pages this run fetched or found."
                    ),
                };
            }
        }
        Verdict::Allow
    }
}

/// Hash of the file's bytes; `None` when it cannot be read. Only comparable within one process.
pub(crate) fn file_hash(path: &Path) -> Option<u64> {
    let bytes = std::fs::read(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    Some(h.finish())
}

/// False only for a write or edit result that says it changed nothing.
fn changed(out: &ToolOutput) -> bool {
    out.meta["changed"] != Value::Bool(false)
}

/// The first line of `output` holding a failure marker match, trimmed to 200 chars. A match whose
/// text starts with `0 ` (a zero count such as "0 failed") is ignored.
fn find_failure(markers: &[Regex], output: &str) -> Option<String> {
    markers
        .iter()
        .flat_map(|re| re.find_iter(output))
        .filter(|m| !m.as_str().starts_with("0 "))
        .min_by_key(|m| m.start())
        .map(|m| {
            let start = output[..m.start()].rfind('\n').map_or(0, |i| i + 1);
            let end = output[m.start()..]
                .find('\n')
                .map_or(output.len(), |i| m.start() + i);
            output[start..end].trim().chars().take(200).collect()
        })
}

/// Whether a successful (exit 0) shell command counts as verifying the edited files.
///
/// The exit code of a `;`/newline list is the exit code of its last statement, so only that
/// statement is judged. The rule:
/// 1. `\r\n` is read as `\n`. Line continuations are joined: a backslash followed by a newline
///    (outside single quotes) is removed together with the newline.
/// 2. Heredoc bodies are dropped; structure is judged on the command lines only.
/// 3. The remaining text is split into statements on `;` and newline outside quotes. A newline
///    after `&&`, `||` or `|` does not end a statement. `#` comments (a `#` at the start of a
///    word, outside quotes) are ignored. Empty and whitespace-only statements are dropped, and
///    only the LAST statement is judged.
/// 4. That statement is split into segments on `&&`. A segment starts a test runner or an
///    interpreter when its first word, after leading `VAR=value` assignments, is one of:
///    - test runner (verifies by itself): `pytest`, `py.test`, `python[3] -m pytest|unittest`,
///      `cargo test`, `go test`, `npm test`, `dotnet test`;
///    - interpreter (verifies only if the whole original command text, heredoc bodies included,
///      names an edited file by whole-word file name or stem): any other `python[3]`, `node`,
///      `ruby`, `cargo run`, `go run`, `bash`/`sh` followed by a path.
/// 5. That segment and every segment after it must hide nothing: no `|` (or `||`) and no
///    background `&`. `&&` and redirections (`2>&1`, `>&2`, `&>`) are fine.
///
/// The exit code of a masked command belongs to something else, so it proves nothing.
pub fn command_verifies(cmd: &str, edited: &[String]) -> bool {
    let joined = join_continuations(&cmd.replace("\r\n", "\n"));
    let lines = strip_heredoc_bodies(&joined);
    let Some(last) = split_statements(&lines)
        .into_iter()
        .rev()
        .find(|s| !s.trim().is_empty())
    else {
        return false;
    };
    let segments = split_segments(&last);
    for (i, seg) in segments.iter().enumerate() {
        let words: Vec<&str> = seg
            .text
            .split_whitespace()
            .skip_while(|w| is_assignment(w))
            .collect();
        let kind = classify_segment(&words);
        let verifies = match kind {
            Some(SegmentKind::TestRunner) => true,
            Some(SegmentKind::Interpreter) => names_edited_file(cmd, edited),
            None => false,
        };
        if verifies && segments[i..].iter().all(|s| !s.masks) {
            return true;
        }
    }
    false
}

/// True when a `#` here would start a shell comment: at the start of the text or after
/// whitespace or one of `;`, `&`, `|`.
fn comment_starts_after(prev: Option<char>) -> bool {
    prev.is_none_or(|p| p.is_whitespace() || matches!(p, ';' | '&' | '|'))
}

/// Removes each backslash-newline pair that is not inside single quotes. Comments are copied
/// through untouched so an apostrophe in one does not open a quote.
fn join_continuations(cmd: &str) -> String {
    let chars: Vec<char> = cmd.chars().collect();
    let mut out = String::with_capacity(cmd.len());
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if quote == Some('\'') {
            if c == '\'' {
                quote = None;
            }
            out.push(c);
        } else if c == '\\' && chars.get(i + 1) == Some(&'\n') {
            i += 1;
        } else if c == '\\' && i + 1 < chars.len() {
            out.push(c);
            out.push(chars[i + 1]);
            i += 1;
        } else if quote == Some('"') {
            if c == '"' {
                quote = None;
            }
            out.push(c);
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            out.push(c);
        } else if c == '#' && comment_starts_after(out.chars().last()) {
            while i < chars.len() && chars[i] != '\n' {
                out.push(chars[i]);
                i += 1;
            }
            continue;
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Splits command text into statements on `;` and newline outside quotes. Comments are dropped.
/// A newline after `&&`, `||` or `|` does not end the statement: the command goes on.
fn split_statements(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut stmts = vec![String::new()];
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let cur = stmts.last_mut().expect("one statement");
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' && i + 1 < chars.len() {
                cur.push(c);
                i += 1;
                cur.push(chars[i]);
                i += 1;
                continue;
            }
            cur.push(c);
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            cur.push(c);
        } else if c == '\\' && i + 1 < chars.len() {
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 1;
        } else if c == '#' && comment_starts_after(cur.chars().last()) {
            while i + 1 < chars.len() && chars[i + 1] != '\n' {
                i += 1;
            }
        } else if c == '\n' && {
            let t = cur.trim_end();
            t.ends_with("&&") || t.ends_with('|')
        } {
            cur.push(' ');
        } else if c == ';' || c == '\n' {
            stmts.push(String::new());
        } else {
            cur.push(c);
        }
        i += 1;
    }
    stmts
}

#[derive(Clone, Copy)]
enum SegmentKind {
    TestRunner,
    Interpreter,
}

struct Segment {
    text: String,
    /// Holds a pipe or background `&` outside quotes.
    masks: bool,
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn is_python(word: &str) -> bool {
    let Some(rest) = word.strip_prefix("python") else {
        return false;
    };
    rest.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn classify_segment(words: &[&str]) -> Option<SegmentKind> {
    let first = *words.first()?;
    let second = words.get(1).copied();
    match first {
        "pytest" | "py.test" => Some(SegmentKind::TestRunner),
        "cargo" | "go" | "npm" | "dotnet" if second == Some("test") => {
            Some(SegmentKind::TestRunner)
        }
        "cargo" | "go" if second == Some("run") => Some(SegmentKind::Interpreter),
        "node" | "ruby" => Some(SegmentKind::Interpreter),
        "bash" | "sh" if second.is_some_and(|w| !w.starts_with('-')) => {
            Some(SegmentKind::Interpreter)
        }
        w if is_python(w) => {
            if second == Some("-m") && matches!(words.get(2), Some(&"pytest" | &"unittest")) {
                Some(SegmentKind::TestRunner)
            } else {
                Some(SegmentKind::Interpreter)
            }
        }
        _ => None,
    }
}

/// The command lines of `cmd`: heredoc bodies and their terminator lines removed.
fn strip_heredoc_bodies(cmd: &str) -> String {
    let re = Regex::new(r#"<<-?\s*(?:'([A-Za-z0-9_]+)'|"([A-Za-z0-9_]+)"|([A-Za-z0-9_]+))"#)
        .expect("static regex");
    let mut out: Vec<&str> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for line in cmd.lines() {
        if !pending.is_empty() {
            if line.trim() == pending[0] {
                pending.remove(0);
            }
            continue;
        }
        pending.extend(re.captures_iter(line).filter_map(|c| {
            (1..=3)
                .find_map(|i| c.get(i))
                .map(|m| m.as_str().to_string())
        }));
        out.push(line);
    }
    out.join("\n")
}

/// Splits one statement on `&&` outside quotes, noting which segments contain masking operators.
fn split_segments(text: &str) -> Vec<Segment> {
    let chars: Vec<char> = text.chars().collect();
    let mut segs = vec![Segment {
        text: String::new(),
        masks: false,
    }];
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let seg = segs.last_mut().expect("one segment");
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' && i + 1 < chars.len() {
                i += 1;
            }
            seg.text.push(c);
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            seg.text.push(c);
        } else if c == '\\' && i + 1 < chars.len() {
            seg.text.push(c);
            seg.text.push(chars[i + 1]);
            i += 1;
        } else if c == '&' && chars.get(i + 1) == Some(&'&') {
            segs.push(Segment {
                text: String::new(),
                masks: false,
            });
            i += 1;
        } else if c == '&' {
            let redirect = chars.get(i + 1) == Some(&'>')
                || i.checked_sub(1)
                    .is_some_and(|p| matches!(chars[p], '>' | '<'));
            seg.masks |= !redirect;
            seg.text.push(c);
        } else {
            if c == '|' {
                seg.masks = true;
            }
            seg.text.push(c);
        }
        i += 1;
    }
    segs
}

/// True when `cmd` mentions an edited file's name or its stem as a whole word.
fn names_edited_file(cmd: &str, edited: &[String]) -> bool {
    edited.iter().any(|p| {
        let path = Path::new(p);
        let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
            return false;
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(file);
        [file, stem].iter().any(|w| {
            Regex::new(&format!(
                r"(?i)(^|[^A-Za-z0-9_]){}($|[^A-Za-z0-9_])",
                regex::escape(w)
            ))
            .map(|re| re.is_match(cmd))
            .unwrap_or(false)
        })
    })
}

fn is_code(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| CODE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// True when answer URL `u` cites seen URL `s` (both normalized): `u` needs a non-empty path, and
/// the two must be equal or one a prefix of the other at a `/`, `?` or `#` boundary. A seen arXiv
/// id may carry a `v<digits>` version suffix.
fn cites(u: &str, s: &str) -> bool {
    if !has_path(u) || !has_path(s) {
        return false;
    }
    let boundary = |long: &str, short: &str| {
        long.strip_prefix(short)
            .is_some_and(|r| r.is_empty() || r.starts_with(['/', '?', '#']))
    };
    let version = s.strip_prefix(u).is_some_and(|r| {
        r.strip_prefix('v')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    });
    boundary(u, s) || boundary(s, u) || version
}

/// True when a normalized URL has a non-empty path after the host.
fn has_path(url: &str) -> bool {
    url.split_once('/')
        .is_some_and(|(_, path)| !path.is_empty())
}
