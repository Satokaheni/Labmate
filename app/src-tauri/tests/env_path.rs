//! Tests for `env_path`, kept out of the source file to hold its line limit.

use labmate_app::env_path::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;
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
        login("PATH=/opt/x\0FOO=1\0"),
        &[pair("PATH", "/usr/bin")],
    );
    assert!(out.is_empty());
}

#[test]
fn path_is_merged_with_the_login_entries_first() {
    let out = decide(
        false,
        login("PATH=/opt/homebrew/bin:/usr/bin\0"),
        &[pair("PATH", "/usr/bin:/bin")],
    );
    assert_eq!(get(&out, "PATH"), Some("/opt/homebrew/bin:/usr/bin:/bin"));
}

#[test]
fn variables_the_app_lacks_are_taken_and_those_it_has_are_kept() {
    let out = decide(
        false,
        login("PATH=/usr/bin\0OPENAI_KEY=sk-test\0HOME=/elsewhere\0"),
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
        login("PATH=/usr/bin\0PWD=/x\0OLDPWD=/y\0SHLVL=3\0_=/usr/bin/env\0TERM=xterm\0"),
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
        login("PATH=/usr/bin\0CERT=-----BEGIN=x\nline two\0"),
        &[pair("PATH", "/usr/bin")],
    );
    assert_eq!(get(&out, "CERT"), Some("-----BEGIN=x\nline two"));
}

#[test]
fn a_name_that_is_not_a_normal_variable_name_is_skipped() {
    let out = decide(
        false,
        login("PATH=/usr/bin\0BAD-NAME=1\0 SPACED=2\0=novalue\x001X=3\0GOOD_1=4\0"),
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
    assert!(decide(false, login(""), &[pair("PATH", "/usr/bin")]).is_empty());
    assert!(decide(false, "no markers here", &[pair("PATH", "/usr/bin")]).is_empty());
}

#[test]
fn markers_are_parsed_out_of_a_noisy_start_up() {
    // Text before the start marker and after the end marker is ignored, so PATH comes only from
    // between the markers.
    let noisy = format!("welcome!\nWarning: slow\n{BEGIN}PATH=/a:/b\0{END}\nbye\n");
    let set = decide(false, &noisy, &[pair("PATH", "/usr/bin")]);
    assert_eq!(get(&set, "PATH"), Some("/a:/b:/usr/bin"));
    // A start-up without the markers changes nothing.
    assert!(decide(false, "PATH=/x\0", &[pair("PATH", "/usr/bin")]).is_empty());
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
fn a_fast_endless_start_up_is_stopped_at_the_byte_cap() {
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

#[test]
fn a_variable_whose_value_is_not_utf8_is_skipped() {
    let mut output = b"LABMATE_PATH_BEGIN".to_vec();
    output.extend_from_slice(b"GOOD=1\0BAD=\xff\xfe\0PATH=/usr/bin\0LABMATE_PATH_END");
    let set = decide(false, output, &[pair("PATH", "/usr/bin")]);
    assert_eq!(get(&set, "GOOD"), Some("1"));
    assert_eq!(get(&set, "BAD"), None);
}

#[test]
fn a_path_entry_that_is_not_utf8_is_skipped_and_the_rest_kept() {
    let mut output = b"LABMATE_PATH_BEGIN".to_vec();
    output.extend_from_slice(b"PATH=/opt/\xff:/usr/local/bin\0LABMATE_PATH_END");
    let set = decide(false, output, &[pair("PATH", "/usr/bin")]);
    assert_eq!(get(&set, "PATH"), Some("/usr/local/bin:/usr/bin"));
}

#[test]
fn a_slow_endless_start_up_is_stopped_by_the_time_limit_alone() {
    // A byte every 50 ms: far below the byte cap in the time allowed, so only the deadline can
    // end the read.
    let dir = tempfile::tempdir().unwrap();
    let shell = fake_shell(dir.path(), "while :; do printf x; sleep 0.05; done");
    let started = Instant::now();
    let set = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "returned after {took:?}");
    assert!(set.is_empty(), "no marker, so nothing changes");
}

#[test]
fn a_silent_start_up_is_stopped_by_the_time_limit() {
    // Prints nothing for a minute: only the time limit can end the wait for output.
    let dir = tempfile::tempdir().unwrap();
    let shell = fake_shell(dir.path(), "sleep 60");
    let started = Instant::now();
    let set = plan(false, shell.as_os_str(), &[pair("PATH", "/usr/bin")]);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "returned after {took:?}");
    assert!(set.is_empty());
}
