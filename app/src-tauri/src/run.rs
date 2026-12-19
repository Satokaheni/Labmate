//! The registry of runs in progress, and the task that drives one run to its end.
//!
//! A chat has at most one run, keyed by its conversation id. Its slot is claimed before any await,
//! and freed when the run has returned, before any sink hears `RunClosed`, so a message sent on
//! that event is not refused. Once shutdown begins, no slot is claimed again.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lm_core::agent::Agent;
use lm_core::conversation::Conversation;
use lm_store::SessionId;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::approvals::Approvals;
use crate::error::AppError;

/// The live part of a run: its turn, the sessions an earlier unsaved attempt left at that turn
/// number, and a weak handle on its agent. Only the run task holds the agent, so its stream closes
/// exactly when the run task lets go of it.
pub(crate) struct Live {
    pub turn: u32,
    pub skip: Vec<SessionId>,
    pub agent: std::sync::Weak<Agent>,
}

pub(crate) struct Run {
    pub conversation: String,
    pub cancel: CancellationToken,
    pub approvals: Arc<Approvals>,
    /// `None` while a start is still building the agent.
    live: Mutex<Option<Live>>,
    /// Whether the turn's history was saved; set before the slot is freed.
    pub saved: AtomicBool,
    /// Becomes true once the slot is freed.
    pub done: watch::Sender<bool>,
}

impl Run {
    /// The turn, its skipped sessions and the agent, once the run has been built.
    pub(crate) fn live(&self) -> Option<(u32, Vec<SessionId>, Arc<Agent>)> {
        let guard = lock(&self.live);
        let live = guard.as_ref()?;
        Some((live.turn, live.skip.clone(), live.agent.upgrade()?))
    }

    pub(crate) fn is_live(&self) -> bool {
        lock(&self.live).is_some()
    }

    pub(crate) fn set_live(&self, live: Live) {
        *lock(&self.live) = Some(live);
    }
}

#[derive(Default)]
struct State {
    runs: HashMap<String, Arc<Run>>,
    /// Set by shutdown: no slot is claimed after this.
    closing: bool,
}

pub(crate) struct Registry {
    state: Mutex<State>,
}

impl Registry {
    pub(crate) fn new() -> Registry {
        Registry {
            state: Mutex::new(State::default()),
        }
    }

    /// Claims the slot of `conversation`. Refused when it already has a run, or when shutdown has
    /// begun.
    pub(crate) fn claim(
        self: &Arc<Self>,
        conversation: &str,
        approvals: Arc<Approvals>,
    ) -> Result<Claim, AppError> {
        let mut state = lock(&self.state);
        if state.closing {
            return Err(AppError::ShuttingDown);
        }
        if state.runs.contains_key(conversation) {
            return Err(AppError::AlreadyRunning);
        }
        let run = Arc::new(Run {
            conversation: conversation.to_string(),
            cancel: CancellationToken::new(),
            approvals,
            live: Mutex::new(None),
            saved: AtomicBool::new(false),
            done: watch::channel(false).0,
        });
        state.runs.insert(conversation.to_string(), run.clone());
        Ok(Claim {
            registry: self.clone(),
            run: Some(run),
        })
    }

    /// Frees the slot of `run`, if it still holds it.
    pub(crate) fn remove(&self, run: &Arc<Run>) {
        let mut state = lock(&self.state);
        if state
            .runs
            .get(&run.conversation)
            .is_some_and(|r| Arc::ptr_eq(r, run))
        {
            state.runs.remove(&run.conversation);
        }
    }

    pub(crate) fn find(&self, conversation: &str) -> Option<Arc<Run>> {
        lock(&self.state).runs.get(conversation).cloned()
    }

    pub(crate) fn all(&self) -> Vec<Arc<Run>> {
        lock(&self.state).runs.values().cloned().collect()
    }

    /// Begins shutdown: no slot is claimed from now on. Returns the runs that hold a slot.
    pub(crate) fn close(&self) -> Vec<Arc<Run>> {
        let mut state = lock(&self.state);
        state.closing = true;
        state.runs.values().cloned().collect()
    }
}

/// A claimed slot. Freed on drop unless it was handed to a run, so a start that fails or is
/// dropped part-way does not leave its chat marked as running. Dropping it also marks the slot
/// done, so a shutdown waiting on it does not wait for nothing.
pub(crate) struct Claim {
    registry: Arc<Registry>,
    run: Option<Arc<Run>>,
}

impl Claim {
    /// Keeps the slot: the run now owns it and frees it when it ends.
    pub(crate) fn keep(mut self) -> Arc<Run> {
        self.run
            .take()
            .expect("a claim holds its run until it is handed over")
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            self.registry.remove(&run);
            run.done.send_replace(true);
        }
    }
}

/// Runs the agent's turn and drives the run to its end: frees the slot, and only then lets go of
/// the agent, which closes every pump's stream. The pumps read `saved` after that, so `RunClosed`
/// follows the free slot.
pub(crate) fn spawn(
    registry: Arc<Registry>,
    run: Arc<Run>,
    agent: Arc<Agent>,
    mut conv: Conversation,
    goal: String,
) {
    let cancel = run.cancel.clone();
    let turn_agent = agent.clone();
    drive(registry, run, agent, async move {
        turn_agent.run_turn(&mut conv, &goal, cancel).await.saved
    });
}

/// Runs `turn` to its end, then frees the slot of `run` and marks it done. `held` is dropped last.
/// A turn that panics counts as one that did not save.
pub(crate) fn drive<T: Send + 'static>(
    registry: Arc<Registry>,
    run: Arc<Run>,
    held: T,
    turn: impl Future<Output = bool> + Send + 'static,
) {
    tokio::spawn(async move {
        let outcome = tokio::spawn(turn).await;
        let saved = matches!(outcome, Ok(true));
        run.saved.store(saved, Ordering::SeqCst);
        registry.remove(&run);
        run.done.send_replace(true);
        drop(held);
    });
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_turn_that_panics_frees_its_slot_and_does_not_save() {
        let registry = Arc::new(Registry::new());
        let run = registry
            .claim("c1", Arc::new(Approvals::new()))
            .unwrap()
            .keep();
        let mut done = run.done.subscribe();
        drive(registry.clone(), run.clone(), (), async {
            panic!("the turn panicked (test)")
        });
        done.wait_for(|d| *d).await.unwrap();
        assert!(!run.saved.load(Ordering::SeqCst));
        assert!(
            registry.find("c1").is_none(),
            "the slot is free once done is set"
        );
    }

    #[tokio::test]
    async fn a_claim_that_is_dropped_frees_its_slot_and_marks_it_done() {
        let registry = Arc::new(Registry::new());
        let claim = registry.claim("c1", Arc::new(Approvals::new())).unwrap();
        let run = claim.run.clone().unwrap();
        drop(claim);
        assert!(*run.done.subscribe().borrow());
        assert!(registry.find("c1").is_none());
    }

    #[tokio::test]
    async fn no_slot_is_claimed_after_shutdown_begins() {
        let registry = Arc::new(Registry::new());
        let _ = registry.close();
        let err = registry.claim("c1", Arc::new(Approvals::new())).err();
        assert!(matches!(err, Some(AppError::ShuttingDown)));
    }
}
