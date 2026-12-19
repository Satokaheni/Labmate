//! One sink's pump: it turns a run's events into the batches the view gets. Each sink has its own
//! pump, with its own receiver, mapper and last sent seq. A pump that falls behind, or that
//! attaches late, catches up from the store, so the view never misses a stored event.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use lm_core::events::{RunEvent, StoredEvent};
use lm_store::{ConversationId, EventKind, SessionId, Store};
use tokio::sync::broadcast::{self, error::RecvError, error::TryRecvError};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout_at};

use crate::run::Run;
use crate::ui_event::{LiveMapper, UiEnvelope};

/// Where a sink's batches go. `send` returns false once the view is gone: the pump then stops
/// for that sink, and the run goes on.
pub trait Sink: Send + Sync + 'static {
    fn send(&self, batch: Vec<UiEnvelope>) -> bool;
}

/// Batches go out at most this often: a burst is sent at once if the last batch was long ago,
/// otherwise its events wait for the window to pass.
const BATCH_WINDOW: Duration = Duration::from_millis(16);

pub(crate) struct PumpSpec {
    pub rx: broadcast::Receiver<RunEvent>,
    pub sink: Arc<dyn Sink>,
    pub store: Arc<Store>,
    pub run: Arc<Run>,
    pub conversation: String,
    /// The turn the run is on, which names its session in the store.
    pub turn: u32,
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
    session: Option<SessionId>,
    /// The last seq of `session` this pump has sent (0: none).
    last_seq: i64,
    /// Set after a catch-up: text deltas are dropped until the next model request, since the
    /// text before the gap is gone and a text with a hole in it is worse than none.
    gap: bool,
    mapper: LiveMapper,
    announce: Option<oneshot::Sender<(String, u32)>>,
    /// Replay the turn's stored events before going live.
    replay: bool,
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
            session: None,
            last_seq: 0,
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
            self.catch_up(false);
            if !self.flush() {
                return;
            }
        }
        loop {
            match self.rx.recv().await {
                Ok(event) => self.take(event),
                Err(RecvError::Lagged(_)) => self.catch_up(true),
                Err(RecvError::Closed) => break,
            }
            let closed = self.gather().await;
            if !self.flush() {
                return;
            }
            if closed {
                break;
            }
        }
        // The run is over and the agent is gone: the slot is already free, and `saved` is final.
        let saved = self.run.saved.load(Ordering::SeqCst);
        if let Some(close) = self.mapper.close(saved) {
            self.batch.push(close);
        }
        self.flush();
    }

    /// Takes in what else is ready, and waits out the batch window. Returns true when the run is
    /// over.
    async fn gather(&mut self) -> bool {
        loop {
            match self.rx.try_recv() {
                Ok(event) => self.take(event),
                Err(TryRecvError::Lagged(_)) => self.catch_up(true),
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
                Ok(Err(RecvError::Lagged(_))) => self.catch_up(true),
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
                if self.session.is_none() {
                    self.session = Some(stored.session.clone());
                }
                if let Some(seq) = stored.seq {
                    self.last_seq = seq;
                }
                if stored.kind == EventKind::ModelRequest {
                    self.gap = false;
                }
                if let Some(announce) = self.announce.take() {
                    let _ = announce.send((stored.session.0.clone(), stored.turn));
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

    /// Feeds the stored events after `last_seq` through the mapper, in order. `lost` is true when
    /// stream events were dropped, so text may have a hole.
    fn catch_up(&mut self, lost: bool) {
        let fed = match self.session.clone().or_else(|| self.find_session()) {
            Some(session) => self.replay_from_store(&session),
            None => 0,
        };
        if lost || fed > 0 {
            self.gap = true;
        }
    }

    fn replay_from_store(&mut self, session: &SessionId) -> usize {
        let timeline = match self.store.timeline(session) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("warning: could not read the chat's events ({e})");
                return 0;
            }
        };
        self.session = Some(session.clone());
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

    /// The session of this pump's turn, found by its turn number. Turns are unique per chat, and
    /// one run is one turn.
    fn find_session(&self) -> Option<SessionId> {
        let turns = self
            .store
            .turns(&ConversationId(self.conversation.clone()))
            .ok()?;
        turns
            .into_iter()
            .find(|t| t.turn == self.turn)
            .map(|t| t.session)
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
