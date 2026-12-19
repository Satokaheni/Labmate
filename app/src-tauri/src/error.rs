//! What the app says when a chat can't be read or run. Each message goes straight to the screen,
//! so each is a plain sentence that says what to fix.
//!
//! Nothing from a config file or from the store is shown as it was written. A config line can
//! hold a key pasted into the wrong setting, and the store's text is SQLite's own. What the app
//! shows names the file or the setting, or the store's path, and the raw text goes to the log.

use std::path::Path;

use lm_core::conversation::ResumeError;
use lm_core::setup::SetupError;
use lm_store::StoreError;
use thiserror::Error;

pub(crate) use crate::config_message::setup_message;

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
    #[error("Labmate couldn't write to its store at {0}, so this chat can't be saved.")]
    CannotSave(String),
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
    if is_store_text(&text) {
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
    use super::setup_message;

    const KEY: &str = "sk-FAKE-PROBE-VALUE";

    /// Every row: the message as the loader writes it, and what the screen may show.
    #[test]
    fn config_messages_never_show_a_value() {
        let rows: Vec<(String, &str)> = vec![
            // A key pasted into api_key_env.
            (
                format!("model config error: environment variable {KEY} is not set"),
                "models.toml: api_key_env must be the name of an environment variable, not the key itself.",
            ),
            // A real variable name is shown.
            (
                "model config error: environment variable OPENAI_KEY is not set".to_string(),
                "environment variable OPENAI_KEY is not set.",
            ),
            // A wrong type, with the setting from the line the error points at.
            (
                format!(
                    "harness.toml: invalid type: string \"{KEY}\", expected u64\n  |\n2 | max_iterations = \"{KEY}\"\n  |                  ^^^^"
                ),
                "harness.toml has a value of the wrong type for max_iterations.",
            ),
            // An unknown variant.
            (
                format!(
                    "harness.toml: unknown variant `{KEY}`, expected one of `full-access`\n  |\n5 | permission_mode = \"{KEY}\""
                ),
                "harness.toml has an unknown value for permission_mode.",
            ),
            // A wrong type with no snippet: the file only.
            (
                format!("harness.toml: invalid type: string \"{KEY}\", expected u64"),
                "harness.toml has a value of the wrong type.",
            ),
            // A bad effort in a model: the model's name is harmless, the value is not shown.
            (
                format!("models.toml: [mock] effort must be low, medium or high, got \"{KEY}\""),
                "models.toml: effort for model mock isn't valid.",
            ),
            // A bad tool name: the file only, since the setting is not named by the message.
            (
                format!("harness.toml: unknown tool \"{KEY}\""),
                "harness.toml has a value that isn't valid.",
            ),
            // A bad regex: the setting is named, the pattern is not shown.
            (
                format!(
                    "harness.toml: guards.research_patterns: invalid regex \"{KEY}(\": unclosed group"
                ),
                "harness.toml: guards.research_patterns isn't valid.",
            ),
            // An unknown model: its name is harmless and is shown.
            (
                "unknown model \"gpt-9\" (models.toml defines: mock)".to_string(),
                "No model named gpt-9 is defined in models.toml.",
            ),
            // A key in a broken line: the position only.
            (
                format!(
                    "models.toml: TOML parse error at line 4, column 42\n  |\n4 | auth = {{ api_key = \"{KEY}\" \n"
                ),
                "models.toml has a mistake at line 4, column 42.",
            ),
            // A key written as a string: the position only.
            (
                format!(
                    "models.toml: TOML parse error at line 4, column 8\n  |\n4 | auth = \"{KEY}\""
                ),
                "models.toml has a mistake at line 4, column 8.",
            ),
            // A broken harness.toml line: the position only.
            (
                format!(
                    "harness.toml: TOML parse error at line 1, column 18\n  |\n1 | max_iterations = {KEY}"
                ),
                "harness.toml has a mistake at line 1, column 18.",
            ),
            // SQLite text from setup is never shown as it came.
            (
                "cannot open store /x/events.db: sqlite error (open): unable to open database file"
                    .to_string(),
                "Labmate couldn't use its store.",
            ),
        ];
        for (raw, want) in rows {
            let got = setup_message(&raw);
            assert_eq!(got, want, "for {raw:?}");
            assert!(!got.contains(KEY), "the key is not shown: {got}");
            assert!(!got.contains('\n'), "one line: {got:?}");
        }
    }

    #[test]
    fn an_ambiguous_id_is_not_told_to_type_more_of_it() {
        let msg = crate::error::AppError::Ambiguous("ab".into()).to_string();
        assert!(!msg.contains("more of its id"), "{msg}");
        assert!(msg.contains("ab"));
    }

    #[test]
    fn a_message_without_quotes_keeps_its_first_line() {
        assert_eq!(
            setup_message("guards.loop_repeat must be at least 2, got 1\nmore"),
            "guards.loop_repeat must be at least 2, got 1"
        );
    }
}
