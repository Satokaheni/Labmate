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
pub fn decide(
    term_set: bool,
    login_output: &str,
    current: &[(String, String)],
) -> Vec<(String, String)> {
    if term_set {
        return Vec::new();
    }
    let Some(login) = between_markers(login_output) else {
        return Vec::new();
    };
    let has = |name: &str| current.iter().any(|(n, _)| n == name);
    let current_path = current
        .iter()
        .find(|(n, _)| n == "PATH")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let mut out = Vec::new();
    let mut login_path: Option<&str> = None;
    for (name, value) in parse_env(login) {
        if name == "PATH" {
            login_path = Some(value);
        } else if !SKIP.contains(&name) && !has(name) {
            out.push((name.to_string(), value.to_string()));
        }
    }
    if let Some(login_path) = login_path.filter(|p| !p.is_empty()) {
        let merged = merge(login_path, current_path);
        if merged != current_path {
            out.push(("PATH".to_string(), merged));
        }
    }
    out
}

/// The text between the markers, or `None` when either is missing.
pub fn between_markers(text: &str) -> Option<&str> {
    let start = text.find(BEGIN)? + BEGIN.len();
    let rest = &text[start..];
    let end = rest.find(END)?;
    Some(&rest[..end])
}

/// `NAME=VALUE` entries separated by NUL bytes. A value may hold `=` and newlines. An entry
/// whose name is not a normal variable name is skipped.
pub fn parse_env(text: &str) -> Vec<(&str, &str)> {
    text.split('\0')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(name, _)| valid_name(name))
        .collect()
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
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
pub fn capture_login_output(shell: &OsStr, limit: Duration) -> String {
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
    String::from_utf8_lossy(&bytes).into_owned()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    fn login(env: &str) -> String {
        format!("{BEGIN}{env}{END}")
    }

    fn get<'a>(set: &'a [(String, String)], name: &str) -> Option<&'a str> {
        set.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn a_terminal_launch_sets_nothing() {
        let out = decide(
            true,
            &login("PATH=/opt/x\0FOO=1\0"),
            &[pair("PATH", "/usr/bin")],
        );
        assert!(out.is_empty());
    }

    #[test]
    fn path_is_merged_with_the_login_entries_first() {
        let out = decide(
            false,
            &login("PATH=/opt/homebrew/bin:/usr/bin\0"),
            &[pair("PATH", "/usr/bin:/bin")],
        );
        assert_eq!(get(&out, "PATH"), Some("/opt/homebrew/bin:/usr/bin:/bin"));
    }

    #[test]
    fn variables_the_app_lacks_are_taken_and_those_it_has_are_kept() {
        let out = decide(
            false,
            &login("PATH=/usr/bin\0OPENAI_KEY=sk-test\0HOME=/elsewhere\0"),
            &[pair("PATH", "/usr/bin"), pair("HOME", "/Users/me")],
        );
        assert_eq!(get(&out, "OPENAI_KEY"), Some("sk-test"));
        assert_eq!(
            get(&out, "HOME"),
            None,
            "a variable the app has is not overwritten"
        );
    }

    #[test]
    fn session_variables_are_never_taken() {
        let out = decide(
            false,
            &login("PATH=/usr/bin\0PWD=/x\0OLDPWD=/y\0SHLVL=3\0_=/usr/bin/env\0TERM=xterm\0"),
            &[pair("PATH", "/usr/bin")],
        );
        for name in ["PWD", "OLDPWD", "SHLVL", "_", "TERM"] {
            assert_eq!(get(&out, name), None, "{name} is skipped");
        }
    }

    #[test]
    fn values_with_newlines_and_equals_signs_are_kept_whole() {
        let out = decide(
            false,
            &login("PATH=/usr/bin\0CERT=-----BEGIN=x\nline two\0"),
            &[pair("PATH", "/usr/bin")],
        );
        assert_eq!(get(&out, "CERT"), Some("-----BEGIN=x\nline two"));
    }

    #[test]
    fn a_name_that_is_not_a_normal_variable_name_is_skipped() {
        let out = decide(
            false,
            &login("PATH=/usr/bin\0BAD-NAME=1\0 SPACED=2\0=novalue\x001X=3\0GOOD_1=4\0"),
            &[pair("PATH", "/usr/bin")],
        );
        assert_eq!(get(&out, "BAD-NAME"), None);
        assert_eq!(get(&out, " SPACED"), None);
        assert_eq!(get(&out, "1X"), None);
        assert_eq!(get(&out, "GOOD_1"), Some("4"));
    }

    #[test]
    fn an_empty_or_unmarked_result_changes_nothing() {
        assert!(decide(false, "", &[pair("PATH", "/usr/bin")]).is_empty());
        assert!(decide(false, &login(""), &[pair("PATH", "/usr/bin")]).is_empty());
        assert!(decide(false, "no markers here", &[pair("PATH", "/usr/bin")]).is_empty());
    }

    #[test]
    fn markers_are_parsed_out_of_a_noisy_start_up() {
        let noisy = format!("welcome!\nWarning: slow\n{BEGIN}PATH=/a:/b\0{END}\nbye\n");
        assert_eq!(between_markers(&noisy), Some("PATH=/a:/b\0"));
        assert_eq!(between_markers("no markers here"), None);
    }

    #[test]
    fn an_unset_shell_means_zsh() {
        assert_eq!(shell_from_env(None), std::ffi::OsString::from("/bin/zsh"));
        assert_eq!(
            shell_from_env(Some(std::ffi::OsString::new())),
            std::ffi::OsString::from("/bin/zsh")
        );
    }

    /// A shell stand-in: runs the given body, which may print noise and must not need `$2`.
    fn fake_shell(dir: &Path, body: &str) -> std::path::PathBuf {
        let path = dir.join("shell");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// A fake shell that prints the marker text itself, as a real login shell would for its
    /// environment, after some start-up noise.
    fn printing_shell(dir: &Path, extra: &str) -> std::path::PathBuf {
        fake_shell(
            dir,
            &format!(
                "echo 'banner from the rc file'\necho 'a warning' >&2\n{extra}\nprintf '%s' '{BEGIN}'; printf 'PATH=/from/login:/usr/bin\\0NEWVAR=yes\\0'; printf '%s' '{END}'"
            ),
        )
    }

    #[test]
    fn a_noisy_login_shell_gives_its_environment_between_the_markers() {
        let dir = tempfile::tempdir().unwrap();
        let shell = printing_shell(dir.path(), "");
        let set = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
        assert_eq!(get(&set, "PATH"), Some("/from/login:/usr/bin"));
        assert_eq!(get(&set, "NEWVAR"), Some("yes"));
    }

    #[test]
    fn a_terminal_launch_does_not_start_the_login_shell() {
        let dir = tempfile::tempdir().unwrap();
        let flag = dir.path().join("started");
        let shell = printing_shell(dir.path(), &format!("touch {}", flag.display()));
        let set = plan(true, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
        assert!(set.is_empty());
        assert!(!flag.exists(), "the login shell was started");
    }

    #[test]
    fn a_finder_launch_does_start_the_login_shell() {
        // The counterpart of the test above: the same shell is run when TERM is unset.
        let dir = tempfile::tempdir().unwrap();
        let flag = dir.path().join("started");
        let shell = printing_shell(dir.path(), &format!("touch {}", flag.display()));
        let _ = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
        assert!(flag.exists(), "the login shell should be started");
    }

    #[test]
    fn an_endless_start_up_file_is_stopped_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let shell = fake_shell(dir.path(), "while :; do echo 'still asking y or n'; done");
        let started = Instant::now();
        let set = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(4), "returned after {took:?}");
        assert!(set.is_empty(), "no marker, so nothing changes");
    }

    #[test]
    fn a_shell_that_prints_without_end_is_stopped_at_the_byte_cap() {
        let dir = tempfile::tempdir().unwrap();
        let shell = fake_shell(dir.path(), "yes 'a line of output that is not a marker'");
        let started = Instant::now();
        let out = capture_login_output(shell.as_os_str(), LIMIT);
        assert!(started.elapsed() < Duration::from_secs(4));
        assert!(out.len() < MAX_BYTES + 4096, "read {} bytes", out.len());
    }

    #[test]
    fn a_hanging_login_shell_times_out_and_its_children_are_killed() {
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("child.pid");
        let shell = fake_shell(
            dir.path(),
            &format!("sleep 30 & echo $! > {}\nwait", pidfile.display()),
        );
        let started = Instant::now();
        let set = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(4), "returned after {took:?}");
        assert!(set.is_empty());
        let pid = fs::read_to_string(&pidfile).unwrap().trim().to_string();
        std::thread::sleep(Duration::from_millis(50));
        let alive = std::process::Command::new("/bin/kill")
            .arg("-0")
            .arg(&pid)
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "the shell's child {pid} is still running");
    }

    #[test]
    fn a_background_job_of_a_shell_that_exits_in_time_is_left_running() {
        let dir = tempfile::tempdir().unwrap();
        let flag = dir.path().join("done");
        let shell = printing_shell(
            dir.path(),
            &format!("(sleep 0.3; touch {}) &", flag.display()),
        );
        let _ = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
        std::thread::sleep(Duration::from_millis(800));
        assert!(
            flag.exists(),
            "a background job was killed after a clean exit"
        );
    }
}
