//! Approvals for one run. A call the user is asked about waits here until `answer` names it, or
//! until the run stops and the wait is dropped.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use lm_core::permissions::{ApprovalAnswer, ApprovalRequest, Approver};
use tokio::sync::{Notify, oneshot};
use tokio::time::{Instant, timeout_at};

use crate::error::AppError;

/// How long an answer waits for its question to open. The agent publishes the question just
/// before it asks, so the view can answer a moment early.
const ANSWER_WAIT: Duration = Duration::from_secs(1);

pub(crate) struct Approvals {
    waiting: Mutex<HashMap<String, oneshot::Sender<ApprovalAnswer>>>,
    /// Woken each time a question opens, so an early answer can wait for it.
    opened: Notify,
    /// Test seam: makes every approval request panic, so a test can check that a run which
    /// panics still closes.
    panic_on_ask: bool,
}

impl Approvals {
    pub(crate) fn new(panic_on_ask: bool) -> Approvals {
        Approvals {
            waiting: Mutex::new(HashMap::new()),
            opened: Notify::new(),
            panic_on_ask,
        }
    }

    /// Gives the user's answer to the question for `call_id`. If the question has not opened yet,
    /// waits up to `ANSWER_WAIT` for it.
    pub(crate) async fn answer(&self, call_id: &str, a: ApprovalAnswer) -> Result<(), AppError> {
        let deadline = Instant::now() + ANSWER_WAIT;
        loop {
            // Register for the wake-up before looking, so an open between the look and the wait
            // is not missed.
            let opened = self.opened.notified();
            tokio::pin!(opened);
            opened.as_mut().enable();

            let tx = lock(&self.waiting).remove(call_id);
            if let Some(tx) = tx {
                return tx.send(a).map_err(|_| AppError::NoQuestion);
            }
            if timeout_at(deadline, opened).await.is_err() {
                return Err(AppError::NoQuestion);
            }
        }
    }
}

#[async_trait]
impl Approver for Approvals {
    async fn ask(&self, req: &ApprovalRequest) -> Option<ApprovalAnswer> {
        if self.panic_on_ask {
            panic!("approval hook: test seam");
        }
        let (tx, rx) = oneshot::channel();
        lock(&self.waiting).insert(req.call_id.clone(), tx);
        self.opened.notify_waiters();
        // Dropped when the wait ends by any route, including the run being stopped, so a
        // question nobody can answer any more does not linger.
        let _open = Open {
            approvals: self,
            call_id: req.call_id.clone(),
        };
        rx.await.ok()
    }
}

struct Open<'a> {
    approvals: &'a Approvals,
    call_id: String,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        lock(&self.approvals.waiting).remove(&self.call_id);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
