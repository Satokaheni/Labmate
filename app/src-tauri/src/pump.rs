//! One sink's pump: it turns a run's events into the batches the view gets. Each sink has its own
//! pump, with its own receiver, mapper and last sent seq. A pump that falls behind, or that
//! attaches late, catches up from the store, so the view never misses a stored event.
//!
//! When a catch-up cannot read the store, the catch-up stays owed: stored events wait for it, it is
//! retried about once a second while the run is quiet, and once more before the run closes. If it
//! still fails, the view is told it is incomplete before `RunClosed`. The give-up comes after
//! about three seconds of failed tries: the view is marked incomplete once, and the run goes on
//! live, with the events held while the store was unreadable played through in order.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lm_core::events::{RunEvent, StoredEvent};
use lm_store::{EventKind, SessionId, Store};
use tokio::sync::broadcast::{self, error::RecvError, error::TryRecvError};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout, timeout_at};

mod catch_up;
#[cfg(test)]
mod tests;

use crate::run::Run;
use crate::ui_event::{LiveMapper, UiEnvelope, UiEvent};

/// Where a sink's batches go. `send` returns false once the view is gone: the pump then stops
/// for that sink, and the run goes on.
pub trait Sink: Send + Sync + 'static {
    fn send(&self, batch: Vec<UiEnvelope>) -> bool;
}

/// Batches go out at most this often: a burst is sent at once if the last batch was long ago,
/// otherwise its events wait for the window to pass.
const BATCH_WINDOW: Duration = Duration::from_millis(16);

/// How often an owed catch-up is retried while the run is quiet, and at most once a second
/// otherwise. A delta never triggers a try.
const RETRY: Duration = Duration::from_secs(1);

/// After this long of failed tries, the hole is given up: the view is told it is incomplete and
/// goes on live, so a new question still shows.
const GIVE_UP: Duration = Duration::from_secs(3);

pub(crate) struct PumpSpec {
    pub rx: broadcast::Receiver<RunEvent>,
    pub sink: Arc<dyn Sink>,
    pub store: Arc<Store>,
    pub run: Arc<Run>,
    pub conversation: String,
    /// The turn the run is on, which names its session in the store.
    pub turn: u32,
    /// Sessions an earlier unsaved attempt left at this turn number. They are not this run's.
    pub skip: Vec<SessionId>,
    /// Attach: replay the turn's stored events from seq 1 before going live.
    pub replay: bool,
    /// Start: told the session and turn at the first stored event.
    pub announce: Option<oneshot::Sender<(String, u32)>>,
}

pub(crate) fn spawn(spec: PumpSpec) {
    tokio::spawn(Pump::new(spec).run());
}

struct Pump {
    rx: broadcast::Receiver<RunEvent>,
    sink: Arc<dyn Sink>,
    store: Arc<Store>,
    run: Arc<Run>,
    conversation: String,
    turn: u32,
    skip: Vec<SessionId>,
    session: Option<SessionId>,
    /// The last seq of `session` this pump has sent (0: none).
    last_seq: i64,
    /// A catch-up is owed: a store read failed, so this view may be missing stored events.
    owed: bool,
    /// When the owed catch-up first failed, and when it was last tried.
    owed_since: Option<Instant>,
    last_try: Option<Instant>,
    /// A stored event came in since the last settle: the owed catch-up is tried now.
    arrived: bool,
    /// `Incomplete` has been sent for this run.
    incomplete_sent: bool,
    /// Stored events that arrived while a catch-up was owed. A successful catch-up reads them from
    /// the store; giving up plays them through, so a question that arrived meanwhile still shows.
    held: Vec<Arc<StoredEvent>>,
    /// A stream delta was skipped while a stored event was missing: the text may have a hole.
    dropped_delta: bool,
    /// Set after a catch-up: text deltas are dropped until the next model request, since the
    /// text before the gap is gone and a text with a hole in it is worse than none.
    gap: bool,
    /// Attach: the turn's stored events are fed before going live.
    replay: bool,
    /// Open questions sent from `Approvals` because they were not in the store. Their stored
    /// event, if one still arrives, is not sent a second time.
    resent: HashSet<String>,
    mapper: LiveMapper,
    announce: Option<oneshot::Sender<(String, u32)>>,
    batch: Vec<UiEnvelope>,
    last_sent: Option<Instant>,
}

impl Pump {
    fn new(spec: PumpSpec) -> Pump {
        Pump {
            rx: spec.rx,
            sink: spec.sink,
            store: spec.store,
            run: spec.run,
            conversation: spec.conversation,
            turn: spec.turn,
            skip: spec.skip,
            session: None,
            last_seq: 0,
            owed: false,
            owed_since: None,
            last_try: None,
            arrived: false,
            incomplete_sent: false,
            held: Vec::new(),
            dropped_delta: false,
            gap: false,
            mapper: LiveMapper::default(),
            announce: spec.announce,
            replay: spec.replay,
            resent: HashSet::new(),
            batch: Vec::new(),
            last_sent: None,
        }
    }

    async fn run(mut self) {
        if self.replay {
            self.catch_up(false).await;
            self.resend_lost();
            if !self.flush() {
                return;
            }
        }
        loop {
            match timeout(RETRY, self.rx.recv()).await {
                // Quiet for a while: an owed catch-up is retried.
                Err(_) => self.settle(false).await,
                Ok(Ok(event)) => self.take(event),
                Ok(Err(RecvError::Lagged(_))) => self.catch_up(true).await,
                Ok(Err(RecvError::Closed)) => break,
            }
            if self.gather().await {
                break;
            }
            let arrived = std::mem::take(&mut self.arrived);
            self.settle(arrived).await;
            if !self.flush() {
                return;
            }
        }
        // The run is over and the agent is gone: the slot is already free, and `saved` is final.
        // The last batch carries the closing events, so the view gets them in one go.
        if self.owed {
            self.catch_up(false).await;
        }
        if self.owed {
            self.give_up();
        }
        let saved = self.run.saved.load(Ordering::SeqCst);
        let close = match self.mapper.close(saved) {
            Some(close) => close,
            None => self.own(UiEvent::RunClosed { saved }),
        };
        self.batch.push(close);
        self.flush();
    }

    /// Takes in what else is ready, and waits out the batch window. Returns true when the run is
    /// over.
    async fn gather(&mut self) -> bool {
        loop {
            match self.rx.try_recv() {
                Ok(event) => self.take(event),
                Err(TryRecvError::Lagged(_)) => self.catch_up(true).await,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Closed) => return true,
            }
        }
        let Some(last) = self.last_sent else {
            return false;
        };
        let due = last + BATCH_WINDOW;
        loop {
            if Instant::now() >= due {
                return false;
            }
            match timeout_at(due, self.rx.recv()).await {
                Err(_) => return false,
                Ok(Ok(event)) => self.take(event),
                Ok(Err(RecvError::Lagged(_))) => self.catch_up(true).await,
                Ok(Err(RecvError::Closed)) => return true,
            }
        }
    }

    fn take(&mut self, event: RunEvent) {
        match &event {
            RunEvent::Stored(stored) => {
                self.arrived = true;
                if self.is_sent(stored) || self.is_resent(stored) {
                    return;
                }
                // While a catch-up is owed, a stored event waits, whether or not it has a seq. A
                // catch-up sends the stored ones in order and puts each one without a seq between
                // the stored rows around it; giving up plays them all through in arrival order.
                if self.owed {
                    if let RunEvent::Stored(stored) = event {
                        self.held.push(stored);
                    }
                    return;
                }
                if self.session.is_none() {
                    self.set_session(stored.session.clone());
                }
                if let Some(seq) = stored.seq {
                    self.last_seq = seq;
                }
                if stored.kind == EventKind::ModelRequest {
                    self.gap = false;
                }
            }
            RunEvent::Delta { .. } => {
                if self.gap {
                    self.dropped_delta = true;
                    return;
                }
            }
        }
        if let Some(envelope) = self.mapper.map(&event) {
            self.batch.push(envelope);
        }
    }

    /// What an attach adds to the replay of the store. An event whose write failed isn't there:
    /// if the run says one was lost, the view is told it is incomplete, and each question still
    /// open that the replay didn't show is sent, after the rest, where it belongs.
    fn resend_lost(&mut self) {
        if self.run.lost_writes.load(Ordering::SeqCst) && !self.incomplete_sent {
            self.incomplete_sent = true;
            let incomplete = self.own(UiEvent::Incomplete);
            self.batch.push(incomplete);
        }
        let shown: HashSet<String> = self
            .batch
            .iter()
            .filter_map(|e| match &e.event {
                UiEvent::ApprovalAsked { call_id, .. } => Some(call_id.clone()),
                _ => None,
            })
            .collect();
        for q in self.run.approvals.open_questions() {
            if shown.contains(&q.call_id) {
                continue;
            }
            let payload = serde_json::json!({
                "call_id": q.call_id, "tool": q.tool, "command": q.command,
                "folder": q.folder.display().to_string(),
            });
            let event = crate::ui_event::from_stored(EventKind::Approval, &payload, &q.folder);
            self.resent.insert(q.call_id);
            let envelope = self.own(event);
            self.batch.push(envelope);
        }
    }

    /// The stored event of a question that was already sent from `Approvals`.
    fn is_resent(&mut self, stored: &StoredEvent) -> bool {
        if stored.kind != EventKind::Approval {
            return false;
        }
        let id = stored.payload["call_id"].as_str().unwrap_or_default();
        if stored.payload["phase"] == "answer" {
            self.resent.remove(id);
            return false;
        }
        self.resent.remove(id)
    }

    /// A stored event this pump already sent. Events whose write failed have no seq and are
    /// always sent.
    fn is_sent(&self, stored: &StoredEvent) -> bool {
        match stored.seq {
            Some(seq) => self.session.as_ref() == Some(&stored.session) && seq <= self.last_seq,
            None => false,
        }
    }

    /// Retries an owed catch-up when a stored event arrived, or when a second has passed since
    /// the last try. Gives the hole up after `GIVE_UP` of failed tries.
    async fn settle(&mut self, arrival: bool) {
        if !self.owed {
            return;
        }
        let now = Instant::now();
        let due = arrival || self.last_try.is_none_or(|t| now.duration_since(t) >= RETRY);
        if !due {
            return;
        }
        self.last_try = Some(now);
        self.catch_up(false).await;
        if self.owed
            && self
                .owed_since
                .is_some_and(|since| now.duration_since(since) >= GIVE_UP)
        {
            self.give_up();
        }
    }

    /// An envelope from this pump's own place in the chat, for a line the mapper did not write.
    fn own(&self, event: UiEvent) -> UiEnvelope {
        UiEnvelope {
            conversation: self.conversation.clone(),
            session: self
                .session
                .as_ref()
                .map(|s| s.0.clone())
                .unwrap_or_default(),
            turn: self.turn,
            seq: None,
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0),
            event,
        }
    }

    /// Sends the batch. False when the sink is gone.
    fn flush(&mut self) -> bool {
        if self.batch.is_empty() {
            return true;
        }
        let batch = std::mem::take(&mut self.batch);
        self.last_sent = Some(Instant::now());
        self.sink.send(batch)
    }
}
