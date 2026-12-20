//! What the app says when a chat can't be read or run. Each message goes straight to the screen,
//! so each is a plain sentence that says what to fix.
//!
//! Nothing from a config file or from the store is shown as it was written. A config line can
//! hold a key pasted into the wrong setting, and the store's text is SQLite's own. What the app
//! shows names the file or the setting, or the store's path. The store's raw text goes to the log;
//! a config file's never does, since it may hold the key.

use std::path::Path;

use lm_core::conversation::ResumeError;
use lm_core::setup::SetupError;
use lm_store::StoreError;
use thiserror::Error;

pub(crate) use crate::config_message::{is_config_text, setup_message};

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
    #[error("This chat's saved history can't be read by this version of Labmate.")]
    Corrupt,
    #[error("More than one chat matches {0}, so Labmate can't tell which one you mean.")]
    Ambiguous(String),
    /// A setup message, already reduced to a plain sentence by `setup_message`.
    #[error("{0}")]
    Setup(String),
    #[error(
        "Labmate couldn't write to its store at {0}, so this chat can't be saved. Check that the folder exists and can be written to, then try again."
    )]
    CannotSave(String),
    #[error("This store was written by a newer Labmate. Update the app to open it.")]
    NewerStore,
    #[error(
        "Labmate couldn't use its store at {path}. Check that the folder exists and can be written to, then try again."
    )]
    Store { path: String },
    #[error("This chat is running. Stop it before you delete it.")]
    DeleteWhileRunning,
    #[error("Labmate is closing, so this chat can't be deleted now.")]
    ClosingDelete,
    #[error("The run stopped before it could start. Send the message again.")]
    EndedBeforeStart,
    #[error(
        "No question is waiting for that call. It may have been answered already, or the run may have ended."
    )]
    NoQuestion,
    #[error(
        "The command on the card has changed, so your answer wasn't sent. Look at the card again."
    )]
    CardChanged,
    #[error("Labmate is closing, so this message wasn't sent.")]
    ShuttingDown,
}

/// The store failed: the detail is logged, and the screen gets the store's path and what to do.
pub(crate) fn from_store(e: StoreError, store: &Path) -> AppError {
    eprintln!("store error: {e}");
    if matches!(e, StoreError::NewerSchema { .. }) {
        return AppError::NewerStore;
    }
    AppError::Store {
        path: store.display().to_string(),
    }
}

pub(crate) fn from_resume(e: ResumeError, store: &Path) -> AppError {
    match e {
        ResumeError::NotFound(key) => AppError::NotFound(key),
        ResumeError::Ambiguous(key) => AppError::Ambiguous(key),
        ResumeError::NoHistory(_) => AppError::NoHistory,
        ResumeError::Corrupt { error, .. } => {
            eprintln!("history error: {error}");
            AppError::Corrupt
        }
        ResumeError::Store(e) => from_store(e, store),
    }
}

/// A setup failure. A store failure during setup is reported as the store's, not as setup's.
pub(crate) fn from_setup(e: &SetupError, store: &Path) -> AppError {
    let text = e.to_string();
    if !is_config_text(&text) && text.contains("is newer than this labmate understands") {
        eprintln!("store error during setup: {text}");
        return AppError::NewerStore;
    }
    // Config text is never logged: it may hold a key. Only text from the store is.
    if !is_config_text(&text) && is_store_text(&text) {
        eprintln!("store error during setup: {text}");
        return AppError::Store {
            path: store.display().to_string(),
        };
    }
    AppError::Setup(setup_message(&text))
}

/// True for text that came from the store (SQLite, JSON, files or the lock).
pub(crate) fn is_store_text(text: &str) -> bool {
    [
        "sqlite error",
        "json error",
        "file error",
        "store lock poisoned",
        "cannot open store",
    ]
    .iter()
    .any(|m| text.contains(m))
}

#[cfg(test)]
mod tests {
    use super::{AppError, from_setup, setup_message};
    use lm_core::setup::SetupError;

    // The loaders' own messages are checked from real files in `tests/config_messages.rs`. This
    // checks the fallback: a message no rule knows shows no part of its text.
    #[test]
    fn an_unknown_message_shows_no_part_of_its_text() {
        let shown = setup_message("something new went wrong with sk-FAKE-PROBE-VALUE");
        assert_eq!(shown, "A config file has a value that isn't valid.");
        assert!(!shown.contains("sk-FAKE"));
    }

    // A broken regex in a config file can hold any words, a store error's included. Its text
    // is about a config value, so it is never taken for the store's, and never logged.
    #[test]
    fn a_config_regex_with_a_store_errors_words_is_still_a_config_error() {
        for words in [
            "is newer than this labmate understands",
            "json error",
            "sqlite error",
        ] {
            let text = format!(
                "harness.toml: guards.failure_markers: invalid regex \"{words} sk-PROBE(\": unclosed group"
            );
            let shown = from_setup(&SetupError(text), std::path::Path::new("/s"));
            let AppError::Setup(message) = shown else {
                panic!("{words}: taken for a store error: {shown:?}");
            };
            assert!(message.contains("guards.failure_markers"), "{message}");
            assert!(!message.contains("PROBE"), "{message}");
        }
    }

    // The model's name comes from the request: it is shown only when models.toml defines it.
    #[test]
    fn a_thinking_budget_refusal_names_only_a_defined_model() {
        let text = "the thinking budget can't be set for claude_cli model \"haiku\"";
        let defined = vec!["haiku".to_string()];
        assert_eq!(
            crate::config_message::budget_refusal(text, &defined).unwrap(),
            "haiku can't take a thinking budget. Choose Default under Thinking."
        );
        let shown = crate::config_message::budget_refusal(text, &[]).unwrap();
        assert_eq!(
            shown,
            "This model can't take a thinking budget. Choose Default under Thinking."
        );
        assert!(crate::config_message::budget_refusal("another message", &defined).is_none());
    }

    #[test]
    fn an_ambiguous_id_is_not_told_to_type_more_of_it() {
        let msg = AppError::Ambiguous("ab".into()).to_string();
        assert!(!msg.contains("more of its id"), "{msg}");
        assert!(msg.contains("ab"));
    }
}
