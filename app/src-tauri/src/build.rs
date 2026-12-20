//! Builds the agent for one message: the folder checks, the setup, and the chat's row when the chat
//! is new. Runs on a blocking thread, since it reads files and SQLite.

use std::path::Path;
use std::sync::Arc;

use lm_core::agent::Agent;
use lm_core::conversation::{Conversation, ResumeError};
use lm_core::setup::{SetupOptions, setup};
use lm_store::{ConversationId, SessionId, title_from_goal};

use crate::approvals::Approvals;
use crate::error::{AppError, from_resume, from_setup, from_store};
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
                .conversation(&key)
                .map_err(|e| from_store(e, &shared.store_path))?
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
    })
    .map_err(|e| {
        budget_error(&e, config_dir).unwrap_or_else(|| from_setup(&e, &shared.store_path))
    })?;
    let mode = setup.mode;
    let agent = setup.agent;
    let (conversation, conv, is_new) = match a.conversation {
        Some(id) => {
            let conv = agent
                .resume(&id, mode)
                .map_err(|e| from_resume(e, &shared.store_path))?;
            (id, conv, false)
        }
        None => {
            let (id, conv) = open_new_chat(
                shared,
                &title_from_goal(&a.goal),
                &setup.workspace.display().to_string(),
                &a.model,
                |id| agent.resume(id, mode),
            )?;
            (id, conv, true)
        }
    };
    let turn = conv.turns + 1;
    // A new chat has no earlier sessions, so there is nothing to look up.
    let skip = if is_new {
        Vec::new()
    } else {
        shared
            .store
            .turns(&ConversationId(conversation.clone()))
            .map_err(|e| from_store(e, &shared.store_path))?
            .into_iter()
            .filter(|t| t.turn == turn)
            .map(|t| t.session)
            .collect()
    };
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

/// Makes the row of a new chat, then resumes it. If the resume fails, the row is removed, so a
/// failed start leaves no empty chat behind.
pub(crate) fn open_new_chat(
    shared: &Shared,
    title: &str,
    workspace: &str,
    model: &str,
    resume: impl FnOnce(&str) -> Result<Conversation, ResumeError>,
) -> Result<(String, Conversation), AppError> {
    // The chat's row is made here, not by the first turn, so the conversation's id is known
    // before the run starts: a pump that falls behind can always find its turn.
    let id = shared
        .store
        .new_conversation(title, workspace, model)
        .map_err(|e| {
            eprintln!("store error: {e}");
            AppError::CannotSave(shared.store_path.display().to_string())
        })?;
    match resume(&id.0) {
        Ok(conv) => Ok((id.0, conv)),
        Err(e) => {
            discard(shared, &id.0);
            Err(from_resume(e, &shared.store_path))
        }
    }
}

/// A new chat's start was refused after its row was made. The row goes only when the refusal is
/// shutdown: any other refusal means another start owns the chat now, so its row stays.
pub(crate) fn refused_new_chat(shared: &Shared, conversation: &str, e: AppError) -> AppError {
    if matches!(e, AppError::ShuttingDown) {
        discard(shared, conversation);
    }
    e
}

/// Removes a chat row that was made for a start which did not go ahead.
fn discard(shared: &Shared, conversation: &str) {
    if let Err(e) = shared
        .store
        .delete_conversation(&ConversationId(conversation.to_string()))
    {
        eprintln!("store error: could not remove an unused chat: {e}");
    }
}

/// The refusal of a thinking budget on a model that can't take one, naming the model when
/// `models.toml` defines it.
fn budget_error(e: &lm_core::setup::SetupError, config_dir: &Path) -> Option<AppError> {
    let defined: Vec<String> = lm_model::config::load_models(&config_dir.join("models.toml"))
        .map(|m| m.into_keys().collect())
        .unwrap_or_default();
    crate::config_message::budget_refusal(&e.to_string(), &defined).map(AppError::Setup)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lm_core::conversation::ResumeError;
    use lm_store::Store;

    use super::*;
    use crate::run::Registry;
    use crate::sessions::StreamOptions;

    fn shared(dir: &Path) -> Shared {
        let path = dir.join("e.db");
        Shared {
            store: Arc::new(Store::open(&path).unwrap()),
            store_path: path,
            options: StreamOptions::default(),
            registry: Arc::new(Registry::new()),
        }
    }

    #[test]
    fn a_new_chat_whose_resume_fails_leaves_no_row() {
        let dir = tempfile::tempdir().unwrap();
        let shared = shared(dir.path());
        let Err(err) = open_new_chat(&shared, "t", "/w", "m", |_| {
            Err(ResumeError::NotFound("x".into()))
        }) else {
            panic!("the resume fails")
        };
        assert!(matches!(err, AppError::NotFound(_)));
        assert!(
            shared.store.conversations().unwrap().is_empty(),
            "no empty chat is left"
        );
    }

    #[test]
    fn a_refusal_for_a_running_chat_keeps_its_row() {
        let dir = tempfile::tempdir().unwrap();
        let shared = shared(dir.path());
        let id = shared.store.new_conversation("t", "/w", "m").unwrap();
        let err = refused_new_chat(&shared, &id.0, AppError::AlreadyRunning);
        assert!(matches!(err, AppError::AlreadyRunning));
        assert_eq!(
            shared.store.conversations().unwrap().len(),
            1,
            "the row stays"
        );
    }

    #[test]
    fn a_refusal_for_shutdown_removes_the_row() {
        let dir = tempfile::tempdir().unwrap();
        let shared = shared(dir.path());
        let id = shared.store.new_conversation("t", "/w", "m").unwrap();
        let err = refused_new_chat(&shared, &id.0, AppError::ShuttingDown);
        assert!(matches!(err, AppError::ShuttingDown));
        assert!(shared.store.conversations().unwrap().is_empty());
    }
}
