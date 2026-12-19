//! The PATH of a Finder launch. A Finder-started app gets launchd's short PATH, without the
//! folders a login shell adds (Homebrew, the user's own bin), so a `claude` command installed
//! there is not found. A terminal launch already has the right PATH, so it is left alone.
//!
//! `fix` runs in `main` before Tauri, Tokio or any other thread starts.

use std::ffi::{OsStr, OsString};
use std::time::Duration;

/// Printed around the login shell's PATH, so start-up noise can be skipped.
pub const BEGIN: &str = "LABMATE_PATH_BEGIN";
pub const END: &str = "LABMATE_PATH_END";

/// How long the login shell may take to print its PATH.
pub const LIMIT: Duration = Duration::from_secs(3);

/// The shell's start-up prints, then this command prints the PATH between the markers.
const LOGIN_COMMAND: &str =
    "printf '%s' 'LABMATE_PATH_BEGIN'; printf '%s' \"$PATH\"; printf '%s' 'LABMATE_PATH_END'";

/// The new PATH, or `None` to leave it. `term_set` is whether `TERM` is set (a terminal
/// launch); `login_output` is what the login shell printed, possibly partial or empty.
pub fn decide(term_set: bool, login_output: &str, current: &str) -> Option<String> {
    if term_set {
        return None;
    }
    let login = between_markers(login_output)?;
    if login.is_empty() {
        return None;
    }
    let merged = merge(login, current);
    (merged != current).then_some(merged)
}

/// The text between the markers, or `None` when either is missing.
pub fn between_markers(text: &str) -> Option<&str> {
    let start = text.find(BEGIN)? + BEGIN.len();
    let rest = &text[start..];
    let end = rest.find(END)?;
    Some(&rest[..end])
}

/// The login shell's entries first, then the current ones not already there.
pub fn merge(login: &str, current: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in login.split(':').chain(current.split(':')) {
        if !part.is_empty() && !out.contains(&part) {
            out.push(part);
        }
    }
    out.join(":")
}

/// `$SHELL`, else zsh, which is macOS's default shell.
pub fn shell_from_env(shell: Option<OsString>) -> OsString {
    shell
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| OsString::from("/bin/zsh"))
}

/// Sets the process's PATH when a login shell gives a better one. Call it first in `main`.
#[cfg(unix)]
pub fn fix() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let term_set = std::env::var_os("TERM").is_some();
    let current = std::env::var_os("PATH")
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shell = shell_from_env(std::env::var_os("SHELL"));
    let output = capture_login_output(&shell, LIMIT);
    if let Some(new) = decide(term_set, &output, &current) {
        // SAFETY: `fix` runs in `main` before any other thread exists, so no thread can read
        // the environment while it changes. The helper thread that read the shell's pipe only
        // reads the pipe and never touches the environment.
        unsafe { std::env::set_var("PATH", new) };
    }
}

#[cfg(not(unix))]
pub fn fix() {}

/// Runs the login shell and returns what it printed before the end marker, or before the
/// `limit`. The shell's whole process group is killed once its answer is read, or at the limit.
#[cfg(unix)]
pub fn capture_login_output(shell: &OsStr, limit: Duration) -> String {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Instant;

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
        Err(_) => return String::new(),
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return String::new();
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

    let deadline = Instant::now() + limit;
    let mut bytes = Vec::new();
    while !contains(&bytes, END.as_bytes()) {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(chunk) => bytes.extend(chunk),
            Err(_) => break,
        }
    }
    kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
    String::from_utf8_lossy(&bytes).into_owned()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    fn login(path: &str) -> String {
        format!("{BEGIN}{path}{END}")
    }

    #[test]
    fn a_terminal_launch_keeps_its_path() {
        assert_eq!(decide(true, &login("/opt/x:/usr/bin"), "/usr/bin"), None);
    }

    #[test]
    fn the_login_entries_come_first_then_the_current_ones_not_already_there() {
        let out = decide(false, &login("/opt/homebrew/bin:/usr/bin"), "/usr/bin:/bin");
        assert_eq!(out.as_deref(), Some("/opt/homebrew/bin:/usr/bin:/bin"));
    }

    #[test]
    fn markers_are_parsed_out_of_a_noisy_start_up() {
        let noisy = format!("welcome!\nWarning: slow\n{BEGIN}/a:/b{END}\nbye\n");
        assert_eq!(between_markers(&noisy), Some("/a:/b"));
        assert_eq!(between_markers("no markers here"), None);
        assert_eq!(decide(false, &noisy, "/b"), Some("/a:/b".to_string()));
    }

    #[test]
    fn an_empty_result_changes_nothing() {
        assert_eq!(decide(false, "", "/usr/bin"), None);
        assert_eq!(decide(false, &login(""), "/usr/bin:/usr/bin"), None);
    }

    #[test]
    fn an_unset_shell_means_zsh() {
        assert_eq!(shell_from_env(None), OsString::from("/bin/zsh"));
        assert_eq!(
            shell_from_env(Some(OsString::new())),
            OsString::from("/bin/zsh")
        );
        assert_eq!(
            shell_from_env(Some(OsString::from("/bin/bash"))),
            OsString::from("/bin/bash")
        );
    }

    /// A shell stand-in: prints noise, then runs the command it is given with `sh`.
    fn fake_shell(dir: &Path, body: &str) -> std::path::PathBuf {
        let path = dir.join("shell");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_noisy_login_shell_gives_its_path_between_the_markers() {
        let dir = tempfile::tempdir().unwrap();
        let shell = fake_shell(
            dir.path(),
            "echo 'banner from the rc file'\necho 'a warning' >&2\nsh -c \"$2\"",
        );
        // The fake runs the command with the test's PATH, so the output is that PATH.
        let out = capture_login_output(shell.as_os_str(), Duration::from_secs(3));
        let inner = between_markers(&out).expect("the markers come through");
        assert_eq!(inner, std::env::var("PATH").unwrap_or_default());
        assert!(
            !inner.contains("banner"),
            "start-up noise is outside the markers"
        );
    }

    #[test]
    fn a_hanging_login_shell_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let shell = fake_shell(dir.path(), "sleep 30");
        let started = Instant::now();
        let out = capture_login_output(shell.as_os_str(), Duration::from_millis(500));
        let took = started.elapsed();
        assert!(took < Duration::from_secs(3), "returned after {took:?}");
        assert_eq!(decide(false, &out, "/usr/bin"), None);
    }
}
