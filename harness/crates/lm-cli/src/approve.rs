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
        ask_fresh(req, &mut lines, &mut std::io::stderr()).await
    }
}

/// Drops every line queued before this question, then asks. A line typed earlier, such as an
/// answer meant for an earlier question or a goal sent during a turn, cannot answer a question
/// the person has not seen.
pub async fn ask_fresh<W: Write>(
    req: &ApprovalRequest,
    lines: &mut mpsc::Receiver<String>,
    out: &mut W,
) -> Option<ApprovalAnswer> {
    let mut dropped = 0;
    while lines.try_recv().is_ok() {
        dropped += 1;
    }
    if dropped > 0 {
        let note = writeln!(
            out,
            "(ignored {dropped} line(s) typed before this question)"
        );
        if note.and_then(|()| out.flush()).is_err() {
            return None;
        }
    }
    prompt(req, lines, out).await
}

/// Writes the question and reads answers until one is known. Anything else asks again. End of
/// input is `None`. If the question cannot be written, nothing is read and the answer is `None`.
pub async fn prompt<W: Write>(
    req: &ApprovalRequest,
    lines: &mut mpsc::Receiver<String>,
    out: &mut W,
) -> Option<ApprovalAnswer> {
    loop {
        let shown = write!(
            out,
            "Allow {} `{}` in {}? [y]es once, [n]o, [a]lways in this conversation: ",
            req.tool,
            req.command,
            req.folder.display()
        )
        .and_then(|()| out.flush());
        if shown.is_err() {
            return None;
        }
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

    /// A writer that cannot show anything.
    struct Broken;

    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("stderr closed"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("stderr closed"))
        }
    }

    #[tokio::test]
    async fn unwritable_question_is_refused_without_reading_an_answer() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send("y".to_string()).await.unwrap();
        assert_eq!(prompt(&request(), &mut rx, &mut Broken).await, None);
        assert_eq!(rx.try_recv().unwrap(), "y", "no line may be read");
    }

    /// Records what is written, and signals each flush so a test knows the question is up.
    struct Signalling {
        out: Vec<u8>,
        flushed: mpsc::UnboundedSender<()>,
    }

    impl Write for Signalling {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.out.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            let _ = self.flushed.send(());
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_line_typed_before_the_question_is_not_the_answer() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send("y".to_string()).await.unwrap();
        let (flushed_tx, mut flushed_rx) = mpsc::unbounded_channel();
        let asking = tokio::spawn(async move {
            let mut out = Signalling {
                out: Vec::new(),
                flushed: flushed_tx,
            };
            let answer = ask_fresh(&request(), &mut rx, &mut out).await;
            (answer, out.out)
        });
        // The note is flushed only after the queued "y" was dropped, so this "n" is the answer.
        flushed_rx.recv().await.unwrap();
        tx.send("n".to_string()).await.unwrap();
        let (answer, out) = asking.await.unwrap();
        assert_eq!(answer, Some(ApprovalAnswer::Reject));
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.contains("(ignored 1 line(s) typed before this question)"),
            "{text}"
        );
    }
}
