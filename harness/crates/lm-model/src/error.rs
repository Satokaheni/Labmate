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

/// Server wordings for a prompt that did not fit the context window (lowercase).
const OVERFLOW_PHRASES: [&str; 4] = [
    // llama.cpp: "the request exceeds the available context size, try increasing it".
    "exceeds the available context size",
    "context length",
    "context size",
    "maximum context",
];

impl ModelError {
    /// True when the error text says the prompt did not fit the server's context window.
    pub fn is_context_overflow(&self) -> bool {
        let text = self.to_string().to_lowercase();
        OVERFLOW_PHRASES.iter().any(|p| text.contains(p))
    }
}
