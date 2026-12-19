//! What the app says when a chat can't be read or run. Each message goes straight to the screen,
//! so each is a plain sentence that says what to fix.

use lm_core::conversation::ResumeError;
use lm_core::setup::SetupError;
use lm_store::StoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("There is no chat with the id {0}.")]
    NotFound(String),
    #[error("This chat is already running. Wait for it to finish, or stop it first.")]
    AlreadyRunning,
    #[error("This chat isn't running.")]
    NotRunning,
    #[error("The folder {0} no longer exists, so this chat can't continue.")]
    FolderMissing(String),
    #[error("The folder {0} doesn't exist, so this chat can't start. Choose another folder.")]
    NewFolderMissing(String),
    #[error(
        "This chat was recorded before conversations were saved. You can read it, but not continue it."
    )]
    NoHistory,
    #[error("This chat's saved history can't be read by this version of Labmate: {0}")]
    Corrupt(String),
    #[error("More than one chat matches {0}. Use more of the id.")]
    Ambiguous(String),
    /// A setup message from the harness, passed on as written.
    #[error("{0}")]
    Setup(String),
    #[error("Labmate couldn't write to its store at {0}, so this chat can't be saved.")]
    CannotSave(String),
    #[error("Labmate couldn't use its store: {0}")]
    Store(String),
    #[error("This chat is running. Stop it before you delete it.")]
    DeleteWhileRunning,
    #[error("The run ended before it started.")]
    EndedBeforeStart,
    #[error(
        "No question is waiting for that call. It may have been answered already, or the run may have ended."
    )]
    NoQuestion,
}

impl From<StoreError> for AppError {
    fn from(e: StoreError) -> AppError {
        AppError::Store(e.to_string())
    }
}

impl From<SetupError> for AppError {
    fn from(e: SetupError) -> AppError {
        AppError::Setup(e.to_string())
    }
}

impl From<ResumeError> for AppError {
    fn from(e: ResumeError) -> AppError {
        match e {
            ResumeError::NotFound(key) => AppError::NotFound(key),
            ResumeError::Ambiguous(key) => AppError::Ambiguous(key),
            ResumeError::NoHistory(_) => AppError::NoHistory,
            ResumeError::Corrupt { error, .. } => AppError::Corrupt(error),
            ResumeError::Store(e) => e.into(),
        }
    }
}
