//! The live event stream: everything the loop stores, and the model's live deltas.

use std::sync::Arc;

use lm_model::Delta;
use lm_store::{ConversationId, EventKind, SessionId};
use serde_json::Value;

/// Events a subscriber may fall behind by before it lags (its next receive then reports how
/// many it missed).
pub const STREAM_CAPACITY: usize = 4096;

#[derive(Debug, Clone)]
pub enum RunEvent {
    /// Everything the store logs, published right after it is written.
    Stored(Arc<StoredEvent>),
    /// Live model output. Never stored.
    Delta { session: SessionId, delta: Delta },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    pub conversation: Option<ConversationId>,
    pub session: SessionId,
    pub turn: u32,
    /// `None` when the store write failed; the event is still published.
    pub seq: Option<i64>,
    pub kind: EventKind,
    pub payload: Value,
}
