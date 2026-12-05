use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use command_group::AsyncCommandGroup;
use lm_model::ToolSpec;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::{Tool, ToolCtx, ToolOutput, cap, opt_uint_arg, str_arg};

/// Bytes kept from the start of each stream.
const HEAD_MAX: usize = 4 * 1024 * 1024;
/// Bytes kept from the end of each stream (rolling). The pipe is always drained, so the child
/// never blocks, and memory stays bounded.
const TAIL_MAX: usize = 4 * 1024 * 1024;
/// How long to wait for the output readers after the process group is dead.
const DRAIN_GRACE: Duration = Duration::from_secs(2);

pub struct Shell;

/// Head bytes, a rolling tail, and a count of the bytes dropped between them.
#[derive(Default)]
struct Capture {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    dropped: u64,
}

impl Capture {
    fn push(&mut self, mut data: &[u8]) {
        if self.head.len() < HEAD_MAX {
            let n = data.len().min(HEAD_MAX - self.head.len());
            self.head.extend_from_slice(&data[..n]);
            data = &data[n..];
        }
        self.tail.extend(data);
        if self.tail.len() > TAIL_MAX {
            let excess = self.tail.len() - TAIL_MAX;
            self.tail.drain(..excess);
            self.dropped += excess as u64;
        }
    }

    /// Head and tail text, within `max_chars`, with a marker naming the omitted bytes.
    fn render(&self, max_chars: usize) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        let head = String::from_utf8_lossy(&self.head).into_owned();
        let tail = String::from_utf8_lossy(&tail).into_owned();
        if self.dropped == 0 {
            return cap(&(head + &tail), max_chars);
        }
        let head_n = max_chars / 2;
        let tail_n = max_chars - head_n;
        let head_end = head
            .char_indices()
            .nth(head_n)
            .map_or(head.len(), |(i, _)| i);
        let tail_chars = tail.chars().count();
        let tail_start = tail
            .char_indices()
            .nth(tail_chars.saturating_sub(tail_n))
            .map_or(tail.len(), |(i, _)| i);
        let total = head.len() as u64 + self.dropped + tail.len() as u64;
        let kept = (head_end + tail.len() - tail_start) as u64;
        format!(
            "{}\n…[{} bytes omitted]…\n{}",
            &head[..head_end],
            total - kept,
            &tail[tail_start..]
        )
    }
}

type Buf = Arc<Mutex<Capture>>;

fn spawn_reader<R>(mut pipe: R, buf: Buf) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.lock().unwrap().push(&chunk[..n]),
            }
        }
    })
}

fn render(head: &str, out: &Buf, err: &Buf, ctx: &ToolCtx) -> String {
    let half = ctx.result_chars / 2;
    format!(
        "{head}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        out.lock().unwrap().render(half),
        err.lock().unwrap().render(half)
    )
}

/// Kills the whole process group of the shell if the tool future is dropped before it finishes
/// (a tool grace that expires, a second Ctrl-C). Disarmed once the call has cleaned up itself.
#[cfg(unix)]
struct GroupGuard(Option<i32>);

#[cfg(unix)]
impl GroupGuard {
    fn new(pid: Option<u32>) -> Self {
        GroupGuard(pid.map(|p| p as i32))
    }

    /// SIGKILL the group now. A missing group (ESRCH) is fine: everything already exited.
    fn kill_now(&self) {
        if let Some(pgid) = self.0 {
            // SAFETY: killpg takes plain integers and has no memory effects.
            unsafe { libc::killpg(pgid, libc::SIGKILL) };
        }
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

#[cfg(unix)]
impl Drop for GroupGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
}

enum End {
    Exited(std::io::Result<std::process::ExitStatus>),
    TimedOut,
    Cancelled,
}

#[async_trait::async_trait]
impl Tool for Shell {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "shell".into(),
            description: "Run a shell command in the workspace (sh -c, or cmd /C on Windows). \
                          Returns the exit code, stdout and stderr. A non-zero exit code is a \
                          normal result. On timeout the whole process tree is killed."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "The command line to run"},
                    "timeout_s": {"type": "integer", "description": "Timeout in seconds (1-600); defaults to the configured shell timeout"}
                },
                "required": ["command"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let command = match str_arg(&args, "command") {
            Ok(c) => c,
            Err(e) => return ToolOutput::err(e),
        };
        let timeout = match opt_uint_arg(&args, "timeout_s") {
            Ok(Some(n)) => Duration::from_secs(n.clamp(1, 600) as u64),
            Ok(None) => ctx.shell_timeout,
            Err(e) => return ToolOutput::err(e),
        };

        // On Windows the command line goes through `raw_arg`: Rust's default MSVCRT quoting
        // (`\"`) is not understood by cmd.exe.
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("cmd");
            c.arg("/C").raw_arg(&command);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&command);
            c
        };
        cmd.current_dir(&ctx.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        // `kill_on_drop` closes the job object on Windows; on unix `GroupGuard` does the same.
        let mut child = match cmd.group().kill_on_drop(true).spawn() {
            Ok(c) => c,
            Err(e) => return ToolOutput::err(format!("failed to start command: {e}")),
        };
        #[cfg(unix)]
        let mut guard = GroupGuard::new(child.id());
        let out = Buf::default();
        let err = Buf::default();
        let mut readers = Vec::new();
        if let Some(p) = child.inner().stdout.take() {
            readers.push(spawn_reader(p, out.clone()));
        }
        if let Some(p) = child.inner().stderr.take() {
            readers.push(spawn_reader(p, err.clone()));
        }

        let end = tokio::select! {
            r = child.wait() => End::Exited(r),
            _ = tokio::time::sleep(timeout) => End::TimedOut,
            _ = ctx.cancel.cancelled() => End::Cancelled,
        };

        if matches!(end, End::TimedOut | End::Cancelled) {
            // Kill the whole group, then reap so no zombie is left behind.
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        // A normal exit can leave `cmd &` children behind; they must not outlive the call.
        // The leader is reaped, so a missing group (ESRCH) just means nothing was left.
        #[cfg(unix)]
        {
            guard.kill_now();
            guard.disarm();
        }
        // The pipes close once the group is gone. A process that escaped the group could keep
        // them open, so bound the wait and keep whatever was captured.
        for r in readers {
            let abort = r.abort_handle();
            if tokio::time::timeout(DRAIN_GRACE, r).await.is_err() {
                abort.abort();
            }
        }

        match end {
            End::Exited(Ok(status)) => {
                let code = status.code().map_or_else(
                    || "none (terminated by signal)".to_string(),
                    |c| c.to_string(),
                );
                ToolOutput::ok(render(&format!("exit_code: {code}"), &out, &err, ctx))
            }
            End::Exited(Err(e)) => ToolOutput::err(format!("failed waiting for command: {e}")),
            End::TimedOut => ToolOutput::err(render(
                &format!("timed out after {}s", timeout.as_secs()),
                &out,
                &err,
                ctx,
            )),
            End::Cancelled => ToolOutput::err(render("cancelled", &out, &err, ctx)),
        }
    }
}
