//! What the app says when a chat can't be read or run. Each message goes straight to the screen,
//! so each is a plain sentence that says what to fix. Raw text from the store or from a config
//! file is never shown: a config line can hold a key.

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
    #[error("More than one chat starts with {0}. Type more of its id.")]
    Ambiguous(String),
    /// A setup message, already reduced to a plain sentence by `setup_message`.
    #[error("{0}")]
    Setup(String),
    #[error("Labmate couldn't write to its store at {0}, so this chat can't be saved.")]
    CannotSave(String),
    /// The detail is kept for the log, not shown.
    #[error("Labmate couldn't use its store.")]
    Store(String),
    #[error("This chat is running. Stop it before you delete it.")]
    DeleteWhileRunning,
    #[error("The run stopped before it could start. Send the message again.")]
    EndedBeforeStart,
    #[error(
        "No question is waiting for that call. It may have been answered already, or the run may have ended."
    )]
    NoQuestion,
    #[error("Labmate is closing, so this message wasn't sent.")]
    ShuttingDown,
}

impl From<StoreError> for AppError {
    fn from(e: StoreError) -> AppError {
        eprintln!("store error: {e}");
        AppError::Store(e.to_string())
    }
}

impl From<SetupError> for AppError {
    fn from(e: SetupError) -> AppError {
        AppError::Setup(setup_message(&e.to_string()))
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

/// Reduces a setup message to one plain line. A TOML parse error prints the offending line of
/// the file, which can hold an API key, so it becomes the file name and the position only. Any
/// other message keeps its first line.
pub(crate) fn setup_message(message: &str) -> String {
    const AT: &str = " TOML parse error at line ";
    if let Some(at) = message.find(AT) {
        let file = message[..at]
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(':')
            .trim();
        let file = if file.is_empty() {
            "A config file"
        } else {
            file
        };
        let rest = &message[at + AT.len()..];
        let line: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let column = rest
            .find("column ")
            .map(|i| {
                rest[i + "column ".len()..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
            })
            .unwrap_or_default();
        return if column.is_empty() {
            format!("{file} has a mistake at line {line}.")
        } else {
            format!("{file} has a mistake at line {line}, column {column}.")
        };
    }
    message.lines().next().unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::setup_message;

    #[test]
    fn a_toml_error_shows_the_position_and_no_line() {
        let raw = "models.toml: TOML parse error at line 4, column 42\n  |\n4 | auth = { api_key = \"sk-SECRET\" \n";
        let msg = setup_message(raw);
        assert_eq!(msg, "models.toml has a mistake at line 4, column 42.");
        assert!(!msg.contains("sk-SECRET"));
    }

    #[test]
    fn other_setup_messages_keep_their_first_line() {
        assert_eq!(setup_message("guards.x: bad\nmore"), "guards.x: bad");
    }
}
