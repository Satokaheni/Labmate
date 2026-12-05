pub mod config;
pub mod error;
pub mod openai;
pub mod retry;
pub mod sse;
pub mod types;

pub use error::ModelError;
pub use types::*;

use async_trait::async_trait;
use config::{ModelConfig, Provider};
use tokio_util::sync::CancellationToken;

#[async_trait]
pub trait ModelClient: Send + Sync {
    async fn chat(
        &self,
        req: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut (dyn FnMut(Delta) + Send),
    ) -> Result<ChatResponse, ModelError>;
}

pub fn client_for(cfg: &ModelConfig) -> Result<Box<dyn ModelClient>, ModelError> {
    match cfg.provider {
        Provider::OpenAi => Ok(Box::new(openai::OpenAiClient::new(cfg)?)),
        Provider::ClaudeCli => Err(ModelError::Config(
            "claude_cli client lands in Task 7".into(),
        )),
    }
}
