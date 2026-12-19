//! The login environment of a Finder launch. A Finder-started app gets launchd's short
//! environment: no PATH from the login shell, and none of the variables set in `.zshrc`. A
//! `claude` command or an `api_key_env` exported there is then missing, though `labmate chat`
//! from a terminal finds it. This asks the login shell for its environment once, and takes what
//! the app lacks. A terminal launch (`TERM` set) already has it, so the shell is not started.
//!
//! `fix` runs in `main` before Tauri, Tokio or any other thread starts.

use std::ffi::OsStr;
use std::time::Duration;

/// Printed around the login shell's environment, so start-up noise can be skipped.
pub const BEGIN: &str = "LABMATE_PATH_BEGIN";
pub const END: &str = "LABMATE_PATH_END";

/// How long the login shell may take, in all, to print its environment and exit.
pub const LIMIT: Duration = Duration::from_secs(3);

/// The most output read from the login shell. Past this, the shell is stopped.
pub const MAX_BYTES: usize = 1_000_000;

/// Variables that describe the shell's own session, not the user's environment.
const SKIP: [&str; 5] = ["PWD", "OLDPWD", "SHLVL", "_", "TERM"];

/// The shell's start-up prints, then this prints the environment between the markers.
const LOGIN_COMMAND: &str =
    "printf '%s' 'LABMATE_PATH_BEGIN'; /usr/bin/env -0; printf '%s' 'LABMATE_PATH_END'";

/// The variables to set, given whether `TERM` is set, what the login shell printed, and the
/// app's current environment. PATH is merged (the shell's entries first); other variables are
/// taken only where the app does not have them. Nothing is returned for a terminal launch.
/// A variable whose value is not UTF-8 is skipped, and a PATH entry that is not UTF-8 is
/// dropped: a value with `�` in it would be worse than none.
pub fn decide(
    term_set: bool,
    login_output: impl AsRef<[u8]>,
    current: &[(String, String)],
) -> Vec<(String, String)> {
    if term_set {
        return Vec::new();
    }
    let Some(login) = between(login_output.as_ref()) else {
        return Vec::new();
    };
    let has = |name: &str| current.iter().any(|(n, _)| n == name);
    let current_path = current
        .iter()
        .find(|(n, _)| n == "PATH")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let mut out = Vec::new();
    let mut login_path: Option<String> = None;
    for (name, value) in parse_env(login) {
        if name == "PATH" {
            login_path = Some(
                value
                    .split(|b| *b == b':')
                    .filter_map(|part| std::str::from_utf8(part).ok())
                    .collect::<Vec<_>>()
                    .join(":"),
            );
        } else if !SKIP.contains(&name)
            && !has(name)
            && let Ok(text) = std::str::from_utf8(value)
        {
            out.push((name.to_string(), text.to_string()));
        }
    }
    if let Some(login_path) = login_path.filter(|p| !p.is_empty()) {
        let merged = merge(&login_path, current_path);
        if merged != current_path {
            out.push(("PATH".to_string(), merged));
        }
    }
    out
}

/// The bytes between the markers, or `None` when either is missing.
fn between(bytes: &[u8]) -> Option<&[u8]> {
    let start = find(bytes, BEGIN.as_bytes())? + BEGIN.len();
    let rest = &bytes[start..];
    let end = find(rest, END.as_bytes())?;
    Some(&rest[..end])
}

/// The text between the markers, or `None` when either is missing or the text is not UTF-8.
pub fn between_markers(text: &str) -> Option<&str> {
    std::str::from_utf8(between(text.as_bytes())?).ok()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// `NAME=VALUE` entries separated by NUL bytes. A value may hold `=` and newlines. An entry
/// whose name is not a normal variable name, or not UTF-8, is skipped; the value stays as bytes.
fn parse_env(bytes: &[u8]) -> Vec<(&str, &[u8])> {
    bytes
        .split(|b| *b == 0)
        .filter_map(|entry| {
            let eq = entry.iter().position(|b| *b == b'=')?;
            let name = std::str::from_utf8(&entry[..eq]).ok()?;
            valid_name(name).then_some((name, &entry[eq + 1..]))
        })
        .collect()
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The login shell's entries first, then the current ones not already there.
fn merge(login: &str, current: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in login.split(':').chain(current.split(':')) {
        if !part.is_empty() && !out.contains(&part) {
            out.push(part);
        }
    }
    out.join(":")
}

/// `$SHELL`, else zsh, which is macOS's default shell.
pub fn shell_from_env(shell: Option<std::ffi::OsString>) -> std::ffi::OsString {
    shell
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| std::ffi::OsString::from("/bin/zsh"))
}

/// What the app should set. The login shell is started only when `term_set` is false.
#[cfg(unix)]
pub fn plan(term_set: bool, shell: &OsStr, current: &[(String, String)]) -> Vec<(String, String)> {
    if term_set {
        return Vec::new();
    }
    let output = capture_login_output(shell, LIMIT);
    decide(false, &output, current)
}

/// Sets the process's environment from the login shell, when a Finder launch lacks it. Call it
/// first in `main`.
#[cfg(unix)]
pub fn fix() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let term_set = std::env::var_os("TERM").is_some();
    let current: Vec<(String, String)> = std::env::vars_os()
        .map(|(n, v)| {
            (
                n.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect();
    let shell = shell_from_env(std::env::var_os("SHELL"));
    for (name, value) in plan(term_set, &shell, &current) {
        // SAFETY: `fix` runs in `main` before any other thread exists, so no thread can read
        // the environment while it changes. The helper thread that read the shell's pipe only
        // reads the pipe and never touches the environment.
        unsafe { std::env::set_var(name, value) };
    }
}

#[cfg(not(unix))]
pub fn fix() {}

/// Runs the login shell and returns what it printed. The output is read until the end marker,
/// the `limit`, or `MAX_BYTES`. After the end marker the shell is given the rest of the `limit`
/// to exit, and any background job it started is left alone. Only if it has not exited by then,
/// or nothing was read, is its whole process group killed.
#[cfg(unix)]
pub fn capture_login_output(shell: &OsStr, limit: Duration) -> Vec<u8> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Instant;

    let deadline = Instant::now() + limit;
    let mut child = match Command::new(shell)
        .arg("-ilc")
        .arg(LOGIN_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Its own process group, so a hanging start-up can be killed with everything it started.
        .process_group(0)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Vec::new(),
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    };
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut bytes: Vec<u8> = Vec::new();
    let mut found = false;
    while Instant::now() < deadline && bytes.len() < MAX_BYTES {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(chunk) => {
                // Only the new bytes, and the end marker's length before them, can hold the marker.
                let from = bytes.len().saturating_sub(END.len());
                bytes.extend(chunk);
                if contains(&bytes[from..], END.as_bytes()) {
                    found = true;
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let exited = if found {
        wait_until(&mut child, deadline)
    } else {
        false
    };
    if !exited {
        kill_group(child.id());
        let _ = child.kill();
        let _ = child.wait();
    }
    bytes
}

/// Whether the child exits before `deadline`.
#[cfg(unix)]
fn wait_until(child: &mut std::process::Child, deadline: std::time::Instant) -> bool {
    use std::time::Instant;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => return false,
        }
    }
}

#[cfg(unix)]
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Kills the process group `pid` leads. `kill` is used so no libc binding is needed; a failure
/// means the group has already gone, which is what was wanted.
#[cfg(unix)]
fn kill_group(pid: u32) {
    let _ = std::process::Command::new("/bin/kill")
        .arg("-KILL")
        .arg("--")
        .arg(format!("-{pid}"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}
