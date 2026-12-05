//! Errors returned by model clients.

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("model server returned {status}: {body}")]
    Terminal { status: u16, body: String },
    #[error("model request failed after {attempts} attempts: {last}")]
    Exhausted { attempts: u32, last: String },
    #[error("model server reported an error mid-stream: {message}")]
    Stream { message: String },
    #[error("model request cancelled")]
    Cancelled,
    #[error("model config error: {0}")]
    Config(String),
}
