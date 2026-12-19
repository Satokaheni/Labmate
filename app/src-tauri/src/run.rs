//! The registry of runs in progress, and the task that drives one run to its end.
//!
//! A chat has at most one run. Its slot is claimed before any await, and freed when the run has
//! returned, before any sink hears `RunClosed`, so a message sent on that event is not refused.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lm_core::agent::Agent;
use lm_core::conversation::Conversation;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::approvals::Approvals;
use crate::error::AppError;

/// The live part of a run: its turn, and a weak handle on its agent. Only the run task holds the
/// agent, so its stream closes exactly when the run task lets go of it.
pub(crate) struct Live {
    pub turn: u32,
    pub agent: std::sync::Weak<Agent>,
}

pub(crate) struct Run {
    pub serial: u64,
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
    pub(crate) fn live(&self) -> Option<(u32, Arc<Agent>)> {
        let guard = lock(&self.live);
        let live = guard.as_ref()?;
        Some((live.turn, live.agent.upgrade()?))
    }

    pub(crate) fn set_live(&self, live: Live) {
        *lock(&self.live) = Some(live);
    }
}

pub(crate) struct Registry {
    runs: Mutex<HashMap<u64, Arc<Run>>>,
    next: AtomicU64,
}

impl Registry {
    pub(crate) fn new() -> Registry {
        Registry {
            runs: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
        }
    }

    fn new_run(&self, conversation: &str, approvals: Arc<Approvals>) -> Arc<Run> {
        Arc::new(Run {
            serial: self.next.fetch_add(1, Ordering::Relaxed),
            conversation: conversation.to_string(),
            cancel: CancellationToken::new(),
            approvals,
            live: Mutex::new(None),
            saved: AtomicBool::new(false),
            done: watch::channel(false).0,
        })
    }

    /// A run for a new chat, which has no id until its conversation is created.
    pub(crate) fn insert(&self, conversation: &str, approvals: Arc<Approvals>) -> Arc<Run> {
        let run = self.new_run(conversation, approvals);
        lock(&self.runs).insert(run.serial, run.clone());
        run
    }

    /// Claims the slot of an existing chat. Refused when the chat already has a run.
    pub(crate) fn claim(
        self: &Arc<Self>,
        conversation: &str,
        approvals: Arc<Approvals>,
    ) -> Result<Claim, AppError> {
        let mut runs = lock(&self.runs);
        if runs.values().any(|r| r.conversation == conversation) {
            return Err(AppError::AlreadyRunning);
        }
        let run = self.new_run(conversation, approvals);
        runs.insert(run.serial, run.clone());
        Ok(Claim {
            registry: self.clone(),
            run: Some(run),
        })
    }

    pub(crate) fn remove(&self, serial: u64) {
        lock(&self.runs).remove(&serial);
    }

    pub(crate) fn find(&self, conversation: &str) -> Option<Arc<Run>> {
        lock(&self.runs)
            .values()
            .find(|r| r.conversation == conversation)
            .cloned()
    }

    pub(crate) fn all(&self) -> Vec<Arc<Run>> {
        lock(&self.runs).values().cloned().collect()
    }

    /// Runs `f` while no run is claimed for `conversation`. Holds the registry lock, so a claim
    /// cannot start meanwhile. `f` must not block for long.
    pub(crate) fn while_idle<T>(
        &self,
        conversation: &str,
        f: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let runs = lock(&self.runs);
        if runs.values().any(|r| r.conversation == conversation) {
            return Err(AppError::DeleteWhileRunning);
        }
        f()
    }
}

/// A claimed slot. Freed on drop unless it was handed to a run, so a start that fails or is
/// dropped part-way does not leave its chat marked as running.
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
            self.registry.remove(run.serial);
        }
    }
}

/// Drives one run to its end: runs the turn, frees the slot, and only then lets go of the agent,
/// which closes every pump's stream. The pumps read `saved` after that, so `RunClosed` follows the
/// free slot.
pub(crate) fn spawn(
    registry: Arc<Registry>,
    run: Arc<Run>,
    agent: Arc<Agent>,
    mut conv: Conversation,
    goal: String,
) {
    tokio::spawn(async move {
        let cancel = run.cancel.clone();
        let inner_agent = agent.clone();
        let outcome =
            tokio::spawn(async move { inner_agent.run_turn(&mut conv, &goal, cancel).await.saved })
                .await;
        // A panic in the turn is a run that did not save.
        let saved = matches!(outcome, Ok(true));
        run.saved.store(saved, Ordering::SeqCst);
        registry.remove(run.serial);
        run.done.send_replace(true);
        drop(agent);
    });
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
