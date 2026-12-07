//! `labmate chat`: goals from stdin, one conversation across them.

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::run::{CliError, Common, exit_code, setup};
use lm_core::agent::Status;
use lm_core::conversation::Conversation;
use lm_core::permissions::PermissionMode;

pub async fn chat(c: &Common, cancel: CancellationToken) -> i32 {
    let s = match setup(c) {
        Ok(s) => s,
        Err(CliError(msg)) => {
            eprintln!("labmate: {msg}");
            return 2;
        }
    };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut conv = Conversation::new(s.workspace.clone(), PermissionMode::WorkspaceWrite);
    loop {
        eprint!("> ");
        let line = tokio::select! {
            _ = cancel.cancelled() => return 130,
            l = lines.next_line() => l,
        };
        let line = match line {
            Ok(Some(l)) => l,
            Ok(None) => return 0,
            Err(e) => {
                eprintln!("labmate: cannot read stdin: {e}");
                return 2;
            }
        };
        let goal = line.trim();
        if goal == "/quit" {
            return 0;
        }
        if goal.is_empty() {
            continue;
        }
        let r = s.agent.run_turn(&mut conv, goal, cancel.clone()).await;
        println!("{}", r.answer);
        if r.status == Status::Cancelled {
            return exit_code(r.status);
        }
    }
}
