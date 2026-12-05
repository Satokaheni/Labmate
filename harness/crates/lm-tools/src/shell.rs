use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use command_group::AsyncCommandGroup;
use lm_model::ToolSpec;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::{Tool, ToolCtx, ToolOutput, cap, opt_uint_arg, str_arg};

/// Most bytes kept per stream. The pipe is still drained past this so the child never blocks.
const MAX_CAPTURE: usize = 8 * 1024 * 1024;
/// How long to wait for the output readers after the process group is dead.
const DRAIN_GRACE: Duration = Duration::from_secs(2);

pub struct Shell;

type Buf = Arc<Mutex<Vec<u8>>>;

fn spawn_reader<R>(mut pipe: R, buf: Buf) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut b = buf.lock().unwrap();
                    let room = MAX_CAPTURE.saturating_sub(b.len());
                    b.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
        }
    })
}

fn text(buf: &Buf) -> String {
    String::from_utf8_lossy(&buf.lock().unwrap()).into_owned()
}

fn render(head: &str, out: &Buf, err: &Buf, ctx: &ToolCtx) -> String {
    let half = ctx.result_chars / 2;
    format!(
        "{head}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        cap(&text(out), half),
        cap(&text(err), half)
    )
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

        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(&command);
            c
        } else {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&command);
            c
        };
        cmd.current_dir(&ctx.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.group_spawn() {
            Ok(c) => c,
            Err(e) => return ToolOutput::err(format!("failed to start command: {e}")),
        };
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
