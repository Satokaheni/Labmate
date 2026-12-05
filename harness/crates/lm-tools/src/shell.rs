use std::time::Duration;

use lm_model::ToolSpec;
use serde_json::{Value, json};
use tokio::process::Command;

use crate::process::run_captured;
use crate::{Tool, ToolCtx, ToolOutput, opt_uint_arg, str_arg};

pub struct Shell;

#[async_trait::async_trait]
impl Tool for Shell {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "shell".into(),
            description: "Run a shell command in the workspace (sh -c, or cmd /C on Windows). \
                          Returns the exit code, stdout and stderr. A non-zero exit code is a \
                          normal result. On timeout the whole process tree is killed. \
                          Background processes started by the command are killed when it returns."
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
        let cmd = {
            let mut c = Command::new("cmd");
            c.arg("/C").raw_arg(&command);
            c
        };
        #[cfg(not(windows))]
        let cmd = {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&command);
            c
        };
        let c = run_captured(cmd, ctx, timeout).await;
        if let Some(e) = &c.error {
            return ToolOutput::err(e.clone());
        }
        let render = |head: &str| {
            format!(
                "{head}\n--- stdout ---\n{}\n--- stderr ---\n{}",
                c.stdout, c.stderr
            )
        };
        let meta = json!({"exit_code": c.exit_code, "timed_out": c.timed_out});
        let out = if c.timed_out {
            ToolOutput::err(render(&format!("timed out after {}s", timeout.as_secs())))
        } else if c.cancelled {
            ToolOutput::err(render("cancelled"))
        } else {
            let code = c.exit_code.map_or_else(
                || "none (terminated by signal)".to_string(),
                |c| c.to_string(),
            );
            ToolOutput::ok(render(&format!("exit_code: {code}")))
        };
        out.with_meta(meta)
    }
}
