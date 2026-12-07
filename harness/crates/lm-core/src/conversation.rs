//! A conversation: its history carried from turn to turn, and how that history is saved and read back.

use std::path::PathBuf;

use lm_model::Message;
use lm_store::ConversationId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::permissions::{AllowList, PermissionMode};

/// The format number of a saved history. `resume` refuses any other.
pub const HISTORY_FORMAT: u64 = 1;

/// One conversation, carried across its turns.
#[derive(Debug, Clone)]
pub struct Conversation {
    pub workspace: PathBuf,
    /// Every message so far, starting with the system prompt.
    pub history: Vec<Message>,
    /// Turns completed so far.
    pub turns: u32,
    /// What turns of this conversation may do without asking.
    pub mode: PermissionMode,
    /// What the user has said to always allow, for this conversation.
    pub allowed: AllowList,
    /// The store id; `None` until the first turn has created the conversation's row.
    id: Option<ConversationId>,
}

impl Conversation {
    /// A new conversation that works in `workspace` under `mode`.
    pub fn new(workspace: PathBuf, mode: PermissionMode) -> Conversation {
        Conversation {
            workspace,
            history: Vec::new(),
            turns: 0,
            mode,
            allowed: AllowList::default(),
            id: None,
        }
    }

    pub fn id(&self) -> Option<&ConversationId> {
        self.id.as_ref()
    }

    pub(crate) fn set_id(&mut self, id: ConversationId) {
        self.id = Some(id);
    }

    pub(crate) fn resumed(
        id: ConversationId,
        workspace: PathBuf,
        history: Vec<Message>,
        turns: u32,
        mode: PermissionMode,
        allowed: AllowList,
    ) -> Conversation {
        Conversation {
            workspace,
            history,
            turns,
            mode,
            allowed,
            id: Some(id),
        }
    }
}

/// Why a conversation cannot be resumed.
#[derive(Debug, thiserror::Error)]
pub enum ResumeError {
    #[error("no conversation {0}")]
    NotFound(String),
    #[error("{0} matches more than one conversation; use more of the id")]
    Ambiguous(String),
    #[error(
        "conversation {0} was recorded before conversations were saved; labmate trace {0} shows it, but it can't be continued"
    )]
    NoHistory(String),
    #[error("conversation {id} has a saved history this labmate cannot read: {error}")]
    Corrupt { id: String, error: String },
    #[error(transparent)]
    Store(#[from] lm_store::StoreError),
}

#[derive(Serialize)]
struct SavedRef<'a> {
    format: u64,
    messages: &'a [Message],
}

#[derive(Deserialize)]
struct Saved {
    messages: Vec<Message>,
}

/// The saved form of a history: `{"format": 1, "messages": [...]}`.
pub(crate) fn encode(history: &[Message]) -> Result<String, serde_json::Error> {
    serde_json::to_string(&SavedRef {
        format: HISTORY_FORMAT,
        messages: history,
    })
}

/// Reads a saved history. Any format other than `HISTORY_FORMAT` is an error.
pub(crate) fn decode(text: &str) -> Result<Vec<Message>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let format = value.get("format").and_then(Value::as_u64);
    if format != Some(HISTORY_FORMAT) {
        return Err(format!(
            "format {} is not format {HISTORY_FORMAT}",
            format.map_or_else(|| "missing".to_string(), |f| f.to_string())
        ));
    }
    let saved: Saved = serde_json::from_value(value).map_err(|e| e.to_string())?;
    Ok(saved.messages)
}
