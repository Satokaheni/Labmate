//! Spawning a command in its own process group, capturing its output, and killing the whole
//! tree on timeout, cancel or drop. Shared by the `shell` tool and the test runner.

use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use command_group::AsyncCommandGroup;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::{ToolCtx, cap};

/// Bytes kept from the start of each stream.
const HEAD_MAX: usize = 4 * 1024 * 1024;
/// Bytes kept from the end of each stream (rolling). The pipe is always drained, so the child
/// never blocks, and memory stays bounded.
const TAIL_MAX: usize = 4 * 1024 * 1024;
/// How long to wait for the output readers after the process group is dead.
const DRAIN_GRACE: Duration = Duration::from_secs(2);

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

    /// Everything kept (head then tail), uncapped; a newline joins them when bytes were dropped.
    fn full(&self) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        let mut text = String::from_utf8_lossy(&self.head).into_owned();
        if self.dropped > 0 {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&tail));
        text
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

/// What a captured run produced. `stdout` and `stderr` are each already limited to half of
/// `ToolCtx::max_output_chars`, with a marker naming any omitted bytes.
pub(crate) struct Captured {
    /// `None` when the process was killed, terminated by a signal, or never ran.
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub stdout: String,
    pub stderr: String,
    /// All of stdout that was kept (head and rolling tail, uncapped), for parsers.
    pub full_stdout: String,
    /// True when stdout was longer than the capture buffers and bytes in the middle are lost.
    pub stdout_truncated: bool,
    /// Set when the process could not be started or waited on.
    pub error: Option<String>,
}

/// Run `cmd` (stdio and working directory are set here), capture its output, and enforce
/// `timeout` and `ctx.cancel`. The whole process group is dead when this returns or is dropped.
pub(crate) async fn run_captured(mut cmd: Command, ctx: &ToolCtx, timeout: Duration) -> Captured {
    cmd.current_dir(&ctx.workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // `kill_on_drop` closes the job object on Windows; on unix `GroupGuard` does the same.
    let mut child = match cmd.group().kill_on_drop(true).spawn() {
        Ok(c) => c,
        Err(e) => {
            return Captured {
                exit_code: None,
                timed_out: false,
                cancelled: false,
                stdout: String::new(),
                stderr: String::new(),
                full_stdout: String::new(),
                stdout_truncated: false,
                error: Some(format!("failed to start command: {e}")),
            };
        }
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

    let half = ctx.max_output_chars / 2;
    // Take each lock once, outside the struct literal: its temporaries would live to the end of
    // the statement and a second lock of the same mutex would deadlock.
    let (stdout, full_stdout, stdout_truncated) = {
        let g = out.lock().unwrap();
        (g.render(half), g.full(), g.dropped > 0)
    };
    let mut captured = Captured {
        exit_code: None,
        timed_out: false,
        cancelled: false,
        stdout,
        stderr: err.lock().unwrap().render(half),
        full_stdout,
        stdout_truncated,
        error: None,
    };
    match end {
        End::Exited(Ok(status)) => captured.exit_code = status.code(),
        End::Exited(Err(e)) => captured.error = Some(format!("failed waiting for command: {e}")),
        End::TimedOut => captured.timed_out = true,
        End::Cancelled => captured.cancelled = true,
    }
    captured
}
