//! The `run_tests` tool: runs pytest or `cargo test` and reduces the output to counts plus
//! the first few failures with `file:line`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lm_model::ToolSpec;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use regex::Regex;
use serde_json::{Value, json};
use tokio::process::Command;

use crate::process::{Captured, run_captured};
use crate::{Tool, ToolCtx, ToolOutput, cap, opt_str_arg, opt_uint_arg, resolve_in_workspace};

/// Failure lines shown after the summary line.
const MAX_FAILURES: usize = 10;

pub struct RunTests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Runner {
    Pytest,
    Cargo,
}

impl Runner {
    fn name(self) -> &'static str {
        match self {
            Runner::Pytest => "pytest",
            Runner::Cargo => "cargo",
        }
    }
}

/// What a runner's output reduced to.
#[derive(Default)]
struct Results {
    total: u64,
    /// Skipped (pytest) or ignored (cargo) tests: counted in `total`, but they did not run.
    skipped: u64,
    failed: u64,
    errors: u64,
    compile_errors: u64,
    /// `file:line[:col] [test: ]message`, one per failure.
    failures: Vec<String>,
}

#[async_trait::async_trait]
impl Tool for RunTests {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "run_tests".into(),
            description: "Run the project's tests (pytest, or cargo test for Rust) and get a \
                          short structured summary: pass/fail counts and each failure with \
                          file:line. For a Cargo workspace, `package` tests one crate (cargo \
                          test -p); without it every crate in the workspace is built and tested. \
                          Prefer this over shell for running tests."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "A directory or test file inside the workspace (default \".\")"},
                    "runner": {"type": "string", "enum": ["auto", "pytest", "cargo"], "description": "auto picks cargo when path or a parent directory has a Cargo.toml, else pytest"},
                    "filter": {"type": "string", "description": "A pytest -k expression, or a cargo test name filter"},
                    "package": {"type": "string", "description": "Cargo only: the workspace crate to test (cargo test -p <package>)"},
                    "timeout_s": {"type": "integer", "description": "Timeout in seconds (1-1800); defaults to the configured shell timeout"}
                }
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let path = match opt_str_arg(&args, "path") {
            Ok(p) => p.unwrap_or_else(|| ".".into()),
            Err(e) => return ToolOutput::err(e),
        };
        let runner_arg = match opt_str_arg(&args, "runner") {
            Ok(r) => r.unwrap_or_else(|| "auto".into()),
            Err(e) => return ToolOutput::err(e),
        };
        let filter = match opt_str_arg(&args, "filter") {
            Ok(f) => f.filter(|f| !f.is_empty()),
            Err(e) => return ToolOutput::err(e),
        };
        let package = match opt_str_arg(&args, "package") {
            Ok(p) => p.filter(|p| !p.is_empty()),
            Err(e) => return ToolOutput::err(e),
        };
        let timeout = match opt_uint_arg(&args, "timeout_s") {
            Ok(Some(n)) => Duration::from_secs(n.clamp(1, 1800) as u64),
            Ok(None) => ctx.shell_timeout,
            Err(e) => return ToolOutput::err(e),
        };
        let resolved = match resolve_in_workspace(&ctx.workspace, &path) {
            Ok(p) => p,
            Err(e) => return ToolOutput::err(e),
        };
        if !resolved.exists() {
            return ToolOutput::err(format!("path `{path}` does not exist"));
        }
        let manifest = nearest_manifest(&ctx.workspace, &resolved);
        let runner = match runner_arg.as_str() {
            "auto" => {
                if manifest.is_some() {
                    Runner::Cargo
                } else {
                    Runner::Pytest
                }
            }
            "pytest" => Runner::Pytest,
            "cargo" => Runner::Cargo,
            other => {
                return ToolOutput::err(format!(
                    "invalid argument `runner`: expected auto, pytest or cargo, got `{other}`"
                ));
            }
        };

        match runner {
            Runner::Pytest if package.is_some() => ToolOutput::err(
                "`package` is cargo-only (cargo test -p); pytest has no packages to pick",
            ),
            Runner::Pytest => run_pytest(&path, &resolved, filter, ctx, timeout).await,
            Runner::Cargo => match manifest {
                Some(m) => run_cargo(&path, &m, package, filter, ctx, timeout).await,
                None => ToolOutput::err(format!("no Cargo.toml at or above `{path}`")),
            },
        }
    }
}

/// The nearest `Cargo.toml` at `start` (or its directory) or above it, never leaving `ws`.
fn nearest_manifest(ws: &Path, start: &Path) -> Option<PathBuf> {
    let root = ws.canonicalize().ok()?;
    let mut dir = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent()?.to_path_buf()
    };
    loop {
        if !dir.starts_with(&root) {
            return None;
        }
        let candidate = dir.join("Cargo.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn meta(runner: Runner, passed: bool, r: &Results, c: &Captured) -> Value {
    json!({
        "runner": runner.name(),
        "passed": passed,
        "total": r.total,
        "failed": r.failed,
        "errors": r.errors,
        "compile_errors": r.compile_errors,
        "exit_code": c.exit_code,
        "timed_out": c.timed_out,
    })
}

/// Turns a finished run into the tool result. `summary` for a failed run counts `failed +
/// errors`; compile errors replace it.
fn finish(
    runner: Runner,
    path: &str,
    timeout: Duration,
    results: Results,
    c: Captured,
    ctx: &ToolCtx,
) -> ToolOutput {
    let name = runner.name();
    let bad = results.failed + results.errors + results.compile_errors;
    let ran = results.total.saturating_sub(results.skipped);
    let passed = c.exit_code == Some(0) && ran > 0 && bad == 0;
    let m = meta(runner, passed, &results, &c);

    if c.cancelled {
        return ToolOutput::err("cancelled").with_meta(m);
    }
    if c.timed_out {
        let text = format!("TIMED OUT after {} s ({name})", timeout.as_secs());
        return ToolOutput::err(text).with_meta(m);
    }
    let summary = if results.compile_errors > 0 {
        format!("COMPILE ERROR: {} errors (cargo)", results.compile_errors)
    } else if results.failed + results.errors > 0 {
        format!(
            "FAILED: {} of {} tests ({name})",
            results.failed + results.errors,
            results.total
        )
    } else if ran == 0 && matches!(c.exit_code, Some(0) | Some(5)) {
        format!("NO TESTS: {name} found no tests in {path}")
    } else if c.exit_code != Some(0) {
        // The runner failed without a test failing: usage error, bad manifest, crash.
        // cargo's stdout is JSON build records; its stderr holds the real diagnosis. For
        // pytest, stderr goes last so it is what survives the line limit.
        let text = match runner {
            Runner::Cargo => c.stderr.clone(),
            Runner::Pytest => format!("{}\n{}", c.stdout, c.stderr),
        };
        let tail = tail_lines(&text, 20);
        // When tests ran and none failed, something else died: in cargo, a test binary that
        // crashed or could not load. Still not a pass.
        let cause = match runner {
            Runner::Cargo => ": a test binary crashed or could not start",
            Runner::Pytest => "",
        };
        let head = match (ran > 0, c.exit_code) {
            (true, Some(n)) => {
                format!("{name} exited with code {n} after {ran} tests ran and none failed{cause}")
            }
            (true, None) => {
                format!(
                    "{name} was stopped by a signal after {ran} tests ran and none failed{cause}"
                )
            }
            (false, Some(n)) => format!("{name} stopped with exit code {n} without a test result"),
            (false, None) => format!("{name} stopped with a signal without a test result"),
        };
        return ToolOutput::err(cap(&format!("{head}\n{tail}"), ctx.max_output_chars)).with_meta(m);
    } else {
        format!("PASSED: {} tests ({name})", results.total)
    };
    let mut content = summary;
    for line in results.failures.iter().take(MAX_FAILURES) {
        content.push_str("\n- ");
        content.push_str(line);
    }
    if c.stdout_truncated {
        content.push_str("\n(output was too long to keep whole; counts may be incomplete)");
    }
    ToolOutput::ok(cap(&content, ctx.max_output_chars)).with_meta(m)
}

fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

// ---- pytest ----

static JUNIT_SEQ: AtomicU64 = AtomicU64::new(0);

async fn run_pytest(
    path: &str,
    resolved: &Path,
    filter: Option<String>,
    ctx: &ToolCtx,
    timeout: Duration,
) -> ToolOutput {
    let xml = std::env::temp_dir().join(format!(
        "labmate-junit-{}-{}.xml",
        std::process::id(),
        JUNIT_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let python = if cfg!(windows) { "python" } else { "python3" };
    let mut cmd = Command::new(python);
    cmd.args(["-m", "pytest"])
        .arg(resolved)
        .args(["-q", "-p", "no:cacheprovider"])
        .arg(format!("--junitxml={}", xml.display()));
    if let Some(f) = &filter {
        cmd.arg("-k").arg(f);
    }
    let c = run_captured(cmd, ctx, timeout).await;
    let junit = std::fs::read_to_string(&xml).ok();
    let _ = std::fs::remove_file(&xml);

    if let Some(e) = &c.error {
        return ToolOutput::err(format!("{python} could not be run: {e}"));
    }
    if !c.timed_out
        && !c.cancelled
        && (c.stderr.contains("No module named pytest")
            || c.stdout.contains("No module named pytest"))
    {
        return ToolOutput::err("pytest is not installed for python3");
    }
    let results = junit.as_deref().map(parse_junit).unwrap_or_default();
    finish(Runner::Pytest, path, timeout, results, c, ctx)
}

fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == key.as_bytes())
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

fn attr_u64(e: &BytesStart, key: &str) -> u64 {
    attr(e, key)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0)
}

#[derive(Default)]
struct Case {
    name: String,
    file: Option<String>,
    line: Option<u64>,
    message: String,
    body: String,
    bad: bool,
}

/// Counts and failures from a JUnit XML report as written by pytest.
fn parse_junit(xml: &str) -> Results {
    let traceback = Regex::new(r"(?m)^(\S+\.py):(\d+): ").unwrap();
    let mut out = Results::default();
    let mut reader = Reader::from_str(xml);
    let mut case: Option<Case> = None;
    let mut in_bad = false;
    loop {
        let event = match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(ev) => ev,
        };
        match event {
            Event::Start(e) | Event::Empty(e) if e.name().as_ref() == b"testsuite" => {
                out.total += attr_u64(&e, "tests");
                out.skipped += attr_u64(&e, "skipped");
                out.failed += attr_u64(&e, "failures");
                out.errors += attr_u64(&e, "errors");
            }
            Event::Start(e) | Event::Empty(e) if e.name().as_ref() == b"testcase" => {
                case = Some(Case {
                    name: attr(&e, "name").unwrap_or_default(),
                    file: attr(&e, "file"),
                    line: attr(&e, "line").and_then(|l| l.parse().ok()),
                    ..Case::default()
                });
            }
            Event::Start(e) if matches!(e.name().as_ref(), b"failure" | b"error") => {
                if let Some(c) = case.as_mut() {
                    c.bad = true;
                    c.message = attr(&e, "message").unwrap_or_default();
                }
                in_bad = true;
            }
            Event::Empty(e) if matches!(e.name().as_ref(), b"failure" | b"error") => {
                if let Some(c) = case.as_mut() {
                    c.bad = true;
                    c.message = attr(&e, "message").unwrap_or_default();
                }
            }
            Event::Text(t) if in_bad => {
                if let (Some(c), Ok(text)) = (case.as_mut(), t.unescape()) {
                    c.body.push_str(&text);
                }
            }
            Event::CData(t) if in_bad => {
                if let Some(c) = case.as_mut() {
                    c.body.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::End(e) if matches!(e.name().as_ref(), b"failure" | b"error") => in_bad = false,
            Event::End(e) if e.name().as_ref() == b"testcase" => {
                in_bad = false;
                if let Some(c) = case.take().filter(|c| c.bad) {
                    out.failures.push(describe_case(&c, &traceback));
                }
            }
            _ => {}
        }
    }
    out
}

/// `file:line test: message`. The traceback's last `file.py:N:` is the line that failed; the
/// testcase's own `line` attribute (the test's definition) is the fallback.
fn describe_case(c: &Case, traceback: &Regex) -> String {
    let located = traceback
        .captures_iter(&c.body)
        .last()
        .map(|m| (m[1].to_string(), m[2].to_string()));
    let place = match (located, &c.file, c.line) {
        (Some((f, l)), _, _) => format!("{f}:{l}"),
        (None, Some(f), Some(l)) => format!("{f}:{l}"),
        (None, Some(f), None) => f.clone(),
        (None, None, _) => "?".to_string(),
    };
    let message = first_line(&c.message);
    format!("{place} {}: {message}", c.name)
}

// ---- cargo ----

async fn run_cargo(
    path: &str,
    manifest: &Path,
    package: Option<String>,
    filter: Option<String>,
    ctx: &ToolCtx,
    timeout: Duration,
) -> ToolOutput {
    let mut cmd = Command::new("cargo");
    cmd.args([
        "test",
        "--no-fail-fast",
        "--message-format=json",
        "--manifest-path",
    ])
    .arg(manifest);
    if let Some(p) = &package {
        cmd.arg("-p").arg(p);
    }
    if let Some(f) = &filter {
        cmd.arg(f);
    }
    let c = run_captured(cmd, ctx, timeout).await;
    if let Some(e) = &c.error {
        let lower = e.to_lowercase();
        let missing = ["no such file", "not found", "cannot find"]
            .iter()
            .any(|m| lower.contains(m));
        return ToolOutput::err(if missing {
            "cargo is not on PATH".to_string()
        } else {
            format!("cargo could not be run: {e}")
        });
    }
    let results = parse_cargo(&c.full_stdout);
    finish(Runner::Cargo, path, timeout, results, c, ctx)
}

/// Compile errors from the JSON `compiler-message` records, test results from libtest's text.
fn parse_cargo(stdout: &str) -> Results {
    let result_line = Regex::new(r"^test (.+?) \.\.\. (ok|FAILED|ignored)").unwrap();
    let section = Regex::new(r"^---- (.+) stdout ----$").unwrap();
    let panic_at = Regex::new(r"panicked at (.+?):(\d+):\d+:?$").unwrap();

    let mut out = Results::default();
    let mut compile: Vec<String> = Vec::new();
    let mut failed_tests: Vec<String> = Vec::new();
    // test name -> (file:line, message)
    let mut panics: Vec<(String, String, String)> = Vec::new();
    let mut current: Option<String> = None;
    let mut want_message: Option<usize> = None;

    for line in stdout.lines() {
        if line.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<Value>(line)
                && let Some(text) = compile_error(&v)
                && !compile.contains(&text)
            {
                compile.push(text);
            }
            continue;
        }
        if let Some(m) = result_line.captures(line) {
            out.total += 1;
            match &m[2] {
                "FAILED" => {
                    out.failed += 1;
                    failed_tests.push(m[1].to_string());
                }
                "ignored" => out.skipped += 1,
                _ => {}
            }
            continue;
        }
        if let Some(m) = section.captures(line) {
            current = Some(m[1].to_string());
            want_message = None;
            continue;
        }
        if let Some(i) = want_message.take() {
            panics[i].2 = line.trim().to_string();
            continue;
        }
        if let (Some(name), Some(m)) = (&current, panic_at.captures(line))
            && !panics.iter().any(|p| &p.0 == name)
        {
            panics.push((name.clone(), format!("{}:{}", &m[1], &m[2]), String::new()));
            want_message = Some(panics.len() - 1);
        }
    }

    out.compile_errors = compile.len() as u64;
    if out.compile_errors > 0 {
        out.failures = compile;
        return out;
    }
    for name in failed_tests {
        out.failures
            .push(match panics.iter().find(|p| p.0 == name) {
                Some((_, place, msg)) => format!("{place} {name}: {msg}"),
                None => format!("{name}: FAILED"),
            });
    }
    out
}

/// `file:line:col message` for a `compiler-message` record with level `error`.
fn compile_error(v: &Value) -> Option<String> {
    if v.get("reason")?.as_str()? != "compiler-message" {
        return None;
    }
    let m = v.get("message")?;
    if m.get("level")?.as_str()? != "error" {
        return None;
    }
    let text = first_line(m.get("message")?.as_str()?);
    // rustc's closing "aborting due to N previous errors" is not an error of its own.
    if text.starts_with("aborting due to") || text.starts_with("could not compile") {
        return None;
    }
    let span = m
        .get("spans")?
        .as_array()?
        .iter()
        .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true));
    Some(match span {
        Some(s) => format!(
            "{}:{}:{} {text}",
            s.get("file_name")?.as_str()?,
            s.get("line_start")?.as_u64()?,
            s.get("column_start")?.as_u64()?
        ),
        None => text,
    })
}
