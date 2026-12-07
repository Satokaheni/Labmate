//! `labmate chat`: goals from stdin, one conversation across them.

use tokio_util::sync::CancellationToken;

use crate::approve;
use crate::run::{CliError, Common, exit_code, setup};
use lm_core::agent::Status;
use lm_core::conversation::Conversation;
use lm_core::permissions::PermissionMode;

const NO_TERMINAL_WARNING: &str = "labmate: no terminal to answer approvals; shell and run_tests will be refused (use --permission full-access to allow them)";

pub async fn chat(c: &Common, resume: Option<&str>, cancel: CancellationToken) -> i32 {
    let s = match setup(c, PermissionMode::WorkspaceWrite, resume) {
        Ok(s) => s,
        Err(CliError(msg)) => {
            eprintln!("labmate: {msg}");
            return 2;
        }
    };
    let mode = s.mode;
    let (lines, reader) = approve::spawn_stdin();
    let terminal = approve::terminal_attached();
    let agent = s.agent.with_approver(approve::approver(&lines, terminal));

    let (mut conv, mut announced) = match s.resumed {
        Some(row) => match agent.resume(&row.id.0, mode) {
            Ok(conv) => {
                eprintln!(
                    "resuming \"{}\" ({} turn{}) in {}",
                    row.title,
                    row.turns,
                    if row.turns == 1 { "" } else { "s" },
                    conv.workspace.display()
                );
                (conv, true)
            }
            Err(e) => {
                eprintln!("labmate: {e}");
                return 2;
            }
        },
        None => (Conversation::new(s.workspace.clone(), mode), false),
    };
    if !terminal && mode == PermissionMode::WorkspaceWrite {
        eprintln!("{NO_TERMINAL_WARNING}");
    }

    loop {
        eprint!("> ");
        let line = tokio::select! {
            _ = cancel.cancelled() => return 130,
            l = async { lines.lock().await.recv().await } => l,
        };
        let Some(line) = line else {
            // End of input: a read error on stdin is exit 2, a clean end is exit 0.
            return match reader.await {
                Ok(Err(e)) => {
                    eprintln!("labmate: cannot read stdin: {e}");
                    2
                }
                _ => 0,
            };
        };
        let goal = line.trim();
        if goal == "/quit" {
            return 0;
        }
        if goal.is_empty() {
            continue;
        }
        let r = agent.run_turn(&mut conv, goal, cancel.clone()).await;
        println!("{}", r.answer);
        if let Some(id) = conv.id().filter(|_| !announced) {
            eprintln!("[conversation {}]", id.0);
            announced = true;
        }
        if r.status == Status::Cancelled {
            return exit_code(r.status);
        }
    }
}
