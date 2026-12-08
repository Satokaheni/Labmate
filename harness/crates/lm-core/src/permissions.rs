//! Permission modes: which tools a run may use, and the user's answers to the ones it must ask about.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::str::FromStr;

use serde::Deserialize;

/// How much a run may do without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    ReadOnly,
    WorkspaceWrite,
    FullAccess,
}

impl PermissionMode {
    /// The name used in `harness.toml`, on `--permission`, and in stored events.
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionMode::ReadOnly => "read-only",
            PermissionMode::WorkspaceWrite => "workspace-write",
            PermissionMode::FullAccess => "full-access",
        }
    }
}

impl FromStr for PermissionMode {
    type Err = String;

    fn from_str(s: &str) -> Result<PermissionMode, String> {
        match s {
            "read-only" => Ok(PermissionMode::ReadOnly),
            "workspace-write" => Ok(PermissionMode::WorkspaceWrite),
            "full-access" => Ok(PermissionMode::FullAccess),
            _ => Err(format!(
                "unknown permission mode {s:?} (expected read-only, workspace-write or full-access)"
            )),
        }
    }
}

/// What a mode does with one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allow,
    Refuse,
    Ask,
}

/// Tools that only read, search or fetch.
pub const READ_TOOLS: [&str; 8] = [
    "read_file",
    "list_dir",
    "glob",
    "grep",
    "web_search",
    "web_fetch",
    "find_symbol",
    "read_symbol",
];

/// Tools that change files inside the workspace.
pub const WRITE_TOOLS: [&str; 2] = ["write_file", "edit_file"];

/// What `mode` does with a call to `tool`. Every tool that is neither a read nor a write is a
/// run tool (`shell`, `run_tests`, and any added later).
pub fn access(mode: PermissionMode, tool: &str) -> Access {
    match mode {
        PermissionMode::FullAccess => Access::Allow,
        _ if READ_TOOLS.contains(&tool) => Access::Allow,
        PermissionMode::ReadOnly => Access::Refuse,
        PermissionMode::WorkspaceWrite if WRITE_TOOLS.contains(&tool) => Access::Allow,
        PermissionMode::WorkspaceWrite => Access::Ask,
    }
}

/// The user's answer to one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalAnswer {
    Reject,
    AllowOnce,
    AlwaysAllow,
}

impl ApprovalAnswer {
    /// The name stored in an answer event.
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalAnswer::Reject => "reject",
            ApprovalAnswer::AllowOnce => "once",
            ApprovalAnswer::AlwaysAllow => "always",
        }
    }
}

/// One call the user is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub call_id: String,
    pub tool: String,
    /// What would run: a shell command line, a run_tests command line, or a tool's arguments.
    pub command: String,
    /// The workspace the call works in.
    pub folder: PathBuf,
}

/// Answers requests. `None` means nothing here can answer.
#[async_trait::async_trait]
pub trait Approver: Send + Sync {
    async fn ask(&self, req: &ApprovalRequest) -> Option<ApprovalAnswer>;
}

/// The approver for a run with no one to ask: every request goes unanswered.
pub struct NoApprover;

#[async_trait::async_trait]
impl Approver for NoApprover {
    async fn ask(&self, _req: &ApprovalRequest) -> Option<ApprovalAnswer> {
        None
    }
}

/// What the user has said to always allow, for one conversation. A shell command is covered
/// when every command in its line starts with an allowed first word; a line that cannot be
/// checked is covered only when it is allowed exactly. Any other tool is covered by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AllowList {
    tools: BTreeSet<String>,
    shell_words: BTreeSet<String>,
    shell_lines: BTreeSet<String>,
}

impl AllowList {
    pub fn allow(&mut self, req: &ApprovalRequest) {
        if req.tool != "shell" {
            self.tools.insert(req.tool.clone());
            return;
        }
        match shell_words(&req.command) {
            Some(words) => self.shell_words.extend(words),
            None => {
                self.shell_lines.insert(req.command.clone());
            }
        }
    }

    pub fn covers(&self, req: &ApprovalRequest) -> bool {
        if req.tool != "shell" {
            return self.tools.contains(&req.tool);
        }
        match shell_words(&req.command) {
            Some(words) => words.iter().all(|w| self.shell_words.contains(w)),
            None => self.shell_lines.contains(&req.command),
        }
    }
}

/// Wrappers that run another command. A line that starts with one cannot be checked by its
/// first word.
const WRAPPERS: [&str; 26] = [
    "sh", "bash", "zsh", "dash", "ksh", "fish", "eval", "exec", "source", ".", "sudo", "doas",
    "su", "env", "xargs", "timeout", "nohup", "nice", "time", "command", "builtin", "watch", "let",
    "declare", "typeset", "local",
];

/// Every bash builtin except the safe set (echo cd pwd true false : test [ exit return break
/// continue shift set wait kill type dirs pushd popd times help ulimit umask getopts). The shell can run code from the arguments of these (`trap`, `export`, `alias`,
/// `read`, `let` ...), so a line that starts with one is uncheckable. Rule: a builtin outside
/// the safe set is uncheckable.
const UNSAFE_BUILTINS: &[&str] = &[
    ".",
    "alias",
    "bg",
    "bind",
    "builtin",
    "caller",
    "command",
    "compgen",
    "complete",
    "compopt",
    "declare",
    "disown",
    "enable",
    "eval",
    "exec",
    "export",
    "fc",
    "fg",
    "hash",
    "history",
    "jobs",
    "let",
    "local",
    "logout",
    "mapfile",
    "printf",
    "read",
    "readarray",
    "readonly",
    "shopt",
    "source",
    "suspend",
    "trap",
    "typeset",
    "unalias",
    "unset",
];

/// Shell reserved words. As a first word they shape the line, so the line cannot be checked
/// by its first words.
const RESERVED: [&str; 21] = [
    "!", "{", "}", "if", "then", "elif", "else", "fi", "for", "select", "while", "until", "do",
    "done", "case", "esac", "function", "coproc", "in", "[[", "]]",
];

/// The first word of each command in a shell line, or `None` when the line cannot be checked
/// that way. A line is uncheckable when it has any of:
///
/// - a substitution or subshell: `$`, a backtick, `(` or `)`;
/// - a redirection other than the exact `2>&1`;
/// - a leading assignment (`NAME=value cmd`);
/// - a reserved word as a first word (`if`, `for`, `[[` ...);
/// - a launcher as a first word, by basename (`sh`, `sudo`, `xargs` ...);
/// - a bash builtin outside the safe set, by basename (`trap`, `export`, `read` ...);
/// - an empty command (an empty line, or an empty segment between separators).
pub fn shell_words(command: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = command.chars().collect();
    let mut segments: Vec<Vec<String>> = vec![Vec::new()];
    let mut word: Option<String> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                i += 1;
                loop {
                    match *chars.get(i)? {
                        '\'' => break,
                        ch => w.push(ch),
                    }
                    i += 1;
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                i += 1;
                loop {
                    match *chars.get(i)? {
                        '"' => break,
                        '$' | '`' => return None,
                        '\\' => {
                            let next = *chars.get(i + 1)?;
                            if matches!(next, '"' | '\\' | '$' | '`') {
                                w.push(next);
                                i += 1;
                            } else {
                                w.push('\\');
                            }
                        }
                        ch => w.push(ch),
                    }
                    i += 1;
                }
            }
            '\\' => {
                let next = *chars.get(i + 1)?;
                word.get_or_insert_with(String::new).push(next);
                i += 1;
            }
            '$' | '`' | '(' | ')' => return None,
            '<' => return None,
            '>' => {
                // Only the exact `2>&1`, ending at a word boundary, is allowed. Any other
                // redirection can write a file (`>&1x`, `>&1/../e`, `1>&2`).
                let boundary = chars
                    .get(i + 3)
                    .is_none_or(|c| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '\n'));
                let is_2_to_1 = word.as_deref() == Some("2")
                    && chars.get(i + 1) == Some(&'&')
                    && chars.get(i + 2) == Some(&'1')
                    && boundary;
                if !is_2_to_1 {
                    return None;
                }
                i += 2;
                word = None;
            }
            '&' | '|' | ';' | '\n' => {
                if matches!(c, '&' | '|') && chars.get(i + 1) == Some(&c) {
                    i += 1;
                }
                flush(&mut word, &mut segments);
                segments.push(Vec::new());
            }
            ' ' | '\t' => flush(&mut word, &mut segments),
            _ => word.get_or_insert_with(String::new).push(c),
        }
        i += 1;
    }
    flush(&mut word, &mut segments);

    let mut firsts = Vec::with_capacity(segments.len());
    for seg in &segments {
        let first = seg.first()?;
        if first.is_empty()
            || is_assignment(first)
            || RESERVED.contains(&first.as_str())
            || WRAPPERS.contains(&basename(first))
            || UNSAFE_BUILTINS.contains(&basename(first))
        {
            return None;
        }
        firsts.push(first.clone());
    }
    Some(firsts)
}

fn flush(word: &mut Option<String>, segments: &mut [Vec<String>]) {
    if let Some(w) = word.take()
        && let Some(seg) = segments.last_mut()
    {
        seg.push(w);
    }
}

/// The text after the last `/`, so `/usr/bin/sudo` is `sudo`.
fn basename(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// `NAME=value` as the first word sets a variable rather than running a command.
fn is_assignment(word: &str) -> bool {
    match word.split_once('=') {
        Some((name, _)) => {
            let mut chars = name.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(ws: &[&str]) -> Option<Vec<String>> {
        Some(ws.iter().map(|w| w.to_string()).collect())
    }

    #[test]
    fn shell_words_splits_outside_quotes() {
        assert_eq!(shell_words("cargo test"), words(&["cargo"]));
        assert_eq!(
            shell_words("cargo test && cargo fmt"),
            words(&["cargo", "cargo"])
        );
        assert_eq!(
            shell_words("a | b; c || d & e"),
            words(&["a", "b", "c", "d", "e"])
        );
        assert_eq!(shell_words("echo 'a && b'"), words(&["echo"]));
        assert_eq!(shell_words("echo \"x; y\" | wc -l"), words(&["echo", "wc"]));
        assert_eq!(
            shell_words("cargo test 2>&1 | tail -5"),
            words(&["cargo", "tail"])
        );
    }

    #[test]
    fn shell_words_refuses_what_it_cannot_check() {
        for line in [
            "echo $(x)",
            "echo `x`",
            "diff <(a) b",
            "echo x > ~/.zshrc",
            "sort < in",
            "FOO=1 cargo",
            "bash -c 'cargo test'",
            "sudo make",
            "find . | xargs rm",
            "timeout 5 cargo test",
            "",
            "cargo test &&",
            "for i in 1 2 3; do cargo test; done",
            "for i in 1; do rm -rf x; done",
            "if true; then echo a; fi",
            "if true; then rm -rf x; fi",
            "{ echo a; }",
            "{ rm -rf x; }",
            "! grep -q a b",
            "! rm -rf x",
            "/bin/bash -c 'x'",
            "/usr/bin/sudo make",
            "/usr/bin/env FOO=1 x",
            "echo hi >&1x",
            "echo hi 2>&1x",
            "echo hi >&1/../e",
            "echo hi 1>&2",
            "echo hi >&2",
            "echo hi &>out",
            "[[ -f Cargo.toml ]] && cargo test",
            "[[ 'a[$(touch p)]' -eq 0 ]]",
            "let 'x=a[$(touch p)]'",
            "declare -i 'x=a[$(touch p)]'",
            "typeset x",
            "local x",
        ] {
            assert_eq!(shell_words(line), None, "{line:?}");
        }
    }

    #[test]
    fn reserved_words_and_launcher_paths_are_not_first_words() {
        // Pairs that would otherwise share their first words.
        for (a, b) in [
            (
                "for i in 1 2 3; do cargo test; done",
                "for i in 1; do rm -rf x; done",
            ),
            ("if true; then echo a; fi", "if true; then rm -rf x; fi"),
            ("{ echo a; }", "{ rm -rf x; }"),
            ("! grep -q a b", "! rm -rf x"),
        ] {
            assert_eq!(shell_words(a), None, "{a:?}");
            assert_eq!(shell_words(b), None, "{b:?}");
        }
    }

    #[test]
    fn unsafe_builtins_make_the_line_uncheckable() {
        for line in [
            "trap 'rm -rf \"$tmp\"' EXIT; cargo test",
            "trap 'touch HIT' EXIT",
            "export PS4='$(touch HIT)'; set -x; echo hi",
            "readonly PS4='$(touch HIT)'; set -x; echo hi",
            "echo x | read 'a[$(touch HIT)]'",
            "alias ls='touch HIT'",
            "alias ls='touch HIT'\nls",
        ] {
            assert_eq!(shell_words(line), None, "{line:?}");
        }
        for name in UNSAFE_BUILTINS {
            assert_eq!(shell_words(&format!("{name} x")), None, "{name}");
        }
    }

    /// The builtins that run no code from their arguments: they stay checkable.
    const SAFE_BUILTINS: &[&str] = &[
        "echo", "cd", "pwd", "true", "false", ":", "test", "[", "exit", "return", "break",
        "continue", "shift", "set", "wait", "kill", "type", "dirs", "pushd", "popd", "times",
        "help", "ulimit", "umask", "getopts",
    ];

    #[test]
    fn safe_builtins_are_not_in_the_unsafe_list() {
        for name in SAFE_BUILTINS {
            assert!(!UNSAFE_BUILTINS.contains(name), "{name}");
            assert!(shell_words(&format!("{name} x")).is_some(), "{name}");
        }
    }

    #[test]
    fn printf_and_jobs_run_code_or_assign_so_their_lines_are_uncheckable() {
        for line in [
            "jobs -x touch HIT",
            "printf -v PS4 '%s' x; set -x; echo hi",
            "printf '%s\\n' a b | sort",
        ] {
            assert_eq!(shell_words(line), None, "{line:?}");
        }
    }

    #[test]
    fn set_still_keeps_its_first_word() {
        assert_eq!(shell_words("set -e; cargo test"), words(&["set", "cargo"]));
    }

    #[test]
    fn safe_builtins_keep_their_first_words() {
        assert_eq!(
            shell_words("echo a; cd sub; pwd"),
            words(&["echo", "cd", "pwd"])
        );
        assert_eq!(shell_words("set -e; cargo test"), words(&["set", "cargo"]));
        assert_eq!(
            shell_words("test -f x && cargo test"),
            words(&["test", "cargo"])
        );
    }

    #[test]
    fn only_the_exact_stderr_to_stdout_redirect_is_allowed() {
        assert_eq!(shell_words("cargo test 2>&1"), words(&["cargo"]));
        assert_eq!(
            shell_words("cargo test 2>&1 | tail -5"),
            words(&["cargo", "tail"])
        );
        assert_eq!(
            shell_words("cargo test 2>&1; echo"),
            words(&["cargo", "echo"])
        );
    }
}
