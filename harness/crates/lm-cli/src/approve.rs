//! Approvals at the terminal, and the one stdin reader that goals and answers share.

use std::io::{IsTerminal, Write};
use std::sync::Arc;

use lm_core::permissions::{ApprovalAnswer, ApprovalRequest, Approver, NoApprover};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;

/// The lines typed on stdin. Goals and approval answers both come from here, so they never
/// compete for stdin.
pub type Lines = Arc<Mutex<mpsc::Receiver<String>>>;

/// Starts the one stdin reader. Each line goes to the channel. The task ends at end of input
/// (dropping the sender) or with the read error it hit.
pub fn spawn_stdin() -> (Lines, JoinHandle<std::io::Result<()>>) {
    let (tx, rx) = mpsc::channel(16);
    let reader = tokio::spawn(async move {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Some(line) = lines.next_line().await? {
            if tx.send(line).await.is_err() {
                break;
            }
        }
        Ok(())
    });
    (Arc::new(Mutex::new(rx)), reader)
}

/// Whether both stdin and stderr are terminals, so a person can answer and see the question.
pub fn terminal_attached() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// The approver for `chat`: the terminal when one is attached, else nothing can answer.
pub fn approver(lines: &Lines, terminal: bool) -> Arc<dyn Approver> {
    if terminal {
        Arc::new(TerminalApprover {
            lines: lines.clone(),
        })
    } else {
        Arc::new(NoApprover)
    }
}

/// Asks on stderr and reads the answer from the shared stdin lines.
pub struct TerminalApprover {
    lines: Lines,
}

#[async_trait::async_trait]
impl Approver for TerminalApprover {
    async fn ask(&self, req: &ApprovalRequest) -> Option<ApprovalAnswer> {
        let mut lines = self.lines.lock().await;
        prompt(req, &mut lines, &mut std::io::stderr()).await
    }
}

/// Writes the question and reads answers until one is known. Anything else asks again. End of
/// input is `None`.
pub async fn prompt<W: Write>(
    req: &ApprovalRequest,
    lines: &mut mpsc::Receiver<String>,
    out: &mut W,
) -> Option<ApprovalAnswer> {
    loop {
        let _ = write!(
            out,
            "Allow {} `{}` in {}? [y]es once, [n]o, [a]lways in this conversation: ",
            req.tool,
            req.command,
            req.folder.display()
        );
        let _ = out.flush();
        let line = lines.recv().await?;
        match line.trim().to_lowercase().as_str() {
            "y" | "yes" => return Some(ApprovalAnswer::AllowOnce),
            "n" | "no" => return Some(ApprovalAnswer::Reject),
            "a" | "always" => return Some(ApprovalAnswer::AlwaysAllow),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm_core::permissions::{ApprovalAnswer, ApprovalRequest};
    use std::path::PathBuf;

    fn request() -> ApprovalRequest {
        ApprovalRequest {
            call_id: "c1".into(),
            tool: "shell".into(),
            command: "touch marker".into(),
            folder: PathBuf::from("/ws"),
        }
    }

    #[tokio::test]
    async fn prompt_repeats_until_a_known_answer() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send("maybe".to_string()).await.unwrap();
        tx.send("A".to_string()).await.unwrap();
        let mut out = Vec::new();
        let answer = prompt(&request(), &mut rx, &mut out).await;
        assert_eq!(answer, Some(ApprovalAnswer::AlwaysAllow));
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("[y]es once").count(), 2, "{text}");
    }

    #[tokio::test]
    async fn end_of_input_is_no_answer() {
        let (tx, mut rx) = mpsc::channel::<String>(8);
        drop(tx);
        let mut out = Vec::new();
        assert_eq!(prompt(&request(), &mut rx, &mut out).await, None);
    }
}
