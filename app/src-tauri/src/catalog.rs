//! Reading saved chats: the list, one chat's events, and the rename and delete that the list
//! offers.

use std::path::Path;
use std::sync::Arc;

use lm_store::{ConversationId, ConversationRow};
use serde::Serialize;
use ts_rs::TS;

use crate::approvals::Approvals;
use crate::error::{AppError, from_store};
use crate::sessions::Sessions;
use crate::ui_event::{UiEnvelope, UiEvent, from_stored};

const BLOCKED: &str =
    "This chat was recorded before conversations were saved. You can read it, but not continue it.";

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ConversationInfo {
    pub id: String,
    pub title: String,
    pub workspace: String,
    /// False when the folder is gone: the chat can be read, but not continued.
    pub workspace_exists: bool,
    pub model: String,
    pub updated_at: f64,
    pub turns: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ConversationView {
    pub info: ConversationInfo,
    /// Every turn's events, in order, as the live view drew them.
    pub events: Vec<UiEnvelope>,
    /// Why the chat can't be continued, when it can't.
    pub blocked_reason: Option<String>,
    /// The sessions of turns whose history was not saved, so the model won't remember them: cut
    /// off by a kill or a crash, or the later one of two turns that raced for the same number.
    /// The turn that is running now is never in it. The view draws these as cut off.
    pub unsaved: Vec<String>,
}

fn info(row: &ConversationRow) -> ConversationInfo {
    ConversationInfo {
        id: row.id.0.clone(),
        title: row.title.clone(),
        workspace: row.workspace.clone(),
        workspace_exists: Path::new(&row.workspace).is_dir(),
        model: row.model.clone(),
        updated_at: row.updated_at,
        turns: row.turns,
    }
}

impl Sessions {
    /// Newest first.
    pub fn list(&self) -> Result<Vec<ConversationInfo>, AppError> {
        Ok(self
            .shared()
            .store
            .conversations()
            .map_err(|e| from_store(e, &self.shared().store_path))?
            .iter()
            .map(info)
            .collect())
    }

    pub fn view(&self, conversation: &str) -> Result<ConversationView, AppError> {
        let store = &self.shared().store;
        let id = ConversationId(conversation.to_string());
        let (row, history) = store
            .conversation(&id)
            .map_err(|e| from_store(e, &self.shared().store_path))?
            .ok_or_else(|| AppError::NotFound(conversation.to_string()))?;
        let mut events = Vec::new();
        let path = self.shared().store_path.clone();
        let turns = store.turns(&id).map_err(|e| from_store(e, &path))?;
        let live = self.shared().registry.find(conversation);
        let unsaved = crate::unsaved::unsaved(&turns, live.as_deref());
        for turn in turns {
            match store
                .timeline(&turn.session)
                .map_err(|e| from_store(e, &path))
            {
                Ok(timeline) => {
                    for event in timeline.events {
                        events.push(UiEnvelope {
                            conversation: row.id.0.clone(),
                            session: turn.session.0.clone(),
                            turn: turn.turn,
                            seq: Some(event.seq),
                            at: event.ts,
                            event: from_stored(
                                event.kind,
                                &event.payload,
                                Path::new(&row.workspace),
                            ),
                        });
                    }
                }
                // This turn cannot be read: say so in its place, and keep the other turns.
                Err(e) => {
                    eprintln!("store error: could not read a turn: {e}");
                    events.push(UiEnvelope {
                        conversation: row.id.0.clone(),
                        session: turn.session.0.clone(),
                        turn: turn.turn,
                        seq: None,
                        at: turn.started_at,
                        event: UiEvent::Incomplete,
                    });
                }
            }
        }
        // A turn recorded with no saved history cannot be carried on from.
        let blocked_reason = (history.is_none() && row.turns > 0).then(|| BLOCKED.to_string());
        Ok(ConversationView {
            info: info(&row),
            events,
            blocked_reason,
            unsaved,
        })
    }

    pub fn rename(&self, conversation: &str, title: &str) -> Result<(), AppError> {
        let id = ConversationId(conversation.to_string());
        let renamed = self
            .shared()
            .store
            .rename_conversation(&id, title)
            .map_err(|e| from_store(e, &self.shared().store_path))?;
        if renamed {
            Ok(())
        } else {
            Err(AppError::NotFound(conversation.to_string()))
        }
    }

    /// Refused while the chat has a run. The chat's slot is claimed while deleting, so a start
    /// cannot begin in between.
    pub fn delete(&self, conversation: &str) -> Result<(), AppError> {
        let shared = self.shared();
        let claim = shared
            .registry
            .claim(conversation, Arc::new(Approvals::new()))
            .map_err(|e| match e {
                AppError::AlreadyRunning => AppError::DeleteWhileRunning,
                AppError::ShuttingDown => AppError::ClosingDelete,
                other => other,
            })?;
        let id = ConversationId(conversation.to_string());
        let removed = shared
            .store
            .delete_conversation(&id)
            .map_err(|e| from_store(e, &shared.store_path))?;
        drop(claim);
        if removed {
            Ok(())
        } else {
            Err(AppError::NotFound(conversation.to_string()))
        }
    }
}
