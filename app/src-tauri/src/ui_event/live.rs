//! The live mapper: one per run. Stored events map as they are published; a model's deltas map
//! as they stream. Deltas of a summary call are not the reply and are dropped.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use lm_core::events::{RunEvent, StoredEvent};
use lm_core::finish::{AnswerStream, NAME as FINISH};
use lm_model::Delta;
use lm_store::EventKind;

use super::fields::{has_purpose, str_of};
use super::{UiEnvelope, UiEvent, from_stored};

#[derive(Default)]
pub struct LiveMapper {
    /// The run's folder, learned from its goal event. Empty until then.
    workspace: PathBuf,
    /// The conversation, session and turn of the last stored event seen.
    last: Option<Position>,
    /// Whether the model call now streaming is a summary call.
    summary: bool,
    /// The tool name drafted at each call index in this model call.
    names: HashMap<usize, String>,
    /// The `finish` answer decoded so far, per call index.
    streams: HashMap<usize, AnswerStream>,
}

#[derive(Clone)]
struct Position {
    conversation: String,
    session: String,
    turn: u32,
}

impl LiveMapper {
    /// The envelope for one run event, or `None` when the view does not need it.
    pub fn map(&mut self, event: &RunEvent) -> Option<UiEnvelope> {
        match event {
            RunEvent::Stored(stored) => self.stored(stored),
            RunEvent::Delta { delta, .. } => self.delta(delta),
        }
    }

    /// The run's last event, after `run_turn` returns. `saved` is its `RunResult::saved`.
    pub fn close(&mut self, saved: bool) -> Option<UiEnvelope> {
        let position = self.last.clone()?;
        Some(envelope(&position, None, UiEvent::RunClosed { saved }))
    }

    fn stored(&mut self, stored: &StoredEvent) -> Option<UiEnvelope> {
        match stored.kind {
            EventKind::Goal => {
                self.workspace = PathBuf::from(str_of(&stored.payload, "workspace"));
            }
            EventKind::ModelRequest => {
                // A new model call starts with no streamed calls and no answer in progress.
                self.summary = has_purpose(&stored.payload);
                self.names.clear();
                self.streams.clear();
            }
            _ => {}
        }
        let conversation = stored.conversation.as_ref()?.0.clone();
        let position = Position {
            conversation,
            session: stored.session.0.clone(),
            turn: stored.turn,
        };
        let event = from_stored(stored.kind, &stored.payload, &self.workspace);
        let envelope = envelope(&position, stored.seq, event);
        self.last = Some(position);
        Some(envelope)
    }

    fn delta(&mut self, delta: &Delta) -> Option<UiEnvelope> {
        let position = self.last.clone()?;
        if let Delta::Restart = delta {
            // The failed attempt's text and calls are dropped with it.
            self.streams.clear();
            self.names.clear();
            return (!self.summary).then(|| envelope(&position, None, UiEvent::Restarted));
        }
        if self.summary {
            return None;
        }
        let event = match delta {
            Delta::Text(text) if !text.is_empty() => UiEvent::TextDelta { text: text.clone() },
            Delta::Reasoning(text) if !text.is_empty() => {
                UiEvent::ReasoningDelta { text: text.clone() }
            }
            Delta::ToolCallStart { index, name } => {
                self.names.insert(*index, name.clone());
                self.streams.remove(index);
                UiEvent::CallDrafted {
                    index: u32::try_from(*index).unwrap_or(u32::MAX),
                    name: name.clone(),
                }
            }
            Delta::ToolCallArgs { index, fragment } => {
                if self.names.get(index).map(String::as_str) != Some(FINISH) {
                    return None;
                }
                let text = self.streams.entry(*index).or_default().push(fragment);
                if text.is_empty() {
                    return None;
                }
                UiEvent::AnswerDelta { text }
            }
            _ => return None,
        };
        Some(envelope(&position, None, event))
    }
}

fn envelope(position: &Position, seq: Option<i64>, event: UiEvent) -> UiEnvelope {
    UiEnvelope {
        conversation: position.conversation.clone(),
        session: position.session.clone(),
        turn: position.turn,
        seq,
        at: now_secs(),
        event,
    }
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}
