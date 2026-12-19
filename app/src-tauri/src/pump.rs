//! One sink's pump: it turns a run's events into the batches the view gets. Each sink has its own
//! pump, with its own receiver, mapper and last sent seq. A pump that falls behind, or that
//! attaches late, catches up from the store, so the view never misses a stored event.
//!
//! When a catch-up cannot read the store, the catch-up stays owed: stored events wait for it, it is
//! retried about once a second while the run is quiet, and once more before the run closes. If it
//! still fails, the view is told it is incomplete before `RunClosed`.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lm_core::events::{RunEvent, StoredEvent};
use lm_store::{ConversationId, EventKind, SessionId, Store, StoreError, Timeline};
use tokio::sync::broadcast::{self, error::RecvError, error::TryRecvError};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout, timeout_at};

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

/// How often an owed catch-up is retried while the run is quiet.
const RETRY: Duration = Duration::from_secs(1);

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
    /// Set after a catch-up: text deltas are dropped until the next model request, since the
    /// text before the gap is gone and a text with a hole in it is worse than none.
    gap: bool,
    /// Attach: the turn's stored events are fed before going live.
    replay: bool,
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
            gap: false,
            mapper: LiveMapper::default(),
            announce: spec.announce,
            replay: spec.replay,
            batch: Vec::new(),
            last_sent: None,
        }
    }

    async fn run(mut self) {
        if self.replay {
            self.catch_up(false).await;
            if !self.flush() {
                return;
            }
        }
        loop {
            match timeout(RETRY, self.rx.recv()).await {
                // Quiet for a while: an owed catch-up is retried.
                Err(_) => self.settle().await,
                Ok(Ok(event)) => self.take(event),
                Ok(Err(RecvError::Lagged(_))) => self.catch_up(true).await,
                Ok(Err(RecvError::Closed)) => break,
            }
            if self.gather().await {
                break;
            }
            self.settle().await;
            if !self.flush() {
                return;
            }
        }
        // The run is over and the agent is gone: the slot is already free, and `saved` is final.
        // The last batch carries the closing events, so the view gets them in one go.
        self.settle().await;
        if self.owed {
            let incomplete = self.own(UiEvent::Incomplete);
            self.batch.push(incomplete);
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
                if self.is_sent(stored) {
                    return;
                }
                // While a catch-up is owed, a stored event is left for it: the store has it, and
                // the catch-up sends it in order. An event whose write failed has no seq, so it
                // cannot be read back and is sent now.
                if self.owed && stored.seq.is_some() {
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
                    return;
                }
            }
        }
        if let Some(envelope) = self.mapper.map(&event) {
            self.batch.push(envelope);
        }
    }

    /// A stored event this pump already sent. Events whose write failed have no seq and are
    /// always sent.
    fn is_sent(&self, stored: &StoredEvent) -> bool {
        match stored.seq {
            Some(seq) => self.session.as_ref() == Some(&stored.session) && seq <= self.last_seq,
            None => false,
        }
    }

    /// Retries an owed catch-up. Nothing to do when none is owed.
    async fn settle(&mut self) {
        if self.owed {
            self.catch_up(false).await;
        }
    }

    /// Feeds the stored events after `last_seq` through the mapper, in order. `lost` is true when
    /// stream events were dropped, so text may have a hole. A read that fails leaves the catch-up
    /// owed and `last_seq` where it was, so no event after the hole is sent before it.
    async fn catch_up(&mut self, lost: bool) {
        let session = match self.session.clone() {
            Some(session) => session,
            None => match self.find_session().await {
                Ok(Some(session)) => session,
                // No event of this turn is stored yet: there is nothing to catch up on.
                Ok(None) => {
                    self.owed = false;
                    if lost {
                        self.gap = true;
                    }
                    return;
                }
                Err(e) => return self.owe(e),
            },
        };
        match self.read(&session).await {
            Ok(timeline) => {
                let fed = self.feed(&session, timeline);
                self.owed = false;
                if lost || fed > 0 {
                    self.gap = true;
                }
            }
            Err(e) => self.owe(e),
        }
    }

    fn owe(&mut self, e: StoreError) {
        eprintln!("warning: could not read the chat's events ({e}); retrying");
        self.owed = true;
        self.gap = true;
    }

    fn set_session(&mut self, session: SessionId) {
        if let Some(announce) = self.announce.take() {
            let _ = announce.send((session.0.clone(), self.turn));
        }
        self.session = Some(session);
    }

    fn feed(&mut self, session: &SessionId, timeline: Timeline) -> usize {
        if self.session.is_none() {
            self.set_session(session.clone());
        }
        let mut fed = 0;
        for row in timeline.events {
            if row.seq <= self.last_seq {
                continue;
            }
            let stored = StoredEvent {
                conversation: Some(ConversationId(self.conversation.clone())),
                session: session.clone(),
                turn: self.turn,
                seq: Some(row.seq),
                kind: row.kind,
                payload: row.payload,
            };
            if let Some(mut envelope) = self.mapper.map(&RunEvent::Stored(Arc::new(stored))) {
                envelope.at = row.ts;
                self.batch.push(envelope);
            }
            self.last_seq = row.seq;
            fed += 1;
        }
        fed
    }

    /// The turn's stored events, read off the runtime's threads.
    async fn read(&self, session: &SessionId) -> Result<Timeline, StoreError> {
        let store = self.store.clone();
        let session = session.clone();
        tokio::task::spawn_blocking(move || store.timeline(&session))
            .await
            .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
    }

    /// The session of this pump's turn: the one with its turn number that no earlier attempt
    /// left behind. Turns are not unique per chat once an attempt has gone unsaved.
    async fn find_session(&self) -> Result<Option<SessionId>, StoreError> {
        let store = self.store.clone();
        let conversation = ConversationId(self.conversation.clone());
        let (turn, skip) = (self.turn, self.skip.clone());
        tokio::task::spawn_blocking(move || {
            store.turns(&conversation).map(|turns| {
                turns
                    .into_iter()
                    .find(|t| t.turn == turn && !skip.contains(&t.session))
                    .map(|t| t.session)
            })
        })
        .await
        .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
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
