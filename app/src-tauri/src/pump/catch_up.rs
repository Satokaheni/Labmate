//! The catch-up half of a pump: what it does when the store cannot be read, and how it replays the
//! stored timeline in order. The pump in `pump.rs` decides when to call these.

use std::sync::Arc;

use lm_core::events::{RunEvent, StoredEvent};
use lm_store::{ConversationId, EventRow, SessionId, StoreError, Timeline};

use tokio::time::Instant;

use super::Pump;
use crate::ui_event::UiEvent;

impl Pump {
    /// Stops waiting for the owed events: the view is told it is incomplete, once, and the run
    /// goes on live. Stored events after the hole still arrive live.
    pub(super) fn give_up(&mut self) {
        self.owed = false;
        self.owed_since = None;
        self.gap = true;
        if !self.incomplete_sent {
            self.incomplete_sent = true;
            let incomplete = self.own(UiEvent::Incomplete);
            self.batch.push(incomplete);
        }
        let hole = std::mem::take(&mut self.dropped_delta);
        for stored in std::mem::take(&mut self.held) {
            self.take(RunEvent::Stored(stored));
        }
        self.keep_hole(hole);
        self.resend_lost();
    }

    /// Feeds the stored events after `last_seq` through the mapper, in order. `lost` is true when
    /// stream events were dropped, so text may have a hole. A read that fails leaves the catch-up
    /// owed and `last_seq` where it was, so no event after the hole is sent before it.
    pub(super) async fn catch_up(&mut self, lost: bool) {
        let session = match self.session.clone() {
            Some(session) => session,
            None => match self.find_session().await {
                Ok(Some(session)) => session,
                // No event of this turn is stored yet: there is nothing to catch up on.
                Ok(None) => {
                    self.owed = false;
                    self.owed_since = None;
                    if lost {
                        self.gap = true;
                    }
                    // The turn has no session in the store, so nothing was written: what was held
                    // while the store was unreadable is all there is, and it goes out in order.
                    let hole = std::mem::take(&mut self.dropped_delta);
                    for stored in std::mem::take(&mut self.held) {
                        self.take(RunEvent::Stored(stored));
                    }
                    self.keep_hole(hole);
                    self.resend_lost();
                    return;
                }
                Err(e) => return self.owe(e),
            },
        };
        match self.read(&session).await {
            Ok(timeline) => {
                self.owed = false;
                self.owed_since = None;
                if lost {
                    self.gap = true;
                }
                // Events whose write failed have no seq and are not in the store. Each goes out
                // after the stored rows that came before it and before those that came after, so
                // a question that was not saved still comes before its saved answer.
                let hole = std::mem::take(&mut self.dropped_delta);
                let held = std::mem::take(&mut self.held);
                for (i, stored) in held.iter().enumerate() {
                    if stored.seq.is_some() {
                        continue;
                    }
                    let next = held[i + 1..].iter().find_map(|h| h.seq);
                    self.feed(&session, &timeline.events, next.unwrap_or(i64::MAX));
                    self.take(RunEvent::Stored(stored.clone()));
                }
                self.feed(&session, &timeline.events, i64::MAX);
                self.keep_hole(hole);
                self.resend_lost();
            }
            Err(e) => self.owe(e),
        }
    }

    /// Words were dropped while a stored event was missing. The replay may have started a reply
    /// again, which clears `gap`, so a hole before it is marked again: the rest of that reply
    /// would show without its start.
    fn keep_hole(&mut self, hole: bool) {
        if hole {
            self.gap = true;
        }
    }

    pub(super) fn owe(&mut self, e: StoreError) {
        eprintln!("warning: could not read the chat's events ({e}); retrying");
        self.owed = true;
        self.owed_since.get_or_insert_with(Instant::now);
        self.gap = true;
    }

    pub(super) fn set_session(&mut self, session: SessionId) {
        if let Some(announce) = self.announce.take() {
            let _ = announce.send((session.0.clone(), self.turn));
        }
        self.session = Some(session);
    }

    /// Feeds the stored rows after `last_seq` and before `below` through the mapper, in order. A
    /// row fed after a gap in what was sent leaves the text before it without a start.
    pub(super) fn feed(&mut self, session: &SessionId, rows: &[EventRow], below: i64) {
        if self.session.is_none() {
            self.set_session(session.clone());
        }
        for row in rows {
            if row.seq <= self.last_seq || row.seq >= below {
                continue;
            }
            let stored = StoredEvent {
                conversation: Some(ConversationId(self.conversation.clone())),
                session: session.clone(),
                turn: self.turn,
                seq: Some(row.seq),
                kind: row.kind,
                payload: row.payload.clone(),
            };
            if let Some(mut envelope) = self.mapper.map(&RunEvent::Stored(Arc::new(stored))) {
                envelope.at = row.ts;
                self.batch.push(envelope);
            }
            self.last_seq = row.seq;
            self.gap = true;
        }
    }

    /// The turn's stored events, read off the runtime's threads.
    pub(super) async fn read(&self, session: &SessionId) -> Result<Timeline, StoreError> {
        let store = self.store.clone();
        let session = session.clone();
        tokio::task::spawn_blocking(move || store.timeline(&session))
            .await
            .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
    }

    /// The session of this pump's turn: the one with its turn number that no earlier attempt
    /// left behind. Turns are not unique per chat once an attempt has gone unsaved.
    pub(super) async fn find_session(&self) -> Result<Option<SessionId>, StoreError> {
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
}
