//! Approvals for one run. A call the user is asked about waits here until `answer` names it, or
//! until the run stops and the wait is dropped.
//!
//! An answer carries the command the card showed. It is applied only to a question whose command
//! is that same command: an answer for a card that has since changed is refused, so a click
//! never approves a command nobody read. A call id that has been answered is refused at once, and
//! the id is cleared only when the model asks about it again.

use std::collections::{HashMap, HashSet};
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

#[derive(Default)]
struct State {
    /// The open questions, and where each one's answer goes.
    waiting: HashMap<String, (ApprovalRequest, oneshot::Sender<ApprovalAnswer>)>,
    /// Call ids answered since they were last asked about.
    answered: HashSet<String>,
}

pub(crate) struct Approvals {
    state: Mutex<State>,
    /// Woken each time a question opens, so an early answer can wait for it.
    opened: Notify,
}

impl Approvals {
    pub(crate) fn new() -> Approvals {
        Approvals {
            state: Mutex::new(State::default()),
            opened: Notify::new(),
        }
    }

    /// The questions open now, by call id. An attached view that was never told about one (its
    /// event was not stored) is sent it from here.
    pub(crate) fn open_questions(&self) -> Vec<ApprovalRequest> {
        let state = lock(&self.state);
        let mut open: Vec<_> = state.waiting.values().map(|(req, _)| req.clone()).collect();
        open.sort_by(|a, b| a.call_id.cmp(&b.call_id));
        open
    }

    /// Gives the user's answer to the question for `call_id`, which the card showed as `command`.
    /// An id already answered is refused. If the question has not opened yet, waits up to
    /// `ANSWER_WAIT` for it. A question whose command is not `command` is refused, and stays open.
    pub(crate) async fn answer(
        &self,
        call_id: &str,
        command: &str,
        a: ApprovalAnswer,
    ) -> Result<(), AppError> {
        let deadline = Instant::now() + ANSWER_WAIT;
        loop {
            // Register for the wake-up before looking, so an open between the look and the wait
            // is not missed.
            let opened = self.opened.notified();
            tokio::pin!(opened);
            opened.as_mut().enable();

            {
                let mut state = lock(&self.state);
                if state.answered.contains(call_id) {
                    return Err(AppError::NoQuestion);
                }
                if let Some((asked, _)) = state.waiting.get(call_id) {
                    if asked.command != command {
                        return Err(AppError::CardChanged);
                    }
                    let (_, tx) = state.waiting.remove(call_id).expect("checked above");
                    state.answered.insert(call_id.to_string());
                    return tx.send(a).map_err(|_| AppError::NoQuestion);
                }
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
        let (tx, rx) = oneshot::channel();
        {
            let mut state = lock(&self.state);
            // Asked again: the id is a new question, so it can be answered again.
            state.answered.remove(&req.call_id);
            state.waiting.insert(req.call_id.clone(), (req.clone(), tx));
        }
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
        lock(&self.approvals.state).waiting.remove(&self.call_id);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
