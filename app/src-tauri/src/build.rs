//! Builds the agent for one message: the folder checks, the setup, and the chat's row when the chat
//! is new. Runs on a blocking thread, since it reads files and SQLite.

use std::path::Path;
use std::sync::Arc;

use lm_core::agent::Agent;
use lm_core::conversation::Conversation;
use lm_core::setup::{SetupOptions, setup};
use lm_store::{ConversationId, SessionId, title_from_goal};

use crate::approvals::Approvals;
use crate::error::AppError;
use crate::sessions::{Shared, StartArgs};

/// An agent built for one message, and the conversation it continues.
pub(crate) struct Built {
    pub agent: Agent,
    pub conv: Conversation,
    pub conversation: String,
    /// The turn this message will be.
    pub turn: u32,
    /// Sessions an earlier unsaved attempt left at that turn number: not this message's.
    pub skip: Vec<SessionId>,
}

pub(crate) fn build_agent(
    shared: &Shared,
    config_dir: &Path,
    a: StartArgs,
    approvals: Arc<Approvals>,
) -> Result<Built, AppError> {
    let (workspace, resume) = match &a.conversation {
        Some(id) => {
            let key = ConversationId(id.clone());
            let (row, _) = shared
                .store
                .conversation(&key)?
                .ok_or_else(|| AppError::NotFound(id.clone()))?;
            if !Path::new(&row.workspace).is_dir() {
                return Err(AppError::FolderMissing(row.workspace));
            }
            (None, Some(id.clone()))
        }
        None => {
            if !a.workspace.is_dir() {
                return Err(AppError::NewFolderMissing(
                    a.workspace.display().to_string(),
                ));
            }
            (Some(a.workspace.clone()), None)
        }
    };
    let setup = setup(&SetupOptions {
        workspace,
        model: Some(a.model.clone()),
        config_dir: config_dir.to_path_buf(),
        store_path: shared.store_path.clone(),
        deadline_s: None,
        sets: Vec::new(),
        permission: Some(a.mode),
        default_mode: a.mode,
        turn_budget: a.turn_budget,
        resume,
    })?;
    let mode = setup.mode;
    let agent = setup.agent;
    let (conversation, conv) = match a.conversation {
        Some(id) => {
            let conv = agent.resume(&id, mode)?;
            (id, conv)
        }
        None => {
            // The chat's row is made here, not by the first turn, so the conversation's id is
            // known before the run starts: a pump that falls behind can always find its turn.
            let id = shared
                .store
                .new_conversation(
                    &title_from_goal(&a.goal),
                    &setup.workspace.display().to_string(),
                    &a.model,
                )
                .map_err(|_| AppError::CannotSave(shared.store_path.display().to_string()))?;
            match agent.resume(&id.0, mode) {
                Ok(conv) => (id.0, conv),
                Err(e) => {
                    discard(shared, &id.0);
                    return Err(e.into());
                }
            }
        }
    };
    let turn = conv.turns + 1;
    let skip = shared
        .store
        .turns(&ConversationId(conversation.clone()))?
        .into_iter()
        .filter(|t| t.turn == turn)
        .map(|t| t.session)
        .collect();
    let agent = agent
        .with_approver(approvals)
        .with_stream_capacity(shared.options.capacity);
    Ok(Built {
        agent,
        conv,
        conversation,
        turn,
        skip,
    })
}

/// Removes a chat row that was made for a start which did not go ahead.
pub(crate) fn discard(shared: &Shared, conversation: &str) {
    if let Err(e) = shared
        .store
        .delete_conversation(&ConversationId(conversation.to_string()))
    {
        eprintln!("store error: could not remove an unused chat: {e}");
    }
}
